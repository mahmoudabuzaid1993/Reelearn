//! Customer-owned storage against the real S3-compatible service the dev stack and CI run.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use reelearn_api::s3::Storage;
use reelearn_api::seed::seed_demo;
use reelearn_api::services::storage;
use reelearn_api::{build_router, AppState, Config};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

async fn call(
    router: &Router,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(format!("/v1{path}"));
    if let Some(t) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    let req = match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .expect("request");
    let resp = router.clone().oneshot(req).await.expect("response");
    let status = resp.status();
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_company_bucket_takes_new_files_and_old_ones_are_still_found(pool: PgPool) {
    let prefix = format!("test:{}:", uuid::Uuid::new_v4().simple());
    let state = AppState::for_tests(Config::for_tests("postgres://unused"), pool, &prefix)
        .await
        .expect("state");
    seed_demo(&state).await.expect("seed");
    let router = build_router(state.clone());
    let c = state.config.clone();
    state
        .storage
        .ensure_bucket(&state.http)
        .await
        .expect("platform bucket");
    // The company's own bucket, on the same service.
    let bucket = format!("customer-{}", uuid::Uuid::new_v4().simple());
    let own = Storage::new(
        &c.s3_endpoint,
        &c.s3_endpoint,
        &bucket,
        &c.s3_region,
        &c.s3_access_key,
        &c.s3_secret_key,
    )
    .expect("storage");
    own.ensure_bucket(&state.http)
        .await
        .expect("company bucket");

    let (_, v) = call(
        &router,
        Method::POST,
        "/auth/otp/request",
        None,
        Some(json!({ "tenant_slug": "alwadi", "phone": "+966500000001" })),
    )
    .await;
    let (_, v) = call(&router, Method::POST, "/auth/otp/verify", None, Some(json!({ "challenge_id": v["challenge_id"], "code": "1234", "device": { "device_id": "t", "platform": "web" } }))).await;
    let admin = v["access_token"].as_str().expect("token").to_string();
    let (_, t) = call(&router, Method::GET, "/admin/tenant", Some(&admin), None).await;
    let tenant: uuid::Uuid = t["id"].as_str().expect("id").parse().expect("uuid");

    // A file from before the switch lives in the platform's bucket.
    let old_key = format!("uploads/{tenant}/old-{}.txt", uuid::Uuid::new_v4().simple());
    state
        .storage
        .put_bytes(&state.http, &old_key, "text/plain", b"old".to_vec())
        .await
        .expect("old file");
    assert_eq!(
        storage::for_tenant(&state, tenant).await.bucket_name(),
        c.s3_bucket
    );

    // The check behind the Test button, called directly: a development server skips live checks.
    let cfg = |secret: &str| {
        json!({ "bucket": bucket, "access_key": c.s3_access_key, "secret_key": secret, "endpoint": c.s3_endpoint, "region": c.s3_region })
            .as_object()
            .cloned()
            .expect("object")
    };
    let wrong = storage::from_config(&cfg("not-the-secret")).expect("config");
    let why = storage::check(&state.http, &wrong)
        .await
        .expect_err("wrong keys are refused");
    assert!(why.contains("could not write to the bucket"), "{why}");
    let right = storage::from_config(&cfg(&c.s3_secret_key)).expect("config");
    storage::check(&state.http, &right)
        .await
        .expect("writes, reads and deletes a file for real");

    let (s, v) = call(
        &router,
        Method::PUT,
        "/admin/integrations/storage",
        Some(&admin),
        Some(Value::Object(cfg(&c.s3_secret_key))),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "connected");
    assert_eq!(v["public_config"]["secret_key"], "••••");

    // New files go to the company's bucket and are found there.
    let now = storage::for_tenant(&state, tenant).await;
    assert_eq!(now.bucket_name(), bucket);
    let new_key = format!("uploads/{tenant}/new-{}.txt", uuid::Uuid::new_v4().simple());
    now.put_bytes(&state.http, &new_key, "text/plain", b"new".to_vec())
        .await
        .expect("new file");
    storage::wrote(&state, tenant, &new_key).await;
    assert_eq!(
        storage::for_key(&state, &new_key).await.bucket_name(),
        bucket
    );
    assert_eq!(
        state.storage.has(&state.http, &new_key).await,
        Some(false),
        "nothing leaks into the platform bucket"
    );
    // The old file is still read from where it was written.
    assert_eq!(
        storage::for_key(&state, &old_key).await.bucket_name(),
        c.s3_bucket
    );
    // The link a browser gets points at the company's bucket and works.
    let link = storage::presign_get(&state, &new_key).await;
    assert!(link.contains(&bucket), "{link}");
    let body = state
        .http
        .get(&link)
        .send()
        .await
        .expect("get")
        .text()
        .await
        .expect("text");
    assert_eq!(body, "new");

    // Another company is not affected.
    assert_eq!(
        storage::for_tenant(&state, uuid::Uuid::new_v4())
            .await
            .bucket_name(),
        c.s3_bucket
    );

    now.delete(&state.http, &new_key).await.ok();
    state.storage.delete(&state.http, &old_key).await.ok();
}
