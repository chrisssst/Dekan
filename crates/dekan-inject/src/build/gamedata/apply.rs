use std::collections::HashMap;

use dekan_wad::prop::PropFile;
use dekan_wad::prop::tree::{self, Field, Value};
use serde_json::Value as Json;

use super::encode::convert_json_value;
use super::index::{FieldTemplate, GameDataIndex, parse_key_hash, parse_obj_hash};

#[derive(Debug, Clone, Copy)]
enum PathStep {
    Field(u32),
    MapKey(u32),
}

fn parse_path_steps(path: &str) -> Vec<PathStep> {
    let mut steps = Vec::new();
    for segment in path.split('.') {
        if segment.is_empty() {
            continue;
        }
        if let Some((head, rest)) = segment.split_once('{') {
            if !head.is_empty() {
                steps.push(PathStep::Field(parse_obj_hash(head)));
            }
            if let Some(key_str) = rest.strip_suffix('}') {
                steps.push(PathStep::MapKey(parse_key_hash(key_str)));
            }
        } else {
            steps.push(PathStep::Field(parse_obj_hash(segment)));
        }
    }
    steps
}

fn map_key_u32(val: &Value) -> Option<u32> {
    match val {
        Value::Raw { bytes, .. } if bytes.len() == 4 => {
            Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        }
        _ => None,
    }
}

fn read_value_path<'a>(fields: &'a [Field], steps: &[PathStep]) -> Option<&'a Value> {
    let (&PathStep::Field(first), rest) = steps.split_first()? else {
        return None;
    };
    let mut current = tree::field(fields, first)?;
    for step in rest {
        if let Value::Optional {
            value: Some(inner), ..
        } = current
        {
            current = inner.as_ref();
        }
        match (step, current) {
            (PathStep::Field(fh), Value::Struct { fields, .. }) => {
                current = tree::field(fields, *fh)?;
            }
            (PathStep::MapKey(kh), Value::Map { entries, .. }) => {
                current = entries
                    .iter()
                    .find(|(k, _)| map_key_u32(k) == Some(*kh))
                    .map(|(_, v)| v)?;
            }
            _ => return None,
        }
    }
    Some(current)
}

pub(super) fn resolve_ref(
    ref_str: &str,
    index: &GameDataIndex,
    parsed_sources: &mut HashMap<u32, Vec<Field>>,
) -> Option<Value> {
    let (obj_str, path_str) = ref_str.split_once(':')?;
    let obj_hash = parse_obj_hash(obj_str);
    if let std::collections::hash_map::Entry::Vacant(e) = parsed_sources.entry(obj_hash) {
        let entry = index.source_entries.get(&obj_hash)?;
        let parsed = tree::parse_fields(&entry.body).ok()?;
        e.insert(parsed);
    }
    let fields = parsed_sources.get(&obj_hash)?;
    let steps = parse_path_steps(path_str);
    read_value_path(fields, &steps).cloned()
}

fn apply_map_add(
    map_val: &mut Value,
    add_obj: &serde_json::Map<String, Json>,
    index: &GameDataIndex,
    parsed_sources: &mut HashMap<u32, Vec<Field>>,
) -> usize {
    let Value::Map {
        key: key_kind,
        value: val_kind,
        entries,
    } = map_val
    else {
        return 0;
    };
    let mut positions: HashMap<u32, usize> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, (k, _))| map_key_u32(k).map(|kh| (kh, i)))
        .collect();
    let tpl = FieldTemplate {
        kind: *val_kind,
        element: 0,
        inner: 0,
    };
    let mut applied = 0usize;
    for (k_str, v_json) in add_obj {
        let kh = parse_key_hash(k_str);
        let Some(converted) = convert_json_value(v_json, Some(tpl), None, index, parsed_sources)
        else {
            continue;
        };
        if let Some(&pos) = positions.get(&kh) {
            entries[pos].1 = converted;
        } else {
            let key_val = Value::Raw {
                kind: *key_kind,
                bytes: kh.to_le_bytes().to_vec(),
            };
            positions.insert(kh, entries.len());
            entries.push((key_val, converted));
        }
        applied += 1;
    }
    applied
}

