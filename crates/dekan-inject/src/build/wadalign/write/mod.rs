mod recovery;

pub use recovery::{restore_from_disk, scan_unrestored};

use super::patch::{SlotPatch, WadAlignPatch};
use super::plan::Placement;
use crate::error::InjectError;
use dekan_wad::align::holds_patch;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use tracing::{debug, error, info, warn};
use xxhash_rust::xxh3::xxh3_64;

fn resolve(game_dir: &Path, wad_path: &Path) -> PathBuf {
    if wad_path.is_absolute() {
        wad_path.to_path_buf()
    } else {
        game_dir.join(wad_path)
    }
}

fn write_rank(wad: &Path) -> u8 {
    let name = wad
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.starts_with("global.") {
        0
    } else if wad
        .components()
        .any(|c| c.as_os_str().eq_ignore_ascii_case("Champions"))
    {
        2
    } else {
        1
    }
}

fn write_order(patch: &WadAlignPatch) -> Vec<(&PathBuf, &Vec<SlotPatch>)> {
    let mut wads: Vec<(&PathBuf, &Vec<SlotPatch>)> = patch.wads.iter().collect();
    wads.sort_by(|a, b| {
        write_rank(a.0)
            .cmp(&write_rank(b.0))
            .then_with(|| a.0.cmp(b.0))
    });
    wads
}

pub fn build_wad_patches(
    placements: Vec<Placement>,
) -> Result<Vec<(PathBuf, Vec<SlotPatch>)>, InjectError> {
    let mut by_wad: HashMap<PathBuf, Vec<Placement>> = HashMap::new();
    for p in placements {
        by_wad.entry(p.wad_path.clone()).or_default().push(p);
    }
    let io = |e: std::io::Error| InjectError::Io(e);
    let mut result = Vec::new();
    let mut occupied: Option<(PathBuf, u64)> = None;
    'wads: for (wad_path, mut wad_placements) in by_wad {
        wad_placements.sort_by_key(|p| p.data_offset);
        let mut file = std::fs::File::open(&wad_path).map_err(io)?;
        let mut patches = Vec::with_capacity(wad_placements.len());
        for placement in wad_placements {
            file.seek(SeekFrom::Start(placement.data_offset))
                .map_err(io)?;
            let mut original = vec![0u8; placement.chunk.len()];
            file.read_exact(&mut original).map_err(io)?;
            if holds_patch(&original) {
                occupied = Some((wad_path.clone(), placement.data_offset));
                break 'wads;
            }
            patches.push(SlotPatch {
                data_offset: placement.data_offset,
                checksum: placement.checksum,
                chunk: placement.chunk,
                original,
            });
        }
        result.push((wad_path, patches));
    }
    if let Some((wad, offset)) = occupied {
        error!(wad = %wad.display(), offset, "Slot already holds a Dekan patch; its original bytes are gone from the file");
        return Err(InjectError::Overlay(format!(
            "{} already holds a Dekan patch at offset {offset}: a restore from a previous session is still pending, so the game's original bytes are not in the file and must not be overwritten. Restore the game files (Riot Client repair) before injecting again.",
            wad.display()
        )));
    }
    Ok(result)
}

fn slot_still_patched(
    file: &mut std::fs::File,
    offset: u64,
    len: usize,
    checksum: u64,
) -> Result<bool, InjectError> {
    let io = |e: std::io::Error| InjectError::Io(e);
    file.seek(SeekFrom::Start(offset)).map_err(io)?;
    let mut current = vec![0u8; len];
    if file.read_exact(&mut current).is_err() {
        return Ok(false);
    }
    Ok(xxh3_64(&current) == checksum)
}

pub(super) fn slot_holds_patch(file: &mut std::fs::File, offset: u64, len: usize) -> bool {
    if file.seek(SeekFrom::Start(offset)).is_err() {
        return false;
    }
    let mut current = vec![0u8; len];
    file.read_exact(&mut current).is_ok() && holds_patch(&current)
}

