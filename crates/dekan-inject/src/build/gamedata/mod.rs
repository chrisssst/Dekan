use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, UNIX_EPOCH};

use dekan_wad::WadFile;
use dekan_wad::prop::serialize_prop_file;
use dekan_wad::writer::{WadWriter, optimal_raw};
use serde_json::Value as Json;
use tracing::{info, warn};

use crate::build::overlay_builder::get_or_index_game;

static GAMEDATA_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

mod apply;
mod encode;
mod index;

#[cfg(test)]
mod tests;

const GAMEDATA_STAMP_FILE: &str = ".dekan-gamedata-stamp";
const GAMEDATA_SOURCE_FILE: &str = ".dekan-gamedata-source.json";

fn has_gamedata_layers(meta: &Json) -> bool {
    meta.get("Layers")
        .and_then(Json::as_object)
        .is_some_and(|layers| layers.values().any(|l| l.get("GameData").is_some()))
}

fn sorted_gamedata_layers(meta: &Json) -> Vec<(i64, String, &Json)> {
    let mut out = Vec::new();
    let Some(layers) = meta.get("Layers").and_then(Json::as_object) else {
        return out;
    };
    for (name, val) in layers {
        if val.get("GameData").is_some() {
            let prio = val.get("Priority").and_then(Json::as_i64).unwrap_or(0);
            out.push((prio, name.clone(), val));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    out
}

fn collect_targets(layers: &[&Json]) -> Vec<String> {
    let mut targets = Vec::new();
    for layer in layers {
        let Some(modules) = layer
            .get("GameData")
            .and_then(|g| g.get("modules"))
            .and_then(Json::as_array)
        else {
            continue;
        };
        for m in modules {
            if let Some(t) = m.get("target").and_then(Json::as_str) {
                let norm = t.replace('\\', "/").to_ascii_lowercase();
                if !targets.contains(&norm) {
                    targets.push(norm);
                }
            }
        }
    }
    targets
}

fn wad_stamp(paths: &[PathBuf]) -> String {
    let mut parts = Vec::with_capacity(paths.len());
    for p in paths {
        let (len, mtime) = std::fs::metadata(p).map_or((0, 0), |m| {
            let secs = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            (m.len(), secs)
        });
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        parts.push(format!("{name}:{len}:{mtime}"));
    }
    parts.sort();
    parts.join("|")
}

fn merge_into_mod_wad(
    mod_dir: &Path,
    wad_file_name: &str,
    compiled_bins: &[(String, Vec<u8>)],
) -> Result<(), String> {
    let wad_root = ["WAD", "wad"]
        .iter()
        .map(|n| mod_dir.join(n))
        .find(|p| p.is_dir())
        .unwrap_or_else(|| mod_dir.join("WAD"));
    std::fs::create_dir_all(&wad_root)
        .map_err(|e| format!("could not create '{}': {e}", wad_root.display()))?;

    let existing = std::fs::read_dir(&wad_root)
        .ok()
        .and_then(|rd| {
            rd.flatten().map(|e| e.path()).find(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(wad_file_name))
            })
        })
        .unwrap_or_else(|| wad_root.join(wad_file_name));

    if existing.is_file() {
        let orig = WadFile::open(&existing)
            .map_err(|e| format!("could not open mod WAD '{}': {e}", existing.display()))?;
        let mut writer = WadWriter::default();
        let entries: Vec<(u64, _)> = orig.entries().collect();
        for (hash, _) in entries {
            if let Ok(Some(raw)) = orig.read(hash)
                && let Ok(entry) = optimal_raw(raw)
            {
                writer.insert(hash, entry);
            }
        }
        for (rel_path, bytes) in compiled_bins {
            let h = index::path_hash_u64(rel_path);
            let entry = optimal_raw(bytes.clone())
                .map_err(|e| format!("could not compress '{rel_path}': {e}"))?;
            writer.insert(h, entry);
        }
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = existing.with_extension(format!("client.{}.{seq}.tmp", std::process::id()));
        writer
            .write_to_file(&tmp, &|| false)
            .map_err(|e| format!("could not write merged mod WAD: {e}"))?;
        let _ = std::fs::remove_file(&existing); // ignore-ok: replace previous packed mod WAD
        std::fs::rename(&tmp, &existing)
            .map_err(|e| format!("could not move merged mod WAD into place: {e}"))?;
    } else {
        for (rel_path, bytes) in compiled_bins {
            let dst = existing.join(rel_path);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("could not create '{}': {e}", parent.display()))?;
            }
            std::fs::write(&dst, bytes)
                .map_err(|e| format!("could not write '{}': {e}", dst.display()))?;
        }
    }
    Ok(())
}

