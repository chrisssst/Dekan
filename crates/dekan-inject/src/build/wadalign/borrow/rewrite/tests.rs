use super::*;
use crate::build::wadalign::borrow::place::BorrowTarget;
use dekan_wad::prop::{PropEntry, PropFile, serialize_prop_file};

const HOST_PATH: &str = "data/host.tex";

fn bin_with_file_ref(reference: u64) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&0xAAAA_AAAAu32.to_le_bytes());
    body.push(18);
    body.extend_from_slice(&reference.to_le_bytes());
    let file = PropFile {
        version: 3,
        links: Vec::new(),
        entries: vec![PropEntry {
            class_hash: 0x1234_5678,
            key_hash: 0x90ab_cdef,
            body,
        }],
    };
    serialize_prop_file(&file).expect("serialize")
}

fn entry(hash: u64, payload: &[u8]) -> ModEntry {
    ModEntry {
        path: String::new(),
        hash,
        game_wad: None,
        data: zstd::bulk::compress(payload, 3).expect("zstd"),
        compression: CompressionType::Zstd,
        uncompressed_size: payload.len(),
        checksum: 0,
    }
}

fn redirects_for(hash: u64) -> Redirects {
    let mut redirects = Redirects::new();
    redirects.insert(
        hash,
        BorrowTarget {
            path_hash: wad_path_hash(HOST_PATH),
            path: Some(HOST_PATH.to_string()),
        },
    );
    redirects
}

#[test]
fn a_mod_bin_naming_the_moved_file_is_repointed_and_recorded() {
    let moved = 0x1111_1111_1111_1111u64;
    let bin = entry(0xB1, &bin_with_file_ref(moved));
    let outcome = repoint_mod_bins(&[bin], &redirects_for(moved), &HashMap::new());
    assert_eq!(outcome.covered_by.get(&moved), Some(&vec![0xB1u64]));
    let rewritten = outcome.entries.get(&0xB1).expect("rewritten bin");
    let payload = rewritten.payload().expect("payload");
    let (files, _strings) = prop_file_references(&payload).expect("refs");
    assert_eq!(files, vec![wad_path_hash(HOST_PATH)]);
}

#[test]
fn a_bin_that_names_nothing_moved_is_left_alone() {
    let bin = entry(0xB2, &bin_with_file_ref(0x2222));
    let outcome = repoint_mod_bins(&[bin], &redirects_for(0x1111), &HashMap::new());
    assert!(outcome.entries.is_empty());
    assert!(outcome.covered_by.is_empty());
}

#[test]
fn a_string_reference_follows_a_donor_of_any_length_and_needs_its_path() {
    let text = "data/mine.tex";
    let mut body = Vec::new();
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&0xBBBB_BBBBu32.to_le_bytes());
    body.push(16);
    body.extend_from_slice(&(text.len() as u16).to_le_bytes());
    body.extend_from_slice(text.as_bytes());
    let file = PropFile {
        version: 3,
        links: Vec::new(),
        entries: vec![PropEntry {
            class_hash: 1,
            key_hash: 2,
            body,
        }],
    };
    let payload = serialize_prop_file(&file).expect("serialize");
    let moved = wad_path_hash(text);
    let mut redirects = Redirects::new();
    redirects.insert(
        moved,
        BorrowTarget {
            path_hash: 0xFEED,
            path: Some("data/a_much_longer_host_path.tex".to_string()),
        },
    );
    let mut paths = HashMap::new();
    paths.insert(moved, text.to_string());
    let outcome = repoint_mod_bins(&[entry(0xB3, &payload)], &redirects, &paths);
    assert!(!outcome.unreachable.contains(&moved));
    assert_eq!(outcome.covered_by.get(&moved), Some(&vec![0xB3]));
    let rewritten = outcome.entries[&0xB3].payload().expect("decodes");
    assert!(
        rewritten
            .windows(b"data/a_much_longer_host_path.tex".len())
            .any(|w| w == b"data/a_much_longer_host_path.tex")
    );

    redirects.insert(
        moved,
        BorrowTarget {
            path_hash: 0xFEED,
            path: None,
        },
    );
    let nameless = repoint_mod_bins(&[entry(0xB3, &payload)], &redirects, &paths);
    assert!(nameless.unreachable.contains(&moved));
    assert!(!nameless.covered_by.contains_key(&moved));
}

