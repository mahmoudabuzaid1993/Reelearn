//! Which key each AI provider uses for a company, and the bill for it.
//!
//! For every provider kind: the company's own key (`integrations`, set in Settings), else the
//! platform's (`platform_integrations` set by the platform operator, falling back to the server
//! environment) when the company's AI plan allows it and this month's budget has room. The rules
//! are `reelearn_domain::ai::resolve_source`; this module loads and decrypts what they need.

use crate::error::ApiError;
use crate::state::AppState;
use chrono::{DateTime, Datelike, TimeZone, Utc};
use reelearn_db::repos::{ai as repo, integrations, tenants};
use reelearn_db::settings::TenantSettings;
use reelearn_domain::ai::{
    resolve_source, AiPlan, AiRouting, KeySource, Prices, Unavailable, DEFAULT_CLAUDE_MODEL,
    DEFAULT_JEV_MODEL, DEFAULT_MUSE_MODEL,
};
use reelearn_domain::IntegrationKind;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::str::FromStr;
use uuid::Uuid;

/// Provider kinds the platform layer covers, in display order.
pub const PROVIDER_KINDS: [&str; 11] = [
    "ai_claude",
    "ai_muse",
    "ai_typesafe",
    "ai_higgsfield",
    "ai_veo",
    "voice",
    "asr",
    "whatsapp",
    "email",
    "push",
    "payments",
];

/// Non-secret config keys a company or the platform may set besides the credentials.
pub const OPTION_KEYS: [&str; 24] = [
    "vat_percent",
    "bank_details",
    "location",
    "model",
    "default_voice",
    "base_url",
    "provider",
    "phone_number_id",
    "template_otp",
    "template_invite",
    "template_reminder",
    "template_review",
    "template_language",
    "host",
    "port",
    "username",
    "from",
    "from_name",
    "security",
    "project_id",
    "client_email",
    "price_input_per_mtok",
    "price_output_per_mtok",
    "price_per_call",
];

pub fn kind_static(kind: &str) -> Option<&'static str> {
    PROVIDER_KINDS.iter().copied().find(|k| *k == kind)
}

fn default_model(kind: &str) -> Option<&'static str> {
    match kind {
        "ai_claude" => Some(DEFAULT_CLAUDE_MODEL),
        "ai_muse" => Some(DEFAULT_MUSE_MODEL),
        "ai_typesafe" => Some(DEFAULT_JEV_MODEL),
        _ => None,
    }
}

fn default_prices(kind: &str) -> Prices {
    match kind {
        "ai_typesafe" => Prices::jev(),
        _ => Prices::default(),
    }
}

