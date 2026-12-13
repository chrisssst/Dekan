use super::super::place::host_payload;
use super::super::pool::{BorrowSlot, CandidatePool};
use crate::build::wadalign::host_index::{HostIndex, HostSlot};
use crate::build::wadalign::plan::{ModEntry, Placement, pad_to_slot};
use dekan_wad::align::align_zstd_chunk;
use dekan_wad::hash::wad_path_hash;
use dekan_wad::prop::{
    DUMMY_INDEX_BASE, DUMMY_INDEX_STRIDE, PropEntry, PropFile, object_cost, parse_prop_file,
    serialize_prop_file, split_prop,
};
use dekan_wad::wad::CompressionType;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::PathBuf;
use tracing::debug;

const MAX_PARTS: usize = 8;
const FIRST_PART_DUMMY: u32 = 0x8000;
const MAP_BIN_COUNT: u32 = 100;

const fn fnv1a(name: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    let mut at = 0;
    while at < name.len() {
        hash ^= name[at].to_ascii_lowercase() as u32;
        hash = hash.wrapping_mul(0x0100_0193);
        at += 1;
    }
    hash
}

pub(super) const VFX_CLASS: u32 = fnv1a(b"VfxSystemDefinitionData");
const KEEP_IN_PLACE: [u32; 2] = [fnv1a(b"MapSkin"), fnv1a(b"GameModeMapData")];

type Taken = Vec<(BorrowSlot, Vec<u8>)>;

#[derive(Debug)]
pub struct HostedBin {
    pub own: Placement,
    pub own_key: (PathBuf, u64),
    pub parts: Vec<Placement>,
}

pub struct BinHoster<'a> {
    hosts: &'a HostIndex,
    next_dummy: u32,
}

impl<'a> BinHoster<'a> {
    #[must_use]
    pub fn new(hosts: &'a HostIndex) -> Self {
        Self {
            hosts,
            next_dummy: FIRST_PART_DUMMY,
        }
    }

    pub fn host(
        &mut self,
        pool: &mut CandidatePool,
        entry: &ModEntry,
        used: &HashSet<(PathBuf, u64)>,
    ) -> Option<HostedBin> {
        let payload = entry.payload()?;
        let file = parse_prop_file(&payload).ok()?;
        let whole = !is_map_bin(entry.hash);
        for slot in own_slots(self.hosts, entry.hash, used) {
            for moved in move_plans(&file, slot.spec.usz, whole) {
                if let Some((own, parts)) = self.host_objects(pool, slot, &file, &moved) {
                    debug!(
                        hash = format!("{:016x}", entry.hash),
                        moved = moved.len(),
                        kept = file.entries.len() - moved.len(),
                        parts = parts.len(),
                        "A BIN too large for its slot keeps part of its objects there and links the rest"
                    );
                    return Some(HostedBin {
                        own: Placement {
                            wad_path: slot.wad_path.clone(),
                            data_offset: slot.data_offset,
                            checksum: slot.spec.checksum,
                            chunk: own,
                        },
                        own_key: (slot.wad_path.clone(), slot.data_offset),
                        parts: parts
                            .into_iter()
                            .map(|(borrowed, chunk)| Placement {
                                wad_path: borrowed.wad_path,
                                data_offset: borrowed.data_offset,
                                checksum: borrowed.spec.checksum,
                                chunk,
                            })
                            .collect(),
                    });
                }
            }
        }
        None
    }

    fn dummy(&mut self) -> u32 {
        let index = self.next_dummy;
        self.next_dummy = self.next_dummy.wrapping_add(1);
        DUMMY_INDEX_BASE.wrapping_add(index.wrapping_mul(DUMMY_INDEX_STRIDE))
    }

