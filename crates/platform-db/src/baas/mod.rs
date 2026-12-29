//! `BaaS` data plane persistence on PostgreSQL: API keys, project settings, typed collections
//! & records + SQL runner, per-project end-user auth & sessions, storage buckets & file
//! metadata, webhooks & deliveries, and append-only request logs.

pub mod auth;
pub mod collections;
pub mod storage;
pub mod webhooks;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::crypto::{random_hex, sha256_hex};
use crate::error::DbError;

/// Typed errors returned by `BaaS` database operations.
#[derive(Debug, Error)]
pub enum BaasError {
    /// Requested entity was not found.
    #[error("not found: {0}")]
    NotFound(&'static str),
    /// Caller-supplied input failed validation.
    #[error("invalid input: {0}")]
    Validation(String),
    /// Unique constraint or duplicate entity conflict.
    #[error("conflict: {0}")]
    Conflict(String),
    /// Caller lacks permission for the operation.
    #[error("forbidden: {0}")]
    Forbidden(String),
    /// Authentication failed (invalid credentials, revoked/expired token).
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    /// Underlying database error.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for BaasError {
    fn from(err: sqlx::Error) -> Self {
        if let sqlx::Error::Database(ref db) = err
            && db.code().as_deref() == Some("23505")
        {
            return Self::Conflict("a record with that unique value already exists".to_owned());
        }
        Self::Db(err.into())
    }
}

/// Role bound to a project API key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiKeyRole {
    /// Publishable client key (subject to collection/storage rules).
    Anon,
    /// Privileged backend key (bypasses collection/storage rules for its project).
    ServiceRole,
}

impl ApiKeyRole {
    /// Database representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Anon => "anon",
            Self::ServiceRole => "service_role",
        }
    }

    fn parse(raw: &str) -> Result<Self, BaasError> {
        match raw {
            "anon" => Ok(Self::Anon),
            "service_role" => Ok(Self::ServiceRole),
            other => Err(BaasError::Validation(format!("unknown key role: {other}"))),
        }
    }
}

/// Per-project `BaaS` settings (returned without exposing `jwt_secret`).
#[derive(Debug, Clone, Serialize)]
pub struct ProjectSettingsView {
    pub project: String,
    pub allow_signup: bool,
    pub site_url: String,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// Public metadata for a project API key (hash is never returned).
#[derive(Debug, Clone, Serialize)]
pub struct ApiKeyView {
    pub id: Uuid,
    pub project: String,
    pub name: String,
    pub role: ApiKeyRole,
    pub key_prefix: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub revoked_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
}

/// Newly minted API key (plaintext `secret_key` is returned once at creation).
#[derive(Debug, Clone, Serialize)]
pub struct CreatedApiKey {
    pub key: ApiKeyView,
    pub secret_key: String,
}

/// Verified API key identity.
#[derive(Debug, Clone)]
pub struct VerifiedApiKey {
    pub id: Uuid,
    pub project: String,
    pub role: ApiKeyRole,
}

/// Real aggregate stats for a project shown in Studio Overview.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectOverview {
    pub project: String,
    pub tables_count: i64,
    pub records_count: i64,
    pub users_count: i64,
    pub buckets_count: i64,
    pub files_count: i64,
    pub storage_bytes: i64,
    pub webhooks_count: i64,
    pub requests_24h: i64,
    pub active_keys_count: i64,
    pub settings: ProjectSettingsView,
}

/// Ensures a project has `BaaS` settings (JWT secret), default `anon` + `service_role` keys
/// (if none exist yet), and mirrors any desired buckets into `baas_buckets`.
/// Returns any newly generated default API keys (non-empty on first initialization).
pub async fn ensure_project_baas(
    pool: &PgPool,
    project: &str,
    desired_buckets: &[String],
) -> Result<Vec<CreatedApiKey>, BaasError> {
    let jwt_secret = random_hex::<32>();
    sqlx::query(
        "INSERT INTO baas_project_settings (project, jwt_secret)
         VALUES ($1, $2)
         ON CONFLICT (project) DO NOTHING",
    )
    .bind(project)
    .bind(&jwt_secret)
    .execute(pool)
    .await?;

    for bucket in desired_buckets {
        if storage::is_valid_bucket_name(bucket) {
            let _ = sqlx::query(
                "INSERT INTO baas_buckets (id, project, name, public)
                 VALUES ($1, $2, $3, false)
                 ON CONFLICT (project, name) DO NOTHING",
            )
            .bind(Uuid::now_v7())
            .bind(project)
            .bind(bucket)
            .execute(pool)
            .await?;
        }
    }

    let existing_keys: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM baas_api_keys WHERE project = $1 AND revoked_at IS NULL",
    )
    .bind(project)
    .fetch_one(pool)
    .await?;

    let mut created = Vec::new();
    if existing_keys == 0 {
        created.push(create_api_key(pool, project, "default-anon", ApiKeyRole::Anon).await?);
        created
            .push(create_api_key(pool, project, "default-service", ApiKeyRole::ServiceRole).await?);
    }
    Ok(created)
}