/// The server environment's keys for a kind, as a config object (the platform's last fallback).
pub fn env_config(kind: &str) -> Map<String, Value> {
    let env = |k: &str| {
        std::env::var(k)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let pairs: &[(&str, &str)] = match kind {
        "ai_claude" => &[("api_key", "ANTHROPIC_API_KEY"), ("model", "CLAUDE_MODEL")],
        "ai_muse" => &[
            ("api_key", "MODEL_API_KEY"),
            ("base_url", "MUSE_BASE_URL"),
            ("model", "MUSE_MODEL"),
        ],
        "ai_typesafe" => &[
            ("api_key", "TYPESAFE_API_KEY"),
            ("base_url", "TYPESAFE_BASE_URL"),
            ("model", "JEV_MODEL"),
        ],
        "ai_higgsfield" => &[
            ("api_key", "VIDEO_API_KEY"),
            ("secret", "VIDEO_API_SECRET"),
            ("base_url", "VIDEO_API_URL"),
            ("provider", "VIDEO_PROVIDER"),
            ("model", "VIDEO_MODEL"),
            ("webhook_secret", "PROVIDER_WEBHOOK_SECRET"),
        ],
        "ai_veo" => &[
            ("project_id", "VEO_PROJECT_ID"),
            ("client_email", "VEO_CLIENT_EMAIL"),
            ("private_key", "VEO_PRIVATE_KEY"),
            ("location", "VEO_LOCATION"),
            ("model", "VEO_MODEL"),
        ],
        "voice" => &[
            ("api_key", "VOICE_API_KEY"),
            ("base_url", "VOICE_API_URL"),
            ("provider", "VOICE_PROVIDER"),
            ("model", "VOICE_MODEL"),
            ("default_voice", "VOICE_DEFAULT_VOICE"),
            ("webhook_secret", "PROVIDER_WEBHOOK_SECRET"),
        ],
        "asr" => &[
            ("api_key", "ASR_API_KEY"),
            ("base_url", "ASR_API_URL"),
            ("provider", "ASR_PROVIDER"),
            ("model", "ASR_MODEL"),
            ("webhook_secret", "PROVIDER_WEBHOOK_SECRET"),
        ],
        "whatsapp" => &[
            ("access_token", "WHATSAPP_ACCESS_TOKEN"),
            ("phone_number_id", "WHATSAPP_PHONE_NUMBER_ID"),
            ("app_secret", "WHATSAPP_APP_SECRET"),
            ("verify_token", "WHATSAPP_VERIFY_TOKEN"),
            ("template_otp", "WHATSAPP_TEMPLATE_OTP"),
            ("template_invite", "WHATSAPP_TEMPLATE_INVITE"),
            ("template_reminder", "WHATSAPP_TEMPLATE_REMINDER"),
            ("template_review", "WHATSAPP_TEMPLATE_REVIEW"),
            ("template_language", "WHATSAPP_TEMPLATE_LANGUAGE"),
        ],
        "email" => &[
            ("host", "SMTP_HOST"),
            ("port", "SMTP_PORT"),
            ("username", "SMTP_USERNAME"),
            ("password", "SMTP_PASSWORD"),
            ("from", "SMTP_FROM"),
            ("from_name", "SMTP_FROM_NAME"),
            ("security", "SMTP_SECURITY"),
        ],
        "payments" => &[
            ("secret_key", "MOYASAR_SECRET_KEY"),
            ("webhook_secret", "MOYASAR_WEBHOOK_SECRET"),
            ("vat_percent", "PAYMENTS_VAT_PERCENT"),
            ("bank_details", "PAYMENTS_BANK_DETAILS"),
        ],
        "push" => &[
            ("project_id", "FCM_PROJECT_ID"),
            ("client_email", "FCM_CLIENT_EMAIL"),
            ("private_key", "FCM_PRIVATE_KEY"),
        ],
        _ => &[],
    };
    pairs
        .iter()
        .filter_map(|(k, e)| env(e).map(|v| ((*k).to_string(), Value::String(v))))
        .collect()
}

/// The vendor behind a slot: the `provider` option, or the built-in default for the kind.
pub fn vendor(kind: &str, config: &Map<String, Value>) -> String {
    config
        .get("provider")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            match kind {
                "ai_higgsfield" => "higgsfield",
                "voice" => "elevenlabs",
                "asr" => "openai",
                _ => "",
            }
            .to_string()
        })
}

/// Required credentials are present and non-empty. A `custom` vendor (your own bridge service)
/// also needs its endpoint; Higgsfield needs the key secret that goes with the key ID.
pub fn has_credentials(kind: &str, config: &Map<String, Value>) -> bool {
    let Ok(k) = IntegrationKind::from_str(kind) else {
        return false;
    };
    let text = |key: &str| {
        config
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
    };
    let present = |key: &str| !text(key).is_empty();
    let vendor = vendor(kind, config);
    let extra_ok = match (kind, vendor.as_str()) {
        ("ai_higgsfield", "higgsfield") => present("secret") || text("api_key").contains(':'),
        ("ai_higgsfield" | "voice" | "asr", "custom") => present("base_url"),
        _ => true,
    };
    k.required_keys().iter().all(|key| present(key)) && extra_ok
}

/// A key the worker may use, with who pays for it.
#[derive(Debug, Clone)]
pub struct Credential {
    pub kind: &'static str,
    pub source: KeySource,
    pub config: Map<String, Value>,
    pub model: String,
    pub prices: Prices,
}

impl Credential {
    pub fn secret(&self, key: &str) -> String {
        self.config_str(key).unwrap_or_default()
    }

