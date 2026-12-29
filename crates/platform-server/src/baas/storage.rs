//! Object storage handlers: bucket CRUD, real binary upload/download on disk, public/private
//! access checks, and expiring HMAC-SHA256 signed URLs.

use std::time::Instant;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use platform_db::baas::storage;
use platform_db::crypto::sha256_hex;
use serde::Deserialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::AppState;
use crate::error::ApiError;
use crate::realtime::RealtimeEvent;

use super::{authenticate_project_caller, log_api_request, parse_project};

#[derive(Debug, Deserialize)]
pub struct CreateBucketBody {
    pub name: String,
    #[serde(default)]
    pub public: bool,
    pub max_file_bytes: Option<i64>,
    #[serde(default)]
    pub allowed_mime_types: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateBucketBody {
    pub public: Option<bool>,
    pub max_file_bytes: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct SignUrlBody {
    pub object_path: String,
    /// Expiry in seconds (`10..=604800`, default 3600).
    pub expires_in: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct SignedDownloadQuery {
    pub exp: Option<i64>,
    pub token: Option<String>,
}

fn content_type_from_headers(headers: &HeaderMap, path: &str) -> String {
    if let Some(ct) = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "application/octet-stream")
    {
        return ct.chars().take(120).collect();
    }
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "json" => "application/json",
        "txt" | "md" => "text/plain; charset=utf-8",
        "pdf" => "application/pdf",
        "csv" => "text/csv; charset=utf-8",
        _ => "application/octet-stream",
    }
    .to_owned()
}

async fn store_object_inner(
    state: &AppState,
    bucket: &storage::Bucket,
    object_path: &str,
    headers: &HeaderMap,
    bytes: Bytes,
    owner_id: Option<Uuid>,
) -> Result<storage::FileObject, ApiError> {
    let normalized = storage::normalize_object_path(object_path)?;
    let size_i64 = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
    if size_i64 > bucket.max_file_bytes {
        return Err(ApiError::PayloadTooLarge);
    }
    let content_type = content_type_from_headers(headers, &normalized);
    if !bucket.allowed_mime_types.is_empty()
        && !bucket
            .allowed_mime_types
            .iter()
            .any(|allowed| content_type.starts_with(allowed))
    {
        return Err(ApiError::Unprocessable(format!(
            "content-type {content_type:?} is not allowed in bucket {:?}",
            bucket.name
        )));
    }
    let digest = sha256_hex(&bytes);
    let storage_key = state
        .blobs
        .put(&bucket.project, &bytes)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("blob write failed: {e}")))?;

    let (file, old_key) = match storage::upsert_file(
        &state.db,
        bucket,
        &normalized,
        &content_type,
        size_i64,
        &digest,
        &storage_key,
        owner_id,
    )
    .await
    {
        Ok(res) => res,
        Err(err) => {
            state.blobs.delete(&bucket.project, &storage_key).await;
            return Err(err.into());
        }
    };
    if let Some(old) = old_key {
        state.blobs.delete(&bucket.project, &old).await;
    }
    let event = RealtimeEvent::new(
        &bucket.project,
        format!("storage.{}", bucket.name),
        "upload",
        file.object_path.clone(),
        serde_json::to_value(&file).unwrap_or(Value::Null),
    );
    state.realtime.emit(&state.db, event).await;
    Ok(file)
}

async fn build_download_response(
    state: &AppState,
    file: &storage::FileObject,
) -> Result<Response, ApiError> {
    let bytes = state
        .blobs
        .get(&file.project, &file.storage_key)
        .await
        .map_err(|_| ApiError::NotFound)?;
    let mut response = Response::new(Body::from(bytes));
    let h = response.headers_mut();
    let ct = HeaderValue::from_str(&file.content_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    h.insert(header::CONTENT_TYPE, ct);
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(etag) = HeaderValue::from_str(&format!("\"{}\"", file.sha256)) {
        h.insert(header::ETAG, etag);
    }
    Ok(response)
}

// ---------- Studio Admin Storage Handlers ----------

/// `GET /v1/projects/{project}/buckets`
pub async fn admin_list_buckets(
    State(state): State<AppState>,
    Path(project): Path<String>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let buckets = storage::list_buckets(&state.db, project.as_str()).await?;
    Ok(Json(json!({ "buckets": buckets })).into_response())
}

/// `POST /v1/projects/{project}/buckets`
pub async fn admin_create_bucket(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Json(body): Json<CreateBucketBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let bucket = storage::create_bucket(
        &state.db,
        project.as_str(),
        &body.name,
        body.public,
        body.max_file_bytes,
        body.allowed_mime_types,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(bucket)).into_response())
}

