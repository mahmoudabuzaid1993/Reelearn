//! Customer-owned storage: a company may keep its files in its own S3-compatible bucket.
//!
//! New files of that company go to its bucket; files written before it was connected stay in
//! the platform bucket and keep working. Every key carries the company id as its second path
//! segment (`reels/<tenant>/…`, `uploads/<tenant>/…`, `exports/<tenant>/…`), so a key alone
//! says whose bucket to look in.

use crate::s3::Storage;
use crate::state::AppState;
use reelearn_db::repos::integrations;
use reelearn_domain::IntegrationKind;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// How long a company's bucket settings are kept in memory before they are read again.
const SETTINGS_TTL: Duration = Duration::from_secs(60);
/// How long "this key lives in the company's bucket" is remembered.
const LOCATION_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);

type Entry = (Instant, Option<Arc<Storage>>);

/// Each company's own bucket, if it has one. Secrets stay in this process's memory only.
#[derive(Clone, Default)]
pub struct TenantStorages(Arc<Mutex<HashMap<Uuid, Entry>>>);

impl TenantStorages {
    fn get(&self, tenant: Uuid) -> Option<Option<Arc<Storage>>> {
        let map = self.0.lock().ok()?;
        let (at, s) = map.get(&tenant)?;
        (at.elapsed() < SETTINGS_TTL).then(|| s.clone())
    }

    fn put(&self, tenant: Uuid, s: Option<Arc<Storage>>) {
        if let Ok(mut map) = self.0.lock() {
            map.insert(tenant, (Instant::now(), s));
        }
    }

    /// Forget a company's settings, after they were saved.
    pub fn forget(&self, tenant: Uuid) {
        if let Ok(mut map) = self.0.lock() {
            map.remove(&tenant);
        }
    }
}

