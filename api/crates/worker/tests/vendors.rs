//! The media and messaging adapters against local mocks that speak each vendor's own API:
//! Higgsfield (submit, poll, download), ElevenLabs text to speech, OpenAI-style transcription,
//! WhatsApp templates and SMTP. No database: these exercise the HTTP and SMTP clients only.

use axum::body::Bytes;
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use reelearn_worker::providers::vendors::{
    ElevenLabsVoice, HiggsfieldRenderer, OpenAiTranscriber, SmtpEmail,
};
use reelearn_worker::providers::{
    real::MetaWhatsApp, EmailSender, MediaResult, Notice, ProviderError, RenderRequest,
    Transcriber, TranscriptResult, VideoRenderer, VoiceSynth, WhatsAppSender,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Seen {
    auth: Vec<String>,
    bodies: Vec<Value>,
    polls: usize,
    idempotency: Vec<String>,
    form: Vec<(String, String)>,
}

#[derive(Clone, Default)]
struct Mock {
    seen: Arc<Mutex<Seen>>,
    base: Arc<Mutex<String>>,
    /// What the request ends as: `completed`, `failed` or `nsfw`.
    outcome: Arc<Mutex<String>>,
}

fn header(h: &HeaderMap, name: &str) -> String {
    h.get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string()
}

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        axum::serve(listener, router).await.expect("serve");
    });
    format!("http://{addr}")
}

/// A real, tiny MP4 so ffmpeg can loop it (made with ffmpeg itself when it is installed).
async fn sample_clip() -> Vec<u8> {
    let path = std::env::temp_dir().join(format!("reelearn-test-{}.mp4", uuid::Uuid::new_v4()));
    let ok = tokio::process::Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
        .arg("testsrc=size=180x320:rate=10:duration=1")
        .args(["-pix_fmt", "yuv420p"])
        .arg(&path)
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false);
    let bytes = if ok {
        tokio::fs::read(&path).await.unwrap_or_default()
    } else {
        b"not-a-real-mp4-but-ffmpeg-is-missing".to_vec()
    };
    let _ = tokio::fs::remove_file(&path).await;
    bytes
}

// ------------------------------------------------------------------ Higgsfield

async fn hf_submit(
    State(m): State<Mock>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let mut seen = m.seen.lock().unwrap();
    seen.auth.push(header(&headers, "authorization"));
    seen.idempotency.push(header(&headers, "idempotency-key"));
    seen.bodies.push(body);
    if header(&headers, "authorization") != "Key kid:ksecret" {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "detail": "Invalid credentials" })),
        );
    }
    let base = m.base.lock().unwrap().clone();
    (
        StatusCode::OK,
        Json(
            json!({ "status": "queued", "request_id": "req-1", "status_url": format!("{base}/requests/req-1/status") }),
        ),
    )
}

async fn hf_status(State(m): State<Mock>, Path(_id): Path<String>) -> Json<Value> {
    let mut seen = m.seen.lock().unwrap();
    seen.polls += 1;
    if seen.polls < 3 {
        return Json(json!({ "status": "in_progress", "request_id": "req-1" }));
    }
    let base = m.base.lock().unwrap().clone();
    match m.outcome.lock().unwrap().as_str() {
        "failed" => Json(json!({ "status": "failed", "error": "model overloaded" })),
        "nsfw" => Json(json!({ "status": "nsfw", "error": null })),
        _ => Json(
            json!({ "status": "completed", "request_id": "req-1", "video": { "url": format!("{base}/files/clip.mp4") } }),
        ),
    }
}

async fn higgsfield(outcome: &str) -> (Mock, String) {
    let mock = Mock::default();
    *mock.outcome.lock().unwrap() = outcome.to_string();
    let clip = sample_clip().await;
    let router = Router::new()
        .route("/kling-video/v3.0/pro/text-to-video", post(hf_submit))
        .route("/requests/{id}/status", get(hf_status))
        .route(
            "/files/clip.mp4",
            get(move || {
                let clip = clip.clone();
                async move { clip }
            }),
        )
        .with_state(mock.clone());
    let base = serve(router).await;
    *mock.base.lock().unwrap() = base.clone();
    (mock, base)
}

