//! The control API in process, against a real PostgreSQL.
#![allow(
    clippy::unwrap_used,
    reason = "test helpers: a panic is the failure report"
)]

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt as _;
use platform_db::testing::TestDb;
use platform_server::config::Secret;
use platform_server::{AppState, Config, app};
use serde_json::{Value, json};
use tower::ServiceExt as _;

const TOKEN: &str = "test-admin-token-0123456789abcdef";

fn config() -> Config {
    Config {
        admin_token: Secret::new(TOKEN.to_owned()),
        ..Config::default()
    }
}

fn router(db: &TestDb) -> Router {
    let config = config();
    app(&config, AppState::new(&config, db.pool.clone()).unwrap())
}

async fn call(
    router: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
    extra: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"));
    for (name, value) in extra {
        request = request.header(*name, *value);
    }
    let request = match body {
        Some(body) => request
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, value)
}

fn starter() -> Value {
    json!({ "databases": ["main"], "buckets": ["files"], "identity": { "clients": ["web"] } })
}

#[tokio::test]
async fn desired_state_is_admitted_and_visible_with_its_operation() {
    let db = TestDb::new().await;
    let r = router(&db);
    let (status, headers, body) =
        call(&r, "PUT", "/v1/projects/shop/desired", Some(starter()), &[]).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(body["steps"], 5);
    let id = body["operation_id"].as_str().unwrap().to_owned();
    assert_eq!(headers[header::LOCATION], format!("/v1/operations/{id}"));

    let (status, _, op) = call(&r, "GET", &format!("/v1/operations/{id}"), None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(op["status"], "pending");
    let names: Vec<_> = op["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["provider_name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        names,
        [
            "p_shop_main_owner",
            "p_shop_main",
            "p-shop-files",
            "p-shop-realm",
            "p-shop-web"
        ]
    );

    let (status, _, project) = call(&r, "GET", "/v1/projects/shop", None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(project["desired_revision"], 1);
    assert_eq!(
        project["observed"],
        json!([]),
        "nothing observed until a worker reports it"
    );
    assert_eq!(project["latest_operation"]["id"], id.as_str());

    let (status, _, counts) = call(&r, "GET", "/v1/operation-counts", None, &[]).await;
    assert_eq!(
        (status, counts["pending"].clone()),
        (StatusCode::OK, json!(1))
    );
    db.cleanup().await;
}

#[tokio::test]
async fn bad_requests_are_refused_with_the_envelope() {
    let db = TestDb::new().await;
    let r = router(&db);
    for (uri, body) in [
        ("/v1/projects/Shop/desired", starter()),
        (
            "/v1/projects/shop/desired",
            json!({ "databases": ["main"], "cache": ["x"] }),
        ),
        ("/v1/projects/shop/desired", json!({})),
        (
            "/v1/projects/shop/desired",
            json!({ "buckets": ["a", "a"] }),
        ),
    ] {
        let (status, headers, body) = call(&r, "PUT", uri, Some(body), &[]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri} {body}");
        assert_eq!(body["error"]["code"], "invalid_request");
        assert_eq!(
            body["error"]["request_id"].as_str(),
            headers["x-request-id"].to_str().ok()
        );
    }
    let (status, _, body) = call(&r, "GET", "/v1/operations/not-a-uuid", None, &[]).await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (StatusCode::BAD_REQUEST, json!("invalid_request"))
    );
    let (status, _, body) = call(
        &r,
        "GET",
        "/v1/operations/0190f3f0-0000-7000-8000-000000000000",
        None,
        &[],
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (StatusCode::NOT_FOUND, json!("not_found"))
    );
    let huge = json!({ "databases": ["main"], "pad": "x".repeat(20_000) });
    let (status, _, body) = call(&r, "PUT", "/v1/projects/shop/desired", Some(huge), &[]).await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (StatusCode::PAYLOAD_TOO_LARGE, json!("payload_too_large"))
    );
    let (status, _, _) = call(
        &r,
        "PUT",
        "/v1/projects/shop/desired",
        Some(starter()),
        &[("idempotency-key", &"k".repeat(129))],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    db.cleanup().await;
}

#[tokio::test]
async fn credentials_are_required() {
    let db = TestDb::new().await;
    let r = router(&db);
    for authorization in [
        None,
        Some("Bearer wrong-token-wrong-token-wrong-token"),
        Some(TOKEN),
    ] {
        let mut request = Request::builder().uri("/v1/operation-counts");
        if let Some(value) = authorization {
            request = request.header(header::AUTHORIZATION, value);
        }
        let response = r
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{authorization:?}"
        );
    }
    let response = r
        .clone()
        .oneshot(
            Request::builder()
                .uri("/livez")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "probes need no credentials"
    );
    db.cleanup().await;
}

