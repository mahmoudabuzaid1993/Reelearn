//! Online payment for topic packs through Moyasar's hosted invoices.
//!
//! The platform never sees a card: it creates an invoice, sends the buyer to Moyasar's page,
//! and afterwards asks Moyasar what happened. A callback, a webhook or the buyer's return are
//! only reasons to ask; none of them is trusted for the answer.

use serde_json::{json, Map, Value};
use std::time::Duration;

pub const MOYASAR_BASE_URL: &str = "https://api.moyasar.com/v1";
pub const DEFAULT_VAT_PERCENT: f64 = 15.0;

#[derive(Debug, thiserror::Error)]
pub enum PaymentError {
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

/// VAT rate from the payment settings (a number or a numeric string), 15% when unset.
pub fn vat_percent(config: &Map<String, Value>) -> f64 {
    config
        .get("vat_percent")
        .and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        })
        .filter(|p| (0.0..=100.0).contains(p))
        .unwrap_or(DEFAULT_VAT_PERCENT)
}

/// VAT on a price, rounded to the smallest unit.
pub fn vat_on(amount: i32, percent: f64) -> i32 {
    (f64::from(amount) * percent / 100.0).round() as i32
}

pub fn bank_details(config: &Map<String, Value>) -> Option<String> {
    text(config, "bank_details")
}

pub fn webhook_secret(config: &Map<String, Value>) -> Option<String> {
    text(config, "webhook_secret")
}

/// A Moyasar invoice as far as settling an order needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invoice {
    pub id: String,
    pub status: String,
    pub amount: i64,
    pub currency: String,
    pub url: Option<String>,
    /// The payment that settled it, when Moyasar lists one.
    pub paid_payment: Option<String>,
    /// Whether Moyasar listed payments at all.
    pub lists_payments: bool,
}

impl Invoice {
    fn from(v: &Value) -> Option<Invoice> {
        let payments = v["payments"].as_array();
        Some(Invoice {
            id: v["id"].as_str()?.to_string(),
            status: v["status"].as_str().unwrap_or("").to_string(),
            amount: v["amount"].as_i64().unwrap_or(-1),
            currency: v["currency"].as_str().unwrap_or("").to_string(),
            url: v["url"].as_str().map(str::to_string),
            paid_payment: payments.and_then(|ps| {
                ps.iter()
                    .find(|p| p["status"].as_str() == Some("paid"))
                    .and_then(|p| p["id"].as_str().map(str::to_string))
            }),
            lists_payments: payments.is_some_and(|ps| !ps.is_empty()),
        })
    }

    /// Paid in full, in the right currency. When Moyasar lists the invoice's payments, one of
    /// them must itself be paid.
    pub fn settles(&self, total: i32, currency: &str) -> bool {
        self.status == "paid"
            && self.amount == i64::from(total)
            && self.currency.eq_ignore_ascii_case(currency)
            && (!self.lists_payments || self.paid_payment.is_some())
    }

    /// No payment can arrive on it any more.
    pub fn is_dead(&self) -> bool {
        matches!(
            self.status.as_str(),
            "expired" | "canceled" | "voided" | "failed"
        )
    }
}

pub struct NewInvoice<'a> {
    pub amount: i32,
    pub currency: &'a str,
    pub description: &'a str,
    pub callback_url: &'a str,
    pub success_url: &'a str,
    pub back_url: &'a str,
    pub metadata: Value,
}

pub struct Moyasar {
    http: reqwest::Client,
    base_url: String,
    secret_key: String,
}

impl Moyasar {
    pub fn from_config(
        http: reqwest::Client,
        config: &Map<String, Value>,
    ) -> Result<Moyasar, PaymentError> {
        Ok(Moyasar {
            http,
            base_url: text(config, "base_url")
                .map(|b| b.trim_end_matches('/').to_string())
                .unwrap_or_else(|| MOYASAR_BASE_URL.to_string()),
            secret_key: text(config, "secret_key").ok_or_else(|| {
                PaymentError::Config(
                    "secret_key is missing: the secret API key from the Moyasar dashboard".into(),
                )
            })?,
        })
    }

    /// Whether this is a test key, which takes no real money.
    pub fn is_test(&self) -> bool {
        self.secret_key.starts_with("sk_test_")
    }