pub fn materialize_one_mod(mod_dir: &Path, game: &index::GameMap) -> Result<bool, String> {
    let _guard = GAMEDATA_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let info_path = mod_dir.join("META").join("info.json");
    if !info_path.is_file() {
        return Ok(false);
    }
    let source_path = mod_dir.join(GAMEDATA_SOURCE_FILE);
    let stamp_path = mod_dir.join(GAMEDATA_STAMP_FILE);

    let raw_info_bytes = std::fs::read(&info_path)
        .map_err(|e| format!("could not read '{}': {e}", info_path.display()))?;
    let current_info: Json = serde_json::from_slice(&raw_info_bytes)
        .map_err(|e| format!("invalid JSON in '{}': {e}", info_path.display()))?;

    let source_meta: Json = if has_gamedata_layers(&current_info) {
        current_info.clone()
    } else if source_path.is_file() {
        serde_json::from_slice(
            &std::fs::read(&source_path)
                .map_err(|e| format!("could not read '{}': {e}", source_path.display()))?,
        )
        .map_err(|e| format!("invalid JSON in '{}': {e}", source_path.display()))?
    } else {
        return Ok(false);
    };

    let ordered = sorted_gamedata_layers(&source_meta);
    let layer_refs: Vec<&Json> = ordered.iter().map(|(_, _, v)| *v).collect();
    let targets = collect_targets(&layer_refs);
    if targets.is_empty() {
        return Ok(false);
    }

    let mut wad_paths = Vec::new();
    for t in &targets {
        let Some(first) = index::find_game_wad(game, index::path_hash_u64(t)) else {
            return Err(format!("GameData target '{t}' not found in game WADs"));
        };
        if !wad_paths.contains(&first) {
            wad_paths.push(first);
        }
    }
    let expected_stamp = wad_stamp(&wad_paths);
    if !has_gamedata_layers(&current_info)
        && std::fs::read_to_string(&stamp_path).is_ok_and(|s| s.trim() == expected_stamp)
    {
        return Ok(false);
    }

    let started = Instant::now();
    let needed_refs = index::collect_ref_objects(&layer_refs);
    let mut gd_index = index::GameDataIndex::load(game, &targets, &needed_refs)?;
    let mut parsed_sources = HashMap::new();
    let mut total_edits = 0usize;

    for (_, _, layer_val) in &ordered {
        let Some(modules) = layer_val
            .get("GameData")
            .and_then(|g| g.get("modules"))
            .and_then(Json::as_array)
        else {
            continue;
        };
        for module in modules {
            let Some(target) = module.get("target").and_then(Json::as_str) else {
                continue;
            };
            let norm = target.replace('\\', "/").to_ascii_lowercase();
            let Some(mut prop) = gd_index.target_files.remove(&norm) else {
                continue;
            };
            total_edits += apply::apply_module(&mut prop, module, &gd_index, &mut parsed_sources);
            gd_index.target_files.insert(norm, prop);
        }
    }

    if total_edits == 0 {
        return Err("no GameData edits matched the installed game binaries".into());
    }

    let mut by_wad: BTreeMap<String, Vec<(String, Vec<u8>)>> = BTreeMap::new();
    for (norm, prop) in &gd_index.target_files {
        let wad_path = gd_index
            .target_wads
            .get(norm)
            .ok_or_else(|| format!("missing WAD path for '{norm}'"))?;
        let wad_name = wad_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("invalid WAD file name '{}'", wad_path.display()))?
            .to_owned();
        let bytes =
            serialize_prop_file(prop).map_err(|e| format!("could not serialize '{norm}': {e}"))?;
        by_wad
            .entry(wad_name)
            .or_default()
            .push((norm.clone(), bytes));
    }

    for (wad_name, bins) in &by_wad {
        merge_into_mod_wad(mod_dir, wad_name, bins)?;
    }

    if has_gamedata_layers(&current_info) {
        std::fs::write(&source_path, &raw_info_bytes)
            .map_err(|e| format!("could not write '{}': {e}", source_path.display()))?;
    }

    let mut stripped = source_meta;
    if let Some(layers) = stripped.get_mut("Layers").and_then(Json::as_object_mut) {
        for layer in layers.values_mut() {
            if let Some(obj) = layer.as_object_mut() {
                obj.remove("GameData");
            }
        }
    }
    let stripped_bytes = serde_json::to_vec_pretty(&stripped)
        .map_err(|e| format!("could not serialize stripped info.json: {e}"))?;
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let info_tmp = info_path.with_extension(format!("json.{}.{seq}.tmp", std::process::id()));
    std::fs::write(&info_tmp, stripped_bytes)
        .map_err(|e| format!("could not write '{}': {e}", info_tmp.display()))?;
    let _ = std::fs::remove_file(&info_path); // ignore-ok: break any hardlink before replacing manifest
    std::fs::rename(&info_tmp, &info_path)
        .map_err(|e| format!("could not replace '{}': {e}", info_path.display()))?;
    std::fs::write(&stamp_path, &expected_stamp)
        .map_err(|e| format!("could not write '{}': {e}", stamp_path.display()))?;

    info!(
        mod_dir = %mod_dir.display(),
        compiled_bins = gd_index.target_files.len(),
        edits_applied = total_edits,
        elapsed_ms = started.elapsed().as_millis(),
        "Compiled GameData layers into native PROP binaries"
    );
    Ok(true)
}

pub fn materialize_gamedata_mods(
    staged: Vec<String>,
    mods_dir: &Path,
    game_dir: &Path,
) -> Vec<String> {
    let needs_check = staged.iter().any(|name| {
        let dir = mods_dir.join(name);
        let info = dir.join("META").join("info.json");
        dir.join(GAMEDATA_SOURCE_FILE).is_file()
            || std::fs::read_to_string(info).is_ok_and(|txt| txt.contains("\"GameData\""))
    });
    if !needs_check {
        return staged;
    }
    let game = match get_or_index_game(game_dir) {
        Ok(game) => game,
        Err(e) => {
            warn!(error = %e, "Could not index game for GameData materialization");
            return staged;
        }
    };
    for name in &staged {
        let dir = mods_dir.join(name);
        if let Err(e) = materialize_one_mod(&dir, &game) {
            warn!(
                mod_name = %name,
                error = %e,
                "Could not compile GameData mod locally; keeping original manifest"
            );
        }
    }
    staged
}