fn render_request() -> RenderRequest {
    RenderRequest {
        reel_id: uuid::Uuid::nil(),
        style: "ai_avatar".into(),
        script: "Greet every customer within ten seconds. Ask what they need today.".into(),
        caption_line: "Greet every customer within ten seconds".into(),
        language: "en".into(),
        presenter: json!({ "name": "Noura" }),
        audio_url: None,
    }
}

fn renderer(base: &str, id: &str, secret: &str) -> HiggsfieldRenderer {
    HiggsfieldRenderer::new(reqwest::Client::new(), base.into(), id, secret, None)
        .with_polling(Duration::from_millis(5), Duration::from_secs(5))
}

#[tokio::test]
async fn higgsfield_submits_polls_and_returns_the_video() {
    let (mock, base) = higgsfield("completed").await;
    let result = renderer(&base, "kid", "ksecret")
        .render(render_request())
        .await
        .expect("render");
    let MediaResult::Ready {
        bytes,
        mime,
        duration_ms,
        ..
    } = result
    else {
        panic!("Higgsfield answers Ready after polling");
    };
    assert_eq!(mime, "video/mp4");
    assert!(bytes.len() > 100, "a video came back");
    assert!(duration_ms >= 5_000);
    let seen = mock.seen.lock().unwrap();
    assert_eq!(seen.auth[0], "Key kid:ksecret");
    assert_eq!(
        seen.idempotency[0],
        format!("reelearn-{}", uuid::Uuid::nil())
    );
    assert_eq!(seen.bodies[0]["aspect_ratio"], "9:16");
    assert_eq!(seen.bodies[0]["sound"], "on");
    assert!(seen.bodies[0]["prompt"].as_str().unwrap().contains("Noura"));
    let d = seen.bodies[0]["duration"].as_i64().unwrap();
    assert!((5..=10).contains(&d));
    assert!(seen.polls >= 3, "polled until completed");
}

#[tokio::test]
async fn higgsfield_failures_carry_the_reason() {
    let (_m, base) = higgsfield("failed").await;
    let e = renderer(&base, "kid", "ksecret")
        .render(render_request())
        .await
        .expect_err("failed");
    assert!(
        matches!(&e, ProviderError::Rejected(m) if m.contains("model overloaded")),
        "{e}"
    );

    let (_m, base) = higgsfield("nsfw").await;
    let e = renderer(&base, "kid", "ksecret")
        .render(render_request())
        .await
        .expect_err("nsfw");
    assert!(e.to_string().contains("content filter"), "{e}");

    let (_m, base) = higgsfield("completed").await;
    let e = renderer(&base, "kid", "wrong")
        .render(render_request())
        .await
        .expect_err("bad key");
    assert!(
        matches!(&e, ProviderError::Rejected(m) if m.contains("401")),
        "{e}"
    );
    assert!(!e.is_transient());

    let e = renderer(&base, "only-an-id", "")
        .render(render_request())
        .await
        .expect_err("no secret");
    assert!(matches!(e, ProviderError::Config(_)));
}

// ------------------------------------------------------------------ ElevenLabs

async fn tts(
    State(m): State<Mock>,
    Path(voice): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Vec<u8>) {
    let mut seen = m.seen.lock().unwrap();
    seen.auth.push(header(&headers, "xi-api-key"));
    seen.bodies.push(json!({ "voice": voice, "body": body }));
    if header(&headers, "xi-api-key") != "el-key" {
        return (
            StatusCode::UNAUTHORIZED,
            b"{\"detail\":\"bad key\"}".to_vec(),
        );
    }
    (StatusCode::OK, vec![0xFFu8; 4096])
}

