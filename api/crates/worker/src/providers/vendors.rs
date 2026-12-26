//! Adapters for the media vendors, each speaking the vendor's own API:
//!
//! - `HiggsfieldRenderer`: Higgsfield's request API (`POST {base}/{model path}`, then the
//!   `status_url` it returns until the request is `completed`). The clip is fitted to the reel's
//!   length with ffmpeg and the narration is laid over it.
//! - `ElevenLabsVoice`: ElevenLabs text to speech (`POST /v1/text-to-speech/{voice}`), which
//!   answers with the audio itself.
//! - `OpenAiTranscriber`: the OpenAI audio transcription API (`POST {base}/audio/transcriptions`)
//!   and the services that copy it (Groq, Azure OpenAI, a self-hosted Whisper server).
//! - `SmtpEmail`: e-mail through the shared SMTP client.
//!
//! All three media adapters answer `Ready`, so no vendor callback is involved.

use super::muse::ffmpeg;
use super::*;
use std::time::Duration;

pub const HIGGSFIELD_BASE_URL: &str = "https://api.higgsfield.ai";
pub const HIGGSFIELD_DEFAULT_MODEL: &str = "kling-video/v3.0/pro/text-to-video";
pub const ELEVENLABS_BASE_URL: &str = "https://api.elevenlabs.io";
pub const ELEVENLABS_DEFAULT_MODEL: &str = "eleven_multilingual_v2";
pub const OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
pub const OPENAI_DEFAULT_ASR_MODEL: &str = "whisper-1";

fn short(text: &str) -> String {
    text.chars().take(300).collect()
}

/// 5xx, 429 and 423 (model temporarily blocked) are worth another try; the rest are final.
fn by_status(vendor: &str, status: reqwest::StatusCode, body: &str) -> ProviderError {
    let msg = match status.as_u16() {
        401 => format!("{vendor} refused the key (401). Check it in Settings → Integrations."),
        403 => format!("{vendor} refused the request (403): {}", short(body)),
        _ => format!("{vendor} answered {status}: {}", short(body)),
    };
    if status.is_server_error() || matches!(status.as_u16(), 429 | 423) {
        ProviderError::Unavailable(msg)
    } else {
        ProviderError::Rejected(msg)
    }
}

async fn download(http: &reqwest::Client, url: &str, what: &str) -> Result<Vec<u8>, ProviderError> {
    let resp = http
        .get(url)
        .send()
        .await
        .map_err(|e| ProviderError::Unavailable(format!("could not download {what}: {e}")))?;
    if !resp.status().is_success() {
        return Err(ProviderError::Unavailable(format!(
            "could not download {what}: {}",
            resp.status()
        )));
    }
    resp.bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| ProviderError::Unavailable(format!("could not download {what}: {e}")))
}

// ------------------------------------------------------------------ Higgsfield

pub struct HiggsfieldRenderer {
    http: reqwest::Client,
    base_url: String,
    /// `KEY_ID:KEY_SECRET`, as Higgsfield's `Authorization: Key …` header wants it.
    credentials: String,
    model: String,
    poll_every: Duration,
    max_wait: Duration,
}

impl HiggsfieldRenderer {
    /// `key_id` may already hold `id:secret`; otherwise the two are joined.
    pub fn new(
        http: reqwest::Client,
        base_url: String,
        key_id: &str,
        key_secret: &str,
        model: Option<String>,
    ) -> HiggsfieldRenderer {
        let credentials = if key_secret.is_empty() || key_id.contains(':') {
            key_id.to_string()
        } else {
            format!("{key_id}:{key_secret}")
        };
        HiggsfieldRenderer {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            credentials,
            model: model
                .unwrap_or_else(|| HIGGSFIELD_DEFAULT_MODEL.to_string())
                .trim_matches('/')
                .to_string(),
            poll_every: Duration::from_secs(5),
            // The queue hands a job to another worker after 15 minutes; stay well inside that.
            max_wait: Duration::from_secs(10 * 60),
        }
    }

