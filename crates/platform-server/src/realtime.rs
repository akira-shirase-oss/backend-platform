//! In-process per-project Realtime event hub (Server-Sent Events) and webhook event dispatch.
//!
//! Zero external HTTP calls happen here: webhook deliveries are enqueued in PostgreSQL
//! (`baas_webhook_deliveries`) and delivered asynchronously by `platform-worker`, preserving T1.

use std::collections::HashMap;
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use http_body_util::combinators::BoxBody;
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use tokio::sync::{broadcast, mpsc};
use uuid::Uuid;

/// Maximum buffered realtime events per project channel.
const CHANNEL_CAPACITY: usize = 256;

/// One structured realtime event published on a project's stream.
#[derive(Debug, Clone, Serialize)]
pub struct RealtimeEvent {
    pub id: Uuid,
    pub project: String,
    /// Hierarchical topic, e.g. `db.todos`, `auth.users`, `storage.uploads`.
    pub topic: String,
    /// Action name, e.g. `insert`, `update`, `delete`, `signup`, `upload`.
    pub action: String,
    pub resource_id: String,
    pub payload: Value,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

impl RealtimeEvent {
    /// Constructs a new realtime event stamped with the current UTC time.
    pub fn new(
        project: impl Into<String>,
        topic: impl Into<String>,
        action: impl Into<String>,
        resource_id: impl Into<String>,
        payload: Value,
    ) -> Self {
        Self {
            id: Uuid::now_v7(),
            project: project.into(),
            topic: topic.into(),
            action: action.into(),
            resource_id: resource_id.into(),
            payload,
            at: OffsetDateTime::now_utc(),
        }
    }

    /// Event type string used for webhook matching, e.g. `db.todos.insert`.
    pub fn event_type(&self) -> String {
        format!("{}.{}", self.topic, self.action)
    }
}

/// Shared broadcast hub keyed by project slug.
#[derive(Debug, Clone, Default)]
pub struct RealtimeHub {
    channels: Arc<RwLock<HashMap<String, broadcast::Sender<RealtimeEvent>>>>,
}

impl RealtimeHub {
    /// Creates an empty hub.
    pub fn new() -> Self {
        Self::default()
    }

    fn sender_for(&self, project: &str) -> broadcast::Sender<RealtimeEvent> {
        if let Ok(guard) = self.channels.read()
            && let Some(tx) = guard.get(project)
        {
            return tx.clone();
        }
        let mut guard = self
            .channels
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .entry(project.to_owned())
            .or_insert_with(|| broadcast::channel(CHANNEL_CAPACITY).0)
            .clone()
    }

    /// Subscribes to live events for `project`.
    pub fn subscribe(&self, project: &str) -> broadcast::Receiver<RealtimeEvent> {
        self.sender_for(project).subscribe()
    }

    /// Broadcasts `event` to all connected SSE listeners and enqueues matching webhooks in DB.
    pub async fn emit(&self, pool: &PgPool, event: RealtimeEvent) {
        let tx = self.sender_for(&event.project);
        let _ = tx.send(event.clone());
        let event_type = event.event_type();
        let webhook_payload = serde_json::to_value(&event).unwrap_or(Value::Null);
        if let Err(err) = platform_db::baas::webhooks::enqueue_webhook_event(
            pool,
            &event.project,
            &event_type,
            &webhook_payload,
        )
        .await
        {
            tracing::warn!(error = %err, "failed to enqueue webhook deliveries");
        }
    }
}

fn topic_matches(filter: &str, topic: &str) -> bool {
    if filter.is_empty() || filter == "*" {
        return true;
    }
    if filter == topic {
        return true;
    }
    if let Some(prefix) = filter.strip_suffix(".*") {
        return topic == prefix || topic.starts_with(&format!("{prefix}."));
    }
    false
}

struct MpscSseBody {
    rx: mpsc::Receiver<Bytes>,
}

impl HttpBody for MpscSseBody {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(chunk)) => Poll::Ready(Some(Ok(http_body::Frame::data(chunk)))),
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

/// Builds a streaming `text/event-stream` HTTP response forwarding matching project events.
pub fn sse_response(
    mut rx: broadcast::Receiver<RealtimeEvent>,
    project: String,
    topic_filter: String,
) -> Response {
    let (tx, body_rx) = mpsc::channel::<Bytes>(64);
    tokio::spawn(async move {
        let ready_line = format!(
            "event: connected\ndata: {{\"project\":\"{project}\",\"topic\":\"{topic_filter}\"}}\n\n"
        );
        if tx.send(Bytes::from(ready_line)).await.is_err() {
            return;
        }
        let mut heartbeat = tokio::time::interval(Duration::from_secs(15));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        // Consume the immediate first tick.
        heartbeat.tick().await;
        loop {
            tokio::select! {
                _ = heartbeat.tick() => {
                    if tx.send(Bytes::from_static(b": keep-alive\n\n")).await.is_err() {
                        break;
                    }
                }
                recv = rx.recv() => {
                    match recv {
                        Ok(ev) => {
                            if !topic_matches(&topic_filter, &ev.topic) {
                                continue;
                            }
                            if let Ok(json) = serde_json::to_string(&ev) {
                                let frame = format!(
                                    "id: {}\nevent: {}\ndata: {json}\n\n",
                                    ev.id,
                                    ev.event_type()
                                );
                                if tx.send(Bytes::from(frame)).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            if tx.send(Bytes::from_static(b": lagged\n\n")).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    });

    let boxed: BoxBody<Bytes, Infallible> = BoxBody::new(MpscSseBody { rx: body_rx });
    let mut response = Response::new(Body::new(boxed));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );
    response
}
