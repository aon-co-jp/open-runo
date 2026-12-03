# Connect API (`POST /open_runo.admin.Admin/<Method>`)

**日本語**: 版なし(Versionless)の単純呼び出しです。`content-type: application/json` の POST だけを受け付けます。認証は `x-api-key` かセッションで、旧 REST と同じ処理・同じ権限です。旧経路の `:名前` とクエリは、JSON の項目として渡します。残りの項目が本文です。失敗は `{"code","message"}` と対応する HTTP 状態で返ります。**旧 REST 経路は CLI と画面の移行後に削除する予定で、まだ残っています。** 対象外(規格で形が決まるもの): SCIM、ACME、`/mcp`、ヘルスチェック、静的ファイル、SSE / WebSocket、ファイルのアップロード(multipart)。

**English**: Versionless unary calls. Only `POST` with `content-type: application/json` is accepted. Auth is `x-api-key` or a session, using the same handlers and scopes as the old REST routes. Old `:name` path values and query values are JSON fields; the remaining fields form the body. Errors are `{"code","message"}` with a matching HTTP status. **The old REST routes still exist and will be removed after the CLI and web UI have moved.** Out of scope (shape fixed by a standard or transport): SCIM, ACME, `/mcp`, health checks, static files, SSE / WebSocket and multipart uploads.

| Method | path fields | query fields | replaces |
|---|---|---|---|
| `SelfIssueKey` | — | — | `POST /api/keys/self-issue` |
| `SessionLogin` | — | — | `POST /api/session/login` |
| `SessionLogout` | — | — | `POST /api/session/logout` |
| `RegisterSchema` | — | — | `POST /api/schemas` |
| `GetSchema` | service | stage, namespace | `GET /api/schemas/:service` |
| `GetSchemaHistory` | service | namespace | `GET /api/schemas/:service/history` |
| `ComposeSchemas` | — | — | `POST /api/federation/compose` |
| `FederationStatus` | — | — | `GET /api/federation/status` |
| `AiRoute` | — | — | `POST /api/ai/route` |
| `DbStatus` | — | — | `GET /api/db/status` |
| `DbRouting` | — | — | `GET /api/db/routing` |
| `DbList` | table | — | `GET /api/db/:table` |
| `DbGet` | table, key | — | `GET /api/db/:table/:key` |
| `DbGetAtCommit` | table, key, commit_id | — | `GET /api/db/:table/:key/at/:commit_id` |
| `DbPut` | table, key | — | `PUT /api/db/:table/:key` |
| `DbDelete` | table, key | — | `DELETE /api/db/:table/:key` |
| `CachePurge` | — | — | `POST /api/cache/purge` |
| `CachePurgeAll` | — | — | `POST /api/cache/purge-all` |
| `CacheAiStats` | — | — | `GET /api/cache/ai-stats` |
| `BackupExport` | — | — | `POST /api/backup/export` |
| `BackupImport` | — | — | `POST /api/backup/import` |
| `BackupRestoreLatest` | — | — | `POST /api/backup/restore-latest` |
| `MigrateExportSql` | — | — | `POST /api/migrate/export-sql` |
| `MigrateExportCsv` | — | — | `POST /api/migrate/export-csv` |
| `IntegrityCheck` | — | — | `POST /api/integrity/check` |
| `RegisterPersistedQuery` | — | — | `POST /api/persisted-queries` |
| `GetPersistedQuery` | hash | — | `GET /api/persisted-queries/:hash` |
| `UpsertFeatureFlag` | — | — | `POST /api/feature-flags` |
| `ListFeatureFlags` | — | — | `GET /api/feature-flags` |
| `GetFeatureFlag` | name | — | `GET /api/feature-flags/:name` |
| `DeleteFeatureFlag` | name | — | `DELETE /api/feature-flags/:name` |
| `EvaluateFeatureFlag` | name | bucket_key | `GET /api/feature-flags/:name/evaluate` |
| `RequestsPerMonth` | — | — | `GET /api/analytics/requests-per-month` |
| `OperationsSummary` | — | — | `GET /api/analytics/operations` |

```
curl -X POST http://localhost:8080/open_runo.admin.Admin/DbGet -H 'content-type: application/json' -H "x-api-key: $KEY" -d '{"table":"schemas","key":"a"}'
```
