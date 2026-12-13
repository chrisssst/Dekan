use super::*;
use std::collections::BTreeMap;

fn field_blob() -> (Vec<u8>, usize) {
    let mut body = Vec::new();
    body.extend_from_slice(&2u16.to_le_bytes());
    body.extend_from_slice(&0xAAAA_AAAAu32.to_le_bytes());
    body.push(FIELD_FILE);
    let file_at = body.len();
    body.extend_from_slice(&0x1111_1111_1111_1111u64.to_le_bytes());
    body.extend_from_slice(&0xBBBB_BBBBu32.to_le_bytes());
    body.push(FIELD_STRING);
    body.extend_from_slice(&(b"OldName".len() as u16).to_le_bytes());
    body.extend_from_slice(b"OldName");
    (body, file_at)
}

#[test]
fn repoints_file_hash_and_same_length_string_in_place() {
    let (body, file_at) = field_blob();
    let mut files = BTreeMap::new();
    files.insert(0x1111_1111_1111_1111u64, 0x2222_2222_2222_2222u64);
    let mut strings = BTreeMap::new();
    strings.insert(b"OldName".to_vec(), b"NewName".to_vec());

    let out = repoint_file_refs(&body, &files, &strings)
        .expect("walk ok")
        .expect("in place");
    assert_eq!(
        &out[file_at..file_at + 8],
        &0x2222_2222_2222_2222u64.to_le_bytes()
    );
    assert!(out.windows(7).any(|w| w == b"NewName"));
}

#[test]
fn a_longer_string_is_reencoded_with_its_new_length() {
    let (body, file_at) = field_blob();
    let mut strings = BTreeMap::new();
    strings.insert(b"oldname".to_vec(), b"MuchLongerName".to_vec());
    let out = repoint_file_refs(&body, &BTreeMap::new(), &strings)
        .expect("walk ok")
        .expect("encodable");
    assert_eq!(out.len(), body.len() + 7);
    assert_eq!(&out[..file_at + 8], &body[..file_at + 8]);
    let fields = tree::parse_fields(&out).expect("still a valid body");
    assert_eq!(fields.len(), 2);
    assert!(out.ends_with(b"\x0e\x00MuchLongerName"));
}

#[test]
fn a_resized_string_inside_a_list_updates_the_list_size() {
    let mut body = Vec::new();
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&0xCCCC_CCCCu32.to_le_bytes());
    body.push(FIELD_LIST);
    body.push(FIELD_STRING);
    let text = b"assets/a.dds";
    let size = 4 + 2 + text.len();
    body.extend_from_slice(&(size as u32).to_le_bytes());
    body.extend_from_slice(&1u32.to_le_bytes());
    body.extend_from_slice(&(text.len() as u16).to_le_bytes());
    body.extend_from_slice(text);

    let mut strings = BTreeMap::new();
    strings.insert(text.to_vec(), b"assets/ux/tft/longer/donor.dds".to_vec());
    let out = repoint_file_refs(&body, &BTreeMap::new(), &strings)
        .expect("walk ok")
        .expect("encodable");
    let grown = b"assets/ux/tft/longer/donor.dds".len() - text.len();
    assert_eq!(out.len(), body.len() + grown);
    let new_size = u32::from_le_bytes(out[8..12].try_into().expect("size field"));
    assert_eq!(new_size as usize, size + grown);
    tree::parse_fields(&out).expect("the list still parses");
}

#[test]
fn an_untouched_body_comes_back_byte_for_byte() {
    let (body, _) = field_blob();
    let out = repoint_file_refs(&body, &BTreeMap::new(), &BTreeMap::new())
        .expect("walk ok")
        .expect("unchanged");
    assert_eq!(out, body);
}
