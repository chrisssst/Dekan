use super::*;
use crate::align::align_zstd_chunk;
use xxhash_rust::xxh3::xxh3_64;

fn payload() -> Vec<u8> {
    (0..40_000u32).map(|i| (i % 211) as u8).collect()
}

#[test]
fn a_plain_zstd_frame_ends_at_its_own_length() {
    let frame = zstd::bulk::compress(&payload(), 3).expect("compress");
    assert_eq!(zstd_frame_end(&frame), Some(frame.len()));
    assert!(
        !holds_patch(&frame),
        "a game chunk is one frame and nothing after it"
    );
}

#[test]
fn an_aligned_chunk_is_recognised_as_a_dekan_patch() {
    let data = payload();
    let frame = zstd::bulk::compress(&data, 3).expect("compress");
    let csz = frame.len() + 4096;
    let aligned = align_zstd_chunk(&data, csz, data.len(), xxh3_64(&frame)).expect("align");
    let end = zstd_frame_end(&aligned).expect("the frame still ends inside the chunk");
    assert!(end < aligned.len(), "the skippable frame follows it");
    assert!(holds_patch(&aligned));
}

#[test]
fn raw_bytes_are_never_mistaken_for_a_patch() {
    assert_eq!(zstd_frame_end(b"PROP\x03\x00\x00\x00"), None);
    assert!(!holds_patch(b"PROP\x03\x00\x00\x00"));
    assert!(!holds_patch(&[]));
    assert!(!holds_patch(&[0x28, 0xB5, 0x2F, 0xFD]));
}

#[test]
fn a_truncated_frame_is_not_a_patch() {
    let frame = zstd::bulk::compress(&payload(), 3).expect("compress");
    let cut = &frame[..frame.len() / 2];
    assert_eq!(zstd_frame_end(cut), None);
    assert!(!holds_patch(cut));
}

#[test]
fn a_reserved_descriptor_bit_is_refused() {
    let mut frame = zstd::bulk::compress(&payload(), 3).expect("compress");
    frame[4] |= 0x08;
    assert_eq!(zstd_frame_end(&frame), None);
}
