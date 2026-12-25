//! HTTP adapters for production providers.
//!
//! - `ClaudeWriter`: the Anthropic Messages API for extraction, scripts, questions,
//!   translation and moment finding. Documents and images are passed as content blocks.
//! - `HttpRenderer`, `HttpVoice`, `HttpTranscriber`: the `custom` vendor option, for a
//!   company's own bridge service in front of a vendor Reelearn has no adapter for (the built-in
//!   adapters are in `vendors.rs`). The bridge must
//!   accept `POST {base}/jobs` with a JSON body and answer `{ "id": "<ref>" }`, then
//!   call back `POST /v1/webhooks/providers/{provider}` with
//!   `{ "ref": "<ref>", "status": "done" | "failed", "url": "...", "duration_ms": N, "error": "..." }`.
//!   Each vendor's exact field names are mapped in one place here, so swapping a
//!   vendor is a change to this file only.
//! - `MetaWhatsApp`: the WhatsApp Business Cloud API (Graph API).

use super::*;

fn transient(status: reqwest::StatusCode) -> bool {
    status.is_server_error() || status.as_u16() == 429
}

async fn post_json(
    http: &reqwest::Client,
    url: &str,
    headers: &[(&str, String)],
    body: &serde_json::Value,
) -> Result<serde_json::Value, ProviderError> {
    let mut req = http.post(url).json(body);
    for (k, v) in headers {
        req = req.header(*k, v);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| ProviderError::Unavailable(e.to_string()))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if transient(status) {
        return Err(ProviderError::Unavailable(format!(
            "{status}: {}",
            text.chars().take(300).collect::<String>()
        )));
    }
    if !status.is_success() {
        return Err(ProviderError::Rejected(format!(
            "{status}: {}",
            text.chars().take(300).collect::<String>()
        )));
    }
    serde_json::from_str(&text)
        .map_err(|e| ProviderError::Rejected(format!("invalid JSON from provider: {e}")))
}

// ------------------------------------------------------------------ Claude

pub struct ClaudeWriter {
    http: reqwest::Client,
    api_key: String,
    model: String,
    meter: Meter,
}

impl ClaudeWriter {
    pub fn new(http: reqwest::Client, api_key: String, model: String) -> ClaudeWriter {
        ClaudeWriter {
            http,
            api_key,
            model,
            meter: Meter::default(),
        }
    }

    pub fn with_meter(mut self, meter: Meter) -> ClaudeWriter {
        self.meter = meter;
        self
    }

    async fn ask(
        &self,
        system: &str,
        content: serde_json::Value,
        max_tokens: u32,
    ) -> Result<serde_json::Value, ProviderError> {
        let body = serde_json::json!({
            "model": self.model,
            "max_tokens": max_tokens,
            "system": system,
            "messages": [{ "role": "user", "content": content }]
        });
        let headers = [
            ("x-api-key", self.api_key.clone()),
            ("anthropic-version", "2023-06-01".to_string()),
        ];
        let resp = post_json(
            &self.http,
            "https://api.anthropic.com/v1/messages",
            &headers,
            &body,
        )
        .await?;
        self.meter
            .record_tokens("ai_claude", "write", &self.model, &resp["usage"]);
        let text = resp["content"]
            .as_array()
            .and_then(|blocks| blocks.iter().find_map(|b| b["text"].as_str()))
            .unwrap_or("")
            .to_string();
        parse_json_block(&text)
            .ok_or_else(|| ProviderError::Rejected("model did not return JSON".into()))
    }
}

