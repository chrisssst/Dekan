use super::{PropEntry, parse_prop_file, serialize_prop_file};
use crate::error::WadError;

pub const DUMMY_CLASS_HASH: u32 = 0x45CD_899F;

pub const DUMMY_FIELD_HASH: u32 = 0xECF1_C6BC;

pub const DUMMY_PATH_BASE: u32 = 0x7F9A_0001;

pub const DUMMY_BYTE: u8 = b'a';

pub const DUMMY_STRING_MAX: usize = 65_500;

pub const STRING_TYPE: u8 = 16;

pub const DUMMY_INDEX_BASE: u32 = 100;

pub const DUMMY_INDEX_STRIDE: u32 = 4096;

#[must_use]
pub fn dummy_entry_cost(string_len: usize) -> usize {
    4 + 4 + 4 + 2 + 5 + 2 + string_len
}

fn dummy_entry(string_len: usize, path_index: u32) -> PropEntry {
    let mut body = Vec::with_capacity(9 + string_len);
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&DUMMY_FIELD_HASH.to_le_bytes());
    body.push(STRING_TYPE);
    body.extend_from_slice(&(string_len as u16).to_le_bytes());
    body.resize(9 + string_len, DUMMY_BYTE);
    PropEntry {
        class_hash: DUMMY_CLASS_HASH,
        key_hash: DUMMY_PATH_BASE.wrapping_add(path_index),
        body,
    }
}

pub fn pad_prop_exact(
    data: &[u8],
    target_size: usize,
    dummy_index: u32,
) -> Result<Vec<u8>, WadError> {
    if data.len() == target_size {
        return Ok(data.to_vec());
    }
    let mut file = parse_prop_file(data)?;
    let current = serialize_prop_file(&file)?.len();
    let Some(need) = target_size.checked_sub(current) else {
        return Err(WadError::InvalidProp(format!(
            "PROP of {current} B does not fit a slot of {target_size} B"
        )));
    };
    let overhead = dummy_entry_cost(0);
    if need < overhead {
        return Err(WadError::InvalidProp(format!(
            "PROP needs {need} B of padding, the smallest dummy object is {overhead} B"
        )));
    }
    let per_object = overhead + DUMMY_STRING_MAX;
    let objects = need.div_ceil(per_object);
    let mut remaining = need - overhead * objects;
    for index in 0..objects {
        let string_len = remaining.min(DUMMY_STRING_MAX);
        remaining -= string_len;
        let key = DUMMY_PATH_BASE.wrapping_add(dummy_index).wrapping_add(
            u32::try_from(index)
                .map_err(|_| WadError::InvalidProp("too many padding objects".into()))?,
        );
        if file.entries.iter().any(|entry| entry.key_hash == key) {
            return Err(WadError::InvalidProp(format!(
                "padding object {key:#010x} already exists in this PROP"
            )));
        }
        file.entries.push(dummy_entry(
            string_len,
            dummy_index.wrapping_add(
                u32::try_from(index)
                    .map_err(|_| WadError::InvalidProp("too many padding objects".into()))?,
            ),
        ));
    }
    let out = serialize_prop_file(&file)?;
    if out.len() != target_size {
        return Err(WadError::InvalidProp(format!(
            "padded PROP is {} B, expected {target_size} B",
            out.len()
        )));
    }
    parse_prop_file(&out)?;
    Ok(out)
}

#[cfg(test)]
mod tests;
