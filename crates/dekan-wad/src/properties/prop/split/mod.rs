use super::{PropFile, parse_prop_file, serialize_prop_file};
use crate::error::WadError;

const OBJECT_OVERHEAD: usize = 12;

#[must_use]
pub fn object_cost(body_len: usize) -> usize {
    body_len + OBJECT_OVERHEAD
}

fn cut_points(sizes: &[usize], parts: usize) -> Vec<usize> {
    let total: usize = sizes.iter().sum();
    let mut cuts = vec![0usize];
    let mut run = 0usize;
    let mut k = 1usize;
    for (index, size) in sizes.iter().enumerate() {
        let balanced = run.saturating_mul(parts) >= total.saturating_mul(k);
        if k < parts && balanced && cuts.last().is_some_and(|last| index > *last) {
            cuts.push(index);
            k += 1;
        }
        run += size;
    }
    while cuts.len() < parts {
        let after_last = cuts.last().map_or(1, |last| last + 1);
        let from_end = sizes.len().saturating_sub(parts - cuts.len());
        cuts.push(after_last.max(from_end));
    }
    cuts.push(sizes.len());
    cuts
}

pub fn split_prop(data: &[u8], parts: usize) -> Result<Vec<Vec<u8>>, WadError> {
    if parts <= 1 {
        return Ok(vec![data.to_vec()]);
    }
    let file = parse_prop_file(data)?;
    if file.entries.len() < parts {
        return Err(WadError::InvalidProp(format!(
            "{} objects cannot make {parts} parts",
            file.entries.len()
        )));
    }
    let sizes: Vec<usize> = file
        .entries
        .iter()
        .map(|entry| object_cost(entry.body.len()))
        .collect();
    let cuts = cut_points(&sizes, parts);
    let mut out = Vec::with_capacity(parts);
    for (nth, window) in cuts.windows(2).enumerate() {
        let (from, to) = (window[0], window[1]);
        let part = PropFile {
            version: file.version,
            links: if nth == 0 {
                file.links.clone()
            } else {
                Vec::new()
            },
            entries: file.entries[from..to].to_vec(),
        };
        out.push(serialize_prop_file(&part)?);
    }
    let mut merged = PropFile {
        version: file.version,
        links: file.links.clone(),
        entries: Vec::new(),
    };
    for serialized in &out {
        merged.entries.extend(parse_prop_file(serialized)?.entries);
    }
    if serialize_prop_file(&merged)? != data {
        return Err(WadError::InvalidProp(
            "split parts do not add back up to the BIN".into(),
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
