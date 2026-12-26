//! Jisr people sync against a local mock of Jisr's API.

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::routing::{get as aget, post as apost};
use axum::{Json, Router};
use http_body_util::BodyExt;
use reelearn_api::seed::seed_demo;
use reelearn_api::{build_router, AppState, Config};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

const ADMIN: &str = "+966500000001";

#[derive(Clone, Default)]
struct Mock {
    active: Arc<Mutex<Vec<Value>>>,
    inactive: Arc<Mutex<Vec<Value>>>,
    /// Refuse the employee list as a key without that permission would be refused.
    forbid: Arc<Mutex<bool>>,
    seen: Arc<Mutex<Vec<String>>>,
}

fn person(
    id: &str,
    code: u32,
    name: &str,
    email: Option<&str>,
    phone: Option<&str>,
    boss: Option<&str>,
) -> Value {
    json!({
        "id": id, "code": code, "full_name_en": name, "full_name_ar": format!("{name} (ع)"),
        "email": email, "telephone": phone, "is_active": true, "status": "active",
        "line_manager": boss.map(|b| json!({ "id": b, "name": "x" })),
        "job_title": { "name_en": "Cashier", "name_ar": "أمين صندوق" },
        "department": { "name_en": "Jisr Stores", "name_ar": "متاجر" },
        "location": { "address_en": "Riyadh", "address_ar": "الرياض" },
    })
}

async fn auth(State(m): State<Mock>, headers: HeaderMap) -> (StatusCode, Json<Value>) {
    let h = |k: &str| {
        headers
            .get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    };
    m.seen
        .lock()
        .unwrap()
        .push(format!("auth slug={} v={}", h("slug"), h("api-version")));
    if h("api-key") != "key-1" || h("secret") != "sec-1" {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "success": false, "message": "Invalid API key" })),
        );
    }
    (
        StatusCode::OK,
        Json(json!({ "success": true, "data": "jwt-abc" })),
    )
}

async fn employees(
    State(m): State<Mock>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    if headers.get("Access-Token").and_then(|v| v.to_str().ok()) != Some("jwt-abc") {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "message": "no token" })),
        );
    }
    if *m.forbid.lock().unwrap() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Permission denied" })),
        );
    }
    let all = if q["status"] == "inactive" {
        m.inactive.lock().unwrap().clone()
    } else {
        m.active.lock().unwrap().clone()
    };
    // Two people a page, whatever was asked, to prove paging is followed.
    let page: usize = q["page"].parse().unwrap();
    let chunk: Vec<Value> = all.iter().skip((page - 1) * 2).take(2).cloned().collect();
    let next = if page * 2 < all.len() {
        json!(page + 1)
    } else {
        Value::Null
    };
    m.seen
        .lock()
        .unwrap()
        .push(format!("employees {} p{page}", q["status"]));
    (
        StatusCode::OK,
        Json(
            json!({ "success": true, "data": { "employees": chunk, "pagination": { "next_page": next } } }),
        ),
    )
}

