//! Reading the AssetBundle name out of a UnityFS bundle.
//!
//! The metadata table keys on that name, so this is the bridge between a mod's
//! source file and the game asset it replaces. Only class 142 (AssetBundle) is
//! read; everything else is ignored.

use std::fmt;
use unityfs::{Bundle, Reader, SerializedFile};

/// UnityFS `AssetBundle` class id.
const ASSET_BUNDLE_CLASS: i32 = 142;

#[derive(Debug)]
pub enum BundleError {
    NotABundle,
    Read(String),
}

impl fmt::Display for BundleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotABundle => formatter.write_str("not a UnityFS bundle"),
            Self::Read(message) => write!(formatter, "could not read the bundle: {message}"),
        }
    }
}

impl std::error::Error for BundleError {}

/// The bundle's own name, with the Unity variant suffix removed.
///
/// `unityfs` panics when asked to parse `.resS` resource streams, so those
/// entries are skipped before any parsing. The crate has no upstream issue for
/// it; this is our mitigation, not a workaround for a known fix.
pub fn asset_bundle_name(bytes: &[u8]) -> Result<Option<String>, BundleError> {
    if !unityfs::is_unity_bundle(bytes) {
        return Err(BundleError::NotABundle);
    }
    // The parser panics on some real bundles (an unreported `.resS` case, and at
    // least one capacity overflow). A third-party parser must not take the
    // application down, so a panic becomes an error — and its message is not
    // printed, because a panic here is an expected input condition, not a bug in
    // this process.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parse_name(bytes)));
    std::panic::set_hook(previous);
    match outcome {
        Ok(result) => result,
        Err(_) => Err(BundleError::Read("the bundle parser panicked".to_string())),
    }
}

fn parse_name(bytes: &[u8]) -> Result<Option<String>, BundleError> {
    if !unityfs::is_unity_bundle(bytes) {
        return Err(BundleError::NotABundle);
    }
    let mut reader = Reader::new(bytes.to_vec(), unityfs::UnityVersion::default());
    let bundle = Bundle::read(&mut reader).map_err(BundleError::Read)?;
    let engine_version = bundle.engine_version;

    for entry in bundle.files {
        if entry.name.ends_with(".resS") || entry.name.ends_with(".resource") {
            continue;
        }
        let mut reader = Reader::new(entry.data, engine_version);
        let file = SerializedFile::read(&mut reader);
        for object in file.objects.iter() {
            if object.class_id != ASSET_BUNDLE_CLASS {
                continue;
            }
            if let Some(name) = object.read_name(&mut reader, &file.ref_types) {
                return Ok(Some(strip_variant(&name)));
            }
        }
    }
    Ok(None)
}

/// `mtl_chr1017_00_hair.a` becomes `mtl_chr1017_00_hair`, matching the metadata
/// table which stores the name without the variant suffix.
fn strip_variant(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.is_empty() => stem.to_string(),
        _ => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_a_variant_suffix() {
        assert_eq!(
            strip_variant(
                "sourceresources/3d/chara/head/chr1017_00/materials/mtl_chr1017_00_hair.a"
            ),
            "sourceresources/3d/chara/head/chr1017_00/materials/mtl_chr1017_00_hair"
        );
        assert_eq!(strip_variant("shader.a"), "shader");
        assert_eq!(strip_variant("shader"), "shader");
    }

    #[test]
    fn refuses_bytes_that_are_not_a_bundle() {
        assert!(matches!(
            asset_bundle_name(b"not a bundle at all"),
            Err(BundleError::NotABundle)
        ));
    }

    /// Integration check against a real bundle, skipped unless configured.
    #[test]
    fn reads_the_real_bundle_when_configured() {
        let Ok(path) = std::env::var("UMML_PREPARE_SOURCE") else {
            return;
        };
        let bytes = std::fs::read(&path).expect("read source bundle");
        let name = asset_bundle_name(&bytes)
            .expect("parse")
            .expect("bundle name present");
        assert!(
            !name.ends_with(".a"),
            "variant suffix should be stripped, got {name}"
        );
        assert!(name.contains('/') || !name.is_empty());
    }
}