/// `PATCH /v1/projects/{project}/buckets/{bucket}`
pub async fn admin_update_bucket(
    State(state): State<AppState>,
    Path((project, bucket)): Path<(String, String)>,
    Json(body): Json<UpdateBucketBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let updated = storage::update_bucket(
        &state.db,
        project.as_str(),
        &bucket,
        body.public,
        body.max_file_bytes,
    )
    .await?;
    Ok(Json(updated).into_response())
}

/// `DELETE /v1/projects/{project}/buckets/{bucket}`
pub async fn admin_delete_bucket(
    State(state): State<AppState>,
    Path((project, bucket)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let keys = storage::delete_bucket(&state.db, project.as_str(), &bucket).await?;
    for key in keys {
        state.blobs.delete(project.as_str(), &key).await;
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `GET /v1/projects/{project}/buckets/{bucket}/files`
pub async fn admin_list_files(
    State(state): State<AppState>,
    Path((project, bucket)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
    let files = storage::list_files(&state.db, &b).await?;
    Ok(Json(json!({ "bucket": b, "files": files })).into_response())
}

/// `PUT /v1/projects/{project}/buckets/{bucket}/files/{*path}`
pub async fn admin_upload_file(
    State(state): State<AppState>,
    Path((project, bucket, path)): Path<(String, String, String)>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
    let file = store_object_inner(&state, &b, &path, &headers, bytes, None).await?;
    Ok((StatusCode::CREATED, Json(file)).into_response())
}

/// `GET /v1/projects/{project}/buckets/{bucket}/files/{*path}`
pub async fn admin_download_file(
    State(state): State<AppState>,
    Path((project, bucket, path)): Path<(String, String, String)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
    let file = storage::get_file(&state.db, &b, &path).await?;
    build_download_response(&state, &file).await
}

/// `POST /v1/projects/{project}/buckets/{bucket}/sign`
pub async fn admin_sign_url(
    State(state): State<AppState>,
    Path((project, bucket)): Path<(String, String)>,
    Json(body): Json<SignUrlBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
    let file = storage::get_file(&state.db, &b, &body.object_path).await?;
    let ttl = body.expires_in.unwrap_or(3_600).clamp(10, 604_800);
    let exp = OffsetDateTime::now_utc().unix_timestamp() + ttl;
    let token =
        storage::sign_object_url(&state.db, project.as_str(), &b.name, &file.object_path, exp)
            .await?;
    let url = format!(
        "/api/v1/{}/storage/buckets/{}/objects/{}?exp={exp}&token={token}",
        project.as_str(),
        b.name,
        file.object_path
    );
    Ok(Json(json!({ "url": url, "expires_at": exp })).into_response())
}

/// `DELETE /v1/projects/{project}/buckets/{bucket}/files/{*path}`
pub async fn admin_delete_file(
    State(state): State<AppState>,
    Path((project, bucket, path)): Path<(String, String, String)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
    let key = storage::delete_file(&state.db, &b, &path).await?;
    state.blobs.delete(project.as_str(), &key).await;
    let event = RealtimeEvent::new(
        project.as_str(),
        format!("storage.{}", b.name),
        "delete",
        path,
        json!({ "bucket": b.name }),
    );
    state.realtime.emit(&state.db, event).await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ---------- App Data Plane Storage Handlers ----------

/// `GET /api/v1/{project}/storage/buckets/{bucket}/objects`
pub async fn api_list_objects(
    State(state): State<AppState>,
    Path((project, bucket)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
    if !b.public && !caller.is_service_role() && caller.user.is_none() {
        return Err(ApiError::Forbidden(
            "private bucket requires an authenticated user or service_role key".to_owned(),
        ));
    }
    let files = storage::list_files(&state.db, &b).await?;
    log_api_request(
        &state,
        project.as_str(),
        "GET",
        &format!("/storage/buckets/{bucket}/objects"),
        StatusCode::OK,
        started,
        Some(&caller),
    )
    .await;
    Ok(Json(json!({ "bucket": b.name, "files": files })).into_response())
}

/// `PUT /api/v1/{project}/storage/buckets/{bucket}/objects/{*path}`
pub async fn api_upload_object(
    State(state): State<AppState>,
    Path((project, bucket, path)): Path<(String, String, String)>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    if !caller.is_service_role() && caller.user.is_none() {
        return Err(ApiError::Forbidden(
            "uploading files requires an authenticated user or service_role key".to_owned(),
        ));
    }
    let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
    let owner_id = caller.user.as_ref().map(|u| u.id);
    let file = store_object_inner(&state, &b, &path, &headers, bytes, owner_id).await?;
    log_api_request(
        &state,
        project.as_str(),
        "PUT",
        &format!("/storage/buckets/{bucket}/objects/{path}"),
        StatusCode::CREATED,
        started,
        Some(&caller),
    )
    .await;
    Ok((StatusCode::CREATED, Json(file)).into_response())
}

/// `GET /api/v1/{project}/storage/buckets/{bucket}/objects/{*path}`
/// Allows public buckets without credentials, signed expiring URLs (`?exp=&token=`), or
/// authenticated callers (`service_role` or end-user JWT).
pub async fn api_download_object(
    State(state): State<AppState>,
    Path((project, bucket, path)): Path<(String, String, String)>,
    headers: HeaderMap,
    Query(query): Query<SignedDownloadQuery>,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
    let file = storage::get_file(&state.db, &b, &path).await?;

    let mut caller_for_log = None;
    if !b.public {
        let signed_ok = if let (Some(exp), Some(tok)) = (query.exp, query.token.as_deref()) {
            storage::verify_signed_object_url(
                &state.db,
                project.as_str(),
                &b.name,
                &file.object_path,
                exp,
                tok,
            )
            .await?
        } else {
            false
        };
        if !signed_ok {
            let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
            if !caller.is_service_role() && caller.user.is_none() {
                return Err(ApiError::Forbidden(
                    "private bucket requires signed URL, authenticated user, or service_role key"
                        .to_owned(),
                ));
            }
            caller_for_log = Some(caller);
        }
    }

    let response = build_download_response(&state, &file).await?;
    log_api_request(
        &state,
        project.as_str(),
        "GET",
        &format!("/storage/buckets/{bucket}/objects/{path}"),
        StatusCode::OK,
        started,
        caller_for_log.as_ref(),
    )
    .await;
    Ok(response)
}

/// `POST /api/v1/{project}/storage/buckets/{bucket}/sign`
pub async fn api_sign_url(
    State(state): State<AppState>,
    Path((project, bucket)): Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<SignUrlBody>,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    if !caller.is_service_role() && caller.user.is_none() {
        return Err(ApiError::Forbidden(
            "signing URLs requires an authenticated user or service_role key".to_owned(),
        ));
    }
    let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
    let file = storage::get_file(&state.db, &b, &body.object_path).await?;
    let ttl = body.expires_in.unwrap_or(3_600).clamp(10, 604_800);
    let exp = OffsetDateTime::now_utc().unix_timestamp() + ttl;
    let token =
        storage::sign_object_url(&state.db, project.as_str(), &b.name, &file.object_path, exp)
            .await?;
    let url = format!(
        "/api/v1/{}/storage/buckets/{}/objects/{}?exp={exp}&token={token}",
        project.as_str(),
        b.name,
        file.object_path
    );
    log_api_request(
        &state,
        project.as_str(),
        "POST",
        &format!("/storage/buckets/{bucket}/sign"),
        StatusCode::OK,
        started,
        Some(&caller),
    )
    .await;
    Ok(Json(json!({ "url": url, "expires_at": exp })).into_response())
}

/// `DELETE /api/v1/{project}/storage/buckets/{bucket}/objects/{*path}`
pub async fn api_delete_object(
    State(state): State<AppState>,
    Path((project, bucket, path)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    if !caller.is_service_role() {
        let Some(ref user) = caller.user else {
            return Err(ApiError::Forbidden(
                "deleting files requires an authenticated owner or service_role key".to_owned(),
            ));
        };
        let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
        let existing = storage::get_file(&state.db, &b, &path).await?;
        if existing.owner_id != Some(user.id) {
            return Err(ApiError::Forbidden(
                "only the file owner or service_role can delete this file".to_owned(),
            ));
        }
    }
    let b = storage::get_bucket(&state.db, project.as_str(), &bucket).await?;
    let key = storage::delete_file(&state.db, &b, &path).await?;
    state.blobs.delete(project.as_str(), &key).await;
    let event = RealtimeEvent::new(
        project.as_str(),
        format!("storage.{}", b.name),
        "delete",
        path.clone(),
        json!({ "bucket": b.name }),
    );
    state.realtime.emit(&state.db, event).await;
    log_api_request(
        &state,
        project.as_str(),
        "DELETE",
        &format!("/storage/buckets/{bucket}/objects/{path}"),
        StatusCode::NO_CONTENT,
        started,
        Some(&caller),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}
