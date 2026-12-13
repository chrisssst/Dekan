use super::*;
use crate::prop::{PropEntry, PropFile, parse_prop_file, serialize_prop_file};

fn small_prop() -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&0xAAAA_AAAAu32.to_le_bytes());
    body.push(18);
    body.extend_from_slice(&0x1111_1111_1111_1111u64.to_le_bytes());
    let file = PropFile {
        version: 3,
        links: Vec::new(),
        entries: vec![PropEntry {
            class_hash: 0x1234_5678,
            key_hash: 0x90AB_CDEF,
            body,
        }],
    };
    serialize_prop_file(&file).expect("serialize")
}

#[test]
fn padding_hits_the_slot_size_exactly_and_still_parses() {
    let data = small_prop();
    for target in [data.len() + 21, data.len() + 4096, data.len() + 200_000] {
        let padded = pad_prop_exact(&data, target, 100).expect("pad");
        assert_eq!(padded.len(), target);
        let parsed = parse_prop_file(&padded).expect("parse");
        assert!(parsed.entries.len() > 1);
        assert_eq!(parsed.entries[0].class_hash, 0x1234_5678);
    }
}

#[test]
fn padding_keeps_the_original_objects_first_and_unchanged() {
    let data = small_prop();
    let original = parse_prop_file(&data).expect("parse");
    let padded = pad_prop_exact(&data, data.len() + 1024, 0).expect("pad");
    let parsed = parse_prop_file(&padded).expect("parse");
    assert_eq!(parsed.entries[0], original.entries[0]);
    assert!(
        parsed.entries[1..]
            .iter()
            .all(|e| e.class_hash == DUMMY_CLASS_HASH)
    );
}

#[test]
fn padding_to_its_own_size_changes_nothing() {
    let data = small_prop();
    let len = data.len();
    assert_eq!(pad_prop_exact(&data, len, 0).expect("pad"), data);
}

#[test]
fn a_prop_larger_than_the_slot_is_a_typed_error() {
    let data = small_prop();
    let len = data.len();
    assert!(pad_prop_exact(&data, len - 1, 0).is_err());
}

#[test]
fn a_gap_smaller_than_one_dummy_object_is_a_typed_error() {
    let data = small_prop();
    let len = data.len();
    assert_eq!(dummy_entry_cost(0), 21);
    assert!(pad_prop_exact(&data, len + 20, 0).is_err());
}

#[test]
fn dummy_objects_never_share_a_key_with_each_other() {
    let data = small_prop();
    let padded = pad_prop_exact(&data, data.len() + 400_000, 7).expect("pad");
    let parsed = parse_prop_file(&padded).expect("parse");
    let mut keys: Vec<u32> = parsed.entries[1..].iter().map(|e| e.key_hash).collect();
    let total = keys.len();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), total);
    assert!(total > 1);
}
