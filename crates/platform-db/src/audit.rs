//! Append-only admin audit log (T5). Every control-plane mutation appends a row; neither
//! `platform_app` nor replica mode can update, delete or truncate existing rows.

use platform_domain::ProjectId;
use serde::Serialize;
use sqlx::PgPool;
use time::OffsetDateTime;

use crate::DbError;

/// Default page size for audit reads.
pub const DEFAULT_AUDIT_LIMIT: i64 = 50;
/// Maximum rows returned by one audit query (bounded everything).
pub const MAX_AUDIT_LIMIT: i64 = 100;

/// Outcome of an audited action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditOutcome {
    /// Accepted and recorded.
    Accepted,
    /// Idempotent replay of an earlier write.
    Replayed,
    /// Refused by validation, conflict or bounds.
    Refused,
}

impl AuditOutcome {
    /// Wire and database representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Replayed => "replayed",
            Self::Refused => "refused",
        }
    }
}

/// One append-only audit row.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AuditEvent {
    /// Monotonic event sequence id.
    pub id: i64,
    /// Acting principal (e.g. `admin`).
    pub principal: String,
    /// Action name (e.g. `put_desired`, `retry_operation`).
    pub action: String,
    /// Project scoped by the action, if any.
    pub project: Option<String>,
    /// Target identifier (such as an operation id), if any.
    pub target_id: Option<String>,
    /// Outcome (`accepted`, `replayed`, `refused`).
    pub outcome: String,
    /// Short bounded note, never containing secrets.
    pub detail: Option<String>,
    /// Timestamp recorded by PostgreSQL.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
}

/// Appends one row to `audit_events`.
pub async fn record(
    pool: &PgPool,
    principal: &str,
    action: &str,
    project: Option<&ProjectId>,
    target_id: Option<&str>,
    outcome: AuditOutcome,
    detail: Option<&str>,
) -> Result<(), DbError> {
    let bounded_detail = detail.map(|d| {
        if d.chars().count() <= 512 {
            d.to_owned()
        } else {
            d.chars().take(512).collect()
        }
    });
    sqlx::query(
        "INSERT INTO audit_events (principal, action, project, target_id, outcome, detail)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(principal)
    .bind(action)
    .bind(project.map(ProjectId::as_str))
    .bind(target_id)
    .bind(outcome.as_str())
    .bind(bounded_detail)
    .execute(pool)
    .await?;
    Ok(())
}

/// Reads recent audit events, newest first, bounded to `1..=MAX_AUDIT_LIMIT`.
pub async fn list(
    pool: &PgPool,
    project: Option<&ProjectId>,
    limit: i64,
) -> Result<Vec<AuditEvent>, DbError> {
    let limit = limit.clamp(1, MAX_AUDIT_LIMIT);
    let rows = match project {
        Some(project) => {
            sqlx::query_as::<_, AuditEvent>(
                "SELECT id, principal, action, project, target_id, outcome, detail, at
                   FROM audit_events
                  WHERE project = $1
                  ORDER BY id DESC
                  LIMIT $2",
            )
            .bind(project.as_str())
            .bind(limit)
            .fetch_all(pool)
            .await?
        }
        None => {
            sqlx::query_as::<_, AuditEvent>(
                "SELECT id, principal, action, project, target_id, outcome, detail, at
                   FROM audit_events
                  ORDER BY id DESC
                  LIMIT $1",
            )
            .bind(limit)
            .fetch_all(pool)
            .await?
        }
    };
    Ok(rows)
}