/// Accepts a bare JSON object or one wrapped in a ```json fence.
fn parse_json_block(text: &str) -> Option<serde_json::Value> {
    let trimmed = text.trim();
    if let Ok(v) = serde_json::from_str(trimmed) {
        return Some(v);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    serde_json::from_str(&trimmed[start..=end]).ok()
}

const WRITER_SYSTEM: &str = "You write one-minute vertical learning reels for frontline employees in Saudi Arabia. Plain language, one idea per reel, no slogans. Never use the words scroll, feed, binge or addictive. Answer with JSON only.";

#[async_trait]
impl ScriptWriter for ClaudeWriter {
    fn name(&self) -> &'static str {
        "claude"
    }

    async fn extract(&self, input: ExtractInput) -> Result<Extraction, ProviderError> {
        let mut content = Vec::new();
        match (input.media_url.as_deref(), input.mime.as_deref()) {
            (Some(url), Some("application/pdf")) => content.push(
                serde_json::json!({ "type": "document", "source": { "type": "url", "url": url } }),
            ),
            (Some(url), Some(mime)) if mime.starts_with("image/") => content.push(
                serde_json::json!({ "type": "image", "source": { "type": "url", "url": url } }),
            ),
            (Some(_), Some(mime)) => {
                return Err(ProviderError::Rejected(format!(
                    "{mime} is not supported for extraction; export it as PDF"
                )))
            }
            _ => {}
        }
        let mut prompt = format!("Title: {}\n", input.title);
        if let Some(u) = &input.url {
            prompt.push_str(&format!("Fetch and read this page: {u}\n"));
        }
        if let Some(p) = &input.prompt {
            prompt.push_str(&format!("Topic brief: {p}\n"));
        }
        prompt.push_str("Return {\"text\": full extracted text (max 6000 words), \"language\": ISO code, \"key_ideas\": [8 short sentences], \"suggested_reels\": [{\"title\", \"hook\"} x 6]}");
        content.push(serde_json::json!({ "type": "text", "text": prompt }));
        let v = self
            .ask(WRITER_SYSTEM, serde_json::Value::Array(content), 8000)
            .await?;
        serde_json::from_value(v)
            .map_err(|e| ProviderError::Rejected(format!("extraction shape: {e}")))
    }

    async fn write_reels(&self, input: ScriptInput) -> Result<Vec<ReelScript>, ProviderError> {
        let prompt = format!(
            "Topic: {}\nLanguage: {}\nPresenter name: {}\nSource title: {}\nBrief: {}\nKey ideas:\n{}\n\nSource text:\n{}\n\nWrite {} reels. Return {{\"reels\": [{{\"title\", \"script\" (45-60 seconds spoken, first person, concrete), \"caption_line\" (<= 70 chars), \"source_citation\", \"tags\" (2-5 short lowercase subject tags), \"difficulty\" (1 easy to 5 hard)}}]}}{}",
            input.topic_name,
            input.language,
            input.presenter_name,
            input.source_title,
            input.brief.clone().unwrap_or_default(),
            input.key_ideas.join("\n"),
            input.source_text.chars().take(24_000).collect::<String>(),
            input.reel_count,
            if input.decision { DECISION_SCENE_RULES } else { "" }
        );
        let v = self
            .ask(
                WRITER_SYSTEM,
                serde_json::json!([{ "type": "text", "text": prompt }]),
                6000,
            )
            .await?;
        let reels: Vec<ReelScript> = serde_json::from_value(v["reels"].clone())
            .map_err(|e| ProviderError::Rejected(format!("script shape: {e}")))?;
        if reels.is_empty() {
            return Err(ProviderError::Rejected("no reels returned".into()));
        }
        Ok(reels)
    }

    async fn write_question(
        &self,
        script: &str,
        language: &str,
    ) -> Result<QuestionDraft, ProviderError> {
        let prompt = format!("Language: {language}\nScript:\n{script}\n\nWrite ONE recall question with 3 options that tests the behaviour, not trivia. Return {{\"prompt\", \"options\": [{{\"key\": \"A\", \"text\"}}, ...], \"correct_key\", \"explanation\" (one sentence, warm, no judgement)}}");
        let v = self
            .ask(
                WRITER_SYSTEM,
                serde_json::json!([{ "type": "text", "text": prompt }]),
                1200,
            )
            .await?;
        question_from_json(&v)
    }

    async fn write_decision(
        &self,
        script: &str,
        language: &str,
        source: &str,
    ) -> Result<QuestionDraft, ProviderError> {
        let prompt = format!(
            "{}\nReturn {{\"prompt\", \"options\": [{{\"key\": \"A\", \"text\", \"consequence\", \"grade\", \"traits\": []}}, ...], \"correct_key\", \"explanation\", \"outcome_script\"}}",
            decision_prompt(script, language, source)
        );
        let v = self
            .ask(
                WRITER_SYSTEM,
                serde_json::json!([{ "type": "text", "text": prompt }]),
                2500,
            )
            .await?;
        decision_from_json(&v)
    }

    async fn translate(
        &self,
        script: &str,
        question: Option<&QuestionDraft>,
        from: &str,
        to: &str,
    ) -> Result<(String, Option<QuestionDraft>), ProviderError> {
        let q = question.map(|q| serde_json::json!({ "prompt": q.prompt, "options": q.options_json(), "correct_key": q.correct_key, "explanation": q.explanation }));
        let prompt = format!("Translate from {from} to {to} for frontline staff; keep it spoken and simple; keep option keys, and translate each option's consequence when it has one.\nScript:\n{script}\nQuestion: {}\nReturn {{\"script\", \"question\": same shape or null}}", q.unwrap_or(serde_json::Value::Null));
        let v = self
            .ask(
                WRITER_SYSTEM,
                serde_json::json!([{ "type": "text", "text": prompt }]),
                3000,
            )
            .await?;
        let script_t = v["script"]
            .as_str()
            .ok_or_else(|| ProviderError::Rejected("translation missing script".into()))?
            .to_string();
        let q_t = if v["question"].is_object() {
            Some(question_from_json(&v["question"])?)
        } else {
            None
        };
        Ok((script_t, q_t))
    }

    async fn find_moments(
        &self,
        transcript: &[TranscriptSegment],
    ) -> Result<Vec<MomentDraft>, ProviderError> {
        let lines: Vec<String> = transcript
            .iter()
            .map(|s| {
                format!(
                    "[{}-{}] {}: {}",
                    s.start_ms,
                    s.end_ms,
                    s.speaker.clone().unwrap_or_default(),
                    s.text
                )
            })
            .collect();
        let prompt = format!("Transcript with millisecond ranges:\n{}\n\nFind up to 8 self-contained teachable moments of 20-60 seconds. Return {{\"moments\": [{{\"start_ms\", \"end_ms\", \"title\", \"excerpt\", \"speaker\", \"score\" 0-1}}]}}", lines.join("\n"));
        let v = self
            .ask(
                WRITER_SYSTEM,
                serde_json::json!([{ "type": "text", "text": prompt }]),
                4000,
            )
            .await?;
        serde_json::from_value(v["moments"].clone())
            .map_err(|e| ProviderError::Rejected(format!("moments shape: {e}")))
    }
}

