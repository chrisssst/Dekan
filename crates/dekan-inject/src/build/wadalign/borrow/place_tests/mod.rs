use super::super::place::*;
use crate::build::wadalign::host_index::HostSlot;
use dekan_wad::align::SlotSpec;
use dekan_wad::hash::wad_path_hash;
use dekan_wad::prop::repoint_file_refs;
use dekan_wad::wad::CompressionType;
use std::path::PathBuf;

fn pool_with(csz: usize, usz: usize, path: &str) -> CandidatePool {
    let mut hosts = crate::build::wadalign::host_index::HostIndex::new();
    hosts.insert(
        "Global".to_string(),
        vec![HostSlot {
            wad_path: PathBuf::from("Global.wad.client"),
            path_hash: 0x55,
            data_offset: 0x1000,
            spec: SlotSpec {
                csz,
                usz,
                checksum: 0,
                kind: CompressionType::Zstd,
            },
            shared: false,
        }],
    );
    let mut paths = HashMap::new();
    paths.insert(0x55u64, path.to_string());
    CandidatePool::from_index(
        &hosts,
        &paths,
        &HashMap::from([(0x55u64, path.to_string())]),
    )
}

fn entry(path: &str, hash: u64, payload: &[u8], wad: Option<&str>) -> ModEntry {
    ModEntry {
        path: path.to_string(),
        hash,
        game_wad: wad.map(PathBuf::from),
        data: zstd::bulk::compress(payload, 3).expect("zstd"),
        compression: CompressionType::Zstd,
        uncompressed_size: payload.len(),
        checksum: 0,
    }
}

#[test]
fn an_entry_no_bin_names_is_still_offered_a_slot() {
    let mut pool = pool_with(4096, 65536, "ASSETS/UX/TFT/donor.tex");
    let unnamed = entry(
        "",
        0xDEAD,
        &[0x11u8; 2048],
        Some("Champions/Ahri.wad.client"),
    );
    let outcome = host_overflow(&mut pool, &[&unnamed]);
    assert!(
        outcome.skipped.is_empty(),
        "a hash-only entry is redirectable through a FILE reference"
    );
    assert_eq!(outcome.placements.len(), 1, "it takes a borrowed slot");
    assert!(outcome.redirects.contains_key(&0xDEADu64));
}

#[test]
fn host_overflow_places_and_records_redirect() {
    let mut pool = pool_with(16384, 262144, "data/host.tex");
    let entries = [entry(
        "data/new.tex",
        0xABCD,
        &[3u8; 2048],
        Some("Champions/Ahri.wad.client"),
    )];
    let outcome = host_overflow(&mut pool, &entries.iter().collect::<Vec<_>>());
    assert_eq!(outcome.placements.len(), 1);
    assert_eq!(
        outcome.redirects.get(&0xABCD),
        Some(&BorrowTarget {
            path_hash: 0x55,
            path: Some("data/host.tex".to_string()),
        })
    );
    assert!(outcome.skipped.is_empty());
}

#[test]
fn a_borrowed_chunk_decompresses_to_the_slot_size_and_starts_with_the_payload() {
    let mut pool = pool_with(16384, 262144, "data/host.tex");
    let payload = vec![0x41u8; 2048];
    let entries = [entry(
        "data/new.dds",
        0x1,
        &payload,
        Some("Champions/Ahri.wad.client"),
    )];
    let outcome = host_overflow(&mut pool, &entries.iter().collect::<Vec<_>>());
    let chunk = &outcome.placements[0].1.chunk;
    let decoded = zstd::decode_all(&chunk[..]).expect("decode");
    assert_eq!(decoded.len(), 262144, "the slot's own uncompressed size");
    assert_eq!(&decoded[..payload.len()], &payload[..]);
}

#[test]
fn host_overflow_skips_when_no_slot_fits() {
    let mut pool = pool_with(64, 128, "data/host.tex");
    let entries = [entry(
        "data/new.tex",
        0xABCD,
        &[3u8; 1_000_000],
        Some("Champions/Ahri.wad.client"),
    )];
    let outcome = host_overflow(&mut pool, &entries.iter().collect::<Vec<_>>());
    assert!(outcome.placements.is_empty());
    assert_eq!(outcome.skipped, vec!["data/new.tex".to_string()]);
}

