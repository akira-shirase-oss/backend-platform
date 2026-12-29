//! Table (collection) schema management, auto-generated REST CRUD with Row-Level Security,
//! and real PostgreSQL read-only SQL Editor execution.

use std::time::Instant;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use platform_db::baas::collections::{self, CollectionRules, ColumnDef, RecordQuery, RuleLevel};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::AppState;
use crate::error::ApiError;
use crate::realtime::RealtimeEvent;

use super::{authenticate_project_caller, log_api_request, parse_project};

#[derive(Debug, Deserialize)]
pub struct CreateTableBody {
    pub name: String,
    pub columns: Vec<ColumnDef>,
    #[serde(default)]
    pub rules: CollectionRules,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTableBody {
    pub columns: Vec<ColumnDef>,
    pub rules: CollectionRules,
}

#[derive(Debug, Deserialize)]
pub struct RowListQuery {
    /// Optional `column:value` exact filter.
    pub filter: Option<String>,
    pub search: Option<String>,
    pub sort: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct SqlQueryBody {
    pub sql: String,
}

fn build_record_query(q: &RowListQuery, owner_filter: Option<Uuid>) -> RecordQuery {
    let (filter_col, filter_val) = q
        .filter
        .as_deref()
        .and_then(|raw| raw.split_once(':'))
        .map_or((None, None), |(c, v)| {
            (Some(c.to_owned()), Some(v.to_owned()))
        });
    RecordQuery {
        owner_filter,
        filter_col,
        filter_val,
        search: q.search.clone(),
        limit: q.limit.unwrap_or(50),
        offset: q.offset.unwrap_or(0),
        ascending: matches!(q.sort.as_deref(), Some("asc")),
    }
}

// ---------- Studio Admin Table / Row / SQL handlers ----------

/// `GET /v1/projects/{project}/tables`
pub async fn admin_list_tables(
    State(state): State<AppState>,
    Path(project): Path<String>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let tables = collections::list_collections(&state.db, project.as_str()).await?;
    Ok(Json(json!({ "tables": tables })).into_response())
}

/// `POST /v1/projects/{project}/tables`
pub async fn admin_create_table(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Json(body): Json<CreateTableBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let table = collections::create_collection(
        &state.db,
        project.as_str(),
        &body.name,
        body.columns,
        body.rules,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(table)).into_response())
}

/// `GET /v1/projects/{project}/tables/{table}`
pub async fn admin_get_table(
    State(state): State<AppState>,
    Path((project, table)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let col = collections::get_collection(&state.db, project.as_str(), &table).await?;
    Ok(Json(col).into_response())
}

/// `PUT /v1/projects/{project}/tables/{table}`
pub async fn admin_update_table(
    State(state): State<AppState>,
    Path((project, table)): Path<(String, String)>,
    Json(body): Json<UpdateTableBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let updated = collections::update_collection(
        &state.db,
        project.as_str(),
        &table,
        body.columns,
        body.rules,
    )
    .await?;
    Ok(Json(updated).into_response())
}

/// `DELETE /v1/projects/{project}/tables/{table}`
pub async fn admin_delete_table(
    State(state): State<AppState>,
    Path((project, table)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    collections::delete_collection(&state.db, project.as_str(), &table).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `GET /v1/projects/{project}/tables/{table}/rows`
pub async fn admin_list_rows(
    State(state): State<AppState>,
    Path((project, table)): Path<(String, String)>,
    Query(query): Query<RowListQuery>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let col = collections::get_collection(&state.db, project.as_str(), &table).await?;
    let rows =
        collections::list_records(&state.db, &col, &build_record_query(&query, None)).await?;
    Ok(Json(json!({ "table": col.name, "rows": rows })).into_response())
}

/// `POST /v1/projects/{project}/tables/{table}/rows`
pub async fn admin_insert_row(
    State(state): State<AppState>,
    Path((project, table)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let col = collections::get_collection(&state.db, project.as_str(), &table).await?;
    let data = body.get("data").unwrap_or(&body);
    let row = collections::insert_record(&state.db, &col, None, data).await?;
    let event = RealtimeEvent::new(
        project.as_str(),
        format!("db.{}", col.name),
        "insert",
        row.id.to_string(),
        serde_json::to_value(&row).unwrap_or(Value::Null),
    );
    state.realtime.emit(&state.db, event).await;
    Ok((StatusCode::CREATED, Json(row)).into_response())
}

/// `PATCH /v1/projects/{project}/tables/{table}/rows/{id}`
pub async fn admin_update_row(
    State(state): State<AppState>,
    Path((project, table, id)): Path<(String, String, Uuid)>,
    Json(body): Json<Value>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let col = collections::get_collection(&state.db, project.as_str(), &table).await?;
    let data = body.get("data").unwrap_or(&body);
    let row = collections::update_record(&state.db, &col, id, None, data).await?;
    let event = RealtimeEvent::new(
        project.as_str(),
        format!("db.{}", col.name),
        "update",
        row.id.to_string(),
        serde_json::to_value(&row).unwrap_or(Value::Null),
    );
    state.realtime.emit(&state.db, event).await;
    Ok(Json(row).into_response())
}

/// `DELETE /v1/projects/{project}/tables/{table}/rows/{id}`
pub async fn admin_delete_row(
    State(state): State<AppState>,
    Path((project, table, id)): Path<(String, String, Uuid)>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let col = collections::get_collection(&state.db, project.as_str(), &table).await?;
    collections::delete_record(&state.db, &col, id, None).await?;
    let event = RealtimeEvent::new(
        project.as_str(),
        format!("db.{}", col.name),
        "delete",
        id.to_string(),
        json!({ "id": id, "table": col.name }),
    );
    state.realtime.emit(&state.db, event).await;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /v1/projects/{project}/sql`
pub async fn admin_run_sql(
    State(state): State<AppState>,
    Path(project): Path<String>,
    Json(body): Json<SqlQueryBody>,
) -> Result<Response, ApiError> {
    let project = parse_project(&project)?;
    let result = collections::run_project_sql(&state.db, project.as_str(), &body.sql).await?;
    Ok(Json(result).into_response())
}

// ---------- App Data Plane Auto-REST CRUD (with RLS & Request Logs) ----------

/// `GET /api/v1/{project}/tables`
pub async fn api_list_tables(
    State(state): State<AppState>,
    Path(project): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let all = collections::list_collections(&state.db, project.as_str()).await?;
    let visible: Vec<_> = all
        .into_iter()
        .filter(|t| caller.is_service_role() || t.rules.list != RuleLevel::ServiceRole)
        .collect();
    log_api_request(
        &state,
        project.as_str(),
        "GET",
        "/tables",
        StatusCode::OK,
        started,
        Some(&caller),
    )
    .await;
    Ok(Json(json!({ "tables": visible })).into_response())
}

/// `GET /api/v1/{project}/tables/{table}/rows`
pub async fn api_list_rows(
    State(state): State<AppState>,
    Path((project, table)): Path<(String, String)>,
    headers: HeaderMap,
    Query(query): Query<RowListQuery>,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let col = collections::get_collection(&state.db, project.as_str(), &table).await?;
    let owner_filter = match caller.check_rule(col.rules.list) {
        Ok(f) => f,
        Err(err) => {
            log_api_request(
                &state,
                project.as_str(),
                "GET",
                &format!("/tables/{table}/rows"),
                StatusCode::FORBIDDEN,
                started,
                Some(&caller),
            )
            .await;
            return Err(err);
        }
    };
    let rows =
        collections::list_records(&state.db, &col, &build_record_query(&query, owner_filter))
            .await?;
    log_api_request(
        &state,
        project.as_str(),
        "GET",
        &format!("/tables/{table}/rows"),
        StatusCode::OK,
        started,
        Some(&caller),
    )
    .await;
    Ok(Json(json!({ "table": col.name, "rows": rows })).into_response())
}

/// `GET /api/v1/{project}/tables/{table}/rows/{id}`
pub async fn api_get_row(
    State(state): State<AppState>,
    Path((project, table, id)): Path<(String, String, Uuid)>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let col = collections::get_collection(&state.db, project.as_str(), &table).await?;
    let owner_filter = caller.check_rule(col.rules.view)?;
    let row = collections::get_record(&state.db, &col, id).await?;
    if let Some(expected_owner) = owner_filter
        && row.owner_id != Some(expected_owner)
    {
        log_api_request(
            &state,
            project.as_str(),
            "GET",
            &format!("/tables/{table}/rows/{id}"),
            StatusCode::FORBIDDEN,
            started,
            Some(&caller),
        )
        .await;
        return Err(ApiError::Forbidden(
            "record is owned by a different user".to_owned(),
        ));
    }
    log_api_request(
        &state,
        project.as_str(),
        "GET",
        &format!("/tables/{table}/rows/{id}"),
        StatusCode::OK,
        started,
        Some(&caller),
    )
    .await;
    Ok(Json(row).into_response())
}

/// `POST /api/v1/{project}/tables/{table}/rows`
pub async fn api_insert_row(
    State(state): State<AppState>,
    Path((project, table)): Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let col = collections::get_collection(&state.db, project.as_str(), &table).await?;
    caller.check_rule(col.rules.create)?;
    let owner_id = caller.user.as_ref().map(|u| u.id);
    let data = body.get("data").unwrap_or(&body);
    let row = collections::insert_record(&state.db, &col, owner_id, data).await?;
    let event = RealtimeEvent::new(
        project.as_str(),
        format!("db.{}", col.name),
        "insert",
        row.id.to_string(),
        serde_json::to_value(&row).unwrap_or(Value::Null),
    );
    state.realtime.emit(&state.db, event).await;
    log_api_request(
        &state,
        project.as_str(),
        "POST",
        &format!("/tables/{table}/rows"),
        StatusCode::CREATED,
        started,
        Some(&caller),
    )
    .await;
    Ok((StatusCode::CREATED, Json(row)).into_response())
}

/// `PATCH /api/v1/{project}/tables/{table}/rows/{id}`
pub async fn api_update_row(
    State(state): State<AppState>,
    Path((project, table, id)): Path<(String, String, Uuid)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let col = collections::get_collection(&state.db, project.as_str(), &table).await?;
    let owner_filter = caller.check_rule(col.rules.update)?;
    let data = body.get("data").unwrap_or(&body);
    let row = collections::update_record(&state.db, &col, id, owner_filter, data).await?;
    let event = RealtimeEvent::new(
        project.as_str(),
        format!("db.{}", col.name),
        "update",
        row.id.to_string(),
        serde_json::to_value(&row).unwrap_or(Value::Null),
    );
    state.realtime.emit(&state.db, event).await;
    log_api_request(
        &state,
        project.as_str(),
        "PATCH",
        &format!("/tables/{table}/rows/{id}"),
        StatusCode::OK,
        started,
        Some(&caller),
    )
    .await;
    Ok(Json(row).into_response())
}

/// `DELETE /api/v1/{project}/tables/{table}/rows/{id}`
pub async fn api_delete_row(
    State(state): State<AppState>,
    Path((project, table, id)): Path<(String, String, Uuid)>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let project = parse_project(&project)?;
    let caller = authenticate_project_caller(&state, project.as_str(), &headers).await?;
    let col = collections::get_collection(&state.db, project.as_str(), &table).await?;
    let owner_filter = caller.check_rule(col.rules.delete)?;
    collections::delete_record(&state.db, &col, id, owner_filter).await?;
    let event = RealtimeEvent::new(
        project.as_str(),
        format!("db.{}", col.name),
        "delete",
        id.to_string(),
        json!({ "id": id, "table": col.name }),
    );
    state.realtime.emit(&state.db, event).await;
    log_api_request(
        &state,
        project.as_str(),
        "DELETE",
        &format!("/tables/{table}/rows/{id}"),
        StatusCode::NO_CONTENT,
        started,
        Some(&caller),
    )
    .await;
    Ok(StatusCode::NO_CONTENT.into_response())
}
