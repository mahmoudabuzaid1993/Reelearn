//! Push notifications: the delivery job with the fake sender, and the Firebase client against a
//! mock of Google's token and send endpoints.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::routing::post;
use axum::{Form, Json, Router};
use http_body_util::BodyExt;
use reelearn_api::seed::seed_demo;
use reelearn_api::services::push::{Fcm, PushError, PushMessage};
use reelearn_api::{build_router, AppState, Config};
use reelearn_worker::providers::fake::FakePush;
use reelearn_worker::providers::Providers;
use reelearn_worker::{drain, Ctx};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

/// Made for these tests only; it signs nothing real.
const TEST_KEY: &str = include_str!("fixtures/test_only_push_key.pem");

struct Harness {
    router: Router,
    ctx: Ctx,
    push: Arc<FakePush>,
}

async fn harness(pool: PgPool) -> Harness {
    let prefix = format!("ptest:{}:", uuid::Uuid::new_v4().simple());
    let state = AppState::for_tests(Config::for_tests("postgres://unused"), pool, &prefix)
        .await
        .expect("state");
    seed_demo(&state).await.expect("seed");
    let push = Arc::new(FakePush::default());
    let mut providers = Providers::fake();
    providers.push = push.clone();
    Harness {
        router: build_router(state.clone()),
        ctx: Ctx::new(state, providers),
        push,
    }
}

