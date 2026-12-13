pub mod borrow;
pub mod host_index;
pub mod patch;
pub mod plan;
mod skin0;
pub mod write;

pub use patch::WadAlignPatch;
pub use write::{apply, restore, restore_from_disk, scan_unrestored};

use crate::error::InjectError;
use dekan_wad::hash::wad_path_hash;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::{error, info, warn};

pub struct WadAlignInput {
    pub path: String,
    pub data: Vec<u8>,
    pub path_hash: Option<u64>,
    pub wad_relpath: Option<std::path::PathBuf>,
    pub compression: dekan_wad::wad::CompressionType,
    pub uncompressed_size: usize,
    pub checksum: u64,
}

pub fn build_patch(
    game_dir: &Path,
    entries: &[WadAlignInput],
    cancel: &AtomicBool,
) -> Result<WadAlignPatch, InjectError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(InjectError::Cancelled);
    }
    let wanted: std::collections::HashSet<std::path::PathBuf> = entries
        .iter()
        .filter_map(|e| e.wad_relpath.as_ref())
        .map(|rel| game_dir.join(rel))
        .collect();
    let hosts = host_index::build_for(game_dir, &wanted)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(InjectError::Cancelled);
    }
    let mut mod_entries: Vec<plan::ModEntry> = entries
        .iter()
        .map(|e| plan::ModEntry {
            hash: e.path_hash.unwrap_or_else(|| wad_path_hash(&e.path)),
            path: e.path.clone(),
            game_wad: e.wad_relpath.as_ref().map(|rel| game_dir.join(rel)),
            data: e.data.clone(),
            compression: e.compression,
            uncompressed_size: e.uncompressed_size,
            checksum: e.checksum,
        })
        .collect();
    let first = plan::compute(&hosts, &mod_entries)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(InjectError::Cancelled);
    }
    let pass = borrow::run(&hosts, &mut mod_entries, first)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(InjectError::Cancelled);
    }
    let own = pass.plan.placements.len();
    let borrowed = pass.borrowed.len();
    let mut placements = pass.plan.placements;
    placements.extend(pass.borrowed);
    let mut used: std::collections::HashSet<(std::path::PathBuf, u64)> = pass.plan.used;
    for placement in &placements {
        used.insert((placement.wad_path.clone(), placement.data_offset));
    }
    let skin0 = skin0::apply(&hosts, &mod_entries, &used)?;
    let skin0_slots = skin0.as_ref().map_or(0, |s| s.global_slots);
    if skin0.is_none()
        && borrowed > 0
        && mod_entries
            .iter()
            .any(|e| skin0::skin0_path_of(e).is_some())
    {
        error!(
            borrowed,
            "The skin0 stub found no host slot, so the borrowed assets would have nothing pointing at them; the patch is abandoned"
        );
        return Ok(WadAlignPatch::default());
    }
    if let Some(hosted) = skin0 {
        let own_skin0: std::collections::HashSet<(std::path::PathBuf, u64)> = hosted
            .placements
            .iter()
            .map(|p| (p.wad_path.clone(), p.data_offset))
            .collect();
        placements.retain(|p| !own_skin0.contains(&(p.wad_path.clone(), p.data_offset)));
        placements.extend(hosted.placements);
    }
    if placements.is_empty() {
        warn!(
            entries = entries.len(),
            satisfied = pass.plan.satisfied,
            "No mod entries placed in game WAD host slots"
        );
        return Ok(WadAlignPatch::default());
    }
    report_unplaced(&mod_entries, &pass.plan.overflow);
    let placed = placements.len();
    let key = patch_key(entries);
    let wad_patches = write::build_wad_patches(placements)?;
    let mut patch = WadAlignPatch {
        key,
        wads: std::collections::HashMap::new(),
    };
    for (wad_path, patches) in wad_patches {
        patch.wads.insert(wad_path, patches);
    }
    info!(
        entries = entries.len(),
        placed,
        own,
        borrowed,
        redirects = pass.redirects.len(),
        skin0_slots,
        rewritten = pass.rewritten,
        dropped = pass.dropped,
        slots = patch.slot_count(),
        wads = patch.wads.len(),
        "WadAlign patch computed"
    );
    Ok(patch)
}

