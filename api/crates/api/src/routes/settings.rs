//! `/admin/integrations` (secrets write-only, AES-GCM at rest) and `/admin/audit`.

use crate::auth::AuthUser;
use crate::dto::*;
use crate::error::ApiError;
use crate::routes::{page_params, record_audit, Json, Path, Query};
use crate::state::AppState;
use axum::extract::State;
use axum::routing::{get, put};
use axum::Router;
use reelearn_db::repos::{audit, integrations};
use reelearn_domain::cursor::{page, Cursor};
use reelearn_domain::IntegrationKind;
use serde::Deserialize;
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/integrations", get(list))
        .route("/admin/integrations/{kind}", put(upsert))
        .route("/admin/integrations/{kind}/test", axum::routing::post(test))
        .route("/admin/integrations/{kind}/sync", axum::routing::post(sync))
        .route("/admin/ai", get(ai_get).put(ai_put))
        .route("/admin/ai/usage", get(ai_usage))
        .route("/admin/voices", get(voices))
        .route("/admin/audit", get(audit_list))
}

fn public_config(kind: IntegrationKind, config: &serde_json::Value) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    if let Some(obj) = config.as_object() {
        for (k, v) in obj {
            if kind.secret_keys().contains(&k.as_str()) {
                out.insert(k.clone(), serde_json::Value::String("••••".into()));
            } else {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    serde_json::Value::Object(out)
}

/// Decrypt the stored config.
pub fn stored_config(state: &AppState, row: &integrations::IntegrationRow) -> serde_json::Value {
    row.config_enc
        .as_deref()
        .and_then(|b| state.secrets.decrypt_json(b).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

fn view(state: &AppState, row: &integrations::IntegrationRow) -> Integration {
    let config = stored_config(state, row);
    Integration {
        kind: row.kind,
        status: row.status.clone(),
        last_sync_at: row.last_sync_at,
        last_error: row.last_error.clone(),
        available: row.kind.available(),
        public_config: public_config(row.kind, &config),
    }
}

async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<Integration>>, ApiError> {
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let rows = integrations::list(tx.conn()).await?;
    tx.commit().await?;
    let out = IntegrationKind::ALL
        .iter()
        .filter(|k| !k.platform_only())
        .map(|k| match rows.iter().find(|r| r.kind == *k) {
            Some(r) => view(&state, r),
            None => Integration {
                kind: *k,
                status: "disconnected".into(),
                last_sync_at: None,
                last_error: None,
                available: k.available(),
                public_config: serde_json::json!({}),
            },
        })
        .collect();
    Ok(Json(out))
}

fn parse_kind(kind: &str) -> Result<IntegrationKind, ApiError> {
    kind.parse()
        .map_err(|_| ApiError::NotFound(format!("unknown integration kind {kind}")))
}

async fn upsert(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(kind): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<Integration>, ApiError> {
    let kind = parse_kind(&kind)?;
    if kind.platform_only() {
        return Err(ApiError::UnprocessableEntity(format!(
            "{} is set once for the whole platform by Reelearn, not per company",
            kind.as_str()
        )));
    }
    if !kind.available() {
        return Err(ApiError::UnprocessableEntity(format!(
            "the {} integration is not available yet, so its keys are not stored",
            kind.as_str()
        )));
    }
    let incoming = body
        .as_object()
        .ok_or_else(|| ApiError::BadRequest("body must be a JSON object".into()))?;
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    // Merge over the existing config so a PUT without secrets keeps the stored ones.
    let mut merged = match integrations::find(tx.conn(), kind).await? {
        Some(existing) => stored_config(&state, &existing)
            .as_object()
            .cloned()
            .unwrap_or_default(),
        None => serde_json::Map::new(),
    };
    if let Some(bad) = incoming
        .keys()
        .find(|k| !crate::services::ai::allowed_key(kind, k))
    {
        return Err(ApiError::field(bad, "is not a setting of this integration"));
    }
    for (k, v) in incoming {
        if v.is_null() {
            merged.remove(k);
        } else if v.as_str() == Some("••••") {
            continue; // masked value echoed back by a client: keep the stored secret
        } else {
            merged.insert(k.clone(), v.clone());
        }
    }
    let has_required = crate::services::ai::has_credentials(kind.as_str(), &merged);
    let status = if has_required {
        "connected"
    } else {
        "disconnected"
    };
    let blob = state
        .secrets
        .encrypt_json(&serde_json::Value::Object(merged))
        .map_err(ApiError::internal)?;
    let row = integrations::upsert(tx.conn(), auth.tenant_id, kind, status, &blob).await?;
    if kind == IntegrationKind::Storage {
        state.tenant_storage.forget(auth.tenant_id);
    }
    let keys: Vec<&String> = incoming.keys().collect();
    record_audit(
        &mut tx,
        auth.user_id,
        "integration.update",
        "integration",
        Some(row.id),
        Some(serde_json::json!({ "kind": kind, "keys": keys })),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(view(&state, &row)))
}

#[derive(serde::Serialize)]
struct TestResult {
    ok: bool,
    message: String,
}

async fn test(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(kind): Path<String>,
) -> Result<Json<TestResult>, ApiError> {
    let kind = parse_kind(&kind)?;
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let row = integrations::find(tx.conn(), kind).await?;
    let result = match row {
        None => TestResult {
            ok: false,
            message: "not configured".into(),
        },
        Some(r) => {
            let config = stored_config(&state, &r);
            let missing: Vec<&str> = kind
                .required_keys()
                .iter()
                .copied()
                .filter(|k| {
                    config
                        .get(*k)
                        .and_then(|v| v.as_str())
                        .map(|s| s.is_empty())
                        .unwrap_or(true)
                })
                .collect();
            let usable = config
                .as_object()
                .is_some_and(|m| crate::services::ai::has_credentials(kind.as_str(), m));
            if !missing.is_empty() || !usable {
                integrations::set_status(
                    tx.conn(),
                    kind,
                    "error",
                    Some(&format!("missing {}", missing.join(", "))),
                )
                .await?;
                TestResult {
                    ok: false,
                    message: if missing.is_empty() {
                        "incomplete: a key secret or an endpoint is missing".into()
                    } else {
                        format!("missing: {}", missing.join(", "))
                    },
                }
            } else {
                let message = probe(&state, kind, &config).await;
                let ok = message.is_none();
                integrations::set_status(
                    tx.conn(),
                    kind,
                    if ok { "connected" } else { "error" },
                    message.as_deref(),
                )
                .await?;
                TestResult {
                    ok,
                    message: message.unwrap_or_else(|| accepted_message(&state).into()),
                }
            }
        }
    };
    tx.commit().await?;
    Ok(Json(result))
}

/// Bring the people list in line with the HR system now. The same run happens once a day.
async fn sync(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(kind): Path<String>,
) -> Result<Json<crate::services::hris::SyncReport>, ApiError> {
    use crate::services::hris::HrisError;
    let kind = parse_kind(&kind)?;
    if kind != IntegrationKind::HrisJisr {
        return Err(ApiError::UnprocessableEntity(format!(
            "{} has nothing to sync",
            kind.as_str()
        )));
    }
    match crate::services::hris::sync_jisr(&state, auth.tenant_id, Some(auth.user_id)).await {
        Ok(report) => Ok(Json(report)),
        Err(HrisError::Temporary(m)) => Err(ApiError::ServiceUnavailable(m)),
        Err(e) => Err(ApiError::UnprocessableEntity(e.to_string())),
    }
}

pub(crate) fn accepted_message(state: &AppState) -> &'static str {
    if state.is_development() {
        "saved (the live check is skipped on a development server)"
    } else {
        "the provider accepted these credentials"
    }
}

/// Live check that the saved credentials work, against the vendor itself; `None` means OK.
/// A development server skips it (its keys are placeholders).
pub(crate) async fn probe(
    state: &AppState,
    kind: IntegrationKind,
    config: &serde_json::Value,
) -> Option<String> {
    if state.is_development() {
        return None;
    }
    probe_live(&state.http, kind, config).await
}

pub(crate) async fn probe_live(
    http: &reqwest::Client,
    kind: IntegrationKind,
    config: &serde_json::Value,
) -> Option<String> {
    let empty = serde_json::Map::new();
    let map = config.as_object().unwrap_or(&empty);
    let get = |k: &str| {
        config
            .get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let base = |default: &str| {
        let b = get("base_url");
        if b.is_empty() {
            default.to_string()
        } else {
            b.trim_end_matches('/').to_string()
        }
    };
    let vendor = crate::services::ai::vendor(kind.as_str(), map);
    // Statuses that prove the key was accepted, besides 2xx.
    let mut also_ok: &[u16] = &[];
    let req = match (kind, vendor.as_str()) {
        (IntegrationKind::AiClaude, _) => http
            .get("https://api.anthropic.com/v1/models")
            .header("x-api-key", get("api_key"))
            .header("anthropic-version", "2023-06-01"),
        (IntegrationKind::AiMuse, _) => http
            .get(format!("{}/models", base("https://api.meta.ai/v1")))
            .bearer_auth(get("api_key")),
        (IntegrationKind::AiTypesafe, _) => http
            .get(format!("{}/v1/models", base("https://api.typesafe.ai")))
            .bearer_auth(get("api_key")),
        (IntegrationKind::Whatsapp, _) => http
            .get(format!(
                "{}/{}",
                base("https://graph.facebook.com/v21.0"),
                get("phone_number_id")
            ))
            .bearer_auth(get("access_token")),
        (IntegrationKind::AiHiggsfield, "higgsfield") => {
            // Higgsfield has no account endpoint: ask for a request that cannot exist. A good key
            // answers 404, a bad one 401.
            also_ok = &[404];
            let key = get("api_key");
            let credentials = if key.contains(':') {
                key
            } else {
                format!("{key}:{}", get("secret"))
            };
            http.get(format!(
                "{}/requests/00000000-0000-4000-8000-000000000000/status",
                base("https://api.higgsfield.ai")
            ))
            .header("authorization", format!("Key {credentials}"))
        }
        (IntegrationKind::Voice, "elevenlabs") => {
            let voice = get("default_voice");
            let url = if voice.is_empty() {
                format!("{}/v1/voices", base("https://api.elevenlabs.io"))
            } else {
                // Also proves the default voice exists for this account.
                format!("{}/v1/voices/{voice}", base("https://api.elevenlabs.io"))
            };
            http.get(url).header("xi-api-key", get("api_key"))
        }
        (IntegrationKind::Asr, "openai") => http
            .get(format!("{}/models", base("https://api.openai.com/v1")))
            .bearer_auth(get("api_key")),
        (IntegrationKind::AiHiggsfield | IntegrationKind::Voice | IntegrationKind::Asr, _) => {
            // A custom bridge: it must answer its health check with the key.
            http.get(format!("{}/health", base("")))
                .bearer_auth(get("api_key"))
        }
        (IntegrationKind::Push, _) => {
            return match crate::services::push::Fcm::from_config(http.clone(), map) {
                Ok(fcm) => fcm.check().await.err().map(|e| e.to_string()),
                Err(e) => Some(e.to_string()),
            };
        }
        (IntegrationKind::Payments, _) => {
            return match crate::services::payments::Moyasar::from_config(http.clone(), map) {
                Ok(m) => m.check().await.err().map(|e| e.to_string()),
                Err(e) => Some(e.to_string()),
            };
        }
        (IntegrationKind::HrisJisr, _) => {
            return match crate::services::hris::Jisr::from_config(http.clone(), map) {
                Ok(j) => j.check().await.err().map(|e| e.to_string()),
                Err(e) => Some(e.to_string()),
            };
        }
        (IntegrationKind::SsoEntra, _) => {
            // A client-credentials sign-in proves the directory, the client ID and the secret,
            // which are exactly what the sign-in flow uses.
            return match crate::services::microsoft::Graph::from_config(http.clone(), map) {
                Ok(g) => g.app_token().await.err().map(|e| e.to_string()),
                Err(e) => Some(e.to_string()),
            };
        }
        (IntegrationKind::Teams, _) => {
            return match crate::services::microsoft::Graph::from_config(http.clone(), map) {
                Ok(g) => g.check_directory().await.err().map(|e| e.to_string()),
                Err(e) => Some(e.to_string()),
            };
        }
        (IntegrationKind::AiVeo, _) => {
            // Sign in as the service account, then ask Google Cloud for the model: that proves
            // the key, the project's access to Vertex AI and the model name in one call.
            let client = match crate::services::push::Fcm::from_config(http.clone(), map) {
                Ok(c) => c.with_scope(crate::services::veo::SCOPE),
                Err(e) => return Some(e.to_string()),
            };
            let token = match client.access_token().await {
                Ok(t) => t,
                Err(e) => return Some(e.to_string()),
            };
            also_ok = &[];
            let location = crate::services::veo::location(map);
            let model = crate::services::veo::model(map);
            http.get(format!(
                "{}/v1/publishers/google/models/{model}",
                crate::services::veo::base_url(map, &location)
            ))
            .bearer_auth(token)
        }
        (IntegrationKind::Storage, _) => {
            return match crate::services::storage::from_config(map) {
                Ok(s) => crate::services::storage::check(http, &s).await.err(),
                Err(e) => Some(e),
            };
        }
        (IntegrationKind::Email, _) => {
            return match crate::services::email::Smtp::from_config(map) {
                Ok(smtp) => smtp.check().await.err().map(|e| e.to_string()),
                Err(e) => Some(e.to_string()),
            };
        }
        _ => return Some("this integration is not available yet".into()),
    };
    match req.timeout(std::time::Duration::from_secs(15)).send().await {
        Ok(r) if r.status().is_success() || also_ok.contains(&r.status().as_u16()) => None,
        Ok(r) if matches!(r.status().as_u16(), 401 | 403) => {
            Some(format!("the key was refused ({})", r.status()))
        }
        Ok(r) if r.status().as_u16() == 404 => {
            Some("not found: check the ID (phone number, voice or endpoint)".into())
        }
        Ok(r) => Some(format!("provider answered {}", r.status())),
        Err(e) => Some(format!("provider unreachable: {e}")),
    }
}

// ---------------------------------------------------------------- AI: routing, access, usage

#[derive(serde::Serialize)]
struct AiOverview {
    routing: reelearn_domain::ai::AiRouting,
    /// What the platform includes: whether its keys may be used and this month's budget.
    plan: AiPlanView,
    providers: Vec<crate::services::ai::ProviderAccess>,
}

#[derive(serde::Serialize)]
struct AiPlanView {
    platform_keys: bool,
    allowed: Vec<String>,
    monthly_budget_usd: Option<f64>,
    /// Billed platform-key spend this month (markup included), in USD.
    spent_this_month_usd: f64,
}

async fn ai_overview(state: &AppState, tenant_id: Uuid) -> Result<AiOverview, ApiError> {
    let resolved = crate::services::ai::resolve(state, tenant_id).await?;
    let providers = crate::services::ai::access(state, tenant_id).await?;
    Ok(AiOverview {
        routing: resolved.routing.clone(),
        plan: AiPlanView {
            platform_keys: resolved.plan.platform_keys,
            allowed: resolved.plan.allowed.clone(),
            monthly_budget_usd: resolved.plan.monthly_budget_usd,
            spent_this_month_usd: resolved.plan.billable(resolved.platform_spend_this_month),
        },
        providers,
    })
}

async fn ai_get(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<AiOverview>, ApiError> {
    Ok(Json(ai_overview(&state, auth.tenant_id).await?))
}

async fn ai_put(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<reelearn_domain::ai::AiRouting>,
) -> Result<Json<AiOverview>, ApiError> {
    if body.review_threshold > 100 {
        return Err(ApiError::field("review_threshold", "must be 0 to 100"));
    }
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let tenant = reelearn_db::repos::tenants::get(tx.conn(), auth.tenant_id).await?;
    let mut settings = reelearn_db::settings::TenantSettings::from_json(&tenant.settings);
    let before = settings.ai.clone();
    settings.ai = body.sanitized();
    reelearn_db::repos::tenants::update(
        tx.conn(),
        auth.tenant_id,
        reelearn_db::repos::tenants::TenantPatch {
            settings: Some(serde_json::to_value(&settings).map_err(ApiError::internal)?),
            ..Default::default()
        },
    )
    .await?;
    record_audit(
        &mut tx,
        auth.user_id,
        "ai.routing.update",
        "tenant",
        Some(auth.tenant_id),
        Some(serde_json::json!({ "before": before, "after": settings.ai })),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(ai_overview(&state, auth.tenant_id).await?))
}

#[derive(Deserialize)]
struct UsageQuery {
    /// `YYYY-MM`; this month when absent.
    month: Option<String>,
}

pub(crate) fn month_window(
    month: Option<&str>,
) -> Result<(chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>), ApiError> {
    use crate::services::ai::{month_start, next_month_start};
    use chrono::TimeZone;
    let start = match month {
        None => month_start(chrono::Utc::now()),
        Some(m) => {
            let (y, mo) = m
                .split_once('-')
                .and_then(|(y, mo)| Some((y.parse::<i32>().ok()?, mo.parse::<u32>().ok()?)))
                .ok_or_else(|| ApiError::field("month", "must be YYYY-MM"))?;
            chrono::Utc
                .with_ymd_and_hms(y, mo, 1, 0, 0, 0)
                .single()
                .ok_or_else(|| ApiError::field("month", "must be YYYY-MM"))?
        }
    };
    Ok((start, next_month_start(start)))
}

#[derive(serde::Serialize)]
struct UsageLine {
    provider: String,
    capability: String,
    key_source: String,
    calls: i64,
    failed: i64,
    input_tokens: i64,
    output_tokens: i64,
    units: i64,
    cost_usd: Option<f64>,
}

#[derive(serde::Serialize)]
struct UsageDay {
    day: chrono::NaiveDate,
    calls: i64,
    cost_usd: Option<f64>,
}

#[derive(serde::Serialize)]
struct AiUsage {
    from: chrono::DateTime<chrono::Utc>,
    to: chrono::DateTime<chrono::Utc>,
    lines: Vec<UsageLine>,
    days: Vec<UsageDay>,
    /// Platform-key cost with the plan's markup: what the platform bills the company.
    platform_billable_usd: f64,
    /// Cost of calls on the company's own keys, as priced (paid directly to the vendors).
    company_cost_usd: f64,
}

async fn ai_usage(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<UsageQuery>,
) -> Result<Json<AiUsage>, ApiError> {
    use reelearn_db::repos::ai as repo;
    let (from, to) = month_window(q.month.as_deref())?;
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let plan = repo::plan(tx.conn(), auth.tenant_id).await?;
    let lines = repo::usage_summary(tx.conn(), from, to).await?;
    let days = repo::usage_daily(tx.conn(), from, to).await?;
    tx.commit().await?;
    let sum = |src: &str| {
        lines
            .iter()
            .filter(|l| l.key_source == src)
            .filter_map(|l| l.cost_usd)
            .sum::<f64>()
    };
    Ok(Json(AiUsage {
        from,
        to,
        platform_billable_usd: plan.billable(sum("platform")),
        company_cost_usd: sum("company"),
        lines: lines
            .into_iter()
            .map(|l| UsageLine {
                provider: l.provider,
                capability: l.capability,
                key_source: l.key_source,
                calls: l.calls,
                failed: l.failed,
                input_tokens: l.input_tokens,
                output_tokens: l.output_tokens,
                units: l.units,
                cost_usd: l.cost_usd,
            })
            .collect(),
        days: days
            .into_iter()
            .map(|d| UsageDay {
                day: d.day,
                calls: d.calls,
                cost_usd: d.cost_usd,
            })
            .collect(),
    }))
}

#[derive(Deserialize)]
struct AuditQuery {
    entity: Option<String>,
    entity_id: Option<Uuid>,
    #[serde(flatten)]
    page: PageQuery,
}

async fn audit_list(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<AuditQuery>,
) -> Result<Json<Page<AuditEntry>>, ApiError> {
    let (cursor, limit) = page_params(&q.page)?;
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let rows = audit::list(tx.conn(), q.entity.as_deref(), q.entity_id, cursor, limit).await?;
    tx.commit().await?;
    let (rows, next) = page(rows, limit, |r| Cursor { ts: r.at, id: r.id });
    let items = rows
        .into_iter()
        .map(|r| AuditEntry {
            id: r.id,
            actor: r.actor_id.map(|id| AuditActor {
                id,
                full_name: r.actor_name.clone().unwrap_or_default(),
            }),
            action: r.action,
            entity: r.entity,
            entity_id: r.entity_id,
            diff: r.diff,
            at: r.at,
        })
        .collect();
    Ok(Json(Page {
        items,
        next_cursor: next,
    }))
}

// ---------------------------------------------------------------- narration voices

#[derive(Debug, serde::Serialize, PartialEq)]
struct Voice {
    /// What the studio sends back as `presenter.voice_id`.
    id: String,
    name: String,
    language: Option<String>,
}

#[derive(serde::Serialize)]
struct Voices {
    /// The voice vendor in use (`elevenlabs`, `custom`, `demo`), or null when there is none.
    provider: Option<String>,
    /// Used when a reel names no voice.
    default_voice: Option<String>,
    voices: Vec<Voice>,
    /// Why the list is short or empty, when the vendor could not be asked.
    note: Option<String>,
}

/// ElevenLabs `GET /v1/voices`: `{ voices: [{ voice_id, name, labels: { language } }] }`.
fn voices_from_elevenlabs(v: &serde_json::Value) -> Vec<Voice> {
    v["voices"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some(Voice {
                        id: x["voice_id"].as_str()?.to_string(),
                        name: x["name"].as_str().unwrap_or("Voice").trim().to_string(),
                        language: x["labels"]["language"].as_str().map(str::to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The narration voices this company can use: the ones in its voice account (its own key, else
/// the platform's). The studio's voice pickers are filled from this, so a reel never asks the
/// vendor for a voice it does not have.
async fn voices(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Voices>, ApiError> {
    if state.is_development() {
        // The development voice provider accepts any id; these match the demo presenters.
        let demo = [
            ("layla-ar-sa", "Layla", "ar"),
            ("faris-ar-sa", "Faris", "ar"),
            ("maya-en-gb", "Maya", "en"),
        ];
        return Ok(Json(Voices {
            provider: Some("demo".into()),
            default_voice: Some("layla-ar-sa".into()),
            voices: demo
                .iter()
                .map(|(id, name, lang)| Voice {
                    id: (*id).into(),
                    name: (*name).into(),
                    language: Some((*lang).into()),
                })
                .collect(),
            note: None,
        }));
    }
    let resolved = crate::services::ai::resolve(&state, auth.tenant_id).await?;
    let cred = match resolved.get("voice") {
        Ok(c) => c,
        Err(e) => {
            return Ok(Json(Voices {
                provider: None,
                default_voice: None,
                voices: Vec::new(),
                note: Some(e.message),
            }))
        }
    };
    let vendor = crate::services::ai::vendor("voice", &cred.config);
    let default_voice = cred.config_str("default_voice");
    let only_default = |note: Option<String>| Voices {
        provider: Some(vendor.clone()),
        default_voice: default_voice.clone(),
        voices: default_voice
            .iter()
            .map(|id| Voice {
                id: id.clone(),
                name: id.clone(),
                language: None,
            })
            .collect(),
        note,
    };
    if vendor != "elevenlabs" {
        return Ok(Json(only_default(None)));
    }
    let url = format!(
        "{}/v1/voices",
        cred.base_url("https://api.elevenlabs.io")
            .trim_end_matches('/')
    );
    let answer = state
        .http
        .get(url)
        .header("xi-api-key", cred.secret("api_key"))
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await;
    let list = match answer {
        Ok(r) if r.status().is_success() => r
            .json::<serde_json::Value>()
            .await
            .map(|v| voices_from_elevenlabs(&v))
            .map_err(|e| format!("the voice list could not be read: {e}")),
        Ok(r) => Err(format!("the voice provider answered {}", r.status())),
        Err(e) => Err(format!("the voice provider is unreachable: {e}")),
    };
    Ok(Json(match list {
        Ok(voices) => Voices {
            provider: Some(vendor),
            default_voice,
            voices,
            note: None,
        },
        Err(note) => only_default(Some(note)),
    }))
}

#[cfg(test)]
mod voice_tests {
    use super::*;

    #[test]
    fn elevenlabs_voices_keep_id_name_and_language() {
        let v = serde_json::json!({ "voices": [
            { "voice_id": "EXAVITQu4vr4xnSDxMaL", "name": " Sarah ", "labels": { "language": "en", "accent": "american" } },
            { "voice_id": "abc", "name": "Layla" },
            { "name": "no id" }
        ] });
        let voices = voices_from_elevenlabs(&v);
        assert_eq!(voices.len(), 2);
        assert_eq!(voices[0].name, "Sarah");
        assert_eq!(voices[0].language.as_deref(), Some("en"));
        assert_eq!(voices[1].language, None);
        assert!(voices_from_elevenlabs(&serde_json::json!({})).is_empty());
    }
}
