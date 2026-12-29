//! Outbound webhooks, worker-claimed delivery queue, and append-only API request logs.

use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::crypto::random_hex;

use super::BaasError;

/// Configured project webhook.
#[derive(Debug, Clone, Serialize)]
pub struct Webhook {
    pub id: Uuid,
    pub project: String,
    pub name: String,
    pub url: String,
    pub events: Vec<String>,
    pub secret_preview: String,
    pub enabled: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Webhook delivery record shown in Studio and claimed by `platform-worker`.
#[derive(Debug, Clone, Serialize)]
pub struct WebhookDelivery {
    pub id: Uuid,
    pub webhook_id: Uuid,
    pub project: String,
    pub event_type: String,
    pub payload: Value,
    pub status: String,
    pub attempts: i16,
    pub response_status: Option<i32>,
    pub last_error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub delivered_at: Option<OffsetDateTime>,
}

/// Pending webhook delivery handed to `platform-worker` for outbound HTTP POST.
#[derive(Debug, Clone)]
pub struct PendingDelivery {
    pub id: Uuid,
    pub webhook_id: Uuid,
    pub project: String,
    pub url: String,
    pub secret: String,
    pub event_type: String,
    pub payload: Value,
    pub attempts: i16,
}

/// Append-only API request log entry.
#[derive(Debug, Clone, Serialize)]
pub struct RequestLog {
    pub id: i64,
    pub project: String,
    pub method: String,
    pub path: String,
    pub status: i16,
    pub latency_ms: i32,
    pub auth_role: String,
    pub user_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

#[derive(sqlx::FromRow)]
struct WebhookRow {
    id: Uuid,
    project: String,
    name: String,
    url: String,
    events: Value,
    secret: String,
    enabled: bool,
    created_at: OffsetDateTime,
}

impl WebhookRow {
    fn into_public(self) -> Webhook {
        let preview: String = self.secret.chars().take(10).collect();
        Webhook {
            id: self.id,
            project: self.project,
            name: self.name,
            url: self.url,
            events: serde_json::from_value(self.events).unwrap_or_default(),
            secret_preview: format!("{preview}…"),
            enabled: self.enabled,
            created_at: self.created_at,
        }
    }
}

/// Creates a new outbound webhook subscription. Returns `(Webhook, raw_signing_secret)`.
pub async fn create_webhook(
    pool: &PgPool,
    project: &str,
    name: &str,
    url: &str,
    events: Vec<String>,
) -> Result<(Webhook, String), BaasError> {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() || trimmed_name.len() > 80 {
        return Err(BaasError::Validation(
            "webhook name must be 1 to 80 characters".to_owned(),
        ));
    }
    let trimmed_url = url.trim();
    if !(trimmed_url.starts_with("http://") || trimmed_url.starts_with("https://"))
        || trimmed_url.len() > 1024
    {
        return Err(BaasError::Validation(
            "webhook url must start with http:// or https://".to_owned(),
        ));
    }
    let event_list = if events.is_empty() {
        vec!["*".to_owned()]
    } else {
        events
    };
    let secret = format!("whsec_{}", random_hex::<24>());
    let events_json = serde_json::to_value(&event_list)
        .map_err(|e| BaasError::Validation(format!("events json: {e}")))?;

    let row = sqlx::query_as::<_, WebhookRow>(
        "INSERT INTO baas_webhooks (id, project, name, url, events, secret, enabled)
         VALUES ($1, $2, $3, $4, $5, $6, true)
         RETURNING id, project, name, url, events, secret, enabled, created_at",
    )
    .bind(Uuid::now_v7())
    .bind(project)
    .bind(trimmed_name)
    .bind(trimmed_url)
    .bind(&events_json)
    .bind(&secret)
    .fetch_one(pool)
    .await?;

    Ok((row.into_public(), secret))
}

/// Lists all webhooks configured for `project`.
pub async fn list_webhooks(pool: &PgPool, project: &str) -> Result<Vec<Webhook>, BaasError> {
    let rows = sqlx::query_as::<_, WebhookRow>(
        "SELECT id, project, name, url, events, secret, enabled, created_at
           FROM baas_webhooks
          WHERE project = $1
          ORDER BY created_at DESC
          LIMIT 50",
    )
    .bind(project)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(WebhookRow::into_public).collect())
}

/// Enables or disables a webhook.
pub async fn update_webhook_enabled(
    pool: &PgPool,
    project: &str,
    webhook_id: Uuid,
    enabled: bool,
) -> Result<Webhook, BaasError> {
    let row = sqlx::query_as::<_, WebhookRow>(
        "UPDATE baas_webhooks
            SET enabled = $3
          WHERE id = $1 AND project = $2
      RETURNING id, project, name, url, events, secret, enabled, created_at",
    )
    .bind(webhook_id)
    .bind(project)
    .bind(enabled)
    .fetch_optional(pool)
    .await?
    .ok_or(BaasError::NotFound("webhook"))?;
    Ok(row.into_public())
}

/// Deletes a webhook and its delivery log.
pub async fn delete_webhook(
    pool: &PgPool,
    project: &str,
    webhook_id: Uuid,
) -> Result<(), BaasError> {
    let affected = sqlx::query("DELETE FROM baas_webhooks WHERE id = $1 AND project = $2")
        .bind(webhook_id)
        .bind(project)
        .execute(pool)
        .await?
        .rows_affected();
    if affected == 0 {
        return Err(BaasError::NotFound("webhook"));
    }
    Ok(())
}

fn event_matches(patterns: &[String], event_type: &str) -> bool {
    patterns.iter().any(|p| {
        p == "*"
            || p == event_type
            || p.strip_suffix(".*")
                .is_some_and(|prefix| event_type.starts_with(prefix))
    })
}

/// Enqueues pending deliveries for every enabled webhook matching `event_type`.
pub async fn enqueue_webhook_event(
    pool: &PgPool,
    project: &str,
    event_type: &str,
    payload: &Value,
) -> Result<usize, BaasError> {
    let hooks = sqlx::query_as::<_, (Uuid, Value)>(
        "SELECT id, events FROM baas_webhooks WHERE project = $1 AND enabled = true",
    )
    .bind(project)
    .fetch_all(pool)
    .await?;

    let mut count = 0;
    for (hook_id, events_val) in hooks {
        let patterns: Vec<String> = serde_json::from_value(events_val).unwrap_or_default();
        if !event_matches(&patterns, event_type) {
            continue;
        }
        sqlx::query(
            "INSERT INTO baas_webhook_deliveries (id, webhook_id, project, event_type, payload)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(Uuid::now_v7())
        .bind(hook_id)
        .bind(project)
        .bind(event_type)
        .bind(payload)
        .execute(pool)
        .await?;
        count += 1;
    }
    Ok(count)
}

#[derive(sqlx::FromRow)]
struct PendingRow {
    id: Uuid,
    webhook_id: Uuid,
    project: String,
    url: String,
    secret: String,
    event_type: String,
    payload: Value,
    attempts: i16,
}

/// Claims up to `limit` pending webhook deliveries for `platform-worker`.
pub async fn claim_pending_deliveries(
    pool: &PgPool,
    limit: i64,
) -> Result<Vec<PendingDelivery>, BaasError> {
    let rows = sqlx::query_as::<_, PendingRow>(
        "SELECT d.id, d.webhook_id, d.project, w.url, w.secret, d.event_type, d.payload, d.attempts
           FROM baas_webhook_deliveries d
           JOIN baas_webhooks w ON w.id = d.webhook_id
          WHERE d.status = 'pending' AND w.enabled = true
          ORDER BY d.created_at ASC
          LIMIT $1",
    )
    .bind(limit.clamp(1, 50))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| PendingDelivery {
            id: r.id,
            webhook_id: r.webhook_id,
            project: r.project,
            url: r.url,
            secret: r.secret,
            event_type: r.event_type,
            payload: r.payload,
            attempts: r.attempts,
        })
        .collect())
}