#[test]
fn a_bin_is_never_path_redirected() {
    let mut pool = pool_with(16384, 262144, "data/host.tex");
    let mut payload = b"PROP".to_vec();
    payload.extend_from_slice(&[0u8; 512]);
    let entries = [entry(
        "data/new.bin",
        0x2,
        &payload,
        Some("Champions/Ahri.wad.client"),
    )];
    let outcome = host_overflow(&mut pool, &entries.iter().collect::<Vec<_>>());
    assert!(outcome.placements.is_empty());
    assert!(outcome.redirects.is_empty());
    assert_eq!(outcome.skipped, vec!["data/new.bin".to_string()]);
}

#[test]
fn an_interface_wad_never_borrows() {
    let mut pool = pool_with(16384, 262144, "data/host.tex");
    let entries = [entry(
        "data/cursor.dds",
        0x3,
        &[7u8; 2048],
        Some("UI.wad.client"),
    )];
    let outcome = host_overflow(&mut pool, &entries.iter().collect::<Vec<_>>());
    assert!(outcome.placements.is_empty());
    assert_eq!(outcome.skipped, vec!["data/cursor.dds".to_string()]);
}

#[test]
fn links_borrowed_files_only_refuses_the_interface() {
    assert!(!links_borrowed_files(Path::new("UI.wad.client")));
    assert!(!links_borrowed_files(Path::new("ui.fr_FR.wad.client")));
    assert!(links_borrowed_files(Path::new(
        "Champions/Aatrox.wad.client"
    )));
    assert!(links_borrowed_files(Path::new("Map11.wad.client")));
}

fn target(path: &str) -> BorrowTarget {
    BorrowTarget {
        path_hash: wad_path_hash(path),
        path: Some(path.to_string()),
    }
}

#[test]
fn file_remap_points_at_the_donor_slot_hash() {
    let mut redirects = Redirects::new();
    redirects.insert(0x11u64, target("data/host.tex"));
    let remap = file_remap(&redirects);
    assert_eq!(remap.get(&0x11), Some(&wad_path_hash("data/host.tex")));
}

#[test]
fn file_remap_works_for_a_donor_whose_path_text_is_unknown() {
    let mut redirects = Redirects::new();
    redirects.insert(
        0x11u64,
        BorrowTarget {
            path_hash: 0xDEAD,
            path: None,
        },
    );
    assert_eq!(file_remap(&redirects).get(&0x11), Some(&0xDEADu64));
}

#[test]
fn string_remap_takes_a_donor_path_of_any_length_keyed_in_lower_case() {
    let mut redirects = Redirects::new();
    redirects.insert(0x11u64, target("data/host.tex"));
    redirects.insert(0x22u64, target("data/much_longer_host.tex"));
    let mut original = HashMap::new();
    original.insert(0x11u64, "data/mine.tex".to_string());
    original.insert(0x22u64, "DATA/Mine2.tex".to_string());
    let remap = string_remap(&redirects, &original);
    assert_eq!(remap.len(), 2);
    assert_eq!(
        remap.get(b"data/mine.tex".as_slice()),
        Some(&b"data/host.tex".to_vec())
    );
    assert_eq!(
        remap.get(b"data/mine2.tex".as_slice()),
        Some(&b"data/much_longer_host.tex".to_vec())
    );
}

#[test]
fn repoint_applies_borrow_file_redirect_in_place() {
    let original = 0x1111_1111_1111_1111u64;
    let mut body = Vec::new();
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&0xAAAA_AAAAu32.to_le_bytes());
    body.push(18);
    body.extend_from_slice(&original.to_le_bytes());

    let mut redirects = Redirects::new();
    redirects.insert(original, target("data/host.tex"));
    let remap = file_remap(&redirects);
    let strings = BTreeMap::new();

    let rewritten = repoint_file_refs(&body, &remap, &strings)
        .expect("repoint")
        .expect("same length");
    let target_hash = wad_path_hash("data/host.tex");
    assert_eq!(
        &rewritten[rewritten.len() - 8..],
        &target_hash.to_le_bytes()
    );
}
