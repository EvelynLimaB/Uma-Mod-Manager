use crate::safety::{atomic_copy_file, sha256_file};
use crate::scope::DeploymentScope;
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// A validated SHA-256 digest: 64 hexadecimal characters, lowercased.
///
/// The only way to obtain one is to parse a candidate, so a baseline or journal
/// entry cannot hold an arbitrary string by accident.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sha256Hex(String);

#[derive(Debug, PartialEq, Eq)]
pub struct InvalidDigest;

impl fmt::Display for InvalidDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("expected 64 hexadecimal characters")
    }
}

impl std::error::Error for InvalidDigest {}

impl Sha256Hex {
    pub fn parse(value: &str) -> Result<Self, InvalidDigest> {
        let text = value.trim();
        if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(InvalidDigest);
        }
        Ok(Self(text.to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Sha256Hex {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Serialize for Sha256Hex {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Sha256Hex {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(de::Error::custom)
    }
}

/// A captured vanilla file, tied to the installation **and game version** it was
/// captured from.
///
/// It is deliberately not possible to restore one directly: `Baseline::verify`
/// is the only way to reach `restore`, and it refuses a scope mismatch. A stale
/// baseline therefore cannot be applied by forgetting a check — there is no API
/// that accepts it.
pub struct Baseline {
    scope: DeploymentScope,
    digest: Sha256Hex,
    payload: PathBuf,
}

/// Proof that a `Baseline` was captured for the installation being deployed to
/// right now. Carrying this type is what allows `restore` to be called.
pub struct VerifiedBaseline<'a> {
    baseline: &'a Baseline,
}

#[derive(Debug, PartialEq, Eq)]
pub struct StaleBaseline {
    pub captured_target: String,
    pub captured_metadata: String,
    pub live_target: String,
    pub live_metadata: String,
}

impl fmt::Display for StaleBaseline {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.captured_target != self.live_target {
            write!(
                formatter,
                "the vanilla baseline belongs to another game installation \
                 (captured for {}, deploying to {})",
                self.captured_target, self.live_target
            )
        } else {
            write!(
                formatter,
                "the vanilla baseline was captured against a different game version \
                 (metadata {} vs {}); refresh it explicitly before restoring",
                &self.captured_metadata[..8.min(self.captured_metadata.len())],
                &self.live_metadata[..8.min(self.live_metadata.len())]
            )
        }
    }
}

impl std::error::Error for StaleBaseline {}

impl Baseline {
    pub fn capture(scope: DeploymentScope, digest: Sha256Hex, payload: PathBuf) -> Self {
        Self {
            scope,
            digest,
            payload,
        }
    }

    pub fn scope(&self) -> &DeploymentScope {
        &self.scope
    }

    pub fn digest(&self) -> &Sha256Hex {
        &self.digest
    }

    /// The only path from a stored baseline to a restore.
    pub fn verify(&self, live: &DeploymentScope) -> Result<VerifiedBaseline<'_>, StaleBaseline> {
        if &self.scope != live {
            return Err(StaleBaseline {
                captured_target: self.scope.target().to_string(),
                captured_metadata: self.scope.metadata().to_string(),
                live_target: live.target().to_string(),
                live_metadata: live.metadata().to_string(),
            });
        }
        Ok(VerifiedBaseline { baseline: self })
    }

    /// Undo path: a restore only needs the baseline to belong to this
    /// installation. The game version is deliberately not a gate here — refusing
    /// to undo a broken install because `meta` changed is the worst failure
    /// mode. Whether the file is still ours is checked by the caller.
    pub fn verify_target(
        &self,
        target: &crate::target::TargetId,
    ) -> Result<VerifiedBaseline<'_>, StaleBaseline> {
        if self.scope.target() != target {
            return Err(StaleBaseline {
                captured_target: self.scope.target().to_string(),
                captured_metadata: self.scope.metadata().to_string(),
                live_target: target.to_string(),
                live_metadata: self.scope.metadata().to_string(),
            });
        }
        Ok(VerifiedBaseline { baseline: self })
    }
}

impl<'a> VerifiedBaseline<'a> {
    pub fn payload(&self) -> &'a Path {
        &self.baseline.payload
    }

    pub fn digest(&self) -> &'a Sha256Hex {
        &self.baseline.digest
    }
}