    async fn read(resp: Result<reqwest::Response, reqwest::Error>) -> Result<Value, PaymentError> {
        let resp =
            resp.map_err(|e| PaymentError::Temporary(format!("Moyasar unreachable: {e}")))?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(parsed);
        }
        let said = parsed["message"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| body.chars().take(300).collect());
        if status.is_server_error() || status.as_u16() == 429 {
            return Err(PaymentError::Temporary(format!(
                "Moyasar answered {status}: {said}"
            )));
        }
        Err(PaymentError::Rejected(match status.as_u16() {
            401 => format!("Moyasar refused the secret key: {said}"),
            403 => format!("Moyasar refused the request: {said}. A live key only works from the server addresses allowed in the Moyasar dashboard."),
            _ => format!("Moyasar answered {status}: {said}"),
        }))
    }

    /// Proves the key is accepted.
    pub async fn check(&self) -> Result<(), PaymentError> {
        Self::read(
            self.http
                .get(format!("{}/invoices", self.base_url))
                .timeout(Duration::from_secs(20))
                .basic_auth(&self.secret_key, Some(""))
                .send()
                .await,
        )
        .await
        .map(|_| ())
    }

    pub async fn create_invoice(&self, inv: NewInvoice<'_>) -> Result<Invoice, PaymentError> {
        let v = Self::read(
            self.http
                .post(format!("{}/invoices", self.base_url))
                .timeout(Duration::from_secs(20))
                .basic_auth(&self.secret_key, Some(""))
                .json(&json!({
                    "amount": inv.amount,
                    "currency": inv.currency,
                    "description": inv.description,
                    "callback_url": inv.callback_url,
                    "success_url": inv.success_url,
                    "back_url": inv.back_url,
                    "metadata": inv.metadata,
                }))
                .send()
                .await,
        )
        .await?;
        let invoice = Invoice::from(&v)
            .ok_or_else(|| PaymentError::Rejected("Moyasar created no invoice".into()))?;
        if invoice.url.is_none() {
            return Err(PaymentError::Rejected(
                "Moyasar returned no payment page for the invoice".into(),
            ));
        }
        Ok(invoice)
    }

    pub async fn invoice(&self, id: &str) -> Result<Invoice, PaymentError> {
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(PaymentError::Rejected("not an invoice ID".into()));
        }
        let v = Self::read(
            self.http
                .get(format!("{}/invoices/{id}", self.base_url))
                .timeout(Duration::from_secs(20))
                .basic_auth(&self.secret_key, Some(""))
                .send()
                .await,
        )
        .await?;
        Invoice::from(&v)
            .ok_or_else(|| PaymentError::Rejected("Moyasar returned no invoice".into()))
    }

    /// Stop an unpaid invoice from being paid later. Best effort.
    pub async fn cancel_invoice(&self, id: &str) -> Result<(), PaymentError> {
        Self::read(
            self.http
                .put(format!("{}/invoices/{id}/cancel", self.base_url))
                .timeout(Duration::from_secs(20))
                .basic_auth(&self.secret_key, Some(""))
                .send()
                .await,
        )
        .await
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vat_is_fifteen_percent_unless_set() {
        let none = Map::new();
        assert_eq!(vat_percent(&none), 15.0);
        assert_eq!(vat_on(100_000, vat_percent(&none)), 15_000);
        let five = json!({ "vat_percent": "5" }).as_object().cloned().unwrap();
        assert_eq!(vat_on(9_999, vat_percent(&five)), 500);
        let bad = json!({ "vat_percent": "lots" })
            .as_object()
            .cloned()
            .unwrap();
        assert_eq!(vat_percent(&bad), 15.0);
    }

    #[test]
    fn only_a_full_payment_in_the_right_currency_settles() {
        let inv = |status: &str, amount: i64, payments: Value| {
            Invoice::from(&json!({ "id": "inv_1", "status": status, "amount": amount, "currency": "SAR", "payments": payments })).unwrap()
        };
        let paid = json!([{ "id": "pay_1", "status": "paid" }]);
        assert!(inv("paid", 11_500, paid.clone()).settles(11_500, "SAR"));
        assert!(inv("paid", 11_500, json!([])).settles(11_500, "sar"));
        assert!(!inv("paid", 11_500, paid.clone()).settles(11_500, "USD"));
        assert!(!inv("paid", 100, paid.clone()).settles(11_500, "SAR"));
        assert!(!inv("initiated", 11_500, paid).settles(11_500, "SAR"));
        assert!(!inv(
            "paid",
            11_500,
            json!([{ "id": "pay_2", "status": "failed" }])
        )
        .settles(11_500, "SAR"));
        assert!(inv("expired", 1, json!([])).is_dead());
    }
}
