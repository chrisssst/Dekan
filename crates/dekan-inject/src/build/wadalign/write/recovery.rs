use super::{resolve, slot_still_patched};
use crate::build::wadalign::patch::WadAlignPatch;
use crate::error::InjectError;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use tracing::{error, info, warn};

#[cfg(not(test))]
fn state_dir() -> Option<PathBuf> {
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(|d| PathBuf::from(d).join("Dekan").join("state"))
}

#[cfg(test)]
fn state_dir() -> Option<PathBuf> {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    Some(
        ROOT.get_or_init(|| {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            std::env::temp_dir().join(format!(
                "dekan-wadalign-tests-{}-{stamp}",
                std::process::id()
            ))
        })
        .clone(),
    )
}

pub(super) fn applied_json_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("wadalign_applied.json"))
}

fn originals_pack_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("wadalign_originals.pack"))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AppliedSlot {
    offset: u64,
    len: u64,
    pack_at: u64,
    checksum: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AppliedWad {
    wad: String,
    slots: Vec<AppliedSlot>,
}

pub(super) fn write_recovery_state(game_dir: &Path, patch: &WadAlignPatch) {
    let (Some(json_p), Some(pack_p)) = (applied_json_path(), originals_pack_path()) else {
        return;
    };
    if let Some(dir) = json_p.parent() {
        let _ = std::fs::create_dir_all(dir); // ignore-ok: state dir is best-effort crash recovery
    }
    let mut pack = Vec::new();
    let mut manifest = Vec::new();
    for (wad, slots) in super::write_order(patch) {
        let full = resolve(game_dir, wad);
        let mut aslots = Vec::with_capacity(slots.len());
        for sp in slots {
            let pack_at = pack.len() as u64;
            pack.extend_from_slice(&sp.original);
            aslots.push(AppliedSlot {
                offset: sp.data_offset,
                len: sp.original.len() as u64,
                pack_at,
                checksum: sp.checksum,
            });
        }
        manifest.push(AppliedWad {
            wad: full.to_string_lossy().into_owned(),
            slots: aslots,
        });
    }
    match serde_json::to_vec(&manifest) {
        Ok(json) => {
            let _ = std::fs::write(&pack_p, &pack); // ignore-ok: best-effort crash recovery pack
            let _ = std::fs::write(&json_p, json); // ignore-ok: best-effort crash recovery manifest
        }
        Err(e) => warn!(error = %e, "Could not serialize wadalign recovery manifest"),
    }
}

pub(super) fn clear_recovery_state() {
    if let Some(p) = applied_json_path() {
        let _ = std::fs::remove_file(p); // ignore-ok: missing file is not an error on clean exit
    }
    if let Some(p) = originals_pack_path() {
        let _ = std::fs::remove_file(p); // ignore-ok: missing file is not an error on clean exit
    }
}

fn read_manifest() -> Vec<AppliedWad> {
    let Some(json_p) = applied_json_path() else {
        return Vec::new();
    };
    let bytes = match std::fs::read(&json_p) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            warn!(error = %e, "Could not read wadalign recovery manifest");
            return Vec::new();
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(m) => m,
        Err(e) => {
            warn!(error = %e, "wadalign recovery manifest is corrupt; removing it");
            let _ = std::fs::remove_file(&json_p); // ignore-ok: corrupt manifest removed to avoid false positives
            Vec::new()
        }
    }
}

pub fn scan_unrestored(_game_dir: &Path) -> Vec<PathBuf> {
    let mut dirty = Vec::new();
    for wad in read_manifest() {
        let path = PathBuf::from(&wad.wad);
        let Ok(mut file) = std::fs::File::open(&path) else {
            continue;
        };
        let patched = wad.slots.iter().any(|s| {
            matches!(
                slot_still_patched(&mut file, s.offset, s.len as usize, s.checksum),
                Ok(true)
            )
        });
        if patched {
            dirty.push(path);
        }
    }
    if !dirty.is_empty() {
        info!(
            files = dirty.len(),
            "on-disk WAD patches not restored from a previous session"
        );
    }
    dirty
}

pub fn restore_from_disk(_game_dir: &Path) -> Result<usize, InjectError> {
    let _serialized = super::hold_patch_lock();
    let manifest = read_manifest();
    if manifest.is_empty() {
        return Ok(0);
    }
    let io = |e: std::io::Error| InjectError::Io(e);
    let pack = match originals_pack_path().map(std::fs::read) {
        Some(Ok(p)) => p,
        _ => {
            warn!("wadalign recovery pack missing; cannot restore patched WADs from disk");
            return Ok(0);
        }
    };
    let mut restored = 0usize;
    let mut unaccounted = 0usize;
    for wad in manifest.iter().rev() {
        let path = PathBuf::from(&wad.wad);
        let mut file = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) => {
                warn!(wad = %path.display(), error = %e, "Cannot open patched WAD to restore");
                unaccounted += wad.slots.len();
                continue;
            }
        };
        let stamp = super::original_times(&file);
        for s in &wad.slots {
            let (start, end) = (s.pack_at as usize, (s.pack_at + s.len) as usize);
            let Some(original) = pack.get(start..end) else {
                warn!(wad = %path.display(), "recovery pack too short for slot; skipping");
                unaccounted += 1;
                continue;
            };
            if !slot_still_patched(&mut file, s.offset, s.len as usize, s.checksum)? {
                if super::slot_holds_patch(&mut file, s.offset, s.len as usize) {
                    unaccounted += 1;
                }
                continue;
            }
            file.seek(SeekFrom::Start(s.offset)).map_err(io)?;
            file.write_all(original).map_err(io)?;
            restored += 1;
        }
        file.flush().map_err(io)?;
        super::restore_times(&file, stamp, &path);
    }
    if unaccounted > 0 {
        error!(
            restored,
            unaccounted,
            "Patched slots whose original bytes do not match the recovery pack; the state is kept so the next run can try again, and the game's file verifier is the only way back for them"
        );
        return Ok(restored);
    }
    clear_recovery_state();
    info!(
        slots = restored,
        "Patched WADs restored from on-disk recovery state"
    );
    Ok(restored)
}
