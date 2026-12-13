use super::borrow::{CandidatePool, unloaded_donors};
use super::host_index::{HostIndex, HostSlot};
use super::plan::{ModEntry, Placement, pad_to_slot};
use crate::error::InjectError;
use dekan_wad::align::align_zstd_chunk;
use dekan_wad::prop::{DUMMY_INDEX_BASE, DUMMY_INDEX_STRIDE, split_prop};
use std::collections::HashSet;
use std::path::PathBuf;
use tracing::info;

const MAX_PARTS: usize = 4;
const PAD_RESERVE: usize = 21;
const FRAME_RESERVE: usize = 64;
const FRAME_LEVEL: i32 = 3;

#[derive(Debug)]
pub struct Skin0Placement {
    pub placements: Vec<Placement>,
    pub global_slots: usize,
}

#[must_use]
pub fn is_skin0_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.starts_with("data/characters/") && lower.ends_with("/skins/skin0.bin")
}

fn champion_of(wad: &std::path::Path) -> Option<String> {
    let base = wad.file_name()?.to_str()?.split('.').next()?;
    (!base.is_empty()).then(|| base.to_ascii_lowercase())
}

#[must_use]
pub fn skin0_path_of(entry: &ModEntry) -> Option<String> {
    if is_skin0_path(&entry.path) {
        return Some(entry.path.clone());
    }
    let champion = champion_of(entry.game_wad.as_deref()?)?;
    let path = format!("data/characters/{champion}/skins/skin0.bin");
    (entry.hash == dekan_wad::hash::wad_path_hash(&path)).then_some(path)
}

fn stub_bytes(links: &[String]) -> Vec<u8> {
    let mut stub = Vec::with_capacity(16 + links.len() * 64);
    stub.extend_from_slice(b"PROP");
    stub.extend_from_slice(&3u32.to_le_bytes());
    stub.extend_from_slice(&(links.len() as u32).to_le_bytes());
    for link in links {
        let bytes = link.as_bytes();
        stub.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
        stub.extend_from_slice(bytes);
    }
    stub.extend_from_slice(&0u32.to_le_bytes());
    stub
}

fn dummy_index(nth: usize) -> u32 {
    DUMMY_INDEX_BASE.wrapping_add(
        u32::try_from(nth)
            .unwrap_or(0)
            .wrapping_mul(DUMMY_INDEX_STRIDE),
    )
}

fn placed_in(
    wad_path: &std::path::Path,
    data_offset: u64,
    checksum: u64,
    csz: usize,
    usz: usize,
    payload: &[u8],
    nth: usize,
) -> Result<Placement, InjectError> {
    let padded = pad_to_slot(payload, usz, dummy_index(nth)).ok_or_else(|| {
        InjectError::Overlay(format!(
            "skin0 payload of {} B does not pad to a slot of {usz} B",
            payload.len()
        ))
    })?;
    let chunk = align_zstd_chunk(&padded, csz, usz, checksum)
        .map_err(|e| InjectError::Overlay(format!("skin0 slot alignment failed: {e}")))?;
    Ok(Placement {
        wad_path: wad_path.to_path_buf(),
        data_offset,
        checksum,
        chunk,
    })
}

fn host_parts(
    pool: &mut CandidatePool,
    parts: &[Vec<u8>],
) -> Option<(Vec<Placement>, Vec<String>)> {
    let mut placements = Vec::with_capacity(parts.len());
    let mut links = Vec::with_capacity(parts.len());
    for (nth, part) in parts.iter().enumerate() {
        let frame = zstd::bulk::compress(part, FRAME_LEVEL).ok()?;
        let slot = pool.take_fitting(part.len() + PAD_RESERVE, frame.len() + FRAME_RESERVE)?;
        let link = slot.path.clone()?;
        let placement = placed_in(
            &slot.wad_path,
            slot.data_offset,
            slot.spec.checksum,
            slot.spec.csz,
            slot.spec.usz,
            part,
            nth + 1,
        )
        .ok()?;
        placements.push(placement);
        links.push(link);
    }
    Some((placements, links))
}

fn own_slot<'a>(hosts: &'a HostIndex, entry: &ModEntry) -> Option<&'a HostSlot> {
    hosts
        .values()
        .flatten()
        .filter(|slot| slot.path_hash == entry.hash)
        .find(|slot| {
            entry
                .game_wad
                .as_deref()
                .is_none_or(|wad| slot.wad_path == wad)
        })
}

pub fn apply(
    hosts: &HostIndex,
    entries: &[ModEntry],
    used: &HashSet<(PathBuf, u64)>,
) -> Result<Option<Skin0Placement>, InjectError> {
    let Some((skin0, skin0_path)) = entries
        .iter()
        .find_map(|entry| skin0_path_of(entry).map(|path| (entry, path)))
    else {
        return Ok(None);
    };
    let Some(champ_slot) = own_slot(hosts, skin0) else {
        return Err(InjectError::Overlay(format!(
            "skin0 has no slot of its own in the game: {skin0_path}"
        )));
    };
    let Some(payload) = skin0.payload() else {
        return Err(InjectError::Overlay(
            "skin0 bytes cannot be decompressed".into(),
        ));
    };
    let replaced: HashSet<u64> = entries.iter().map(|entry| entry.hash).collect();
    let mut pool = CandidatePool::from_index(hosts, &Default::default(), &unloaded_donors());
    pool.exclude_hashes(&replaced);
    pool.exclude_slots(used);

    let mut hosted = None;
    for n_parts in 1..=MAX_PARTS {
        let Ok(parts) = split_prop(&payload, n_parts) else {
            break;
        };
        let taken = pool.clone();
        match host_parts(&mut pool, &parts) {
            Some(result) => {
                hosted = Some(result);
                break;
            }
            None => pool = taken,
        }
    }
    let Some((mut placements, links)) = hosted else {
        return Err(InjectError::Overlay(format!(
            "skin0 of {} B does not fit the donor slots, even in {MAX_PARTS} parts",
            payload.len()
        )));
    };
    let global_slots = placements.len();
    placements.push(placed_in(
        &champ_slot.wad_path,
        champ_slot.data_offset,
        champ_slot.spec.checksum,
        champ_slot.spec.csz,
        champ_slot.spec.usz,
        &stub_bytes(&links),
        0,
    )?);
    let donors: Vec<String> = placements
        .iter()
        .take(global_slots)
        .map(|p| {
            p.wad_path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        })
        .collect();
    info!(
        skin0 = %skin0_path,
        global_slots,
        donors = ?donors,
        own_slot = %champ_slot.wad_path.display(),
        slots = placements.len(),
        "Skin0 hosted in donor slots, its own slot links them"
    );
    Ok(Some(Skin0Placement {
        placements,
        global_slots,
    }))
}

#[cfg(test)]
mod tests;
