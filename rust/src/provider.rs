//! The GameBanana catalogue, used by the Discover screen.
//!
//! The interface never renders the website: it shows entries from the provider's
//! API, which is what the engine needs anyway (exact file ids, versions, hashes).
//! No script, no HTML from a third party inside the window.

use serde::Serialize;
use serde_json::Value;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

/// Global server hub.
pub const GLOBAL_GAME_ID: u64 = 22548;
const USER_AGENT: &str = "Uma-Mod-Manager/0.3 (+https://github.com/EvelynLimaB/Uma-Mod-Manager)";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CatalogEntry {
    pub id: i64,
    pub name: String,
    pub author: String,
    pub downloads: i64,
    pub category: String,
}

/// Parse a `Mod/Index` response. Separated from the request so it can be tested
/// without network access.
pub fn parse_catalog(body: &str) -> Result<Vec<CatalogEntry>, String> {
    let document: Value = serde_json::from_str(body).map_err(|error| error.to_string())?;
    let records = document
        .get("_aRecords")
        .and_then(Value::as_array)
        .ok_or_else(|| "catalogue response has no records".to_string())?;

    Ok(records
        .iter()
        .map(|item| CatalogEntry {
            id: item.get("_idRow").and_then(Value::as_i64).unwrap_or(0),
            name: item
                .get("_sName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            author: item
                .pointer("/_aSubmitter/_sName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            downloads: item
                .get("_nDownloadCount")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            category: item
                .pointer("/_aRootCategory/_sName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        })
        .collect())
}

/// Browse the Global hub. Blocking on purpose: the caller runs it off the UI
/// thread.
pub fn browse(page: u32, per_page: u32, query: &str, sort: &str) -> Result<Vec<CatalogEntry>, String> {
    let order = match sort {
        "newest" => "_tsDateAdded,DESC",
        "popular" => "_nLikeCount,DESC",
        "downloads" => "_nDownloadCount,DESC",
        _ => "_tsDateModified,DESC",
    };
    let mut url = format!(
        "https://gamebanana.com/apiv11/Mod/Index?_aFilters%5BGeneric_Game%5D={GLOBAL_GAME_ID}\
         &_nPage={page}&_nPerpage={per_page}&_sOrderBy={order}\
         &_csvProperties=_idRow,_sName,_aSubmitter,_nDownloadCount,_aRootCategory"
    );
    if !query.trim().is_empty() {
        url.push_str("&_sSearchString=");
        url.push_str(&encode(query.trim()));
    }

    let mut response = client()
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|error| error.to_string())?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    parse_catalog(&body)
}

/// Native TLS (SChannel on Windows): no extra crypto build step, and no silent
/// fallback to a Rustls backend this crate never enabled.
fn client() -> Agent {
    let config = Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build();
    config.into()
}

/// Percent-encode a query string; only what the provider needs.
fn encode(value: &str) -> String {    let mut output = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                output.push(byte as char)
            }
            b' ' => output.push('+'),
            other => output.push_str(&format!("%{other:02X}")),
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "_aMetadata": {"_nRecordCount": 2},
      "_aRecords": [
        {"_idRow": 638345, "_sName": "dad rudolf glasses on", "_aSubmitter": {"_sName": "tatara_hisoka"},
         "_nDownloadCount": 1234, "_aRootCategory": {"_sName": "Skins"}},
        {"_idRow": 700000, "_sName": "Another", "_aSubmitter": {"_sName": "someone"},
         "_nDownloadCount": 7, "_aRootCategory": {"_sName": "UI"}}
      ]
    }"#;

    #[test]
    fn parses_the_catalogue_shape() {
        let entries = parse_catalog(SAMPLE).expect("parse");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, 638345);
        assert_eq!(entries[0].name, "dad rudolf glasses on");
        assert_eq!(entries[0].author, "tatara_hisoka");
        assert_eq!(entries[0].downloads, 1234);
        assert_eq!(entries[0].category, "Skins");
    }

    #[test]
    fn rejects_a_response_without_records() {
        assert!(parse_catalog("{}").is_err());
        assert!(parse_catalog("not json").is_err());
    }

    #[test]
    fn encodes_a_search_query() {
        assert_eq!(encode("dad rudolf"), "dad+rudolf");
        assert_eq!(encode("a/b"), "a%2Fb");
    }
}
