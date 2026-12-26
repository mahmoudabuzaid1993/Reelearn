//! Veo on Google Cloud (Vertex AI): `POST …/models/{model}:predictLongRunning`, then
//! `:fetchPredictOperation` until the operation is done. The clip comes back as base64 inside
//! the operation, is fitted to the reel's length with ffmpeg, and the narration is laid over it.
//!
//! [`StyleRouter`] sends motion-style reels here and everything else to the main video provider.

use super::muse::ffmpeg;
use super::*;
use base64::Engine;
use reelearn_api::services::push::{Fcm, PushError};
use reelearn_api::services::veo;
use std::time::Duration;

pub struct VeoRenderer {
    http: reqwest::Client,
    account: Fcm,
    base_url: String,
    location: String,
    model: String,
    poll_every: Duration,
    max_wait: Duration,
}

fn short(text: &str) -> String {
    text.chars().take(300).collect()
}

impl VeoRenderer {
    pub fn from_config(
        http: reqwest::Client,
        config: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<VeoRenderer, ProviderError> {
        let account = Fcm::from_config(http.clone(), config)
            .map_err(|e| ProviderError::Config(format!("Veo: {e}")))?
            .with_scope(veo::SCOPE);
        let location = veo::location(config);
        Ok(VeoRenderer {
            http,
            account,
            base_url: veo::base_url(config, &location),
            location,
            model: veo::model(config),
            poll_every: Duration::from_secs(10),
            // The queue hands a job to another worker after 15 minutes; stay well inside that.
            max_wait: Duration::from_secs(10 * 60),
        })
    }

    pub fn with_polling(mut self, every: Duration, max_wait: Duration) -> VeoRenderer {
        self.poll_every = every;
        self.max_wait = max_wait;
        self
    }

    fn model_url(&self) -> String {
        format!(
            "{}/v1/projects/{}/locations/{}/publishers/google/models/{}",
            self.base_url,
            self.account.project_id(),
            self.location,
            self.model
        )
    }

    async fn token(&self) -> Result<String, ProviderError> {
        self.account.access_token().await.map_err(|e| match e {
            PushError::Temporary(m) => ProviderError::Unavailable(m),
            PushError::Config(m) => ProviderError::Config(format!("Veo: {m}")),
            other => ProviderError::Rejected(format!("Veo: {other}")),
        })
    }

    async fn call(
        &self,
        action: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, ProviderError> {
        let resp = self
            .http
            .post(format!("{}:{action}", self.model_url()))
            .bearer_auth(self.token().await?)
            .timeout(Duration::from_secs(120))
            .json(body)
            .send()
            .await
            .map_err(|e| ProviderError::Unavailable(format!("Veo unreachable: {e}")))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let msg = match status.as_u16() {
                401 => "Google Cloud refused the service account (401). Check the Veo key in Settings → Integrations.".to_string(),
                403 => format!("Google Cloud refused the request (403): the service account needs the Vertex AI User role and the project needs Vertex AI enabled. {}", short(&text)),
                404 => format!("Veo model {} was not found in {} (404). Check the model name and location.", self.model, self.location),
                _ => format!("Veo answered {status}: {}", short(&text)),
            };
            return Err(if status.is_server_error() || status.as_u16() == 429 {
                ProviderError::Unavailable(msg)
            } else {
                ProviderError::Rejected(msg)
            });
        }
        serde_json::from_str(&text).map_err(|_| {
            ProviderError::Unavailable(format!("Veo sent an unreadable answer: {}", short(&text)))
        })
    }

    /// Clip lengths Veo offers are 4, 6 and 8 seconds.
    fn clip_seconds(target_ms: i32) -> i32 {
        match target_ms {
            ..=4_500 => 4,
            4_501..=6_500 => 6,
            _ => 8,
        }
    }

    async fn generate(&self, req: &RenderRequest, seconds: i32) -> Result<Vec<u8>, ProviderError> {
        let started = self
            .call(
                "predictLongRunning",
                &serde_json::json!({
                    "instances": [{ "prompt": super::vendors::clip_prompt(req) }],
                    "parameters": {
                        "sampleCount": 1,
                        "aspectRatio": "9:16",
                        "resolution": "720p",
                        "durationSeconds": seconds,
                        // The reel's own narration is laid over the clip afterwards.
                        "generateAudio": req.audio_url.is_none(),
                    },
                }),
            )
            .await?;
        let operation = started["name"]
            .as_str()
            .ok_or_else(|| ProviderError::Unavailable("Veo did not return an operation".into()))?
            .to_string();
        let deadline = tokio::time::Instant::now() + self.max_wait;
        loop {
            let op = self
                .call(
                    "fetchPredictOperation",
                    &serde_json::json!({ "operationName": operation }),
                )
                .await?;
            if op["done"].as_bool() == Some(true) {
                if let Some(e) = op.get("error").filter(|e| !e.is_null()) {
                    return Err(ProviderError::Rejected(format!(
                        "Veo could not make the clip: {}",
                        short(e["message"].as_str().unwrap_or("no reason given"))
                    )));
                }
                let response = &op["response"];
                if let Some(n) = response["raiMediaFilteredCount"]
                    .as_i64()
                    .filter(|n| *n > 0)
                {
                    let why = response["raiMediaFilteredReasons"][0]
                        .as_str()
                        .unwrap_or("its safety filter");
                    return Err(ProviderError::Rejected(format!(
                        "Veo held back {n} clip(s): {}",
                        short(why)
                    )));
                }
                let video = &response["videos"][0];
                if let Some(b64) = video["bytesBase64Encoded"].as_str() {
                    return base64::engine::general_purpose::STANDARD
                        .decode(b64)
                        .map_err(|_| {
                            ProviderError::Unavailable(
                                "Veo sent a clip that could not be decoded".into(),
                            )
                        });
                }
                return Err(ProviderError::Rejected(match video["gcsUri"].as_str() {
                    Some(uri) => format!("Veo wrote the clip to {uri} instead of returning it; remove the storage location from the request"),
                    None => "Veo finished without a clip".into(),
                }));
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(ProviderError::Unavailable(
                    "Veo is still rendering after 10 minutes; the job will try again".into(),
                ));
            }
            tokio::time::sleep(self.poll_every).await;
        }
    }
}

#[async_trait]
impl VideoRenderer for VeoRenderer {
    fn name(&self) -> &'static str {
        "veo"
    }

