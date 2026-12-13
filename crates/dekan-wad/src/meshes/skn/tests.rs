use super::*;

const VERTEX_SIZE: u32 = 4;

struct Range {
    start_vertex: u32,
    vertex_count: u32,
    start_index: u32,
    index_count: u32,
}

fn submesh(name: &str, range: Range) -> Vec<u8> {
    let mut out = vec![0u8; SUBMESH_SIZE];
    let name_bytes = name.as_bytes();
    out[..name_bytes.len()].copy_from_slice(name_bytes);
    out[SUBMESH_VERTEX_START..SUBMESH_VERTEX_START + 4]
        .copy_from_slice(&range.start_vertex.to_le_bytes());
    out[SUBMESH_VERTEX_COUNT..SUBMESH_VERTEX_COUNT + 4]
        .copy_from_slice(&range.vertex_count.to_le_bytes());
    out[SUBMESH_INDEX_START..SUBMESH_INDEX_START + 4]
        .copy_from_slice(&range.start_index.to_le_bytes());
    out[SUBMESH_INDEX_COUNT..SUBMESH_INDEX_COUNT + 4]
        .copy_from_slice(&range.index_count.to_le_bytes());
    out
}

fn skn_v4(submeshes: &[Vec<u8>], index_count: u32, vertex_count: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0x0011_2233u32.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(submeshes.len() as u32).to_le_bytes());
    for entry in submeshes {
        out.extend_from_slice(entry);
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&index_count.to_le_bytes());
    out.extend_from_slice(&vertex_count.to_le_bytes());
    out.extend_from_slice(&VERTEX_SIZE.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&[0u8; BOUNDS_SIZE]);
    for index in 0..index_count {
        out.extend_from_slice(&(index as u16).to_le_bytes());
    }
    for vertex in 0..vertex_count {
        out.extend_from_slice(&vertex.to_le_bytes());
    }
    out
}

fn two_submesh_mesh() -> Vec<u8> {
    let body = submesh(
        "body",
        Range {
            start_vertex: 0,
            vertex_count: 6,
            start_index: 0,
            index_count: 9,
        },
    );
    let cape = submesh(
        "cape",
        Range {
            start_vertex: 6,
            vertex_count: 4,
            start_index: 9,
            index_count: 6,
        },
    );
    skn_v4(&[body, cape], 15, 10)
}

fn trimmed_len(skn: &[u8]) -> usize {
    let layout = read_layout(skn).expect("layout");
    layout.indices_at + 9 * INDEX_SIZE + 6 * VERTEX_SIZE as usize
}

#[test]
fn trims_the_last_geometry_submesh_when_the_result_fits() {
    let skn = two_submesh_mesh();
    let expected = trimmed_len(&skn);
    let trimmed = trim_skn_to_fit(&skn, expected).expect("trimmed mesh");

    assert_eq!(trimmed.len(), expected);
    let layout = read_layout(&trimmed).expect("trimmed layout");
    assert_eq!(layout.index_count, 9);
    assert_eq!(layout.vertex_count, 6);
    assert_eq!(layout.submesh_count, 2);

    let cape_at = layout.submesh_at + SUBMESH_SIZE;
    assert_eq!(
        &trimmed[cape_at + SUBMESH_VERTEX_START..cape_at + SUBMESH_SIZE],
        &[0u8; 16]
    );
    assert_eq!(&trimmed[cape_at..cape_at + 4], b"cape");

    let body_at = layout.submesh_at;
    assert_eq!(count_le(&trimmed, body_at + SUBMESH_VERTEX_COUNT), Some(6));
    assert_eq!(count_le(&trimmed, body_at + SUBMESH_INDEX_COUNT), Some(9));

    assert_eq!(
        &trimmed[layout.indices_at..layout.vertices_at],
        &skn[layout.indices_at..layout.indices_at + 18]
    );
}

#[test]
fn skips_trailing_submeshes_without_geometry() {
    let body = submesh(
        "body",
        Range {
            start_vertex: 0,
            vertex_count: 6,
            start_index: 0,
            index_count: 9,
        },
    );
    let cape = submesh(
        "cape",
        Range {
            start_vertex: 6,
            vertex_count: 4,
            start_index: 9,
            index_count: 6,
        },
    );
    let empty = submesh(
        "empty",
        Range {
            start_vertex: 10,
            vertex_count: 0,
            start_index: 15,
            index_count: 0,
        },
    );
    let skn = skn_v4(&[body, cape, empty], 15, 10);
    let trimmed = trim_skn_to_fit(&skn, skn.len()).expect("trimmed mesh");

    let layout = read_layout(&trimmed).expect("trimmed layout");
    assert_eq!(layout.index_count, 9);
    assert_eq!(layout.vertex_count, 6);
    let cape_at = layout.submesh_at + SUBMESH_SIZE;
    assert_eq!(
        &trimmed[cape_at + SUBMESH_VERTEX_START..cape_at + SUBMESH_SIZE],
        &[0u8; 16]
    );
}

