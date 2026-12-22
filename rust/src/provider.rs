//! The GameBanana catalogue, used by the Discover screen.
//!
//! The interface never renders the website: it shows entries from the provider's
//! API, which is what the engine needs anyway (exact file ids, versions, hashes).
//! No script, no HTML from a third party inside the window.

use serde::Serialize;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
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
    /// Cover image, downloaded and cached by the manager — the window never loads
    /// remote content itself.
    pub thumbnail: Option<String>,
    /// GameBanana's `_bHasContentRatings`; a proxy for NSFW, not a guarantee.
    pub nsfw: bool,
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
            thumbnail: item
                .pointer("/_aPreviewMedia/_aImages/0")
                .and_then(|image| {
                    let base = image.get("_sBaseUrl").and_then(Value::as_str)?;
                    let file = image.get("_sFile").and_then(Value::as_str)?;
                    Some(format!("{base}/{file}"))
                }),
            // GameBanana's own "this has content ratings" flag. It is a proxy: the
            // manager cannot inspect the image, and the uploader decides the flag.
            nsfw: item
                .get("_bHasContentRatings")
                .and_then(Value::as_bool)
                .unwrap_or(false),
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
        .tls_config(tls())
        .build();
    config.into()
}

/// File downloads get their own client: the global 20 s deadline fits JSON calls
/// but kills a slow download that is still making progress.
fn download_client() -> Agent {
    let config = Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .tls_config(tls())
        .build();
    config.into()
}

#[cfg(windows)]
fn tls() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

/// Elsewhere, the pure-Rust stack: a bare Linux box needs no OpenSSL headers.
#[cfg(not(windows))]
fn tls() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::WebPki)
        .build()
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
    download_with(
        url,
        destination,
        limit,
        |_| {},
        &AtomicBool::new(false),
    )
}

/// Download with progress and cancellation, retrying a failed attempt once.
///
/// A partial file never survives an error: callers treat the destination as the
/// finished artifact and would otherwise import a truncated archive.
pub fn download_with(
    url: &str,
    destination: &Path,
    limit: u64,
    mut progress: impl FnMut(u64),
    cancel: &AtomicBool,
) -> Result<u64, String> {
    let mut last_error = String::new();
    for _ in 0..2 {
        if cancel.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(destination);
            return Err("cancelled".to_string());
        }
        match download_once(url, destination, limit, &mut progress, cancel) {
            Ok(total) => return Ok(total),
            Err(error) => {
                let _ = std::fs::remove_file(destination);
                last_error = error;
            }
        }
    }
    Err(last_error)
}

fn download_once(
    url: &str,
    destination: &Path,
    limit: u64,
    progress: &mut dyn FnMut(u64),
    cancel: &AtomicBool,
) -> Result<u64, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    let mut response = download_client()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|error| error.to_string())?;
    // Created after the response so a failed GET leaves no file behind.
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut file = std::fs::File::create(destination).map_err(|error| error.to_string())?;
    let mut reader = response.body_mut().as_reader();
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".to_string());
        }
        if total >= limit {
            break;
        }
        let read = reader.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        let take = read.min((limit - total) as usize);
        if take > 0 {
            file.write_all(&buffer[..take])
                .map_err(|error| error.to_string())?;
            total += take as u64;
        }
        progress(total);
        if total >= limit {
            break;
        }
    }
    Ok(total)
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