fn donor_host(bin_hash: u64) -> crate::build::wadalign::host_index::HostIndex {
    use super::super::pool::UNLOADED_DONOR_PATHS;
    use crate::build::wadalign::host_index::{HostIndex, HostSlot};
    use dekan_wad::align::SlotSpec;
    use dekan_wad::wad::CompressionType;

    let spec = |csz, usz| SlotSpec {
        csz,
        usz,
        checksum: 0x5151_5151_5151_5151,
        kind: CompressionType::Zstd,
    };
    let mut hosts = HostIndex::new();
    hosts.insert(
        "Global".to_string(),
        vec![HostSlot {
            wad_path: std::path::PathBuf::from("Global.wad.client"),
            path_hash: wad_path_hash(UNLOADED_DONOR_PATHS[0]),
            data_offset: 0x2000,
            spec: spec(32768, 262_144),
            shared: false,
        }],
    );
    hosts.insert(
        "Champions".to_string(),
        vec![HostSlot {
            wad_path: std::path::PathBuf::from("Champions/Ahri.wad.client"),
            path_hash: bin_hash,
            data_offset: 0x4000,
            spec: spec(16384, 65536),
            shared: false,
        }],
    );
    hosts
}

#[test]
fn an_oversized_file_takes_a_borrowed_slot_and_its_bin_is_rewritten() {
    use super::super::pool::UNLOADED_DONOR_PATHS;

    let moved = wad_path_hash("ASSETS/Characters/Ahri/Skins/Skin01/mine.tex");
    let bin_hash = wad_path_hash("ASSETS/Characters/Ahri/Skins/Skin01/skin01.bin");
    let wad = std::path::PathBuf::from("Champions/Ahri.wad.client");

    let mut big = entry(moved, &[0x3Cu8; 120_000]);
    big.path = "ASSETS/Characters/Ahri/Skins/Skin01/mine.tex".to_string();
    big.game_wad = Some(wad.clone());
    let mut bin = entry(bin_hash, &bin_with_file_ref(moved));
    bin.path = "ASSETS/Characters/Ahri/Skins/Skin01/skin01.bin".to_string();
    bin.game_wad = Some(wad);

    let hosts = donor_host(bin_hash);
    let mut entries = vec![big, bin];
    let first = crate::build::wadalign::plan::compute(&hosts, &entries).expect("plan");
    assert_eq!(first.overflow.len(), 1, "only the oversized file overflows");

    let pass = run(&hosts, &mut entries, first).expect("borrow pass");
    assert_eq!(pass.borrowed.len(), 1, "the file takes a borrowed slot");
    assert_eq!(pass.dropped, 0, "its BIN is placed, so it stays");
    assert_eq!(pass.rewritten, 1, "the referencing BIN was repointed");
    assert_eq!(
        pass.redirects.get(&moved).map(|t| t.path_hash),
        Some(wad_path_hash(UNLOADED_DONOR_PATHS[0]))
    );
    assert_eq!(
        pass.plan.placements.len(),
        1,
        "the rewritten BIN keeps its own slot"
    );
    let borrowed = &pass.borrowed[0];
    assert_eq!(borrowed.data_offset, 0x2000);
    let decoded = zstd::decode_all(&borrowed.chunk[..]).expect("decode");
    assert_eq!(decoded.len(), 262_144, "the slot's declared size is exact");
}

#[test]
fn a_redirect_the_skin0_stub_will_point_at_survives_its_own_overflow() {
    use super::super::pool::UNLOADED_DONOR_PATHS;
    let moved = wad_path_hash("ASSETS/Characters/Ahri/Skins/Skin0/mine.tex");
    let skin0 = wad_path_hash("data/characters/ahri/skins/skin0.bin");
    let wad = std::path::PathBuf::from("Champions/Ahri.wad.client");
    let mut big = entry(moved, &[0x3Cu8; 120_000]);
    big.path = "ASSETS/Characters/Ahri/Skins/Skin0/mine.tex".to_string();
    big.game_wad = Some(wad.clone());
    let mut bin = entry(skin0, &bin_with_file_ref(moved));
    bin.game_wad = Some(wad);
    let mut hosts = donor_host(skin0);
    hosts.remove("Champions");
    let mut entries = vec![big, bin];
    let first = crate::build::wadalign::plan::compute(&hosts, &entries).expect("plan");
    let pass = run(&hosts, &mut entries, first).expect("borrow pass");
    assert_eq!(
        pass.dropped, 0,
        "skin0::apply always places the stub, so its borrowed assets are reachable"
    );
    assert_eq!(pass.borrowed.len(), 1, "the asset keeps its borrowed slot");
    assert_eq!(
        pass.redirects.get(&moved).map(|t| t.path_hash),
        Some(wad_path_hash(UNLOADED_DONOR_PATHS[0]))
    );
}

