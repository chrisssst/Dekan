use super::*;

fn reference_offsets_in_value(
    cursor: &mut Cursor<'_>,
    kind: u8,
    depth: usize,
    out: &mut Vec<usize>,
) -> Result<(), WadError> {
    if depth > MAX_FIELD_DEPTH {
        return Err(WadError::InvalidProp(format!(
            "fields nested deeper than {MAX_FIELD_DEPTH}"
        )));
    }
    match kind {
        FIELD_HASH if cursor.value_size(kind) == Some(8) => {
            cursor.take(8, "wide hash")?;
        }
        FIELD_HASH | FIELD_LINK => {
            let at = cursor.at;
            cursor.take(4, "reference")?;
            out.push(at);
        }
        FIELD_LIST | FIELD_LIST2 => {
            let element = cursor.take(1, "list element type")?[0];
            cursor.u32("list size")?;
            let count = cursor.count("list count", &[element])?;
            for _ in 0..count {
                reference_offsets_in_value(cursor, element, depth + 1, out)?;
            }
        }
        FIELD_POINTER | FIELD_EMBED => {
            if cursor.u32("class")? != 0 {
                cursor.u32("struct size")?;
                reference_offsets_in_fields(cursor, depth + 1, out)?;
            }
        }
        FIELD_OPTION => {
            let inner = cursor.take(1, "option type")?[0];
            if cursor.take(1, "option count")?[0] != 0 {
                reference_offsets_in_value(cursor, inner, depth + 1, out)?;
            }
        }
        FIELD_MAP => {
            let key_kind = cursor.take(1, "map key type")?[0];
            let value_kind = cursor.take(1, "map value type")?[0];
            cursor.u32("map size")?;
            let count = cursor.count("map count", &[key_kind, value_kind])?;
            for _ in 0..count {
                if key_kind == FIELD_LINK {
                    out.push(cursor.at);
                }
                skip_field_value(cursor, key_kind)?;
                reference_offsets_in_value(cursor, value_kind, depth + 1, out)?;
            }
        }
        _ => skip_field_value(cursor, kind)?,
    }
    Ok(())
}

fn reference_offsets_in_fields(
    cursor: &mut Cursor<'_>,
    depth: usize,
    out: &mut Vec<usize>,
) -> Result<(), WadError> {
    let count = cursor.u16("field count")?;
    for _ in 0..count {
        cursor.u32("field name")?;
        let kind = cursor.take(1, "field type")?[0];
        reference_offsets_in_value(cursor, kind, depth, out)?;
    }
    Ok(())
}

fn reference_offsets(body: &[u8]) -> Result<Vec<usize>, WadError> {
    let mut out = Vec::new();
    let wide = tree::hash_widths(body)?;
    reference_offsets_in_fields(&mut Cursor::new(body, &wide), 0, &mut out)?;
    Ok(out)
}

fn u32_at(body: &[u8], at: usize) -> Result<u32, WadError> {
    body.get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| WadError::InvalidProp(format!("truncated reference at offset {at}")))
}

pub fn reference_values(body: &[u8]) -> Result<Vec<u32>, WadError> {
    reference_offsets(body)?
        .into_iter()
        .map(|at| u32_at(body, at))
        .collect()
}

pub fn remap_references(
    body: &mut [u8],
    map: &std::collections::BTreeMap<u32, u32>,
) -> Result<usize, WadError> {
    let offsets = reference_offsets(body)?;
    let mut changed = 0;
    for at in offsets {
        let Some(&target) = map.get(&u32_at(body, at)?) else {
            continue;
        };
        let slot = body
            .get_mut(at..at + 4)
            .ok_or_else(|| WadError::InvalidProp(format!("truncated reference at offset {at}")))?;
        slot.copy_from_slice(&target.to_le_bytes());
        changed += 1;
    }
    Ok(changed)
}

const FIELD_FILE: u8 = 18;

fn repoint_offsets_in_value(
    cursor: &mut Cursor<'_>,
    kind: u8,
    depth: usize,
    files: &mut Vec<usize>,
    strings: &mut Vec<(usize, usize)>,
) -> Result<(), WadError> {
    if depth > MAX_FIELD_DEPTH {
        return Err(WadError::InvalidProp(format!(
            "fields nested deeper than {MAX_FIELD_DEPTH}"
        )));
    }
    match kind {
        FIELD_FILE => {
            let at = cursor.at;
            cursor.take(8, "file reference")?;
            files.push(at);
        }
        FIELD_STRING => {
            let at = cursor.at;
            let len = cursor.u16("string length")? as usize;
            cursor.take(len, "string")?;
            strings.push((at, len));
        }
        FIELD_LIST | FIELD_LIST2 => {
            let element = cursor.take(1, "list element type")?[0];
            cursor.u32("list size")?;
            let count = cursor.count("list count", &[element])?;
            for _ in 0..count {
                repoint_offsets_in_value(cursor, element, depth + 1, files, strings)?;
            }
        }
        FIELD_POINTER | FIELD_EMBED => {
            if cursor.u32("class")? != 0 {
                cursor.u32("struct size")?;
                repoint_offsets_in_fields(cursor, depth + 1, files, strings)?;
            }
        }
        FIELD_OPTION => {
            let inner = cursor.take(1, "option type")?[0];
            if cursor.take(1, "option count")?[0] != 0 {
                repoint_offsets_in_value(cursor, inner, depth + 1, files, strings)?;
            }
        }
        FIELD_MAP => {
            let key_kind = cursor.take(1, "map key type")?[0];
            let value_kind = cursor.take(1, "map value type")?[0];
            cursor.u32("map size")?;
            let count = cursor.count("map count", &[key_kind, value_kind])?;
            for _ in 0..count {
                repoint_offsets_in_value(cursor, key_kind, depth + 1, files, strings)?;
                repoint_offsets_in_value(cursor, value_kind, depth + 1, files, strings)?;
            }
        }
        _ => skip_field_value(cursor, kind)?,
    }
    Ok(())
}

