//! Veo on Google Cloud against a local mock of Google's sign-in and Vertex AI: the service
//! account signs in, a long-running operation is started and polled, and the clip comes back.
//! Also the router that sends only motion reels to Veo.

use async_trait::async_trait;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Form, Json, Router};
use base64::Engine;
use reelearn_worker::providers::veo::{StyleRouter, VeoRenderer};
use reelearn_worker::providers::{
    CutRequest, MediaResult, ProviderError, RenderRequest, VideoRenderer,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Made for tests only; it signs nothing real.
const TEST_KEY: &str = include_str!("fixtures/test_only_push_key.pem");

#[derive(Clone, Default)]
struct Mock {
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    auth: Arc<Mutex<Vec<String>>>,
    scopes: Arc<Mutex<Vec<String>>>,
    polls: Arc<Mutex<usize>>,
    /// `ok`, `failed`, `filtered` or `forbidden`.
    outcome: Arc<Mutex<String>>,
}

async fn token(State(m): State<Mock>, Form(f): Form<HashMap<String, String>>) -> Json<Value> {
    // The scope travels inside the signed assertion's payload.
    let payload = f["assertion"].split('.').nth(1).unwrap_or("").to_string();
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .unwrap_or_default();
    let claims: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    m.scopes
        .lock()
        .unwrap()
        .push(claims["scope"].as_str().unwrap_or("").to_string());
    Json(json!({ "access_token": "ya29.veo", "expires_in": 3600 }))
}

async fn model_action(
    State(m): State<Mock>,
    Path((project, location, action)): Path<(String, String, String)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    m.auth.lock().unwrap().push(
        headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string(),
    );
    m.calls
        .lock()
        .unwrap()
        .push((format!("{project}/{location}/{action}"), body));
    let outcome = m.outcome.lock().unwrap().clone();
    if outcome == "forbidden" {
        return (
            StatusCode::FORBIDDEN,
            Json(
                json!({ "error": { "message": "Permission 'aiplatform.endpoints.predict' denied" } }),
            ),
        );
    }
    if action.ends_with(":predictLongRunning") {
        return (
            StatusCode::OK,
            Json(json!({ "name": "projects/p/operations/op-1" })),
        );
    }
    let mut polls = m.polls.lock().unwrap();
    *polls += 1;
    if *polls < 3 {
        return (
            StatusCode::OK,
            Json(json!({ "name": "projects/p/operations/op-1" })),
        );
    }
    let clip = base64::engine::general_purpose::STANDARD.encode(b"veo-clip-bytes");
    let done = match outcome.as_str() {
        "failed" => json!({ "done": true, "error": { "code": 13, "message": "quota exhausted" } }),
        "filtered" => json!({ "done": true, "response": {
            "raiMediaFilteredCount": 1,
            "raiMediaFilteredReasons": ["The prompt names a real person."] } }),
        _ => json!({ "done": true, "response": {
            "videos": [{ "bytesBase64Encoded": clip, "mimeType": "video/mp4" }] } }),
    };
    (StatusCode::OK, Json(done))
}

async fn mock(outcome: &str) -> (Mock, String) {
    let m = Mock::default();
    *m.outcome.lock().unwrap() = outcome.to_string();
    let router = Router::new()
        .route("/token", post(token))
        .route(
            "/v1/projects/{project}/locations/{location}/publishers/google/models/{action}",
            post(model_action),
        )
        .with_state(m.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        axum::serve(listener, router).await.expect("serve");
    });
    (m, format!("http://{addr}"))
}

fn renderer(base: &str, email: &str) -> VeoRenderer {
    let config = json!({
        "project_id": "acme-learning",
        "client_email": email,
        "private_key": TEST_KEY,
        "location": "europe-west4",
        "base_url": base,
        "token_url": format!("{base}/token"),
    });
    VeoRenderer::from_config(reqwest::Client::new(), config.as_object().unwrap())
        .expect("renderer")
        .with_polling(Duration::from_millis(5), Duration::from_secs(5))
}

fn request(style: &str) -> RenderRequest {
    RenderRequest {
        reel_id: uuid::Uuid::nil(),
        style: style.into(),
        script: "Greet every customer within ten seconds. Ask what they need today.".into(),
        caption_line: "Greet every customer within ten seconds".into(),
        language: "en".into(),
        presenter: json!({ "name": "Noura" }),
        audio_url: None,
    }
}

