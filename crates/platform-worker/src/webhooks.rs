//! Outbound webhook delivery loop run inside `platform-worker`.
//!
//! `platform-server` never makes outbound HTTP calls (T1); it enqueues pending webhook
//! deliveries in PostgreSQL and this loop claims, HMAC-signs, delivers, and records them.

use std::time::Duration;

use platform_db::baas::webhooks::{
    PendingDelivery, claim_pending_deliveries, record_delivery_result,
};
use platform_db::crypto::hmac_sha256_hex;
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;

const MAX_WEBHOOK_ATTEMPTS: i16 = 3;

/// Delivers one pending webhook over HTTP POST with `X-BP-Signature: sha256=<hmac>`.
pub async fn deliver_one(client: &reqwest::Client, pool: &PgPool, delivery: &PendingDelivery) {
    let body = serde_json::to_vec(&delivery.payload).unwrap_or_default();
    let sig = hmac_sha256_hex(delivery.secret.as_bytes(), &body);
    let resp = client
        .post(&delivery.url)
        .header("content-type", "application/json")
        .header("x-bp-event", &delivery.event_type)
        .header("x-bp-delivery", delivery.id.to_string())
        .header("x-bp-signature", format!("sha256={sig}"))
        .body(body)
        .send()
        .await;

    let (succeeded, status_code, last_error) = match resp {
        Ok(r) => {
            let code = i32::from(r.status().as_u16());
            let ok = r.status().is_success();
            let err = if ok {
                None
            } else {
                Some(format!("webhook target returned HTTP {code}"))
            };
            (ok, Some(code), err)
        }
        Err(err) => (false, None, Some(err.to_string())),
    };

    if let Err(db_err) = record_delivery_result(
        pool,
        delivery.id,
        succeeded,
        status_code,
        last_error.as_deref(),
        MAX_WEBHOOK_ATTEMPTS,
    )
    .await
    {
        tracing::warn!(error = %db_err, delivery = %delivery.id, "failed to record webhook delivery result");
    }
}

/// Polls PostgreSQL for pending webhook deliveries until `cancel` is triggered.
pub async fn run_webhook_loop(pool: PgPool, cancel: CancellationToken) {
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        tracing::error!("failed to build webhook http client");
        return;
    };

    loop {
        if cancel.is_cancelled() {
            return;
        }
        match claim_pending_deliveries(&pool, 20).await {
            Ok(batch) if !batch.is_empty() => {
                for delivery in &batch {
                    if cancel.is_cancelled() {
                        return;
                    }
                    deliver_one(&client, &pool, delivery).await;
                }
            }
            Ok(_) => {
                tokio::select! {
                    () = cancel.cancelled() => return,
                    () = tokio::time::sleep(Duration::from_millis(500)) => {}
                }
            }
            Err(err) => {
                tracing::debug!(error = %err, "webhook poll failed; retrying");
                tokio::select! {
                    () = cancel.cancelled() => return,
                    () = tokio::time::sleep(Duration::from_secs(1)) => {}
                }
            }
        }
    }
}