/// Loads the project's internal JWT signing secret (never exposed via API).
pub async fn jwt_secret(pool: &PgPool, project: &str) -> Result<String, BaasError> {
    ensure_project_baas(pool, project, &[]).await?;
    sqlx::query_scalar::<_, String>(
        "SELECT jwt_secret FROM baas_project_settings WHERE project = $1",
    )
    .bind(project)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("project"))
}

/// Loads public project settings.
pub async fn get_settings(pool: &PgPool, project: &str) -> Result<ProjectSettingsView, BaasError> {
    ensure_project_baas(pool, project, &[]).await?;
    let row = sqlx::query_as::<_, (String, bool, String, OffsetDateTime)>(
        "SELECT project, allow_signup, site_url, updated_at
           FROM baas_project_settings
          WHERE project = $1",
    )
    .bind(project)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("project"))?;
    Ok(ProjectSettingsView {
        project: row.0,
        allow_signup: row.1,
        site_url: row.2,
        updated_at: row.3,
    })
}

/// Updates project settings (`allow_signup`, `site_url`).
pub async fn update_settings(
    pool: &PgPool,
    project: &str,
    allow_signup: bool,
    site_url: &str,
) -> Result<ProjectSettingsView, BaasError> {
    if site_url.len() > 256 {
        return Err(BaasError::Validation(
            "site_url must be at most 256 characters".to_owned(),
        ));
    }
    ensure_project_baas(pool, project, &[]).await?;
    let row = sqlx::query_as::<_, (String, bool, String, OffsetDateTime)>(
        "UPDATE baas_project_settings
            SET allow_signup = $2, site_url = $3, updated_at = now()
          WHERE project = $1
      RETURNING project, allow_signup, site_url, updated_at",
    )
    .bind(project)
    .bind(allow_signup)
    .bind(site_url.trim())
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("project"))?;
    Ok(ProjectSettingsView {
        project: row.0,
        allow_signup: row.1,
        site_url: row.2,
        updated_at: row.3,
    })
}

/// Creates a new project API key and returns the raw key once.
pub async fn create_api_key(
    pool: &PgPool,
    project: &str,
    name: &str,
    role: ApiKeyRole,
) -> Result<CreatedApiKey, BaasError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 80 {
        return Err(BaasError::Validation(
            "key name must be 1 to 80 characters".to_owned(),
        ));
    }
    let prefix_tag = match role {
        ApiKeyRole::Anon => "bp_anon_",
        ApiKeyRole::ServiceRole => "bp_srv_",
    };
    let raw_secret = format!("{prefix_tag}{}", random_hex::<24>());
    let key_prefix: String = raw_secret.chars().take(16).collect();
    let key_hash = sha256_hex(raw_secret.as_bytes());
    let id = Uuid::now_v7();

    let created_at = sqlx::query_scalar::<_, OffsetDateTime>(
        "INSERT INTO baas_api_keys (id, project, name, role, key_prefix, key_hash)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING created_at",
    )
    .bind(id)
    .bind(project)
    .bind(trimmed)
    .bind(role.as_str())
    .bind(&key_prefix)
    .bind(&key_hash)
    .fetch_one(pool)
    .await?;

    Ok(CreatedApiKey {
        key: ApiKeyView {
            id,
            project: project.to_owned(),
            name: trimmed.to_owned(),
            role,
            key_prefix,
            created_at,
            revoked_at: None,
            last_used_at: None,
        },
        secret_key: raw_secret,
    })
}

#[derive(sqlx::FromRow)]
struct ApiKeyRow {
    id: Uuid,
    project: String,
    name: String,
    role: String,
    key_prefix: String,
    created_at: OffsetDateTime,
    revoked_at: Option<OffsetDateTime>,
    last_used_at: Option<OffsetDateTime>,
}