/// Records the outcome of a webhook delivery attempt from `platform-worker`.
pub async fn record_delivery_result(
    pool: &PgPool,
    delivery_id: Uuid,
    succeeded: bool,
    response_status: Option<i32>,
    last_error: Option<&str>,
    max_attempts: i16,
) -> Result<(), BaasError> {
    sqlx::query(
        "UPDATE baas_webhook_deliveries
            SET attempts = attempts + 1,
                response_status = $2,
                last_error = $3,
                status = CASE
                    WHEN $4 THEN 'delivered'
                    WHEN attempts + 1 >= $5 THEN 'failed'
                    ELSE 'pending'
                END,
                delivered_at = CASE WHEN $4 THEN now() ELSE delivered_at END
          WHERE id = $1",
    )
    .bind(delivery_id)
    .bind(response_status)
    .bind(last_error.map(|s| s.chars().take(500).collect::<String>()))
    .bind(succeeded)
    .bind(max_attempts)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct DeliveryRow {
    id: Uuid,
    webhook_id: Uuid,
    project: String,
    event_type: String,
    payload: Value,
    status: String,
    attempts: i16,
    response_status: Option<i32>,
    last_error: Option<String>,
    created_at: OffsetDateTime,
    delivered_at: Option<OffsetDateTime>,
}

/// Lists recent webhook deliveries for `project`.
pub async fn list_deliveries(
    pool: &PgPool,
    project: &str,
    limit: i64,
) -> Result<Vec<WebhookDelivery>, BaasError> {
    let rows = sqlx::query_as::<_, DeliveryRow>(
        "SELECT id, webhook_id, project, event_type, payload, status, attempts,
                response_status, last_error, created_at, delivered_at
           FROM baas_webhook_deliveries
          WHERE project = $1
          ORDER BY created_at DESC
          LIMIT $2",
    )
    .bind(project)
    .bind(limit.clamp(1, 100))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| WebhookDelivery {
            id: r.id,
            webhook_id: r.webhook_id,
            project: r.project,
            event_type: r.event_type,
            payload: r.payload,
            status: r.status,
            attempts: r.attempts,
            response_status: r.response_status,
            last_error: r.last_error,
            created_at: r.created_at,
            delivered_at: r.delivered_at,
        })
        .collect())
}

