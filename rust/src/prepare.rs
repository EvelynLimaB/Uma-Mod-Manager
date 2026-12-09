//! Turning a mod's source bundle into the bytes the game expects.
//!
//! The chain, verified against the reference build and public prior art:
//! read the AssetBundle name → look it up in the metadata → derive the target
//! path and the per-bundle XOR key → decode from byte 256 → write.
//!
//! Acceptance is byte equality with the reference prepared cache, not "looks
//! right": the prepared cache produced by the Python build is the oracle.

use crate::bundle::{asset_bundle_name, BundleError};
use crate::meta::{MetaError, Metadata};
use crate::safety::{atomic_write, path_under, SafetyError};
use sha2::{Digest, Sha256};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Base vector for the rolling keystream, public and stable across patches.
pub const ASSET_BUNDLE_BASE: [u8; 11] = [
    0x53, 0x2B, 0x46, 0x31, 0xE4, 0xA7, 0xB9, 0x47, 0x3E, 0x7C, 0xFB,
];

/// The first bytes of a bundle are left untouched; decoding starts here.
pub const DECODE_OFFSET: usize = 256;

#[derive(Debug)]
pub enum PrepareError {
    Io(io::Error),
    Bundle(BundleError),
    Meta(MetaError),
    Safety(SafetyError),
    /// The bundle is valid but its name is not in this game version's metadata.
    Unmapped(String),
}

impl fmt::Display for PrepareError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Bundle(error) => write!(formatter, "{error}"),
            Self::Meta(error) => write!(formatter, "{error}"),
            Self::Safety(error) => write!(formatter, "{error}"),
            Self::Unmapped(name) => write!(
                formatter,
                "{name} is not present in this game version's metadata; the mod was built for another version"
            ),
        }
    }
}

impl std::error::Error for PrepareError {}

impl From<io::Error> for PrepareError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<BundleError> for PrepareError {
    fn from(error: BundleError) -> Self {
        Self::Bundle(error)
    }
}

impl From<MetaError> for PrepareError {
    fn from(error: MetaError) -> Self {
        Self::Meta(error)
    }
}

impl From<SafetyError> for PrepareError {
    fn from(error: SafetyError) -> Self {
        Self::Safety(error)
    }
}

#[derive(Debug, Clone)]
pub struct PreparedBundle {
    /// The name the metadata knows, without the Unity variant suffix.
    pub asset_name: String,
    /// Path inside the game's `dat`, `bundle[0:2]/bundle`.
    pub target: String,
    /// Per-bundle key from the metadata; `0` means unencrypted.
    pub bundle_key: i64,
    pub bytes: Vec<u8>,
    pub sha256: String,
}

/// Decode one source bundle. Nothing is written.
pub fn decode_bundle(source: &Path, metadata: &Metadata) -> Result<PreparedBundle, PrepareError> {
    let mut bytes = fs::read(source)?;
    let asset_name = asset_bundle_name(&bytes)?.ok_or_else(|| {
        PrepareError::Bundle(BundleError::Read("no AssetBundle object".to_string()))
    })?;
    let entry = metadata
        .entry(&asset_name)?
        .ok_or_else(|| PrepareError::Unmapped(asset_name.clone()))?;

    let bundle_key = entry.bundle_key;
    decode_in_place(&mut bytes, bundle_key);

    Ok(PreparedBundle {
        asset_name,
        target: entry.target_path(),
        bundle_key,
        sha256: sha256_hex(&bytes),
        bytes,
    })
}

/// Write a decoded bundle under `root` at its target path.
pub fn write_prepared(prepared: &PreparedBundle, root: &Path) -> Result<PathBuf, PrepareError> {
    let path = path_under(root, &prepared.target)?;
    atomic_write(&path, &prepared.bytes)?;
    Ok(path)
}

/// XOR every byte from 256 onward with the rolling 88-byte keystream.
///
/// The keystream is `base[(i % 88) >> 3] ^ key[(i % 88) & 7]`, built here as a
/// flat array first. Indexing it naively as `base[i % 11] ^ key[i % 8]` produces
/// a different stream and corrupts the bundle.
pub fn decode_in_place(bytes: &mut [u8], bundle_key: i64) {
    if bundle_key == 0 || bytes.len() <= DECODE_OFFSET {
        return;
    }
    let stream = keystream(bundle_key);
    for (index, byte) in bytes.iter_mut().enumerate().skip(DECODE_OFFSET) {
        *byte ^= stream[index % stream.len()];
    }
}

pub fn keystream(bundle_key: i64) -> [u8; 88] {
    let key = bundle_key.to_le_bytes();
    let mut stream = [0u8; 88];
    for (index, base) in ASSET_BUNDLE_BASE.iter().enumerate() {
        for offset in 0..8 {
            stream[index * 8 + offset] = base ^ key[offset];
        }
    }
    stream
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keystream_is_88_bytes_of_base_xor_key() {
        let stream = keystream(0x0102_0304_0506_0708);
        assert_eq!(stream.len(), 88);
        // Little-endian key: byte 0 is 0x08, so the first stream byte is 0x53 ^ 0x08.
        assert_eq!(stream[0], 0x53 ^ 0x08);
        assert_eq!(stream[1], 0x53 ^ 0x07);
        assert_eq!(stream[8], ASSET_BUNDLE_BASE[1] ^ 0x08);
        // Index 87 is base[10] with key byte 7, which is 0x01 for this key.
        assert_eq!(stream[87], ASSET_BUNDLE_BASE[10] ^ 0x01);
    }

    #[test]
    fn a_zero_key_leaves_the_bytes_alone() {
        let mut bytes = vec![7u8; 512];
        decode_in_place(&mut bytes, 0);
        assert!(bytes.iter().all(|byte| *byte == 7));
    }

    #[test]
    fn decoding_starts_at_byte_256() {
        let mut bytes = vec![0u8; 512];
        decode_in_place(&mut bytes, 12345);
        assert!(bytes[..DECODE_OFFSET].iter().all(|byte| *byte == 0));
        assert!(bytes[DECODE_OFFSET..].iter().any(|byte| *byte != 0));
    }

    #[test]
    fn short_input_is_left_alone() {
        let mut bytes = vec![1u8; 100];
        decode_in_place(&mut bytes, 999);
        assert!(bytes.iter().all(|byte| *byte == 1));
    }

    /// Acceptance against the reference build: the decoded bytes must equal the
    /// prepared cache the Python engine produced for the same source.
    #[test]
    fn reproduces_the_reference_prepared_bundle() {
        let (Ok(source), Ok(expected), Ok(meta_path), Ok(key)) = (
            std::env::var("UMML_PREPARE_SOURCE"),
            std::env::var("UMML_PREPARE_EXPECTED"),
            std::env::var("UMML_REAL_META"),
            std::env::var("UMML_REAL_META_KEY"),
        ) else {
            return;
        };
        let key = crate::meta::MetadataKey::parse(&key).expect("key");
        let metadata = Metadata::open(Path::new(&meta_path), &key).expect("metadata");

        let prepared = decode_bundle(Path::new(&source), &metadata).expect("prepare");
        let expected = fs::read(&expected).expect("expected bytes");

        assert_eq!(prepared.target, "3G/3GKR4DTP2DFQK44UMBAYGQYEZHSTBSTI");
        assert_eq!(prepared.bytes.len(), expected.len());
        assert_eq!(prepared.sha256, sha256_hex(&expected));
        assert_eq!(
            prepared.bytes, expected,
            "decoded bytes differ from the reference"
        );
    }
}
