use super::super::place::{
    BorrowOutcome, Redirects, host_overflow, links_borrowed_files, warn_unplaced,
};
use super::super::pool::{CandidatePool, unloaded_donors};
use super::hosted::BinHoster;
use super::repoint_mod_bins;
use crate::build::wadalign::host_index::HostIndex;
use crate::build::wadalign::plan::{self, ModEntry, PlanOutcome};
use crate::error::InjectError;
use std::collections::HashSet;
use std::path::PathBuf;
use tracing::warn;

#[derive(Debug, Default)]
pub struct BorrowPass {
    pub plan: PlanOutcome,
    pub borrowed: Vec<plan::Placement>,
    pub redirects: Redirects,
    pub dropped: usize,
    pub rewritten: usize,
}

fn known_paths(entries: &[ModEntry]) -> std::collections::HashMap<u64, String> {
    entries
        .iter()
        .filter(|entry| !entry.path.is_empty())
        .map(|entry| (entry.hash, entry.path.clone()))
        .collect()
}

fn pool_for(
    hosts: &HostIndex,
    paths: &std::collections::HashMap<u64, String>,
    replaced: &HashSet<u64>,
    used: &HashSet<(PathBuf, u64)>,
) -> CandidatePool {
    let mut pool = CandidatePool::from_index(hosts, paths, &unloaded_donors());
    pool.exclude_hashes(replaced);
    pool.exclude_slots(used);
    pool
}

fn host(pool: &mut CandidatePool, entries: &[ModEntry], overflow: &[usize]) -> BorrowOutcome {
    let picked: Vec<&ModEntry> = overflow.iter().filter_map(|i| entries.get(*i)).collect();
    host_overflow(pool, &picked)
}

pub fn run(
    hosts: &HostIndex,
    entries: &mut [ModEntry],
    first: PlanOutcome,
) -> Result<BorrowPass, InjectError> {
    if first.overflow.is_empty() {
        return Ok(BorrowPass {
            plan: first,
            ..BorrowPass::default()
        });
    }
    let replaced: HashSet<u64> = entries.iter().map(|e| e.hash).collect();
    let paths = known_paths(entries);

    let mut pool = pool_for(hosts, &paths, &replaced, &first.used);
    let probe = host(&mut pool, entries, &first.overflow);
    if probe.redirects.is_empty() {
        warn_unplaced(&probe.skipped);
        return Ok(BorrowPass {
            plan: first,
            ..BorrowPass::default()
        });
    }

    let rewrite = repoint_mod_bins(entries, &probe.redirects, &paths);
    for entry in entries.iter_mut() {
        if let Some(new) = rewrite.entries.get(&entry.hash) {
            *entry = ModEntry {
                path: new.path.clone(),
                hash: new.hash,
                game_wad: new.game_wad.clone(),
                data: new.data.clone(),
                compression: new.compression,
                uncompressed_size: new.uncompressed_size,
                checksum: new.checksum,
            };
        }
    }

    let mut second = plan::compute(hosts, entries)?;
    let unplaced_bins: HashSet<u64> = second
        .overflow
        .iter()
        .filter_map(|i| entries.get(*i))
        .filter(|entry| super::super::super::skin0::skin0_path_of(entry).is_none())
        .map(|entry| entry.hash)
        .collect();
    let mut pool = pool_for(hosts, &paths, &replaced, &second.used);
    let mut hosted = host(&mut pool, entries, &second.overflow);
    warn_unplaced(&hosted.skipped);

    let mut hoster = BinHoster::new(hosts);
    let mut bin_parts = Vec::new();
    let mut placed_bins = HashSet::new();
    for &index in &second.overflow {
        let Some(entry) = entries.get(index) else {
            continue;
        };
        let is_bin = rewrite.entries.contains_key(&entry.hash)
            || entry.path.to_ascii_lowercase().ends_with(".bin");
        let linkable = entry.game_wad.as_deref().is_some_and(links_borrowed_files);
        if !is_bin || !linkable || !unplaced_bins.contains(&entry.hash) {
            continue;
        }
        if let Some(bin) = hoster.host(&mut pool, entry, &second.used) {
            second.used.insert(bin.own_key);
            second.placements.push(bin.own);
            bin_parts.extend(bin.parts);
            placed_bins.insert(entry.hash);
        }
    }
    second.overflow.retain(|i| {
        entries
            .get(*i)
            .is_none_or(|e| !placed_bins.contains(&e.hash))
    });
    let unplaced_bins: HashSet<u64> = unplaced_bins.difference(&placed_bins).copied().collect();

    let mut dropped = Vec::new();
    for hash in hosted.redirects.keys().copied().collect::<Vec<_>>() {
        let same_donor = hosted.redirects.get(&hash) == probe.redirects.get(&hash);
        let reachable = same_donor
            && !rewrite.unreachable.contains(&hash)
            && rewrite
                .covered_by
                .get(&hash)
                .is_some_and(|bins| bins.iter().any(|bin| !unplaced_bins.contains(bin)));
        if !reachable {
            dropped.push(hash);
        }
    }
    dropped.sort_unstable();
    let dropped_hashes: HashSet<u64> = dropped.iter().copied().collect();
    let mut keep: Vec<plan::Placement> = hosted
        .placements
        .into_iter()
        .filter(|(hash, _)| !dropped_hashes.contains(hash))
        .map(|(_, placement)| placement)
        .collect();
    keep.extend(bin_parts);
    for hash in &dropped {
        hosted.redirects.remove(hash);
    }
    if let Some(first_dropped) = dropped.first() {
        warn!(
            redirects = dropped.len(),
            first = format!("{first_dropped:016x}"),
            "Borrowed slots dropped: no placed BIN points at them, so the patch would be half applied"
        );
    }

    Ok(BorrowPass {
        plan: second,
        borrowed: keep,
        redirects: hosted.redirects,
        dropped: dropped.len(),
        rewritten: rewrite.entries.len(),
    })
}
