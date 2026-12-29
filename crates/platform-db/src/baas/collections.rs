//! Typed `BaaS` collections (tables), validated JSONB records with row-level access rules,
//! and a real read-only PostgreSQL SQL query runner scoped to a single project's tables.

use std::collections::HashSet;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::BaasError;

/// Supported typed column kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnType {
    Text,
    Number,
    Boolean,
    Json,
    Timestamp,
}

/// Column definition inside a collection schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnDef {
    pub name: String,
    #[serde(rename = "type")]
    pub col_type: ColumnType,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub unique: bool,
    #[serde(default)]
    pub default: Option<Value>,
}

/// Access level for a collection operation (Row-Level Security policy).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleLevel {
    /// Any caller with a valid project `anon` key (or higher).
    Public,
    /// Requires a verified project end-user JWT (or `service_role` / admin).
    Authenticated,
    /// Requires a verified project end-user JWT and matches `owner_id == user.id`
    /// (or `service_role` / admin).
    Owner,
    /// Restricted to `service_role` API key or control-plane admin.
    ServiceRole,
}

/// Per-action access rules for a collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionRules {
    pub list: RuleLevel,
    pub view: RuleLevel,
    pub create: RuleLevel,
    pub update: RuleLevel,
    pub delete: RuleLevel,
}

impl Default for CollectionRules {
    fn default() -> Self {
        Self {
            list: RuleLevel::Authenticated,
            view: RuleLevel::Authenticated,
            create: RuleLevel::Authenticated,
            update: RuleLevel::Owner,
            delete: RuleLevel::Owner,
        }
    }
}

