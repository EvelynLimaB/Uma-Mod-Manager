use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};
use std::fmt;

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

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = "79d9cd726d03ccab8bbcf7ad591f69fcf99c8895e834a82d1153615e950d0511";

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
            assert!(Sha256Hex::parse(candidate).is_err(), "accepted {candidate:?}");
        }
    }

    #[test]
    fn rejects_a_malformed_digest_at_deserialize_time() {
        let result: Result<Sha256Hex, _> = serde_json::from_str("\"not-a-digest\"");
        assert!(result.is_err());
    }
}
