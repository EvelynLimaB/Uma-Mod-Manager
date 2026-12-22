//! Replacing one object inside a Unity serialized file (`resources.assets`).
//!
//! A UABE installer replaces whole serialized objects. Doing that means reading the
//! file's object table (path id, offset, size, type), writing the new bytes at the same
//! place, and shifting every object that comes after it. The header's file size and the
//! table entries move with it.
//!
//! Scope, deliberately narrow and checked: version 22, little-endian metadata, no
//! embedded type trees. Anything else is refused rather than guessed — a wrong rewrite
//! of `resources.assets` stops the game from starting.

use std::fmt;

#[derive(Debug, Clone)]
pub struct Header {
    pub version: u32,
    pub little_endian: bool,
    pub metadata_size: u64,
    pub file_size: u64,
    pub data_offset: u64,
}

#[derive(Debug, Clone)]
pub struct ObjectEntry {
    pub path_id: u64,
    /// Offset of the object data, relative to the data area.
    pub byte_start: u64,
    pub byte_size: u32,
    pub type_id: i32,
    /// Offset of the entry itself in the file, at the path id field.
    pub entry_offset: usize,
}

#[derive(Debug)]
pub enum PatchError {
    TooSmall,
    NotSupported(String),
    Malformed(String),
    MissingObject(u64),
    ClassMismatch {
        path_id: u64,
        expected: i32,
        found: i32,
    },
}

impl fmt::Display for PatchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooSmall => write!(formatter, "the file is too small to be a serialized file"),
            Self::NotSupported(detail) => write!(formatter, "unsupported serialized file: {detail}"),
            Self::Malformed(detail) => write!(formatter, "malformed serialized file: {detail}"),
            Self::MissingObject(path_id) => {
                write!(formatter, "no object with path id {path_id} in the file")
            }
            Self::ClassMismatch {
                path_id,
                expected,
                found,
            } => write!(
                formatter,
                "object {path_id} is class {found}, the package replaces class {expected}"
            ),
        }
    }
}

