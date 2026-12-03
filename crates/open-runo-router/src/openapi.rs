//! OpenAPI 3.0 description of the Connect admin surface (plus SCIM, health and the event stream).
//!
//! Poem itself ships a `poem-openapi` crate that auto-generates specs from
//! typed handlers via macros; this crate doesn't depend on Poem, so this
//! is a hand-written equivalent — a static `serde_json::Value` describing
//! every method, matching the endpoint table in `lib.rs`'s doc comment.
//! It gives the same practical benefit (import into Postman/Insomnia,
//! generate client SDKs, browse in any Swagger UI) without macro machinery.
//! GraphQL already has interactive docs via GraphiQL (`GET /graphql`);
//! this closes the equivalent gap for the Connect side.
//!
//! `components.schemas` is *generated*, not hand-written, from
//! `open-runo-api-types`'s `schemars::JsonSchema` derives (see
//! [`schema_component`]) for the endpoints that use those shared types
//! (schema registry + federation status). That closes the same drift gap
//! `open-runo-api-types` closed for the Rust clients (CLAUDE.md HANDOFF,
//! 2026-07-11) on the JS/TS side too: a caller running this spec through
//! `openapi-typescript` or similar gets real field-level types straight
//! from the server's actual Rust structs, not hand-maintained (and
//! driftable) copies. The other methods still have hand-written
//! `description`-only responses; see `docs/api-examples.md` for the plan
//! to extend this to the rest of the surface.

use crate::hyper_compat::{json_response, Handler};
use hyper::StatusCode;
use serde_json::{json, Map, Value};
use std::sync::Arc;

fn api_key_security() -> Value {
    json!([{ "ApiKeyAuth": [] }])
}

/// Standard error responses every `api_key_security()`-protected route can
/// return, referencing the named `components.responses` entries so the
/// 401/429 shapes are described once instead of duplicated per path.
fn standard_error_responses() -> Value {
    json!({
        "401": { "$ref": "#/components/responses/Unauthorized" },
        "429": { "$ref": "#/components/responses/RateLimited" }
    })
}

/// Rewrite `schemars`' `#/$defs/Name` refs (JSON Schema 2020-12 style,
/// used for nested types like `SchemaHistoryResponse`'s `Vec<SchemaVersion>`)
/// to OpenAPI's `#/components/schemas/Name` convention.
fn rewrite_refs_to_components(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(s)) = map.get("$ref") {
                if let Some(rest) = s.strip_prefix("#/$defs/") {
                    let rewritten = format!("#/components/schemas/{rest}");
                    map.insert("$ref".to_string(), Value::String(rewritten));
                }
            }
            for v in map.values_mut() {
                rewrite_refs_to_components(v);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(rewrite_refs_to_components),
        _ => {}
    }
}

/// Generate an OpenAPI `components.schemas` entry (name + schema) from a
/// Rust type's `schemars::JsonSchema` impl, plus any nested type
/// definitions it pulled in (schemars' `$defs`) as additional entries to
/// merge in alongside it. `$schema` (a JSON-Schema-document-level field,
/// meaningless on an individual OpenAPI Schema Object) is stripped.
fn schema_component<T: schemars::JsonSchema>() -> Vec<(String, Value)> {
    let schema = schemars::SchemaGenerator::default().into_root_schema_for::<T>();
    let mut value = serde_json::to_value(&schema).expect("schemars output serializes to JSON");
    rewrite_refs_to_components(&mut value);

    let obj = value.as_object_mut().expect("root schema is a JSON object");
    obj.remove("$schema");
    let name = obj
        .remove("title")
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| std::any::type_name::<T>().to_string());
    let defs = match obj.remove("$defs") {
        Some(Value::Object(defs)) => defs,
        _ => Map::new(),
    };

    let mut entries = vec![(name, value)];
    entries.extend(defs);
    entries
}

