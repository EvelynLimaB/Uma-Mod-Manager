//! Read-only diagnosis: who owns each managed file, and whether the game still
//! knows about it.
//!
//! Attribution is a lookup over `active.json`. Compatibility detection is
//! partial by nature, so the metadata check is injected: the production
//! implementation queries the game's metadata table, while tests and fixtures
//! supply an index. The logic is the part worth testing; the query is not.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct ActiveDocument {
    #[serde(default)]
    files: BTreeMap<String, ActiveFile>,
}

#[derive(Debug, Deserialize)]
struct ActiveFile {
    #[serde(default)]
    owner: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    profile: String,
}

/// Whether the current game version still contains the path a mod replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetState {
    Present,
    /// The path is gone from the metadata: the game changed its layout.
    Orphaned,
    /// The index could not answer; the report must not guess.
    Unknown,
}

impl TargetState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Orphaned => "orphaned",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiagnosis {
    pub relative: String,
    pub owner: String,
    pub mod_version: String,
    pub sha256: String,
    pub profile: String,
    pub target: TargetState,
}

#[derive(Debug)]
pub enum DiagnoseError {
    Io(io::Error),
    MissingState,
    InvalidState(String),
}

impl fmt::Display for DiagnoseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::MissingState => formatter.write_str("no active deployment state to diagnose"),
            Self::InvalidState(message) => write!(formatter, "invalid active state: {message}"),
        }
    }
}

impl std::error::Error for DiagnoseError {}

impl From<io::Error> for DiagnoseError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// The question "does this version of the game still contain this path?".
pub trait TargetIndex {
    fn contains(&self, relative: &str) -> Result<bool, String>;
}

/// A target index backed by a known set. Used by tests and fixtures; the
/// production index reads the game's metadata table, but the logic above is the
/// part worth testing.
pub struct KnownTargets {
    set: std::collections::HashSet<String>,
}

impl KnownTargets {
    pub fn new<I: IntoIterator<Item = String>>(items: I) -> Self {
        Self {
            set: items.into_iter().collect(),
        }
    }
}

impl TargetIndex for KnownTargets {
    fn contains(&self, relative: &str) -> Result<bool, String> {
        Ok(self.set.contains(relative))
    }
}

/// Never writes. Reports one entry per managed path, sorted by path.
pub fn diagnose(
    manager: &Path,
    index: &dyn TargetIndex,
) -> Result<Vec<FileDiagnosis>, DiagnoseError> {
    let state = manager.join("active.json");
    if !state.is_file() {
        return Err(DiagnoseError::MissingState);
    }
    let text = crate::safety::read_text(&state)?;
    let document: ActiveDocument = serde_json::from_str(&text)
        .map_err(|error| DiagnoseError::InvalidState(error.to_string()))?;

    let mut report = Vec::with_capacity(document.files.len());
    for (relative, file) in document.files {
        let target = match index.contains(&relative) {
            Ok(true) => TargetState::Present,
            Ok(false) => TargetState::Orphaned,
            Err(_) => TargetState::Unknown,
        };
        report.push(FileDiagnosis {
            relative,
            owner: file.owner,
            mod_version: file.version,
            sha256: file.sha256,
            profile: file.profile,
            target,
        });
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Layout {
        root: std::path::PathBuf,
    }

    impl Layout {
        fn new(name: &str, state: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("umml-diagnose-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("root");
            fs::write(root.join("active.json"), state).expect("state");
            Self { root }
        }
    }

    impl Drop for Layout {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    const STATE: &str = r#"{
      "version": 2,
      "files": {
        "dd/recover": {
          "owner": "Suki",
          "version": "1.2",
          "sha256": "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511",
          "profile": "Global Main"
        }
      }
    }"#;

    #[test]
    fn attributes_a_file_to_its_mod() {
        let layout = Layout::new("blame", STATE);
        let index = KnownTargets::new(["dd/recover".to_string()]);
        let report = diagnose(&layout.root, &index).expect("diagnose");
        assert_eq!(report.len(), 1);
        assert_eq!(report[0].owner, "Suki");
        assert_eq!(report[0].mod_version, "1.2");
        assert_eq!(report[0].profile, "Global Main");
        assert_eq!(report[0].target, TargetState::Present);
    }

    #[test]
    fn marks_a_path_the_game_no_longer_knows() {
        let layout = Layout::new("orphan", STATE);
        let index = KnownTargets::new(Vec::<String>::new());
        let report = diagnose(&layout.root, &index).expect("diagnose");
        assert_eq!(report[0].target, TargetState::Orphaned);
    }

    struct Unreadable;

    impl TargetIndex for Unreadable {
        fn contains(&self, _relative: &str) -> Result<bool, String> {
            Err("metadata unreadable".to_string())
        }
    }

    #[test]
    fn does_not_guess_when_the_index_cannot_answer() {
        let layout = Layout::new("unknown", STATE);
        let report = diagnose(&layout.root, &Unreadable).expect("diagnose");
        assert_eq!(report[0].target, TargetState::Unknown);
    }

    #[test]
    fn refuses_to_invent_state() {
        let root = std::env::temp_dir().join(format!("umml-diagnose-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        let index = KnownTargets::new(Vec::<String>::new());
        assert!(matches!(
            diagnose(&root, &index),
            Err(DiagnoseError::MissingState)
        ));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_a_malformed_state_document() {
        let layout = Layout::new("malformed", "{not json");
        let index = KnownTargets::new(Vec::<String>::new());
        assert!(matches!(
            diagnose(&layout.root, &index),
            Err(DiagnoseError::InvalidState(_))
        ));
    }

    #[test]
    fn is_read_only() {
        let layout = Layout::new("readonly", STATE);
        let index = KnownTargets::new(["dd/recover".to_string()]);
        let before = fs::read(layout.root.join("active.json")).expect("state");
        let entries_before = fs::read_dir(&layout.root).expect("list").count();
        diagnose(&layout.root, &index).expect("diagnose");
        let after = fs::read(layout.root.join("active.json")).expect("state");
        let entries_after = fs::read_dir(&layout.root).expect("list").count();
        assert_eq!(before, after);
        assert_eq!(entries_before, entries_after);
    }
}
