//! Microsoft 365 for a company: Teams notifications through Microsoft Graph, and sign-in with
//! Microsoft Entra ID (see `services::sso`).
//!
//! Teams has no way for a service to post a 1:1 chat message by itself. What it does offer is an
//! **activity feed notification**: a line in the person's Activity feed, sent by a Teams app the
//! company installed. So Teams delivery needs three things from the company's Microsoft admin:
//! an app registration (tenant ID, client ID, client secret) with the `TeamsActivity.Send` and
//! `User.Read.All` application permissions, the Reelearn Teams app uploaded to their organisation
//! (`docs/teams-app/`), and that app's ID.

use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const LOGIN_BASE_URL: &str = "https://login.microsoftonline.com";
pub const GRAPH_BASE_URL: &str = "https://graph.microsoft.com";
const GRAPH_SCOPE: &str = "https://graph.microsoft.com/.default";

#[derive(Debug, thiserror::Error)]
pub enum MicrosoftError {
    /// The settings cannot work as saved.
    #[error("{0}")]
    Config(String),
    /// Microsoft said no for good (wrong secret, missing permission, unknown person).
    #[error("{0}")]
    Rejected(String),
    /// Worth trying again (connection problem, 429, 5xx).
    #[error("{0}")]
    Temporary(String),
}

fn short(text: &str) -> String {
    text.chars().take(300).collect()
}

fn text(config: &Map<String, Value>, key: &str) -> Option<String> {
    config
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Graph's own words for an error, if it sent any.
fn graph_reason(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v["error"]["message"]
                .as_str()
                .or_else(|| v["error_description"].as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| short(body))
}

/// App-only access tokens by tenant and client, kept for the process (they last about an hour).
fn tokens() -> &'static Mutex<HashMap<String, (String, Instant)>> {
    static TOKENS: OnceLock<Mutex<HashMap<String, (String, Instant)>>> = OnceLock::new();
    TOKENS.get_or_init(Default::default)
}

/// The catalogue ID of the Teams app, by tenant and app ID, once it has been looked up.
fn catalog_ids() -> &'static Mutex<HashMap<String, String>> {
    static IDS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    IDS.get_or_init(Default::default)
}

/// What a Teams notification says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamsNotice {
    /// The bold first line ("Today's minute is ready").
    pub title: String,
    /// The line under it.
    pub body: String,
}

#[derive(Clone)]
pub struct Graph {
    http: reqwest::Client,
    pub tenant_id: String,
    pub client_id: String,
    client_secret: String,
    /// The Reelearn Teams app's ID in the company's organisation; notifications open it.
    teams_app_id: Option<String>,
    /// The tab inside that app a notification opens.
    entity_id: String,
    login_base: String,
    graph_base: String,
}