async fn call(
    h: &Harness,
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
    let resp = h.router.clone().oneshot(req).await.expect("response");
    let status = resp.status();
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

/// Signs in on a named device; returns the access and refresh tokens.
async fn login(h: &Harness, phone: &str, device: &str) -> (String, String) {
    let (_, v) = call(
        h,
        Method::POST,
        "/auth/otp/request",
        None,
        Some(json!({ "tenant_slug": "alwadi", "phone": phone })),
    )
    .await;
    let challenge = v["challenge_id"].as_str().expect("challenge").to_string();
    let (s, v) = call(
        h,
        Method::POST,
        "/auth/otp/verify",
        None,
        Some(json!({ "challenge_id": challenge, "code": "1234", "device": { "device_id": device, "platform": "ios" } })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    (
        v["access_token"].as_str().expect("access").to_string(),
        v["refresh_token"].as_str().expect("refresh").to_string(),
    )
}

async fn drain_all(h: &Harness) {
    for _ in 0..20 {
        if drain(&h.ctx, "test-worker", 100).await.expect("drain") == 0 {
            break;
        }
    }
}

async fn register(h: &Harness, access: &str, device: &str, token: Value) {
    let (s, v) = call(
        h,
        Method::PUT,
        "/me/push-token",
        Some(access),
        Some(json!({ "device_id": device, "platform": "ios", "push_token": token })),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
}

async fn nudge_sara(h: &Harness, manager: &str) {
    let (_, team) = call(h, Method::GET, "/manager/team", Some(manager), None).await;
    let sara = team["members"]
        .as_array()
        .expect("members")
        .iter()
        .find(|m| m["full_name"] == "Sara Al-Qahtani")
        .map(|m| m["user_id"].clone())
        .expect("sara");
    // Once a day per person: clear yesterday's from the way.
    let mut admin = h.ctx.state.db.admin_tx().await.expect("tx");
    sqlx::query("DELETE FROM deliveries WHERE kind = 'nudge'")
        .execute(&mut *admin)
        .await
        .expect("clear");
    admin.commit().await.expect("commit");
    let (s, v) = call(
        h,
        Method::POST,
        "/manager/nudges",
        Some(manager),
        Some(json!({ "user_ids": [sara] })),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    drain_all(h).await;
}

async fn nudge_refs(h: &Harness) -> Vec<(String, Option<String>)> {
    let mut admin = h.ctx.state.db.admin_tx().await.expect("tx");
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT status::text, provider_ref FROM deliveries WHERE kind = 'nudge' ORDER BY created_at",
    )
    .fetch_all(&mut *admin)
    .await
    .expect("deliveries");
    admin.commit().await.expect("commit");
    rows
}

async fn tokens_of(h: &Harness, phone: &str) -> Vec<String> {
    let mut admin = h.ctx.state.db.admin_tx().await.expect("tx");
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT d.push_token FROM devices d JOIN users u ON u.id = d.user_id
         WHERE u.phone_e164 = $1 AND d.push_token IS NOT NULL ORDER BY d.push_token",
    )
    .bind(phone)
    .fetch_all(&mut *admin)
    .await
    .expect("tokens");
    admin.commit().await.expect("commit");
    rows.into_iter().map(|r| r.0).collect()
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn an_app_reminder_is_pushed_to_registered_devices(pool: PgPool) {
    let h = harness(pool).await;
    let (khalid, _) = login(&h, "+966500000002", "manager-phone").await;
    let (sara, sara_refresh) = login(&h, "+966500000010", "sara-iphone").await;
    let (sara_old, _) = login(&h, "+966500000010", "sara-old-phone").await;

    // Before she allows notifications the nudge waits in the app, as it always did.
    nudge_sara(&h, &khalid).await;
    assert!(h.push.sent.lock().expect("lock").is_empty());
    assert_eq!(
        nudge_refs(&h).await,
        vec![("sent".to_string(), Some("logged".to_string()))]
    );

    // Two devices: one live, one whose app was removed.
    register(&h, &sara, "sara-iphone", json!("token-live")).await;
    register(&h, &sara_old, "sara-old-phone", json!("dead-token")).await;
    nudge_sara(&h, &khalid).await;
    let sent = h.push.sent.lock().expect("lock").clone();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "token-live");
    assert_eq!(sent[0].1.kind, "nudge");
    assert_eq!(sent[0].1.route, "/play");
    assert!(
        !sent[0].1.body.contains("START") && !sent[0].1.body.contains("ابدأ"),
        "a notification has nothing to reply to: {}",
        sent[0].1.body
    );
    assert_eq!(
        nudge_refs(&h).await,
        vec![("sent".to_string(), Some("push".to_string()))]
    );
    // The dead token is forgotten.
    assert_eq!(tokens_of(&h, "+966500000010").await, vec!["token-live"]);

    // The same phone signed in by someone else takes the token with it.
    let (rizwan, _) = login(&h, "+966500000011", "shared-phone").await;
    register(&h, &rizwan, "shared-phone", json!("token-live")).await;
    assert!(tokens_of(&h, "+966500000010").await.is_empty());
    assert_eq!(tokens_of(&h, "+966500000011").await, vec!["token-live"]);

    // Signing out of a device stops its notifications.
    register(&h, &sara, "sara-iphone", json!("token-two")).await;
    let (s, _) = call(
        &h,
        Method::POST,
        "/auth/logout",
        Some(&sara),
        Some(json!({ "refresh_token": sara_refresh })),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(tokens_of(&h, "+966500000010").await.is_empty());

    // Turning notifications off sends null.
    register(&h, &rizwan, "shared-phone", Value::Null).await;
    assert!(tokens_of(&h, "+966500000011").await.is_empty());

    let (s, v) = call(
        &h,
        Method::PUT,
        "/me/push-token",
        Some(&rizwan),
        Some(json!({ "device_id": "", "push_token": "x" })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn the_push_key_is_the_platforms_only(pool: PgPool) {
    let h = harness(pool).await;
    let (noura, _) = login(&h, "+966500000001", "admin").await;
    // A company cannot store one, and its integrations list does not offer it.
    let (s, v) = call(
        &h,
        Method::PUT,
        "/admin/integrations/push",
        Some(&noura),
        Some(json!({ "project_id": "p", "client_email": "a@p", "private_key": TEST_KEY })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (_, list) = call(&h, Method::GET, "/admin/integrations", Some(&noura), None).await;
    assert!(list
        .as_array()
        .expect("list")
        .iter()
        .all(|i| i["kind"] != "push"));
    // The operator sets it on the Platform page; the private key never comes back.
    let (s, v) = call(
        &h,
        Method::PUT,
        "/platform/integrations/push",
        Some(&noura),
        Some(json!({ "project_id": "reelearn-app", "client_email": "push@reelearn-app.iam.gserviceaccount.com", "private_key": TEST_KEY })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let row = v
        .as_array()
        .expect("list")
        .iter()
        .find(|i| i["kind"] == "push")
        .expect("push row")
        .clone();
    assert_eq!(row["status"], "connected");
    assert_eq!(row["public_config"]["project_id"], "reelearn-app");
    assert_eq!(row["public_config"]["private_key"], "••••");
}

// ------------------------------------------------------------------ Firebase, mocked

#[derive(Clone, Default)]
struct Google {
    token_requests: Arc<Mutex<u32>>,
    sends: Arc<Mutex<Vec<(String, String, Value)>>>,
}

async fn token(
    State(g): State<Google>,
    Form(form): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    *g.token_requests.lock().expect("lock") += 1;
    let assertion = form.get("assertion").cloned().unwrap_or_default();
    let ok = form.get("grant_type").map(String::as_str)
        == Some("urn:ietf:params:oauth:grant-type:jwt-bearer")
        && assertion.split('.').count() == 3;
    if ok {
        (
            StatusCode::OK,
            Json(
                json!({ "access_token": "ya29.test", "expires_in": 3600, "token_type": "Bearer" }),
            ),
        )
    } else {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_grant", "error_description": "Invalid JWT" })),
        )
    }
}

async fn send(
    State(g): State<Google>,
    Path(project): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    g.sends
        .lock()
        .expect("lock")
        .push((project.clone(), auth, body.clone()));
    match body["message"]["token"].as_str().unwrap_or("") {
        "gone" => (
            StatusCode::NOT_FOUND,
            Json(
                json!({ "error": { "code": 404, "status": "NOT_FOUND", "message": "Requested entity was not found.", "details": [{ "errorCode": "UNREGISTERED" }] } }),
            ),
        ),
        "reelearn-connection-check" => (
            StatusCode::BAD_REQUEST,
            Json(
                json!({ "error": { "code": 400, "status": "INVALID_ARGUMENT", "message": "The registration token is not a valid FCM registration token" } }),
            ),
        ),
        "busy" => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({}))),
        "forbidden" => (
            StatusCode::FORBIDDEN,
            Json(
                json!({ "error": { "code": 403, "status": "PERMISSION_DENIED", "message": "Permission denied on project" } }),
            ),
        ),
        _ => (
            StatusCode::OK,
            Json(json!({ "name": format!("projects/{project}/messages/0:1") })),
        ),
    }
}

async fn google() -> (Google, String) {
    let g = Google::default();
    let router = Router::new()
        .route("/token", post(token))
        .route("/v1/projects/{project}/messages:send", post(send))
        .with_state(g.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        axum::serve(listener, router).await.expect("serve");
    });
    (g, format!("http://{addr}"))
}

fn fcm(base: &str) -> Fcm {
    let config = json!({
        "project_id": "reelearn-app",
        "client_email": "push@reelearn-app.iam.gserviceaccount.com",
        // As an environment variable carries it: line breaks written out.
        "private_key": TEST_KEY.replace('\n', "\\n"),
        "base_url": base,
        "token_url": format!("{base}/token"),
    });
    Fcm::from_config(reqwest::Client::new(), config.as_object().expect("object")).expect("config")
}

#[tokio::test]
async fn firebase_signs_in_once_and_sends_per_device() {
    let (g, base) = google().await;
    let fcm = fcm(&base);
    let message = PushMessage {
        title: "Today's minute is ready".into(),
        body: "Sara, 2 reels, one question each, about a minute.".into(),
        kind: "daily_minute".into(),
        route: "/play".into(),
    };
    fcm.check().await.expect("the connection test passes");
    let name = fcm.send("device-1", &message).await.expect("sent");
    assert_eq!(name, "projects/reelearn-app/messages/0:1");
    assert!(matches!(
        fcm.send("gone", &message).await,
        Err(PushError::Unregistered)
    ));
    assert!(matches!(
        fcm.send("busy", &message).await,
        Err(PushError::Temporary(_))
    ));
    assert!(
        matches!(fcm.send("forbidden", &message).await, Err(PushError::Rejected(m)) if m.contains("reelearn-app"))
    );
    assert_eq!(
        *g.token_requests.lock().expect("lock"),
        1,
        "one sign-in serves every message"
    );
    let sends = g.sends.lock().expect("lock").clone();
    let (project, auth, body) = &sends[1];
    assert_eq!(project, "reelearn-app");
    assert_eq!(auth, "Bearer ya29.test");
    assert_eq!(sends[0].2["validate_only"], true, "the test sends nothing");
    assert_eq!(body["validate_only"], false);
    assert_eq!(body["message"]["token"], "device-1");
    assert_eq!(
        body["message"]["notification"]["title"],
        "Today's minute is ready"
    );
    assert_eq!(body["message"]["data"]["route"], "/play");
    assert_eq!(body["message"]["data"]["kind"], "daily_minute");
}

/// A stand-in for Microsoft's sign-in and Graph, enough for one Teams notification.
async fn microsoft() -> (Arc<Mutex<Vec<Value>>>, String) {
    use axum::routing::get;
    let sent: Arc<Mutex<Vec<Value>>> = Default::default();
    let router = Router::new()
        .route(
            "/{tenant}/oauth2/v2.0/token",
            post(|| async { Json(json!({ "access_token": "graph-token", "expires_in": 3600 })) }),
        )
        .route(
            "/v1.0/users/{who}",
            get(|Path(who): Path<String>| async move {
                if who == "sara@alwadi.example" {
                    (StatusCode::OK, Json(json!({ "id": "user-sara" })))
                } else {
                    (
                        StatusCode::NOT_FOUND,
                        Json(json!({ "error": { "message": "no such user" } })),
                    )
                }
            }),
        )
        .route(
            "/v1.0/users",
            get(|| async { Json(json!({ "value": [] })) }),
        )
        .route(
            "/v1.0/users/{user}/teamwork/sendActivityNotification",
            post(
                |State(sent): State<Arc<Mutex<Vec<Value>>>>, Json(body): Json<Value>| async move {
                    sent.lock().expect("lock").push(body);
                    StatusCode::NO_CONTENT
                },
            ),
        )
        .with_state(sent.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve") });
    (sent, format!("http://{addr}"))
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_reminder_reaches_someone_who_chose_teams(pool: PgPool) {
    let (sent, base) = microsoft().await;
    let h = harness(pool).await;
    let (khalid, _) = login(&h, "+966500000002", "manager-phone").await;
    let (noura, _) = login(&h, "+966500000001", "admin").await;
    let set = |sql: &'static str| async {
        let mut admin = h.ctx.state.db.admin_tx().await.expect("tx");
        sqlx::query(sql).execute(&mut *admin).await.expect("update");
        admin.commit().await.expect("commit");
    };
    set("UPDATE users SET delivery_channel = 'teams', email = NULL WHERE phone_e164 = '+966500000010'").await;

    // Teams is not connected yet: the reminder waits in the app, as before.
    nudge_sara(&h, &khalid).await;
    assert_eq!(
        nudge_refs(&h).await,
        vec![("sent".to_string(), Some("logged".to_string()))]
    );

    let (s, v) = call(&h, Method::PUT, "/admin/integrations/teams", Some(&noura), Some(json!({
        "tenant_id": "11111111-2222-4333-8444-555555555555", "client_id": "teams-delivery-test", "client_secret": "s3cret",
        "teams_app_id": "app-42", "login_base_url": base, "graph_base_url": base,
    }))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "connected");

    // Teams finds people by work e-mail; without one the delivery fails with the reason.
    nudge_sara(&h, &khalid).await;
    let refs = nudge_refs(&h).await;
    assert_eq!(refs[0].0, "failed", "{refs:?}");
    assert!(sent.lock().expect("lock").is_empty());

    set("UPDATE users SET email = 'sara@alwadi.example' WHERE phone_e164 = '+966500000010'").await;
    nudge_sara(&h, &khalid).await;
    assert_eq!(
        nudge_refs(&h).await,
        vec![("sent".to_string(), Some("teams:user-sara".to_string()))]
    );
    let notices = sent.lock().expect("lock").clone();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["activityType"], "systemDefault");
    assert_eq!(
        notices[0]["topic"]["webUrl"],
        "https://teams.microsoft.com/l/entity/app-42/today"
    );
    let text = notices[0]["templateParameters"][0]["value"]
        .as_str()
        .expect("text");
    assert!(
        !text.contains("START") && !text.contains("ابدأ"),
        "nothing to reply to in Teams: {text}"
    );
}
