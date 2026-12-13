use super::*;
use crate::build::wadalign::borrow::pool::UNLOADED_DONOR_PATHS;
use dekan_wad::align::SlotSpec;
use dekan_wad::hash::wad_path_hash;
use dekan_wad::prop::{PropEntry, PropFile, parse_prop_file, serialize_prop_file};
use dekan_wad::wad::CompressionType;

const CHAMP_PATH: &str = "data/characters/ahri/skins/skin0.bin";
const CHAMP_WAD: &str = "Champions/Ahri.wad.client";

fn skin0_bytes(objects: usize, body: usize) -> Vec<u8> {
    let entries = (1..=objects as u32)
        .map(|i| PropEntry {
            class_hash: 0x2000 + i,
            key_hash: i,
            body: vec![(i & 0x7F) as u8; body],
        })
        .collect();
    serialize_prop_file(&PropFile {
        version: 3,
        links: Vec::new(),
        entries,
    })
    .expect("serialize")
}

fn spec(csz: usize, usz: usize) -> SlotSpec {
    SlotSpec {
        csz,
        usz,
        checksum: 0x1234_5678_9ABC_DEF0,
        kind: CompressionType::Zstd,
    }
}

fn hosts_with(donors: usize, champ: SlotSpec) -> HostIndex {
    let mut hosts = HostIndex::new();
    hosts.insert(
        "Global".to_string(),
        (0..donors)
            .map(|i| HostSlot {
                wad_path: PathBuf::from("Global.wad.client"),
                path_hash: wad_path_hash(UNLOADED_DONOR_PATHS[i]),
                data_offset: 0x10000 + i as u64 * 0x1000,
                spec: spec(131_072, 131_084),
                shared: false,
            })
            .collect(),
    );
    hosts.insert(
        "Champions".to_string(),
        vec![HostSlot {
            wad_path: PathBuf::from(CHAMP_WAD),
            path_hash: wad_path_hash(CHAMP_PATH),
            data_offset: 0x500,
            spec: champ,
            shared: false,
        }],
    );
    hosts
}

fn entry(payload: &[u8]) -> ModEntry {
    ModEntry {
        path: CHAMP_PATH.to_string(),
        hash: wad_path_hash(CHAMP_PATH),
        game_wad: Some(PathBuf::from(CHAMP_WAD)),
        data: zstd::bulk::compress(payload, 3).expect("zstd"),
        compression: CompressionType::Zstd,
        uncompressed_size: payload.len(),
        checksum: 0,
    }
}

#[test]
fn an_unnamed_entry_is_still_found_by_its_hash() {
    let mut unnamed = entry(&skin0_bytes(4, 100));
    unnamed.path = String::new();
    let hosts = hosts_with(1, spec(16_384, 65_536));
    let out = apply(&hosts, &[unnamed], &HashSet::new())
        .expect("apply")
        .expect("an unnamed skin0 entry is found by its hash");
    assert_eq!(out.global_slots, 1);
}

#[test]
fn only_the_champion_skin0_path_is_recognised() {
    assert!(is_skin0_path(CHAMP_PATH));
    assert!(is_skin0_path("DATA/Characters/Ahri/Skins/Skin0.bin"));
    assert!(!is_skin0_path("data/characters/ahri/skins/skin1.bin"));
    assert!(!is_skin0_path("data/ahri/skins/skin0.bin"));
}

#[test]
fn skin0_goes_whole_into_one_donor_slot_and_its_own_slot_links_it() {
    let payload = skin0_bytes(8, 2000);
    let hosts = hosts_with(3, spec(16_384, 65_536));
    let entries = [entry(&payload)];
    let out = apply(&hosts, &entries, &HashSet::new())
        .expect("apply")
        .expect("a skin0 entry");
    assert_eq!(out.global_slots, 1, "it fits one donor whole");
    assert_eq!(out.placements.len(), 2, "the donor plus the stub");

    let stub = out.placements.last().expect("stub");
    assert_eq!(stub.data_offset, 0x500, "the stub takes skin0's own slot");
    let decoded = zstd::decode_all(&stub.chunk[..]).expect("decode");
    assert_eq!(decoded.len(), 65_536, "the declared size is exact");
    let parsed = parse_prop_file(&decoded).expect("the stub is a valid PROP");
    assert_eq!(parsed.links.len(), 1, "one part, one link");
    assert!(
        UNLOADED_DONOR_PATHS.contains(&parsed.links[0].as_str()),
        "the link names the donor that took the part: {}",
        parsed.links[0]
    );
    let donor = hosts
        .values()
        .flatten()
        .find(|slot| slot.data_offset == out.placements[0].data_offset)
        .expect("the slot that took the part");
    assert_eq!(
        wad_path_hash(&parsed.links[0]),
        donor.path_hash,
        "the link names the very slot the part was written into"
    );
}

#[test]
fn a_skin0_too_big_for_one_slot_is_split_across_donors() {
    let payload = skin0_bytes(8, 40_000);
    let hosts = hosts_with(4, spec(16_384, 65_536));
    let entries = [entry(&payload)];
    let out = apply(&hosts, &entries, &HashSet::new())
        .expect("apply")
        .expect("a skin0 entry");
    assert!(out.global_slots > 1, "one donor cannot hold it");
    assert_eq!(out.placements.len(), out.global_slots + 1);
    let stub = out.placements.last().expect("stub");
    let decoded = zstd::decode_all(&stub.chunk[..]).expect("decode");
    let parsed = parse_prop_file(&decoded).expect("parse");
    assert_eq!(
        parsed.links.len(),
        out.global_slots,
        "the stub links every part, in order"
    );
    assert!(parsed.entries.iter().all(|e| e.key_hash >= 0x7F9A_0001));
}

#[test]
fn a_failed_attempt_does_not_leak_donor_slots_into_the_next() {
    let payload = skin0_bytes(8, 40_000);
    let hosts = hosts_with(2, spec(16_384, 65_536));
    let entries = [entry(&payload)];
    let error = apply(&hosts, &entries, &HashSet::new()).expect_err("two donors are not enough");
    assert!(
        error.to_string().contains("even in 4 parts"),
        "got: {error}"
    );
}

#[test]
fn a_used_donor_slot_is_never_taken_twice() {
    let payload = skin0_bytes(8, 2000);
    let hosts = hosts_with(2, spec(16_384, 65_536));
    let mut used = HashSet::new();
    used.insert((PathBuf::from("Global.wad.client"), 0x10000u64));
    let entries = [entry(&payload)];
    let out = apply(&hosts, &entries, &used)
        .expect("apply")
        .expect("a skin0 entry");
    assert_eq!(out.placements[0].data_offset, 0x11000, "the free donor");
}

#[test]
fn no_skin0_entry_means_no_placement() {
    let mut other = entry(&skin0_bytes(4, 100));
    other.path = "data/characters/ahri/skins/skin1.bin".to_string();
    other.hash = wad_path_hash(&other.path);
    let hosts = hosts_with(1, spec(16_384, 65_536));
    assert!(
        apply(&hosts, &[other], &HashSet::new())
            .expect("apply")
            .is_none()
    );
}
