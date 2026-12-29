//! The Backend Platform's control API and `BaaS` data plane.
//!
//! - Control plane (`/v1/...`): desired state, reconciled provisioning operations, append-only
//!   audit trail, and Studio management APIs for tables, SQL, users, storage, keys, webhooks,
//!   and logs. Never links provider adapters or `reqwest` (D-013, T1).
//! - App data plane (`/api/v1/{project}/...`): per-project Auto-REST tables with RLS,
//!   end-user auth + JWTs, real file storage + signed URLs, and live SSE realtime streams.

pub mod auth;
pub mod baas;
pub mod config;
pub mod console;
pub mod error;
pub mod handlers;
pub mod middleware;
pub mod realtime;
pub mod shutdown;
pub mod storage_fs;

use std::sync::Arc;

use axum::Router;
use axum::routing::{delete, get, patch, post, put};
use sqlx::PgPool;
use tokio::sync::Semaphore;

pub use config::Config;
use realtime::RealtimeHub;
use storage_fs::BlobStore;

/// Shared state.
#[derive(Debug, Clone)]
pub struct AppState {
    /// The control & `BaaS` database.
    pub db: PgPool,
    /// The bootstrap admin token.
    pub admin_token: Arc<config::Secret>,
    /// Concurrency gate.
    pub gate: Arc<Semaphore>,
    /// Local object storage blob store.
    pub blobs: BlobStore,
    /// Per-project live SSE & webhook event hub.
    pub realtime: RealtimeHub,
}

impl AppState {
    /// Builds the state, refusing an empty or too-short admin token even when the
    /// config came from a path that skipped `Config::from_env` validation (an
    /// unauthenticated admin is worse than a failed start).
    pub fn new(config: &Config, db: PgPool) -> Result<Self, String> {
        if config.admin_token.expose().len() < config::MIN_ADMIN_TOKEN_LEN {
            return Err(format!(
                "the admin token is required: at least {} bytes",
                config::MIN_ADMIN_TOKEN_LEN
            ));
        }
        Ok(Self {
            db,
            admin_token: Arc::new(config.admin_token.clone()),
            gate: Arc::new(Semaphore::new(config.max_in_flight)),
            blobs: BlobStore::new(config.storage_dir.clone()),
            realtime: RealtimeHub::new(),
        })
    }
}

fn v1_json_routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/projects", get(handlers::list_projects))
        .route("/projects/{project}/desired", put(handlers::put_desired))
        .route("/projects/{project}", get(handlers::project_status))
        .route("/projects/{project}/overview", get(baas::admin_overview))
        .route(
            "/projects/{project}/settings",
            patch(baas::admin_update_settings),
        )
        .route(
            "/projects/{project}/keys",
            get(baas::admin_list_keys).post(baas::admin_create_key),
        )
        .route(
            "/projects/{project}/keys/{key_id}",
            delete(baas::admin_revoke_key),
        )
        .route(
            "/projects/{project}/tables",
            get(baas::data::admin_list_tables).post(baas::data::admin_create_table),
        )
        .route(
            "/projects/{project}/tables/{table}",
            get(baas::data::admin_get_table)
                .put(baas::data::admin_update_table)
                .delete(baas::data::admin_delete_table),
        )
        .route(
            "/projects/{project}/tables/{table}/rows",
            get(baas::data::admin_list_rows).post(baas::data::admin_insert_row),
        )
        .route(
            "/projects/{project}/tables/{table}/rows/{id}",
            patch(baas::data::admin_update_row).delete(baas::data::admin_delete_row),
        )
        .route("/projects/{project}/sql", post(baas::data::admin_run_sql))
        .route(
            "/projects/{project}/users",
            get(baas::auth::admin_list_users).post(baas::auth::admin_create_user),
        )
        .route(
            "/projects/{project}/users/{id}",
            patch(baas::auth::admin_update_user).delete(baas::auth::admin_delete_user),
        )
        .route(
            "/projects/{project}/users/{id}/revoke-sessions",
            post(baas::auth::admin_revoke_sessions),
        )
        .route(
            "/projects/{project}/buckets",
            get(baas::storage::admin_list_buckets).post(baas::storage::admin_create_bucket),
        )
        .route(
            "/projects/{project}/buckets/{bucket}",
            patch(baas::storage::admin_update_bucket).delete(baas::storage::admin_delete_bucket),
        )
        .route(
            "/projects/{project}/buckets/{bucket}/files",
            get(baas::storage::admin_list_files),
        )
        .route(
            "/projects/{project}/buckets/{bucket}/sign",
            post(baas::storage::admin_sign_url),
        )
        .route(
            "/projects/{project}/webhooks",
            get(baas::admin_list_webhooks).post(baas::admin_create_webhook),
        )
        .route(
            "/projects/{project}/webhooks/test",
            post(baas::admin_test_webhook),
        )
        .route(
            "/projects/{project}/webhooks/deliveries",
            get(baas::admin_list_deliveries),
        )
        .route(
            "/projects/{project}/webhooks/{id}",
            patch(baas::admin_toggle_webhook).delete(baas::admin_delete_webhook),
        )
        .route("/projects/{project}/logs", get(baas::admin_list_logs))
        .route("/operations", get(handlers::list_operations))
        .route("/operations/{id}", get(handlers::get_operation))
        .route("/operations/{id}/events", get(handlers::operation_events))
        .route("/operations/{id}/retry", post(handlers::retry_operation))
        .route("/operation-counts", get(handlers::operation_counts))
        .route("/audit", get(handlers::list_audit))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::require_admin,
        ))
        .route_layer(axum::middleware::from_fn_with_state(
            state.gate.clone(),
            middleware::shed_load,
        ))
}

