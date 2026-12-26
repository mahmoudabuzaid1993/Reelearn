//! Sign-in with Microsoft Entra ID and Teams notifications, against a local mock of Microsoft's
//! sign-in service and Microsoft Graph.

use axum::body::Body;
use axum::extract::{Path, RawQuery, State};
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::routing::{get as aget, post as apost};
use axum::{Form, Json, Router};
use base64::Engine;
use http_body_util::BodyExt;
use reelearn_api::seed::seed_demo;
use reelearn_api::services::microsoft::{Graph, MicrosoftError, TeamsNotice};
use reelearn_api::{build_router, AppState, Config};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

/// Made for tests only; it signs nothing real. `TEST_N` is its public modulus.
const TEST_KEY: &str = include_str!("fixtures/test_only_signing_key.pem");
const TEST_N: &str = "zGSBTxPG3veV8iY2JYbi0QraD1UggVrEmb_cEkfauKZAoWHUejg5KxgNejo26Q5q8D_IB_OuqhGGOndbiJK7HL4IfTxzhwanoZqV8Q0zBafTgWHSB_eOttgp3zx2bsN-JnBlbct3t5OBBl3B2SQ_J76l6LVUW7aqFcfqB_3XWu_PsIJn9vYWVS-J12Ek0r8hzVMrbQmrS7pFNWKArCkuTtOk2jr2EE-XWWZbEf9A1Ip-6S43bUY0t9OuQNiKk8zDgKA21c87l9YS9oj5sqCL8BL4POq4axYwq1y_EydQKlfDZPBKQHo3CSjHwaP-yq-UdsSAl8j12_ZFSGbqE6w9DQ";

const DIRECTORY: &str = "11111111-2222-4333-8444-555555555555";
const CLIENT: &str = "client-abc";
const ADMIN: &str = "+966500000001";

/// What the mock Microsoft puts in the next ID token, and what it saw.
#[derive(Clone, Default)]
struct Ms {
    base: Arc<Mutex<String>>,
    /// Claims for the next ID token.
    email: Arc<Mutex<String>>,
    nonce: Arc<Mutex<String>>,
    tid: Arc<Mutex<String>>,
    /// The PKCE challenge the client sent to the authorize address.
    challenge: Arc<Mutex<String>>,
    token_forms: Arc<Mutex<Vec<HashMap<String, String>>>>,
    graph_calls: Arc<Mutex<Vec<(String, Value)>>>,
    /// Whether the Teams app is installed for the person yet.
    installed: Arc<Mutex<bool>>,
}

fn id_token(base: &str, tid: &str, email: &str, nonce: &str, kid: &str) -> String {
    let mut h = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256);
    h.kid = Some(kid.into());
    let now = chrono::Utc::now().timestamp();
    jsonwebtoken::encode(
        &h,
        &json!({
            "iss": format!("{base}/{tid}/v2.0"), "aud": CLIENT, "tid": tid, "nonce": nonce,
            "preferred_username": email, "iat": now, "exp": now + 600,
        }),
        &jsonwebtoken::EncodingKey::from_rsa_pem(TEST_KEY.as_bytes()).expect("key"),
    )
    .expect("sign")
}

async fn ms_token(
    State(m): State<Ms>,
    Path(_tenant): Path<String>,
    Form(f): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    m.token_forms.lock().unwrap().push(f.clone());
    if f.get("client_secret").map(String::as_str) != Some("s3cret") {
        return (
            StatusCode::UNAUTHORIZED,
            Json(
                json!({ "error": "invalid_client", "error_description": "AADSTS7000215: Invalid client secret provided." }),
            ),
        );
    }
    if f["grant_type"] == "client_credentials" {
        return (
            StatusCode::OK,
            Json(json!({ "access_token": "graph-token", "expires_in": 3600 })),
        );
    }
    // PKCE: the verifier must hash to the challenge sent at the start.
    let expected = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(f["code_verifier"].as_bytes()));
    if expected != *m.challenge.lock().unwrap() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_grant", "error_description": "PKCE mismatch" })),
        );
    }
    let base = m.base.lock().unwrap().clone();
    let token = id_token(
        &base,
        &m.tid.lock().unwrap(),
        &m.email.lock().unwrap(),
        &m.nonce.lock().unwrap(),
        "key-1",
    );
    (
        StatusCode::OK,
        Json(json!({ "id_token": token, "access_token": "x" })),
    )
}

