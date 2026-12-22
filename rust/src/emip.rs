//! UABE Mod Installer packages (`EMIP`).
//!
//! Some GameBanana mods ship as an `.exe` built with UABE's Mod Installer instead of a
//! UMML folder. The executable carries an appended package: the `EMIP` magic, the mod
//! name and author, a class database, and a list of game files with object replacers.
//!
//! Only what the manager can apply is understood here: whole-object replacement inside
//! a Unity serialized file. Bundle and Resources replacers, asset removal, and embedded
//! type info return `Unsupported` instead of being skipped silently — a mod that does
//! more than we can do must not be half-applied.
//!
//! The layout is the one UABE's own `InstallerDataFormat.cpp` reads.

use std::fmt;

const MAGIC: &[u8; 4] = b"EMIP";

#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    pub name: String,
    pub creators: String,
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    /// Path as the installer stores it, relative to the game root:
    /// `.\UmamusumePrettyDerby_Data\resources.assets`.
    pub path: String,
    pub kind: Kind,
    pub replacers: Vec<Replacer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Assets,
    Bundle,
    Resources,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Replacer {
    /// Replace one serialized object, keeping its class and path id.
    ReplaceObject {
        path_id: u64,
        class_id: i32,
        bytes: Vec<u8>,
    },
}

#[derive(Debug)]
pub enum EmipError {
    NotEmip,
    Truncated,
    Malformed(String),
    Unsupported(String),
}

impl fmt::Display for EmipError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotEmip => write!(formatter, "not a UABE mod installer package"),
            Self::Truncated => write!(formatter, "the package ends before it is complete"),
            Self::Malformed(detail) => write!(formatter, "malformed package: {detail}"),
            Self::Unsupported(detail) => {
                write!(formatter, "unsupported installer content: {detail}")
            }
        }
    }
}

