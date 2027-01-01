//! Reading the game's encrypted metadata database.
//!
//! The database is SQLite3 Multiple Ciphers, opened through the `hexkey` URI
//! parameter. The key rotates with game maintenance (see `docs/STATUS.md`), so
//! it is supplied by the caller instead of living in this crate: a stale key must
//! produce an actionable error, not a panic and not a new build.

use std::ffi::{CStr, CString};
use std::fmt;
use std::os::raw::{c_char, c_int, c_void};
use std::path::Path;
use std::ptr;

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_NOTADB: c_int = 26;
const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
const SQLITE_OPEN_URI: c_int = 0x0000_0040;
/// `SQLITE_TRANSIENT`: SQLite copies the bound text before returning.
const SQLITE_TRANSIENT: isize = -1;

extern "C" {
    fn sqlite3_open_v2(
        filename: *const c_char,
        db: *mut *mut c_void,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_errmsg(db: *mut c_void) -> *const c_char;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        length: c_int,
        statement: *mut *mut c_void,
        tail: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_bind_text(
        statement: *mut c_void,
        index: c_int,
        text: *const c_char,
        length: c_int,
        destructor: *const c_void,
    ) -> c_int;
    fn sqlite3_step(statement: *mut c_void) -> c_int;
    fn sqlite3_column_text(statement: *mut c_void, column: c_int) -> *const u8;
    fn sqlite3_column_int64(statement: *mut c_void, column: c_int) -> i64;
    fn sqlite3_finalize(statement: *mut c_void) -> c_int;
}

impl fmt::Display for MetaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKey(message) => {
                write!(formatter, "invalid metadata key: {message}")
            }
            Self::StaleKey(detail) => write!(
                formatter,
                "the game's metadata could not be read with the configured key. \
                 If the game was updated, the metadata key needs updating ({detail})"
            ),
            Self::Open(detail) => write!(formatter, "could not open the metadata: {detail}"),
            Self::Query(detail) => write!(formatter, "metadata query failed: {detail}"),
            Self::Io(detail) => write!(formatter, "metadata file error: {detail}"),
        }
    }
}

impl std::error::Error for MetaError {}

#[derive(Debug)]
pub enum MetaError {
    InvalidKey(String),
    /// A key was supplied but the database did not decrypt with it.
    StaleKey(String),
    Open(String),
    Query(String),
    /// The metadata file could not be read to fingerprint it.
    Io(String),
}

/// Global metadata key, as published by the community tools on 2026-12-08.
///
/// There is no official source: this value rotates with every game maintenance
/// and is maintained by the ecosystem (UmaViewer publishes it in its config;
/// UMML hard-codes it). It is a starting point, not a guarantee — the key in
/// settings wins, and a wrong key is reported as a stale key instead of a crash.
pub const DEFAULT_GLOBAL_KEY: &str =
    "c753a5e8f5f78294f7fef57df4a14ffbf9a896cea1d4e09947e0d904e7fde8eaf0";

/// A 32-byte key, kept as lowercase hex so it can be stored in configuration.
#[derive(Clone, PartialEq, Eq)]
pub struct MetadataKey(String);

impl MetadataKey {
    pub fn parse(value: &str) -> Result<Self, MetaError> {
        let text = value.trim().to_ascii_lowercase();
        // SQLite3MC accepts raw keys of varying length; the Global key is 33 bytes
        // (66 hex), so requiring exactly 64 would reject the real thing.
        if text.len() < 32
            || text.len() > 192
            || !text.len().is_multiple_of(2)
            || !text.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(MetaError::InvalidKey(
                "expected an even number of hexadecimal characters (32 to 192)".to_string(),
            ));
        }
        Ok(Self(text))
    }

    pub fn as_hex(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for MetadataKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "MetadataKey({}…)", &self.0[..8])
    }
}

/// One row of table `a`: the bundle that owns an asset path, and its XOR key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataEntry {
    pub bundle: String,
    /// Per-bundle 64-bit key; `0` means the bundle is not encrypted.
    pub bundle_key: i64,
}

impl MetadataEntry {
    pub fn is_encrypted(&self) -> bool {
        self.bundle_key != 0
    }

    /// The path inside `dat`, derived from the bundle name.
    pub fn target_path(&self) -> String {
        let prefix = &self.bundle[..2.min(self.bundle.len())];
        format!("{prefix}/{}", self.bundle)
    }
}

