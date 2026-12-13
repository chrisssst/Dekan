use super::{
    AlignError, Construction, align_raw_chunk, align_zstd_chunk, align_zstd_compressed,
    choose_construction, solve_xxh3_64_at_block, solve_xxh3_64_suffix,
};
use xxhash_rust::xxh3::xxh3_64;

const TARGET: u64 = 0x0123_4567_89AB_CDEF;

fn deterministic(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.push((state >> 33) as u8);
    }
    out
}

fn check_suffix(total_len: usize, prefix_len: usize, expect: Construction) {
    assert_eq!(
        choose_construction(prefix_len, total_len),
        Some(expect),
        "construction for total={total_len} prefix={prefix_len}"
    );
    let prefix = deterministic(prefix_len, total_len as u64);
    let filler = vec![0u8; total_len - prefix_len];
    let aligned = solve_xxh3_64_suffix(&prefix, total_len, TARGET, &filler)
        .expect("suffix solve must succeed");
    assert_eq!(aligned.len(), total_len);
    assert_eq!(xxh3_64(&aligned), TARGET, "hash mismatch for {expect:?}");
    assert_eq!(
        &aligned[..prefix_len],
        &prefix[..],
        "prefix must be preserved"
    );
}

#[test]
fn tail_construction_hits_target() {
    check_suffix(5000, 200, Construction::Tail);
}

#[test]
fn block_construction_hits_target() {
    check_suffix(4100, 100, Construction::Block);
}

#[test]
fn last32_construction_hits_target() {
    check_suffix(5024, 4992, Construction::Last32);
}

#[test]
fn many_lengths_hit_target_when_a_window_fits() {
    let mut solved = 0;
    for total_len in (260..9000).step_by(37) {
        let prefix_len = 128;
        let Some(_mode) = choose_construction(prefix_len, total_len) else {
            continue;
        };
        let prefix = deterministic(prefix_len, total_len as u64);
        let filler = vec![0u8; total_len - prefix_len];
        let aligned = solve_xxh3_64_suffix(&prefix, total_len, TARGET, &filler)
            .expect("solve must succeed when a window fits");
        assert_eq!(
            xxh3_64(&aligned),
            TARGET,
            "hash mismatch at total={total_len}"
        );
        assert_eq!(&aligned[..prefix_len], &prefix[..]);
        solved += 1;
    }
    assert!(solved > 100, "expected many solvable lengths, got {solved}");
}

#[test]
fn at_block_solves_interior_block_without_touching_the_rest() {
    let total_len = 5000usize;
    let buf = deterministic(total_len, 0xDEAD_BEEF);
    let solve_block = 1usize;
    let base = solve_block * 1024;
    let aligned = solve_xxh3_64_at_block(&buf, TARGET, solve_block).expect("at-block solve");
    assert_eq!(aligned.len(), total_len);
    assert_eq!(xxh3_64(&aligned), TARGET);
    assert_eq!(
        &aligned[..base],
        &buf[..base],
        "bytes before the block stay"
    );
    assert_eq!(
        &aligned[base + 128..],
        &buf[base + 128..],
        "bytes after the solved window stay"
    );
}

#[test]
fn zstd_chunk_keeps_size_hash_and_decodes_to_payload() {
    let payload = deterministic(4000, 0x5151);
    let csz = 8192usize;
    let aligned = align_zstd_chunk(&payload, csz, csz, TARGET).expect("align zstd chunk");
    assert_eq!(aligned.len(), csz, "chunk must fill the slot exactly");
    assert_eq!(
        xxh3_64(&aligned),
        TARGET,
        "chunk must keep the slot checksum"
    );
    assert_eq!(
        zstd::decode_all(&aligned[..]).expect("decode"),
        payload,
        "chunk must decompress to the payload"
    );
}

#[test]
fn zstd_chunk_climbs_levels_for_a_tight_slot() {
    let payload = deterministic(6000, 0x9393);
    let csz = 8192usize;
    let aligned = align_zstd_chunk(&payload, csz, csz, TARGET).expect("tight slot still fits");
    assert_eq!(aligned.len(), csz);
    assert_eq!(xxh3_64(&aligned), TARGET);
    assert_eq!(zstd::decode_all(&aligned[..]).expect("decode"), payload);
}

#[test]
fn zstd_chunk_rejects_a_payload_that_cannot_fit() {
    let csz = 8192usize;
    let payload = deterministic(csz, 0x1234);
    assert!(matches!(
        align_zstd_chunk(&payload, csz, csz, TARGET),
        Err(AlignError::PayloadTooLarge { .. })
    ));
}

#[test]
fn zstd_chunk_rejects_payload_larger_than_the_uncompressed_slot() {
    let payload = deterministic(100, 1);
    assert!(matches!(
        align_zstd_chunk(&payload, 8192, 50, TARGET),
        Err(AlignError::UncompressedTooLarge { .. })
    ));
}

#[test]
fn raw_chunk_keeps_size_hash_and_prefix() {
    let data = deterministic(2000, 0x7777);
    let csz = 8192usize;
    let aligned = align_raw_chunk(&data, csz, TARGET).expect("align raw chunk");
    assert_eq!(aligned.len(), csz);
    assert_eq!(xxh3_64(&aligned), TARGET);
    assert_eq!(
        &aligned[..data.len()],
        &data[..],
        "raw data must stay at the front"
    );
}

