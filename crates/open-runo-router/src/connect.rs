//! Connect (unary, JSON) entrance: `POST /open_runo.admin.Admin/<Method>`.
//!
//! Versionless, and POST only. Each method hands the request to the same handler that backs the legacy
//! REST route, so authentication, scopes and validation are shared. Path and query values of the old
//! route are ordinary JSON fields here; the remaining fields form the handler's JSON body.

use crate::hyper_compat::{fixed_body, json_response, Handler, Params, Request, Response};
use bytes::Bytes;
use http_body_util::{BodyExt, Limited};
use hyper::{header, Method, StatusCode, Uri};
use std::collections::HashMap;
use std::sync::Arc;

pub const PREFIX: &str = "/open_runo.admin.Admin/";
const MAX_BODY: usize = 8 * 1024 * 1024;

pub struct Rpc {
    pub name: &'static str,
    /// Method the underlying handler expects (it drives scope and CSRF checks).
    pub method: Method,
    pub path_fields: &'static [&'static str],
    pub query_fields: &'static [&'static str],
    pub handler: Handler,
}

fn error(status: StatusCode, message: &str) -> Response {
    let code = match status {
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => "invalid_argument",
        StatusCode::UNAUTHORIZED => "unauthenticated",
        StatusCode::FORBIDDEN => "permission_denied",
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::CONFLICT => "already_exists",
        StatusCode::TOO_MANY_REQUESTS => "resource_exhausted",
        StatusCode::NOT_IMPLEMENTED => "unimplemented",
        StatusCode::SERVICE_UNAVAILABLE => "unavailable",
        StatusCode::PAYLOAD_TOO_LARGE => "resource_exhausted",
        StatusCode::UNSUPPORTED_MEDIA_TYPE => "invalid_argument",
        _ => "internal",
    };
    json_response(status, &serde_json::json!({ "code": code, "message": message }))
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn text(v: &serde_json::Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

async fn call(rpc: &Rpc, req: Request) -> Response {
    let json_type = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("application/json"));
    if !json_type {
        return error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "content-type must be application/json");
    }
    let (mut parts, body) = req.into_parts();
    let Ok(collected) = Limited::new(body, MAX_BODY).collect().await else {
        return error(StatusCode::PAYLOAD_TOO_LARGE, "request body too large or unreadable");
    };
    let Ok(mut fields) =
        serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&collected.to_bytes())
    else {
        return error(StatusCode::BAD_REQUEST, "request body must be a JSON object");
    };

    let mut params = HashMap::new();
    for name in rpc.path_fields {
        match fields.remove(*name).map(|v| text(&v)) {
            Some(v) if !v.is_empty() => params.insert((*name).to_string(), v),
            _ => return error(StatusCode::BAD_REQUEST, &format!("missing field '{name}'")),
        };
    }
    let query: Vec<String> = rpc
        .query_fields
        .iter()
        .filter_map(|name| {
            let v = fields.remove(*name)?;
            (!v.is_null()).then(|| format!("{name}={}", encode(&text(&v))))
        })
        .collect();
    let path = if query.is_empty() { "/".to_string() } else { format!("/?{}", query.join("&")) };
    let Ok(uri) = path.parse::<Uri>() else {
        return error(StatusCode::BAD_REQUEST, "invalid field value");
    };
    parts.uri = uri;
    parts.method = rpc.method.clone();
    parts.headers.remove(header::CONTENT_LENGTH);

    let body = fixed_body(Bytes::from(serde_json::Value::Object(fields).to_string()))
        .map_err(|never| match never {})
        .boxed();
    let resp = (rpc.handler)(Request::from_parts(parts, body), Params(params)).await;

    let status = resp.status();
    if status.is_success() {
        return resp;
    }
    let message = match resp.into_body().collect().await {
        Ok(b) => serde_json::from_slice::<serde_json::Value>(&b.to_bytes())
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string)),
        Err(never) => match never {},
    };
    error(status, message.as_deref().unwrap_or_else(|| status.canonical_reason().unwrap_or("error")))
}

/// One handler for `POST /open_runo.admin.Admin/:method`.
pub fn handler(rpcs: Vec<Rpc>) -> Handler {
    let rpcs: Arc<HashMap<&'static str, Rpc>> = Arc::new(rpcs.into_iter().map(|r| (r.name, r)).collect());
    Arc::new(move |req, params| {
        let rpcs = Arc::clone(&rpcs);
        Box::pin(async move {
            match params.get("method").and_then(|m| rpcs.get(m)) {
                Some(rpc) => call(rpc, req).await,
                None => error(StatusCode::NOT_IMPLEMENTED, "unknown method"),
            }
        })
    })
}