    async fn render(&self, req: RenderRequest) -> Result<MediaResult, ProviderError> {
        let narration = match &req.audio_url {
            Some(url) => match self.http.get(url).send().await {
                Ok(r) if r.status().is_success() => r
                    .bytes()
                    .await
                    .ok()
                    .map(|b| b.to_vec())
                    .filter(|b| b.len() > 1024),
                _ => None,
            },
            None => None,
        };
        let words = req.script.split_whitespace().count() as i32;
        let mut target_ms = (words * 400).clamp(20_000, 60_000);
        if let Some(a) = &narration {
            if let Some(ms) = ffmpeg::duration_ms(a).await {
                target_ms = ms.clamp(5_000, 90_000);
            }
        }
        let seconds = Self::clip_seconds(target_ms);
        let clip = self.generate(&req, seconds).await?;
        match ffmpeg::fit_clip(&clip, target_ms, narration.as_deref()).await {
            Ok(mp4) => Ok(MediaResult::Ready {
                bytes: mp4,
                mime: "video/mp4".into(),
                duration_ms: target_ms,
                poster: None,
            }),
            Err(e) => {
                tracing::warn!(error = %e, "could not fit the Veo clip to the reel length; storing it as rendered");
                Ok(MediaResult::Ready {
                    bytes: clip,
                    mime: "video/mp4".into(),
                    duration_ms: seconds * 1000,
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

/// Motion-style reels go to `motion` (Veo); every other style, and cutting, to `main`.
pub struct StyleRouter {
    pub main: Arc<dyn VideoRenderer>,
    pub motion: Arc<dyn VideoRenderer>,
}

/// The reel kind the studio's "motion" style produces.
pub const MOTION_STYLE: &str = "motion";

#[async_trait]
impl VideoRenderer for StyleRouter {
    fn name(&self) -> &'static str {
        self.main.name()
    }

    async fn render(&self, req: RenderRequest) -> Result<MediaResult, ProviderError> {
        if req.style == MOTION_STYLE {
            self.motion.render(req).await
        } else {
            self.main.render(req).await
        }
    }

    async fn cut(&self, req: CutRequest) -> Result<MediaResult, ProviderError> {
        self.main.cut(req).await
    }
}