async fn ms_keys(Path(_tenant): Path<String>) -> Json<Value> {
    Json(
        json!({ "keys": [{ "kty": "RSA", "kid": "key-1", "use": "sig", "n": TEST_N, "e": "AQAB" }] }),
    )
}

async fn graph_user(State(m): State<Ms>, Path(who): Path<String>) -> (StatusCode, Json<Value>) {
    m.graph_calls
        .lock()
        .unwrap()
        .push((format!("GET /users/{who}"), Value::Null));
    if who == "hana@alwadi.example" {
        (StatusCode::OK, Json(json!({ "id": "user-hana" })))
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(
                json!({ "error": { "code": "Request_ResourceNotFound", "message": "Resource does not exist" } }),
            ),
        )
    }
}

async fn graph_users(
    State(m): State<Ms>,
    RawQuery(q): RawQuery,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    let q = q.unwrap_or_default();
    m.graph_calls
        .lock()
        .unwrap()
        .push((format!("GET /users?{q}"), Value::Null));
    if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer graph-token") {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": { "message": "no token" } })),
        );
    }
    if q.contains("khalid") {
        return (
            StatusCode::OK,
            Json(json!({ "value": [{ "id": "user-khalid" }] })),
        );
    }
    (StatusCode::OK, Json(json!({ "value": [] })))
}

async fn graph_notify(
    State(m): State<Ms>,
    Path(user): Path<String>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    m.graph_calls
        .lock()
        .unwrap()
        .push((format!("POST /users/{user}/notify"), body));
    if *m.installed.lock().unwrap() {
        (StatusCode::NO_CONTENT, Json(Value::Null))
    } else {
        (
            StatusCode::FORBIDDEN,
            Json(
                json!({ "error": { "code": "Forbidden", "message": "Application is not installed for the recipient" } }),
            ),
        )
    }
}

async fn graph_install(
    State(m): State<Ms>,
    Path(user): Path<String>,
    Json(body): Json<Value>,
) -> StatusCode {
    m.graph_calls
        .lock()
        .unwrap()
        .push((format!("POST /users/{user}/install"), body));
    *m.installed.lock().unwrap() = true;
    StatusCode::CREATED
}

async fn graph_catalog(State(m): State<Ms>, RawQuery(q): RawQuery) -> Json<Value> {
    m.graph_calls.lock().unwrap().push((
        format!("GET /appCatalogs?{}", q.unwrap_or_default()),
        Value::Null,
    ));
    Json(json!({ "value": [{ "id": "catalog-77" }] }))
}

async fn microsoft() -> (Ms, String) {
    let m = Ms::default();
    *m.tid.lock().unwrap() = DIRECTORY.into();
    let router = Router::new()
        .route("/{tenant}/oauth2/v2.0/token", apost(ms_token))
        .route("/{tenant}/discovery/v2.0/keys", aget(ms_keys))
        .route("/v1.0/users", aget(graph_users))
        .route("/v1.0/users/{who}", aget(graph_user))
        .route(
            "/v1.0/users/{user}/teamwork/sendActivityNotification",
            apost(graph_notify),
        )
        .route(
            "/v1.0/users/{user}/teamwork/installedApps",
            apost(graph_install),
        )
        .route("/v1.0/appCatalogs/teamsApps", aget(graph_catalog))
        .with_state(m.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        axum::serve(listener, router).await.expect("serve");
    });
    let base = format!("http://{addr}");
    *m.base.lock().unwrap() = base.clone();
    (m, base)
}

struct App {
    router: Router,
}

async fn app(pool: PgPool) -> App {
    let prefix = format!("test:{}:", uuid::Uuid::new_v4().simple());
    let state = AppState::for_tests(Config::for_tests("postgres://unused"), pool, &prefix)
        .await
        .expect("state");
    seed_demo(&state).await.expect("seed");
    App {
        router: build_router(state),
    }
}