    pub fn with_polling(mut self, every: Duration, max_wait: Duration) -> HiggsfieldRenderer {
        self.poll_every = every;
        self.max_wait = max_wait;
        self
    }

    fn auth(&self) -> String {
        format!("Key {}", self.credentials)
    }

    async fn submit(&self, req: &RenderRequest, seconds: i32) -> Result<String, ProviderError> {
        let body = serde_json::json!({
            "prompt": clip_prompt(req),
            "aspect_ratio": "9:16",
            "duration": seconds,
            // The reel's own narration is laid over the clip afterwards.
            "sound": if req.audio_url.is_some() { "off" } else { "on" },
        });
        let resp = self
            .http
            .post(format!("{}/{}", self.base_url, self.model))
            .header("authorization", self.auth())
            // A retried job must not pay for a second clip of the same reel.
            .header("idempotency-key", format!("reelearn-{}", req.reel_id))
            .json(&body)
            .send()
            .await
            .map_err(|e| ProviderError::Unavailable(e.to_string()))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(by_status("Higgsfield", status, &text));
        }
        let v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| ProviderError::Rejected(format!("invalid JSON from Higgsfield: {e}")))?;
        if let Some(url) = v["status_url"].as_str() {
            return Ok(url.to_string());
        }
        v["request_id"]
            .as_str()
            .map(|id| format!("{}/requests/{id}/status", self.base_url))
            .ok_or_else(|| ProviderError::Rejected("Higgsfield returned no request id".into()))
    }

    /// Poll until the request finishes; returns the video URL.
    async fn wait(&self, status_url: &str) -> Result<String, ProviderError> {
        let started = std::time::Instant::now();
        loop {
            let resp = self
                .http
                .get(status_url)
                .header("authorization", self.auth())
                .send()
                .await
                .map_err(|e| ProviderError::Unavailable(e.to_string()))?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(by_status("Higgsfield", status, &text));
            }
            let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
                ProviderError::Rejected(format!("invalid JSON from Higgsfield: {e}"))
            })?;
            match v["status"].as_str().unwrap_or("") {
                "completed" => {
                    return v["video"]["url"]
                        .as_str()
                        .map(str::to_string)
                        .ok_or_else(|| {
                            ProviderError::Rejected(
                                "Higgsfield finished without a video; choose a video model".into(),
                            )
                        });
                }
                "failed" | "canceled" => {
                    return Err(ProviderError::Rejected(format!(
                        "Higgsfield could not render the clip: {}",
                        v["error"].as_str().unwrap_or("no reason given")
                    )));
                }
                "nsfw" => {
                    return Err(ProviderError::Rejected(
                        "Higgsfield's content filter refused this clip; reword the script".into(),
                    ));
                }
                _ => {}
            }
            if started.elapsed() >= self.max_wait {
                return Err(ProviderError::Unavailable(
                    "Higgsfield is still rendering; the step will be tried again".into(),
                ));
            }
            tokio::time::sleep(self.poll_every).await;
        }
    }
}

/// What the clip should show: the scene, never text (captions are added by the app).
pub fn clip_prompt(req: &RenderRequest) -> String {
    let presenter = req.presenter["name"]
        .as_str()
        .unwrap_or("a store colleague");
    let style = match req.style.as_str() {
        "motion" => "Clean motion-graphics animation with bold shapes and high contrast",
        "broll" => "Documentary b-roll of the real workplace in natural light, slow camera move",
        _ => "A friendly presenter speaking to camera on a retail store floor, realistic, steady shot",
    };
    format!(
        "{style}. Vertical 9:16 workplace learning clip. Presenter: {presenter}. The moment: {}. No on-screen text, no logos, lower third kept clear.",
        req.caption_line.chars().take(200).collect::<String>()
    )
}

