//! The GameBanana catalogue, used by the Discover screen.
//!
//! The interface never renders the website: it shows entries from the provider's
//! API, which is what the engine needs anyway (exact file ids, versions, hashes).
//! No script, no HTML from a third party inside the window.

use serde::Serialize;
use serde_json::Value;
use std::io::Read;
use std::path::Path;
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

/// The catalogue URL for one page. Split out so paging can be tested without a
/// network call.
///
/// `Mod/Index` does not filter by name: `_sSearchString` is accepted and
/// ignored there, which makes a search look like it works while returning the
/// same list. Searching is a different endpoint, `Util/Search/Results`.
pub fn catalog_url(page: u32, per_page: u32, sort: &str) -> String {
    let order = match sort {
        "newest" => "_tsDateAdded,DESC",
        "popular" => "_nLikeCount,DESC",
        "downloads" => "_nDownloadCount,DESC",
        _ => "_tsDateModified,DESC",
    };
    format!(
        "https://gamebanana.com/apiv11/Mod/Index?_aFilters%5BGeneric_Game%5D={GLOBAL_GAME_ID}\
         &_nPage={page}&_nPerpage={per_page}&_sOrderBy={order}\
         &_csvProperties=_idRow,_sName,_aSubmitter,_nDownloadCount,_aRootCategory"
    )
}

/// The search URL. `_idGameRow` is the game filter here, not `_aFilters`.
pub fn search_url(query: &str, page: u32, per_page: u32) -> String {
    format!(
        "https://gamebanana.com/apiv11/Util/Search/Results?_sSearchString={}\
         &_idGameRow={GLOBAL_GAME_ID}&_sModelName=Mod&_nPerpage={per_page}&_nPage={page}",
        encode(query.trim())
    )
}

/// Browse the Global hub, or search it when a term is given. Blocking on
/// purpose: the caller runs it off the UI thread.
pub fn browse(
    page: u32,
    per_page: u32,
    query: &str,
    sort: &str,
) -> Result<Vec<CatalogEntry>, String> {
    let url = if query.trim().is_empty() {
        catalog_url(page, per_page, sort)
    } else {
        search_url(query, page, per_page)
    };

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

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FileEntry {
    pub id: i64,
    pub name: String,
    pub size: i64,
    pub url: String,
}

/// Parse the `_aFiles` array of a `Mod/{id}` response.
pub fn parse_files(body: &str) -> Result<Vec<FileEntry>, String> {
    let document: Value = serde_json::from_str(body).map_err(|error| error.to_string())?;
    let files = document
        .get("_aFiles")
        .and_then(Value::as_array)
        .ok_or_else(|| "submission response has no files".to_string())?;

    Ok(files
        .iter()
        .filter_map(|item| {
            let id = item.get("_idRow").and_then(Value::as_i64)?;
            let url = item
                .get("_sDownloadUrl")
                .or_else(|| item.get("_sDownloadUrlArchive"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| format!("https://gamebanana.com/dl/{id}"));
            Some(FileEntry {
                id,
                name: item
                    .get("_sFile")
                    .and_then(Value::as_str)
                    .unwrap_or("download.bin")
                    .to_string(),
                size: item.get("_nFilesize").and_then(Value::as_i64).unwrap_or(0),
                url,
            })
        })
        .collect())
}

/// Files offered by one submission.
pub fn files(mod_id: i64) -> Result<Vec<FileEntry>, String> {
    let url =
        format!("https://gamebanana.com/apiv11/Mod/{mod_id}?_csvProperties=_idRow,_sName,_aFiles");
    let mut response = client()
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|error| error.to_string())?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    parse_files(&body)
}

/// Download one file to `destination`, bounded.
pub fn download(url: &str, destination: &Path, limit: u64) -> Result<u64, String> {
    let mut response = client()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|error| error.to_string())?;
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let reader = response.body_mut().as_reader();
    let mut file = std::fs::File::create(destination).map_err(|error| error.to_string())?;
    let copied =
        std::io::copy(&mut reader.take(limit), &mut file).map_err(|error| error.to_string())?;
    Ok(copied)
}

/// Where the project publishes the current metadata keys. Kept in this repository
/// so a rotation can be fixed without shipping a new build.
pub const KEYS_URL: &str =
    "https://raw.githubusercontent.com/EvelynLimaB/Uma-Mod-Manager/main/keys.json";

/// Parse the published key file. Only the Global key matters to this build.
pub fn parse_keys(body: &str) -> Option<String> {
    let document: Value = serde_json::from_str(body).ok()?;
    document
        .get("global")
        .and_then(Value::as_str)
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
}

/// Fetch the published key. The caller must still prove it opens the database.
pub fn fetch_keys() -> Result<Option<String>, String> {
    let mut response = client()
        .get(KEYS_URL)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|error| error.to_string())?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    Ok(parse_keys(&body))
}

/// Percent-encode a query string; only what the provider needs.
fn encode(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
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
    fn catalog_url_pages_without_pretending_to_search() {
        let url = catalog_url(2, 7, "updated");
        assert!(url.contains("_nPage=2"), "{url}");
        assert!(url.contains("_nPerpage=7"), "{url}");
        assert!(url.contains(&GLOBAL_GAME_ID.to_string()), "{url}");
        assert!(
            !url.contains("_sSearchString"),
            "Mod/Index ignores it: {url}"
        );
    }

    #[test]
    fn search_url_uses_the_endpoint_that_actually_filters() {
        let url = search_url("dad rudolf", 2, 7);
        assert!(url.contains("Util/Search/Results"), "{url}");
        assert!(url.contains("_sSearchString=dad+rudolf"), "{url}");
        assert!(url.contains("_sModelName=Mod"), "{url}");
        assert!(url.contains("_idGameRow=22548"), "{url}");
        assert!(url.contains("_nPage=2"), "{url}");
    }

    #[test]
    fn parses_the_published_keys() {
        let body = r#"{"global": " ABC ", "japan": "def"}"#;
        assert_eq!(parse_keys(body), Some("abc".to_string()));
        assert_eq!(parse_keys("{}"), None);
        assert_eq!(parse_keys("not json"), None);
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

    #[test]
    fn parses_the_file_list() {
        let body = r#"{"_aFiles": [
          {"_idRow": 1765152, "_sFile": "mod.zip", "_nFilesize": 1234, "_sDownloadUrl": "https://x/y.zip"},
          {"_idRow": 99, "_sFile": "other.7z", "_nFilesize": 1}
        ]}"#;
        let files = parse_files(body).expect("parse");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "mod.zip");
        assert_eq!(files[0].url, "https://x/y.zip");
        // No explicit URL falls back to the documented /dl/ route.
        assert_eq!(files[1].url, "https://gamebanana.com/dl/99");
    }

    #[test]
    fn rejects_a_submission_without_files() {
        assert!(parse_files("{}").is_err());
    }
}
