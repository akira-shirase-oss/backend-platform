//! Per-project end-user authentication handlers (App Data Plane + Studio Admin).

use std::time::Instant;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use platform_db::baas::auth;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::AppState;
use crate::error::ApiError;
use crate::realtime::RealtimeEvent;

use super::{authenticate_project_caller, log_api_request, parse_project};

#[derive(Debug, Deserialize)]
pub struct SignupBody {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct LoginBody {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct RefreshBody {
    pub refresh_token: String,
}

#[derive(Debug, Deserialize)]
pub struct AdminCreateUserBody {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email_verified: bool,
}

#[derive(Debug, Deserialize)]
pub struct AdminUpdateUserBody {
    pub disabled: Option<bool>,
    pub email_verified: Option<bool>,
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UserListQuery {
    pub search: Option<String>,
    pub limit: Option<i64>,
}

fn user_agent(headers: &HeaderMap) -> &str {
    headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

// ---------- App Data Plane Auth Endpoints ----------

/// `POST /api/v1/{project}/auth/signup`
pub async fn api_signup(
    State(state): State<AppState>,
    Path(project): Path<String>,
    headers: HeaderMap,
    Json(body): Json<SignupBody>,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let session = auth::signup_user(
        &state.db,
        project.as_str(),
        &body.email,
        &body.password,
        &body.name,
        user_agent(&headers),
    )
    .await?;
    let event = RealtimeEvent::new(
        project.as_str(),
        "auth.users",
        "signup",
        session.user.id.to_string(),
        serde_json::to_value(&session.user).unwrap_or(Value::Null),
    );
    state.realtime.emit(&state.db, event).await;
    log_api_request(
        &state,
        project.as_str(),
        "POST",
        "/auth/signup",
        StatusCode::CREATED,
        started,
        Some(&caller),
    )
    .await;
    Ok((StatusCode::CREATED, Json(session)).into_response())
}

/// `POST /api/v1/{project}/auth/login`
pub async fn api_login(
    State(state): State<AppState>,
    Path(project): Path<String>,
    headers: HeaderMap,
    Json(body): Json<LoginBody>,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let session = auth::login_user(
        &state.db,
        project.as_str(),
        &body.email,
        &body.password,
        user_agent(&headers),
    )
    .await?;
    let event = RealtimeEvent::new(
        project.as_str(),
        "auth.users",
        "login",
        session.user.id.to_string(),
        json!({ "id": session.user.id, "email": session.user.email }),
    );
    state.realtime.emit(&state.db, event).await;
    log_api_request(
        &state,
        project.as_str(),
        "POST",
        "/auth/login",
        StatusCode::OK,
        started,
        Some(&caller),
    )
    .await;
    Ok(Json(session).into_response())
}

/// `POST /api/v1/{project}/auth/refresh`
pub async fn api_refresh(
    State(state): State<AppState>,
    Path(project): Path<String>,
    headers: HeaderMap,
    Json(body): Json<RefreshBody>,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let session = auth::refresh_session(
        &state.db,
        project.as_str(),
        &body.refresh_token,
        user_agent(&headers),
    )
    .await?;
    log_api_request(
        &state,
        project.as_str(),
        "POST",
        "/auth/refresh",
        StatusCode::OK,
        started,
        Some(&caller),
    )
    .await;
    Ok(Json(session).into_response())
}

/// `POST /api/v1/{project}/auth/logout`
pub async fn api_logout(
    State(state): State<AppState>,
    Path(project): Path<String>,
    headers: HeaderMap,
    Json(body): Json<RefreshBody>,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    auth::logout_session(&state.db, project.as_str(), &body.refresh_token).await?;
    log_api_request(
        &state,
        project.as_str(),
        "POST",
        "/auth/logout",
        StatusCode::NO_CONTENT,
        started,
        Some(&caller),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `GET /api/v1/{project}/auth/me`
pub async fn api_me(
    State(state): State<AppState>,
    Path(project): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let Some(user) = caller.user.clone() else {
        log_api_request(
            &state,
            project.as_str(),
            "GET",
            "/auth/me",
            StatusCode::UNAUTHORIZED,
            started,
            Some(&caller),
        )
        .await;
        return Err(ApiError::Unauthorized);
    };
    log_api_request(
        &state,
        project.as_str(),
        "GET",
        "/auth/me",
        StatusCode::OK,
        started,
        Some(&caller),
    )
    .await;
    Ok(Json(json!({ "user": user })).into_response())
}

// ---------- Studio Admin User Management ----------

/// `GET /v1/projects/{project}/users`
pub async fn admin_list_users(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Query(query): Query<UserListQuery>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let users = auth::list_users(
        &state.db,
        project.as_str(),
        query.search.as_deref(),
        query.limit.unwrap_or(100),
    )
    .await?;
    Ok(Json(json!({ "users": users })).into_response())
}

/// `POST /v1/projects/{project}/users`
pub async fn admin_create_user(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Json(body): Json<AdminCreateUserBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let user = auth::admin_create_user(
        &state.db,
        project.as_str(),
        &body.email,
        &body.password,
        &body.name,
        body.email_verified,
    )
    .await?;
    let event = RealtimeEvent::new(
        project.as_str(),
        "auth.users",
        "create",
        user.id.to_string(),
        serde_json::to_value(&user).unwrap_or(Value::Null),
    );
    state.realtime.emit(&state.db, event).await;
    Ok((StatusCode::CREATED, Json(user)).into_response())
}

/// `PATCH /v1/projects/{project}/users/{id}`
pub async fn admin_update_user(
    State(state): State<AppState>,
    Path((project, id)): Path<(String, Uuid)>,
    Json(body): Json<AdminUpdateUserBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let user = auth::admin_update_user(
        &state.db,
        project.as_str(),
        id,
        body.disabled,
        body.email_verified,
        body.name.as_deref(),
    )
    .await?;
    Ok(Json(user).into_response())
}

/// `POST /v1/projects/{project}/users/{id}/revoke-sessions`
pub async fn admin_revoke_sessions(
    State(state): State<AppState>,
    Path((project, id)): Path<(String, Uuid)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let revoked = auth::revoke_user_sessions(&state.db, project.as_str(), id).await?;
    Ok(Json(json!({ "revoked_sessions": revoked })).into_response())
}

/// `DELETE /v1/projects/{project}/users/{id}`
pub async fn admin_delete_user(
    State(state): State<AppState>,
    Path((project, id)): Path<(String, Uuid)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    auth::admin_delete_user(&state.db, project.as_str(), id).await?;
    let event = RealtimeEvent::new(
        project.as_str(),
        "auth.users",
        "delete",
        id.to_string(),
        json!({ "id": id }),
    );
    state.realtime.emit(&state.db, event).await;
    Ok(StatusCode::NO_CONTENT.into_response())
}