/// Download a cover image, bounded. Only the image host is allowed: the URL comes
/// from catalogue data, and a forged entry must not turn the manager into a proxy
/// for another host.
pub fn thumbnail(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://images.gamebanana.com/") {
        return Err(format!("refusing to fetch an image from {url}"));
    }
    let mut response = client()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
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
    fn reads_covers_and_content_flags() {
        let body = r#"{"_aRecords":[{
            "_idRow": 1,
            "_sName": "a",
            "_aPreviewMedia": {"_aImages": [{
                "_sBaseUrl": "https://images.gamebanana.com/img/ss/mods",
                "_sFile": "abc.jpg"
            }]},
            "_bHasContentRatings": true
        }]}"#;
        let entries = parse_catalog(body).expect("parse");
        assert_eq!(
            entries[0].thumbnail.as_deref(),
            Some("https://images.gamebanana.com/img/ss/mods/abc.jpg")
        );
        assert!(entries[0].nsfw, "content ratings must surface as nsfw");
    }

    #[test]
    fn refuses_to_fetch_an_image_from_another_host() {
        // The URL comes from catalogue data; a forged entry must not turn the
        // manager into a proxy for another host. No network call is made.
        assert!(thumbnail("http://images.gamebanana.com/x.jpg", 1024).is_err());
        assert!(thumbnail("https://evil.example/x.jpg", 1024).is_err());
        assert!(thumbnail("file:///C:/Windows/win.ini", 1024).is_err());
    }

    #[test]
    #[ignore = "hits the network on purpose; run with --ignored"]
    fn downloads_and_caches_a_real_cover() {
        let url = "https://images.gamebanana.com/img/ss/mods/6936e8903f83e.jpg";
        let bytes = thumbnail(url, 3 * 1024 * 1024).expect("download the cover");
        assert!(
            bytes.len() > 1000,
            "suspiciously small image: {}",
            bytes.len()
        );

        let manager = std::env::temp_dir().join(format!("umml-thumb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&manager);
        std::fs::create_dir_all(&manager).expect("manager");
        let name = crate::ui_api::cache_thumbnail(&manager, url).expect("cache");
        assert_eq!(name.len(), 16, "the cache name is a short hash");
        let cached = manager.join("cache").join("thumbs").join(&name);
        let on_disk = std::fs::read(&cached).expect("cached file");
        assert_eq!(
            on_disk.len(),
            bytes.len(),
            "the second call must hit the cache"
        );
        let _ = std::fs::remove_dir_all(&manager);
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

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("umml-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn read_request(stream: &mut std::net::TcpStream) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buffer = [0u8; 4096];
        let mut seen = Vec::new();
        loop {
            let read = stream.read(&mut buffer).unwrap_or(0);
            if read == 0 {
                break;
            }
            seen.extend_from_slice(&buffer[..read]);
            if seen.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
    }

    fn serve(listener: std::net::TcpListener, responses: Vec<(String, Vec<u8>)>) {
        std::thread::spawn(move || {
            for (head, body) in responses {
                let (mut stream, _) = listener.accept().expect("accept");
                read_request(&mut stream);
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
    }

    fn ok_head(length: usize) -> String {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n")
    }

    #[test]
    fn download_with_reports_progress_and_writes_the_body() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let body: Vec<u8> = (0..300_000u32).map(|value| (value % 251) as u8).collect();
        serve(listener, vec![(ok_head(body.len()), body.clone())]);

        let dir = temp_dir("download-ok");
        let destination = dir.join("mod.zip");
        let url = format!("http://127.0.0.1:{port}/x");
        let mut seen = Vec::new();
        let total = download_with(
            &url,
            &destination,
            1024 * 1024,
            |received| seen.push(received),
            &AtomicBool::new(false),
        )
        .expect("download");

        assert_eq!(total, body.len() as u64);
        assert_eq!(std::fs::read(&destination).expect("read"), body);
        assert_eq!(seen.last().copied(), Some(total));
        assert!(seen.len() > 1, "progress must be reported in blocks");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_truncated_download_removes_the_partial_file() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let partial = vec![b'p'; 200];
        serve(
            listener,
            vec![
                (ok_head(100_000), partial.clone()),
                (ok_head(100_000), partial),
            ],
        );

        let dir = temp_dir("download-cut");
        let destination = dir.join("mod.zip");
        let url = format!("http://127.0.0.1:{port}/x");
        let result = download_with(
            &url,
            &destination,
            1024 * 1024,
            |_| {},
            &AtomicBool::new(false),
        );

        assert!(result.is_err(), "a short body must fail: {result:?}");
        assert!(!destination.exists(), "partial file was left behind");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_failed_attempt_is_retried_once() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let body = vec![b'g'; 4096];
        serve(
            listener,
            vec![
                (ok_head(100_000), vec![b'p'; 200]),
                (ok_head(body.len()), body.clone()),
            ],
        );

        let dir = temp_dir("download-retry");
        let destination = dir.join("mod.zip");
        let url = format!("http://127.0.0.1:{port}/x");
        let total = download_with(
            &url,
            &destination,
            1024 * 1024,
            |_| {},
            &AtomicBool::new(false),
        )
        .expect("retry must succeed");

        assert_eq!(total, body.len() as u64);
        assert_eq!(std::fs::read(&destination).expect("read"), body);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_cancelled_download_never_creates_the_destination() {
        let dir = temp_dir("download-cancel");
        let destination = dir.join("mod.zip");
        let cancel = AtomicBool::new(true);
        let result = download_with(
            "http://127.0.0.1:9/x",
            &destination,
            1024,
            |_| {},
            &cancel,
        );

        assert_eq!(result, Err("cancelled".to_string()));
        assert!(!destination.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn download_stops_at_the_limit() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let body = vec![b'l'; 100_000];
        serve(listener, vec![(ok_head(body.len()), body.clone())]);

        let dir = temp_dir("download-limit");
        let destination = dir.join("mod.zip");
        let url = format!("http://127.0.0.1:{port}/x");
        let total = download_with(&url, &destination, 1000, |_| {}, &AtomicBool::new(false))
            .expect("bounded download");

        assert_eq!(total, 1000);
        let written = std::fs::read(&destination).expect("read");
        assert_eq!(written.len(), 1000);
        assert_eq!(written, body[..1000]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