fn question_from_json(v: &serde_json::Value) -> Result<QuestionDraft, ProviderError> {
    let options = v["options"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|o| {
                    Some((
                        o["key"].as_str()?.to_string(),
                        o["text"].as_str()?.to_string(),
                    ))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    // A translated decision keeps a consequence per option; grades and traits come from the master.
    let consequences: Vec<String> = v["options"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|o| o["key"].is_string() && o["text"].is_string())
                .filter_map(|o| o["consequence"].as_str())
                .filter(|c| !c.trim().is_empty())
                .map(|c| c.trim().to_string())
                .collect()
        })
        .unwrap_or_default();
    let extras = if consequences.len() == options.len() {
        consequences
            .into_iter()
            .map(|consequence| OptionExtra {
                consequence,
                grade: "poor".into(),
                traits: Vec::new(),
            })
            .collect()
    } else {
        Vec::new()
    };
    let draft = QuestionDraft {
        prompt: v["prompt"].as_str().unwrap_or_default().to_string(),
        options,
        correct_key: v["correct_key"].as_str().unwrap_or_default().to_string(),
        explanation: v["explanation"].as_str().unwrap_or_default().to_string(),
        extras,
        outcome_script: None,
    };
    if draft.prompt.is_empty()
        || draft.options.len() < 2
        || !draft.options.iter().any(|(k, _)| *k == draft.correct_key)
    {
        return Err(ProviderError::Rejected("question is incomplete".into()));
    }
    Ok(draft)
}

// ------------------------------------------------------------------ async media vendors

pub struct HttpRenderer {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    provider: String,
}

impl HttpRenderer {
    pub fn new(
        http: reqwest::Client,
        base_url: String,
        api_key: String,
        provider: String,
    ) -> HttpRenderer {
        HttpRenderer {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            provider,
        }
    }
}

async fn submit_job(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    body: serde_json::Value,
) -> Result<MediaResult, ProviderError> {
    let v = post_json(
        http,
        &format!("{base_url}/jobs"),
        &[("authorization", format!("Bearer {api_key}"))],
        &body,
    )
    .await?;
    let id = v["id"]
        .as_str()
        .or_else(|| v["job_id"].as_str())
        .ok_or_else(|| ProviderError::Rejected("provider returned no job id".into()))?;
    Ok(MediaResult::Pending {
        provider_ref: id.to_string(),
    })
}

#[async_trait]
impl VideoRenderer for HttpRenderer {
    fn name(&self) -> &'static str {
        "http-video"
    }
    async fn render(&self, req: RenderRequest) -> Result<MediaResult, ProviderError> {
        submit_job(
            &self.http,
            &self.base_url,
            &self.api_key,
            serde_json::json!({
                "provider": self.provider, "kind": "render", "reel_id": req.reel_id, "style": req.style, "script": req.script,
                "caption": req.caption_line, "language": req.language, "presenter": req.presenter, "audio_url": req.audio_url,
                "aspect": "9:16", "max_seconds": 60
            }),
        )
        .await
    }
    async fn cut(&self, req: CutRequest) -> Result<MediaResult, ProviderError> {
        submit_job(&self.http, &self.base_url, &self.api_key, serde_json::json!({ "provider": self.provider, "kind": "cut", "reel_id": req.reel_id, "source_url": req.source_url, "start_ms": req.start_ms, "end_ms": req.end_ms, "aspect": "9:16" })).await
    }
}

