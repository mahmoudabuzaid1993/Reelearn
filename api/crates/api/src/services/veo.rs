//! Settings shared by the Veo connection test and the worker's Veo adapter.
//!
//! Google closed the API-key route to Veo in the Gemini API during 2026; Veo is reached through
//! Google Cloud (Vertex AI) with a service account, the same kind of key push notifications use.

use serde_json::{Map, Value};

pub const SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform";
pub const DEFAULT_LOCATION: &str = "us-central1";
pub const DEFAULT_MODEL: &str = "veo-3.1-fast-generate-001";

fn text(config: &Map<String, Value>, key: &str) -> Option<String> {
    config
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn location(config: &Map<String, Value>) -> String {
    text(config, "location").unwrap_or_else(|| DEFAULT_LOCATION.to_string())
}

pub fn model(config: &Map<String, Value>) -> String {
    text(config, "model").unwrap_or_else(|| DEFAULT_MODEL.to_string())
}

/// `https://<location>-aiplatform.googleapis.com`, unless `base_url` points somewhere else.
pub fn base_url(config: &Map<String, Value>, location: &str) -> String {
    text(config, "base_url")
        .map(|b| b.trim_end_matches('/').to_string())
        .unwrap_or_else(|| format!("https://{location}-aiplatform.googleapis.com"))
}