#[async_trait]
impl VideoRenderer for HiggsfieldRenderer {
    fn name(&self) -> &'static str {
        "higgsfield"
    }

    async fn render(&self, req: RenderRequest) -> Result<MediaResult, ProviderError> {
        if !self.credentials.contains(':') {
            return Err(ProviderError::Config(
                "Higgsfield needs both the key ID and the key secret".into(),
            ));
        }
        let narration = match &req.audio_url {
            Some(url) => download(&self.http, url, "the narration")
                .await
                .ok()
                .filter(|b| b.len() > 1024),
            None => None,
        };
        let words = req.script.split_whitespace().count() as i32;
        let mut target_ms = (words * 400).clamp(20_000, 60_000);
        if let Some(a) = &narration {
            if let Some(ms) = ffmpeg::duration_ms(a).await {
                target_ms = ms.clamp(5_000, 90_000);
            }
        }
        let clip_seconds = (target_ms / 1000).clamp(5, 10);
        let status_url = self.submit(&req, clip_seconds).await?;
        let video_url = self.wait(&status_url).await?;
        let clip = download(&self.http, &video_url, "the rendered clip").await?;
        match ffmpeg::fit_clip(&clip, target_ms, narration.as_deref()).await {
            Ok(mp4) => Ok(MediaResult::Ready {
                bytes: mp4,
                mime: "video/mp4".into(),
                duration_ms: target_ms,
                poster: None,
            }),
            Err(e) => {
                // Without ffmpeg the vendor's clip is still a real video; keep it as it came.
                tracing::warn!(error = %e, "could not fit the Higgsfield clip to the reel length; storing it as rendered");
                Ok(MediaResult::Ready {
                    bytes: clip,
                    mime: "video/mp4".into(),
                    duration_ms: clip_seconds * 1000,
                    poster: None,
                })
            }
        }
    }

    async fn cut(&self, req: CutRequest) -> Result<MediaResult, ProviderError> {
        let mp4 = ffmpeg::cut(&req.source_url, req.start_ms, req.end_ms).await?;
        Ok(MediaResult::Ready {
            bytes: mp4,
            mime: "video/mp4".into(),
            duration_ms: (req.end_ms - req.start_ms).clamp(1000, 90_000),
            poster: None,
        })
    }
}

// ------------------------------------------------------------------ ElevenLabs

pub struct ElevenLabsVoice {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
    default_voice: Option<String>,
}

impl ElevenLabsVoice {
    pub fn new(
        http: reqwest::Client,
        base_url: String,
        api_key: String,
        model: Option<String>,
        default_voice: Option<String>,
    ) -> ElevenLabsVoice {
        ElevenLabsVoice {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            model: model.unwrap_or_else(|| ELEVENLABS_DEFAULT_MODEL.to_string()),
            default_voice,
        }
    }
}

#[async_trait]
impl VoiceSynth for ElevenLabsVoice {
    fn name(&self) -> &'static str {
        "elevenlabs"
    }

    async fn synthesize(
        &self,
        text: &str,
        _language: &str,
        voice_id: Option<&str>,
    ) -> Result<MediaResult, ProviderError> {
        let voice = voice_id
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .or(self.default_voice.as_deref())
            .ok_or_else(|| {
                ProviderError::Config(
                    "No voice chosen. Set a default voice ID in the voice settings.".into(),
                )
            })?;
        let resp = self
            .http
            .post(format!(
                "{}/v1/text-to-speech/{voice}?output_format=mp3_44100_128",
                self.base_url
            ))
            .header("xi-api-key", &self.api_key)
            .json(&serde_json::json!({ "text": text, "model_id": self.model }))
            .send()
            .await
            .map_err(|e| ProviderError::Unavailable(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(by_status("ElevenLabs", status, &body));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ProviderError::Unavailable(e.to_string()))?
            .to_vec();
        if bytes.len() < 512 {
            return Err(ProviderError::Rejected(
                "ElevenLabs returned no audio".into(),
            ));
        }
        let words = text.split_whitespace().count() as i32;
        let duration_ms = match ffmpeg::duration_ms(&bytes).await {
            Some(ms) => ms,
            None => (words * 400).clamp(2_000, 90_000),
        };
        Ok(MediaResult::Ready {
            bytes,
            mime: "audio/mpeg".into(),
            duration_ms,
            poster: None,
        })
    }
}