#[test]
fn a_redirect_whose_bin_cannot_be_placed_is_dropped_whole() {
    let moved = wad_path_hash("ASSETS/Characters/Ahri/Skins/Skin01/mine.tex");
    let bin_hash = wad_path_hash("ASSETS/Characters/Ahri/Skins/Skin01/skin01.bin");
    let wad = std::path::PathBuf::from("Champions/Ahri.wad.client");

    let mut big = entry(moved, &[0x3Cu8; 120_000]);
    big.path = "ASSETS/Characters/Ahri/Skins/Skin01/mine.tex".to_string();
    big.game_wad = Some(wad.clone());
    let mut bin = entry(bin_hash, &bin_with_file_ref(moved));
    bin.path = "ASSETS/Characters/Ahri/Skins/Skin01/skin01.bin".to_string();
    bin.game_wad = Some(wad);

    let mut hosts = donor_host(bin_hash);
    hosts.remove("Champions");
    let mut entries = vec![big, bin];
    let first = crate::build::wadalign::plan::compute(&hosts, &entries).expect("plan");

    let pass = run(&hosts, &mut entries, first).expect("borrow pass");
    assert_eq!(pass.dropped, 1, "no placed BIN points at the borrowed slot");
    assert!(
        pass.borrowed.is_empty(),
        "a half applied patch is never emitted"
    );
    assert!(pass.redirects.is_empty());
}

#[test]
fn a_non_bin_entry_is_never_rewritten() {
    let outcome = repoint_mod_bins(
        &[entry(0xB4, &[9u8; 64])],
        &redirects_for(0x1),
        &HashMap::new(),
    );
    assert!(outcome.entries.is_empty());
}

fn noisy_object(class_hash: u32, key_hash: u32, len: usize, seed: u32) -> PropEntry {
    let mut state = seed;
    let text: Vec<u8> = (0..len)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            b'a' + (state >> 24) as u8 % 26
        })
        .collect();
    let mut body = Vec::new();
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&0xDDDD_DDDDu32.to_le_bytes());
    body.push(16);
    body.extend_from_slice(&(text.len() as u16).to_le_bytes());
    body.extend_from_slice(&text);
    PropEntry {
        class_hash,
        key_hash,
        body,
    }
}

#[test]
fn a_bin_too_large_for_its_slot_links_its_particles_from_a_borrowed_slot() {
    use super::super::pool::{CandidatePool, UNLOADED_DONOR_PATHS, unloaded_donors};
    use super::hosted::{BinHoster, VFX_CLASS};
    use dekan_wad::prop::parse_prop_file;

    let bin_hash = wad_path_hash("ASSETS/Characters/Ahri/Skins/Skin01/skin01.bin");
    let mut hosts = donor_host(bin_hash);
    for slot in hosts.get_mut("Champions").expect("own wad") {
        slot.spec.usz = 4096;
        slot.spec.csz = 4096;
    }
    let file = PropFile {
        version: 3,
        links: vec!["DATA/Characters/Ahri/Ahri.bin".to_string()],
        entries: vec![
            noisy_object(VFX_CLASS, 0x0000_0A01, 6000, 7),
            noisy_object(0x1234_5678, 0x0000_0B02, 120, 9),
        ],
    };
    let payload = serialize_prop_file(&file).expect("serialize");
    let mut bin = entry(bin_hash, &payload);
    bin.path = "ASSETS/Characters/Ahri/Skins/Skin01/skin01.bin".to_string();
    bin.game_wad = Some(std::path::PathBuf::from("Champions/Ahri.wad.client"));

    let first =
        crate::build::wadalign::plan::compute(&hosts, std::slice::from_ref(&bin)).expect("plan");
    assert_eq!(
        first.overflow,
        vec![0],
        "the whole BIN does not fit its slot"
    );

    let mut pool = CandidatePool::from_index(&hosts, &HashMap::new(), &unloaded_donors());
    let hosted = BinHoster::new(&hosts)
        .host(&mut pool, &bin, &first.used)
        .expect("the particles move out and the rest fits");
    assert_eq!(hosted.parts.len(), 1);
    assert_eq!(
        hosted.own.wad_path,
        std::path::PathBuf::from("Champions/Ahri.wad.client")
    );

    let stub = zstd::stream::decode_all(hosted.own.chunk.as_slice()).expect("own chunk");
    assert_eq!(stub.len(), 4096, "the stub fills its slot exactly");
    let stub = parse_prop_file(&stub).expect("stub parses");
    assert_eq!(stub.links.len(), 1);
    assert!(stub.links[0].eq_ignore_ascii_case(UNLOADED_DONOR_PATHS[0]));
    assert!(stub.entries.iter().any(|o| o.key_hash == 0x0000_0B02));
    assert!(stub.entries.iter().all(|o| o.key_hash != 0x0000_0A01));

    let part = zstd::stream::decode_all(hosted.parts[0].chunk.as_slice()).expect("part chunk");
    let part = parse_prop_file(&part).expect("part parses");
    assert_eq!(
        part.links, file.links,
        "the first part carries the BIN's own links"
    );
    assert!(part.entries.iter().any(|o| o.key_hash == 0x0000_0A01));
}
