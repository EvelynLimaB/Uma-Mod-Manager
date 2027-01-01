//! Path and file primitives the deployment engine relies on.
//!
//! Every rule here exists because the alternative is writing outside the game
//! directory or leaving a half-written file behind. See `docs/PORT_SPEC.md` §5.

use sha2::{Digest, Sha256};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Distinguishes temporaries written concurrently by threads of this process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write bytes atomically: temporary file in the destination directory, fsync,
/// then rename. Used for JSON documents whose partial write would be corruption.
pub fn atomic_write(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            SafetyError::NoParent.to_string(),
        )
    })?;
    fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_string());
    let temporary = parent.join(format!(
        ".{file_name}.umml-tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    {
        let mut output = File::create(&temporary)?;
        output.write_all(data)?;
        output.sync_all()?;
    }
    match replace_with_retry(&temporary, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// Replace `path` with the finished temporary, retrying when Windows refuses.
///
/// `MoveFileEx` with `MOVEFILE_REPLACE_EXISTING` fails with access denied while
/// another thread of this process (or a scanner) still has the destination open
/// during its own rename. One rename at a time inside this process plus a short
/// bounded retry covers the cross-process and scanner cases.
fn replace_with_retry(temporary: &Path, path: &Path) -> io::Result<()> {
    // Serialising the commit costs nothing and stops eight writers from starving
    // each other past the retry budget; cross-process races still go to the retry.
    static RENAME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = RENAME_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut delay = std::time::Duration::from_millis(5);
    let mut attempt = 0u32;
    loop {
        match fs::rename(temporary, path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && attempt < 8 => {
                attempt += 1;
                std::thread::sleep(delay);
                delay = (delay * 2).min(std::time::Duration::from_millis(100));
            }
            Err(error) => return Err(error),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafetyError {
    /// Absolute path supplied where a relative one is required.
    Absolute,
    /// `.` or `..` segment: the classic way out of the root.
    Traversal,
    /// Empty segment, usually from `//` or a trailing separator.
    EmptySegment,
    /// NUL byte: rejected rather than passed to the filesystem.
    Nul,
    /// `C:` or any other drive prefix.
    DrivePrefix,
    /// The source of a copy is not a regular file.
    NotAFile,
    /// A target path has no parent directory.
    NoParent,
}

impl fmt::Display for SafetyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Absolute => "path must be relative",
            Self::Traversal => "path may not contain '.' or '..' segments",
            Self::EmptySegment => "path contains an empty segment",
            Self::Nul => "path contains a NUL byte",
            Self::DrivePrefix => "path may not contain a drive prefix",
            Self::NotAFile => "source is not a regular file",
            Self::NoParent => "target has no parent directory",
        };
        formatter.write_str(text)
    }
}

impl std::error::Error for SafetyError {}

/// Normalise a manifest-relative path to POSIX form, rejecting anything that
/// could escape the game directory.
pub fn normalize_relative_path(raw: &str) -> Result<String, SafetyError> {
    if raw.contains('\0') {
        return Err(SafetyError::Nul);
    }
    let text = raw.replace('\\', "/");
    if text.starts_with('/') {
        return Err(SafetyError::Absolute);
    }
    let bytes = text.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return Err(SafetyError::DrivePrefix);
    }
    let mut segments: Vec<&str> = Vec::new();
    for segment in text.split('/') {
        if segment.is_empty() {
            return Err(SafetyError::EmptySegment);
        }
        if segment == "." || segment == ".." {
            return Err(SafetyError::Traversal);
        }
        // Windows strips a trailing dot or space, so `.. ` would become `..` after
        // the check above passed. A device name is not a file in any directory.
        if segment.ends_with('.') || segment.ends_with(' ') {
            return Err(SafetyError::Traversal);
        }
        if is_device_name(segment) {
            return Err(SafetyError::NotAFile);
        }
        segments.push(segment);
    }
    if segments.is_empty() {
        return Err(SafetyError::EmptySegment);
    }
    Ok(segments.join("/"))
}

/// Join a validated relative path onto a root.
///
/// The relative path is validated first, so no component can walk upwards.
/// Symlink leaves are rejected separately by the tree walk in the importer; this
/// function does not follow links, it only builds a path.
pub fn path_under(root: &Path, relative: &str) -> Result<PathBuf, SafetyError> {
    let normalized = normalize_relative_path(relative)?;
    let mut path = root.to_path_buf();
    for segment in normalized.split('/') {
        path.push(segment);
    }
    Ok(path)
}

/// Resolve a target key to a file on disk.
///
/// Bundle targets are relative to `dat` (`3G/3GKR...`). A UABE installer target lives
/// outside `dat`: the key `@root/<path>` is relative to the game root, three levels up
/// from `dat` (`<root>/<Game>_Data/Persistent/dat`). Both are confined by `path_under`.
pub fn target_path(dat: &Path, relative: &str) -> Result<PathBuf, SafetyError> {
    if let Some(rest) = relative.strip_prefix("@root/") {
        let root = dat
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .ok_or(SafetyError::NoParent)?;
        return path_under(root, rest);
    }
    path_under(dat, relative)
}

/// Whether a path segment names a Windows device (`CON`, `NUL`, `COM1`…).
///
/// `CON.txt` opens the console device too, so the check is on the part before the
/// first dot.
fn is_device_name(segment: &str) -> bool {
    const RESERVED: [&str; 22] = [
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
        "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    let stem = segment.split('.').next().unwrap_or(segment);
    RESERVED.iter().any(|name| stem.eq_ignore_ascii_case(name))
}

/// An exclusive advisory lock: one writer at a time per scope.
///
/// Created with `create_new`, so the check and the claim are one operation. A lock
/// older than ten minutes is taken over: a crashed process must not brick the
/// manager forever.
#[derive(Debug)]
pub struct AdvisoryLock {
    path: std::path::PathBuf,
}

impl AdvisoryLock {
    /// Seconds after which a lock is assumed abandoned by a crashed process.
    const STALE_AFTER: u64 = 600;

    pub fn acquire(path: &std::path::Path) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        // Claim first, ask later: `create_new` is the atomic operation, so the
        // common path is also the one a test can exercise.
        match Self::create(path) {
            Ok(lock) => Ok(lock),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let holder = fs::read_to_string(path).unwrap_or_default();
                let stale = fs::metadata(path)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|modified| modified.elapsed().ok())
                    .map(|age| age.as_secs() > Self::STALE_AFTER)
                    .unwrap_or(false);
                if !stale {
                    return Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        format!(
                            "another operation is running (lock held by {})",
                            holder.trim()
                        ),
                    ));
                }
                // The holder is gone; take it over once.
                let _ = fs::remove_file(path);
                Self::create(path).map_err(|_| {
                    io::Error::new(io::ErrorKind::WouldBlock, "another operation started first")
                })
            }
            Err(error) => Err(error),
        }
    }

    fn create(path: &std::path::Path) -> io::Result<Self> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        use std::io::Write;
        let _ = writeln!(file, "{}", std::process::id());
        Ok(Self {
            path: path.to_path_buf(),
        })
    }
}

