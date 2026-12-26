//! Sign-in with Microsoft Entra ID (OpenID Connect, authorization code with PKCE).
//!
//! 1. `POST /auth/sso/start` gives the client Microsoft's sign-in address. The state, the nonce
//!    and the PKCE verifier stay on the server, in Redis, for ten minutes.
//! 2. Microsoft sends the person back to `GET /auth/sso/callback`. The code is exchanged with
//!    the company's client secret, the ID token's signature, audience, issuer, tenant and nonce
//!    are checked, and the person is found by their work e-mail on the company's list.
//! 3. The client is sent back to where it started with a one-time ticket (two minutes), which
//!    `POST /auth/sso/exchange` turns into a session.
//!
//! The session never travels in a URL; only the short-lived ticket does.

use crate::crypto::random_token;
use crate::error::ApiError;
use crate::services::microsoft::Graph;
use crate::state::AppState;
use base64::Engine;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use uuid::Uuid;

const STATE_TTL: Duration = Duration::from_secs(10 * 60);
const TICKET_TTL: Duration = Duration::from_secs(2 * 60);
const KEYS_TTL: Duration = Duration::from_secs(60 * 60);

/// What is remembered between sending someone to Microsoft and their return.
#[derive(Serialize, Deserialize)]
pub struct Pending {
    pub tenant_id: Uuid,
    pub nonce: String,
    pub verifier: String,
    pub return_to: String,
}

/// A finished sign-in waiting for the client to collect it.
#[derive(Serialize, Deserialize)]
pub struct Ticket {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
}

fn state_key(state: &str) -> String {
    format!("sso:state:{state}")
}

fn ticket_key(ticket: &str) -> String {
    format!(
        "sso:ticket:{}",
        crate::crypto::sha256_hex(ticket.as_bytes())
    )
}

/// Where Microsoft must send people back: registered as the app's redirect URI.
pub fn redirect_uri(state: &AppState) -> String {
    format!(
        "{}/v1/auth/sso/callback",
        state.config.public_base_url.trim_end_matches('/')
    )
}

/// The client may only be sent back to the phone app or to a console this server trusts.
pub fn return_allowed(state: &AppState, return_to: &str) -> bool {
    if return_to.starts_with("reelearn://") {
        return true;
    }
    let Ok(url) = url::Url::parse(return_to) else {
        return false;
    };
    if !matches!(url.scheme(), "https" | "http") {
        return false;
    }
    let origin = url.origin().ascii_serialization();
    if state
        .config
        .cors_origins
        .iter()
        .any(|o| o.trim_end_matches('/') == origin)
    {
        return true;
    }
    state.is_development() && matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
}

fn pct(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// `return_to` with one more query parameter.
pub fn with_param(return_to: &str, key: &str, value: &str) -> String {
    let sep = if return_to.contains('?') { '&' } else { '?' };
    format!("{return_to}{sep}{key}={}", pct(value))
}

/// Remember the attempt and build Microsoft's sign-in address for it.
pub async fn start(
    state: &AppState,
    graph: &Graph,
    tenant_id: Uuid,
    return_to: &str,
    login_hint: Option<&str>,
) -> Result<String, ApiError> {
    if !state.cache.is_connected() {
        return Err(ApiError::ServiceUnavailable(
            "sign-in with Microsoft is not available right now; use a one-time code".into(),
        ));
    }
    let sso_state = random_token();
    let pending = Pending {
        tenant_id,
        nonce: random_token(),
        verifier: format!("{}{}", random_token(), random_token()),
        return_to: return_to.to_string(),
    };
    state
        .cache
        .set_json(&state_key(&sso_state), &pending, STATE_TTL)
        .await;
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(pending.verifier.as_bytes()));
    let mut url = format!(
        "{}/{}/oauth2/v2.0/authorize?client_id={}&response_type=code&redirect_uri={}&response_mode=query&scope={}&state={}&nonce={}&code_challenge={}&code_challenge_method=S256",
        graph.login_base(),
        graph.tenant_id,
        pct(&graph.client_id),
        pct(&redirect_uri(state)),
        pct("openid profile email"),
        pct(&sso_state),
        pct(&pending.nonce),
        challenge,
    );
    if let Some(hint) = login_hint.map(str::trim).filter(|h| !h.is_empty()) {
        url.push_str(&format!("&login_hint={}", pct(hint)));
    }
    Ok(url)
}

/// The attempt a returning `state` belongs to. It can be used once.
pub async fn take_pending(state: &AppState, sso_state: &str) -> Option<Pending> {
    let key = state_key(sso_state);
    let pending = state.cache.get_json::<Pending>(&key).await?;
    state.cache.del(&key).await;
    Some(pending)
}

type KeySet = (Instant, Vec<Value>);

fn key_sets() -> &'static Mutex<HashMap<String, KeySet>> {
    static KEYS: OnceLock<Mutex<HashMap<String, KeySet>>> = OnceLock::new();
    KEYS.get_or_init(Default::default)
}

