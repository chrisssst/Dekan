use super::*;
use crate::prop::{PropEntry, parse_prop_file};

fn object(key: u32, len: usize) -> PropEntry {
    PropEntry {
        class_hash: 0x1000 + key,
        key_hash: key,
        body: vec![(key & 0xFF) as u8; len],
    }
}

fn bin(objects: Vec<PropEntry>, links: Vec<String>) -> Vec<u8> {
    serialize_prop_file(&PropFile {
        version: 3,
        links,
        entries: objects,
    })
    .expect("serialize")
}

#[test]
fn one_part_returns_the_input_unchanged() {
    let data = bin(vec![object(1, 10), object(2, 10)], Vec::new());
    assert_eq!(split_prop(&data, 1).expect("split"), vec![data]);
}

#[test]
fn parts_hold_every_object_in_order_and_add_back_up() {
    let objects: Vec<PropEntry> = (1..=8u32).map(|i| object(i, (i as usize) * 100)).collect();
    let data = bin(objects.clone(), vec!["data/dep.bin".to_string()]);
    for parts in 2..=4usize {
        let split = split_prop(&data, parts).expect("split");
        assert_eq!(split.len(), parts);
        let mut seen = Vec::new();
        for piece in &split {
            seen.extend(parse_prop_file(piece).expect("parse").entries);
        }
        assert_eq!(seen, objects, "objects keep their order across the parts");
    }
}

#[test]
fn only_the_first_part_keeps_the_dependencies() {
    let objects: Vec<PropEntry> = (1..=6u32).map(|i| object(i, 200)).collect();
    let links = vec!["data/a.bin".to_string(), "data/b.bin".to_string()];
    let data = bin(objects, links.clone());
    let split = split_prop(&data, 3).expect("split");
    assert_eq!(parse_prop_file(&split[0]).expect("parse").links, links);
    for piece in &split[1..] {
        assert!(parse_prop_file(piece).expect("parse").links.is_empty());
    }
}

#[test]
fn cuts_are_balanced_by_cumulative_size() {
    let mut objects = vec![object(1, 20_000)];
    objects.extend((2..=5u32).map(|i| object(i, 100)));
    let data = bin(objects, Vec::new());
    let split = split_prop(&data, 2).expect("split");
    let first = parse_prop_file(&split[0]).expect("parse");
    assert_eq!(
        first.entries.len(),
        1,
        "the one huge object is a part by itself"
    );
}

#[test]
fn fewer_objects_than_parts_is_a_typed_error() {
    let data = bin(vec![object(1, 10), object(2, 10)], Vec::new());
    assert!(split_prop(&data, 3).is_err());
}

#[test]
fn object_cost_matches_the_padding_overhead() {
    assert_eq!(object_cost(0), 12);
    assert_eq!(object_cost(9), crate::prop::dummy_entry_cost(0));
}