async fn jisr() -> (Mock, String) {
    let m = Mock::default();
    let router = Router::new()
        .route("/openapi/v1/auth", apost(auth))
        .route("/openapi/v1/employees", aget(employees))
        .with_state(m.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve") });
    (m, format!("http://{addr}"))
}

struct App {
    router: Router,
    pool: PgPool,
}

async fn app(pool: PgPool) -> App {
    let prefix = format!("test:{}:", uuid::Uuid::new_v4().simple());
    let state = AppState::for_tests(
        Config::for_tests("postgres://unused"),
        pool.clone(),
        &prefix,
    )
    .await
    .expect("state");
    seed_demo(&state).await.expect("seed");
    App {
        router: build_router(state),
        pool,
    }
}

async fn call(
    app: &App,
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
    let resp = app.router.clone().oneshot(req).await.expect("response");
    let status = resp.status();
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn login(app: &App) -> String {
    let (_, v) = call(
        app,
        Method::POST,
        "/auth/otp/request",
        None,
        Some(json!({ "tenant_slug": "alwadi", "phone": ADMIN })),
    )
    .await;
    let (s, v) = call(app, Method::POST, "/auth/otp/verify", None, Some(json!({ "challenge_id": v["challenge_id"], "code": "1234", "device": { "device_id": "t", "platform": "ios" } }))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["access_token"].as_str().unwrap().to_string()
}

/// (name, status, hris_id, manager name, job title) of one person, read straight from the table.
async fn row(
    pool: &PgPool,
    email: &str,
) -> Option<(
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
)> {
    sqlx::query_as(
        "SELECT u.full_name, u.status::text, u.hris_id, m.full_name, u.job_title FROM users u LEFT JOIN users m ON m.id = u.manager_id WHERE lower(u.email) = lower($1)",
    )
    .bind(email)
    .fetch_optional(pool)
    .await
    .expect("row")
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn the_people_list_follows_jisr(pool: PgPool) {
    let (mock, base) = jisr().await;
    let app = app(pool).await;
    let admin = login(&app).await;

    // Nothing to sync until it is connected; other integrations have nothing to sync at all.
    let (s, _) = call(
        &app,
        Method::POST,
        "/admin/integrations/hris_jisr/sync",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _) = call(
        &app,
        Method::POST,
        "/admin/integrations/email/sync",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // A key and no secret is incomplete.
    let (s, v) = call(
        &app,
        Method::PUT,
        "/admin/integrations/hris_jisr",
        Some(&admin),
        Some(json!({ "slug": "acme", "api_key": "key-1", "base_url": base })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_ne!(v["status"], "connected");
    let (s, v) = call(
        &app,
        Method::PUT,
        "/admin/integrations/hris_jisr",
        Some(&admin),
        Some(json!({ "secret": "sec-1" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "connected");
    assert_eq!(v["public_config"]["secret"], "••••");

    *mock.active.lock().unwrap() = vec![
        // Already here by e-mail (the seeded manager): linked, renamed by HR, not duplicated.
        person(
            "j-khalid",
            11,
            "Khalid A. Al-Otaibi",
            Some("khalid@alwadi.example"),
            None,
            None,
        ),
        // New, with a local phone number and Khalid as line manager.
        person(
            "j-new",
            12,
            "Noura Saleh",
            Some("noura@alwadi.example"),
            Some("+966 55 123 4567"),
            Some("j-khalid"),
        ),
        // New, phone only.
        person(
            "j-phone",
            13,
            "Omar Phone",
            None,
            Some("+966551110000"),
            None,
        ),
        // Nobody could reach this one.
        person("j-nocontact", 14, "No Contact", None, None, None),
    ];
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let (s, r) = call(
        &app,
        Method::POST,
        "/admin/integrations/hris_jisr/sync",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["seen"], 4);
    assert_eq!(r["created"], 2);
    assert_eq!(r["updated"], 1);
    assert_eq!(r["deactivated"], 0);
    // The demo company is Arabic-first, so HR's Arabic names and titles are the ones used.
    assert_eq!(r["skipped"][0]["name"], "No Contact (ع)");
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(after, before + 2);
    // Paging was followed, with the address and version Jisr expects.
    let seen = mock.seen.lock().unwrap().clone();
    assert!(seen.contains(&"auth slug=acme v=1".to_string()), "{seen:?}");
    assert!(
        seen.contains(&"employees active p2".to_string()),
        "{seen:?}"
    );

    let khalid = row(&app.pool, "khalid@alwadi.example").await.unwrap();
    assert_eq!(khalid.0, "Khalid A. Al-Otaibi (ع)");
    assert_eq!(khalid.2.as_deref(), Some("j-khalid"));
    let noura = row(&app.pool, "noura@alwadi.example").await.unwrap();
    assert_eq!(noura.1, "invited");
    assert_eq!(noura.3.as_deref(), Some("Khalid A. Al-Otaibi (ع)"));
    assert_eq!(noura.4.as_deref(), Some("أمين صندوق"));
    let in_group: i64 = sqlx::query_scalar("SELECT count(*) FROM group_members gm JOIN groups g ON g.id = gm.group_id WHERE g.name = 'متاجر'").fetch_one(&app.pool).await.unwrap();
    assert_eq!(in_group, 3);
    // The admin role the company gave is untouched, and the run is in the audit log.
    let role: String = sqlx::query_scalar(
        "SELECT role::text FROM users WHERE lower(email) = 'khalid@alwadi.example'",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(role, "manager");
    let audits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'hris.sync'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(audits, 1);

    // A second run changes nothing.
    let (_, r) = call(
        &app,
        Method::POST,
        "/admin/integrations/hris_jisr/sync",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(
        (
            r["created"].as_i64(),
            r["updated"].as_i64(),
            r["unchanged"].as_i64()
        ),
        (Some(0), Some(0), Some(3)),
        "{r}"
    );

    // Noura leaves; someone never synced is also inactive in Jisr and is left alone.
    mock.active.lock().unwrap().retain(|p| p["id"] != "j-new");
    *mock.inactive.lock().unwrap() = vec![
        person(
            "j-new",
            12,
            "Noura Saleh",
            Some("noura@alwadi.example"),
            None,
            None,
        ),
        person(
            "j-stranger",
            99,
            "Hana",
            Some("hana@alwadi.example"),
            None,
            None,
        ),
    ];
    let (_, r) = call(
        &app,
        Method::POST,
        "/admin/integrations/hris_jisr/sync",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(r["deactivated"], 1, "{r}");
    assert_eq!(
        row(&app.pool, "noura@alwadi.example").await.unwrap().1,
        "deactivated"
    );
    assert_ne!(
        row(&app.pool, "hana@alwadi.example").await.unwrap().1,
        "deactivated"
    );

    // She is rehired.
    mock.inactive.lock().unwrap().clear();
    mock.active.lock().unwrap().push(person(
        "j-new",
        12,
        "Noura Saleh",
        Some("noura@alwadi.example"),
        None,
        Some("j-khalid"),
    ));
    let (_, r) = call(
        &app,
        Method::POST,
        "/admin/integrations/hris_jisr/sync",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(r["reactivated"], 1, "{r}");
    assert_eq!(
        row(&app.pool, "noura@alwadi.example").await.unwrap().1,
        "invited"
    );

    // An empty answer must not empty the company.
    mock.active.lock().unwrap().clear();
    let (s, r) = call(
        &app,
        Method::POST,
        "/admin/integrations/hris_jisr/sync",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["deactivated"], 0);
    assert!(r["skipped"][0]["reason"]
        .as_str()
        .unwrap()
        .contains("nothing was changed"));
    assert_eq!(
        row(&app.pool, "noura@alwadi.example").await.unwrap().1,
        "invited"
    );
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn jisr_refusals_are_said_in_words(pool: PgPool) {
    let (mock, base) = jisr().await;
    let app = app(pool).await;
    let admin = login(&app).await;
    let (s, _) = call(
        &app,
        Method::PUT,
        "/admin/integrations/hris_jisr",
        Some(&admin),
        Some(json!({ "slug": "acme", "api_key": "key-1", "secret": "wrong", "base_url": base })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = call(
        &app,
        Method::POST,
        "/admin/integrations/hris_jisr/sync",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v.to_string().contains("Jisr refused the sign-in"), "{v}");
    // The integration shows the reason until it is fixed.
    let (_, list) = call(&app, Method::GET, "/admin/integrations", Some(&admin), None).await;
    let jisr = list
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "hris_jisr")
        .unwrap()
        .clone();
    assert_eq!(jisr["status"], "error");

    let (s, _) = call(
        &app,
        Method::PUT,
        "/admin/integrations/hris_jisr",
        Some(&admin),
        Some(json!({ "secret": "sec-1" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    *mock.forbid.lock().unwrap() = true;
    let (s, v) = call(
        &app,
        Method::POST,
        "/admin/integrations/hris_jisr/sync",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        v.to_string().contains("not allowed to read employees"),
        "{v}"
    );
}