fn api_json_routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/{project}/auth/signup", post(baas::auth::api_signup))
        .route("/{project}/auth/login", post(baas::auth::api_login))
        .route("/{project}/auth/refresh", post(baas::auth::api_refresh))
        .route("/{project}/auth/logout", post(baas::auth::api_logout))
        .route("/{project}/auth/me", get(baas::auth::api_me))
        .route("/{project}/tables", get(baas::data::api_list_tables))
        .route(
            "/{project}/tables/{table}/rows",
            get(baas::data::api_list_rows).post(baas::data::api_insert_row),
        )
        .route(
            "/{project}/tables/{table}/rows/{id}",
            get(baas::data::api_get_row)
                .patch(baas::data::api_update_row)
                .delete(baas::data::api_delete_row),
        )
        .route(
            "/{project}/storage/buckets/{bucket}/objects",
            get(baas::storage::api_list_objects),
        )
        .route(
            "/{project}/storage/buckets/{bucket}/sign",
            post(baas::storage::api_sign_url),
        )
        .route_layer(axum::middleware::from_fn(baas::api_cors))
        .route_layer(axum::middleware::from_fn_with_state(
            state.gate.clone(),
            middleware::shed_load,
        ))
}

/// The router with the whole middleware stack.
pub fn app(config: &Config, state: AppState) -> Router {
    let v1_json = v1_json_routes(&state);
    let api_json = api_json_routes(&state);

    // ATTACK(no-fallback)
    let mut core_router = Router::new()
        .route("/livez", get(handlers::livez))
        .route("/readyz", get(handlers::readyz))
        .nest("/v1", v1_json)
        .nest("/api/v1", api_json)
        .with_state(state.clone());
    if let Some(dir) = config.console_dir.as_deref() {
        core_router = console::mount(core_router, dir);
    }
    let core_wrapped = middleware::apply(core_router, config);

    // Binary object storage upload/download routes (larger body cap: `config.max_upload_bytes`).
    let storage_admin = Router::new()
        .route(
            "/v1/projects/{project}/buckets/{bucket}/files/{*path}",
            get(baas::storage::admin_download_file)
                .put(baas::storage::admin_upload_file)
                .delete(baas::storage::admin_delete_file),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::require_admin,
        ));
    let storage_api = Router::new()
        .route(
            "/api/v1/{project}/storage/buckets/{bucket}/objects/{*path}",
            get(baas::storage::api_download_object)
                .put(baas::storage::api_upload_object)
                .delete(baas::storage::api_delete_object),
        )
        .route_layer(axum::middleware::from_fn(baas::api_cors));
    let storage_router = middleware::apply_outer_stream(
        storage_admin.merge(storage_api).with_state(state.clone()),
        Some(config.max_upload_bytes),
    );

    // Long-lived Realtime SSE routes (exempt from the 2s unary response timeout).
    let sse_admin = Router::new()
        .route("/v1/projects/{project}/realtime", get(baas::admin_realtime))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::require_admin,
        ));
    let sse_api = Router::new()
        .route("/api/v1/{project}/realtime", get(baas::api_realtime))
        .route_layer(axum::middleware::from_fn(baas::api_cors));
    let sse_router =
        middleware::apply_outer_stream(sse_admin.merge(sse_api).with_state(state), None);

    core_wrapped.merge(storage_router).merge(sse_router)
}