impl Graph {
    pub fn from_config(
        http: reqwest::Client,
        config: &Map<String, Value>,
    ) -> Result<Graph, MicrosoftError> {
        let need = |k: &str| {
            text(config, k).ok_or_else(|| MicrosoftError::Config(format!("{k} is missing")))
        };
        let tenant_id = need("tenant_id")?;
        // The tenant goes into a URL path: a GUID or a verified domain, nothing else.
        if !tenant_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))
        {
            return Err(MicrosoftError::Config(
                "tenant_id must be the directory (tenant) ID or a domain name".into(),
            ));
        }
        Ok(Graph {
            http,
            tenant_id,
            client_id: need("client_id")?,
            client_secret: need("client_secret")?,
            teams_app_id: text(config, "teams_app_id"),
            entity_id: text(config, "entity_id").unwrap_or_else(|| "today".into()),
            login_base: text(config, "login_base_url")
                .map(|b| b.trim_end_matches('/').to_string())
                .unwrap_or_else(|| LOGIN_BASE_URL.to_string()),
            graph_base: text(config, "graph_base_url")
                .map(|b| b.trim_end_matches('/').to_string())
                .unwrap_or_else(|| GRAPH_BASE_URL.to_string()),
        })
    }

    pub fn login_base(&self) -> &str {
        &self.login_base
    }

    pub(crate) fn client_secret(&self) -> &str {
        &self.client_secret
    }

    pub(crate) fn http(&self) -> &reqwest::Client {
        &self.http
    }

    fn cache_key(&self) -> String {
        format!("{}|{}|{}", self.login_base, self.tenant_id, self.client_id)
    }

    /// An app-only token for Microsoft Graph (client credentials).
    pub async fn app_token(&self) -> Result<String, MicrosoftError> {
        if let Ok(map) = tokens().lock() {
            if let Some((token, until)) = map.get(&self.cache_key()) {
                if Instant::now() < *until {
                    return Ok(token.clone());
                }
            }
        }
        let resp = self
            .http
            .post(format!(
                "{}/{}/oauth2/v2.0/token",
                self.login_base, self.tenant_id
            ))
            .timeout(Duration::from_secs(15))
            .form(&[
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("grant_type", "client_credentials"),
                ("scope", GRAPH_SCOPE),
            ])
            .send()
            .await
            .map_err(|e| {
                MicrosoftError::Temporary(format!("Microsoft sign-in unreachable: {e}"))
            })?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if status.is_server_error() || status.as_u16() == 429 {
            return Err(MicrosoftError::Temporary(format!(
                "Microsoft sign-in answered {status}"
            )));
        }
        let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        let Some(token) = parsed["access_token"].as_str() else {
            return Err(MicrosoftError::Rejected(format!(
                "Microsoft refused the app registration ({status}): {}",
                short(&graph_reason(&body))
            )));
        };
        let life = parsed["expires_in"].as_u64().unwrap_or(3600);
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

    async fn graph(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(reqwest::StatusCode, String), MicrosoftError> {
        let mut req = self
            .http
            .request(method, format!("{}/v1.0{path}", self.graph_base))
            .bearer_auth(self.app_token().await?)
            .timeout(Duration::from_secs(20));
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| MicrosoftError::Temporary(format!("Microsoft Graph unreachable: {e}")))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if status.is_server_error() || status.as_u16() == 429 {
            return Err(MicrosoftError::Temporary(format!(
                "Microsoft Graph answered {status}: {}",
                short(&graph_reason(&text))
            )));
        }
        Ok((status, text))
    }

    /// Proves the app registration signs in and may read the directory, which is what finding a
    /// person by e-mail needs.
    pub async fn check_directory(&self) -> Result<(), MicrosoftError> {
        let (status, body) = self
            .graph(reqwest::Method::GET, "/users?$top=1&$select=id", None)
            .await?;
        match status.as_u16() {
            200..=299 => Ok(()),
            401 | 403 => Err(MicrosoftError::Rejected(
                "Microsoft accepted the app registration, but it may not read the directory. Add the User.Read.All application permission and grant admin consent.".into(),
            )),
            _ => Err(MicrosoftError::Rejected(format!(
                "Microsoft Graph answered {status}: {}",
                short(&graph_reason(&body))
            ))),
        }
    }

    /// The directory ID of the person with this work e-mail. Their sign-in name usually is the
    /// e-mail; when it is not, the mailbox address is searched.
    pub async fn user_id(&self, email: &str) -> Result<String, MicrosoftError> {
        let email = email.trim();
        // The address goes into a URL and an OData filter: keep it to what an address may hold.
        if email.is_empty()
            || !email
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '@' | '.' | '-' | '_' | '+'))
        {
            return Err(MicrosoftError::Rejected(format!(
                "{email} is not an address Microsoft can look up"
            )));
        }
        let encoded = email.replace('+', "%2B");
        let (status, body) = self
            .graph(
                reqwest::Method::GET,
                &format!("/users/{encoded}?$select=id"),
                None,
            )
            .await?;
        if status.is_success() {
            if let Some(id) = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["id"].as_str().map(str::to_string))
            {
                return Ok(id);
            }
        }
        if matches!(status.as_u16(), 401 | 403) {
            return Err(MicrosoftError::Rejected(
                "Microsoft would not let the app look people up. Add the User.Read.All application permission and grant admin consent.".into(),
            ));
        }
        let (status, body) = self
            .graph(
                reqwest::Method::GET,
                &format!("/users?$filter=mail%20eq%20'{encoded}'&$select=id&$top=1"),
                None,
            )
            .await?;
        if status.is_success() {
            if let Some(id) = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["value"][0]["id"].as_str().map(str::to_string))
            {
                return Ok(id);
            }
        }
        Err(MicrosoftError::Rejected(format!(
            "{email} was not found in the company's Microsoft directory"
        )))
    }

    fn app_id(&self) -> Result<&str, MicrosoftError> {
        self.teams_app_id.as_deref().ok_or_else(|| {
            MicrosoftError::Config(
                "teams_app_id is missing: upload the Reelearn Teams app to your organisation and paste its app ID".into(),
            )
        })
    }

    /// The app's ID in the organisation's app catalogue, which installing it needs. An app
    /// uploaded to an organisation gets a catalogue ID that differs from its manifest ID.
    async fn catalog_id(&self) -> Option<String> {
        let app_id = self.teams_app_id.clone()?;
        let key = format!("{}|{app_id}", self.tenant_id);
        if let Some(id) = catalog_ids().lock().ok().and_then(|m| m.get(&key).cloned()) {
            return Some(id);
        }
        let (status, body) = self
            .graph(
                reqwest::Method::GET,
                &format!("/appCatalogs/teamsApps?$filter=externalId%20eq%20'{app_id}'&$select=id"),
                None,
            )
            .await
            .ok()?;
        let found = if status.is_success() {
            serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["value"][0]["id"].as_str().map(str::to_string))
        } else {
            None
        };
        // An app from the public store, or one whose ID is already the catalogue ID.
        let id = found.unwrap_or(app_id);
        if let Ok(mut m) = catalog_ids().lock() {
            m.insert(key, id.clone());
        }
        Some(id)
    }

    /// Install the Teams app for one person, so notifications from it may reach them.
    async fn install_for(&self, user_id: &str) -> Result<(), MicrosoftError> {
        let Some(catalog) = self.catalog_id().await else {
            return Err(MicrosoftError::Config("teams_app_id is missing".into()));
        };
        let (status, body) = self
            .graph(
                reqwest::Method::POST,
                &format!("/users/{user_id}/teamwork/installedApps"),
                Some(&json!({
                    "teamsApp@odata.bind": format!("{}/v1.0/appCatalogs/teamsApps/{catalog}", GRAPH_BASE_URL),
                })),
            )
            .await?;
        // 409: it is already installed.
        if status.is_success() || status.as_u16() == 409 {
            Ok(())
        } else {
            Err(MicrosoftError::Rejected(format!(
                "the Reelearn Teams app could not be installed for this person ({status}): {}. Add the TeamsAppInstallation.ReadWriteSelfForUser.All application permission, or install the app for everyone with a Teams setup policy.",
                short(&graph_reason(&body))
            )))
        }
    }

    async fn post_notice(
        &self,
        user_id: &str,
        notice: &TeamsNotice,
    ) -> Result<(reqwest::StatusCode, String), MicrosoftError> {
        let app_id = self.app_id()?;
        self.graph(
            reqwest::Method::POST,
            &format!("/users/{user_id}/teamwork/sendActivityNotification"),
            Some(&json!({
                "topic": {
                    "source": "text",
                    "value": notice.title,
                    // Teams only accepts a link into Teams itself: this opens the app's tab.
                    "webUrl": format!("https://teams.microsoft.com/l/entity/{app_id}/{}", self.entity_id),
                },
                // The built-in type needs nothing declared in the app's manifest.
                "activityType": "systemDefault",
                "previewText": { "content": notice.body },
                "templateParameters": [{ "name": "systemDefaultText", "value": notice.body }],
            })),
        )
        .await
    }

    /// Put a line in the person's Teams Activity feed. If Teams says the app is not there for
    /// them, it is installed once and the notification is sent again.
    pub async fn notify(
        &self,
        email: &str,
        notice: &TeamsNotice,
    ) -> Result<String, MicrosoftError> {
        let user_id = self.user_id(email).await?;
        let (mut status, mut body) = self.post_notice(&user_id, notice).await?;
        if matches!(status.as_u16(), 403 | 404) && self.install_for(&user_id).await.is_ok() {
            (status, body) = self.post_notice(&user_id, notice).await?;
        }
        if status.is_success() {
            return Ok(format!("teams:{user_id}"));
        }
        let reason = graph_reason(&body);
        Err(MicrosoftError::Rejected(match status.as_u16() {
            401 | 403 => format!(
                "Teams would not take the notification ({status}): {}. The app registration needs the TeamsActivity.Send application permission with admin consent, and the Reelearn Teams app must be installed for this person.",
                short(&reason)
            ),
            _ => format!("Teams answered {status}: {}", short(&reason)),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn settings_need_the_three_app_registration_values() {
        let http = reqwest::Client::new();
        let e = Graph::from_config(http.clone(), &obj(json!({ "tenant_id": "t" })))
            .err()
            .unwrap();
        assert!(e.to_string().contains("client_id"));
        let e = Graph::from_config(
            http.clone(),
            &obj(json!({ "tenant_id": "../evil", "client_id": "c", "client_secret": "s" })),
        )
        .err()
        .unwrap();
        assert!(e.to_string().contains("tenant_id"));
        let g = Graph::from_config(
            http,
            &obj(json!({ "tenant_id": "contoso.onmicrosoft.com", "client_id": "c", "client_secret": "s" })),
        )
        .expect("graph");
        assert_eq!(g.login_base(), LOGIN_BASE_URL);
        assert!(g.app_id().is_err());
    }

    #[test]
    fn microsoft_reasons_are_read_from_either_error_shape() {
        assert_eq!(
            graph_reason(r#"{"error":{"code":"Forbidden","message":"Missing role"}}"#),
            "Missing role"
        );
        assert_eq!(
            graph_reason(
                r#"{"error":"invalid_client","error_description":"AADSTS7000215: bad secret"}"#
            ),
            "AADSTS7000215: bad secret"
        );
        assert_eq!(graph_reason("plain"), "plain");
    }
}
