use std::collections::HashMap;

use dekan_wad::prop::tree::{Field, Value};
use serde_json::Value as Json;

use super::apply::resolve_ref;
use super::index::{FieldTemplate, GameDataIndex, parse_obj_hash, path_hash_u64};

fn encode_string_raw(s: &str) -> Option<Value> {
    let bytes = s.as_bytes();
    let len = u16::try_from(bytes.len()).ok()?;
    let mut out = Vec::with_capacity(2 + bytes.len());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(bytes);
    Some(Value::Raw {
        kind: 16,
        bytes: out,
    })
}

fn encode_scalar(kind: u8, val: &Json) -> Option<Value> {
    let bytes = match kind {
        1 | 0x87 => vec![u8::from(val.as_bool()?)],
        2 => vec![i8::try_from(val.as_i64()?).ok()?.to_le_bytes()[0]],
        3 => vec![u8::try_from(val.as_u64()?).ok()?],
        4 => i16::try_from(val.as_i64()?).ok()?.to_le_bytes().to_vec(),
        5 => u16::try_from(val.as_u64()?).ok()?.to_le_bytes().to_vec(),
        6 => i32::try_from(val.as_i64()?).ok()?.to_le_bytes().to_vec(),
        7 => u32::try_from(val.as_u64()?).ok()?.to_le_bytes().to_vec(),
        8 => val.as_i64()?.to_le_bytes().to_vec(),
        9 => val.as_u64()?.to_le_bytes().to_vec(),
        10 => (val.as_f64()? as f32).to_le_bytes().to_vec(),
        11..=14 => {
            let expected = match kind {
                11 => 2,
                12 => 3,
                13 => 4,
                _ => 16,
            };
            let arr = val.as_array()?;
            if arr.len() != expected {
                return None;
            }
            let mut out = Vec::with_capacity(expected * 4);
            for item in arr {
                out.extend_from_slice(&(item.as_f64()? as f32).to_le_bytes());
            }
            out
        }
        15 => {
            let arr = val.as_array()?;
            if arr.len() != 4 {
                return None;
            }
            let mut out = Vec::with_capacity(4);
            for item in arr {
                out.push(u8::try_from(item.as_u64()?).ok()?);
            }
            out
        }
        16 => return encode_string_raw(val.as_str()?),
        17 | 0x84 => {
            let hash = if let Some(s) = val.as_str() {
                parse_obj_hash(s)
            } else {
                u32::try_from(val.as_u64()?).ok()?
            };
            hash.to_le_bytes().to_vec()
        }
        18 => {
            let hash = if let Some(s) = val.as_str() {
                if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))
                    && let Ok(v) = u64::from_str_radix(hex, 16)
                {
                    v
                } else {
                    path_hash_u64(s)
                }
            } else {
                val.as_u64()?
            };
            hash.to_le_bytes().to_vec()
        }
        _ => return None,
    };
    Some(Value::Raw { kind, bytes })
}

pub(super) fn convert_json_value(
    val: &Json,
    template: Option<FieldTemplate>,
    existing: Option<&Value>,
    index: &GameDataIndex,
    parsed_sources: &mut HashMap<u32, Vec<Field>>,
) -> Option<Value> {
    if let Some(ref_str) = val
        .as_object()
        .filter(|m| m.len() == 1)
        .and_then(|m| m.get("ref"))
        .and_then(Json::as_str)
    {
        return resolve_ref(ref_str, index, parsed_sources);
    }

    if let Some(existing) = existing {
        return match existing {
            Value::Raw { kind, .. } => encode_scalar(*kind, val),
            Value::List { kind, element, .. } => {
                let arr = val.as_array()?;
                let mut items = Vec::with_capacity(arr.len());
                for item in arr {
                    items.push(encode_scalar(*element, item)?);
                }
                Some(Value::List {
                    kind: *kind,
                    element: *element,
                    items,
                })
            }
            Value::Optional { inner, .. } => {
                let value = if val.is_null() {
                    None
                } else {
                    Some(Box::new(encode_scalar(*inner, val)?))
                };
                Some(Value::Optional {
                    inner: *inner,
                    value,
                })
            }
            _ => None,
        };
    }

    if let Some(tpl) = template {
        return match tpl.kind {
            0x80 | 0x81 => {
                let arr = val.as_array()?;
                let mut items = Vec::with_capacity(arr.len());
                for item in arr {
                    items.push(encode_scalar(tpl.element, item)?);
                }
                Some(Value::List {
                    kind: tpl.kind,
                    element: tpl.element,
                    items,
                })
            }
            0x85 => {
                let value = if val.is_null() {
                    None
                } else {
                    Some(Box::new(encode_scalar(tpl.inner, val)?))
                };
                Some(Value::Optional {
                    inner: tpl.inner,
                    value,
                })
            }
            k => encode_scalar(k, val),
        };
    }

    if let Some(arr) = val.as_array() {
        if arr.len() == 16 && arr.iter().all(|v| v.is_number()) {
            return encode_scalar(14, val);
        }
        return None;
    }
    if let Some(s) = val.as_str() {
        if s.starts_with("0x") || s.starts_with("0X") {
            return encode_scalar(0x84, val);
        }
        return encode_string_raw(s);
    }
    None
}
