//! Push notifications through Firebase Cloud Messaging (HTTP v1).
//!
//! One Firebase project serves the phone app on both platforms: Android directly, iPhone through
//! the APNs key uploaded to that project. The platform holds a service account for it
//! (`project_id`, `client_email`, `private_key`), signs a short-lived assertion with the key,
//! trades it for an access token at Google's token endpoint, and posts one message per device.

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const FCM_BASE_URL: &str = "https://fcm.googleapis.com";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";

#[derive(Debug, thiserror::Error)]
pub enum PushError {
    /// The settings cannot work (missing field, unreadable private key).
    #[error("{0}")]
    Config(String),
    /// Google refused the service account or the message for good.
    #[error("{0}")]
    Rejected(String),
    /// This device's token is no longer valid (app removed, token rotated): forget it.
    #[error("the device is no longer registered")]
    Unregistered,
    /// Worth trying again (connection problem, 429, 5xx).
    #[error("{0}")]
    Temporary(String),
}

/// What the person sees, and what the app receives when they tap it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushMessage {
    pub title: String,
    pub body: String,
    /// `daily_minute`, `reminder`, `nudge` or `review_request`.
    pub kind: String,
    /// Where a tap lands in the app, e.g. `/play`.
    pub route: String,
}

#[derive(Clone)]
pub struct Fcm {
    http: reqwest::Client,
    project_id: String,
    client_email: String,
    key: EncodingKey,
    base_url: String,
    token_url: String,
    scope: String,
}

#[derive(Serialize)]
struct Assertion<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: i64,
    exp: i64,
}

/// Access tokens by service account, kept for the process: Google issues them for an hour.
fn tokens() -> &'static Mutex<HashMap<String, (String, Instant)>> {
    static TOKENS: OnceLock<Mutex<HashMap<String, (String, Instant)>>> = OnceLock::new();
    TOKENS.get_or_init(Default::default)
}

fn short(text: &str) -> String {
    text.chars().take(300).collect()
}