/// Lists all API keys for a project (newest first).
pub async fn list_api_keys(pool: &PgPool, project: &str) -> Result<Vec<ApiKeyView>, BaasError> {
    let rows = sqlx::query_as::<_, ApiKeyRow>(
        "SELECT id, project, name, role, key_prefix, created_at, revoked_at, last_used_at
           FROM baas_api_keys
          WHERE project = $1
          ORDER BY created_at DESC
          LIMIT 100",
    )
    .bind(project)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(ApiKeyView {
                id: r.id,
                project: r.project,
                name: r.name,
                role: ApiKeyRole::parse(&r.role)?,
                key_prefix: r.key_prefix,
                created_at: r.created_at,
                revoked_at: r.revoked_at,
                last_used_at: r.last_used_at,
            })
        })
        .collect()
}

/// Revokes a project API key immediately.
pub async fn revoke_api_key(pool: &PgPool, project: &str, key_id: Uuid) -> Result<(), BaasError> {
    let affected = sqlx::query(
        "UPDATE baas_api_keys
            SET revoked_at = now()
          WHERE id = $1 AND project = $2 AND revoked_at IS NULL",
    )
    .bind(key_id)
    .bind(project)
    .execute(pool)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(BaasError::NotFound("api key"));
    }
    Ok(())
}

/// Verifies a raw API key for `project`, updating `last_used_at`.
pub async fn verify_api_key(
    pool: &PgPool,
    project: &str,
    raw_key: &str,
) -> Result<Option<VerifiedApiKey>, BaasError> {
    if raw_key.len() < 16 || raw_key.len() > 256 {
        return Ok(None);
    }
    let key_hash = sha256_hex(raw_key.as_bytes());
    let row = sqlx::query_as::<_, (Uuid, String, String)>(
        "UPDATE baas_api_keys
            SET last_used_at = now()
          WHERE project = $1 AND key_hash = $2 AND revoked_at IS NULL
      RETURNING id, project, role",
    )
    .bind(project)
    .bind(&key_hash)
    .fetch_optional(pool)
    .await?;
    let Some((id, proj, role_str)) = row else {
        return Ok(None);
    };
    Ok(Some(VerifiedApiKey {
        id,
        project: proj,
        role: ApiKeyRole::parse(&role_str)?,
    }))
}

#[derive(sqlx::FromRow)]
struct OverviewCounts {
    tables_count: i64,
    records_count: i64,
    users_count: i64,
    buckets_count: i64,
    files_count: i64,
    storage_bytes: i64,
    webhooks_count: i64,
    requests_24h: i64,
    active_keys_count: i64,
}

/// Returns real-time counts and settings for a project.
pub async fn project_overview(pool: &PgPool, project: &str) -> Result<ProjectOverview, BaasError> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM desired_states WHERE project = $1)")
            .bind(project)
            .fetch_one(pool)
            .await?;
    if !exists {
        return Err(BaasError::NotFound("project"));
    }
    let settings = get_settings(pool, project).await?;
    let counts = sqlx::query_as::<_, OverviewCounts>(
        "SELECT
            (SELECT COUNT(*)::bigint FROM baas_collections WHERE project = $1) AS tables_count,
            (SELECT COUNT(*)::bigint FROM baas_records WHERE project = $1) AS records_count,
            (SELECT COUNT(*)::bigint FROM baas_users WHERE project = $1) AS users_count,
            (SELECT COUNT(*)::bigint FROM baas_buckets WHERE project = $1) AS buckets_count,
            (SELECT COUNT(*)::bigint FROM baas_files WHERE project = $1) AS files_count,
            (SELECT COALESCE(SUM(size_bytes), 0)::bigint FROM baas_files WHERE project = $1) AS storage_bytes,
            (SELECT COUNT(*)::bigint FROM baas_webhooks WHERE project = $1) AS webhooks_count,
            (SELECT COUNT(*)::bigint FROM baas_request_logs WHERE project = $1 AND at > now() - interval '24 hours') AS requests_24h,
            (SELECT COUNT(*)::bigint FROM baas_api_keys WHERE project = $1 AND revoked_at IS NULL) AS active_keys_count",
    )
    .bind(project)
    .fetch_one(pool)
    .await?;

    Ok(ProjectOverview {
        project: project.to_owned(),
        tables_count: counts.tables_count,
        records_count: counts.records_count,
        users_count: counts.users_count,
        buckets_count: counts.buckets_count,
        files_count: counts.files_count,
        storage_bytes: counts.storage_bytes,
        webhooks_count: counts.webhooks_count,
        requests_24h: counts.requests_24h,
        active_keys_count: counts.active_keys_count,
        settings,
    })
}