fn text(config: &Map<String, Value>, key: &str) -> String {
    config
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Build the client for a company's bucket from its saved settings.
///
/// `bucket`, `access_key` and `secret_key` are required. With no `endpoint` the bucket is on
/// AWS in `region` (default `us-east-1`); with one it is any S3-compatible store (MinIO,
/// Cloudflare R2, Wasabi, STC Cloud …), reached path-style unless `addressing` is `virtual`.
pub fn from_config(config: &Map<String, Value>) -> Result<Storage, String> {
    let bucket = text(config, "bucket");
    let access = text(config, "access_key");
    let secret = text(config, "secret_key");
    if bucket.is_empty() || access.is_empty() || secret.is_empty() {
        return Err("bucket, access_key and secret_key are required".into());
    }
    let region = match text(config, "region") {
        r if r.is_empty() => "us-east-1".to_string(),
        r => r,
    };
    let endpoint = text(config, "endpoint");
    let addressing = text(config, "addressing");
    let built = if endpoint.is_empty() {
        Storage::virtual_host(
            &format!("https://s3.{region}.amazonaws.com"),
            &bucket,
            &region,
            &access,
            &secret,
        )
    } else if addressing == "virtual" {
        Storage::virtual_host(&endpoint, &bucket, &region, &access, &secret)
    } else {
        let public = match text(config, "public_endpoint") {
            p if p.is_empty() => endpoint.clone(),
            p => p,
        };
        Storage::new(&endpoint, &public, &bucket, &region, &access, &secret)
    };
    built.map_err(|e| e.to_string())
}

/// Prove the keys can write, read and delete in the bucket; `Err` carries the reason in words.
pub async fn check(http: &reqwest::Client, storage: &Storage) -> Result<(), String> {
    let key = format!("reelearn-connection-test/{}.txt", Uuid::now_v7());
    storage
        .put_bytes(http, &key, "text/plain", b"ok".to_vec())
        .await
        .map_err(|e| format!("could not write to the bucket: {e}"))?;
    let seen = storage.has(http, &key).await;
    // Clean up before judging, so a failed read does not leave the probe behind.
    let deleted = storage.delete(http, &key).await;
    match seen {
        Some(true) => {}
        Some(false) => return Err("the test file was written but could not be read back".into()),
        None => return Err("the bucket did not answer a read request".into()),
    }
    deleted.map_err(|e| format!("could not delete from the bucket: {e}"))
}

/// The company id inside a storage key.
pub fn tenant_of_key(key: &str) -> Option<Uuid> {
    key.split('/').nth(1).and_then(|s| s.parse().ok())
}

async fn own_bucket(state: &AppState, tenant: Uuid) -> Option<Arc<Storage>> {
    if let Some(hit) = state.tenant_storage.get(tenant) {
        return hit;
    }
    let found = async {
        let mut tx = state.db.tenant_tx(tenant).await.ok()?;
        let row = integrations::find(tx.conn(), IntegrationKind::Storage)
            .await
            .ok()??;
        if row.status != "connected" {
            return None;
        }
        let config = state
            .secrets
            .decrypt_json(row.config_enc.as_deref()?)
            .ok()?;
        from_config(config.as_object()?).ok().map(Arc::new)
    }
    .await;
    state.tenant_storage.put(tenant, found.clone());
    found
}

fn location_key(key: &str) -> String {
    format!("stor:{key}")
}

/// Where a company's **new** files go: its own bucket when one is connected, else the
/// platform's. Call [`wrote`] with the key once the file is written or its upload URL is issued.
pub async fn for_tenant(state: &AppState, tenant: Uuid) -> Arc<Storage> {
    own_bucket(state, tenant)
        .await
        .unwrap_or_else(|| state.storage.clone())
}

/// Remember that `key` was written to the bucket [`for_tenant`] returned.
pub async fn wrote(state: &AppState, tenant: Uuid, key: &str) {
    if own_bucket(state, tenant).await.is_some() {
        state
            .cache
            .set_string(&location_key(key), "t", LOCATION_TTL)
            .await;
    }
}

/// The bucket an **existing** file is in. A company that connected its own bucket later still
/// has older files in the platform bucket, so the company's bucket is asked once per key and
/// the answer is remembered.
pub async fn for_key(state: &AppState, key: &str) -> Arc<Storage> {
    let Some(tenant) = tenant_of_key(key) else {
        return state.storage.clone();
    };
    let Some(own) = own_bucket(state, tenant).await else {
        return state.storage.clone();
    };
    match state.cache.get_string(&location_key(key)).await.as_deref() {
        Some("t") => return own,
        Some("p") => return state.storage.clone(),
        _ => {}
    }
    match own.has(&state.http, key).await {
        Some(true) => {
            state
                .cache
                .set_string(&location_key(key), "t", LOCATION_TTL)
                .await;
            own
        }
        Some(false) => {
            // Not there now; it may still be uploading, so this answer is kept only briefly.
            state
                .cache
                .set_string(&location_key(key), "p", Duration::from_secs(120))
                .await;
            state.storage.clone()
        }
        // The company's bucket did not answer: do not guess for long.
        None => state.storage.clone(),
    }
}

/// A signed download link for an existing file, from whichever bucket holds it.
pub async fn presign_get(state: &AppState, key: &str) -> String {
    for_key(state, key).await.presign_get(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn the_company_is_read_from_the_key() {
        let t = Uuid::now_v7();
        assert_eq!(tenant_of_key(&format!("reels/{t}/x/v1/ar.mp4")), Some(t));
        assert_eq!(tenant_of_key(&format!("uploads/{t}/a/file.pdf")), Some(t));
        assert_eq!(tenant_of_key("reelearn-connection-test/x.txt"), None);
        assert_eq!(tenant_of_key("logo.png"), None);
    }

    #[test]
    fn aws_is_the_default_and_other_stores_need_an_endpoint() {
        let aws = from_config(&obj(serde_json::json!({
            "bucket": "acme-learning", "access_key": "AK", "secret_key": "s", "region": "me-south-1"
        })))
        .expect("aws");
        assert!(aws
            .presign_get("reels/a/b.mp4")
            .starts_with("https://acme-learning.s3.me-south-1.amazonaws.com/reels/a/b.mp4?"));

        let minio = from_config(&obj(serde_json::json!({
            "bucket": "acme", "access_key": "AK", "secret_key": "s",
            "endpoint": "http://minio.internal:9000", "public_endpoint": "https://files.acme.sa"
        })))
        .expect("minio");
        assert!(minio
            .presign_get("x")
            .starts_with("https://files.acme.sa/acme/x?"));
        assert!(minio
            .presign_put_internal("x")
            .starts_with("http://minio.internal:9000/acme/x?"));

        let r2 = from_config(&obj(serde_json::json!({
            "bucket": "acme", "access_key": "AK", "secret_key": "s",
            "endpoint": "https://acct.r2.cloudflarestorage.com", "addressing": "virtual"
        })))
        .expect("r2");
        assert!(r2
            .presign_get("x")
            .starts_with("https://acme.acct.r2.cloudflarestorage.com/x?"));
    }

    #[test]
    fn missing_keys_are_refused_in_words() {
        let e = from_config(&obj(serde_json::json!({ "bucket": "b" }))).unwrap_err();
        assert!(e.contains("required"));
        let e = from_config(&obj(serde_json::json!({
            "bucket": "b", "access_key": "a", "secret_key": "s", "endpoint": "not a url"
        })))
        .unwrap_err();
        assert!(e.contains("endpoint"));
    }
}