    fn host_objects(
        &mut self,
        pool: &mut CandidatePool,
        slot: &HostSlot,
        file: &PropFile,
        moved: &[usize],
    ) -> Option<(Vec<u8>, Taken)> {
        let moved_set: HashSet<usize> = moved.iter().copied().collect();
        let part_bin = serialize_prop_file(&PropFile {
            version: file.version,
            links: file.links.clone(),
            entries: moved.iter().map(|&i| file.entries[i].clone()).collect(),
        })
        .ok()?;
        let keep: Vec<PropEntry> = file
            .entries
            .iter()
            .enumerate()
            .filter(|(i, _)| !moved_set.contains(i))
            .map(|(_, object)| object.clone())
            .collect();
        for parts in 1..=MAX_PARTS.min(moved.len()) {
            let pieces = split_prop(&part_bin, parts).ok()?;
            let Some((links, taken)) = self.host_pieces(pool, &pieces) else {
                continue;
            };
            let stub = serialize_prop_file(&PropFile {
                version: file.version,
                links,
                entries: keep.clone(),
            })
            .ok();
            let dummy = self.dummy();
            if let Some(own) = stub.and_then(|bytes| fit_own(slot, &bytes, dummy)) {
                return Some((own, taken));
            }
            release_all(pool, taken);
            return None;
        }
        None
    }

    fn host_pieces(
        &mut self,
        pool: &mut CandidatePool,
        pieces: &[Vec<u8>],
    ) -> Option<(Vec<String>, Taken)> {
        let mut links = Vec::with_capacity(pieces.len());
        let mut taken = Vec::with_capacity(pieces.len());
        for piece in pieces {
            let dummy = self.dummy();
            let Some((borrowed, chunk)) = host_payload(pool, Some("bin"), piece, dummy) else {
                release_all(pool, taken);
                return None;
            };
            let Some(path) = borrowed.path.clone() else {
                pool.release(borrowed);
                release_all(pool, taken);
                return None;
            };
            links.push(path);
            taken.push((borrowed, chunk));
        }
        Some((links, taken))
    }
}

fn release_all(pool: &mut CandidatePool, taken: Taken) {
    for (slot, _) in taken {
        pool.release(slot);
    }
}

fn fit_own(slot: &HostSlot, payload: &[u8], dummy: u32) -> Option<Vec<u8>> {
    let padded = pad_to_slot(payload, slot.spec.usz, dummy)?;
    align_zstd_chunk(&padded, slot.spec.csz, slot.spec.usz, slot.spec.checksum).ok()
}

fn is_map_bin(hash: u64) -> bool {
    (0..MAP_BIN_COUNT)
        .any(|n| wad_path_hash(&format!("data/maps/shipping/map{n}/map{n}.bin")) == hash)
}

fn own_slots<'h>(
    hosts: &'h HostIndex,
    hash: u64,
    used: &HashSet<(PathBuf, u64)>,
) -> Vec<&'h HostSlot> {
    let mut slots: Vec<&HostSlot> = hosts
        .values()
        .flatten()
        .filter(|slot| {
            slot.path_hash == hash
                && slot.spec.kind == CompressionType::Zstd
                && !used.contains(&(slot.wad_path.clone(), slot.data_offset))
        })
        .collect();
    slots.sort_by_key(|slot| (slot.shared, Reverse(slot.spec.csz)));
    slots
}

pub(super) fn move_plans(file: &PropFile, usz: usize, whole: bool) -> Vec<Vec<usize>> {
    let movable: Vec<usize> = (0..file.entries.len())
        .filter(|&i| !KEEP_IN_PLACE.contains(&file.entries[i].class_hash))
        .collect();
    let mut plans: Vec<Vec<usize>> = Vec::new();
    let vfx: Vec<usize> = movable
        .iter()
        .copied()
        .filter(|&i| file.entries[i].class_hash == VFX_CLASS)
        .collect();
    if !vfx.is_empty() {
        plans.push(vfx);
    }
    let total: usize = file
        .entries
        .iter()
        .map(|object| object_cost(object.body.len()))
        .sum();
    let budget = usz / 5 * 4;
    let mut by_size = movable;
    by_size.sort_by_key(|&i| Reverse(file.entries[i].body.len()));
    let mut moved = Vec::new();
    let mut size = 0usize;
    for i in by_size {
        if total.saturating_sub(size) <= budget && !moved.is_empty() {
            break;
        }
        moved.push(i);
        size += object_cost(file.entries[i].body.len());
    }
    moved.sort_unstable();
    if !moved.is_empty() && !plans.contains(&moved) {
        plans.push(moved);
    }
    let all: Vec<usize> = (0..file.entries.len()).collect();
    if whole && !all.is_empty() && !plans.contains(&all) {
        plans.push(all);
    }
    plans
}