pub struct Metadata {
    handle: *mut c_void,
    /// sha256 of the file this handle was opened from; the same notion of game
    /// version that `DeploymentScope` uses. Kept in memory so a later patch is
    /// never accepted as the version a prepare was built against.
    fingerprint: String,
}

impl Metadata {
    pub fn open(path: &Path, key: &MetadataKey) -> Result<Self, MetaError> {
        let fingerprint = crate::safety::sha256_file(path)
            .map_err(|error| MetaError::Io(error.to_string()))?;
        // SQLite URIs want forward slashes on Windows.
        let path_text = path.to_string_lossy().replace('\\', "/");
        // The reference build often records a decrypted copy as the metadata path.
        // A plain database rejects a key, so decide by the file header instead of
        // guessing from the name.
        let encrypted = !is_plain_sqlite(path)?;
        let uri = if encrypted {
            format!("file:{path_text}?hexkey={}", key.as_hex())
        } else {
            format!("file:{path_text}")
        };
        let uri = CString::new(uri)
            .map_err(|_| MetaError::InvalidKey("path contains a NUL byte".to_string()))?;
        let mut handle: *mut c_void = ptr::null_mut();
        let code = unsafe {
            sqlite3_open_v2(
                uri.as_ptr(),
                &mut handle,
                SQLITE_OPEN_READONLY | SQLITE_OPEN_URI,
                ptr::null(),
            )
        };
        if code != SQLITE_OK {
            let detail = unsafe { error_message(handle) };
            unsafe { sqlite3_close(handle) };
            return Err(if code == SQLITE_NOTADB {
                MetaError::StaleKey(detail)
            } else {
                MetaError::Open(detail)
            });
        }
        let metadata = Self {
            handle,
            fingerprint,
        };
        // Opening may succeed even with a wrong key for some ciphers; force a read
        // so a stale key is reported as such, not as a query failure.
        match metadata.scalar("select count(*) from a") {
            Ok(_) => Ok(metadata),
            Err(MetaError::Query(detail)) if detail.contains("not a database") => {
                Err(MetaError::StaleKey(detail))
            }
            Err(error) => Err(error),
        }
    }

    /// sha256 of the metadata file this handle was opened from.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// Look one asset path up. `None` means the path is not in this game version.
    pub fn entry(&self, asset_path: &str) -> Result<Option<MetadataEntry>, MetaError> {
        match self.lookup("select h, e from a where n = ?1 limit 1", asset_path) {
            Ok(result) => Ok(result),
            // Older schemas have no `e` column; fall back to the bundle only.
            Err(MetaError::Query(_)) => {
                let bundle = self.lookup_bundle_only(asset_path)?;
                Ok(bundle.map(|bundle| MetadataEntry {
                    bundle,
                    bundle_key: 0,
                }))
            }
            Err(other) => Err(other),
        }
    }

    /// Every asset path stored in the bundle that owns `target`.
    ///
    /// The forward direction (path → bundle) is what preparation uses; this is
    /// the same row read backwards, so a user can see which game asset a plan
    /// entry will overwrite. A bundle usually holds one asset, and all rows are
    /// returned so an exception is visible instead of hidden.
    pub fn assets_in_bundle(&self, bundle: &str) -> Result<Vec<String>, MetaError> {
        let statement = self.prepare("select n from a where h = ?1")?;
        let bound = unsafe {
            let text = CString::new(bundle)
                .map_err(|_| MetaError::Query("bundle name contains a NUL byte".to_string()))?;
            sqlite3_bind_text(
                statement,
                1,
                text.as_ptr(),
                -1,
                SQLITE_TRANSIENT as *const c_void,
            )
        };
        if bound != SQLITE_OK {
            unsafe { sqlite3_finalize(statement) };
            return Err(MetaError::Query(unsafe { error_message(self.handle) }));
        }

        let mut assets = Vec::new();
        loop {
            match unsafe { sqlite3_step(statement) } {
                SQLITE_ROW => assets.push(unsafe { column_text(statement, 0) }),
                SQLITE_DONE => break,
                _ => {
                    let detail = unsafe { error_message(self.handle) };
                    unsafe { sqlite3_finalize(statement) };
                    return Err(MetaError::Query(detail));
                }
            }
        }
        unsafe { sqlite3_finalize(statement) };
        Ok(assets)
    }

