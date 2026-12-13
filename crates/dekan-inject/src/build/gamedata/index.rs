use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use dekan_wad::WadFile;
use dekan_wad::prop::tree::{self, Field, Value};
use dekan_wad::prop::{PropEntry, PropFile, parse_prop_file};
use serde_json::Value as Json;
use tracing::debug;

use crate::build::overlay_builder::GameWad;

pub(super) type GameMap = BTreeMap<String, GameWad>;

#[must_use]
pub(super) fn fnv1a_32(raw: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in raw.as_bytes() {
        h ^= u32::from(b.to_ascii_lowercase());
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

pub(super) fn find_game_wad(game: &GameMap, hash: u64) -> Option<PathBuf> {
    game.values()
        .find(|w| w.contains(hash))
        .map(|w| w.path.clone())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FieldTemplate {
    pub kind: u8,
    pub element: u8,
    pub inner: u8,
}

pub(super) struct GameDataIndex {
    pub target_wads: BTreeMap<String, PathBuf>,
    pub target_files: BTreeMap<String, PropFile>,
    pub source_entries: HashMap<u32, PropEntry>,
    pub field_templates: HashMap<(u32, u32), FieldTemplate>,
}

#[must_use]
pub(super) fn parse_obj_hash(raw: &str) -> u32 {
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X"))
        && let Ok(val) = u32::from_str_radix(hex, 16)
    {
        return val;
    }
    fnv1a_32(&raw.to_ascii_lowercase())
}

#[must_use]
pub(super) fn parse_key_hash(raw: &str) -> u32 {
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X"))
        && let Ok(val) = u32::from_str_radix(hex, 16)
    {
        return val;
    }
    if let Ok(val) = raw.parse::<u32>() {
        return val;
    }
    fnv1a_32(&raw.to_ascii_lowercase())
}

#[must_use]
pub(super) fn path_hash_u64(path: &str) -> u64 {
    xxhash_rust::xxh64::xxh64(path.to_ascii_lowercase().as_bytes(), 0)
}

pub(super) fn collect_ref_objects(layers: &[&Json]) -> HashSet<u32> {
    let mut out = HashSet::new();
    for layer in layers {
        let Some(modules) = layer
            .get("GameData")
            .and_then(|g| g.get("modules"))
            .and_then(Json::as_array)
        else {
            continue;
        };
        for module in modules {
            let Some(edits) = module.get("edits").and_then(Json::as_array) else {
                continue;
            };
            for edit in edits {
                walk_refs(edit, &mut out);
            }
        }
    }
    out
}

fn walk_refs(val: &Json, out: &mut HashSet<u32>) {
    match val {
        Json::Object(map) => {
            if let Some(r) = map.get("ref").and_then(Json::as_str)
                && let Some((obj, _)) = r.split_once(':')
            {
                out.insert(parse_obj_hash(obj));
            }
            for child in map.values() {
                walk_refs(child, out);
            }
        }
        Json::Array(arr) => {
            for child in arr {
                walk_refs(child, out);
            }
        }
        _ => {}
    }
}

fn record_templates(
    class_hash: u32,
    fields: &[Field],
    templates: &mut HashMap<(u32, u32), FieldTemplate>,
) {
    for f in fields {
        let tpl = match &f.value {
            Value::Raw { kind, .. } => FieldTemplate {
                kind: *kind,
                element: 0,
                inner: 0,
            },
            Value::List { kind, element, .. } => FieldTemplate {
                kind: *kind,
                element: *element,
                inner: 0,
            },
            Value::Struct { kind, .. } => FieldTemplate {
                kind: *kind,
                element: 0,
                inner: 0,
            },
            Value::Optional { inner, .. } => FieldTemplate {
                kind: 0x85,
                element: 0,
                inner: *inner,
            },
            Value::Map { key, value, .. } => FieldTemplate {
                kind: 0x86,
                element: *key,
                inner: *value,
            },
        };
        templates.entry((class_hash, f.name)).or_insert(tpl);
        record_nested_templates(&f.value, templates);
    }
}

fn record_nested_templates(value: &Value, templates: &mut HashMap<(u32, u32), FieldTemplate>) {
    match value {
        Value::Struct { class, fields, .. } if *class != 0 => {
            record_templates(*class, fields, templates);
        }
        Value::List { items, .. } => {
            for item in items {
                record_nested_templates(item, templates);
            }
        }
        Value::Optional {
            value: Some(inner), ..
        } => record_nested_templates(inner, templates),
        Value::Map { entries, .. } => {
            for (_, v) in entries {
                record_nested_templates(v, templates);
            }
        }
        _ => {}
    }
}

fn index_prop_templates(prop: &PropFile, templates: &mut HashMap<(u32, u32), FieldTemplate>) {
    for entry in &prop.entries {
        if let Ok(fields) = tree::parse_fields(&entry.body) {
            record_templates(entry.class_hash, &fields, templates);
        }
    }
}

fn discover_container_bins(prop: &PropFile) -> Vec<String> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for link in &prop.links {
        let low = link.to_ascii_lowercase();
        if seen.insert(low.clone()) {
            found.push(low);
        }
    }
    for entry in &prop.entries {
        let Ok(fields) = tree::parse_fields(&entry.body) else {
            continue;
        };
        for f in &fields {
            if let Value::Raw { kind: 16, bytes } = &f.value
                && bytes.len() >= 2
                && let Ok(s) = std::str::from_utf8(&bytes[2..])
            {
                let low = s.replace('\\', "/").to_ascii_lowercase();
                if low.starts_with("maps/mapgeometry/") {
                    let cand = format!("data/{low}.materials.bin");
                    if seen.insert(cand.clone()) {
                        found.push(cand);
                    }
                } else if low.ends_with(".bin") && seen.insert(low.clone()) {
                    found.push(low);
                }
            }
        }
    }
    found
}

impl GameDataIndex {
    pub(super) fn load(
        game: &GameMap,
        targets: &[String],
        needed_refs: &HashSet<u32>,
    ) -> Result<Self, String> {
        let mut target_wads = BTreeMap::new();
        let mut wad_paths: Vec<PathBuf> = Vec::new();
        for raw_target in targets {
            let norm = raw_target.replace('\\', "/").to_ascii_lowercase();
            let h = path_hash_u64(&norm);
            let Some(wad_path) = find_game_wad(game, h) else {
                return Err(format!("target '{norm}' not found in installed game WADs"));
            };
            target_wads.insert(norm, wad_path.clone());
            if !wad_paths.contains(&wad_path) {
                wad_paths.push(wad_path);
            }
        }

        let mut opened_wads: HashMap<PathBuf, WadFile> = HashMap::new();
        for wp in &wad_paths {
            let wad = WadFile::open(wp)
                .map_err(|e| format!("could not open game WAD '{}': {e}", wp.display()))?;
            opened_wads.insert(wp.clone(), wad);
        }

        let mut target_files = BTreeMap::new();
        let mut source_entries = HashMap::new();
        let mut field_templates = HashMap::new();
        let mut extra_candidates: Vec<(PathBuf, String)> = Vec::new();
        let mut visited_hashes: HashSet<u64> = HashSet::new();

        for (norm, wp) in &target_wads {
            let h = path_hash_u64(norm);
            visited_hashes.insert(h);
            let wad = opened_wads
                .get(wp)
                .ok_or_else(|| format!("missing opened WAD '{}'", wp.display()))?;
            let bytes = wad
                .read(h)
                .map_err(|e| format!("failed reading '{norm}' from game WAD: {e}"))?
                .ok_or_else(|| format!("chunk '{norm}' missing from '{}'", wp.display()))?;
            let prop = parse_prop_file(&bytes)
                .map_err(|e| format!("failed parsing PROP '{norm}': {e}"))?;
            index_prop_templates(&prop, &mut field_templates);
            for cand in discover_container_bins(&prop) {
                extra_candidates.push((wp.clone(), cand));
            }
            for entry in &prop.entries {
                if needed_refs.contains(&entry.key_hash) {
                    source_entries
                        .entry(entry.key_hash)
                        .or_insert_with(|| entry.clone());
                }
            }
            target_files.insert(norm.clone(), prop);
        }

        let mut remaining: HashSet<u32> = needed_refs
            .iter()
            .copied()
            .filter(|h| !source_entries.contains_key(h))
            .collect();

        for (wp, cand) in extra_candidates {
            if remaining.is_empty() {
                break;
            }
            let ch = path_hash_u64(&cand);
            if !visited_hashes.insert(ch) {
                continue;
            }
            let Some(wad) = opened_wads.get(&wp) else {
                continue;
            };
            let Ok(Some(bytes)) = wad.read(ch) else {
                continue;
            };
            if !dekan_wad::prop::is_prop(&bytes) {
                continue;
            }
            let Ok(prop) = parse_prop_file(&bytes) else {
                continue;
            };
            let mut matched = false;
            for entry in &prop.entries {
                if remaining.remove(&entry.key_hash) {
                    source_entries.insert(entry.key_hash, entry.clone());
                    matched = true;
                }
            }
            if matched {
                index_prop_templates(&prop, &mut field_templates);
                debug!(bin = %cand, remaining = remaining.len(), "Resolved GameData reference source bin");
            }
        }

        if !remaining.is_empty() {
            for wad in opened_wads.values() {
                if remaining.is_empty() {
                    break;
                }
                let hashes: Vec<u64> = wad
                    .entries()
                    .filter(|(h, size)| {
                        !visited_hashes.contains(h) && (16..=20 * 1024 * 1024).contains(size)
                    })
                    .map(|(h, _)| h)
                    .collect();
                for ch in hashes {
                    if remaining.is_empty() {
                        break;
                    }
                    let Ok(Some(bytes)) = wad.read(ch) else {
                        continue;
                    };
                    if !dekan_wad::prop::is_prop(&bytes) {
                        continue;
                    }
                    let Ok(prop) = parse_prop_file(&bytes) else {
                        continue;
                    };
                    let mut matched = false;
                    for entry in &prop.entries {
                        if remaining.remove(&entry.key_hash) {
                            source_entries.insert(entry.key_hash, entry.clone());
                            matched = true;
                        }
                    }
                    if matched {
                        index_prop_templates(&prop, &mut field_templates);
                    }
                }
            }
        }

        Ok(Self {
            target_wads,
            target_files,
            source_entries,
            field_templates,
        })
    }
}