    pub fn config_str(&self, key: &str) -> Option<String> {
        self.config
            .get(key)
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn base_url(&self, default: &str) -> String {
        self.config_str("base_url")
            .unwrap_or_else(|| default.to_string())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Unresolved {
    pub reason: Unavailable,
    pub message: String,
}

impl Unresolved {
    /// Kept off by the plan or the budget: the slot must refuse rather than fall back.
    pub fn blocks(&self) -> bool {
        matches!(
            self.reason,
            Unavailable::NotInPlan | Unavailable::BudgetReached
        )
    }
}

/// Everything the worker needs to build one company's providers.
#[derive(Debug, Clone)]
pub struct ResolvedAi {
    pub routing: AiRouting,
    pub plan: AiPlan,
    pub platform_spend_this_month: f64,
    creds: HashMap<&'static str, Result<Credential, Unresolved>>,
}

impl ResolvedAi {
    pub fn get(&self, kind: &str) -> Result<Credential, Unresolved> {
        self.creds.get(kind).cloned().unwrap_or(Err(Unresolved {
            reason: Unavailable::NotConfigured,
            message: Unavailable::NotConfigured.message().into(),
        }))
    }
}

pub fn month_start(now: DateTime<Utc>) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(now.year(), now.month(), 1, 0, 0, 0)
        .single()
        .unwrap_or(now)
}

pub fn next_month_start(now: DateTime<Utc>) -> DateTime<Utc> {
    let (y, m) = if now.month() == 12 {
        (now.year() + 1, 1)
    } else {
        (now.year(), now.month() + 1)
    };
    Utc.with_ymd_and_hms(y, m, 1, 0, 0, 0)
        .single()
        .unwrap_or(now)
}

fn decrypt(state: &AppState, blob: Option<&[u8]>) -> Map<String, Value> {
    blob.and_then(|b| state.secrets.decrypt_json(b).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// The platform's config for every kind: the operator's settings over the environment.
pub async fn platform_configs(
    state: &AppState,
) -> Result<HashMap<&'static str, Map<String, Value>>, ApiError> {
    let mut tx = state.db.admin_tx().await?;
    let rows = repo::platform_integrations_admin(&mut tx).await?;
    tx.commit().await?;
    Ok(PROVIDER_KINDS
        .iter()
        .map(|kind| {
            let mut cfg = env_config(kind);
            if let Some(r) = rows.iter().find(|r| r.kind == *kind) {
                for (k, v) in decrypt(state, r.config_enc.as_deref()) {
                    cfg.insert(k, v);
                }
            }
            (*kind, cfg)
        })
        .collect())
}

/// The company's own config for every kind it has saved.
async fn company_configs(
    state: &AppState,
    tenant_id: Uuid,
) -> Result<
    (
        HashMap<String, Map<String, Value>>,
        TenantSettings,
        AiPlan,
        f64,
    ),
    ApiError,
> {
    let mut tx = state.db.tenant_tx(tenant_id).await?;
    let rows = integrations::list(tx.conn()).await?;
    let tenant = tenants::get(tx.conn(), tenant_id).await?;
    let plan = repo::plan(tx.conn(), tenant_id).await?;
    let spend = repo::platform_cost_since(tx.conn(), month_start(Utc::now())).await?;
    tx.commit().await?;
    let configs = rows
        .iter()
        .map(|r| {
            (
                r.kind.as_str().to_string(),
                decrypt(state, r.config_enc.as_deref()),
            )
        })
        .collect();
    Ok((
        configs,
        TenantSettings::from_json(&tenant.settings),
        plan,
        spend,
    ))
}

fn credential(
    kind: &'static str,
    source: KeySource,
    config: Map<String, Value>,
    platform_prices: Prices,
) -> Credential {
    let model = config
        .get("model")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| default_model(kind).map(String::from))
        .unwrap_or_default();
    // A company sees its own vendor prices when it entered them; otherwise the platform's list prices.
    let prices = Prices::from_config(&Value::Object(config.clone())).or(platform_prices);
    Credential {
        kind,
        source,
        config,
        model,
        prices,
    }
}

pub async fn resolve(state: &AppState, tenant_id: Uuid) -> Result<ResolvedAi, ApiError> {
    let platform = platform_configs(state).await?;
    let (company, settings, plan, spend) = company_configs(state, tenant_id).await?;
    let mut creds = HashMap::new();
    for kind in PROVIDER_KINDS {
        let own = company.get(kind).cloned().unwrap_or_default();
        let plat = platform.get(kind).cloned().unwrap_or_default();
        let platform_prices =
            Prices::from_config(&Value::Object(plat.clone())).or(default_prices(kind));
        // Push is the platform's own channel: one key for every company, outside plans and
        // budgets, and never a company's key.
        let source = if kind == "push" || kind == "payments" {
            if has_credentials(kind, &plat) {
                Ok(KeySource::Platform)
            } else {
                Err(Unavailable::NotConfigured)
            }
        } else {
            resolve_source(
                kind,
                has_credentials(kind, &own),
                has_credentials(kind, &plat),
                &plan,
                spend,
            )
        };
        let resolved = match source {
            Ok(KeySource::Company) => {
                Ok(credential(kind, KeySource::Company, own, platform_prices))
            }
            Ok(KeySource::Platform) => {
                Ok(credential(kind, KeySource::Platform, plat, platform_prices))
            }
            Err(reason) => Err(Unresolved {
                message: reason.message().to_string(),
                reason,
            }),
        };
        creds.insert(kind, resolved);
    }
    Ok(ResolvedAi {
        routing: settings.ai,
        plan,
        platform_spend_this_month: spend,
        creds,
    })
}

/// What a company admin sees per provider: whose key is in use, never the key.
#[derive(Debug, Clone, Serialize)]
pub struct ProviderAccess {
    pub kind: String,
    pub company_key: bool,
    pub platform_key: bool,
    /// `company`, `platform`, or null when unavailable.
    pub using: Option<KeySource>,
    pub unavailable: Option<Unavailable>,
    pub message: Option<String>,
    pub model: Option<String>,
}

pub async fn access(state: &AppState, tenant_id: Uuid) -> Result<Vec<ProviderAccess>, ApiError> {
    let platform = platform_configs(state).await?;
    let (company, _, _, _) = company_configs(state, tenant_id).await?;
    let resolved = resolve(state, tenant_id).await?;
    Ok(PROVIDER_KINDS
        .iter()
        // Platform-only channels are not a company's to choose, so its page does not list them.
        // Veo has no routing choice either: it renders motion-style reels whenever it has a key.
        .filter(|kind| !matches!(**kind, "push" | "payments" | "ai_veo"))
        .map(|kind| {
            let r = resolved.get(kind);
            ProviderAccess {
                kind: (*kind).to_string(),
                company_key: company.get(*kind).is_some_and(|c| has_credentials(kind, c)),
                platform_key: platform
                    .get(*kind)
                    .is_some_and(|c| has_credentials(kind, c)),
                using: r.as_ref().ok().map(|c| c.source),
                unavailable: r.as_ref().err().map(|e| e.reason.clone()),
                message: r.as_ref().err().map(|e| e.message.clone()),
                model: r
                    .as_ref()
                    .ok()
                    .map(|c| c.model.clone())
                    .filter(|m| !m.is_empty()),
            }
        })
        .collect())
}

/// One usage line, costed with the credential's prices.
#[allow(clippy::too_many_arguments)]
pub async fn record_usage(
    state: &AppState,
    tenant_id: Uuid,
    provider: &str,
    capability: &str,
    source: KeySource,
    prices: Prices,
    model: Option<&str>,
    input_tokens: u64,
    output_tokens: u64,
    units: u32,
    ok: bool,
    job_id: Option<Uuid>,
) -> Result<(), ApiError> {
    let cost = prices.cost(input_tokens, output_tokens, units);
    let mut tx = state.db.tenant_tx(tenant_id).await?;
    repo::insert_usage(
        tx.conn(),
        tenant_id,
        &repo::NewUsage {
            provider,
            capability,
            key_source: source.as_str(),
            model,
            input_tokens: i64::try_from(input_tokens).unwrap_or(i64::MAX),
            output_tokens: i64::try_from(output_tokens).unwrap_or(i64::MAX),
            units: i32::try_from(units).unwrap_or(i32::MAX),
            cost_usd: cost,
            ok,
            job_id,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Every value saved under `key` for `kind`: the platform's (console over environment) and each
/// company's own. A webhook is accepted when it matches any of them, so a company that connects
/// its own WhatsApp app or vendor account is verified with its own secret.
pub async fn configured_values(
    state: &AppState,
    kind: &'static str,
    key: &str,
) -> Result<Vec<String>, ApiError> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |cfg: &Map<String, Value>| {
        if let Some(v) = cfg.get(key).and_then(|v| v.as_str()).map(str::trim) {
            if !v.is_empty() && !out.iter().any(|o| o == v) {
                out.push(v.to_string());
            }
        }
    };
    if let Some(cfg) = platform_configs(state).await?.get(kind) {
        push(cfg);
    }
    if let Ok(ik) = IntegrationKind::from_str(kind) {
        let mut tx = state.db.admin_tx().await?;
        let blobs = integrations::configs_of_kind_admin(&mut tx, ik).await?;
        tx.commit().await?;
        for blob in blobs {
            push(&decrypt(state, Some(&blob)));
        }
    }
    Ok(out)
}

/// For the AI and messaging providers, only known options and credentials are stored; other
/// integrations (HR systems, SSO, storage) keep their own free-form settings.
pub fn allowed_key(kind: IntegrationKind, key: &str) -> bool {
    if kind_static(kind.as_str()).is_none() {
        return true;
    }
    OPTION_KEYS.contains(&key)
        || kind.secret_keys().contains(&key)
        || kind.required_keys().contains(&key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn credentials_need_every_required_key_and_an_endpoint_for_job_vendors() {
        assert!(has_credentials(
            "ai_typesafe",
            &obj(serde_json::json!({ "api_key": "k" }))
        ));
        assert!(!has_credentials(
            "ai_typesafe",
            &obj(serde_json::json!({ "api_key": " " }))
        ));
        // ElevenLabs is built in; a custom bridge needs its endpoint.
        assert!(has_credentials(
            "voice",
            &obj(serde_json::json!({ "api_key": "k" }))
        ));
        assert!(!has_credentials(
            "voice",
            &obj(serde_json::json!({ "api_key": "k", "provider": "custom" }))
        ));
        assert!(has_credentials(
            "voice",
            &obj(
                serde_json::json!({ "api_key": "k", "provider": "custom", "base_url": "https://v" })
            )
        ));
        // Higgsfield signs with a key ID and a key secret.
        assert!(!has_credentials(
            "ai_higgsfield",
            &obj(serde_json::json!({ "api_key": "id" }))
        ));
        assert!(has_credentials(
            "ai_higgsfield",
            &obj(serde_json::json!({ "api_key": "id", "secret": "s" }))
        ));
        assert!(has_credentials(
            "ai_higgsfield",
            &obj(serde_json::json!({ "api_key": "id:s" }))
        ));
        assert!(has_credentials(
            "email",
            &obj(serde_json::json!({ "host": "smtp.example.com", "from": "a@b.co" }))
        ));
        assert!(!has_credentials(
            "email",
            &obj(serde_json::json!({ "host": "smtp.example.com" }))
        ));
        assert!(!has_credentials(
            "whatsapp",
            &obj(serde_json::json!({ "access_token": "t" }))
        ));
        assert!(has_credentials(
            "push",
            &obj(
                serde_json::json!({ "project_id": "p", "client_email": "a@p.iam", "private_key": "k" })
            )
        ));
        assert!(!has_credentials(
            "push",
            &obj(serde_json::json!({ "project_id": "p", "client_email": "a@p.iam" }))
        ));
        assert!(!has_credentials("nope", &Map::new()));
    }

    #[test]
    fn credential_model_and_prices_fall_back() {
        let c = credential(
            "ai_typesafe",
            KeySource::Platform,
            obj(serde_json::json!({ "api_key": "k" })),
            Prices::jev(),
        );
        assert_eq!(c.model, DEFAULT_JEV_MODEL);
        assert_eq!(c.prices, Prices::jev());
        let own = credential(
            "ai_claude",
            KeySource::Company,
            obj(
                serde_json::json!({ "api_key": "k", "model": "claude-opus-5-5", "price_input_per_mtok": 5 }),
            ),
            Prices::default(),
        );
        assert_eq!(own.model, "claude-opus-5-5");
        assert_eq!(own.prices.input_per_mtok, Some(5.0));
    }

    #[test]
    fn months_roll_over() {
        let d = Utc.with_ymd_and_hms(2026, 12, 15, 10, 0, 0).unwrap();
        assert_eq!(
            month_start(d),
            Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap()
        );
        assert_eq!(
            next_month_start(d),
            Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap()
        );
    }
}