#[tokio::test]
async fn elevenlabs_returns_audio_and_uses_the_default_voice() {
    let mock = Mock::default();
    let base = serve(
        Router::new()
            .route("/v1/text-to-speech/{voice}", post(tts))
            .with_state(mock.clone()),
    )
    .await;
    let http = reqwest::Client::new();
    let voice = ElevenLabsVoice::new(
        http.clone(),
        base.clone(),
        "el-key".into(),
        None,
        Some("voice-default".into()),
    );
    let r = voice
        .synthesize("مرحباً بكم في المتجر", "ar", None)
        .await
        .expect("tts");
    let MediaResult::Ready {
        bytes,
        mime,
        duration_ms,
        ..
    } = r
    else {
        panic!("ElevenLabs answers with audio");
    };
    assert_eq!((bytes.len(), mime.as_str()), (4096, "audio/mpeg"));
    assert!(duration_ms > 0);
    voice
        .synthesize("Hello", "en", Some("voice-picked"))
        .await
        .expect("tts with a chosen voice");
    {
        let seen = mock.seen.lock().unwrap();
        assert_eq!(seen.bodies[0]["voice"], "voice-default");
        assert_eq!(seen.bodies[0]["body"]["model_id"], "eleven_multilingual_v2");
        assert_eq!(seen.bodies[1]["voice"], "voice-picked");
    }
    let no_voice = ElevenLabsVoice::new(http.clone(), base.clone(), "el-key".into(), None, None);
    assert!(matches!(
        no_voice.synthesize("Hello", "en", None).await,
        Err(ProviderError::Config(_))
    ));
    let bad = ElevenLabsVoice::new(http, base, "nope".into(), None, Some("v".into()));
    let e = bad.synthesize("Hello", "en", None).await.expect_err("401");
    assert!(e.to_string().contains("refused the key"), "{e}");
}

// ------------------------------------------------------------------ transcription

async fn transcriptions(
    State(m): State<Mock>,
    headers: HeaderMap,
    mut form: Multipart,
) -> (StatusCode, Json<Value>) {
    let mut fields = Vec::new();
    while let Ok(Some(field)) = form.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        let value = if name == "file" {
            format!(
                "{} bytes",
                field.bytes().await.map(|b| b.len()).unwrap_or(0)
            )
        } else {
            field.text().await.unwrap_or_default()
        };
        fields.push((name, value));
    }
    let mut seen = m.seen.lock().unwrap();
    seen.auth.push(header(&headers, "authorization"));
    seen.form = fields;
    (
        StatusCode::OK,
        Json(
            json!({ "language": "english", "duration": 6.0, "text": "Welcome. Ask what they need.", "segments": [
            { "start": 0.0, "end": 2.5, "text": " Welcome." },
            { "start": 2.5, "end": 6.0, "text": " Ask what they need." }
        ] }),
        ),
    )
}