    fn lookup(&self, sql: &str, asset_path: &str) -> Result<Option<MetadataEntry>, MetaError> {
        let statement = self.prepare(sql)?;
        let bound = unsafe {
            let text = CString::new(asset_path)
                .map_err(|_| MetaError::Query("asset path contains a NUL byte".to_string()))?;
            sqlite3_bind_text(
                statement,
                1,
                text.as_ptr(),
                -1,
                SQLITE_TRANSIENT as *const c_void,
            )
        };
        if bound != SQLITE_OK {
            unsafe { sqlite3_finalize(statement) };
            return Err(MetaError::Query(unsafe { error_message(self.handle) }));
        }
        let outcome = unsafe { sqlite3_step(statement) };
        let result = match outcome {
            SQLITE_ROW => unsafe {
                let bundle = column_text(statement, 0);
                let bundle_key = sqlite3_column_int64(statement, 1);
                Ok(Some(MetadataEntry { bundle, bundle_key }))
            },
            SQLITE_DONE => Ok(None),
            _ => Err(MetaError::Query(unsafe { error_message(self.handle) })),
        };
        unsafe { sqlite3_finalize(statement) };
        result
    }

    fn lookup_bundle_only(&self, asset_path: &str) -> Result<Option<String>, MetaError> {
        let statement = self.prepare("select h from a where n = ?1 limit 1")?;
        let bound = unsafe {
            let text = CString::new(asset_path)
                .map_err(|_| MetaError::Query("asset path contains a NUL byte".to_string()))?;
            sqlite3_bind_text(
                statement,
                1,
                text.as_ptr(),
                -1,
                SQLITE_TRANSIENT as *const c_void,
            )
        };
        if bound != SQLITE_OK {
            unsafe { sqlite3_finalize(statement) };
            return Err(MetaError::Query(unsafe { error_message(self.handle) }));
        }
        let outcome = unsafe { sqlite3_step(statement) };
        let result = match outcome {
            SQLITE_ROW => unsafe { Ok(Some(column_text(statement, 0))) },
            SQLITE_DONE => Ok(None),
            _ => Err(MetaError::Query(unsafe { error_message(self.handle) })),
        };
        unsafe { sqlite3_finalize(statement) };
        result
    }

    fn scalar(&self, sql: &str) -> Result<i64, MetaError> {
        let statement = self.prepare(sql)?;
        let outcome = unsafe { sqlite3_step(statement) };
        let result = match outcome {
            SQLITE_ROW => unsafe { Ok(sqlite3_column_int64(statement, 0)) },
            SQLITE_DONE => Ok(0),
            _ => Err(MetaError::Query(unsafe { error_message(self.handle) })),
        };
        unsafe { sqlite3_finalize(statement) };
        result
    }

    fn prepare(&self, sql: &str) -> Result<*mut c_void, MetaError> {
        let sql = CString::new(sql)
            .map_err(|_| MetaError::Query("statement contains a NUL byte".to_string()))?;
        let mut statement: *mut c_void = ptr::null_mut();
        let code = unsafe {
            sqlite3_prepare_v2(
                self.handle,
                sql.as_ptr(),
                -1,
                &mut statement,
                ptr::null_mut(),
            )
        };
        if code != SQLITE_OK {
            return Err(MetaError::Query(unsafe { error_message(self.handle) }));
        }
        Ok(statement)
    }
}

impl Drop for Metadata {
    fn drop(&mut self) {
        unsafe {
            sqlite3_close(self.handle);
        }
    }
}

impl fmt::Debug for Metadata {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Metadata")
    }
}

/// Whether the file starts with the plain SQLite header.
///
/// The reference build often records the decrypted copy as its metadata path. A
/// plain database rejects a key, so the header decides, not the file name.
fn is_plain_sqlite(path: &Path) -> Result<bool, MetaError> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|error| MetaError::Open(error.to_string()))?;
    let mut header = [0u8; 16];
    let read = file
        .read(&mut header)
        .map_err(|error| MetaError::Open(error.to_string()))?;
    Ok(read == 16 && &header == b"SQLite format 3\0")
}

