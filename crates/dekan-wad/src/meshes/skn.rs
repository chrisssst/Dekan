const SKN_MAGIC: [u8; 4] = [0x33, 0x22, 0x11, 0x00];
const SUBMESH_SIZE: usize = 80;
const SUBMESH_VERTEX_START: usize = 64;
const SUBMESH_VERTEX_COUNT: usize = 68;
const SUBMESH_INDEX_START: usize = 72;
const SUBMESH_INDEX_COUNT: usize = 76;
const LEGACY_VERTEX_SIZE: usize = 52;
const BOUNDS_SIZE: usize = 40;
const INDEX_SIZE: usize = 2;

fn u16_le(skn: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    let bytes: [u8; 2] = skn.get(at..end)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn count_le(skn: &[u8], at: usize) -> Option<usize> {
    let end = at.checked_add(4)?;
    let bytes: [u8; 4] = skn.get(at..end)?.try_into().ok()?;
    usize::try_from(u32::from_le_bytes(bytes)).ok()
}

struct Layout {
    submesh_at: usize,
    submesh_count: usize,
    counts_at: usize,
    indices_at: usize,
    vertices_at: usize,
    index_count: usize,
    vertex_count: usize,
    vertex_size: usize,
}

struct Submesh {
    at: usize,
    start_vertex: usize,
    vertex_count: usize,
    start_index: usize,
    index_count: usize,
}

fn read_layout(skn: &[u8]) -> Option<Layout> {
    if skn.get(..4)? != SKN_MAGIC {
        return None;
    }
    let major = u16_le(skn, 4)?;
    u16_le(skn, 6)?;

    let mut at = 8usize;
    let (submesh_at, submesh_count) = match major {
        1 | 2 | 4 => {
            let count = count_le(skn, at)?;
            at = at.checked_add(4)?;
            let table_at = at;
            let table_bytes = count.checked_mul(SUBMESH_SIZE)?;
            at = at.checked_add(table_bytes)?;
            if at > skn.len() {
                return None;
            }
            if major == 4 {
                at = at.checked_add(4)?;
            }
            (table_at, count)
        }
        0 => (at, 0),
        _ => return None,
    };

    let counts_at = at;
    let index_count = count_le(skn, counts_at)?;
    let vertex_count = count_le(skn, counts_at.checked_add(4)?)?;
    at = counts_at.checked_add(8)?;

    let vertex_size = if major == 4 {
        let size = count_le(skn, at)?;
        at = at.checked_add(8)?.checked_add(BOUNDS_SIZE)?;
        size
    } else {
        LEGACY_VERTEX_SIZE
    };

    let indices_at = at;
    let indices_bytes = index_count.checked_mul(INDEX_SIZE)?;
    let vertices_at = indices_at.checked_add(indices_bytes)?;
    let vertices_bytes = vertex_count.checked_mul(vertex_size)?;
    let end = vertices_at.checked_add(vertices_bytes)?;
    if end > skn.len() {
        return None;
    }

    Some(Layout {
        submesh_at,
        submesh_count,
        counts_at,
        indices_at,
        vertices_at,
        index_count,
        vertex_count,
        vertex_size,
    })
}

fn last_geometry_submesh(skn: &[u8], layout: &Layout) -> Option<Submesh> {
    let mut found = None;
    for index in 0..layout.submesh_count {
        let at = layout
            .submesh_at
            .checked_add(index.checked_mul(SUBMESH_SIZE)?)?;
        let start_vertex = count_le(skn, at.checked_add(SUBMESH_VERTEX_START)?)?;
        let vertex_count = count_le(skn, at.checked_add(SUBMESH_VERTEX_COUNT)?)?;
        let start_index = count_le(skn, at.checked_add(SUBMESH_INDEX_START)?)?;
        let index_count = count_le(skn, at.checked_add(SUBMESH_INDEX_COUNT)?)?;
        if vertex_count == 0 || index_count == 0 {
            continue;
        }
        found = Some(Submesh {
            at,
            start_vertex,
            vertex_count,
            start_index,
            index_count,
        });
    }
    found
}

fn patch_count(out: &mut [u8], at: usize, value: usize) -> Option<()> {
    let end = at.checked_add(4)?;
    let bytes = u32::try_from(value).ok()?.to_le_bytes();
    out.get_mut(at..end)?.copy_from_slice(&bytes);
    Some(())
}

pub fn trim_skn_to_fit(skn: &[u8], max_uncompressed: usize) -> Option<Vec<u8>> {
    let layout = read_layout(skn)?;
    if layout.vertex_size == 0 {
        return None;
    }

    let last = last_geometry_submesh(skn, &layout)?;
    if last.start_vertex.checked_add(last.vertex_count)? != layout.vertex_count {
        return None;
    }
    if last.start_index.checked_add(last.index_count)? != layout.index_count {
        return None;
    }
    if last.start_vertex == 0 || last.start_index == 0 {
        return None;
    }

    let kept_indices = last.start_index.checked_mul(INDEX_SIZE)?;
    let kept_vertices = last.start_vertex.checked_mul(layout.vertex_size)?;
    let trimmed_len = layout
        .indices_at
        .checked_add(kept_indices)?
        .checked_add(kept_vertices)?;
    if trimmed_len > max_uncompressed {
        return None;
    }

    let mut out = Vec::with_capacity(trimmed_len);
    out.extend_from_slice(skn.get(..layout.indices_at)?);

    let fields_at = last.at.checked_add(SUBMESH_VERTEX_START)?;
    let fields_end = last.at.checked_add(SUBMESH_SIZE)?;
    out.get_mut(fields_at..fields_end)?.fill(0);
    patch_count(&mut out, layout.counts_at, last.start_index)?;
    patch_count(
        &mut out,
        layout.counts_at.checked_add(4)?,
        last.start_vertex,
    )?;

    let indices_end = layout.indices_at.checked_add(kept_indices)?;
    out.extend_from_slice(skn.get(layout.indices_at..indices_end)?);
    let vertices_end = layout.vertices_at.checked_add(kept_vertices)?;
    out.extend_from_slice(skn.get(layout.vertices_at..vertices_end)?);

    (out.len() <= max_uncompressed).then_some(out)
}

#[cfg(test)]
mod tests;
