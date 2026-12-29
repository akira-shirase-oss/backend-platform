//! `BaaS` HTTP handlers for both the Studio Admin API (`/v1/projects/{project}/...`)
//! and the App Data Plane API (`/api/v1/{project}/...`).

pub mod auth;
pub mod data;
pub mod storage;

use std::time::Instant;

use axum::Json;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use platform_db::baas::auth::EndUser;
use platform_db::baas::collections::RuleLevel;
use platform_db::baas::webhooks;
use platform_db::baas::{self, ApiKeyRole};
use platform_domain::ProjectId;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::error::ApiError;
use crate::realtime::{RealtimeEvent, sse_response};

/// Resolved caller on the App Data Plane (`/api/v1/{project}/*`).
#[derive(Debug, Clone)]
pub struct ProjectCaller {
    pub project: String,
    pub key_role: ApiKeyRole,
    pub user: Option<EndUser>,
}

impl ProjectCaller {
    /// True when the caller authenticated with a `service_role` key (bypasses RLS).
    pub const fn is_service_role(&self) -> bool {
        matches!(self.key_role, ApiKeyRole::ServiceRole)
    }

    /// Role string recorded in `baas_request_logs`.
    pub const fn log_role(&self) -> &'static str {
        match self.key_role {
            ApiKeyRole::ServiceRole => "service_role",
            ApiKeyRole::Anon => {
                if self.user.is_some() {
                    "authenticated"
                } else {
                    "anon"
                }
            }
        }
    }

    /// Evaluates a collection RLS `rule`. Returns `Ok(owner_filter)` where `Some(uid)` means
    /// the query/mutation must be scoped to rows owned by `uid`.
    pub fn check_rule(&self, rule: RuleLevel) -> Result<Option<Uuid>, ApiError> {
        if self.is_service_role() {
            return Ok(None);
        }
        match rule {
            RuleLevel::Public => Ok(None),
            RuleLevel::Authenticated => {
                if self.user.is_some() {
                    Ok(None)
                } else {
                    Err(ApiError::Forbidden(
                        "this table requires an authenticated user JWT".to_owned(),
                    ))
                }
            }
            RuleLevel::Owner => {
                if let Some(ref user) = self.user {
                    Ok(Some(user.id))
                } else {
                    Err(ApiError::Forbidden(
                        "this table requires an authenticated owner JWT".to_owned(),
                    ))
                }
            }
            RuleLevel::ServiceRole => Err(ApiError::Forbidden(
                "this action requires a service_role API key".to_owned(),
            )),
        }
    }
}

/// Parses and validates a project path parameter.
pub fn parse_project(raw: &str) -> Result<ProjectId, ApiError> {
    ProjectId::parse(raw).map_err(|e| ApiError::Invalid(e.to_string()))
}

fn extract_api_key(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("x-api-key")
        .or_else(|| headers.get("apikey"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn extract_bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| raw.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Authenticates an App Data Plane request via `X-API-Key` (or `apikey`) plus optional end-user
/// `Authorization: Bearer <jwt>`.
pub async fn authenticate_project_caller(
    state: &AppState,
    project: &str,
    headers: &HeaderMap,
) -> Result<ProjectCaller, ApiError> {
    let raw_key = extract_api_key(headers).ok_or(ApiError::Unauthorized)?;
    let verified = baas::verify_api_key(&state.db, project, raw_key)
        .await?
        .ok_or(ApiError::Unauthorized)?;

    let user = if let Some(bearer) = extract_bearer(headers) {
        baas::auth::verify_user_jwt(&state.db, project, bearer).await?
    } else {
        None
    };

    Ok(ProjectCaller {
        project: verified.project,
        key_role: verified.role,
        user,
    })
}

/// Logs an App Data Plane request into the append-only `baas_request_logs` table.
pub async fn log_api_request(
    state: &AppState,
    project: &str,
    method: &str,
    path: &str,
    status: StatusCode,
    started: Instant,
    caller: Option<&ProjectCaller>,
) {
    let role = caller.map_or("anonymous", ProjectCaller::log_role);
    let user_id = caller.and_then(|c| c.user.as_ref().map(|u| u.id));
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    if let Err(err) = webhooks::record_request_log(
        &state.db,
        project,
        method,
        path,
        status.as_u16(),
        latency_ms,
        role,
        user_id,
    )
    .await
    {
        tracing::debug!(error = %err, "request log insert skipped");
    }
}

/// Adds permissive CORS headers on App Data Plane routes (`/api/v1/*`) so frontend apps and
/// the TypeScript SDK can call the platform directly from browsers.
pub async fn api_cors(request: Request, next: Next) -> Response {
    if request.method() == Method::OPTIONS {
        let mut resp = StatusCode::NO_CONTENT.into_response();
        apply_cors_headers(&mut resp);
        return resp;
    }
    let mut resp = next.run(request).await;
    apply_cors_headers(&mut resp);
    resp
}

fn apply_cors_headers(resp: &mut Response) {
    let h = resp.headers_mut();
    h.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE, OPTIONS"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Authorization, Content-Type, X-API-Key, apikey"),
    );
    h.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("86400"),
    );
}

// ---------- Studio Admin: Overview, Settings, API Keys, Webhooks, Logs, Realtime ----------

/// `GET /v1/projects/{project}/overview`
pub async fn admin_overview(
    State(state): State<AppState>,
    Path(project): Path<String>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let overview = baas::project_overview(&state.db, project.as_str()).await?;
    Ok(Json(overview).into_response())
}

