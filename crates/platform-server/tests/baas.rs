#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "end-to-end integration tests exercise multi-step scenarios and assert loudly"
)]

use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt as _;
use platform_db::testing::TestDb;
use platform_server::config::Secret;
use platform_server::{AppState, Config, app};
use serde_json::{Value, json};
use tower::ServiceExt as _;
use uuid::Uuid;

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

async fn send_json(
    router: &axum::Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        builder = builder.header(*k, *v);
    }
    let req = if let Some(val) = body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&val).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    (status, json)
}

fn admin_headers() -> Vec<(&'static str, &'static str)> {
    vec![("authorization", "Bearer 0123456789abcdef0123456789abcdef")]
}

fn make_config(storage_dir: std::path::PathBuf) -> Config {
    Config {
        admin_token: Secret::new(TOKEN.to_owned()),
        storage_dir,
        ..Config::default()
    }
}

async fn bootstrap_project(router: &axum::Router, project: &str) -> (String, String) {
    let (status, _) = send_json(
        router,
        Method::PUT,
        &format!("/v1/projects/{project}/desired"),
        &admin_headers(),
        Some(json!({ "databases": ["main"], "buckets": ["uploads"] })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    let (st_anon, anon_body) = send_json(
        router,
        Method::POST,
        &format!("/v1/projects/{project}/keys"),
        &admin_headers(),
        Some(json!({ "name": "test-anon", "role": "anon" })),
    )
    .await;
    assert_eq!(st_anon, StatusCode::CREATED);

    let (st_srv, srv_body) = send_json(
        router,
        Method::POST,
        &format!("/v1/projects/{project}/keys"),
        &admin_headers(),
        Some(json!({ "name": "test-service", "role": "service_role" })),
    )
    .await;
    assert_eq!(st_srv, StatusCode::CREATED);

    (
        anon_body["secret_key"].as_str().unwrap().to_owned(),
        srv_body["secret_key"].as_str().unwrap().to_owned(),
    )
}

#[tokio::test]
async fn tables_rls_validation_and_real_postgres_sql_editor() {
    let db = TestDb::new().await;
    let tmp = std::env::temp_dir().join(format!("bp-baas-test-{}", Uuid::now_v7()));
    let config = make_config(tmp.clone());
    let state = AppState::new(&config, db.pool.clone()).unwrap();
    let router = app(&config, state);

    let (anon_key, srv_key) = bootstrap_project(&router, "shop").await;
    let (_other_anon, _other_srv) = bootstrap_project(&router, "other").await;

    // 1. Create a typed table `todos` with owner-scoped RLS.
    let (status, table) = send_json(
        &router,
        Method::POST,
        "/v1/projects/shop/tables",
        &admin_headers(),
        Some(json!({
            "name": "todos",
            "columns": [
                { "name": "title", "type": "text", "required": true },
                { "name": "slug", "type": "text", "unique": true },
                { "name": "done", "type": "boolean", "default": false },
                { "name": "priority", "type": "number", "default": 1 }
            ],
            "rules": {
                "list": "owner",
                "view": "owner",
                "create": "authenticated",
                "update": "owner",
                "delete": "owner"
            }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{table}");
    assert_eq!(table["name"], "todos");

    // 2. Sign up two end-users: Alice and Bob.
    let (s1, alice) = send_json(
        &router,
        Method::POST,
        "/api/v1/shop/auth/signup",
        &[("x-api-key", &anon_key)],
        Some(json!({ "email": "alice@example.com", "password": "password123", "name": "Alice" })),
    )
    .await;
    assert_eq!(s1, StatusCode::CREATED, "{alice}");
    let alice_jwt = alice["access_token"].as_str().unwrap().to_owned();

    let (s2, bob) = send_json(
        &router,
        Method::POST,
        "/api/v1/shop/auth/signup",
        &[("x-api-key", &anon_key)],
        Some(json!({ "email": "bob@example.com", "password": "password123", "name": "Bob" })),
    )
    .await;
    assert_eq!(s2, StatusCode::CREATED, "{bob}");
    let bob_jwt = bob["access_token"].as_str().unwrap().to_owned();

    // 3. Unauthenticated anon call is forbidden by RLS.
    let (st_anon_list, _) = send_json(
        &router,
        Method::GET,
        "/api/v1/shop/tables/todos/rows",
        &[("x-api-key", &anon_key)],
        None,
    )
    .await;
    assert_eq!(st_anon_list, StatusCode::FORBIDDEN);

    // 4. Cross-project API key isolation: `shop` key fails on `other`.
    let (st_cross, _) = send_json(
        &router,
        Method::GET,
        "/api/v1/other/tables",
        &[("x-api-key", &anon_key)],
        None,
    )
    .await;
    assert_eq!(st_cross, StatusCode::UNAUTHORIZED);

    // 5. Schema validation rejects wrong column type & missing required field.
    let alice_auth = format!("Bearer {alice_jwt}");
    let (st_bad_type, _) = send_json(
        &router,
        Method::POST,
        "/api/v1/shop/tables/todos/rows",
        &[("x-api-key", &anon_key), ("authorization", &alice_auth)],
        Some(json!({ "title": "Ship BaaS", "done": "not-a-bool" })),
    )
    .await;
    assert_eq!(st_bad_type, StatusCode::UNPROCESSABLE_ENTITY);

    // 6. Alice inserts a todo; Bob inserts a todo.
    let (st_a, row_a) = send_json(
        &router,
        Method::POST,
        "/api/v1/shop/tables/todos/rows",
        &[("x-api-key", &anon_key), ("authorization", &alice_auth)],
        Some(json!({ "title": "Alice task", "slug": "alice-1", "priority": 3 })),
    )
    .await;
    assert_eq!(st_a, StatusCode::CREATED, "{row_a}");
    assert_eq!(row_a["data"]["done"], false);
    let row_a_id = row_a["id"].as_str().unwrap();

    // Unique constraint rejects duplicate `slug`.
    let bob_auth = format!("Bearer {bob_jwt}");
    let (st_dup, _) = send_json(
        &router,
        Method::POST,
        "/api/v1/shop/tables/todos/rows",
        &[("x-api-key", &anon_key), ("authorization", &bob_auth)],
        Some(json!({ "title": "Duplicate slug", "slug": "alice-1" })),
    )
    .await;
    assert_eq!(st_dup, StatusCode::CONFLICT);

    let (st_b, row_b) = send_json(
        &router,
        Method::POST,
        "/api/v1/shop/tables/todos/rows",
        &[("x-api-key", &anon_key), ("authorization", &bob_auth)],
        Some(json!({ "title": "Bob task", "slug": "bob-1", "done": true, "priority": 1 })),
    )
    .await;
    assert_eq!(st_b, StatusCode::CREATED, "{row_b}");

    // 7. Owner RLS: Alice only sees her own row; Bob cannot update or delete Alice's row!
    let (st_list_a, list_a) = send_json(
        &router,
        Method::GET,
        "/api/v1/shop/tables/todos/rows",
        &[("x-api-key", &anon_key), ("authorization", &alice_auth)],
        None,
    )
    .await;
    assert_eq!(st_list_a, StatusCode::OK);
    assert_eq!(list_a["rows"].as_array().unwrap().len(), 1);
    assert_eq!(list_a["rows"][0]["data"]["title"], "Alice task");

    let (st_bob_patch, _) = send_json(
        &router,
        Method::PATCH,
        &format!("/api/v1/shop/tables/todos/rows/{row_a_id}"),
        &[("x-api-key", &anon_key), ("authorization", &bob_auth)],
        Some(json!({ "done": true })),
    )
    .await;
    assert_eq!(st_bob_patch, StatusCode::FORBIDDEN);

    let (st_bob_del, _) = send_json(
        &router,
        Method::DELETE,
        &format!("/api/v1/shop/tables/todos/rows/{row_a_id}"),
        &[("x-api-key", &anon_key), ("authorization", &bob_auth)],
        None,
    )
    .await;
    assert_eq!(st_bob_del, StatusCode::FORBIDDEN);

    // 8. `service_role` bypasses RLS and sees both rows.
    let (st_srv_list, srv_list) = send_json(
        &router,
        Method::GET,
        "/api/v1/shop/tables/todos/rows",
        &[("x-api-key", &srv_key)],
        None,
    )
    .await;
    assert_eq!(st_srv_list, StatusCode::OK);
    assert_eq!(srv_list["rows"].as_array().unwrap().len(), 2);

    // 9. Real PostgreSQL SQL Editor runs SELECT + WHERE + ORDER BY directly against `todos`!
    let (st_sql, sql_res) = send_json(
        &router,
        Method::POST,
        "/v1/projects/shop/sql",
        &admin_headers(),
        Some(json!({
            "sql": "SELECT title, done, priority FROM todos WHERE priority >= 2 ORDER BY priority DESC"
        })),
    )
    .await;
    assert_eq!(st_sql, StatusCode::OK, "{sql_res}");
    assert_eq!(sql_res["row_count"], 1);
    assert_eq!(sql_res["rows"][0]["title"], "Alice task");

    // SQL Editor refuses write queries and internal table access.
    for bad_sql in [
        "DELETE FROM todos",
        "SELECT * FROM baas_api_keys",
        "SELECT * FROM desired_states",
        "SELECT * FROM todos; DROP TABLE todos",
    ] {
        let (st_bad, _) = send_json(
            &router,
            Method::POST,
            "/v1/projects/shop/sql",
            &admin_headers(),
            Some(json!({ "sql": bad_sql })),
        )
        .await;
        assert!(
            st_bad == StatusCode::FORBIDDEN || st_bad == StatusCode::UNPROCESSABLE_ENTITY,
            "expected refusal for {bad_sql:?}, got {st_bad}"
        );
    }

    // 10. Append-only request logs recorded all `/api/v1/shop/*` calls.
    let (st_logs, logs_body) = send_json(
        &router,
        Method::GET,
        "/v1/projects/shop/logs",
        &admin_headers(),
        None,
    )
    .await;
    assert_eq!(st_logs, StatusCode::OK);
    assert!(logs_body["logs"].as_array().unwrap().len() >= 5);

    let _ = std::fs::remove_dir_all(&tmp);
    db.cleanup().await;
}

#[tokio::test]
async fn end_user_auth_lifecycle_refresh_rotation_and_admin_ban() {
    let db = TestDb::new().await;
    let tmp = std::env::temp_dir().join(format!("bp-auth-test-{}", Uuid::now_v7()));
    let config = make_config(tmp.clone());
    let state = AppState::new(&config, db.pool.clone()).unwrap();
    let router = app(&config, state);

    let (anon_key, _) = bootstrap_project(&router, "authdemo").await;

    // Signup
    let (st, signup) = send_json(
        &router,
        Method::POST,
        "/api/v1/authdemo/auth/signup",
        &[("x-api-key", &anon_key)],
        Some(json!({ "email": "dev@example.com", "password": "supersecret99", "name": "Dev" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{signup}");
    let user_id = signup["user"]["id"].as_str().unwrap().to_owned();
    let access1 = signup["access_token"].as_str().unwrap().to_owned();
    let refresh1 = signup["refresh_token"].as_str().unwrap().to_owned();

    // Duplicate email -> 409
    let (st_dup, _) = send_json(
        &router,
        Method::POST,
        "/api/v1/authdemo/auth/signup",
        &[("x-api-key", &anon_key)],
        Some(json!({ "email": "DEV@example.com", "password": "supersecret99" })),
    )
    .await;
    assert_eq!(st_dup, StatusCode::CONFLICT);

    // `/auth/me` returns authenticated user
    let auth1 = format!("Bearer {access1}");
    let (st_me, me) = send_json(
        &router,
        Method::GET,
        "/api/v1/authdemo/auth/me",
        &[("x-api-key", &anon_key), ("authorization", &auth1)],
        None,
    )
    .await;
    assert_eq!(st_me, StatusCode::OK);
    assert_eq!(me["user"]["email"], "dev@example.com");

    // Wrong password -> 401
    let (st_wrong, _) = send_json(
        &router,
        Method::POST,
        "/api/v1/authdemo/auth/login",
        &[("x-api-key", &anon_key)],
        Some(json!({ "email": "dev@example.com", "password": "wrongpassword" })),
    )
    .await;
    assert_eq!(st_wrong, StatusCode::UNAUTHORIZED);

    // Refresh rotates token; reusing old refresh fails with 401
    let (st_ref, refreshed) = send_json(
        &router,
        Method::POST,
        "/api/v1/authdemo/auth/refresh",
        &[("x-api-key", &anon_key)],
        Some(json!({ "refresh_token": refresh1 })),
    )
    .await;
    assert_eq!(st_ref, StatusCode::OK);
    let access2 = refreshed["access_token"].as_str().unwrap().to_owned();
    let refresh2 = refreshed["refresh_token"].as_str().unwrap().to_owned();

    let (st_replay, _) = send_json(
        &router,
        Method::POST,
        "/api/v1/authdemo/auth/refresh",
        &[("x-api-key", &anon_key)],
        Some(json!({ "refresh_token": refresh1 })),
    )
    .await;
    assert_eq!(st_replay, StatusCode::UNAUTHORIZED);

    // Admin bans the user -> JWT & login immediately refused
    let (st_ban, _) = send_json(
        &router,
        Method::PATCH,
        &format!("/v1/projects/authdemo/users/{user_id}"),
        &admin_headers(),
        Some(json!({ "disabled": true })),
    )
    .await;
    assert_eq!(st_ban, StatusCode::OK);

    let auth2 = format!("Bearer {access2}");
    let (st_me_banned, _) = send_json(
        &router,
        Method::GET,
        "/api/v1/authdemo/auth/me",
        &[("x-api-key", &anon_key), ("authorization", &auth2)],
        None,
    )
    .await;
    assert_eq!(st_me_banned, StatusCode::UNAUTHORIZED);

    let (st_login_banned, _) = send_json(
        &router,
        Method::POST,
        "/api/v1/authdemo/auth/login",
        &[("x-api-key", &anon_key)],
        Some(json!({ "email": "dev@example.com", "password": "supersecret99" })),
    )
    .await;
    assert_eq!(st_login_banned, StatusCode::FORBIDDEN);

    // Logout with revoked refresh token still returns 204 cleanly
    let (st_lo, _) = send_json(
        &router,
        Method::POST,
        "/api/v1/authdemo/auth/logout",
        &[("x-api-key", &anon_key)],
        Some(json!({ "refresh_token": refresh2 })),
    )
    .await;
    assert_eq!(st_lo, StatusCode::NO_CONTENT);

    let _ = std::fs::remove_dir_all(&tmp);
    db.cleanup().await;
}

#[tokio::test]
async fn storage_upload_download_signed_urls_and_realtime_sse() {
    let db = TestDb::new().await;
    let tmp = std::env::temp_dir().join(format!("bp-store-test-{}", Uuid::now_v7()));
    let config = make_config(tmp.clone());
    let state = AppState::new(&config, db.pool.clone()).unwrap();
    let router = app(&config, state.clone());

    let (anon_key, srv_key) = bootstrap_project(&router, "files").await;

    // 1. Create a private bucket `docs` with 4 KiB max file size.
    let (st_bkt, _) = send_json(
        &router,
        Method::POST,
        "/v1/projects/files/buckets",
        &admin_headers(),
        Some(json!({ "name": "docs", "public": false, "max_file_bytes": 4096 })),
    )
    .await;
    assert_eq!(st_bkt, StatusCode::CREATED);

    // 2. Upload real binary content via service_role.
    let payload = b"hello real backend platform storage bytes";
    let put_req = Request::builder()
        .method(Method::PUT)
        .uri("/api/v1/files/storage/buckets/docs/objects/guides/readme.txt")
        .header("x-api-key", &srv_key)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(payload.as_slice()))
        .unwrap();
    let put_resp = router.clone().oneshot(put_req).await.unwrap();
    assert_eq!(put_resp.status(), StatusCode::CREATED);

    // Oversized upload rejected with 413.
    let big_req = Request::builder()
        .method(Method::PUT)
        .uri("/api/v1/files/storage/buckets/docs/objects/too-big.bin")
        .header("x-api-key", &srv_key)
        .body(Body::from(vec![0_u8; 5000]))
        .unwrap();
    assert_eq!(
        router.clone().oneshot(big_req).await.unwrap().status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );

    // 3. Unauthenticated download on private bucket refused (401).
    let get_unauth = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/files/storage/buckets/docs/objects/guides/readme.txt")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.clone().oneshot(get_unauth).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    // 4. Generate expiring signed URL and download without auth headers!
    let (st_sign, sign_body) = send_json(
        &router,
        Method::POST,
        "/api/v1/files/storage/buckets/docs/sign",
        &[("x-api-key", &srv_key)],
        Some(json!({ "object_path": "guides/readme.txt", "expires_in": 300 })),
    )
    .await;
    assert_eq!(st_sign, StatusCode::OK, "{sign_body}");
    let signed_url = sign_body["url"].as_str().unwrap();

    let dl_req = Request::builder()
        .method(Method::GET)
        .uri(signed_url)
        .body(Body::empty())
        .unwrap();
    let dl_resp = router.clone().oneshot(dl_req).await.unwrap();
    assert_eq!(dl_resp.status(), StatusCode::OK);
    let dl_bytes = dl_resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&dl_bytes[..], payload);

    // Tampered signed URL is rejected.
    let bad_url = format!("{signed_url}0");
    let bad_dl = Request::builder()
        .method(Method::GET)
        .uri(&bad_url)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.clone().oneshot(bad_dl).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    // 5. Realtime SSE stream receives live `storage.docs.delete` event + webhook enqueued.
    let (st_wh, _) = send_json(
        &router,
        Method::POST,
        "/v1/projects/files/webhooks",
        &admin_headers(),
        Some(json!({
            "name": "storage-hook",
            "url": "http://127.0.0.1:61499/hook",
            "events": ["storage.*"]
        })),
    )
    .await;
    assert_eq!(st_wh, StatusCode::CREATED);

    let sse_req = Request::builder()
        .method(Method::GET)
        .uri(format!(
            "/api/v1/files/realtime?apikey={anon_key}&topic=storage.*"
        ))
        .body(Body::empty())
        .unwrap();
    let sse_resp = router.clone().oneshot(sse_req).await.unwrap();
    assert_eq!(sse_resp.status(), StatusCode::OK);
    assert!(
        sse_resp
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let mut sse_body = sse_resp.into_body();
    // First frame is `event: connected`
    let first_frame = tokio::time::timeout(Duration::from_secs(2), sse_body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let first_text = String::from_utf8(first_frame.into_data().unwrap().to_vec()).unwrap();
    assert!(first_text.contains("event: connected"), "{first_text}");

    // Delete the file -> triggers realtime SSE frame + pending webhook delivery!
    let remove_req = Request::builder()
        .method(Method::DELETE)
        .uri("/api/v1/files/storage/buckets/docs/objects/guides/readme.txt")
        .header("x-api-key", &srv_key)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.clone().oneshot(remove_req).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );

    let second_frame = tokio::time::timeout(Duration::from_secs(2), sse_body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let second_text = String::from_utf8(second_frame.into_data().unwrap().to_vec()).unwrap();
    assert!(
        second_text.contains("event: storage.docs.delete"),
        "{second_text}"
    );

    let (st_deliv, deliveries) = send_json(
        &router,
        Method::GET,
        "/v1/projects/files/webhooks/deliveries",
        &admin_headers(),
        None,
    )
    .await;
    assert_eq!(st_deliv, StatusCode::OK);
    assert_eq!(deliveries["deliveries"].as_array().unwrap().len(), 1);
    assert_eq!(
        deliveries["deliveries"][0]["event_type"],
        "storage.docs.delete"
    );

    let _ = std::fs::remove_dir_all(&tmp);
    db.cleanup().await;
}
