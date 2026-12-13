use crate::error::InjectError;
use dekan_wad::WadFile;
use dekan_wad::align::{SlotSpec, slots_from_wad};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tracing::debug;

#[derive(Debug, Clone)]
pub struct HostSlot {
    pub wad_path: PathBuf,
    pub path_hash: u64,
    pub data_offset: u64,
    pub spec: SlotSpec,
    pub shared: bool,
}

pub type HostIndex = HashMap<String, Vec<HostSlot>>;
const GLOBAL_WAD: &str = "Global.wad.client";

pub fn scan_wad(wad_path: &Path) -> Result<Vec<HostSlot>, InjectError> {
    let wad = match WadFile::open_toc_only(wad_path) {
        Ok(w) => w,
        Err(e) => {
            debug!(wad = %wad_path.display(), error = %e, "WAD not scannable for host slots");
            return Ok(Vec::new());
        }
    };
    let slots = slots_from_wad(&wad)
        .into_iter()
        .map(|s| HostSlot {
            wad_path: wad_path.to_path_buf(),
            path_hash: s.path_hash,
            data_offset: s.data_offset,
            spec: s.spec,
            shared: s.shared,
        })
        .collect::<Vec<_>>();
    debug!(wad = %wad_path.display(), slots = slots.len(), "WAD scanned for host slots");
    Ok(slots)
}

fn lends_slots(name: &str) -> bool {
    name == dekan_wad::hash::mount_name(GLOBAL_WAD)
}

pub fn build(game_dir: &Path) -> Result<HostIndex, InjectError> {
    build_for(game_dir, &HashSet::new())
}

pub fn build_for(game_dir: &Path, wanted: &HashSet<PathBuf>) -> Result<HostIndex, InjectError> {
    let game = crate::build::overlay_builder::get_or_index_game(game_dir)?;
    let mut index = HostIndex::new();
    let mut scanned = 0usize;
    for (name, game_wad) in game.iter() {
        if !lends_slots(name) && !wanted.contains(&game_wad.path) {
            continue;
        }
        scanned += 1;
        let slots = scan_wad(&game_wad.path)?;
        if !slots.is_empty() {
            index.insert(name.clone(), slots);
        }
    }
    debug!(
        wads = index.len(),
        scanned,
        of = game.len(),
        total_slots = index.values().map(|v| v.len()).sum::<usize>(),
        "Host index built"
    );
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_archive_that_lends_slots_is_named_as_the_game_index_keys_it() {
        assert!(lends_slots(&dekan_wad::hash::mount_name(GLOBAL_WAD)));
        assert!(!lends_slots(GLOBAL_WAD));
        assert!(!lends_slots("champions/missfortune"));
    }
}