impl Drop for AdvisoryLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Read a UTF-8 text file, ignoring a leading byte-order mark.
///
/// JSON written by other tools (and by PowerShell's `Set-Content -Encoding utf8`)
/// may carry a BOM; `serde_json` rejects it, and a registry should not fail over
/// three invisible bytes.
pub fn read_text(path: &Path) -> io::Result<String> {
    let text = fs::read_to_string(path)?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(stripped) => stripped.to_string(),
        None => text,
    })
}

/// Lowercase hex SHA-256 of a file's contents.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    Ok(hex)
}

/// Copy a regular file atomically: temporary file in the destination directory,
/// fsync, then rename over the target.
///
/// Writing to a temporary file in the same directory matters: a rename across
/// filesystems is not atomic, so the temporary cannot live in the system temp.
pub fn atomic_copy_file(source: &Path, target: &Path) -> io::Result<()> {
    if !fs::metadata(source)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            SafetyError::NotAFile.to_string(),
        ));
    }
    let parent = target.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            SafetyError::NoParent.to_string(),
        )
    })?;
    fs::create_dir_all(parent)?;

    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "target".to_string());
    let temporary = parent.join(format!(
        ".{file_name}.umml-tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));

    {
        let mut input = File::open(source)?;
        let mut output = File::create(&temporary)?;
        io::copy(&mut input, &mut output)?;
        output.sync_all()?;
    }

    // std::fs::rename replaces the destination on Windows (MoveFileEx with
    // MOVEFILE_REPLACE_EXISTING) and on Unix, so this is the commit point.
    match replace_with_retry(&temporary, target) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// A command that never opens its own console window.
///
/// The window binary is a GUI subsystem process and has no console, so a console child
/// such as `tasklist` or `reg` would allocate one — a window that flashes on screen on
/// every poll. `CREATE_NO_WINDOW` gives the child a console without a window; the command
/// line keeps its own console and is unaffected.
pub fn quiet_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn accepts_manifest_relative_paths() {
        assert_eq!(
            normalize_relative_path("dd/recover").expect("valid"),
            "dd/recover"
        );
        assert_eq!(normalize_relative_path("a\\b\\c").expect("valid"), "a/b/c");
    }

    #[test]
    fn rejects_escapes() {
        for candidate in [
            "/etc/passwd",
            "../outside",
            "a/../../b",
            "C:/windows",
            "a//b",
            "a/",
            ".",
            "",
            "a\0b",
        ] {
            assert!(
                normalize_relative_path(candidate).is_err(),
                "accepted {candidate:?}"
            );
        }
    }

    #[test]
    fn joins_without_leaving_the_root() {
        let root = Path::new("/game/Persistent/dat");
        assert_eq!(
            path_under(root, "dd/recover").expect("valid"),
            Path::new("/game/Persistent/dat/dd/recover")
        );
        assert!(path_under(root, "../escape").is_err());
    }

    #[test]
    fn read_text_strips_a_bom() {
        let path = std::env::temp_dir().join(format!("umml-bom-{}", std::process::id()));
        fs::write(&path, b"\xEF\xBB\xBF{\"version\":2}").expect("write");
        assert_eq!(read_text(&path).expect("read"), "{\"version\":2}");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn hashes_match_the_python_contract() {
        // sha256 of the exact bytes "before-apply", as recorded by the fixture.
        let dir = std::env::temp_dir().join(format!("umml-safety-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("payload");
        let mut handle = File::create(&file).expect("create");
        handle.write_all(b"before-apply").expect("write");
        drop(handle);
        assert_eq!(
            sha256_file(&file).expect("hash"),
            "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn copies_atomically_and_replaces() {
        let dir = std::env::temp_dir().join(format!("umml-copy-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let source = dir.join("source");
        let target = dir.join("nested").join("target");
        fs::write(&source, b"new").expect("write source");
        fs::create_dir_all(target.parent().expect("parent")).expect("parent");
        fs::write(&target, b"old").expect("write target");

        atomic_copy_file(&source, &target).expect("copy");

        assert_eq!(fs::read(&target).expect("read"), b"new");
        let leftovers: Vec<_> = fs::read_dir(target.parent().expect("parent"))
            .expect("list")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains("umml-tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temporary file was left behind");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn every_safety_error_says_something() {
        // An empty message turns a refusal into a mystery in the interface.
        let variants = [
            SafetyError::Absolute,
            SafetyError::Traversal,
            SafetyError::EmptySegment,
            SafetyError::Nul,
            SafetyError::DrivePrefix,
            SafetyError::NotAFile,
            SafetyError::NoParent,
        ];
        for variant in variants {
            let text = variant.to_string();
            assert!(!text.trim().is_empty(), "{variant:?} has no message");
            assert!(
                text.len() > 10,
                "{variant:?} message is too vague: {text:?}"
            );
        }
    }

    #[test]
    fn a_stale_lock_is_taken_over_and_a_fresh_one_is_respected() {
        let root = std::env::temp_dir().join(format!("umml-lock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        let path = root.join("apply.lock");

        let held = AdvisoryLock::acquire(&path).expect("first");
        let blocked = AdvisoryLock::acquire(&path);
        assert!(blocked.is_err(), "a second lock was granted");
        let message = blocked.unwrap_err().to_string();
        assert!(message.contains("another operation"), "{message}");
        drop(held);

        // A lock whose file is an hour old belongs to a process that is gone.
        fs::write(&path, "1234").expect("lock file");
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("open");
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600))
            .expect("backdate");
        drop(file);
        AdvisoryLock::acquire(&path).expect("a stale lock must be taken over");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_reserved_device_name_is_not_a_path() {
        for raw in ["con", "CON.txt", "a/nul/b", "com3"] {
            assert!(normalize_relative_path(raw).is_err(), "accepted {raw:?}");
        }
    }

    #[test]
    fn concurrent_atomic_writes_never_collide() {
        use std::sync::{Arc, Barrier};

        let dir = std::env::temp_dir().join(format!("umml-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        let target = dir.join("mods.json");
        let barrier = Arc::new(Barrier::new(8));
        let mut handles = Vec::new();
        for worker in 0..8u32 {
            let target = target.clone();
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || -> Vec<Vec<u8>> {
                barrier.wait();
                let mut written = Vec::new();
                for round in 0..40u32 {
                    let payload = format!("worker-{worker}-round-{round}").into_bytes();
                    atomic_write(&target, &payload).expect("concurrent write");
                    written.push(payload);
                }
                written
            }));
        }
        let mut allowed = Vec::new();
        for handle in handles {
            allowed.extend(handle.join().expect("worker"));
        }

        let final_bytes = fs::read(&target).expect("final file");
        assert!(
            allowed.contains(&final_bytes),
            "final file is not one of the written payloads: {:?}",
            String::from_utf8_lossy(&final_bytes)
        );
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .expect("list")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains("umml-tmp"))
            .map(|entry| entry.file_name())
            .collect();
        assert!(leftovers.is_empty(), "temporaries left: {leftovers:?}");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn refuses_to_copy_a_directory_as_a_file() {
        let dir = std::env::temp_dir().join(format!("umml-copy-dir-{}", std::process::id()));
        fs::create_dir_all(dir.join("source")).expect("temp dir");
        let result = atomic_copy_file(&dir.join("source"), &dir.join("target"));
        assert!(result.is_err());
        fs::remove_dir_all(&dir).ok();
    }
}