#[test]
fn refuses_when_the_last_geometry_submesh_does_not_end_the_vertex_buffer() {
    let body = submesh(
        "body",
        Range {
            start_vertex: 0,
            vertex_count: 6,
            start_index: 0,
            index_count: 9,
        },
    );
    let cape = submesh(
        "cape",
        Range {
            start_vertex: 6,
            vertex_count: 4,
            start_index: 9,
            index_count: 6,
        },
    );
    let skn = skn_v4(&[body, cape], 15, 12);

    assert_eq!(trim_skn_to_fit(&skn, skn.len()), None);
}

#[test]
fn refuses_when_the_last_geometry_submesh_does_not_end_the_index_buffer() {
    let body = submesh(
        "body",
        Range {
            start_vertex: 0,
            vertex_count: 6,
            start_index: 0,
            index_count: 9,
        },
    );
    let cape = submesh(
        "cape",
        Range {
            start_vertex: 6,
            vertex_count: 4,
            start_index: 9,
            index_count: 6,
        },
    );
    let skn = skn_v4(&[body, cape], 21, 10);

    assert_eq!(trim_skn_to_fit(&skn, skn.len()), None);
}

#[test]
fn refuses_when_one_trim_is_not_enough() {
    let skn = two_submesh_mesh();
    let expected = trimmed_len(&skn);

    assert_eq!(trim_skn_to_fit(&skn, expected - 1), None);
}

#[test]
fn refuses_when_the_only_geometry_submesh_covers_the_whole_mesh() {
    let body = submesh(
        "body",
        Range {
            start_vertex: 0,
            vertex_count: 10,
            start_index: 0,
            index_count: 15,
        },
    );
    let skn = skn_v4(&[body], 15, 10);

    assert_eq!(trim_skn_to_fit(&skn, skn.len()), None);
}

#[test]
fn refuses_a_mesh_without_a_submesh_table() {
    let skn = skn_v4(&[], 15, 10);

    assert_eq!(trim_skn_to_fit(&skn, skn.len()), None);
}

#[test]
fn refuses_every_truncation_without_panicking() {
    let skn = two_submesh_mesh();
    for len in 0..skn.len() {
        assert_eq!(trim_skn_to_fit(&skn[..len], usize::MAX), None, "len {len}");
    }
}

#[test]
fn refuses_malformed_headers_without_panicking() {
    let mut wrong_magic = two_submesh_mesh();
    wrong_magic[0..4].copy_from_slice(&0x0011_2234u32.to_le_bytes());
    assert_eq!(trim_skn_to_fit(&wrong_magic, usize::MAX), None);

    let mut wrong_major = two_submesh_mesh();
    wrong_major[4..6].copy_from_slice(&9u16.to_le_bytes());
    assert_eq!(trim_skn_to_fit(&wrong_major, usize::MAX), None);

    let mut huge_submesh_count = two_submesh_mesh();
    huge_submesh_count[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(trim_skn_to_fit(&huge_submesh_count, usize::MAX), None);

    let skn = two_submesh_mesh();
    let layout = read_layout(&skn).expect("layout");

    let mut huge_index_count = skn.clone();
    huge_index_count[layout.counts_at..layout.counts_at + 4]
        .copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(trim_skn_to_fit(&huge_index_count, usize::MAX), None);

    let mut huge_vertex_count = skn.clone();
    huge_vertex_count[layout.counts_at + 4..layout.counts_at + 8]
        .copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(trim_skn_to_fit(&huge_vertex_count, usize::MAX), None);

    let mut zero_vertex_size = skn.clone();
    zero_vertex_size[layout.counts_at + 8..layout.counts_at + 12]
        .copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(trim_skn_to_fit(&zero_vertex_size, usize::MAX), None);

    let mut huge_vertex_size = skn.clone();
    huge_vertex_size[layout.counts_at + 8..layout.counts_at + 12]
        .copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(trim_skn_to_fit(&huge_vertex_size, usize::MAX), None);

    let mut huge_submesh_range = skn;
    let field = layout.submesh_at + SUBMESH_SIZE + SUBMESH_VERTEX_START;
    huge_submesh_range[field..field + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(trim_skn_to_fit(&huge_submesh_range, usize::MAX), None);

    for byte in 0u8..=255 {
        let noise = vec![byte; 96];
        assert_eq!(trim_skn_to_fit(&noise, usize::MAX), None, "byte {byte}");
    }
}