fn components_schemas() -> Value {
    let mut schemas = Map::new();
    for entries in [
        schema_component::<open_runo_api_types::SchemaVersion>(),
        schema_component::<open_runo_api_types::RegisterSchemaRequest>(),
        schema_component::<open_runo_api_types::SchemaHistoryResponse>(),
        schema_component::<open_runo_api_types::FederationStatusResponse>(),
        schema_component::<open_runo_api_types::RateLimitedResponse>(),
        schema_component::<open_runo_api_types::DbRecordItem>(),
        schema_component::<open_runo_api_types::DbRecordListResponse>(),
        schema_component::<open_runo_api_types::DbRecordResponse>(),
        schema_component::<open_runo_api_types::DbUpsertRequest>(),
        schema_component::<open_runo_api_types::DbDeleteResponse>(),
        schema_component::<open_runo_api_types::DbStatusResponse>(),
        schema_component::<open_runo_api_types::DbRoutingEntry>(),
        schema_component::<open_runo_api_types::DbRoutingInfo>(),
        schema_component::<open_runo_api_types::FeatureFlagRequest>(),
        schema_component::<open_runo_api_types::FeatureFlagResponse>(),
        schema_component::<open_runo_api_types::FeatureFlagListResponse>(),
        schema_component::<open_runo_api_types::FeatureFlagEvaluationResponse>(),
    ] {
        for (name, schema) in entries {
            // `SchemaVersion` is pulled in as a nested `$defs` entry by
            // `SchemaHistoryResponse` too; first writer wins, they're
            // identical either way.
            schemas.entry(name).or_insert(schema);
        }
    }
    Value::Object(schemas)
}

/// A `200`-style response body typed via `$ref` to a `components.schemas`
/// entry generated by [`schema_component`].
fn typed_response(description: &str, schema_ref: &str) -> Value {
    json!({
        "description": description,
        "content": { "application/json": { "schema": { "$ref": format!("#/components/schemas/{schema_ref}") } } }
    })
}

/// Merge `extra` responses into `standard_error_responses()`, `extra`
/// taking priority on key collisions (there shouldn't be any in practice
/// -- callers use this for endpoint-specific 2xx/4xx codes alongside the
/// shared 401/429).
fn with_standard_errors(extra: Value) -> Value {
    let mut responses = match standard_error_responses() {
        Value::Object(map) => map,
        _ => unreachable!("standard_error_responses always returns an object"),
    };
    if let Value::Object(extra_map) = extra {
        for (k, v) in extra_map {
            responses.insert(k, v);
        }
    }
    Value::Object(responses)
}

/// Every Connect method: (name, summary, string fields, typed request schema, typed response schema).
const METHODS: &[(&str, &str, &[&str], Option<&str>, Option<&str>)] = &[
    ("SelfIssueKey", "Issue a short-lived developer API key (no auth)", &[], None, None),
    ("SessionLogin", "Exchange an API key for a session cookie", &[], None, None),
    ("SessionLogout", "End the session", &[], None, None),
    ("RegisterSchema", "Register a schema version", &[], Some("RegisterSchemaRequest"), Some("SchemaVersion")),
    ("GetSchema", "Latest schema for a service", &["service", "stage", "namespace"], None, Some("SchemaVersion")),
    ("GetSchemaHistory", "Full schema version history", &["service", "namespace"], None, Some("SchemaHistoryResponse")),
    ("ComposeSchemas", "Compose service schemas into a federated graph", &[], None, None),
    ("FederationStatus", "Current composed schema summary", &[], None, Some("FederationStatusResponse")),
    ("AiRoute", "Select the best AI provider for a request", &[], None, None),
    ("DbStatus", "DUAL DATABASE backend name and health", &[], None, Some("DbStatusResponse")),
    ("DbRouting", "Per-table routing decisions", &[], None, Some("DbRoutingInfo")),
    ("DbList", "List all records in a table", &["table"], None, Some("DbRecordListResponse")),
    ("DbGet", "Get one record", &["table", "key"], None, Some("DbRecordResponse")),
    ("DbGetAtCommit", "Get one record as of a commit", &["table", "key", "commit_id"], None, None),
    ("DbPut", "Upsert a record", &["table", "key"], Some("DbUpsertRequest"), Some("DbRecordResponse")),
    ("DbDelete", "Delete a record", &["table", "key"], None, Some("DbDeleteResponse")),
    ("CachePurge", "Purge one HTML page from the cache", &[], None, None),
    ("CachePurgeAll", "Purge the entire HTML page cache", &[], None, None),
    ("CacheAiStats", "Cache predictor stats", &[], None, None),
    ("BackupExport", "Export a portable backup", &[], None, None),
    ("BackupImport", "Import a portable backup", &[], None, None),
    ("BackupRestoreLatest", "Restore from the newest backup", &[], None, None),
    ("MigrateExportSql", "SQL dump for engine migration", &[], None, None),
    ("MigrateExportCsv", "CSV export", &[], None, None),
    ("IntegrityCheck", "Two-database reconciliation", &[], None, None),
    ("RegisterPersistedQuery", "Register a trusted GraphQL document", &[], None, None),
    ("GetPersistedQuery", "Fetch a registered document by hash", &["hash"], None, None),
    ("UpsertFeatureFlag", "Create or update a feature flag", &[], Some("FeatureFlagRequest"), Some("FeatureFlagResponse")),
    ("ListFeatureFlags", "List all feature flags", &[], None, Some("FeatureFlagListResponse")),
    ("GetFeatureFlag", "Fetch a feature flag", &["name"], None, Some("FeatureFlagResponse")),
    ("DeleteFeatureFlag", "Delete a feature flag", &["name"], None, None),
    ("EvaluateFeatureFlag", "Evaluate a flag for a bucket key", &["name", "bucket_key"], None, Some("FeatureFlagEvaluationResponse")),
    ("RequestsPerMonth", "Monthly request counts", &[], None, None),
    ("OperationsSummary", "Per-operation latency and error rate", &[], None, None),
];

