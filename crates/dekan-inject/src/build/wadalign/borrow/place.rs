use super::super::plan::{ModEntry, Placement};
use super::pool::{BorrowSlot, CandidatePool, HostNeed};
use dekan_wad::align::{AlignError, align_zstd_chunk};
use dekan_wad::prop::is_prop;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use tracing::{debug, warn};

const TEX_SIGNATURE: &[u8; 4] = b"TEX\0";

const MAX_SLOT_TRIES: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BorrowTarget {
    pub path_hash: u64,
    pub path: Option<String>,
}

pub type Redirects = HashMap<u64, BorrowTarget>;

#[derive(Debug, Default)]
pub struct BorrowOutcome {
    pub placements: Vec<(u64, Placement)>,
    pub redirects: Redirects,
    pub skipped: Vec<String>,
}

#[must_use]
pub fn links_borrowed_files(wad: &Path) -> bool {
    !wad.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.to_ascii_lowercase().starts_with("ui."))
}

fn align_into_slot(
    slot: &BorrowSlot,
    payload: &[u8],
    dummy_index: u32,
) -> Result<Vec<u8>, AlignError> {
    let padded = super::super::plan::pad_to_slot(payload, slot.spec.usz, dummy_index).ok_or(
        AlignError::UncompressedTooLarge {
            payload: payload.len(),
            usz: slot.spec.usz,
        },
    )?;
    align_zstd_chunk(&padded, slot.spec.csz, slot.spec.usz, slot.spec.checksum)
}

fn hostable_payload(entry: &ModEntry) -> Option<Vec<u8>> {
    let payload = entry.payload()?;
    if payload.starts_with(TEX_SIGNATURE) {
        return dekan_wad::tex_to_dds(&payload).ok();
    }
    Some(payload)
}

pub fn host_overflow(pool: &mut CandidatePool, entries: &[&ModEntry]) -> BorrowOutcome {
    let mut outcome = BorrowOutcome::default();
    for (index, entry) in entries.iter().enumerate() {
        let label = || {
            if entry.path.is_empty() {
                format!("{:016x}", entry.hash)
            } else {
                entry.path.clone()
            }
        };
        let wad = entry.game_wad.as_deref();
        if wad.is_none_or(|w| !links_borrowed_files(w)) {
            outcome.skipped.push(label());
            continue;
        }
        let Some(payload) = hostable_payload(entry) else {
            outcome.skipped.push(label());
            continue;
        };
        if is_prop(&payload) {
            outcome.skipped.push(label());
            continue;
        }
        let dummy_index = dekan_wad::prop::DUMMY_INDEX_BASE.wrapping_add(
            u32::try_from(index)
                .unwrap_or(0)
                .wrapping_mul(dekan_wad::prop::DUMMY_INDEX_STRIDE),
        );
        match host_payload(pool, extension(&entry.path), &payload, dummy_index)
            .or_else(|| host_trimmed_mesh(pool, entry, &payload, dummy_index))
        {
            Some((slot, chunk)) => {
                outcome.placements.push((
                    entry.hash,
                    Placement {
                        wad_path: slot.wad_path.clone(),
                        data_offset: slot.data_offset,
                        checksum: slot.spec.checksum,
                        chunk,
                    },
                ));
                outcome.redirects.insert(
                    entry.hash,
                    BorrowTarget {
                        path_hash: slot.path_hash,
                        path: slot.path.clone(),
                    },
                );
            }
            None => outcome.skipped.push(label()),
        }
    }
    debug!(
        borrowed = outcome.placements.len(),
        skipped = outcome.skipped.len(),
        "Borrow pool hosted the entries that do not fit their own slot"
    );
    outcome
}

const SKN_MAGIC: [u8; 4] = [0x33, 0x22, 0x11, 0x00];

fn host_trimmed_mesh(
    pool: &mut CandidatePool,
    entry: &ModEntry,
    payload: &[u8],
    dummy_index: u32,
) -> Option<(BorrowSlot, Vec<u8>)> {
    if payload.get(..4)? != SKN_MAGIC {
        return None;
    }
    let trimmed = dekan_wad::trim_skn_to_fit(payload, usize::MAX)?;
    let hosted = host_payload(pool, extension(&entry.path), &trimmed, dummy_index);
    if hosted.is_some() {
        warn!(
            path = %entry.path,
            was = payload.len(),
            now = trimmed.len(),
            "A mesh did not fit any slot whole; its last part was dropped so the rest of the skin loads"
        );
    }
    hosted
}

fn extension(path: &str) -> Option<&str> {
    path.rsplit_once('.').map(|(_, ext)| ext)
}

pub(super) fn host_payload(
    pool: &mut CandidatePool,
    ext: Option<&str>,
    payload: &[u8],
    dummy_index: u32,
) -> Option<(BorrowSlot, Vec<u8>)> {
    let need = HostNeed {
        wad: None,
        payload_len: payload.len(),
        prefer_ext: ext,
    };
    let mut rejected = Vec::new();
    let mut hosted = None;
    for _ in 0..MAX_SLOT_TRIES {
        let Some(slot) = pool.take_host(&need) else {
            break;
        };
        match align_into_slot(&slot, payload, dummy_index) {
            Ok(chunk) => {
                hosted = Some((slot, chunk));
                break;
            }
            Err(e) => {
                debug!(error = %e, "Borrowed slot does not take the payload; trying the next");
                rejected.push(slot);
            }
        }
    }
    for slot in rejected {
        pool.release(slot);
    }
    hosted
}

pub fn warn_unplaced(skipped: &[String]) {
    if let Some(first) = skipped.first() {
        warn!(
            entries = skipped.len(),
            first = %first,
            "Entries left out: no borrowed slot holds them, or they are a BIN or an interface file"
        );
    }
}

pub fn file_remap(redirects: &Redirects) -> BTreeMap<u64, u64> {
    redirects
        .iter()
        .map(|(hash, target)| (*hash, target.path_hash))
        .collect()
}

pub fn string_remap(
    redirects: &Redirects,
    original_paths: &HashMap<u64, String>,
) -> BTreeMap<Vec<u8>, Vec<u8>> {
    redirects
        .iter()
        .filter_map(|(hash, target)| {
            let old_path = original_paths.get(hash)?;
            let new_path = target.path.as_deref()?;
            Some((
                old_path.to_ascii_lowercase().into_bytes(),
                new_path.as_bytes().to_vec(),
            ))
        })
        .collect()
}

#[cfg(test)]
#[path = "place_tests/mod.rs"]
mod tests;