/// A project's table/collection schema.
#[derive(Debug, Clone, Serialize)]
pub struct Collection {
    pub id: Uuid,
    pub project: String,
    pub name: String,
    pub columns: Vec<ColumnDef>,
    pub rules: CollectionRules,
    pub row_count: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// A single row inside a collection.
#[derive(Debug, Clone, Serialize)]
pub struct RecordRow {
    pub id: Uuid,
    pub project: String,
    pub collection: String,
    pub owner_id: Option<Uuid>,
    pub data: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// Query options for listing records.
#[derive(Debug, Clone, Default)]
pub struct RecordQuery {
    /// Restrict results to rows owned by this user (enforced for `RuleLevel::Owner`).
    pub owner_filter: Option<Uuid>,
    /// Optional `column=value` exact-equality filter on JSONB text fields.
    pub filter_col: Option<String>,
    /// Value to match for `filter_col`.
    pub filter_val: Option<String>,
    /// Optional full-text substring search across JSONB text representation.
    pub search: Option<String>,
    /// Maximum rows returned (`1..=200`, default 50).
    pub limit: i64,
    /// Pagination offset (`>= 0`).
    pub offset: i64,
    /// Sort oldest-first when `true`; newest-first when `false`.
    pub ascending: bool,
}

/// Result of running a real PostgreSQL `SELECT` query in the SQL Editor.
#[derive(Debug, Clone, Serialize)]
pub struct SqlResult {
    pub columns: Vec<String>,
    pub rows: Vec<Value>,
    pub row_count: usize,
    pub duration_ms: u64,
}

/// Validates a table or column identifier (`^[a-z][a-z0-9_]{0,62}$`, excluding reserved names).
pub fn is_valid_ident(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 63 {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
    {
        return false;
    }
    !matches!(
        name,
        "id" | "owner_id" | "created_at" | "updated_at" | "select" | "from" | "where" | "table"
    )
}

fn validate_columns(columns: &[ColumnDef]) -> Result<(), BaasError> {
    if columns.is_empty() || columns.len() > 40 {
        return Err(BaasError::Validation(
            "a table must define between 1 and 40 columns".to_owned(),
        ));
    }
    let mut seen = HashSet::new();
    for col in columns {
        if !is_valid_ident(&col.name) {
            return Err(BaasError::Validation(format!(
                "invalid column name {:?}: use lowercase letters, digits, underscores (not reserved)",
                col.name
            )));
        }
        if !seen.insert(col.name.as_str()) {
            return Err(BaasError::Validation(format!(
                "duplicate column name {:?}",
                col.name
            )));
        }
    }
    Ok(())
}

/// Validates and normalizes incoming JSON object data against a collection's column definitions.
pub fn validate_record_data(
    columns: &[ColumnDef],
    raw: &Value,
    is_partial_update: bool,
) -> Result<Map<String, Value>, BaasError> {
    let Some(obj) = raw.as_object() else {
        return Err(BaasError::Validation(
            "record data must be a JSON object".to_owned(),
        ));
    };
    let mut out = Map::new();
    let allowed: HashSet<&str> = columns.iter().map(|c| c.name.as_str()).collect();
    for key in obj.keys() {
        if !allowed.contains(key.as_str()) {
            return Err(BaasError::Validation(format!("unknown column {key:?}")));
        }
    }
    for col in columns {
        match obj.get(&col.name) {
            Some(Value::Null) => {
                if col.required {
                    return Err(BaasError::Validation(format!(
                        "column {:?} is required and cannot be null",
                        col.name
                    )));
                }
                out.insert(col.name.clone(), Value::Null);
            }
            Some(val) => {
                check_value_type(col, val)?;
                out.insert(col.name.clone(), val.clone());
            }
            None => {
                if !is_partial_update {
                    if let Some(default) = &col.default {
                        out.insert(col.name.clone(), default.clone());
                    } else if col.required {
                        return Err(BaasError::Validation(format!(
                            "missing required column {:?}",
                            col.name
                        )));
                    }
                }
            }
        }
    }
    Ok(out)
}

fn check_value_type(col: &ColumnDef, val: &Value) -> Result<(), BaasError> {
    let ok = match col.col_type {
        ColumnType::Text | ColumnType::Timestamp => val.is_string(),
        ColumnType::Number => val.is_number(),
        ColumnType::Boolean => val.is_boolean(),
        ColumnType::Json => true,
    };
    if !ok {
        return Err(BaasError::Validation(format!(
            "column {:?} expects {:?}",
            col.name, col.col_type
        )));
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct CollectionRow {
    id: Uuid,
    project: String,
    name: String,
    columns: Value,
    rules: Value,
    row_count: i64,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl CollectionRow {
    fn into_collection(self) -> Result<Collection, BaasError> {
        let columns: Vec<ColumnDef> = serde_json::from_value(self.columns)
            .map_err(|e| BaasError::Validation(format!("corrupt columns schema: {e}")))?;
        let rules: CollectionRules = serde_json::from_value(self.rules)
            .map_err(|e| BaasError::Validation(format!("corrupt rules schema: {e}")))?;
        Ok(Collection {
            id: self.id,
            project: self.project,
            name: self.name,
            columns,
            rules,
            row_count: self.row_count,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

/// Creates a new typed collection in `project`.
pub async fn create_collection(
    pool: &PgPool,
    project: &str,
    name: &str,
    columns: Vec<ColumnDef>,
    rules: CollectionRules,
) -> Result<Collection, BaasError> {
    if !is_valid_ident(name) {
        return Err(BaasError::Validation(format!(
            "invalid table name {name:?}: use lowercase letters, digits, underscores"
        )));
    }
    validate_columns(&columns)?;
    let id = Uuid::now_v7();
    let cols_json = serde_json::to_value(&columns)
        .map_err(|e| BaasError::Validation(format!("columns json: {e}")))?;
    let rules_json = serde_json::to_value(&rules)
        .map_err(|e| BaasError::Validation(format!("rules json: {e}")))?;

    let row = sqlx::query_as::<_, CollectionRow>(
        "INSERT INTO baas_collections (id, project, name, columns, rules)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id, project, name, columns, rules, 0::bigint AS row_count, created_at, updated_at",
    )
    .bind(id)
    .bind(project)
    .bind(name)
    .bind(&cols_json)
    .bind(&rules_json)
    .fetch_one(pool)
    .await?;
    row.into_collection()
}

/// Lists all collections for `project` with live row counts.
pub async fn list_collections(pool: &PgPool, project: &str) -> Result<Vec<Collection>, BaasError> {
    let rows = sqlx::query_as::<_, CollectionRow>(
        "SELECT c.id, c.project, c.name, c.columns, c.rules,
                (SELECT COUNT(*)::bigint FROM baas_records r WHERE r.collection_id = c.id) AS row_count,
                c.created_at, c.updated_at
           FROM baas_collections c
          WHERE c.project = $1
          ORDER BY c.name ASC
          LIMIT 100",
    )
    .bind(project)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(CollectionRow::into_collection)
        .collect()
}

/// Fetches one collection by `project` and `name`.
pub async fn get_collection(
    pool: &PgPool,
    project: &str,
    name: &str,
) -> Result<Collection, BaasError> {
    let row = sqlx::query_as::<_, CollectionRow>(
        "SELECT c.id, c.project, c.name, c.columns, c.rules,
                (SELECT COUNT(*)::bigint FROM baas_records r WHERE r.collection_id = c.id) AS row_count,
                c.created_at, c.updated_at
           FROM baas_collections c
          WHERE c.project = $1 AND c.name = $2",
    )
    .bind(project)
    .bind(name)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("table"))?;
    row.into_collection()
}

/// Updates columns and/or RLS rules on an existing collection.
pub async fn update_collection(
    pool: &PgPool,
    project: &str,
    name: &str,
    columns: Vec<ColumnDef>,
    rules: CollectionRules,
) -> Result<Collection, BaasError> {
    validate_columns(&columns)?;
    let cols_json = serde_json::to_value(&columns)
        .map_err(|e| BaasError::Validation(format!("columns json: {e}")))?;
    let rules_json = serde_json::to_value(&rules)
        .map_err(|e| BaasError::Validation(format!("rules json: {e}")))?;

    let row = sqlx::query_as::<_, CollectionRow>(
        "UPDATE baas_collections c
            SET columns = $3, rules = $4, updated_at = now()
          WHERE c.project = $1 AND c.name = $2
      RETURNING c.id, c.project, c.name, c.columns, c.rules,
                (SELECT COUNT(*)::bigint FROM baas_records r WHERE r.collection_id = c.id) AS row_count,
                c.created_at, c.updated_at",
    )
    .bind(project)
    .bind(name)
    .bind(&cols_json)
    .bind(&rules_json)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("table"))?;
    row.into_collection()
}

/// Deletes a collection and all of its records.
pub async fn delete_collection(pool: &PgPool, project: &str, name: &str) -> Result<(), BaasError> {
    let affected = sqlx::query("DELETE FROM baas_collections WHERE project = $1 AND name = $2")
        .bind(project)
        .bind(name)
        .execute(pool)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(BaasError::NotFound("table"));
    }
    Ok(())
}

async fn check_unique_constraints(
    pool: &PgPool,
    collection: &Collection,
    data: &Map<String, Value>,
    exclude_record_id: Option<Uuid>,
) -> Result<(), BaasError> {
    for col in &collection.columns {
        if !col.unique {
            continue;
        }
        let Some(val) = data.get(&col.name) else {
            continue;
        };
        if val.is_null() {
            continue;
        }
        let needle = Value::Object(Map::from_iter([(col.name.clone(), val.clone())]));
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM baas_records
                 WHERE collection_id = $1
                   AND data @> $2::jsonb
                   AND ($3::uuid IS NULL OR id <> $3)
            )",
        )
        .bind(collection.id)
        .bind(&needle)
        .bind(exclude_record_id)
        .fetch_one(pool)
        .await?;
        if exists {
            return Err(BaasError::Conflict(format!(
                "duplicate value for unique column {:?}",
                col.name
            )));
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct DbRecordRow {
    id: Uuid,
    project: String,
    owner_id: Option<Uuid>,
    data: Value,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

/// Inserts a validated record into `collection`.
pub async fn insert_record(
    pool: &PgPool,
    collection: &Collection,
    owner_id: Option<Uuid>,
    raw_data: &Value,
) -> Result<RecordRow, BaasError> {
    let validated = validate_record_data(&collection.columns, raw_data, false)?;
    check_unique_constraints(pool, collection, &validated, None).await?;
    let id = Uuid::now_v7();
    let json_val = Value::Object(validated);
    let row = sqlx::query_as::<_, DbRecordRow>(
        "INSERT INTO baas_records (id, project, collection_id, owner_id, data)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id, project, owner_id, data, created_at, updated_at",
    )
    .bind(id)
    .bind(&collection.project)
    .bind(collection.id)
    .bind(owner_id)
    .bind(&json_val)
    .fetch_one(pool)
    .await?;
    Ok(RecordRow {
        id: row.id,
        project: row.project,
        collection: collection.name.clone(),
        owner_id: row.owner_id,
        data: row.data,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

/// Lists records in `collection` with optional owner scope, exact column filter, and search.
pub async fn list_records(
    pool: &PgPool,
    collection: &Collection,
    query: &RecordQuery,
) -> Result<Vec<RecordRow>, BaasError> {
    let limit = if query.limit <= 0 {
        50
    } else {
        query.limit.min(200)
    };
    let offset = query.offset.max(0);
    if let Some(col) = &query.filter_col
        && !collection.columns.iter().any(|c| &c.name == col)
    {
        return Err(BaasError::Validation(format!(
            "cannot filter on unknown column {col:?}"
        )));
    }
    let search_pattern = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{s}%"));

    let sql = if query.ascending {
        "SELECT id, project, owner_id, data, created_at, updated_at
           FROM baas_records
          WHERE project = $1
            AND collection_id = $2
            AND ($3::uuid IS NULL OR owner_id = $3)
            AND ($4::text IS NULL OR data->>$4 = $5)
            AND ($6::text IS NULL OR data::text ILIKE $6)
          ORDER BY created_at ASC, id ASC
          LIMIT $7 OFFSET $8"
    } else {
        "SELECT id, project, owner_id, data, created_at, updated_at
           FROM baas_records
          WHERE project = $1
            AND collection_id = $2
            AND ($3::uuid IS NULL OR owner_id = $3)
            AND ($4::text IS NULL OR data->>$4 = $5)
            AND ($6::text IS NULL OR data::text ILIKE $6)
          ORDER BY created_at DESC, id DESC
          LIMIT $7 OFFSET $8"
    };

    let rows = sqlx::query_as::<_, DbRecordRow>(sql)
        .bind(&collection.project)
        .bind(collection.id)
        .bind(query.owner_filter)
        .bind(query.filter_col.as_deref())
        .bind(query.filter_val.as_deref())
        .bind(search_pattern.as_deref())
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;

    Ok(rows
        .into_iter()
        .map(|row| RecordRow {
            id: row.id,
            project: row.project,
            collection: collection.name.clone(),
            owner_id: row.owner_id,
            data: row.data,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
        .collect())
}

/// Fetches a single record by ID.
pub async fn get_record(
    pool: &PgPool,
    collection: &Collection,
    record_id: Uuid,
) -> Result<RecordRow, BaasError> {
    let row = sqlx::query_as::<_, DbRecordRow>(
        "SELECT id, project, owner_id, data, created_at, updated_at
           FROM baas_records
          WHERE id = $1 AND project = $2 AND collection_id = $3",
    )
    .bind(record_id)
    .bind(&collection.project)
    .bind(collection.id)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("record"))?;
    Ok(RecordRow {
        id: row.id,
        project: row.project,
        collection: collection.name.clone(),
        owner_id: row.owner_id,
        data: row.data,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

/// Partially updates an existing record's JSONB data after merging & re-validating schema.
pub async fn update_record(
    pool: &PgPool,
    collection: &Collection,
    record_id: Uuid,
    owner_filter: Option<Uuid>,
    patch_data: &Value,
) -> Result<RecordRow, BaasError> {
    let existing = get_record(pool, collection, record_id).await?;
    if let Some(expected_owner) = owner_filter
        && existing.owner_id != Some(expected_owner)
    {
        return Err(BaasError::Forbidden(
            "record is owned by a different user".to_owned(),
        ));
    }
    let patch = validate_record_data(&collection.columns, patch_data, true)?;
    let mut merged = existing.data.as_object().cloned().unwrap_or_default();
    for (k, v) in patch {
        merged.insert(k, v);
    }
    let full = validate_record_data(&collection.columns, &Value::Object(merged), false)?;
    check_unique_constraints(pool, collection, &full, Some(record_id)).await?;
    let merged_val = Value::Object(full);

    let row = sqlx::query_as::<_, DbRecordRow>(
        "UPDATE baas_records
            SET data = $4, updated_at = now()
          WHERE id = $1 AND project = $2 AND collection_id = $3
      RETURNING id, project, owner_id, data, created_at, updated_at",
    )
    .bind(record_id)
    .bind(&collection.project)
    .bind(collection.id)
    .bind(&merged_val)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("record"))?;
    Ok(RecordRow {
        id: row.id,
        project: row.project,
        collection: collection.name.clone(),
        owner_id: row.owner_id,
        data: row.data,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

/// Deletes a record, enforcing `owner_filter` when required by RLS.
pub async fn delete_record(
    pool: &PgPool,
    collection: &Collection,
    record_id: Uuid,
    owner_filter: Option<Uuid>,
) -> Result<(), BaasError> {
    let existing = get_record(pool, collection, record_id).await?;
    if let Some(expected_owner) = owner_filter
        && existing.owner_id != Some(expected_owner)
    {
        return Err(BaasError::Forbidden(
            "record is owned by a different user".to_owned(),
        ));
    }
    sqlx::query("DELETE FROM baas_records WHERE id = $1 AND project = $2 AND collection_id = $3")
        .bind(record_id)
        .bind(&collection.project)
        .bind(collection.id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Tokens forbidden in user-submitted SQL Editor queries so queries remain strictly
/// read-only and isolated to the project's virtual table CTEs.
const FORBIDDEN_SQL_TOKENS: &[&str] = &[
    ";",
    "--",
    "/*",
    "desired_states",
    "operations",
    "operation_steps",
    "operation_events",
    "observed_resources",
    "audit_events",
    "baas_project_settings",
    "baas_api_keys",
    "baas_collections",
    "baas_records",
    "baas_users",
    "baas_sessions",
    "baas_buckets",
    "baas_files",
    "baas_webhooks",
    "baas_webhook_deliveries",
    "baas_request_logs",
    "pg_catalog",
    "pg_roles",
    "pg_shadow",
    "pg_authid",
    "pg_read_file",
    "pg_ls_dir",
    "information_schema",
    "insert ",
    "update ",
    "delete ",
    "drop ",
    "alter ",
    "create ",
    "grant ",
    "revoke ",
    "truncate ",
    "copy ",
    "do ",
    "call ",
];

/// Runs a real read-only PostgreSQL `SELECT` query against `project`'s collections.
/// Each collection is exposed as a typed SQL CTE (so `SELECT * FROM todos WHERE done = false`
/// runs directly in PostgreSQL), inside `BEGIN TRANSACTION READ ONLY` with a 3s timeout
/// and a hard 200-row cap.
pub async fn run_project_sql(
    pool: &PgPool,
    project: &str,
    raw_sql: &str,
) -> Result<SqlResult, BaasError> {
    let trimmed = raw_sql.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return Err(BaasError::Validation(
            "SQL query must be between 1 and 4096 characters".to_owned(),
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("select ") || lower.starts_with("select\n")) {
        return Err(BaasError::Validation(
            "SQL editor only executes read-only SELECT queries".to_owned(),
        ));
    }
    for banned in FORBIDDEN_SQL_TOKENS {
        if lower.contains(banned) {
            return Err(BaasError::Forbidden(format!(
                "disallowed SQL construct or internal table reference: {banned:?}"
            )));
        }
    }

    let collections = list_collections(pool, project).await?;
    let mut ctes = Vec::with_capacity(collections.len() + 1);
    for col in &collections {
        let mut projections = vec![
            "id".to_owned(),
            "owner_id".to_owned(),
            "created_at".to_owned(),
            "updated_at".to_owned(),
        ];
        for c in &col.columns {
            // Column names and types are validated against `is_valid_ident` and `ColumnType`.
            let expr = match c.col_type {
                ColumnType::Text | ColumnType::Timestamp => {
                    format!("(data->>'{}')::text AS {}", c.name, c.name)
                }
                ColumnType::Number => {
                    format!("(data->>'{}')::double precision AS {}", c.name, c.name)
                }
                ColumnType::Boolean => format!("(data->>'{}')::boolean AS {}", c.name, c.name),
                ColumnType::Json => format!("(data->'{}') AS {}", c.name, c.name),
            };
            projections.push(expr);
        }
        // `collection.id` is a typed UUID and `project` is validated (`^[a-z][a-z0-9]{2,19}$`).
        ctes.push(format!(
            "{name} AS (SELECT {proj} FROM baas_records WHERE project = '{project}' AND collection_id = '{cid}'::uuid)",
            name = col.name,
            proj = projections.join(", "),
            cid = col.id,
        ));
    }
    // Also expose safe read-only `auth_users` view (never exposing `password_hash`).
    ctes.push(format!(
        "auth_users AS (SELECT id, email, name, role, disabled, email_verified, created_at, last_sign_in_at FROM baas_users WHERE project = '{project}')"
    ));

    let wrapped = format!(
        "WITH {ctes} SELECT row_to_json(_q) AS row FROM ({user_sql}) AS _q LIMIT 200",
        ctes = ctes.join(", "),
        user_sql = trimmed
    );

    let start = Instant::now();
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '3000ms'")
        .execute(&mut *tx)
        .await?;

    let rows: Vec<Value> = sqlx::query_scalar(sqlx::AssertSqlSafe(wrapped))
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| match e {
            sqlx::Error::Database(db) => {
                BaasError::Validation(format!("SQL error: {}", db.message()))
            }
            other => BaasError::Db(other.into()),
        })?;
    tx.rollback().await?;

    let columns = rows
        .first()
        .and_then(Value::as_object)
        .map(|obj| obj.keys().cloned().collect())
        .unwrap_or_default();
    let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);

    Ok(SqlResult {
        columns,
        row_count: rows.len(),
        rows,
        duration_ms,
    })
}