unsafe fn error_message(handle: *mut c_void) -> String {
    if handle.is_null() {
        return "unknown error".to_string();
    }
    let message = unsafe { sqlite3_errmsg(handle) };
    if message.is_null() {
        return "unknown error".to_string();
    }
    unsafe { CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned()
}

unsafe fn column_text(statement: *mut c_void, column: c_int) -> String {
    let text = unsafe { sqlite3_column_text(statement, column) };
    if text.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(text as *const c_char) }
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const CURRENT_GLOBAL_KEY: &str =
        "c753a5e8f5f78294f7fef57df4a14ffbf9a896cea1d4e09947e0d904e7fde8eaf0";

    extern "C" {
        fn sqlite3_open(filename: *const c_char, db: *mut *mut c_void) -> c_int;
        fn sqlite3_exec(
            db: *mut c_void,
            sql: *const c_char,
            callback: *const c_void,
            argument: *mut c_void,
            error: *mut *mut c_char,
        ) -> c_int;
        fn sqlite3_close(db: *mut c_void) -> c_int;
    }

    /// A plain (unencrypted) database with the one table `Metadata::open` reads.
    fn create_plain_database(path: &Path) {
        let text = CString::new(path.to_string_lossy().replace('\\', "/")).expect("path");
        let mut handle: *mut c_void = ptr::null_mut();
        let opened = unsafe { sqlite3_open(text.as_ptr(), &mut handle) };
        assert_eq!(opened, SQLITE_OK, "open plain database");
        let sql = CString::new(
            "create table a (n text, h text, e integer); \
             insert into a values ('asset', 'bundle', 0);",
        )
        .expect("sql");
        let code = unsafe {
            sqlite3_exec(
                handle,
                sql.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        unsafe { sqlite3_close(handle) };
        assert_eq!(code, SQLITE_OK, "create table a");
    }

    #[test]
    fn fingerprints_the_opened_metadata_file() {
        let path =
            std::env::temp_dir().join(format!("umml-fingerprint-{}.db", std::process::id()));
        let _ = fs::remove_file(&path);
        create_plain_database(&path);
        let key = MetadataKey::parse(CURRENT_GLOBAL_KEY).expect("key");
        let metadata = Metadata::open(&path, &key).expect("open plain database");
        assert_eq!(
            metadata.fingerprint(),
            crate::safety::sha256_file(&path).expect("hash")
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn accepts_a_hex_key() {
        assert!(MetadataKey::parse(CURRENT_GLOBAL_KEY).is_ok());
        assert!(MetadataKey::parse(&CURRENT_GLOBAL_KEY.to_ascii_uppercase()).is_ok());
    }

    #[test]
    fn rejects_anything_else() {
        for candidate in ["", "abc", &CURRENT_GLOBAL_KEY[..63]] {
            assert!(
                MetadataKey::parse(candidate).is_err(),
                "accepted {candidate:?}"
            );
        }
    }

    #[test]
    fn a_wrong_key_is_reported_as_a_stale_key() {
        let path = std::env::temp_dir().join(format!("umml-not-a-db-{}", std::process::id()));
        fs::write(&path, b"this is not an encrypted database").expect("write");
        let key = MetadataKey::parse(CURRENT_GLOBAL_KEY).expect("key");

        let error = Metadata::open(&path, &key).expect_err("must fail");
        assert!(
            matches!(error, MetaError::StaleKey(_) | MetaError::Open(_)),
            "got {error}"
        );
        assert!(
            error.to_string().contains("key needs updating")
                || error.to_string().contains("could not open"),
            "got {error}"
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn derives_the_target_path_from_the_bundle_name() {
        let entry = MetadataEntry {
            bundle: "3GKR4DTP2DFQK44UMBAYGQYEZHSTBSTI".to_string(),
            bundle_key: 1,
        };
        assert_eq!(entry.target_path(), "3G/3GKR4DTP2DFQK44UMBAYGQYEZHSTBSTI");
        assert!(entry.is_encrypted());
    }

    /// Integration check against the real installation, skipped unless the
    /// environment points at it. The key rotates, so it is never hard-coded here.
    #[test]
    fn reads_the_real_metadata_when_configured() {
        let (Ok(path), Ok(key)) = (
            std::env::var("UMML_REAL_META"),
            std::env::var("UMML_REAL_META_KEY"),
        ) else {
            return;
        };
        let key = MetadataKey::parse(&key).expect("key");
        let metadata = Metadata::open(Path::new(&path), &key).expect("open real metadata");
        let entry = metadata
            .entry("sourceresources/3d/chara/head/chr1017_00/materials/mtl_chr1017_00_hair")
            .expect("lookup")
            .expect("entry exists in this game version");
        assert_eq!(entry.bundle, "3GKR4DTP2DFQK44UMBAYGQYEZHSTBSTI");
        assert!(entry.is_encrypted());
    }
}