#[tokio::test]
async fn veo_signs_in_starts_an_operation_polls_and_returns_the_clip() {
    let (m, base) = mock("ok").await;
    let out = renderer(&base, "veo-ok@acme.iam.gserviceaccount.com")
        .render(request("motion"))
        .await
        .expect("render");
    match out {
        MediaResult::Ready { bytes, mime, .. } => {
            assert_eq!(mime, "video/mp4");
            assert!(!bytes.is_empty());
        }
        MediaResult::Pending { .. } => panic!("Veo answers with the clip itself"),
    }
    assert_eq!(
        m.scopes.lock().unwrap().as_slice(),
        ["https://www.googleapis.com/auth/cloud-platform"]
    );
    assert!(m
        .auth
        .lock()
        .unwrap()
        .iter()
        .all(|a| a == "Bearer ya29.veo"));
    let calls = m.calls.lock().unwrap();
    // The project, location and default model are in the address; one start, three polls.
    assert_eq!(
        calls[0].0,
        "acme-learning/europe-west4/veo-3.1-fast-generate-001:predictLongRunning"
    );
    let p = &calls[0].1["parameters"];
    assert_eq!(p["aspectRatio"], "9:16");
    assert_eq!(p["durationSeconds"], 8);
    assert_eq!(p["generateAudio"], true);
    assert!(p.get("storageUri").is_none());
    assert!(calls[0].1["instances"][0]["prompt"]
        .as_str()
        .unwrap()
        .contains("Greet every customer"));
    assert_eq!(calls.len(), 4);
    assert!(calls[1].0.ends_with(":fetchPredictOperation"));
    assert_eq!(calls[1].1["operationName"], "projects/p/operations/op-1");
}

#[tokio::test]
async fn veo_failures_say_why() {
    let (_, base) = mock("failed").await;
    let e = renderer(&base, "veo-failed@acme.iam.gserviceaccount.com")
        .render(request("motion"))
        .await
        .unwrap_err();
    assert!(
        matches!(&e, ProviderError::Rejected(m) if m.contains("quota exhausted")),
        "{e:?}"
    );

    let (_, base) = mock("filtered").await;
    let e = renderer(&base, "veo-filtered@acme.iam.gserviceaccount.com")
        .render(request("motion"))
        .await
        .unwrap_err();
    assert!(
        matches!(&e, ProviderError::Rejected(m) if m.contains("real person")),
        "{e:?}"
    );

    let (_, base) = mock("forbidden").await;
    let e = renderer(&base, "veo-forbidden@acme.iam.gserviceaccount.com")
        .render(request("motion"))
        .await
        .unwrap_err();
    assert!(
        matches!(&e, ProviderError::Rejected(m) if m.contains("Vertex AI User")),
        "{e:?}"
    );
}

#[test]
fn a_broken_key_is_refused_before_any_call() {
    let config = json!({ "project_id": "p", "client_email": "a@b.c", "private_key": "nope" });
    let e = VeoRenderer::from_config(reqwest::Client::new(), config.as_object().unwrap())
        .err()
        .expect("refused");
    assert!(matches!(e, ProviderError::Config(_)));
}

struct Named(&'static str, Arc<Mutex<Vec<String>>>);

#[async_trait]
impl VideoRenderer for Named {
    fn name(&self) -> &'static str {
        self.0
    }
    async fn render(&self, req: RenderRequest) -> Result<MediaResult, ProviderError> {
        self.1
            .lock()
            .unwrap()
            .push(format!("{}:render:{}", self.0, req.style));
        Ok(MediaResult::Pending {
            provider_ref: self.0.into(),
        })
    }
    async fn cut(&self, _: CutRequest) -> Result<MediaResult, ProviderError> {
        self.1.lock().unwrap().push(format!("{}:cut", self.0));
        Ok(MediaResult::Pending {
            provider_ref: self.0.into(),
        })
    }
}

#[tokio::test]
async fn only_motion_reels_go_to_veo() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let router = StyleRouter {
        main: Arc::new(Named("main", log.clone())),
        motion: Arc::new(Named("veo", log.clone())),
    };
    for style in ["ai_avatar", "motion", "broll"] {
        router.render(request(style)).await.expect("render");
    }
    router
        .cut(CutRequest {
            reel_id: uuid::Uuid::nil(),
            source_url: "http://x".into(),
            start_ms: 0,
            end_ms: 1000,
        })
        .await
        .expect("cut");
    assert_eq!(
        log.lock().unwrap().as_slice(),
        [
            "main:render:ai_avatar",
            "veo:render:motion",
            "main:render:broll",
            "main:cut"
        ]
    );
}
