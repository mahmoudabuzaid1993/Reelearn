//! HR system sync: the company's employee list in Jisr becomes its people list here.
//!
//! Once a day (and whenever an admin presses "Sync now") active employees are created or
//! updated, and employees Jisr reports as inactive are deactivated. The rules:
//!
//! - A person is matched by their Jisr ID, then employee number, then work e-mail, then phone.
//! - HR owns the name, employee number, job title, location and line manager. Roles, language,
//!   delivery settings and groups a company set here are never overwritten.
//! - An e-mail or phone is filled in when the person has none; an existing one is left alone.
//! - Only people who came from Jisr are deactivated, and never an admin.
//! - An empty answer from Jisr changes nothing: a failed call must not empty a company.
//!
//! Jisr's endpoints are documented behind its own login; the paths and field names here follow
//! its help-centre description and published third-party connectors (`docs/ai-providers.md`).
//! Both addresses exist and refuse made-up credentials with 401 and `{"success":false,"error":…}`
//! (checked 2026-12-26); the employee fields are unconfirmed until a real account is connected.

use crate::state::AppState;
use reelearn_db::repos::{audit, groups, hris, integrations, tenants, users};
use reelearn_domain::{phone, Channel, DeliverySlot, IntegrationKind, Role, UserStatus};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use uuid::Uuid;

pub const JISR_BASE_URL: &str = "https://apis.jisr.net/api";
pub const SOURCE_JISR: &str = "jisr";
/// Jisr returns at most 100 people a page; this is a guard against a paging loop.
const MAX_PAGES: u32 = 500;

#[derive(Debug, thiserror::Error)]
pub enum HrisError {
    #[error("{0}")]
    Config(String),
    #[error("{0}")]
    Rejected(String),
    #[error("{0}")]
    Temporary(String),
}

fn text(config: &Map<String, Value>, key: &str) -> Option<String> {
    config
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn short(s: &str) -> String {
    s.chars().take(300).collect()
}

/// One employee as the sync needs them, whatever HR system they came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Employee {
    pub id: String,
    pub employee_no: Option<String>,
    pub name_en: Option<String>,
    pub name_ar: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub job_title: Option<String>,
    pub department: Option<String>,
    pub location: Option<String>,
    pub manager_id: Option<String>,
    pub active: bool,
}