async fn call(
    app: &App,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value, HeaderMap) {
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
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    let json = serde_json::from_slice(&bytes)
        .unwrap_or(Value::String(String::from_utf8_lossy(&bytes).into()));
    (status, json, headers)
}

async fn login(app: &App, phone: &str) -> String {
    let (s, v, _) = call(
        app,
        Method::POST,
        "/auth/otp/request",
        None,
        Some(json!({ "tenant_slug": "alwadi", "phone": phone })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "otp request: {v}");
    let (s, v, _) = call(app, Method::POST, "/auth/otp/verify", None, Some(json!({ "challenge_id": v["challenge_id"], "code": "1234", "device": { "device_id": "test-device", "platform": "ios" } }))).await;
    assert_eq!(s, StatusCode::OK, "otp verify: {v}");
    v["access_token"].as_str().expect("token").to_string()
}

fn query_of(url: &str) -> HashMap<String, String> {
    url::Url::parse(url)
        .expect("url")
        .query_pairs()
        .into_owned()
        .collect()
}

/// Start a sign-in and hand back the `state` Microsoft would return, having told the mock
/// which nonce and challenge it was given.
async fn start(app: &App, ms: &Ms, return_to: &str) -> String {
    let (s, v, _) = call(app, Method::POST, "/auth/sso/start", None, Some(json!({ "tenant_slug": "alwadi", "return_to": return_to, "email": "hana@alwadi.example" }))).await;
    assert_eq!(s, StatusCode::OK, "start: {v}");
    let url = v["authorize_url"].as_str().expect("url");
    assert!(url.contains(&format!("/{DIRECTORY}/oauth2/v2.0/authorize?")));
    let q = query_of(url);
    assert_eq!(q["client_id"], CLIENT);
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["scope"], "openid profile email");
    assert_eq!(
        q["redirect_uri"],
        "http://localhost:8080/v1/auth/sso/callback"
    );
    assert_eq!(q["login_hint"], "hana@alwadi.example");
    *ms.nonce.lock().unwrap() = q["nonce"].clone();
    *ms.challenge.lock().unwrap() = q["code_challenge"].clone();
    q["state"].clone()
}