// ------------------------------------------------------------------ OpenAI-compatible transcription

pub struct OpenAiTranscriber {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
}

/// The transcription API refuses uploads over 25 MB.
const MAX_UPLOAD: usize = 24 * 1024 * 1024;

impl OpenAiTranscriber {
    pub fn new(
        http: reqwest::Client,
        base_url: String,
        api_key: String,
        model: Option<String>,
    ) -> OpenAiTranscriber {
        OpenAiTranscriber {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            model: model.unwrap_or_else(|| OPENAI_DEFAULT_ASR_MODEL.to_string()),
        }
    }
}

/// `segments: [{start, end, text}]` in seconds, as `verbose_json` answers.
pub fn segments_from_verbose_json(v: &serde_json::Value) -> Vec<TranscriptSegment> {
    let ms = |x: &serde_json::Value| x.as_f64().map(|s| (s * 1000.0).round() as i32);
    let mut out: Vec<TranscriptSegment> = v["segments"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    let text = s["text"].as_str()?.trim().to_string();
                    (!text.is_empty()).then_some(TranscriptSegment {
                        start_ms: ms(&s["start"])?,
                        end_ms: ms(&s["end"])?,
                        text,
                        speaker: s["speaker"].as_str().map(str::to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    if out.is_empty() {
        // A model that only returns text: keep it as one segment over the whole recording.
        if let Some(text) = v["text"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
            out.push(TranscriptSegment {
                start_ms: 0,
                end_ms: ms(&v["duration"]).unwrap_or(0),
                text: text.to_string(),
                speaker: None,
            });
        }
    }
    out
}

#[async_trait]
impl Transcriber for OpenAiTranscriber {
    fn name(&self) -> &'static str {
        "openai-transcribe"
    }

    async fn transcribe(
        &self,
        media_url: &str,
        language_hint: Option<&str>,
    ) -> Result<TranscriptResult, ProviderError> {
        let mut media = download(&self.http, media_url, "the recording").await?;
        let mut file_name = "recording.mp3";
        // Video and large recordings are reduced to speech-quality audio first.
        match ffmpeg::to_mp3(&media).await {
            Ok(mp3) => media = mp3,
            Err(e) if media.len() > MAX_UPLOAD => {
                return Err(ProviderError::Rejected(format!(
                    "the recording is over 25 MB and could not be reduced: {e}"
                )));
            }
            Err(_) => file_name = "recording",
        }
        if media.len() > MAX_UPLOAD {
            return Err(ProviderError::Rejected(
                "the recording is too long to transcribe in one piece (over 25 MB of audio); split it".into(),
            ));
        }
        let mut form = reqwest::multipart::Form::new()
            .part(
                "file",
                reqwest::multipart::Part::bytes(media).file_name(file_name),
            )
            .text("model", self.model.clone())
            .text("response_format", "verbose_json");
        if let Some(lang) = language_hint.filter(|l| l.len() == 2) {
            form = form.text("language", lang.to_string());
        }
        let resp = self
            .http
            .post(format!("{}/audio/transcriptions", self.base_url))
            .bearer_auth(&self.api_key)
            .multipart(form)
            .send()
            .await
            .map_err(|e| ProviderError::Unavailable(e.to_string()))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(by_status("The transcription service", status, &text));
        }
        let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
            ProviderError::Rejected(format!("invalid JSON from the transcription service: {e}"))
        })?;
        let segments = segments_from_verbose_json(&v);
        if segments.is_empty() {
            return Err(ProviderError::Rejected(
                "the transcription came back empty".into(),
            ));
        }
        Ok(TranscriptResult::Ready {
            segments,
            language: v["language"].as_str().map(str::to_string),
        })
    }
}