#[tokio::test]
async fn idempotency_and_the_in_flight_cap_are_enforced_at_admission() {
    let db = TestDb::new().await;
    let r = router(&db);
    let key = [("idempotency-key", "req-1")];
    let (_, _, first) = call(
        &r,
        "PUT",
        "/v1/projects/shop/desired",
        Some(starter()),
        &key,
    )
    .await;
    let (status, _, again) = call(
        &r,
        "PUT",
        "/v1/projects/shop/desired",
        Some(starter()),
        &key,
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(
        (again["operation_id"].clone(), again["replayed"].clone()),
        (first["operation_id"].clone(), json!(true))
    );
    let (status, _, body) = call(
        &r,
        "PUT",
        "/v1/projects/shop/desired",
        Some(json!({"buckets": ["x"]})),
        &key,
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (StatusCode::CONFLICT, json!("idempotency_conflict"))
    );
    for _ in 1..platform_db::MAX_IN_FLIGHT_PER_PROJECT {
        let (status, _, _) =
            call(&r, "PUT", "/v1/projects/shop/desired", Some(starter()), &[]).await;
        assert_eq!(status, StatusCode::ACCEPTED);
    }
    let (status, headers, body) =
        call(&r, "PUT", "/v1/projects/shop/desired", Some(starter()), &[]).await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (StatusCode::TOO_MANY_REQUESTS, json!("too_many_operations"))
    );
    assert_eq!(headers[header::RETRY_AFTER], "1");
    let id = first["operation_id"].as_str().unwrap();
    let (status, _, body) =
        call(&r, "POST", &format!("/v1/operations/{id}/retry"), None, &[]).await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (StatusCode::CONFLICT, json!("not_partial"))
    );
    db.cleanup().await;
}

/// Control plane down: management answers 503 `control_plane_unavailable`, quickly, and
/// readiness fails — never a fabricated success.
#[tokio::test]
async fn a_dead_control_database_is_reported_honestly() {
    let settings = platform_db::PoolSettings {
        acquire_timeout: Duration::from_millis(300),
        ..platform_db::PoolSettings::default()
    };
    let dead =
        platform_db::connect_lazy("postgres://platform:x@127.0.0.1:1/platform", &settings).unwrap();
    let config = config();
    let r = app(&config, AppState::new(&config, dead).unwrap());
    let started = std::time::Instant::now();
    let (status, _, body) = call(&r, "GET", "/v1/projects/shop", None, &[]).await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            json!("control_plane_unavailable")
        )
    );
    let (status, _, _) = call(&r, "PUT", "/v1/projects/shop/desired", Some(starter()), &[]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let (status, _, _) = call(&r, "GET", "/readyz", None, &[]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "refusals are fast: {:?}",
        started.elapsed()
    );
}

/// An empty or too-short admin token is refused at `AppState::new` (the review's item 9):
/// a config that skipped `from_env` validation must not produce a state that
/// authenticates `Bearer ` — anything or nothing — as admin.
#[tokio::test]
async fn an_empty_or_short_admin_token_is_refused() {
    let settings = platform_db::PoolSettings::default();
    let dead =
        platform_db::connect_lazy("postgres://platform:x@127.0.0.1:1/platform", &settings).unwrap();
    for token in ["", "short", "0123456789012345678901234567890"] {
        let config = Config {
            admin_token: Secret::new(token.to_owned()),
            ..Config::default()
        };
        assert!(
            AppState::new(&config, dead.clone()).is_err(),
            "a {len}-byte token must be refused",
            len = token.len()
        );
    }
    let config = Config {
        admin_token: Secret::new(TOKEN.to_owned()),
        ..Config::default()
    };
    assert!(AppState::new(&config, dead).is_ok());
}