async fn come_back(app: &App, state: &str) -> HashMap<String, String> {
    let (s, v, h) = call(
        app,
        Method::GET,
        &format!("/auth/sso/callback?code=the-code&state={state}"),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER, "callback: {v}");
    let location = h
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .expect("location");
    assert!(
        location.starts_with("http://localhost:3000/sso?"),
        "{location}"
    );
    query_of(location)
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_person_signs_in_with_microsoft(pool: PgPool) {
    let (ms, base) = microsoft().await;
    let app = app(pool).await;
    let admin = login(&app, ADMIN).await;

    // Until it is set up, the sign-in page is told nothing and a start is refused.
    let (_, t, _) = call(
        &app,
        Method::POST,
        "/auth/tenant/lookup",
        None,
        Some(json!({ "slug": "alwadi" })),
    )
    .await;
    assert_eq!(t["sso"], Value::Null);
    let (s, _, _) = call(
        &app,
        Method::POST,
        "/auth/sso/start",
        None,
        Some(json!({ "tenant_slug": "alwadi", "return_to": "http://localhost:3000/sso" })),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, v, _) = call(&app, Method::PUT, "/admin/integrations/sso_entra", Some(&admin), Some(json!({
        "tenant_id": DIRECTORY, "client_id": CLIENT, "client_secret": "s3cret", "login_base_url": base,
    }))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "connected");
    assert_eq!(v["public_config"]["client_secret"], "••••");
    let (_, t, _) = call(
        &app,
        Method::POST,
        "/auth/tenant/lookup",
        None,
        Some(json!({ "slug": "alwadi" })),
    )
    .await;
    assert_eq!(t["sso"], "entra");

    // People are only ever sent back to the phone app or a trusted console.
    let (s, _, _) = call(
        &app,
        Method::POST,
        "/auth/sso/start",
        None,
        Some(json!({ "tenant_slug": "alwadi", "return_to": "https://evil.example/steal" })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // The whole round trip.
    *ms.email.lock().unwrap() = "Hana@Alwadi.example".into();
    let state = start(&app, &ms, "http://localhost:3000/sso").await;
    let back = come_back(&app, &state).await;
    let ticket = back.get("sso_ticket").expect("ticket").clone();
    let form = ms
        .token_forms
        .lock()
        .unwrap()
        .last()
        .cloned()
        .expect("token call");
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["code"], "the-code");
    assert_eq!(
        form["redirect_uri"],
        "http://localhost:8080/v1/auth/sso/callback"
    );

    let device = json!({ "device_id": "browser-1", "platform": "web" });
    let (s, v, _) = call(
        &app,
        Method::POST,
        "/auth/sso/exchange",
        None,
        Some(json!({ "ticket": ticket, "device": device })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["email"], "hana@alwadi.example");
    let access = v["access_token"].as_str().expect("access").to_string();
    let (s, me, _) = call(&app, Method::GET, "/me", Some(&access), None).await;
    assert_eq!(s, StatusCode::OK, "{me}");

    // A ticket and a state each work once.
    let (s, _, _) = call(
        &app,
        Method::POST,
        "/auth/sso/exchange",
        None,
        Some(json!({ "ticket": ticket, "device": device })),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _, _) = call(
        &app,
        Method::GET,
        &format!("/auth/sso/callback?code=the-code&state={state}"),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_sign_in_that_does_not_check_out_is_refused_with_a_reason(pool: PgPool) {
    let (ms, base) = microsoft().await;
    let app = app(pool).await;
    let admin = login(&app, ADMIN).await;
    let (s, _, _) = call(&app, Method::PUT, "/admin/integrations/sso_entra", Some(&admin), Some(json!({
        "tenant_id": DIRECTORY, "client_id": CLIENT, "client_secret": "s3cret", "login_base_url": base,
    }))).await;
    assert_eq!(s, StatusCode::OK);

    // Someone who is not on the company's list.
    *ms.email.lock().unwrap() = "stranger@alwadi.example".into();
    let state = start(&app, &ms, "http://localhost:3000/sso").await;
    let back = come_back(&app, &state).await;
    assert!(!back.contains_key("sso_ticket"));
    assert!(
        back["sso_error"].contains("not on your company's list"),
        "{back:?}"
    );

    // An account from another organisation's directory.
    *ms.email.lock().unwrap() = "hana@alwadi.example".into();
    *ms.tid.lock().unwrap() = "99999999-2222-4333-8444-555555555555".into();
    let state = start(&app, &ms, "http://localhost:3000/sso").await;
    let back = come_back(&app, &state).await;
    assert!(
        back["sso_error"].contains("another organisation"),
        "{back:?}"
    );
    *ms.tid.lock().unwrap() = DIRECTORY.into();

    // An answer to a different request (replayed token).
    let state = start(&app, &ms, "http://localhost:3000/sso").await;
    *ms.nonce.lock().unwrap() = "someone-elses-nonce".into();
    let back = come_back(&app, &state).await;
    assert!(back["sso_error"].contains("does not match"), "{back:?}");

    // The person cancelled at Microsoft.
    let state = start(&app, &ms, "http://localhost:3000/sso").await;
    let (s, _, h) = call(&app, Method::GET, &format!("/auth/sso/callback?error=access_denied&error_description=The+user+cancelled&state={state}"), None, None).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let q = query_of(h.get(header::LOCATION).unwrap().to_str().unwrap());
    assert_eq!(q["sso_error"], "The user cancelled");

    // A wrong client secret is reported in Microsoft's words.
    let (s, _, _) = call(
        &app,
        Method::PUT,
        "/admin/integrations/sso_entra",
        Some(&admin),
        Some(json!({ "client_secret": "wrong" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    *ms.nonce.lock().unwrap() = String::new();
    let state = start(&app, &ms, "http://localhost:3000/sso").await;
    let back = come_back(&app, &state).await;
    assert!(
        back["sso_error"].contains("Invalid client secret"),
        "{back:?}"
    );
}

fn graph(base: &str, secret: &str, app_id: Option<&str>) -> Graph {
    let mut config = json!({
        "tenant_id": DIRECTORY, "client_id": format!("teams-{}", uuid::Uuid::new_v4()),
        "client_secret": secret, "login_base_url": base, "graph_base_url": base,
    });
    if let Some(id) = app_id {
        config["teams_app_id"] = json!(id);
    }
    Graph::from_config(reqwest::Client::new(), config.as_object().unwrap()).expect("graph")
}

fn notice() -> TeamsNotice {
    TeamsNotice {
        title: "Today's minute is ready".into(),
        body: "Hana, 3 reels, one question each, about a minute.".into(),
    }
}

#[tokio::test]
async fn teams_finds_the_person_installs_the_app_and_notifies() {
    let (ms, base) = microsoft().await;
    let g = graph(&base, "s3cret", Some("app-42"));
    g.check_directory().await.expect("directory check");

    // First try: the app is not installed, so it is installed and the notice is sent again.
    let reference = g
        .notify("hana@alwadi.example", &notice())
        .await
        .expect("notify");
    assert_eq!(reference, "teams:user-hana");
    let calls = ms.graph_calls.lock().unwrap().clone();
    let names: Vec<&str> = calls.iter().map(|(n, _)| n.as_str()).collect();
    assert!(
        names.contains(&"POST /users/user-hana/install"),
        "{names:?}"
    );
    assert_eq!(
        names
            .iter()
            .filter(|n| **n == "POST /users/user-hana/notify")
            .count(),
        2
    );
    let install = &calls
        .iter()
        .find(|(n, _)| n.ends_with("/install"))
        .unwrap()
        .1;
    assert_eq!(
        install["teamsApp@odata.bind"],
        "https://graph.microsoft.com/v1.0/appCatalogs/teamsApps/catalog-77"
    );
    let sent = &calls
        .iter()
        .rev()
        .find(|(n, _)| n.ends_with("/notify"))
        .unwrap()
        .1;
    assert_eq!(sent["activityType"], "systemDefault");
    assert_eq!(sent["topic"]["source"], "text");
    assert_eq!(sent["topic"]["value"], "Today's minute is ready");
    assert_eq!(
        sent["topic"]["webUrl"],
        "https://teams.microsoft.com/l/entity/app-42/today"
    );
    assert_eq!(sent["templateParameters"][0]["name"], "systemDefaultText");
    assert!(sent["previewText"]["content"]
        .as_str()
        .unwrap()
        .starts_with("Hana"));

    // A person whose sign-in name is not their e-mail is found by mailbox address.
    let reference = g
        .notify("khalid@alwadi.example", &notice())
        .await
        .expect("notify");
    assert_eq!(reference, "teams:user-khalid");
}

#[tokio::test]
async fn teams_problems_are_said_in_words() {
    let (_, base) = microsoft().await;
    let e = graph(&base, "wrong", Some("app-42"))
        .check_directory()
        .await
        .unwrap_err();
    assert!(
        matches!(&e, MicrosoftError::Rejected(m) if m.contains("Invalid client secret")),
        "{e}"
    );

    let g = graph(&base, "s3cret", Some("app-42"));
    let e = g
        .notify("nobody@alwadi.example", &notice())
        .await
        .unwrap_err();
    assert!(
        e.to_string()
            .contains("not found in the company's Microsoft directory"),
        "{e}"
    );
    let e = g
        .notify("o'brien@x.com' or 1 eq 1", &notice())
        .await
        .unwrap_err();
    assert!(e.to_string().contains("not an address"), "{e}");

    let e = graph(&base, "s3cret", None)
        .notify("hana@alwadi.example", &notice())
        .await
        .unwrap_err();
    assert!(
        matches!(&e, MicrosoftError::Config(m) if m.contains("teams_app_id")),
        "{e}"
    );
}
