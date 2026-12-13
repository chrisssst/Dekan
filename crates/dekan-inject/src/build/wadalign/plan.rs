use super::host_index::{HostIndex, HostSlot};
use crate::error::InjectError;
use dekan_wad::align::{AlignError, align_raw_chunk, align_zstd_chunk};
use dekan_wad::prop::{is_prop, pad_prop_exact};
use dekan_wad::wad::CompressionType;
use std::collections::HashSet;
use std::path::PathBuf;
use tracing::debug;

#[derive(Debug)]
pub struct ModEntry {
    pub path: String,
    pub hash: u64,
    pub game_wad: Option<PathBuf>,
    pub data: Vec<u8>,
    pub compression: CompressionType,
    pub uncompressed_size: usize,
    pub checksum: u64,
}

impl ModEntry {
    pub fn payload(&self) -> Option<Vec<u8>> {
        match self.compression {
            CompressionType::Raw => Some(self.data.clone()),
            CompressionType::Zstd | CompressionType::ZstdChunked => {
                zstd::decode_all(&self.data[..]).ok()
            }
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct Placement {
    pub wad_path: PathBuf,
    pub data_offset: u64,
    pub checksum: u64,
    pub chunk: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct PlanOutcome {
    pub placements: Vec<Placement>,
    pub overflow: Vec<usize>,
    pub satisfied: usize,
    pub used: HashSet<(PathBuf, u64)>,
}

pub fn pad_to_slot(payload: &[u8], usz: usize, dummy_index: u32) -> Option<Vec<u8>> {
    if payload.len() > usz {
        return None;
    }
    if is_prop(payload) {
        return pad_prop_exact(payload, usz, dummy_index).ok();
    }
    let mut padded = payload.to_vec();
    padded.resize(usz, 0);
    Some(padded)
}

fn align_into(slot: &HostSlot, entry: &ModEntry, index: usize) -> Result<Vec<u8>, AlignError> {
    let payload = entry
        .payload()
        .ok_or(AlignError::UnsupportedKind(entry.compression as u8))?;
    let dummy_index = dekan_wad::prop::DUMMY_INDEX_BASE.wrapping_add(
        u32::try_from(index)
            .unwrap_or(0)
            .wrapping_mul(dekan_wad::prop::DUMMY_INDEX_STRIDE),
    );
    match slot.spec.kind {
        CompressionType::Zstd => {
            let padded = pad_to_slot(&payload, slot.spec.usz, dummy_index).ok_or(
                AlignError::UncompressedTooLarge {
                    payload: payload.len(),
                    usz: slot.spec.usz,
                },
            )?;
            align_zstd_chunk(&padded, slot.spec.csz, slot.spec.usz, slot.spec.checksum)
        }
        CompressionType::Raw => align_raw_chunk(&payload, slot.spec.csz, slot.spec.checksum),
        other => Err(AlignError::UnsupportedKind(other as u8)),
    }
}

pub fn compute(hosts: &HostIndex, entries: &[ModEntry]) -> Result<PlanOutcome, InjectError> {
    let mut by_hash: std::collections::HashMap<u64, Vec<&HostSlot>> =
        std::collections::HashMap::new();
    for slots in hosts.values() {
        for slot in slots {
            by_hash.entry(slot.path_hash).or_default().push(slot);
        }
    }
    for candidates in by_hash.values_mut() {
        candidates.sort_by_key(|s| (s.shared, std::cmp::Reverse(s.spec.csz)));
    }

    let mut out = PlanOutcome::default();
    let empty: Vec<&HostSlot> = Vec::new();

    for (index, entry) in entries.iter().enumerate() {
        let candidates = by_hash.get(&entry.hash).unwrap_or(&empty);
        let mut placed = false;
        let mut satisfied = false;
        for slot in candidates {
            if entry.checksum == slot.spec.checksum {
                debug!(
                    path = %entry.path,
                    slot_hash = format!("{:016x}", slot.path_hash),
                    "Mod entry identical to the game file; nothing to write"
                );
                satisfied = true;
                break;
            }
            let key = (slot.wad_path.clone(), slot.data_offset);
            if out.used.contains(&key) {
                continue;
            }
            match align_into(slot, entry, index) {
                Ok(chunk) => {
                    out.used.insert(key);
                    debug!(
                        path = %entry.path,
                        wad = %slot.wad_path.display(),
                        slot_hash = format!("{:016x}", slot.path_hash),
                        csz = slot.spec.csz,
                        "Mod entry placed in its own slot"
                    );
                    out.placements.push(Placement {
                        wad_path: slot.wad_path.clone(),
                        data_offset: slot.data_offset,
                        checksum: slot.spec.checksum,
                        chunk,
                    });
                    placed = true;
                    break;
                }
                Err(e) => {
                    debug!(path = %entry.path, error = %e, "Own slot cannot host entry; trying next");
                }
            }
        }
        if satisfied {
            out.satisfied += 1;
            continue;
        }
        if !placed {
            debug!(
                hash = format!("{:016x}", entry.hash),
                bytes = entry.data.len(),
                own_slots = candidates.len(),
                "Mod entry offered to the borrow pool"
            );
            out.overflow.push(index);
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dekan_wad::align::SlotSpec;
    use xxhash_rust::xxh3::xxh3_64;

    fn slot(hash: u64, csz: usize, checksum: u64, kind: CompressionType) -> HostSlot {
        HostSlot {
            wad_path: PathBuf::from("Game.wad.client"),
            path_hash: hash,
            data_offset: 4096,
            spec: SlotSpec {
                csz,
                usz: csz,
                checksum,
                kind,
            },
            shared: false,
        }
    }

    fn index(slot: HostSlot) -> HostIndex {
        let mut idx = HostIndex::new();
        idx.insert("Game.wad.client".to_string(), vec![slot]);
        idx
    }

    #[test]
    fn identical_checksum_is_skipped_without_placement() {
        let checksum = 0xABCD_1234_5678_9999;
        let hosts = index(slot(0x42, 8192, checksum, CompressionType::Zstd));
        let entry = ModEntry {
            path: "x.bin".to_string(),
            hash: 0x42,
            game_wad: None,
            data: vec![1, 2, 3],
            compression: CompressionType::Zstd,
            uncompressed_size: 3,
            checksum,
        };
        let outcome = compute(&hosts, &[entry]).expect("compute");
        assert!(
            outcome.placements.is_empty(),
            "an entry identical to the game file emits no placement"
        );
        assert!(
            outcome.overflow.is_empty(),
            "an identical entry is never offered to the borrow pool"
        );
        assert_eq!(outcome.satisfied, 1);
    }

    #[test]
    fn an_entry_without_its_own_slot_becomes_overflow() {
        let hosts = index(slot(0x1, 8192, 0, CompressionType::Zstd));
        let entry = ModEntry {
            path: "new.dds".to_string(),
            hash: 0xFEED,
            game_wad: None,
            data: vec![1, 2, 3],
            compression: CompressionType::Zstd,
            uncompressed_size: 3,
            checksum: 7,
        };
        let outcome = compute(&hosts, &[entry]).expect("compute");
        assert!(outcome.placements.is_empty());
        assert_eq!(outcome.overflow.len(), 1);
    }

    #[test]
    fn an_entry_too_large_for_its_own_slot_becomes_overflow() {
        let hosts = index(slot(0x9, 512, 0x1234, CompressionType::Zstd));
        let entry = ModEntry {
            path: "big.dds".to_string(),
            hash: 0x9,
            game_wad: None,
            data: vec![0x7Au8; 400_000],
            compression: CompressionType::Zstd,
            uncompressed_size: 400_000,
            checksum: 0xFFFF,
        };
        let outcome = compute(&hosts, &[entry]).expect("compute");
        assert!(outcome.placements.is_empty());
        assert_eq!(outcome.overflow.len(), 1, "it must reach the borrow pool");
    }

    #[test]
    fn an_own_slot_chunk_decompresses_to_the_slot_size_exactly() {
        let payload: Vec<u8> = (0..4000u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 24) as u8)
            .collect();
        let compressed = zstd::bulk::compress(&payload, 3).expect("zstd");
        let csz = 8192usize;
        let slot_checksum = 0x0011_2233_4455_6677;
        let hosts = index(slot(0x7, csz, slot_checksum, CompressionType::Zstd));
        let entry = ModEntry {
            path: "mod.bin".to_string(),
            hash: 0x7,
            game_wad: None,
            data: compressed.clone(),
            compression: CompressionType::Zstd,
            uncompressed_size: payload.len(),
            checksum: xxh3_64(&compressed),
        };
        let outcome = compute(&hosts, &[entry]).expect("compute");
        assert_eq!(
            outcome.placements.len(),
            1,
            "smaller compressed chunk must be hosted"
        );
        let placement = &outcome.placements[0];
        assert_eq!(placement.chunk.len(), csz, "chunk fills the slot exactly");
        assert_eq!(
            xxh3_64(&placement.chunk),
            slot_checksum,
            "aligned chunk keeps the slot checksum"
        );
        let decoded = zstd::decode_all(&placement.chunk[..]).expect("decode");
        assert_eq!(
            decoded.len(),
            csz,
            "the table of contents declares this size and is never rewritten"
        );
        assert_eq!(
            &decoded[..payload.len()],
            &payload[..],
            "the mod payload stays at the front, the rest is padding"
        );
    }
}