#[derive(Debug, Deserialize)]
pub struct UpdateSettingsBody {
    pub allow_signup: bool,
    #[serde(default)]
    pub site_url: String,
}

/// `PATCH /v1/projects/{project}/settings`
pub async fn admin_update_settings(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Json(body): Json<UpdateSettingsBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let settings = baas::update_settings(
        &state.db,
        project.as_str(),
        body.allow_signup,
        &body.site_url,
    )
    .await?;
    Ok(Json(settings).into_response())
}

/// `GET /v1/projects/{project}/keys`
pub async fn admin_list_keys(
    State(state): State<AppState>,
    Path(project): Path<String>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let _ = baas::ensure_project_baas(&state.db, project.as_str(), &[]).await?;
    let keys = baas::list_api_keys(&state.db, project.as_str()).await?;
    Ok(Json(json!({ "keys": keys })).into_response())
}

#[derive(Debug, Deserialize)]
pub struct CreateKeyBody {
    pub name: String,
    pub role: ApiKeyRole,
}

/// `POST /v1/projects/{project}/keys`
pub async fn admin_create_key(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Json(body): Json<CreateKeyBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let created = baas::create_api_key(&state.db, project.as_str(), &body.name, body.role).await?;
    Ok((StatusCode::CREATED, Json(created)).into_response())
}

/// `DELETE /v1/projects/{project}/keys/{key_id}`
pub async fn admin_revoke_key(
    State(state): State<AppState>,
    Path((project, key_id)): Path<(String, Uuid)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    baas::revoke_api_key(&state.db, project.as_str(), key_id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `GET /v1/projects/{project}/webhooks`
pub async fn admin_list_webhooks(
    State(state): State<AppState>,
    Path(project): Path<String>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let items = webhooks::list_webhooks(&state.db, project.as_str()).await?;
    Ok(Json(json!({ "webhooks": items })).into_response())
}

#[derive(Debug, Deserialize)]
pub struct CreateWebhookBody {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub events: Vec<String>,
}

/// `POST /v1/projects/{project}/webhooks`
pub async fn admin_create_webhook(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Json(body): Json<CreateWebhookBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let (webhook, secret) = webhooks::create_webhook(
        &state.db,
        project.as_str(),
        &body.name,
        &body.url,
        body.events,
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "webhook": webhook, "signing_secret": secret })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
pub struct ToggleWebhookBody {
    pub enabled: bool,
}

/// `PATCH /v1/projects/{project}/webhooks/{id}`
pub async fn admin_toggle_webhook(
    State(state): State<AppState>,
    Path((project, id)): Path<(String, Uuid)>,
    Json(body): Json<ToggleWebhookBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let hook =
        webhooks::update_webhook_enabled(&state.db, project.as_str(), id, body.enabled).await?;
    Ok(Json(hook).into_response())
}

/// `DELETE /v1/projects/{project}/webhooks/{id}`
pub async fn admin_delete_webhook(
    State(state): State<AppState>,
    Path((project, id)): Path<(String, Uuid)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    webhooks::delete_webhook(&state.db, project.as_str(), id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /v1/projects/{project}/webhooks/test`
pub async fn admin_test_webhook(
    State(state): State<AppState>,
    Path(project): Path<String>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let event = RealtimeEvent::new(
        project.as_str(),
        "system.webhook",
        "test",
        Uuid::now_v7().to_string(),
        json!({ "message": "Synthetic test event from Backend Platform Studio" }),
    );
    state.realtime.emit(&state.db, event.clone()).await;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "enqueued_event": event })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
pub struct LimitQuery {
    pub limit: Option<i64>,
}

/// `GET /v1/projects/{project}/webhooks/deliveries`
pub async fn admin_list_deliveries(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Query(query): Query<LimitQuery>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let deliveries =
        webhooks::list_deliveries(&state.db, project.as_str(), query.limit.unwrap_or(50)).await?;
    Ok(Json(json!({ "deliveries": deliveries })).into_response())
}

/// `GET /v1/projects/{project}/logs`
pub async fn admin_list_logs(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Query(query): Query<LimitQuery>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let logs = webhooks::list_request_logs(&state.db, project.as_str(), query.limit.unwrap_or(100))
        .await?;
    Ok(Json(json!({ "logs": logs })).into_response())
}

#[derive(Debug, Deserialize)]
pub struct RealtimeQuery {
    pub topic: Option<String>,
    pub apikey: Option<String>,
}

/// `GET /v1/projects/{project}/realtime` (Studio admin SSE stream)
pub async fn admin_realtime(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Query(query): Query<RealtimeQuery>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let rx = state.realtime.subscribe(project.as_str());
    let filter = query.topic.unwrap_or_else(|| "*".to_owned());
    Ok(sse_response(rx, project.as_str().to_owned(), filter))
}

/// `GET /api/v1/{project}/realtime` (App Data Plane SSE stream, authenticates via `X-API-Key`
/// header or `?apikey=` query parameter for browser `EventSource`).
pub async fn api_realtime(
    State(state): State<AppState>,
    Path(project): Path<String>,
    headers: HeaderMap,
    Query(query): Query<RealtimeQuery>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let key = extract_api_key(&headers)
        .map(str::to_owned)
        .or_else(|| query.apikey.clone())
        .ok_or(ApiError::Unauthorized)?;
    let verified = baas::verify_api_key(&state.db, project.as_str(), &key)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let _ = verified;
    let rx = state.realtime.subscribe(project.as_str());
    let filter = query.topic.unwrap_or_else(|| "*".to_owned());
    Ok(sse_response(rx, project.as_str().to_owned(), filter))
}
