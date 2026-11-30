//! Outbound e-mail over SMTP: sign-in codes for people who sign in by e-mail, and review
//! requests and invites for people without a WhatsApp number.
//!
//! Settings (a company's own in Settings → Integrations, or the platform's): `host`, `port`,
//! `username`, `password`, `from`, `from_name` and `security` (`starttls` on 587 by default,
//! `tls` on 465, `none` for a relay inside a private network).

use lettre::message::{header::ContentType, Mailbox};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde_json::{Map, Value};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum EmailError {
    /// The settings cannot work (bad address, unknown security mode).
    #[error("{0}")]
    Config(String),
    /// The server refused the message for good (rejected recipient, failed sign-in).
    #[error("{0}")]
    Rejected(String),
    /// Worth trying again (connection problem, temporary server answer).
    #[error("{0}")]
    Unavailable(String),
}

#[derive(Debug, Clone)]
pub struct Smtp {
    host: String,
    port: u16,
    username: Option<String>,
    password: Option<String>,
    from: Mailbox,
    security: Security,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Security {
    StartTls,
    Tls,
    None,
}

fn text(config: &Map<String, Value>, key: &str) -> Option<String> {
    match config.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

impl Smtp {
    pub fn from_config(config: &Map<String, Value>) -> Result<Smtp, EmailError> {
        let host =
            text(config, "host").ok_or_else(|| EmailError::Config("host is missing".into()))?;
        let security = match text(config, "security")
            .unwrap_or_else(|| "starttls".into())
            .to_ascii_lowercase()
            .as_str()
        {
            "starttls" => Security::StartTls,
            "tls" | "ssl" => Security::Tls,
            "none" => Security::None,
            other => {
                return Err(EmailError::Config(format!(
                    "security must be starttls, tls or none, not {other}"
                )))
            }
        };
        let port = match text(config, "port") {
            Some(p) => p
                .parse::<u16>()
                .map_err(|_| EmailError::Config(format!("port {p} is not a number")))?,
            None => match security {
                Security::StartTls => 587,
                Security::Tls => 465,
                Security::None => 25,
            },
        };
        let address = text(config, "from")
            .ok_or_else(|| EmailError::Config("from address is missing".into()))?
            .parse()
            .map_err(|e| EmailError::Config(format!("from address is not valid: {e}")))?;
        Ok(Smtp {
            host,
            port,
            username: text(config, "username"),
            password: text(config, "password"),
            from: Mailbox::new(text(config, "from_name"), address),
            security,
        })
    }

    fn transport(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>, EmailError> {
        let builder = match self.security {
            Security::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&self.host),
            Security::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&self.host),
            Security::None => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
                &self.host,
            )),
        }
        .map_err(|e| EmailError::Config(format!("cannot use SMTP host {}: {e}", self.host)))?;
        let mut builder = builder
            .port(self.port)
            .timeout(Some(Duration::from_secs(20)));
        if let (Some(u), Some(p)) = (&self.username, &self.password) {
            builder = builder.credentials(Credentials::new(u.clone(), p.clone()));
        }
        Ok(builder.build())
    }

    /// Connect and sign in without sending anything: the connection test.
    pub async fn check(&self) -> Result<(), EmailError> {
        match self.transport()?.test_connection().await {
            Ok(true) => Ok(()),
            Ok(false) => Err(EmailError::Unavailable(
                "the mail server did not accept the connection".into(),
            )),
            Err(e) => Err(classify(&e)),
        }
    }

    /// Send a plain-text message; returns the server's answer for the delivery log.
    pub async fn send(&self, to: &str, subject: &str, body: &str) -> Result<String, EmailError> {
        let to: Mailbox = to
            .parse()
            .map_err(|e| EmailError::Rejected(format!("recipient {to} is not valid: {e}")))?;
        let message = Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(body.to_string())
            .map_err(|e| EmailError::Rejected(format!("message could not be built: {e}")))?;
        let response = self
            .transport()?
            .send(message)
            .await
            .map_err(|e| classify(&e))?;
        Ok(response.message().collect::<Vec<_>>().join(" "))
    }
}

fn classify(e: &lettre::transport::smtp::Error) -> EmailError {
    if e.is_permanent() {
        EmailError::Rejected(format!("mail server refused: {e}"))
    } else {
        EmailError::Unavailable(format!("mail server unavailable: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn defaults_follow_the_security_mode() {
        let s = Smtp::from_config(&obj(
            serde_json::json!({ "host": "smtp.example.com", "from": "learn@example.com" }),
        ))
        .unwrap();
        assert_eq!((s.port, s.security), (587, Security::StartTls));
        let s = Smtp::from_config(&obj(serde_json::json!({
            "host": "smtp.example.com", "from": "learn@example.com", "security": "tls", "from_name": "Reelearn"
        })))
        .unwrap();
        assert_eq!(s.port, 465);
        assert_eq!(s.from.name.as_deref(), Some("Reelearn"));
        let s = Smtp::from_config(&obj(serde_json::json!({
            "host": "relay.internal", "from": "learn@example.com", "security": "none", "port": "2525"
        })))
        .unwrap();
        assert_eq!((s.port, s.security), (2525, Security::None));
    }

    #[test]
    fn bad_settings_are_named() {
        let e = Smtp::from_config(&obj(serde_json::json!({ "from": "a@b.co" }))).unwrap_err();
        assert!(e.to_string().contains("host"));
        let e = Smtp::from_config(&obj(
            serde_json::json!({ "host": "h", "from": "not an address" }),
        ))
        .unwrap_err();
        assert!(e.to_string().contains("from address"));
        let e = Smtp::from_config(&obj(
            serde_json::json!({ "host": "h", "from": "a@b.co", "security": "maybe" }),
        ))
        .unwrap_err();
        assert!(e.to_string().contains("security"));
    }
}