/// Appends one entry to the append-only `baas_request_logs` table.
#[expect(
    clippy::too_many_arguments,
    reason = "request log row fields map 1:1 to baas_request_logs columns"
)]
pub async fn record_request_log(
    pool: &PgPool,
    project: &str,
    method: &str,
    path: &str,
    status: u16,
    latency_ms: u64,
    auth_role: &str,
    user_id: Option<Uuid>,
) -> Result<(), BaasError> {
    let status_i16 = i16::try_from(status).unwrap_or(500);
    let lat_i32 = i32::try_from(latency_ms).unwrap_or(i32::MAX);
    let short_path: String = path.chars().take(256).collect();
    sqlx::query(
        "INSERT INTO baas_request_logs (project, method, path, status, latency_ms, auth_role, user_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(project)
    .bind(method)
    .bind(&short_path)
    .bind(status_i16)
    .bind(lat_i32)
    .bind(auth_role)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct RequestLogRow {
    id: i64,
    project: String,
    method: String,
    path: String,
    status: i16,
    latency_ms: i32,
    auth_role: String,
    user_id: Option<Uuid>,
    at: OffsetDateTime,
}

/// Lists recent API request logs for `project` (newest first).
pub async fn list_request_logs(
    pool: &PgPool,
    project: &str,
    limit: i64,
) -> Result<Vec<RequestLog>, BaasError> {
    let rows = sqlx::query_as::<_, RequestLogRow>(
        "SELECT id, project, method, path, status, latency_ms, auth_role, user_id, at
           FROM baas_request_logs
          WHERE project = $1
          ORDER BY id DESC
          LIMIT $2",
    )
    .bind(project)
    .bind(limit.clamp(1, 200))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| RequestLog {
            id: r.id,
            project: r.project,
            method: r.method,
            path: r.path,
            status: r.status,
            latency_ms: r.latency_ms,
            auth_role: r.auth_role,
            user_id: r.user_id,
            at: r.at,
        })
        .collect())
}