fn repoint_offsets_in_fields(
    cursor: &mut Cursor<'_>,
    depth: usize,
    files: &mut Vec<usize>,
    strings: &mut Vec<(usize, usize)>,
) -> Result<(), WadError> {
    let count = cursor.u16("field count")?;
    for _ in 0..count {
        cursor.u32("field name")?;
        let kind = cursor.take(1, "field type")?[0];
        repoint_offsets_in_value(cursor, kind, depth, files, strings)?;
    }
    Ok(())
}

pub fn repoint_file_refs(
    body: &[u8],
    files: &std::collections::BTreeMap<u64, u64>,
    strings: &std::collections::BTreeMap<Vec<u8>, Vec<u8>>,
) -> Result<Option<Vec<u8>>, WadError> {
    let mut fields = tree::parse_fields(body)?;
    let mut changed = false;
    for field in &mut fields {
        match repoint_value(&mut field.value, files, strings)? {
            Some(hit) => changed |= hit,
            None => return Ok(None),
        }
    }
    if !changed {
        return Ok(Some(body.to_vec()));
    }
    tree::write_fields(&fields).map(Some)
}

fn repoint_value(
    value: &mut tree::Value,
    files: &std::collections::BTreeMap<u64, u64>,
    strings: &std::collections::BTreeMap<Vec<u8>, Vec<u8>>,
) -> Result<Option<bool>, WadError> {
    let mut hit = false;
    match value {
        tree::Value::Raw {
            kind: FIELD_FILE,
            bytes,
        } => {
            let current: [u8; 8] = bytes.as_slice().try_into().map_err(|_| {
                WadError::InvalidProp(format!("file reference of {} bytes", bytes.len()))
            })?;
            if let Some(&target) = files.get(&u64::from_le_bytes(current)) {
                *bytes = target.to_le_bytes().to_vec();
                hit = true;
            }
        }
        tree::Value::Raw {
            kind: FIELD_STRING,
            bytes,
        } => {
            let text = bytes
                .get(2..)
                .ok_or_else(|| WadError::InvalidProp("string without its length".to_owned()))?;
            let replacement = strings
                .get(text)
                .or_else(|| strings.get(&text.to_ascii_lowercase()));
            if let Some(replacement) = replacement {
                let Ok(len) = u16::try_from(replacement.len()) else {
                    return Ok(None);
                };
                let mut encoded = Vec::with_capacity(2 + replacement.len());
                encoded.extend_from_slice(&len.to_le_bytes());
                encoded.extend_from_slice(replacement);
                *bytes = encoded;
                hit = true;
            }
        }
        tree::Value::Raw { .. } => {}
        tree::Value::List { items, .. } => {
            for item in items {
                let Some(inner) = repoint_value(item, files, strings)? else {
                    return Ok(None);
                };
                hit |= inner;
            }
        }
        tree::Value::Struct { fields, .. } => {
            for field in fields {
                let Some(inner) = repoint_value(&mut field.value, files, strings)? else {
                    return Ok(None);
                };
                hit |= inner;
            }
        }
        tree::Value::Optional { value, .. } => {
            if let Some(inner) = value {
                let Some(inner) = repoint_value(inner, files, strings)? else {
                    return Ok(None);
                };
                hit |= inner;
            }
        }
        tree::Value::Map { entries, .. } => {
            for (key, item) in entries {
                let (Some(a), Some(b)) = (
                    repoint_value(key, files, strings)?,
                    repoint_value(item, files, strings)?,
                ) else {
                    return Ok(None);
                };
                hit |= a | b;
            }
        }
    }
    Ok(Some(hit))
}

pub fn entry_references(body: &[u8]) -> Result<(Vec<u64>, Vec<Vec<u8>>), WadError> {
    let wide = tree::hash_widths(body)?;
    let mut file_offsets = Vec::new();
    let mut string_spans = Vec::new();
    repoint_offsets_in_fields(
        &mut Cursor::new(body, &wide),
        0,
        &mut file_offsets,
        &mut string_spans,
    )?;

    let mut files = Vec::with_capacity(file_offsets.len());
    for at in file_offsets {
        let bytes = body
            .get(at..at + 8)
            .ok_or_else(|| WadError::InvalidProp(format!("truncated file ref at {at}")))?;
        files.push(u64::from_le_bytes(bytes.try_into().map_err(|_| {
            WadError::InvalidProp(format!("file ref width at {at}"))
        })?));
    }

    let mut strings = Vec::with_capacity(string_spans.len());
    for (at, len) in string_spans {
        let text = body
            .get(at + 2..at + 2 + len)
            .ok_or_else(|| WadError::InvalidProp(format!("truncated string at {at}")))?;
        strings.push(text.to_vec());
    }
    Ok((files, strings))
}

#[cfg(test)]
#[path = "tests/repoint.rs"]
mod repoint_tests;