#[tokio::test]
async fn openai_style_transcription_uploads_the_recording_and_reads_segments() {
    let mock = Mock::default();
    let base = serve(
        Router::new()
            .route("/v1/audio/transcriptions", post(transcriptions))
            .route(
                "/media/talk.wav",
                get(|| async { Bytes::from(vec![0u8; 2048]) }),
            )
            .with_state(mock.clone()),
    )
    .await;
    let asr = OpenAiTranscriber::new(
        reqwest::Client::new(),
        format!("{base}/v1"),
        "sk-test".into(),
        None,
    );
    let r = asr
        .transcribe(&format!("{base}/media/talk.wav"), Some("en"))
        .await
        .expect("transcribe");
    let TranscriptResult::Ready { segments, language } = r else {
        panic!("the transcription API answers synchronously");
    };
    assert_eq!(segments.len(), 2);
    assert_eq!((segments[1].start_ms, segments[1].end_ms), (2500, 6000));
    assert_eq!(language.as_deref(), Some("english"));
    let seen = mock.seen.lock().unwrap();
    assert_eq!(seen.auth[0], "Bearer sk-test");
    let field = |n: &str| {
        seen.form
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    assert_eq!(field("model"), "whisper-1");
    assert_eq!(field("response_format"), "verbose_json");
    assert_eq!(field("language"), "en");
    assert!(field("file").ends_with("bytes"));
}

// ------------------------------------------------------------------ WhatsApp templates

async fn wa_messages(
    State(m): State<Mock>,
    Path(_number): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Json<Value> {
    let mut seen = m.seen.lock().unwrap();
    seen.auth.push(header(&headers, "authorization"));
    seen.bodies.push(body);
    Json(json!({ "messages": [{ "id": "wamid.TEST" }] }))
}

#[tokio::test]
async fn whatsapp_sends_templates_for_notices_and_text_for_replies() {
    let mock = Mock::default();
    let base = serve(
        Router::new()
            .route("/{number}/messages", post(wa_messages))
            .with_state(mock.clone()),
    )
    .await;
    let config = json!({ "template_otp": "signin_code", "template_language": "ar" });
    let wa = MetaWhatsApp::new(reqwest::Client::new(), "1055".into(), "wa-token".into())
        .with_base_url(base)
        .with_templates(config.as_object().unwrap());
    assert!(wa.has_template("otp") && !wa.has_template("invite"));
    let otp = Notice {
        purpose: "otp",
        language: "en".into(),
        params: vec!["482913".into()],
        variant: 0,
    };
    let id = wa
        .send_notice("+966500000001", &otp, "Your code is 482913")
        .await
        .expect("otp");
    assert_eq!(id, "wamid.TEST");
    let invite = Notice {
        purpose: "invite",
        language: "en".into(),
        params: vec!["Sara".into()],
        variant: 0,
    };
    wa.send_notice("+966500000001", &invite, "Hi Sara")
        .await
        .expect("invite without a template goes as text");
    let seen = mock.seen.lock().unwrap();
    assert_eq!(seen.auth[0], "Bearer wa-token");
    assert_eq!(seen.bodies[0]["type"], "template");
    assert_eq!(seen.bodies[0]["template"]["name"], "signin_code");
    assert_eq!(seen.bodies[0]["template"]["language"]["code"], "ar");
    assert_eq!(
        seen.bodies[0]["template"]["components"][0]["parameters"][0]["text"],
        "482913"
    );
    assert_eq!(seen.bodies[1]["type"], "text");
    assert_eq!(seen.bodies[1]["text"]["body"], "Hi Sara");
}

// ------------------------------------------------------------------ SMTP

/// A minimal SMTP server: accepts one message per connection and records it.
async fn smtp_server(received: Arc<Mutex<Vec<String>>>) -> u16 {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let received = received.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                let _ = write.write_all(b"220 mock ESMTP\r\n").await;
                let mut in_data = false;
                let mut message = String::new();
                while let Ok(Some(line)) = lines.next_line().await {
                    if in_data {
                        if line == "." {
                            in_data = false;
                            received.lock().unwrap().push(std::mem::take(&mut message));
                            let _ = write.write_all(b"250 2.0.0 queued as TEST1\r\n").await;
                        } else {
                            message.push_str(&line);
                            message.push('\n');
                        }
                        continue;
                    }
                    let upper = line.to_ascii_uppercase();
                    let reply: &[u8] = if upper.starts_with("EHLO") || upper.starts_with("HELO") {
                        b"250-mock\r\n250 8BITMIME\r\n"
                    } else if upper.starts_with("DATA") {
                        in_data = true;
                        b"354 go ahead\r\n"
                    } else if upper.starts_with("QUIT") {
                        let _ = write.write_all(b"221 bye\r\n").await;
                        break;
                    } else if upper.starts_with("RCPT TO:<NOBODY@") {
                        b"550 5.1.1 no such user\r\n"
                    } else {
                        b"250 ok\r\n"
                    };
                    let _ = write.write_all(reply).await;
                }
            });
        }
    });
    port
}

#[tokio::test]
async fn smtp_delivers_a_sign_in_code_and_reports_refusals() {
    use reelearn_api::services::email::Smtp;
    let received = Arc::new(Mutex::new(Vec::new()));
    let port = smtp_server(received.clone()).await;
    let config = json!({
        "host": "127.0.0.1", "port": port.to_string(), "security": "none",
        "from": "learn@alwadi.example", "from_name": "Reelearn"
    });
    let smtp = Smtp::from_config(config.as_object().unwrap()).expect("config");
    smtp.check().await.expect("connection test");
    let email = SmtpEmail::new(smtp);
    let answer = email
        .send(
            "noura@alwadi.example",
            "482913 is your Reelearn code",
            "Your code is 482913",
        )
        .await
        .expect("send");
    assert!(answer.contains("queued"), "{answer}");
    {
        let got = received.lock().unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].contains("Subject: 482913 is your Reelearn code"));
        assert!(got[0].contains("To: noura@alwadi.example"));
        assert!(got[0].contains("Reelearn"));
        assert!(got[0].contains("Your code is 482913"));
    }
    let e = email
        .send("nobody@alwadi.example", "s", "b")
        .await
        .expect_err("refused recipient");
    assert!(matches!(e, ProviderError::Rejected(_)), "{e}");

    let closed = json!({ "host": "127.0.0.1", "port": "1", "security": "none", "from": "a@b.co" });
    let e = SmtpEmail::new(Smtp::from_config(closed.as_object().unwrap()).unwrap())
        .send("x@y.co", "s", "b")
        .await
        .expect_err("nothing listens there");
    assert!(e.is_transient(), "{e}");
}