/// Restore a verified baseline and confirm the bytes that landed on disk.
///
/// The stored payload is checked against its digest **before** the copy: writing
/// first and complaining afterwards leaves the game file corrupted, which is worse
/// than refusing.
pub fn restore(baseline: VerifiedBaseline<'_>, target: &Path) -> io::Result<()> {
    let stored = sha256_file(baseline.payload())?;
    if stored != baseline.digest().as_str() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "stored baseline does not match its digest; nothing was written",
        ));
    }
    atomic_copy_file(baseline.payload(), target)?;
    let restored = sha256_file(target)?;
    if restored != baseline.digest().as_str() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "restored baseline verification failed",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const VALID: &str = "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511";

    fn scope(name: &str, dat: &Path, meta: &Path) -> DeploymentScope {
        fs::create_dir_all(dat).expect("dat");
        fs::write(meta, format!("meta-{name}")).expect("meta");
        DeploymentScope::current(dat, meta).expect("scope")
    }

    #[test]
    fn the_digest_and_its_error_always_print_something() {
        assert_eq!(Sha256Hex::parse(VALID).expect("valid").to_string(), VALID);
        let invalid = Sha256Hex::parse("not-a-digest").expect_err("invalid");
        let text = invalid.to_string();
        assert!(
            !text.trim().is_empty(),
            "an invalid digest explains nothing"
        );
    }

    #[test]
    fn accepts_a_real_digest() {
        assert_eq!(Sha256Hex::parse(VALID).expect("valid").as_str(), VALID);
    }

    #[test]
    fn uppercases_are_normalised() {
        let upper = VALID.to_ascii_uppercase();
        assert_eq!(Sha256Hex::parse(&upper).expect("valid").as_str(), VALID);
    }

    #[test]
    fn rejects_anything_else() {
        let too_long = format!("{VALID}0");
        let non_hex = "z".repeat(64);
        let short = &VALID[..63];
        for candidate in ["", "abc", short, too_long.as_str(), non_hex.as_str()] {
            assert!(
                Sha256Hex::parse(candidate).is_err(),
                "accepted {candidate:?}"
            );
        }
    }

    #[test]
    fn rejects_a_malformed_digest_at_deserialize_time() {
        let result: Result<Sha256Hex, _> = serde_json::from_str("\"not-a-digest\"");
        assert!(result.is_err());
    }

    #[test]
    fn a_baseline_cannot_be_restored_against_another_installation() {
        let root =
            std::env::temp_dir().join(format!("umml-baseline-target-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let captured = scope("a", &root.join("a/dat"), &root.join("a/meta"));
        let live = scope("b", &root.join("b/dat"), &root.join("b/meta"));
        let baseline = Baseline::capture(
            captured,
            Sha256Hex::parse(VALID).expect("digest"),
            root.join("payload"),
        );

        let error = baseline.verify(&live).err().expect("must be stale");
        assert_ne!(error.captured_target, error.live_target);
        assert!(error.to_string().contains("another game installation"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_baseline_captured_before_a_patch_cannot_be_restored_after_it() {
        let root =
            std::env::temp_dir().join(format!("umml-baseline-version-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dat = root.join("dat");
        let meta = root.join("meta");
        let before = scope("v1", &dat, &meta);

        let baseline = Baseline::capture(
            before,
            Sha256Hex::parse(VALID).expect("digest"),
            root.join("payload"),
        );

        fs::write(&meta, b"meta-v2-after-patch").expect("patch");
        let after = DeploymentScope::current(&dat, &meta).expect("scope");

        let error = baseline.verify(&after).err().expect("must be stale");
        assert!(
            error.to_string().contains("different game version"),
            "got {error}"
        );
        assert_eq!(error.captured_target, error.live_target);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_verified_baseline_restores_and_checks_the_bytes() {
        let root =
            std::env::temp_dir().join(format!("umml-baseline-restore-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        let dat = root.join("dat");
        let meta = root.join("meta");
        let live = scope("v1", &dat, &meta);

        let payload = root.join("vanilla");
        fs::write(&payload, b"before-apply").expect("payload");
        let digest = Sha256Hex::parse(&sha256_file(&payload).expect("hash")).expect("digest");
        let baseline = Baseline::capture(live.clone(), digest, payload);

        let target = dat.join("dd").join("recover");
        fs::create_dir_all(target.parent().expect("parent")).expect("dir");
        fs::write(&target, b"modified").expect("target");

        let verified = baseline.verify(&live).expect("same scope");
        restore(verified, &target).expect("restore");

        assert_eq!(fs::read(&target).expect("read"), b"before-apply");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn restore_refuses_a_payload_that_does_not_match_the_digest() {
        let root =
            std::env::temp_dir().join(format!("umml-baseline-tampered-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        let dat = root.join("dat");
        let meta = root.join("meta");
        let live = scope("v1", &dat, &meta);

        let payload = root.join("vanilla");
        fs::write(&payload, b"tampered").expect("payload");
        let baseline = Baseline::capture(
            live.clone(),
            Sha256Hex::parse(VALID).expect("digest"),
            payload,
        );

        let target = root.join("target");
        let verified = baseline.verify(&live).expect("same scope");
        assert!(restore(verified, &target).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