impl std::error::Error for EmipError {}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], EmipError> {
        let end = self.pos.checked_add(count).ok_or(EmipError::Truncated)?;
        if end > self.data.len() {
            return Err(EmipError::Truncated);
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, EmipError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, EmipError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, EmipError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64, EmipError> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn i32(&mut self) -> Result<i32, EmipError> {
        Ok(self.u32()? as i32)
    }

    fn string16(&mut self) -> Result<String, EmipError> {
        let length = self.u16()? as usize;
        let bytes = self.take(length)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
}

/// Parse an installer package out of an executable or a plain package file.
///
/// The package is appended after the PE image, so the magic is searched for and the
/// first position whose parse consumes the rest of the file wins.
pub fn parse(bytes: &[u8]) -> Result<Package, EmipError> {
    let mut start = 0usize;
    let mut last: Option<EmipError> = None;
    while let Some(offset) = find(&bytes[start..], MAGIC) {
        let at = start + offset;
        match parse_at(&bytes[at..]) {
            Ok(package) => return Ok(package),
            Err(error @ EmipError::Unsupported(_)) => return Err(error),
            Err(error) => last = Some(error),
        }
        start = at + 1;
    }
    Err(last.unwrap_or(EmipError::NotEmip))
}

fn find(haystack: &[u8], needle: &[u8; 4]) -> Option<usize> {
    haystack.windows(4).position(|window| window == needle)
}

fn parse_at(data: &[u8]) -> Result<Package, EmipError> {
    let mut cursor = Cursor { data, pos: 0 };
    if cursor.take(4)? != MAGIC {
        return Err(EmipError::NotEmip);
    }
    let version = cursor.u8()?;
    if version > 2 {
        return Err(EmipError::Malformed(format!("EMIP version {version}")));
    }
    let name = cursor.string16()?;
    let creators = cursor.string16()?;
    let _description = cursor.string16()?;
    skip_class_database(&mut cursor)?;

    let asset_count = cursor.u32()?;
    let mut assets = Vec::new();
    for _ in 0..asset_count {
        let kind = match cursor.u8()? {
            0 => Kind::Assets,
            1 => Kind::Bundle,
            2 => Kind::Resources,
            other => return Err(EmipError::Malformed(format!("asset kind {other}"))),
        };
        let path = cursor.string16()?;
        let replacer_count = cursor.u32()?;
        let mut replacers = Vec::new();
        match kind {
            Kind::Assets => {
                for _ in 0..replacer_count {
                    replacers.push(read_asset_replacer(&mut cursor)?);
                }
            }
            other => {
                return Err(EmipError::Unsupported(format!(
                    "{other:?} replacers in {path}"
                )))
            }
        }
        assets.push(Asset {
            path,
            kind,
            replacers,
        });
    }

    if cursor.pos != data.len() {
        return Err(EmipError::Malformed(format!(
            "{} bytes left after the package",
            data.len() - cursor.pos
        )));
    }
    Ok(Package {
        name,
        creators,
        assets,
    })
}

/// Skip the embedded `ClassDatabaseFile` (`cldb`).
///
/// It is only needed by UABE to show type names; the replacers in this package carry
/// raw object bytes. The header says how big the (possibly compressed) body is.
fn skip_class_database(cursor: &mut Cursor<'_>) -> Result<(), EmipError> {
    if cursor.take(4)? != b"cldb" {
        return Err(EmipError::Malformed("expected cldb".to_string()));
    }
    let version = cursor.u8()?;
    if version >= 4 {
        cursor.u8()?; // flags
    }
    let (compression, compressed, uncompressed) = if version >= 2 {
        let compression = cursor.u8()?;
        let compressed = cursor.u32()?;
        let uncompressed = cursor.u32()?;
        (compression, compressed, uncompressed)
    } else {
        (0, 0, 0)
    };
    if version == 0 {
        let count = cursor.u8()? as usize;
        cursor.take(count)?;
    } else {
        let count = cursor.u8()? as usize;
        for _ in 0..count {
            let length = cursor.u8()? as usize;
            cursor.take(length)?;
        }
    }
    let _string_table_length = cursor.u32()?;
    let _string_table_position = cursor.u32()?;
    match compression {
        1 | 2 => {
            cursor.take(compressed as usize)?;
        }
        other => {
            return Err(EmipError::Unsupported(format!(
                "class database compression {other}"
            )))
        }
    }
    let _ = uncompressed;
    Ok(())
}

fn read_asset_replacer(cursor: &mut Cursor<'_>) -> Result<Replacer, EmipError> {
    let replacer_type = cursor.u16()?;
    let file_version = cursor.u8()?;
    let base_version = if file_version >= 1 { cursor.u8()? } else { 0 };
    let _file_id = cursor.u32()?;
    let path_id = cursor.u64()?;
    let class_id = cursor.i32()?;
    let _mono_script_index = cursor.u16()?;
    if base_version >= 1 {
        let count = cursor.u32()? as usize;
        cursor.take(count.saturating_mul(12))?;
    }

    match replacer_type {
        // AssetModifierFromMemory: the whole object, ready to write.
        2 => {
            if file_version >= 1 {
                let modifier_base_version = cursor.u8()?;
                if modifier_base_version != 0 {
                    return Err(EmipError::Unsupported(format!(
                        "modifier base version {modifier_base_version}"
                    )));
                }
                let has_properties_hash = cursor.u8()?;
                if has_properties_hash != 0 {
                    cursor.take(16)?;
                }
                let has_script_id_hash = cursor.u8()?;
                if has_script_id_hash != 0 {
                    cursor.take(16)?;
                }
                let has_type_info = cursor.u8()?;
                if has_type_info != 0 {
                    return Err(EmipError::Unsupported(
                        "per-replacer type information".to_string(),
                    ));
                }
            }
            let size = cursor.u64()? as usize;
            let bytes = cursor.take(size)?.to_vec();
            Ok(Replacer::ReplaceObject {
                path_id,
                class_id,
                bytes,
            })
        }
        // AssetRemover, ModifierFromReader, ModifierFromFile, Dependencies.
        0 => Err(EmipError::Unsupported("asset removal".to_string())),
        1 | 3 => Err(EmipError::Unsupported(
            "asset modifier from reader or file".to_string(),
        )),
        other => Err(EmipError::Unsupported(format!(
            "asset replacer type {other}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn string16(text: &str) -> Vec<u8> {
        let mut out = (text.len() as u16).to_le_bytes().to_vec();
        out.extend_from_slice(text.as_bytes());
        out
    }

    /// Build the smallest package the reader accepts: one file, one object replacement.
    fn sample(object: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.push(2); // version
        out.extend(string16("Sample Mod"));
        out.extend(string16("Someone"));
        out.extend(string16("")); // description
        out.extend_from_slice(b"cldb");
        out.push(3); // file version
        out.push(1); // lz4
        out.extend_from_slice(&0u32.to_le_bytes()); // compressed size
        out.extend_from_slice(&0u32.to_le_bytes()); // uncompressed size
        out.push(0); // unity version count
        out.extend_from_slice(&0u32.to_le_bytes()); // string table length
        out.extend_from_slice(&0u32.to_le_bytes()); // string table position
        out.extend_from_slice(&1u32.to_le_bytes()); // one asset
        out.push(0); // Assets
        out.extend(string16(".\\Game_Data\\resources.assets"));
        out.extend_from_slice(&1u32.to_le_bytes()); // one replacer
        out.extend_from_slice(&2u16.to_le_bytes()); // AssetModifierFromMemory
        out.push(1); // file version
        out.push(1); // base version
        out.extend_from_slice(&0u32.to_le_bytes()); // file id
        out.extend_from_slice(&105u64.to_le_bytes()); // path id
        out.extend_from_slice(&28i32.to_le_bytes()); // class id
        out.extend_from_slice(&0xFFFFu16.to_le_bytes()); // mono script index
        out.extend_from_slice(&0u32.to_le_bytes()); // preload dependencies
        out.push(0); // modifier base version
        out.push(0); // properties hash
        out.push(0); // script id hash
        out.push(0); // type info
        out.extend_from_slice(&(object.len() as u64).to_le_bytes());
        out.extend_from_slice(object);
        out
    }

    #[test]
    fn reads_a_package_appended_to_an_executable() {
        let mut file = b"MZ this is pretend to be an exe".to_vec();
        file.extend(sample(b"hello object"));
        let package = parse(&file).expect("package");
        assert_eq!(package.name, "Sample Mod");
        assert_eq!(package.creators, "Someone");
        assert_eq!(package.assets.len(), 1);
        assert_eq!(package.assets[0].path, ".\\Game_Data\\resources.assets");
        match &package.assets[0].replacers[0] {
            Replacer::ReplaceObject {
                path_id,
                class_id,
                bytes,
            } => {
                assert_eq!(*path_id, 105);
                assert_eq!(*class_id, 28);
                assert_eq!(bytes, b"hello object");
            }
        }
    }

    #[test]
    fn refuses_something_that_is_not_a_package() {
        assert!(matches!(
            parse(b"MZ a plain exe without a package"),
            Err(EmipError::NotEmip)
        ));
    }

    #[test]
    fn refuses_a_package_with_bundle_replacers() {
        let mut out = sample(b"x");
        let path = b".\\Game_Data\\resources.assets";
        let path_at = out.windows(path.len()).position(|w| w == path).expect("path");
        out[path_at - 3] = 1; // asset kind: Assets (0) -> Bundle (1)
        assert!(matches!(parse(&out), Err(EmipError::Unsupported(_))));
    }
}