#[test]
fn raw_chunk_rejects_data_without_headroom() {
    let data = deterministic(8100, 2);
    assert!(matches!(
        align_raw_chunk(&data, 8192, TARGET),
        Err(AlignError::RawTooLarge { .. })
    ));
}

#[test]
fn zstd_compressed_hosts_a_smaller_chunk_without_recompressing() {
    let compressed = zstd::bulk::compress(&deterministic(4000, 0x6161), 3).expect("zstd");
    let csz = 8192usize;
    assert!(compressed.len() + super::SKIPPABLE_HEADER < csz);
    let aligned = align_zstd_compressed(&compressed, csz, TARGET).expect("align compressed chunk");
    assert_eq!(aligned.len(), csz, "chunk must fill the slot exactly");
    assert_eq!(
        xxh3_64(&aligned),
        TARGET,
        "chunk must keep the slot checksum"
    );
    assert_eq!(
        &aligned[..compressed.len()],
        &compressed[..],
        "the original compressed bytes stay at the front, untouched"
    );
}

#[test]
fn zstd_compressed_rejects_a_chunk_that_cannot_fit() {
    let csz = 8192usize;
    let compressed = deterministic(csz, 0x1234);
    assert!(matches!(
        align_zstd_compressed(&compressed, csz, TARGET),
        Err(AlignError::PayloadTooLarge { .. })
    ));
}

fn build_wad(entries: &[(u64, u8, Vec<u8>, u64)]) -> Vec<u8> {
    use crate::WadWriter;
    use crate::WriterEntry;
    use crate::hash::content_checksum;
    use crate::writer::Payload;
    use std::sync::Arc;

    let mut writer = WadWriter::default();
    for (hash, kind, stored, usz) in entries {
        writer.insert(
            *hash,
            WriterEntry {
                kind: *kind,
                subchunk_count: 0,
                first_subchunk: 0,
                uncompressed_size: *usz,
                checksum: content_checksum(stored),
                payload: Payload::Memory(Arc::from(stored.clone())),
            },
        );
    }
    writer.to_bytes().expect("serialize test WAD")
}

fn open_temp_wad(bytes: &[u8]) -> crate::WadFile {
    let name = format!(
        "dekan-align-{}-{}.wad.client",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, bytes).expect("write temp WAD");
    let wad = crate::WadFile::open(&path).expect("open temp WAD");
    let _ = std::fs::remove_file(&path); // ignore-ok: test temp cleanup, failure is harmless
    wad
}

#[test]
fn slots_from_wad_maps_zstd_and_raw_and_filters_tiny() {
    let frame = zstd::bulk::compress(&deterministic(5000, 11), 3).expect("zstd");
    let zstd_csz = frame.len();
    let raw = deterministic(1500, 22);
    let tiny = zstd::bulk::compress(&deterministic(50, 33), 3).expect("zstd");

    let bytes = build_wad(&[
        (0x1111, 3, frame.clone(), 5000),
        (0x2222, 0, raw.clone(), raw.len() as u64),
        (0x3333, 3, tiny, 50),
    ]);
    let wad = open_temp_wad(&bytes);
    let slots = super::slots_from_wad(&wad);

    assert_eq!(slots.len(), 2, "tiny entry (< 241 B) must be filtered");
    let zstd_slot = slots
        .iter()
        .find(|s| s.path_hash == 0x1111)
        .expect("zstd slot");
    assert_eq!(zstd_slot.spec.csz, zstd_csz);
    assert_eq!(zstd_slot.spec.usz, 5000);
    assert_eq!(zstd_slot.spec.checksum, xxh3_64(&frame));
    assert!(!zstd_slot.shared);
    assert!(slots.iter().any(|s| s.path_hash == 0x2222));
}

#[test]
fn aligning_into_a_real_slot_keeps_its_checksum_and_hosts_a_new_mod() {
    let original = zstd::bulk::compress(&deterministic(5000, 44), 3).expect("zstd");
    let bytes = build_wad(&[(0xABCD, 3, original.clone(), 5000)]);
    let wad = open_temp_wad(&bytes);
    let slot = super::slots_from_wad(&wad)
        .into_iter()
        .find(|s| s.path_hash == 0xABCD)
        .expect("slot");

    let new_mod = deterministic(1000, 55);
    assert!(slot.spec.can_host_zstd(new_mod.len()));
    let aligned = align_zstd_chunk(&new_mod, slot.spec.csz, slot.spec.usz, slot.spec.checksum)
        .expect("align");
    assert_eq!(aligned.len(), slot.spec.csz, "chunk must fill the slot");
    assert_eq!(
        xxh3_64(&aligned),
        xxh3_64(&original),
        "slot checksum preserved"
    );
    assert_eq!(zstd::decode_all(&aligned[..]).expect("decode"), new_mod);
}

#[test]
fn too_short_is_rejected() {
    let prefix = vec![0u8; 10];
    let filler = vec![0u8; 230];
    assert!(solve_xxh3_64_suffix(&prefix, 240, TARGET, &filler).is_err());
}

#[test]
fn filler_length_mismatch_is_rejected() {
    let prefix = vec![0u8; 100];
    let filler = vec![0u8; 100];
    assert!(solve_xxh3_64_suffix(&prefix, 5000, TARGET, &filler).is_err());
}