/// No secret reaches the server's logs (D-015, F11): the admin token, database passwords
/// and credential-shaped URLs, across success, refusal and a dead database.
#[tokio::test]
async fn no_secret_reaches_the_server_logs() {
    let (logs, _capture) = platform_db::logcheck::capture();
    let db = TestDb::new().await;
    let r = router(&db);
    let _ = call(
        &r,
        "PUT",
        "/v1/projects/shop/desired",
        Some(starter()),
        &[("idempotency-key", "k-1")],
    )
    .await;
    let _ = call(
        &r,
        "PUT",
        "/v1/projects/shop/desired",
        Some(json!({"cache": 1})),
        &[],
    )
    .await;
    let _ = call(&r, "GET", "/v1/projects/shop", None, &[]).await;
    let wrong = r
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/operation-counts")
                .header(
                    header::AUTHORIZATION,
                    "Bearer wrong-token-wrong-token-wrong-token",
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    let settings = platform_db::PoolSettings {
        acquire_timeout: Duration::from_millis(300),
        ..platform_db::PoolSettings::default()
    };
    let dead = platform_db::connect_lazy(
        "postgres://platform:hunter2-secret@127.0.0.1:1/platform",
        &settings,
    )
    .unwrap();
    let config = config();
    let dead_router = app(&config, AppState::new(&config, dead).unwrap());
    let (status, _, _) = call(&dead_router, "GET", "/v1/projects/shop", None, &[]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let text = logs.text();
    assert!(
        text.contains("control database unavailable"),
        "the capture saw the server's logs"
    );
    platform_db::logcheck::assert_no_leaks(&text, &[TOKEN, "hunter2-secret", "k-1"], "server logs");
    db.cleanup().await;
}

/// Fleet listing, operation listing + filters, operation event timeline, and append-only
/// audit log all require admin auth, validate filters, and report honest state.
#[tokio::test]
async fn projects_operations_events_and_audit_endpoints_work_and_enforce_auth() {
    let db = TestDb::new().await;
    let r = router(&db);

    // Anonymous requests to every new route are refused with 401.
    for path in [
        "/v1/projects",
        "/v1/operations",
        "/v1/audit",
        "/v1/operations/018f2f0e-3c1a-7cc0-9e1e-3f1f6b7f9a01/events",
    ] {
        let resp = r
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "route {path}");
    }

    // Seed two projects; replay one write with an idempotency key.
    let (s1, _, op1) = call(
        &r,
        "PUT",
        "/v1/projects/shop/desired",
        Some(starter()),
        &[("idempotency-key", "seed-shop-1")],
    )
    .await;
    assert_eq!(s1, StatusCode::ACCEPTED);
    let (s1_replay, _, _) = call(
        &r,
        "PUT",
        "/v1/projects/shop/desired",
        Some(starter()),
        &[("idempotency-key", "seed-shop-1")],
    )
    .await;
    assert_eq!(s1_replay, StatusCode::ACCEPTED);
    let (s2, _, op2) = call(
        &r,
        "PUT",
        "/v1/projects/blog/desired",
        Some(json!({"buckets": ["uploads"]})),
        &[],
    )
    .await;
    assert_eq!(s2, StatusCode::ACCEPTED);

    // GET /v1/projects lists both projects with planned vs observed counts.
    let (status, _, body) = call(&r, "GET", "/v1/projects", None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let projects = body["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 2);
    let shop = projects.iter().find(|p| p["project"] == "shop").unwrap();
    assert_eq!(shop["desired_revision"], json!(1));
    assert_eq!(shop["desired_count"], json!(5));
    assert_eq!(shop["observed_count"], json!(0));
    assert_eq!(shop["latest_operation_state"], json!("pending"));

    // GET /v1/operations supports project and state filters and refuses invalid ones.
    let (status, _, body) = call(
        &r,
        "GET",
        "/v1/operations?project=blog&state=pending",
        None,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ops = body["operations"].as_array().unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0]["id"], op2["operation_id"]);
    assert_eq!(ops[0]["step_count"], json!(1));
    assert_eq!(ops[0]["done_count"], json!(0));

    let (bad_state, _, _) = call(&r, "GET", "/v1/operations?state=bogus", None, &[]).await;
    assert_eq!(bad_state, StatusCode::BAD_REQUEST);

    // GET /v1/operations/{id}/events returns the append-only timeline, 404 for unknown id.
    let op1_id = op1["operation_id"].as_str().unwrap();
    let (status, _, body) = call(
        &r,
        "GET",
        &format!("/v1/operations/{op1_id}/events"),
        None,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let events = body["events"].as_array().unwrap();
    assert!(!events.is_empty() && events[0]["event"] == json!("created"));

    let (missing, _, _) = call(
        &r,
        "GET",
        "/v1/operations/018f2f0e-3c1a-7cc0-9e1e-3f1f6b7f9a01/events",
        None,
        &[],
    )
    .await;
    assert_eq!(missing, StatusCode::NOT_FOUND);

    // GET /v1/audit records accepted and replayed writes and filters by project.
    let (status, _, body) = call(&r, "GET", "/v1/audit?project=shop", None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let audit = body["events"].as_array().unwrap();
    assert_eq!(audit.len(), 2);
    assert_eq!(audit[0]["outcome"], json!("replayed"));
    assert_eq!(audit[1]["outcome"], json!("accepted"));
    assert_eq!(audit[0]["action"], json!("put_desired"));

    db.cleanup().await;
}

/// Static console serving (`BP_CONSOLE_DIR`): redirects `/` to `/console/`, serves static
/// files and SPA fallback with SHA-256 CSP, refuses path traversal and missing assets.
#[tokio::test]
async fn console_serving_enforces_csp_spa_fallback_and_path_bounds() {
    let db = TestDb::new().await;
    let dir = std::env::temp_dir().join(format!("bp-console-test-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("_app")).unwrap();
    let html = "<!doctype html><html><head><script>console.log('boot')</script></head><body>console</body></html>";
    std::fs::write(dir.join("index.html"), html).unwrap();
    std::fs::write(dir.join("_app/main.js"), "export const ok = true;").unwrap();

    let mut cfg = config();
    cfg.console_dir = Some(dir.clone());
    let r = app(&cfg, AppState::new(&cfg, db.pool.clone()).unwrap());

    // Root redirects to /console/
    let root = r
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(root.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(root.headers()[header::LOCATION], "/console/");

    // /console/ serves index.html with SHA-256 CSP and hardening headers.
    let index = r
        .clone()
        .oneshot(
            Request::builder()
                .uri("/console/")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(index.status(), StatusCode::OK);
    let csp = index.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap();
    assert!(csp.contains("default-src 'none'"), "csp: {csp}");
    assert!(csp.contains("'sha256-"), "inline script hashed: {csp}");
    assert_eq!(index.headers()[header::X_FRAME_OPTIONS], "DENY");
    assert_eq!(index.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");

    // Static asset served with JS content-type.
    let js = r
        .clone()
        .oneshot(
            Request::builder()
                .uri("/console/_app/main.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(js.status(), StatusCode::OK);
    assert!(
        js.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/javascript")
    );

    // Client-side SPA route falls back to index.html; missing .js returns 404.
    let spa = r
        .clone()
        .oneshot(
            Request::builder()
                .uri("/console/projects/shop")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(spa.status(), StatusCode::OK);

    let missing_js = r
        .clone()
        .oneshot(
            Request::builder()
                .uri("/console/_app/missing.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_js.status(), StatusCode::NOT_FOUND);

    // Path traversal never escapes console_dir.
    let escape = r
        .clone()
        .oneshot(
            Request::builder()
                .uri("/console/..%2f..%2fetc%2fpasswd")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let escape_bytes = escape.into_body().collect().await.unwrap().to_bytes();
    assert!(
        !String::from_utf8_lossy(&escape_bytes).contains("root:"),
        "traversal must not read host files"
    );

    let _ = std::fs::remove_dir_all(&dir);
    db.cleanup().await;
}