fn report_unplaced(entries: &[plan::ModEntry], overflow: &[usize]) {
    if overflow.is_empty() {
        return;
    }
    let mut unplaced: Vec<(usize, String)> = overflow
        .iter()
        .filter_map(|i| entries.get(*i))
        .map(|e| {
            let name = if e.path.is_empty() {
                format!("{:016x}", e.hash)
            } else {
                e.path.clone()
            };
            (e.uncompressed_size, name)
        })
        .collect();
    unplaced.sort_unstable_by_key(|(size, _)| std::cmp::Reverse(*size));
    let biggest: Vec<String> = unplaced
        .iter()
        .take(8)
        .map(|(size, name)| format!("{name} ({size} B)"))
        .collect();
    warn!(
        unplaced = overflow.len(),
        biggest = ?biggest,
        "Mod entries found no host slot large enough; the game keeps its own asset for each of them"
    );
}

fn patch_key(entries: &[WadAlignInput]) -> u64 {
    let mut h = xxhash_rust::xxh3::Xxh3::new();
    for e in entries {
        let hash = e.path_hash.unwrap_or_else(|| wad_path_hash(&e.path));
        h.update(&hash.to_le_bytes());
        h.update(&(e.data.len() as u64).to_le_bytes());
    }
    h.digest()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn inp(path: &str, data: &[u8]) -> WadAlignInput {
        WadAlignInput {
            path: path.into(),
            data: data.to_vec(),
            path_hash: None,
            wad_relpath: None,
            compression: dekan_wad::wad::CompressionType::Zstd,
            uncompressed_size: data.len(),
            checksum: 0,
        }
    }

    fn inp_hash(hash: u64, data: &[u8]) -> WadAlignInput {
        WadAlignInput {
            path: String::new(),
            data: data.to_vec(),
            path_hash: Some(hash),
            wad_relpath: None,
            compression: dekan_wad::wad::CompressionType::Zstd,
            uncompressed_size: data.len(),
            checksum: 0,
        }
    }

    #[test]
    fn wad_align_input_path_field() {
        let e = inp("Champions/Aatrox.wad.client", &[1, 2, 3]);
        assert_eq!(e.path, "Champions/Aatrox.wad.client");
        assert_eq!(e.data.len(), 3);
        assert!(e.path_hash.is_none());
    }

    #[test]
    fn wad_align_input_hash_override() {
        let e = inp_hash(0xdeadbeef_cafebabe, &[7, 8]);
        assert_eq!(e.path_hash, Some(0xdeadbeef_cafebabe));
        assert!(e.path.is_empty());
    }

    #[test]
    fn patch_key_deterministic() {
        let entries = vec![inp("a.wad", &[1]), inp("b.wad", &[2, 3])];
        assert_eq!(patch_key(&entries), patch_key(&entries));
    }

    #[test]
    fn patch_key_differs_on_different_path() {
        assert_ne!(
            patch_key(&[inp("x.wad", &[1])]),
            patch_key(&[inp("y.wad", &[1])])
        );
    }

    #[test]
    fn patch_key_hash_override_differs_from_path() {
        let with_hash = vec![inp_hash(0xdeadbeef_cafebabe, &[1])];
        let with_path = vec![inp("some/path.bin", &[1])];
        assert_ne!(patch_key(&with_hash), patch_key(&with_path));
    }

    #[test]
    fn patch_key_same_hash_override_same_key() {
        let a = vec![inp_hash(42, &[1])];
        let b = vec![inp_hash(42, &[1])];
        assert_eq!(patch_key(&a), patch_key(&b));
    }

    #[test]
    fn build_patch_cancel_returns_cancelled() {
        let dir = std::path::Path::new("/nonexistent");
        let cancel = AtomicBool::new(true);
        let result = build_patch(dir, &[], &cancel);
        assert!(matches!(result, Err(crate::error::InjectError::Cancelled)));
    }

    #[test]
    fn build_patch_missing_dir_returns_empty_or_error() {
        let dir = std::path::Path::new("/nonexistent/game/that/does/not/exist");
        let cancel = AtomicBool::new(false);
        let result = build_patch(dir, &[inp("a.wad", &[42])], &cancel);
        if let Ok(p) = result {
            assert!(p.is_empty());
        }
    }

    #[test]
    fn wad_align_patch_default_is_empty() {
        let p = WadAlignPatch::default();
        assert!(p.is_empty());
        assert_eq!(p.slot_count(), 0);
    }
}
