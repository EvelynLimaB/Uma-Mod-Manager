use crate::baseline::Sha256Hex;
use crate::target::TargetId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Schema version of the deployment journal.
pub const JOURNAL_VERSION: u32 = 2;

/// Durable transaction phases (`docs/PORT_SPEC.md` §6).
///
/// `Snapshotting` cannot have modified the game, so recovery deletes it.
/// `Applying` is written only after every snapshot exists, so it licenses a
/// rollback. `Committed` means the active state was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JournalPhase {
    Snapshotting,
    Applying,
    Committed,
}

impl JournalPhase {
    /// Whether a transaction in this phase may have touched the game.
    pub fn may_have_mutated(self) -> bool {
        matches!(self, Self::Applying | Self::Committed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotEntry {
    pub existed: bool,
    pub sha256: Sha256Hex,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Journal {
    pub version: u32,
    pub transaction_id: String,
    pub target_id: TargetId,
    pub dat_path: String,
    pub phase: JournalPhase,
    pub manifest: BTreeMap<String, SnapshotEntry>,
    #[serde(default)]
    pub updated_at: String,
}

impl Journal {
    /// A journal for another installation must never be applied here.
    pub fn belongs_to(&self, target: &TargetId) -> bool {
        &self.target_id == target
    }

    pub fn supports_this_build(&self) -> bool {
        self.version >= 1 && self.version <= JOURNAL_VERSION
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511";

    fn sample() -> Journal {
        let mut manifest = BTreeMap::new();
        manifest.insert(
            "dd/recover".to_string(),
            SnapshotEntry { existed: true, sha256: Sha256Hex::parse(DIGEST).expect("digest") },
        );
        Journal {
            version: JOURNAL_VERSION,
            transaction_id: "apply-6372e5015373c3558c7f-interrupted".to_string(),
            target_id: TargetId::from_canonical("/fixture/game/Persistent/dat"),
            dat_path: "/fixture/game/Persistent/dat".to_string(),
            phase: JournalPhase::Applying,
            manifest,
            updated_at: "2026-01-01T00:00:00+00:00".to_string(),
        }
    }

    #[test]
    fn round_trips_through_json() {
        let journal = sample();
        let text = serde_json::to_string(&journal).expect("serialise");
        let parsed: Journal = serde_json::from_str(&text).expect("deserialise");
        assert_eq!(parsed.transaction_id, journal.transaction_id);
        assert_eq!(parsed.phase, JournalPhase::Applying);
        assert_eq!(parsed.target_id, journal.target_id);
    }

    #[test]
    fn writes_the_phase_as_the_python_build_reads_it() {
        let text = serde_json::to_string(&sample()).expect("serialise");
        assert!(text.contains("\"phase\":\"applying\""), "got {text}");
    }

    #[test]
    fn rejects_a_journal_from_another_target() {
        let journal = sample();
        let other = TargetId::from_canonical("/somewhere/else");
        assert!(journal.belongs_to(&journal.target_id.clone()));
        assert!(!journal.belongs_to(&other));
    }

    #[test]
    fn snapshotting_cannot_have_mutated_the_game() {
        assert!(!JournalPhase::Snapshotting.may_have_mutated());
        assert!(JournalPhase::Applying.may_have_mutated());
        assert!(JournalPhase::Committed.may_have_mutated());
    }

    #[test]
    fn a_future_schema_is_not_silently_accepted() {
        let mut journal = sample();
        journal.version = JOURNAL_VERSION + 1;
        assert!(!journal.supports_this_build());
    }
}