/// Microsoft's current signing keys for the company's directory.
async fn signing_keys(graph: &Graph, refresh: bool) -> Result<Vec<Value>, String> {
    let url = format!(
        "{}/{}/discovery/v2.0/keys",
        graph.login_base(),
        graph.tenant_id
    );
    if !refresh {
        if let Some((at, keys)) = key_sets().lock().ok().and_then(|m| m.get(&url).cloned()) {
            if at.elapsed() < KEYS_TTL {
                return Ok(keys);
            }
        }
    }
    let body: Value = graph
        .http()
        .get(&url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("Microsoft's signing keys could not be fetched: {e}"))?
        .json()
        .await
        .map_err(|e| format!("Microsoft's signing keys could not be read: {e}"))?;
    let keys = body["keys"].as_array().cloned().unwrap_or_default();
    if keys.is_empty() {
        return Err("Microsoft returned no signing keys".into());
    }
    if let Ok(mut m) = key_sets().lock() {
        m.insert(url, (Instant::now(), keys.clone()));
    }
    Ok(keys)
}

#[derive(Debug, Deserialize)]
struct IdClaims {
    tid: Option<String>,
    nonce: Option<String>,
    email: Option<String>,
    preferred_username: Option<String>,
}

fn looks_like_guid(s: &str) -> bool {
    Uuid::parse_str(s).is_ok()
}

/// Check the ID token Microsoft issued and return the person's work e-mail, lower-cased.
pub async fn verify_id_token(graph: &Graph, id_token: &str, nonce: &str) -> Result<String, String> {
    let header = jsonwebtoken::decode_header(id_token)
        .map_err(|_| "Microsoft's answer was not a valid ID token".to_string())?;
    let kid = header.kid.ok_or("the ID token names no signing key")?;
    let find = |keys: &[Value]| {
        keys.iter()
            .find(|k| k["kid"].as_str() == Some(&kid))
            .cloned()
    };
    // Microsoft rotates keys: an unknown key ID is worth one fresh look.
    let jwk = match find(&signing_keys(graph, false).await?) {
        Some(k) => k,
        None => find(&signing_keys(graph, true).await?)
            .ok_or("the ID token was signed with a key Microsoft does not list")?,
    };
    let key = DecodingKey::from_rsa_components(
        jwk["n"].as_str().unwrap_or(""),
        jwk["e"].as_str().unwrap_or(""),
    )
    .map_err(|_| "Microsoft's signing key could not be used".to_string())?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[graph.client_id.as_str()]);
    validation.leeway = 120;
    // The issuer carries the directory ID, which is checked against the claim just below.
    validation.validate_aud = true;
    let claims = jsonwebtoken::decode::<Value>(id_token, &key, &validation)
        .map_err(|e| format!("the ID token did not pass verification: {e}"))?
        .claims;
    let iss = claims["iss"].as_str().unwrap_or("").to_string();
    let c: IdClaims = serde_json::from_value(claims).map_err(|_| "the ID token is incomplete")?;
    let tid = c.tid.ok_or("the ID token names no directory")?;
    if iss != format!("{}/{tid}/v2.0", graph.login_base()) {
        return Err(
            "the ID token was issued by someone other than Microsoft for this directory".into(),
        );
    }
    if looks_like_guid(&graph.tenant_id) && !tid.eq_ignore_ascii_case(&graph.tenant_id) {
        return Err("this Microsoft account belongs to another organisation".into());
    }
    if c.nonce.as_deref() != Some(nonce) {
        return Err("the sign-in answer does not match the request; start again".into());
    }
    c.email
        .or(c.preferred_username)
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| e.contains('@'))
        .ok_or_else(|| "Microsoft did not share an e-mail address for this account".into())
}

/// Swap the code Microsoft sent back for an ID token and return the verified e-mail.
pub async fn finish(
    state: &AppState,
    graph: &Graph,
    pending: &Pending,
    code: &str,
) -> Result<String, String> {
    let resp = graph
        .http()
        .post(format!(
            "{}/{}/oauth2/v2.0/token",
            graph.login_base(),
            graph.tenant_id
        ))
        .timeout(Duration::from_secs(15))
        .form(&[
            ("client_id", graph.client_id.as_str()),
            ("client_secret", graph.client_secret()),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri(state).as_str()),
            ("code_verifier", pending.verifier.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("Microsoft sign-in unreachable: {e}"))?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    let Some(id_token) = body["id_token"].as_str() else {
        let why = body["error_description"]
            .as_str()
            .or_else(|| body["error"].as_str())
            .unwrap_or("no ID token");
        return Err(format!(
            "Microsoft refused the sign-in ({status}): {}",
            why.chars().take(200).collect::<String>()
        ));
    };
    verify_id_token(graph, id_token, &pending.nonce).await
}

/// Park a finished sign-in for the client to collect; returns the ticket.
pub async fn issue_ticket(state: &AppState, tenant_id: Uuid, user_id: Uuid) -> String {
    let ticket = random_token();
    state
        .cache
        .set_json(
            &ticket_key(&ticket),
            &Ticket { tenant_id, user_id },
            TICKET_TTL,
        )
        .await;
    ticket
}

/// The sign-in a ticket stands for. It can be collected once.
pub async fn take_ticket(state: &AppState, ticket: &str) -> Option<Ticket> {
    let key = ticket_key(ticket.trim());
    let found = state.cache.get_json::<Ticket>(&key).await?;
    state.cache.del(&key).await;
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parameter_is_added_whether_or_not_the_address_has_a_query() {
        assert_eq!(
            with_param("https://console.example.com/sso", "sso_ticket", "a b"),
            "https://console.example.com/sso?sso_ticket=a+b"
        );
        assert_eq!(
            with_param("reelearn://sso?x=1", "sso_error", "no"),
            "reelearn://sso?x=1&sso_error=no"
        );
    }
}