/// A key pasted into an environment variable carries `\n` as two characters, and one pasted
/// into a form field loses its line breaks. Rebuild the PEM from whatever arrived.
fn normalise_pem(raw: &str) -> String {
    let text = raw.replace("\\n", "\n");
    let label = if text.contains("BEGIN RSA PRIVATE KEY") {
        "RSA PRIVATE KEY"
    } else {
        "PRIVATE KEY"
    };
    let body: String = text
        .replace(&format!("-----BEGIN {label}-----"), "")
        .replace(&format!("-----END {label}-----"), "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let lines: Vec<&str> = body
        .as_bytes()
        .chunks(64)
        .filter_map(|c| std::str::from_utf8(c).ok())
        .collect();
    format!(
        "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
        lines.join("\n")
    )
}

impl Fcm {
    pub fn from_config(
        http: reqwest::Client,
        config: &Map<String, Value>,
    ) -> Result<Fcm, PushError> {
        let get = |k: &str| {
            config
                .get(k)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        let need = |k: &str| get(k).ok_or_else(|| PushError::Config(format!("{k} is missing")));
        let pem = normalise_pem(&need("private_key")?);
        let key = EncodingKey::from_rsa_pem(pem.as_bytes()).map_err(|_| {
            PushError::Config(
                "private_key is not a valid key: paste the whole private_key value from the service account file, including the BEGIN and END lines".into(),
            )
        })?;
        Ok(Fcm {
            http,
            project_id: need("project_id")?,
            client_email: need("client_email")?,
            key,
            base_url: get("base_url")
                .map(|b| b.trim_end_matches('/').to_string())
                .unwrap_or_else(|| FCM_BASE_URL.to_string()),
            token_url: get("token_url").unwrap_or_else(|| TOKEN_URL.to_string()),
            scope: SCOPE.to_string(),
        })
    }

    /// The same service-account sign-in for another Google API (Veo on Google Cloud).
    pub fn with_scope(mut self, scope: &str) -> Fcm {
        self.scope = scope.to_string();
        self
    }

    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    fn cache_key(&self) -> String {
        format!("{}|{}|{}", self.token_url, self.client_email, self.scope)
    }

    pub async fn access_token(&self) -> Result<String, PushError> {
        if let Ok(map) = tokens().lock() {
            if let Some((token, until)) = map.get(&self.cache_key()) {
                if Instant::now() < *until {
                    return Ok(token.clone());
                }
            }
        }
        let now = chrono::Utc::now().timestamp();
        let assertion = jsonwebtoken::encode(
            &Header::new(Algorithm::RS256),
            &Assertion {
                iss: &self.client_email,
                scope: &self.scope,
                aud: &self.token_url,
                iat: now,
                exp: now + 3600,
            },
            &self.key,
        )
        .map_err(|e| PushError::Config(format!("could not sign with the private key: {e}")))?;
        let response = self
            .http
            .post(&self.token_url)
            .timeout(Duration::from_secs(15))
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await
            .map_err(|e| PushError::Temporary(format!("Google sign-in unreachable: {e}")))?;
        let status = response.status();
        let body: Value = response.json().await.unwrap_or(Value::Null);
        if status.is_server_error() || status.as_u16() == 429 {
            return Err(PushError::Temporary(format!(
                "Google sign-in answered {status}"
            )));
        }
        let Some(token) = body.get("access_token").and_then(|v| v.as_str()) else {
            let why = body
                .get("error_description")
                .or_else(|| body.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("no access token");
            return Err(PushError::Rejected(format!(
                "Google refused the service account ({status}): {}",
                short(why)
            )));
        };
        let life = body
            .get("expires_in")
            .and_then(|v| v.as_u64())
            .unwrap_or(3600);
        if let Ok(mut map) = tokens().lock() {
            map.insert(
                self.cache_key(),
                (
                    token.to_string(),
                    Instant::now() + Duration::from_secs(life.saturating_sub(300).max(60)),
                ),
            );
        }
        Ok(token.to_string())
    }

    /// Proves the service account works and may send for this project: a dry-run message to a
    /// token that cannot exist. Google answers "invalid token" only after it accepted the caller.
    pub async fn check(&self) -> Result<(), PushError> {
        let message = PushMessage {
            title: "Reelearn".into(),
            body: "check".into(),
            kind: "check".into(),
            route: "/".into(),
        };
        match self.post("reelearn-connection-check", &message, true).await {
            Ok(_) | Err(PushError::Unregistered) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Sends to one device; returns Google's message name for the delivery log.
    pub async fn send(
        &self,
        device_token: &str,
        message: &PushMessage,
    ) -> Result<String, PushError> {
        self.post(device_token, message, false).await
    }

    async fn post(
        &self,
        device_token: &str,
        message: &PushMessage,
        validate_only: bool,
    ) -> Result<String, PushError> {
        let access = self.access_token().await?;
        let body = json!({
            "validate_only": validate_only,
            "message": {
                "token": device_token,
                "notification": { "title": message.title, "body": message.body },
                "data": { "kind": message.kind, "route": message.route },
                "android": { "priority": "HIGH", "collapse_key": message.kind },
                "apns": {
                    "headers": { "apns-collapse-id": message.kind },
                    "payload": { "aps": { "sound": "default" } }
                }
            }
        });
        let response = self
            .http
            .post(format!(
                "{}/v1/projects/{}/messages:send",
                self.base_url, self.project_id
            ))
            .timeout(Duration::from_secs(15))
            .bearer_auth(access)
            .json(&body)
            .send()
            .await
            .map_err(|e| PushError::Temporary(format!("Firebase unreachable: {e}")))?;
        let status = response.status();
        let answer: Value = response.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(answer
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("sent")
                .to_string());
        }
        let error = answer.get("error").cloned().unwrap_or(Value::Null);
        let code = error
            .get("details")
            .and_then(|d| d.as_array())
            .and_then(|d| {
                d.iter()
                    .find_map(|x| x.get("errorCode").and_then(|c| c.as_str()))
            })
            .or_else(|| error.get("status").and_then(|v| v.as_str()))
            .unwrap_or("");
        let text = error.get("message").and_then(|v| v.as_str()).unwrap_or("");
        match (status.as_u16(), code) {
            (_, "UNREGISTERED") | (404, _) => Err(PushError::Unregistered),
            // A malformed token is as dead as an unregistered one.
            (400, "INVALID_ARGUMENT") if text.to_ascii_lowercase().contains("token") => {
                Err(PushError::Unregistered)
            }
            (401, _) => {
                if let Ok(mut map) = tokens().lock() {
                    map.remove(&self.cache_key());
                }
                Err(PushError::Temporary(
                    "Firebase did not accept the access token".into(),
                ))
            }
            (403, "SENDER_ID_MISMATCH") => Err(PushError::Unregistered),
            (403, _) => Err(PushError::Rejected(format!(
                "Firebase refused this service account for project {}: {}",
                self.project_id,
                short(text)
            ))),
            (429, _) | (500..=599, _) => {
                Err(PushError::Temporary(format!("Firebase answered {status}")))
            }
            _ => Err(PushError::Rejected(format!(
                "Firebase answered {status}: {}",
                short(text)
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_needs_every_field_and_a_real_key() {
        let http = reqwest::Client::new();
        let cfg = |v: Value| v.as_object().cloned().unwrap();
        let missing = Fcm::from_config(http.clone(), &cfg(json!({ "project_id": "p" })));
        assert!(matches!(missing, Err(PushError::Config(m)) if m.contains("private_key")));
        let bad = Fcm::from_config(
            http,
            &cfg(json!({ "project_id": "p", "client_email": "a@b", "private_key": "nope" })),
        );
        assert!(matches!(bad, Err(PushError::Config(m)) if m.contains("BEGIN")));
    }

    /// Talks to Google itself with a made-up service account, so it is not part of the normal
    /// run: `cargo test -p reelearn-api --lib push::tests::google -- --ignored`. It shows the
    /// sign-in request has the shape Google expects and that a refusal comes back as words.
    #[tokio::test]
    #[ignore = "calls the real Google sign-in"]
    async fn google_refuses_an_unknown_service_account_with_a_reason() {
        let key = include_str!("../../../worker/tests/fixtures/test_only_push_key.pem");
        let cfg = json!({
            "project_id": "push-live-check-000",
            "client_email": "live-check@push-live-check-000.iam.gserviceaccount.com",
            "private_key": key,
        });
        let fcm = Fcm::from_config(reqwest::Client::new(), cfg.as_object().unwrap()).unwrap();
        let err = fcm
            .check()
            .await
            .expect_err("a made-up account cannot sign in");
        println!("google answered: {err}");
        assert!(!matches!(err, PushError::Unregistered));
        assert!(!err.to_string().is_empty());
    }
}