pub struct HttpVoice {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl HttpVoice {
    pub fn new(http: reqwest::Client, base_url: String, api_key: String) -> HttpVoice {
        HttpVoice {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
        }
    }
}

#[async_trait]
impl VoiceSynth for HttpVoice {
    fn name(&self) -> &'static str {
        "http-voice"
    }
    async fn synthesize(
        &self,
        text: &str,
        language: &str,
        voice_id: Option<&str>,
    ) -> Result<MediaResult, ProviderError> {
        submit_job(&self.http, &self.base_url, &self.api_key, serde_json::json!({ "kind": "tts", "text": text, "language": language, "voice_id": voice_id })).await
    }
}

pub struct HttpTranscriber {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
}

impl HttpTranscriber {
    pub fn new(http: reqwest::Client, base_url: String, api_key: String) -> HttpTranscriber {
        HttpTranscriber {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
        }
    }
}

#[async_trait]
impl Transcriber for HttpTranscriber {
    fn name(&self) -> &'static str {
        "http-asr"
    }
    async fn transcribe(
        &self,
        media_url: &str,
        language_hint: Option<&str>,
    ) -> Result<TranscriptResult, ProviderError> {
        match submit_job(&self.http, &self.base_url, &self.api_key, serde_json::json!({ "kind": "transcribe", "url": media_url, "language": language_hint, "diarize": true })).await? {
            MediaResult::Pending { provider_ref } => Ok(TranscriptResult::Pending { provider_ref }),
            MediaResult::Ready { .. } => Err(ProviderError::Rejected("transcriber answered synchronously with media".into())),
        }
    }
}