fn s(v: &Value) -> Option<String> {
    match v {
        Value::String(x) => Some(x.trim().to_string()).filter(|x| !x.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A Jisr employee record. Names of departments, titles and locations come in both languages.
pub fn employee_from_jisr(v: &Value, arabic_first: bool) -> Option<Employee> {
    let both = |o: &Value, en: &str, ar: &str| {
        let (first, second) = if arabic_first { (ar, en) } else { (en, ar) };
        s(&o[first]).or_else(|| s(&o[second]))
    };
    let status = s(&v["status"]).map(|x| x.to_ascii_lowercase());
    Some(Employee {
        id: s(&v["id"])?,
        employee_no: s(&v["code"]),
        name_en: s(&v["full_name_en"]),
        name_ar: s(&v["full_name_ar"]),
        email: s(&v["email"])
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| e.contains('@')),
        phone: s(&v["telephone"]),
        job_title: both(&v["job_title"], "name_en", "name_ar"),
        department: both(&v["department"], "name_en", "name_ar"),
        location: both(&v["location"], "address_en", "address_ar"),
        manager_id: s(&v["line_manager"]["id"]),
        active: v["is_active"]
            .as_bool()
            .unwrap_or(status.as_deref() != Some("inactive")),
    })
}

pub struct Jisr {
    http: reqwest::Client,
    base_url: String,
    slug: String,
    api_key: String,
    secret: String,
}

impl Jisr {
    pub fn from_config(
        http: reqwest::Client,
        config: &Map<String, Value>,
    ) -> Result<Jisr, HrisError> {
        let need = |k: &str, what: &str| {
            text(config, k).ok_or_else(|| HrisError::Config(format!("{k} is missing: {what}")))
        };
        let slug = need(
            "slug",
            "the first part of your Jisr address, as in <slug>.jisr.net",
        )?;
        // Companies on Jisr's Saudi-hosted domain use its Saudi API host.
        let default = if slug.ends_with(".jisr.net.sa") {
            "https://api.jisr.net.sa/api"
        } else {
            JISR_BASE_URL
        };
        let slug = slug
            .trim_start_matches("https://")
            .trim_end_matches('/')
            .trim_end_matches(".jisr.net.sa")
            .trim_end_matches(".jisr.net")
            .to_string();
        Ok(Jisr {
            http,
            base_url: text(config, "base_url")
                .map(|b| b.trim_end_matches('/').to_string())
                .unwrap_or_else(|| default.to_string()),
            slug,
            api_key: need("api_key", "generate one in Jisr under Settings → API Keys")?,
            secret: need("secret", "shown once in Jisr when the API key is generated")?,
        })
    }

    async fn read(resp: Result<reqwest::Response, reqwest::Error>) -> Result<Value, HrisError> {
        let resp = resp.map_err(|e| HrisError::Temporary(format!("Jisr unreachable: {e}")))?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        let said = parsed["message"]
            .as_str()
            .or_else(|| parsed["error"].as_str())
            .map(str::to_string)
            .unwrap_or_else(|| short(&body));
        if status.is_server_error() || status.as_u16() == 429 {
            return Err(HrisError::Temporary(format!(
                "Jisr answered {status}: {said}"
            )));
        }
        if !status.is_success() || parsed["success"].as_bool() == Some(false) {
            return Err(HrisError::Rejected(match status.as_u16() {
                401 => format!("Jisr refused the sign-in: {said}. Check the company address (slug), the API key and the secret."),
                403 => format!("Jisr refused the request: this API key is not allowed to read employees. Tick the employee APIs for the key in Jisr under Settings → API Keys. ({said})"),
                404 => format!("Jisr did not find this company or address: {said}"),
                _ => format!("Jisr answered {status}: {said}"),
            }));
        }
        Ok(parsed)
    }

    /// Exchange the key and secret for an access token.
    pub async fn token(&self) -> Result<String, HrisError> {
        let v = Self::read(
            self.http
                .post(format!("{}/openapi/v1/auth", self.base_url))
                .timeout(Duration::from_secs(20))
                .header("slug", &self.slug)
                .header("api-key", &self.api_key)
                .header("secret", &self.secret)
                .header("api-version", "1")
                .header("accept", "application/json")
                .send()
                .await,
        )
        .await?;
        let d = &v["data"];
        d.as_str()
            .or_else(|| d["access_token"].as_str())
            .or_else(|| d["token"].as_str())
            .or_else(|| d["Access-Token"].as_str())
            .map(str::to_string)
            .ok_or_else(|| {
                HrisError::Rejected("Jisr signed in but returned no access token".into())
            })
    }

    async fn page(
        &self,
        token: &str,
        status: &str,
        page: u32,
        rpp: u32,
    ) -> Result<Value, HrisError> {
        Self::read(
            self.http
                .get(format!("{}/openapi/v1/employees", self.base_url))
                .query(&[
                    ("page", page.to_string()),
                    ("rpp", rpp.to_string()),
                    ("status", status.to_string()),
                ])
                .timeout(Duration::from_secs(30))
                .header("Access-Token", token)
                .header("slug", &self.slug)
                .header("api-version", "1")
                .header("accept", "application/json")
                .send()
                .await,
        )
        .await
    }

    /// Proves the key signs in and may read employees.
    pub async fn check(&self) -> Result<(), HrisError> {
        let token = self.token().await?;
        self.page(&token, "active", 1, 1).await.map(|_| ())
    }

    /// Everyone with this status (`active` or `inactive`), across all pages.
    pub async fn employees(
        &self,
        status: &str,
        arabic_first: bool,
    ) -> Result<Vec<Employee>, HrisError> {
        let token = self.token().await?;
        let mut out = Vec::new();
        let mut page = 1u32;
        loop {
            let v = self.page(&token, status, page, 100).await?;
            let list = v["data"]["employees"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            out.extend(
                list.iter()
                    .filter_map(|e| employee_from_jisr(e, arabic_first)),
            );
            let next = v["data"]["pagination"]["next_page"]
                .as_u64()
                .map(|n| n as u32);
            match next {
                Some(n) if n > page && n <= MAX_PAGES && !list.is_empty() => page = n,
                _ => break,
            }
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Skipped {
    pub name: String,
    pub reason: String,
}

/// What one sync did.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct SyncReport {
    pub source: &'static str,
    /// Active employees the HR system returned.
    pub seen: usize,
    pub created: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub deactivated: usize,
    pub reactivated: usize,
    pub skipped: Vec<Skipped>,
}

fn display_name(e: &Employee, arabic_first: bool) -> Option<String> {
    if arabic_first {
        e.name_ar.clone().or_else(|| e.name_en.clone())
    } else {
        e.name_en.clone().or_else(|| e.name_ar.clone())
    }
}

/// Bring the people list in line with `active` and `inactive`. Runs inside the caller's
/// transaction, so a failure part-way leaves the list as it was.
pub async fn apply(
    tx: &mut reelearn_db::TenantTx,
    source: &'static str,
    default_language: &str,
    active: &[Employee],
    inactive: &[Employee],
) -> Result<SyncReport, reelearn_db::DbError> {
    let tenant_id = tx.tenant_id();
    let arabic_first = default_language == "ar";
    let mut report = SyncReport {
        source,
        seen: active.len(),
        ..Default::default()
    };
    if active.is_empty() {
        report.skipped.push(Skipped {
            name: String::new(),
            reason: "the HR system returned no active employees, so nothing was changed".into(),
        });
        return Ok(report);
    }
    let linked = hris::linked(tx.conn(), source).await?;
    let mut by_hris: HashMap<String, hris::Linked> =
        linked.into_iter().map(|l| (l.hris_id.clone(), l)).collect();
    let mut group_ids: HashMap<String, Uuid> = HashMap::new();
    let mut seen_ids = HashSet::new();

    for e in active {
        if !seen_ids.insert(e.id.clone()) {
            continue;
        }
        let Some(name) = display_name(e, arabic_first) else {
            report.skipped.push(Skipped {
                name: e.id.clone(),
                reason: "no name".into(),
            });
            continue;
        };
        let phone_e164 = e.phone.as_deref().and_then(|p| phone::normalize(p).ok());
        let existing = match by_hris.get(&e.id) {
            Some(l) => Some(users::get(tx.conn(), l.id).await?),
            None => {
                let mut found = None;
                if let Some(no) = &e.employee_no {
                    found = users::find_by_employee_no(tx.conn(), no).await?;
                }
                if found.is_none() {
                    if let Some(mail) = &e.email {
                        found = users::find_by_email(tx.conn(), mail).await?;
                    }
                }
                if found.is_none() {
                    if let Some(p) = &phone_e164 {
                        found = users::find_by_phone(tx.conn(), p).await?;
                    }
                }
                found
            }
        };
        let user_id = match existing {
            Some(u) => {
                // Contact details are only filled in, and only when nobody else has them.
                let mut email = None;
                if u.email.is_none() {
                    if let Some(mail) = &e.email {
                        if users::find_by_email(tx.conn(), mail).await?.is_none() {
                            email = Some(mail.clone());
                        }
                    }
                }
                let mut phone_new = None;
                if u.phone_e164.is_none() {
                    if let Some(p) = &phone_e164 {
                        if users::find_by_phone(tx.conn(), p).await?.is_none() {
                            phone_new = Some(p.clone());
                        }
                    }
                }
                let mut employee_no = None;
                if u.employee_no != e.employee_no {
                    if let Some(no) = &e.employee_no {
                        if users::find_by_employee_no(tx.conn(), no).await?.is_none() {
                            employee_no = Some(no.clone());
                        }
                    }
                }
                let back = u.status == UserStatus::Deactivated && by_hris.contains_key(&e.id);
                let changed = u.full_name != name
                    || (e.job_title.is_some() && u.job_title != e.job_title)
                    || (e.location.is_some() && u.location != e.location)
                    || email.is_some()
                    || phone_new.is_some()
                    || employee_no.is_some()
                    || back;
                if changed {
                    users::update(
                        tx.conn(),
                        u.id,
                        users::UserUpdate {
                            full_name: Some(name.clone()),
                            job_title: e.job_title.clone(),
                            location: e.location.clone(),
                            email,
                            phone_e164: phone_new,
                            employee_no,
                            // Someone HR brought back signs in again as an invited person.
                            status: back.then_some(UserStatus::Invited),
                            ..Default::default()
                        },
                    )
                    .await?;
                    if back {
                        report.reactivated += 1;
                    } else {
                        report.updated += 1;
                    }
                } else {
                    report.unchanged += 1;
                }
                if !by_hris.contains_key(&e.id) {
                    hris::link(tx.conn(), u.id, source, &e.id).await?;
                }
                u.id
            }
            None => {
                if e.email.is_none() && phone_e164.is_none() {
                    report.skipped.push(Skipped {
                        name,
                        reason:
                            "no work e-mail and no usable phone number, so they could not sign in"
                                .into(),
                    });
                    continue;
                }
                let created = users::create(
                    tx.conn(),
                    tenant_id,
                    users::NewUser {
                        role: Role::Learner,
                        status: UserStatus::Invited,
                        full_name: &name,
                        phone_e164: phone_e164.as_deref(),
                        email: e.email.as_deref(),
                        employee_no: e.employee_no.as_deref(),
                        preferred_language: default_language,
                        ui_language: default_language,
                        manager_id: None,
                        location: e.location.as_deref(),
                        job_title: e.job_title.as_deref(),
                        delivery_channel: Channel::App,
                        delivery_slot: DeliverySlot::ShiftStart,
                    },
                )
                .await?;
                hris::link(tx.conn(), created.id, source, &e.id).await?;
                report.created += 1;
                created.id
            }
        };
        by_hris.entry(e.id.clone()).or_insert(hris::Linked {
            id: user_id,
            hris_id: e.id.clone(),
            status: UserStatus::Invited,
            role: Role::Learner,
        });
        // The department becomes a group the company can assign topics to. Membership is only
        // ever added, so groups arranged by hand stay as they are.
        if let Some(dept) = e.department.as_deref().filter(|d| !d.is_empty()) {
            let group_id = match group_ids.get(dept) {
                Some(id) => *id,
                None => {
                    let id = match groups::find_by_name(tx.conn(), dept).await? {
                        Some(g) => g.id,
                        None => {
                            groups::create(tx.conn(), tenant_id, dept, "department")
                                .await?
                                .id
                        }
                    };
                    group_ids.insert(dept.to_string(), id);
                    id
                }
            };
            users::add_to_group(tx.conn(), tenant_id, user_id, group_id).await?;
        }
    }

    // Line managers, once everyone exists.
    for e in active {
        let (Some(me), Some(boss)) = (
            by_hris.get(&e.id).map(|l| l.id),
            e.manager_id
                .as_ref()
                .and_then(|m| by_hris.get(m))
                .map(|l| l.id),
        ) else {
            continue;
        };
        if me == boss {
            continue;
        }
        let u = users::get(tx.conn(), me).await?;
        if u.manager_id != Some(boss) {
            users::update(
                tx.conn(),
                me,
                users::UserUpdate {
                    manager_id: Some(Some(boss)),
                    ..Default::default()
                },
            )
            .await?;
        }
    }

    // Leavers: only people who came from this HR system, only when it says so, never an admin.
    for e in inactive {
        if seen_ids.contains(&e.id) {
            continue;
        }
        let Some(l) = by_hris.get(&e.id) else {
            continue;
        };
        if l.role == Role::Admin || l.status == UserStatus::Deactivated {
            continue;
        }
        users::update(
            tx.conn(),
            l.id,
            users::UserUpdate {
                status: Some(UserStatus::Deactivated),
                ..Default::default()
            },
        )
        .await?;
        report.deactivated += 1;
    }
    Ok(report)
}

/// Run a Jisr sync for one company now. `actor` is the admin who pressed the button, or `None`
/// for the daily run.
pub async fn sync_jisr(
    state: &AppState,
    tenant_id: Uuid,
    actor: Option<Uuid>,
) -> Result<SyncReport, HrisError> {
    let db = |e: reelearn_db::DbError| HrisError::Temporary(e.to_string());
    let (config, language) = {
        let mut tx = state.db.tenant_tx(tenant_id).await.map_err(db)?;
        let row = integrations::find(tx.conn(), IntegrationKind::HrisJisr)
            .await
            .map_err(db)?;
        let tenant = tenants::get(tx.conn(), tenant_id).await.map_err(db)?;
        tx.commit().await.map_err(db)?;
        let config = row
            .and_then(|r| r.config_enc)
            .and_then(|b| state.secrets.decrypt_json(&b).ok())
            .and_then(|v| v.as_object().cloned())
            .ok_or_else(|| HrisError::Config("Jisr is not connected".into()))?;
        (config, tenant.default_language)
    };
    let jisr = Jisr::from_config(state.http.clone(), &config)?;
    let arabic_first = language == "ar";
    let outcome = async {
        let active = jisr.employees("active", arabic_first).await?;
        let inactive = jisr.employees("inactive", arabic_first).await?;
        let mut tx = state.db.tenant_tx(tenant_id).await.map_err(db)?;
        let report = apply(&mut tx, SOURCE_JISR, &language, &active, &inactive)
            .await
            .map_err(db)?;
        audit::record(
            tx.conn(),
            tenant_id,
            actor,
            "hris.sync",
            "integration",
            None,
            Some(serde_json::json!({
                "source": SOURCE_JISR, "seen": report.seen, "created": report.created,
                "updated": report.updated, "deactivated": report.deactivated,
                "reactivated": report.reactivated, "skipped": report.skipped.len(),
            })),
            None,
        )
        .await
        .map_err(db)?;
        integrations::set_status(tx.conn(), IntegrationKind::HrisJisr, "connected", None)
            .await
            .map_err(db)?;
        tx.commit().await.map_err(db)?;
        Ok::<_, HrisError>(report)
    }
    .await;
    if let Err(e) = &outcome {
        // A hiccup at Jisr is retried tomorrow; a refusal is shown on the integration.
        if !matches!(e, HrisError::Temporary(_)) {
            if let Ok(mut tx) = state.db.tenant_tx(tenant_id).await {
                let _ = integrations::set_status(
                    tx.conn(),
                    IntegrationKind::HrisJisr,
                    "error",
                    Some(&e.to_string()),
                )
                .await;
                let _ = tx.commit().await;
            }
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_jisr_record_is_read_in_the_company_language() {
        let v = json!({
            "id": "bab6cd98", "code": 165, "full_name_en": "Veenu George", "full_name_ar": "فينو جورج",
            "telephone": "0501234567", "email": "Veenu@Acme.sa", "is_active": true, "status": "active",
            "line_manager": { "id": "8b5f", "name": "Majed" },
            "job_title": { "id": 1, "name_en": "Cashier", "name_ar": "أمين صندوق" },
            "department": { "id": 2, "name_en": "Stores", "name_ar": "المتاجر" },
            "location": { "id": 3, "address_en": "Riyadh", "address_ar": "الرياض" }
        });
        let en = employee_from_jisr(&v, false).unwrap();
        assert_eq!(en.employee_no.as_deref(), Some("165"));
        assert_eq!(en.email.as_deref(), Some("veenu@acme.sa"));
        assert_eq!(en.job_title.as_deref(), Some("Cashier"));
        assert_eq!(en.manager_id.as_deref(), Some("8b5f"));
        assert!(en.active);
        let ar = employee_from_jisr(&v, true).unwrap();
        assert_eq!(ar.department.as_deref(), Some("المتاجر"));
        assert_eq!(display_name(&ar, true).as_deref(), Some("فينو جورج"));
        assert_eq!(display_name(&en, false).as_deref(), Some("Veenu George"));
        // No ID, no person; a status alone decides when the flag is missing.
        assert!(employee_from_jisr(&json!({ "code": 1 }), false).is_none());
        assert!(
            !employee_from_jisr(&json!({ "id": "x", "status": "inactive" }), false)
                .unwrap()
                .active
        );
    }

    #[test]
    fn the_address_may_be_pasted_whole() {
        let http = reqwest::Client::new();
        let cfg = |slug: &str| {
            json!({ "slug": slug, "api_key": "k", "secret": "s" })
                .as_object()
                .cloned()
                .unwrap()
        };
        let j = Jisr::from_config(http.clone(), &cfg("https://acme.jisr.net/")).unwrap();
        assert_eq!(j.slug, "acme");
        assert_eq!(j.base_url, JISR_BASE_URL);
        let j = Jisr::from_config(http.clone(), &cfg("acme.jisr.net.sa")).unwrap();
        assert_eq!(j.slug, "acme");
        assert_eq!(j.base_url, "https://api.jisr.net.sa/api");
        let e = Jisr::from_config(
            http,
            &json!({ "api_key": "k" }).as_object().cloned().unwrap(),
        )
        .err()
        .unwrap();
        assert!(e.to_string().contains("slug"));
    }
}