pub(super) fn original_times(file: &std::fs::File) -> Option<std::fs::FileTimes> {
    let meta = file.metadata().ok()?;
    let times = std::fs::FileTimes::new()
        .set_modified(meta.modified().ok()?)
        .set_accessed(meta.accessed().ok()?);
    Some(times)
}

pub(super) fn restore_times(file: &std::fs::File, stamp: Option<std::fs::FileTimes>, wad: &Path) {
    let Some(times) = stamp else {
        warn!(wad = %wad.display(), "WAD timestamps could not be read, so the file keeps the time of this write");
        return;
    };
    if let Err(e) = file.set_times(times) {
        warn!(wad = %wad.display(), err = %e, "WAD timestamps not put back; the game launcher may see the file as modified");
    }
}

static PATCH_LOCK: Mutex<()> = Mutex::new(());

static LIVE_PATCH_KEY: AtomicU64 = AtomicU64::new(0);

pub(super) fn hold_patch_lock() -> std::sync::MutexGuard<'static, ()> {
    PATCH_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn apply(game_dir: &Path, patch: &WadAlignPatch) -> Result<usize, InjectError> {
    let _serialized = hold_patch_lock();
    LIVE_PATCH_KEY.store(patch.key, Ordering::SeqCst);
    recovery::write_recovery_state(game_dir, patch);
    let io = |e: std::io::Error| InjectError::Io(e);
    let mut written = 0usize;
    let mut bytes = 0u64;
    let mut touched: Vec<String> = Vec::with_capacity(patch.wads.len());
    for (wad, slots) in write_order(patch) {
        let full = resolve(game_dir, wad);
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&full)
            .map_err(io)?;
        let stamp = original_times(&file);
        let mut wad_bytes = 0u64;
        for sp in slots {
            file.seek(SeekFrom::Start(sp.data_offset)).map_err(io)?;
            file.write_all(&sp.chunk).map_err(io)?;
            written += 1;
            wad_bytes += sp.chunk.len() as u64;
            debug!(wad = %full.display(), offset = sp.data_offset, len = sp.chunk.len(), "Slot bytes written in place");
        }
        file.flush().map_err(io)?;
        restore_times(&file, stamp, &full);
        bytes += wad_bytes;
        touched.push(format!("{}:{wad_bytes}", wad.display()));
    }
    info!(
        slots = written,
        wads = patch.wads.len(),
        bytes,
        touched = ?touched,
        "WadAlign patch applied in place"
    );
    Ok(written)
}

pub fn restore(game_dir: &Path, patch: &WadAlignPatch) -> Result<usize, InjectError> {
    let _serialized = hold_patch_lock();
    if LIVE_PATCH_KEY.load(Ordering::SeqCst) != patch.key {
        info!(
            key = patch.key,
            "A newer patch replaced this one in the game's files; this one is not undone"
        );
        return Ok(0);
    }
    LIVE_PATCH_KEY.store(0, Ordering::SeqCst);
    let io = |e: std::io::Error| InjectError::Io(e);
    let mut restored = 0usize;
    let mut stopped: Option<(PathBuf, u64)> = None;
    'wads: for (wad, slots) in write_order(patch).into_iter().rev() {
        let full = resolve(game_dir, wad);
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&full)
            .map_err(io)?;
        let stamp = original_times(&file);
        for sp in slots.iter().rev() {
            if !slot_still_patched(&mut file, sp.data_offset, sp.original.len(), sp.checksum)? {
                stopped = Some((full.clone(), sp.data_offset));
                restore_times(&file, stamp, &full);
                break 'wads;
            }
            file.seek(SeekFrom::Start(sp.data_offset)).map_err(io)?;
            file.write_all(&sp.original).map_err(io)?;
            restored += 1;
        }
        file.flush().map_err(io)?;
        restore_times(&file, stamp, &full);
    }
    match stopped {
        Some((wad, offset)) => warn!(
            wad = %wad.display(),
            offset,
            restored,
            "Slot no longer holds Dekan bytes; restore stopped here and the recovery state is kept"
        ),
        None if restored > 0 => recovery::clear_recovery_state(),
        None => {}
    }
    Ok(restored)
}

#[cfg(test)]
mod tests;