/// Parses the segments a transcription callback carries: `[{start_ms, end_ms, text, speaker}]`.
pub fn segments_from_callback(v: &serde_json::Value) -> Vec<TranscriptSegment> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    Some(TranscriptSegment {
                        start_ms: s["start_ms"].as_i64()? as i32,
                        end_ms: s["end_ms"].as_i64()? as i32,
                        text: s["text"].as_str()?.to_string(),
                        speaker: s["speaker"].as_str().map(|x| x.to_string()),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

// ------------------------------------------------------------------ WhatsApp Cloud API

pub const WHATSAPP_BASE_URL: &str = "https://graph.facebook.com/v21.0";

pub struct MetaWhatsApp {
    http: reqwest::Client,
    base_url: String,
    phone_number_id: String,
    token: String,
    /// Approved template names per purpose (`otp`, `invite`, `reminder`, `review`).
    templates: std::collections::HashMap<&'static str, Vec<String>>,
    /// Language the templates were approved in; the recipient's language when unset.
    template_language: Option<String>,
}

const NOTICE_PURPOSES: [&str; 4] = ["otp", "invite", "reminder", "review"];

impl MetaWhatsApp {
    pub fn new(http: reqwest::Client, phone_number_id: String, token: String) -> MetaWhatsApp {
        MetaWhatsApp {
            http,
            base_url: WHATSAPP_BASE_URL.to_string(),
            phone_number_id,
            token,
            templates: Default::default(),
            template_language: None,
        }
    }

    pub fn with_base_url(mut self, base_url: String) -> MetaWhatsApp {
        self.base_url = base_url.trim_end_matches('/').to_string();
        self
    }

    /// Reads `template_otp`, `template_invite`, `template_reminder`, `template_review` and
    /// `template_language` from the WhatsApp settings. A comma-separated list rotates.
    pub fn with_templates(mut self, config: &serde_json::Map<String, serde_json::Value>) -> Self {
        let text = |key: &str| {
            config
                .get(key)
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        for purpose in NOTICE_PURPOSES {
            let names: Vec<String> = text(&format!("template_{purpose}"))
                .unwrap_or_default()
                .split(',')
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .collect();
            if !names.is_empty() {
                self.templates.insert(purpose, names);
            }
        }
        self.template_language = text("template_language");
        self
    }

    async fn send(&self, body: serde_json::Value) -> Result<String, ProviderError> {
        let url = format!("{}/{}/messages", self.base_url, self.phone_number_id);
        let v = post_json(
            &self.http,
            &url,
            &[("authorization", format!("Bearer {}", self.token))],
            &body,
        )
        .await?;
        v["messages"][0]["id"]
            .as_str()
            .map(|s| s.to_string())
            .ok_or_else(|| ProviderError::Rejected("no message id in WhatsApp response".into()))
    }
}

/// The Cloud API body for a template message. A sign-in code also fills the template's
/// copy-code button, as WhatsApp's authentication templates require.
pub fn template_message(
    to_e164: &str,
    name: &str,
    language: &str,
    notice: &Notice,
) -> serde_json::Value {
    let params: Vec<serde_json::Value> = notice
        .params
        .iter()
        .map(|p| serde_json::json!({ "type": "text", "text": p }))
        .collect();
    let mut components = Vec::new();
    if !params.is_empty() {
        components.push(serde_json::json!({ "type": "body", "parameters": params }));
    }
    if notice.purpose == "otp" {
        if let Some(code) = notice.params.first() {
            components.push(serde_json::json!({
                "type": "button", "sub_type": "url", "index": "0",
                "parameters": [{ "type": "text", "text": code }]
            }));
        }
    }
    serde_json::json!({
        "messaging_product": "whatsapp",
        "to": to_e164.trim_start_matches('+'),
        "type": "template",
        "template": { "name": name, "language": { "code": language }, "components": components }
    })
}

#[async_trait]
impl WhatsAppSender for MetaWhatsApp {
    fn name(&self) -> &'static str {
        "whatsapp-cloud"
    }
    async fn send_text(&self, to_e164: &str, body: &str) -> Result<String, ProviderError> {
        self.send(serde_json::json!({ "messaging_product": "whatsapp", "to": to_e164.trim_start_matches('+'), "type": "text", "text": { "body": body } })).await
    }
    async fn send_video(
        &self,
        to_e164: &str,
        caption: &str,
        video_url: &str,
    ) -> Result<String, ProviderError> {
        self.send(serde_json::json!({ "messaging_product": "whatsapp", "to": to_e164.trim_start_matches('+'), "type": "video", "video": { "link": video_url, "caption": caption } })).await
    }
    fn has_template(&self, purpose: &str) -> bool {
        self.templates.contains_key(purpose)
    }
    async fn send_notice(
        &self,
        to_e164: &str,
        notice: &Notice,
        body: &str,
    ) -> Result<String, ProviderError> {
        match self.templates.get(notice.purpose) {
            Some(names) => {
                let name = &names[notice.variant % names.len()];
                let language = self
                    .template_language
                    .clone()
                    .unwrap_or_else(|| notice.language.clone());
                self.send(template_message(to_e164, name, &language, notice))
                    .await
            }
            None => self.send_text(to_e164, body).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_block_is_found_inside_a_fence() {
        let v = parse_json_block("Sure:\n```json\n{\"a\": 1}\n```").expect("json");
        assert_eq!(v["a"], 1);
    }

    #[test]
    fn otp_template_fills_the_body_and_the_copy_code_button() {
        let notice = Notice {
            purpose: "otp",
            language: "ar".into(),
            params: vec!["482913".into()],
            variant: 0,
        };
        let m = template_message("+966500000001", "signin_code", "ar", &notice);
        assert_eq!(m["to"], "966500000001");
        assert_eq!(m["template"]["name"], "signin_code");
        assert_eq!(m["template"]["language"]["code"], "ar");
        let c = m["template"]["components"].as_array().expect("components");
        assert_eq!(c[0]["parameters"][0]["text"], "482913");
        assert_eq!(c[1]["sub_type"], "url");
        let invite = Notice {
            purpose: "invite",
            language: "en".into(),
            params: vec!["Sara".into(), "Al Wadi".into()],
            variant: 0,
        };
        let m = template_message("+966500000001", "welcome", "en", &invite);
        assert_eq!(m["template"]["components"].as_array().expect("c").len(), 1);
    }

    #[test]
    fn question_needs_a_valid_correct_key() {
        let bad = serde_json::json!({ "prompt": "Q?", "options": [{ "key": "A", "text": "x" }, { "key": "B", "text": "y" }], "correct_key": "Z" });
        assert!(question_from_json(&bad).is_err());
        let good = serde_json::json!({ "prompt": "Q?", "options": [{ "key": "A", "text": "x" }, { "key": "B", "text": "y" }], "correct_key": "B", "explanation": "because" });
        assert_eq!(question_from_json(&good).expect("ok").correct_key, "B");
    }
}