fn apply_single_edit(
    root_class: u32,
    root_fields: &mut Vec<Field>,
    raw_field_path: &str,
    val: &Json,
    index: &GameDataIndex,
    parsed_sources: &mut HashMap<u32, Vec<Field>>,
) -> usize {
    let (op, clean_path) = if let Some(rest) = raw_field_path.strip_prefix('+') {
        ('+', rest)
    } else if let Some(rest) = raw_field_path.strip_prefix('-') {
        ('-', rest)
    } else {
        ('=', raw_field_path)
    };
    let steps = parse_path_steps(clean_path);
    let Some((&last_step, prefix)) = steps.split_last() else {
        return 0;
    };

    let (target_class, target_fields) = match navigate_struct_mut(root_class, root_fields, prefix) {
        Some(pair) => pair,
        None => return 0,
    };

    let PathStep::Field(field_hash) = last_step else {
        return 0;
    };

    match op {
        '+' => {
            if let Some(existing) = tree::field_mut(target_fields, field_hash)
                && let Some(add_obj) = val.as_object()
            {
                return apply_map_add(existing, add_obj, index, parsed_sources);
            }
            0
        }
        '-' => usize::from(tree::remove_field(target_fields, field_hash).is_some()),
        _ => {
            let tpl = index
                .field_templates
                .get(&(target_class, field_hash))
                .copied();
            let existing = tree::field(target_fields, field_hash);
            let Some(new_val) = convert_json_value(val, tpl, existing, index, parsed_sources)
            else {
                return 0;
            };
            tree::set_field(target_fields, field_hash, new_val);
            1
        }
    }
}

fn navigate_struct_mut<'a>(
    root_class: u32,
    root_fields: &'a mut Vec<Field>,
    steps: &[PathStep],
) -> Option<(u32, &'a mut Vec<Field>)> {
    if steps.is_empty() {
        return Some((root_class, root_fields));
    }
    let (&PathStep::Field(first), rest) = steps.split_first()? else {
        return None;
    };
    let mut current = tree::field_mut(root_fields, first)?;
    for step in rest {
        if let Value::Optional {
            value: Some(inner), ..
        } = current
        {
            current = inner.as_mut();
        }
        match (step, current) {
            (PathStep::Field(fh), Value::Struct { fields, .. }) => {
                current = tree::field_mut(fields, *fh)?;
            }
            (PathStep::MapKey(kh), Value::Map { entries, .. }) => {
                current = entries
                    .iter_mut()
                    .find(|(k, _)| map_key_u32(k) == Some(*kh))
                    .map(|(_, v)| v)?;
            }
            _ => return None,
        }
    }
    if let Value::Optional {
        value: Some(inner), ..
    } = current
    {
        current = inner.as_mut();
    }
    match current {
        Value::Struct { class, fields, .. } if *class != 0 => Some((*class, fields)),
        _ => None,
    }
}

pub(super) fn apply_module(
    prop: &mut PropFile,
    module: &Json,
    index: &GameDataIndex,
    parsed_sources: &mut HashMap<u32, Vec<Field>>,
) -> usize {
    let Some(edits) = module.get("edits").and_then(Json::as_array) else {
        return 0;
    };
    let entry_positions: HashMap<u32, usize> = prop
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.key_hash, i))
        .collect();
    let mut parsed_targets: HashMap<usize, Vec<Field>> = HashMap::new();
    let mut dirty: Vec<usize> = Vec::new();
    let mut total_applied = 0usize;

    for edit_block in edits {
        let Some(obj_map) = edit_block.as_object() else {
            continue;
        };
        for (obj_key, field_edits) in obj_map {
            let Some(field_map) = field_edits.as_object() else {
                continue;
            };
            let oh = parse_obj_hash(obj_key);
            let Some(&pos) = entry_positions.get(&oh) else {
                continue;
            };
            let class_hash = prop.entries[pos].class_hash;
            if let std::collections::hash_map::Entry::Vacant(e) = parsed_targets.entry(pos) {
                let Ok(fields) = tree::parse_fields(&prop.entries[pos].body) else {
                    continue;
                };
                e.insert(fields);
            }
            let Some(fields) = parsed_targets.get_mut(&pos) else {
                continue;
            };
            let mut obj_applied = 0usize;
            for (field_path, val) in field_map {
                obj_applied +=
                    apply_single_edit(class_hash, fields, field_path, val, index, parsed_sources);
            }
            if obj_applied > 0 {
                total_applied += obj_applied;
                if !dirty.contains(&pos) {
                    dirty.push(pos);
                }
            }
        }
    }

    for pos in dirty {
        if let Some(fields) = parsed_targets.get(&pos)
            && let Ok(body) = tree::write_fields(fields)
        {
            prop.entries[pos].body = body;
        }
    }
    total_applied
}