// ------------------------------------------------------------------ e-mail

pub struct SmtpEmail {
    smtp: reelearn_api::services::email::Smtp,
}

impl SmtpEmail {
    pub fn new(smtp: reelearn_api::services::email::Smtp) -> SmtpEmail {
        SmtpEmail { smtp }
    }
}

#[async_trait]
impl EmailSender for SmtpEmail {
    fn name(&self) -> &'static str {
        "smtp"
    }
    async fn send(&self, to: &str, subject: &str, body: &str) -> Result<String, ProviderError> {
        use reelearn_api::services::email::EmailError;
        self.smtp
            .send(to, subject, body)
            .await
            .map_err(|e| match e {
                EmailError::Config(m) => ProviderError::Config(m),
                EmailError::Rejected(m) => ProviderError::Rejected(m),
                EmailError::Unavailable(m) => ProviderError::Unavailable(m),
            })
    }
}

/// Push notifications through Firebase Cloud Messaging.
pub struct FcmPush {
    fcm: reelearn_api::services::push::Fcm,
}

impl FcmPush {
    pub fn new(fcm: reelearn_api::services::push::Fcm) -> FcmPush {
        FcmPush { fcm }
    }
}

#[async_trait]
impl PushSender for FcmPush {
    fn name(&self) -> &'static str {
        "fcm"
    }
    async fn send(
        &self,
        device_token: &str,
        message: &PushMessage,
    ) -> Result<PushOutcome, ProviderError> {
        use reelearn_api::services::push::PushError;
        match self.fcm.send(device_token, message).await {
            Ok(name) => Ok(PushOutcome::Sent(name)),
            Err(PushError::Unregistered) => Ok(PushOutcome::Unregistered),
            Err(PushError::Temporary(m)) => Err(ProviderError::Unavailable(m)),
            Err(PushError::Config(m)) => Err(ProviderError::Config(m)),
            Err(PushError::Rejected(m)) => Err(ProviderError::Rejected(m)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbose_json_segments_become_milliseconds() {
        let v = serde_json::json!({ "language": "arabic", "duration": 9.5, "text": "a b", "segments": [
            { "id": 0, "start": 0.0, "end": 4.2, "text": " Greet the customer first." },
            { "id": 1, "start": 4.2, "end": 9.5, "text": " Then ask what they need." },
            { "id": 2, "start": 9.5, "end": 9.5, "text": "  " }
        ] });
        let segs = segments_from_verbose_json(&v);
        assert_eq!(segs.len(), 2);
        assert_eq!((segs[1].start_ms, segs[1].end_ms), (4200, 9500));
        assert_eq!(segs[0].text, "Greet the customer first.");
    }

    #[test]
    fn text_only_answers_become_one_segment() {
        let v = serde_json::json!({ "text": "One line.", "duration": 3.0 });
        let segs = segments_from_verbose_json(&v);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].end_ms, 3000);
        assert!(segments_from_verbose_json(&serde_json::json!({ "text": " " })).is_empty());
    }

    #[test]
    fn higgsfield_credentials_join_id_and_secret() {
        let http = reqwest::Client::new();
        let r = HiggsfieldRenderer::new(http.clone(), "https://x/".into(), "id", "sec", None);
        assert_eq!(r.auth(), "Key id:sec");
        assert_eq!(r.model, HIGGSFIELD_DEFAULT_MODEL);
        let r =
            HiggsfieldRenderer::new(http, "https://x".into(), "id:sec", "", Some("/a/b/".into()));
        assert_eq!((r.auth().as_str(), r.model.as_str()), ("Key id:sec", "a/b"));
    }
}