fn connect_operation(name: &str, summary: &str, fields: &[&str], request: Option<&str>, response: Option<&str>) -> Value {
    let props: Map<String, Value> = fields.iter().map(|f| ((*f).to_string(), json!({ "type": "string" }))).collect();
    let plain = json!({ "type": "object", "properties": props });
    let schema = match request {
        Some(r) if fields.is_empty() => json!({ "$ref": format!("#/components/schemas/{r}") }),
        Some(r) => json!({ "allOf": [{ "$ref": format!("#/components/schemas/{r}") }, plain] }),
        None => plain,
    };
    let ok = response.map_or_else(|| json!({ "description": "OK" }), |r| typed_response("OK", r));
    let mut post = json!({
        "operationId": name,
        "summary": summary,
        "requestBody": { "required": true, "content": { "application/json": { "schema": schema } } },
        "responses": with_standard_errors(json!({ "200": ok }))
    });
    post["security"] = if name == "SelfIssueKey" { json!([]) } else { api_key_security() };
    json!({ "post": post })
}

/// `pub(crate)` (not just `fn`) so `mcp.rs` can expose this same spec as an
/// MCP resource without going through the `GET /openapi.json` HTTP
/// handler -- one source of truth for the spec body, two ways to reach it.
pub(crate) fn spec() -> Value {
    let mut doc = json!({
        "openapi": "3.0.3",
        "info": {
            "title": "open-runo Connect API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Connect admin surface (POST, JSON) for open-runo-router. GraphQL Federation is served separately at POST /graphql (GraphiQL at GET /graphql)."
        },
        "components": {
            "securitySchemes": {
                "ApiKeyAuth": {
                    "type": "apiKey",
                    "in": "header",
                    "name": "X-Api-Key"
                }
            },
            "responses": {
                "Unauthorized": {
                    "description": "Missing or invalid X-Api-Key"
                },
                "RateLimited": {
                    "description": "Rate limit exceeded; see Retry-After header and retry_after_secs in the body",
                    "content": {
                        "application/json": {
                            "schema": { "$ref": "#/components/schemas/RateLimitedResponse" }
                        }
                    }
                }
            },
            "schemas": components_schemas()
        },
        "paths": {
            "/health": {
                "get": { "summary": "Service health check", "security": [], "responses": { "200": { "description": "OK" } } }
            },
            "/healthz": {
                "get": { "summary": "Kubernetes-style health alias", "security": [], "responses": { "200": { "description": "OK" } } }
            },
            "/scim/v2/Users": {
                "get": { "summary": "List SCIM users (RFC 7644)", "security": api_key_security(), "responses": { "200": { "description": "OK" } } },
                "post": { "summary": "Create a SCIM user (auto-issues an API key)", "security": api_key_security(), "responses": { "201": { "description": "Created" }, "409": { "description": "userName already exists" } } }
            },
            "/scim/v2/Users/{id}": {
                "get": { "summary": "Fetch a SCIM user", "security": api_key_security(), "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "200": { "description": "OK" } } },
                "put": { "summary": "Replace a SCIM user (deactivation auto-revokes keys)", "security": api_key_security(), "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "200": { "description": "OK" } } },
                "delete": { "summary": "Delete a SCIM user (auto-revokes keys)", "security": api_key_security(), "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "204": { "description": "Deleted" } } }
            },
            "/scim/v2/Groups": {
                "get": { "summary": "List SCIM groups", "security": api_key_security(), "responses": { "200": { "description": "OK" } } },
                "post": { "summary": "Create a SCIM group", "security": api_key_security(), "responses": { "201": { "description": "Created" } } }
            },
            "/scim/v2/Groups/{id}": {
                "get": { "summary": "Fetch a SCIM group", "security": api_key_security(), "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "200": { "description": "OK" } } },
                "put": { "summary": "Replace a SCIM group's membership", "security": api_key_security(), "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "200": { "description": "OK" } } },
                "delete": { "summary": "Delete a SCIM group", "security": api_key_security(), "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "204": { "description": "Deleted" } } }
            },
            "/api/events": {
                "get": { "summary": "Server-Sent Events stream of schema/federation changes", "security": api_key_security(), "responses": { "200": { "description": "text/event-stream" } } }
            }
        }
    });
    for (name, summary, fields, request, response) in METHODS {
        doc["paths"][format!("{}{name}", crate::connect::PREFIX)] = connect_operation(name, summary, fields, *request, *response);
    }
    doc
}

/// `GET /openapi.json` — serves the static OpenAPI 3.0 document above.
/// No auth required (matches `/health`'s exemption — the spec itself
/// contains no data, just endpoint shapes).
pub fn openapi_handler() -> Handler {
    Arc::new(move |_req, _params| Box::pin(async move { json_response(StatusCode::OK, &spec()) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hyper_compat::serve;

    #[test]
    fn spec_describes_connect_methods_and_no_rest_paths() {
        let body = spec();
        assert!(body["paths"].as_object().unwrap().keys().all(|p| !p.starts_with("/api/") || p == "/api/events"));
        let register = &body["paths"]["/open_runo.admin.Admin/RegisterSchema"]["post"];
        assert_eq!(register["requestBody"]["content"]["application/json"]["schema"]["$ref"], "#/components/schemas/RegisterSchemaRequest");
        assert_eq!(register["responses"]["429"]["$ref"], "#/components/responses/RateLimited");
        assert!(body["components"]["schemas"]["SchemaVersion"]["properties"]["sdl"].is_object());
        assert_eq!(METHODS.len(), 34);
    }

    /// Every documented method must exist on the real app (an unknown method answers 501).
    #[tokio::test]
    async fn every_documented_method_is_served_and_old_routes_are_gone() {
        let state = std::sync::Arc::new(crate::state::AppState::new());
        let router = crate::build_hyper_app(state, 1000, 60).await;
        let (addr, _handle) = serve(router, "127.0.0.1:0".parse().unwrap()).await.expect("bind");
        let client = reqwest::Client::new();
        for (name, ..) in METHODS {
            let r = client.post(format!("http://{addr}{}{name}", crate::connect::PREFIX)).json(&json!({})).send().await.unwrap();
            assert_ne!(r.status(), reqwest::StatusCode::NOT_IMPLEMENTED, "{name}");
        }
        for old in ["/api/schemas", "/api/federation/status", "/api/openapi.json", "/api/keys/self-issue"] {
            let r = client.get(format!("http://{addr}{old}")).send().await.unwrap();
            assert_eq!(r.status(), reqwest::StatusCode::NOT_FOUND, "{old}");
        }
        let r = client.get(format!("http://{addr}/openapi.json")).send().await.unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::OK);
    }
}