impl std::error::Error for PatchError {}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], PatchError> {
        let end = self.pos.checked_add(count).ok_or_else(|| {
            PatchError::Malformed("offset overflow".to_string())
        })?;
        if end > self.data.len() {
            return Err(PatchError::Malformed(format!(
                "read of {count} bytes at {} past the end",
                self.pos
            )));
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, PatchError> {
        Ok(self.take(1)?[0])
    }

    fn u16_le(&mut self) -> Result<u16, PatchError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32_le(&mut self) -> Result<u32, PatchError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i32_le(&mut self) -> Result<i32, PatchError> {
        Ok(self.u32_le()? as i32)
    }

    fn u64_le(&mut self) -> Result<u64, PatchError> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn cstring(&mut self) -> Result<(), PatchError> {
        while self.pos < self.data.len() {
            let byte = self.data[self.pos];
            self.pos += 1;
            if byte == 0 {
                return Ok(());
            }
        }
        Err(PatchError::Malformed("unterminated string".to_string()))
    }

    fn align(&mut self, to: usize) {
        let rest = self.pos % to;
        if rest != 0 {
            self.pos += to - rest;
        }
    }
}

fn be_u32(data: &[u8], at: usize) -> Result<u32, PatchError> {
    let b = data
        .get(at..at + 4)
        .ok_or(PatchError::TooSmall)?;
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn be_u64(data: &[u8], at: usize) -> Result<u64, PatchError> {
    let b = data
        .get(at..at + 8)
        .ok_or(PatchError::TooSmall)?;
    Ok(u64::from_be_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}

fn align8(value: u64) -> u64 {
    (value + 7) & !7
}

pub fn read_header(file: &[u8]) -> Result<Header, PatchError> {
    if file.len() < 48 {
        return Err(PatchError::TooSmall);
    }
    let version = be_u32(file, 8)?;
    if version != 22 {
        return Err(PatchError::NotSupported(format!("version {version}")));
    }
    let little_endian = file[16] == 0;
    if !little_endian {
        return Err(PatchError::NotSupported("big-endian metadata".to_string()));
    }
    Ok(Header {
        version,
        little_endian,
        metadata_size: be_u32(file, 20)? as u64,
        file_size: be_u64(file, 24)?,
        data_offset: be_u64(file, 32)?,
    })
}

/// Read the type table (class ids) and the object table.
pub fn read_layout(file: &[u8]) -> Result<(Vec<i32>, Vec<ObjectEntry>), PatchError> {
    let header = read_header(file)?;
    let metadata_end = 48usize
        .checked_add(header.metadata_size as usize)
        .ok_or_else(|| PatchError::Malformed("metadata size overflow".to_string()))?;
    if metadata_end > file.len() {
        return Err(PatchError::Malformed("metadata past the end".to_string()));
    }
    let mut reader = Reader {
        data: &file[48..metadata_end],
        pos: 0,
    };

    reader.cstring()?; // unity version
    reader.u32_le()?; // target platform
    let type_trees = reader.u8()?;
    if type_trees != 0 {
        return Err(PatchError::NotSupported(
            "embedded type trees".to_string(),
        ));
    }
    let type_count = reader.i32_le()?;
    if type_count < 0 {
        return Err(PatchError::Malformed(format!("type count {type_count}")));
    }
    let mut types = Vec::with_capacity(type_count as usize);
    for _ in 0..type_count {
        let class_id = reader.i32_le()?;
        let _stripped = reader.u8()?;
        let _script_type_index = reader.u16_le()?;
        if class_id == 114 {
            reader.take(16)?; // script id hash
        }
        reader.take(16)?; // old type hash
        types.push(class_id);
    }

    let object_count = reader.i32_le()?;
    if object_count < 0 {
        return Err(PatchError::Malformed(format!(
            "object count {object_count}"
        )));
    }
    let mut objects = Vec::with_capacity(object_count as usize);
    for _ in 0..object_count {
        reader.align(4);
        let entry_offset = 48 + reader.pos;
        let path_id = reader.u64_le()?;
        let byte_start = reader.u64_le()?;
        let byte_size = reader.u32_le()?;
        let type_id = reader.i32_le()?;
        objects.push(ObjectEntry {
            path_id,
            byte_start,
            byte_size,
            type_id,
            entry_offset,
        });
    }
    Ok((types, objects))
}

/// Replace the bytes of one object. Returns the size the object had before.
pub fn replace_object(
    file: &mut Vec<u8>,
    path_id: u64,
    class_id: i32,
    new_bytes: &[u8],
) -> Result<u32, PatchError> {
    let header = read_header(file)?;
    let (types, objects) = read_layout(file)?;

    let target = objects
        .iter()
        .find(|object| object.path_id == path_id)
        .ok_or(PatchError::MissingObject(path_id))?;
    let found_class = types
        .get(target.type_id as usize)
        .copied()
        .ok_or_else(|| PatchError::Malformed(format!("type id {}", target.type_id)))?;
    if found_class != class_id {
        return Err(PatchError::ClassMismatch {
            path_id,
            expected: class_id,
            found: found_class,
        });
    }

    let old_size = target.byte_size as u64;
    let new_size = new_bytes.len() as u64;
    if new_size > u32::MAX as u64 {
        return Err(PatchError::NotSupported("object larger than 4 GiB".to_string()));
    }
    let old_end = target.byte_start + old_size;
    let old_next = align8(old_end);
    let new_end = target.byte_start + new_size;
    let new_next = align8(new_end);
    let delta = new_next as i64 - old_next as i64;

    let data_start = header.data_offset as usize;
    if data_start as u64 + old_next > file.len() as u64 {
        return Err(PatchError::Malformed(format!(
            "object {path_id} runs past the end of the file"
        )));
    }

    // Refuse an overlapping neighbour: two objects sharing bytes means the table is not
    // what we think it is, and shifting would corrupt both.
    for object in &objects {
        if object.path_id == path_id {
            continue;
        }
        let other_start = object.byte_start;
        let other_end = align8(object.byte_start + object.byte_size as u64);
        if other_start < old_next && other_end > target.byte_start {
            return Err(PatchError::Malformed(format!(
                "object {path_id} overlaps object {}",
                object.path_id
            )));
        }
    }

    let relative_start = target.byte_start as usize;
    let relative_next = old_next as usize;
    let mut data = Vec::with_capacity(
        (file.len() - data_start) + if delta > 0 { delta as usize } else { 0 },
    );
    data.extend_from_slice(&file[data_start..data_start + relative_start]);
    data.extend_from_slice(new_bytes);
    data.resize(data.len() + (new_next - new_end) as usize, 0);
    data.extend_from_slice(&file[data_start + relative_next..]);

    // Table entries after the replaced object move by delta; the target keeps its
    // offset and gets the new size.
    for object in &objects {
        if object.path_id == path_id {
            let at = object.entry_offset + 16;
            file[at..at + 4].copy_from_slice(&(new_size as u32).to_le_bytes());
        } else if object.byte_start >= old_next {
            let at = object.entry_offset + 8;
            let shifted = (object.byte_start as i64 + delta) as u64;
            file[at..at + 8].copy_from_slice(&shifted.to_le_bytes());
        }
    }

    let new_file_size = header.file_size + delta as u64;
    file[24..32].copy_from_slice(&new_file_size.to_be_bytes());

    file.truncate(data_start);
    file.extend_from_slice(&data);
    Ok(old_size as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u32_le(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    /// Build a minimal version 22 file: two types (28, 114), three objects.
    fn sample() -> Vec<u8> {
        let mut meta = Vec::new();
        meta.extend_from_slice(b"2022.3.62f2\0");
        put_u32_le(&mut meta, 19); // target platform
        meta.push(0); // no type trees
        put_u32_le(&mut meta, 2); // two types
        for class_id in [28i32, 114i32] {
            put_u32_le(&mut meta, class_id as u32);
            meta.push(0); // stripped
            meta.extend_from_slice(&0xFFFFu16.to_le_bytes()); // script index
            if class_id == 114 {
                meta.extend_from_slice(&[0u8; 16]); // script id hash
            }
            meta.extend_from_slice(&[0u8; 16]); // old type hash
        }
        put_u32_le(&mut meta, 3); // three objects
        // data: obj 1 (10 bytes), obj 2 (156 bytes), obj 3 (20 bytes), 8-aligned
        let obj1_start = 0u64;
        let obj2_start = align8(obj1_start + 10);
        let obj3_start = align8(obj2_start + 156);
        for (path_id, start, size, type_id) in [
            (1u64, obj1_start, 10u32, 0i32),
            (105, obj2_start, 156, 0),
            (200, obj3_start, 20, 1),
        ] {
            while meta.len() % 4 != 0 {
                meta.push(0);
            }
            meta.extend_from_slice(&path_id.to_le_bytes());
            meta.extend_from_slice(&start.to_le_bytes());
            put_u32_le(&mut meta, size);
            put_u32_le(&mut meta, type_id as u32);
        }
        put_u32_le(&mut meta, 0); // scripts
        put_u32_le(&mut meta, 0); // externals
        put_u32_le(&mut meta, 0); // ref types
        meta.push(0); // user information

        let metadata_size = meta.len() as u64;
        let mut data_offset = 48 + metadata_size;
        data_offset = (data_offset + 15) & !15;
        let mut data = vec![0u8; obj1_start as usize];
        data.extend_from_slice(&[1u8; 10]);
        data.resize(obj2_start as usize, 0);
        data.extend_from_slice(&[2u8; 156]);
        data.resize(obj3_start as usize, 0);
        data.extend_from_slice(&[3u8; 20]);
        data.resize(align8(obj3_start + 20) as usize, 0);

        let file_size = data_offset + data.len() as u64;

        let mut out = Vec::new();
        out.extend_from_slice(&[0u8; 8]);
        out.extend_from_slice(&22u32.to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.push(0); // little endian
        out.extend_from_slice(&[0u8; 3]);
        out.extend_from_slice(&(metadata_size as u32).to_be_bytes());
        out.extend_from_slice(&file_size.to_be_bytes());
        out.extend_from_slice(&data_offset.to_be_bytes());
        out.extend_from_slice(&0u64.to_be_bytes());
        out.extend_from_slice(&meta);
        out.resize(data_offset as usize, 0);
        out.extend_from_slice(&data);
        out
    }

    #[test]
    fn replaces_an_object_and_shifts_the_ones_after_it() {
        let mut file = sample();
        let (_, before) = read_layout(&file).expect("layout");
        let obj2_before = before.iter().find(|o| o.path_id == 105).unwrap().byte_start;
        let obj3_before = before.iter().find(|o| o.path_id == 200).unwrap().byte_start;

        let new_bytes = vec![9u8; 500];
        let old = replace_object(&mut file, 105, 28, &new_bytes).expect("patch");
        assert_eq!(old, 156);

        let (_, after) = read_layout(&file).expect("layout after");
        let obj2 = after.iter().find(|o| o.path_id == 105).unwrap();
        assert_eq!(obj2.byte_size, 500);
        let obj3 = after.iter().find(|o| o.path_id == 200).unwrap();
        let expected_shift =
            align8(obj2_before + 500) as i64 - align8(obj2_before + 156) as i64;
        assert_eq!(obj3.byte_start, (obj3_before as i64 + expected_shift) as u64);

        let header = read_header(&file).expect("header");
        assert_eq!(header.file_size as usize, file.len());

        // object 1 stayed where it was, object 200 still holds its old bytes
        let data_start = header.data_offset as usize;
        let obj1 = after.iter().find(|o| o.path_id == 1).unwrap();
        assert_eq!(
            &file[data_start + obj1.byte_start as usize..][..10],
            &[1u8; 10]
        );
        let start3 = data_start + obj3.byte_start as usize;
        assert_eq!(&file[start3..start3 + 20], &[3u8; 20]);
        let start2 = data_start + obj2.byte_start as usize;
        assert_eq!(&file[start2..start2 + 500], &new_bytes[..]);
    }

    #[test]
    fn refuses_a_class_that_does_not_match() {
        let mut file = sample();
        let error = replace_object(&mut file, 105, 114, &[0u8; 4]).unwrap_err();
        assert!(matches!(error, PatchError::ClassMismatch { .. }));
    }

    #[test]
    fn refuses_an_unknown_object() {
        let mut file = sample();
        let error = replace_object(&mut file, 999, 28, &[0u8; 4]).unwrap_err();
        assert!(matches!(error, PatchError::MissingObject(999)));
    }
}
