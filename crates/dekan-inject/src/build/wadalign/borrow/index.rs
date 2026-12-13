use dekan_wad::error::WadError;
use dekan_wad::hash::wad_path_hash;
use dekan_wad::{CompressionType, WadFile, prop};
use std::collections::HashMap;

const MAX_SCANNED_BIN: usize = 8 * 1024 * 1024;

pub type BinRefIndex = HashMap<u64, Vec<u64>>;

pub fn prop_file_references(data: &[u8]) -> Result<(Vec<u64>, Vec<Vec<u8>>), WadError> {
    let file = prop::parse_prop_file(data)?;
    let mut files = Vec::new();
    let mut strings = Vec::new();
    for object in &file.entries {
        let (object_files, object_strings) = prop::entry_references(&object.body)?;
        files.extend(object_files);
        strings.extend(object_strings);
    }
    Ok((files, strings))
}

#[derive(Debug, Default)]
pub struct WadScan {
    pub refs: BinRefIndex,
    pub forward: HashMap<u64, Vec<u64>>,
    pub paths: HashMap<u64, String>,
}

fn absorb(scan: &mut WadScan, path_hash: u64, data: &[u8]) {
    if data.len() > MAX_SCANNED_BIN || !(data.starts_with(b"PROP") || data.starts_with(b"PTCH")) {
        return;
    }
    let Ok((files, strings)) = prop_file_references(data) else {
        return;
    };
    let forward = scan.forward.entry(path_hash).or_default();
    for referenced in &files {
        forward.push(*referenced);
    }
    for text in &strings {
        forward.push(wad_path_hash(&String::from_utf8_lossy(text)));
    }
    for referenced in files {
        push_unique(&mut scan.refs, referenced, path_hash);
    }
    for text in strings {
        let value = String::from_utf8_lossy(&text);
        let hash = wad_path_hash(&value);
        push_unique(&mut scan.refs, hash, path_hash);
        scan.paths.entry(hash).or_insert_with(|| value.into_owned());
    }
}

pub fn scan_decoded(entries: &[(u64, Vec<u8>)]) -> WadScan {
    let mut scan = WadScan::default();
    for (path_hash, data) in entries {
        absorb(&mut scan, *path_hash, data);
    }
    scan
}

pub fn scan_wad(wad: &WadFile) -> WadScan {
    let mut scan = WadScan::default();
    let hashes: Vec<u64> = wad.entries().map(|(hash, _)| hash).collect();
    for path_hash in hashes {
        let Some(entry) = wad.entry(path_hash) else {
            continue;
        };
        if entry.uncompressed_size > MAX_SCANNED_BIN {
            continue;
        }
        if !matches!(
            entry.compression,
            CompressionType::Raw | CompressionType::Zstd | CompressionType::ZstdChunked
        ) {
            continue;
        }
        let data = match wad.read(path_hash) {
            Ok(Some(data)) => data,
            _ => continue,
        };
        absorb(&mut scan, path_hash, &data);
    }
    scan
}

pub fn index_wad(wad: &WadFile) -> BinRefIndex {
    scan_wad(wad).refs
}

const MAX_SCANNED_WAD: u64 = 512 * 1024 * 1024;

pub fn scan_wads(wads: &[std::path::PathBuf]) -> WadScan {
    let mut merged = WadScan::default();
    let mut skipped = 0usize;
    for path in wads {
        match std::fs::metadata(path) {
            Ok(meta) if meta.len() > MAX_SCANNED_WAD => {
                skipped += 1;
                continue;
            }
            Ok(_) => {}
            Err(e) => {
                tracing::debug!(wad = %path.display(), error = %e, "WAD not readable for the path index");
                continue;
            }
        }
        let Ok(wad) = WadFile::open(path) else {
            continue;
        };
        let scan = scan_wad(&wad);
        for (hash, bins) in scan.refs {
            let known = merged.refs.entry(hash).or_default();
            for bin in bins {
                if !known.contains(&bin) {
                    known.push(bin);
                }
            }
        }
        merged.forward.extend(scan.forward);
        for (hash, text) in scan.paths {
            merged.paths.entry(hash).or_insert(text);
        }
    }
    if skipped > 0 {
        tracing::warn!(
            wads = skipped,
            limit = MAX_SCANNED_WAD,
            "WADs too large to search for the paths their BINs name; their entries keep no known path"
        );
    }
    tracing::debug!(
        wads = wads.len(),
        named = merged.paths.len(),
        referenced = merged.refs.len(),
        "Game WADs searched for the paths their BINs name"
    );
    merged
}

fn push_unique(index: &mut BinRefIndex, referenced: u64, bin: u64) {
    let bins = index.entry(referenced).or_default();
    if !bins.contains(&bin) {
        bins.push(bin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dekan_wad::hash::content_checksum;
    use dekan_wad::prop::{PropEntry, PropFile, serialize_prop_file};
    use dekan_wad::writer::Payload;
    use dekan_wad::{WadWriter, WriterEntry};
    use std::sync::Arc;

    const FILE_REF: u64 = 0x1111_1111_1111_1111;
    const STRING_REF: &str = "DATA/Characters/Test/Test.bin";

    fn bin_body() -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&2u16.to_le_bytes());
        body.extend_from_slice(&0xAAAA_AAAAu32.to_le_bytes());
        body.push(18);
        body.extend_from_slice(&FILE_REF.to_le_bytes());
        body.extend_from_slice(&0xBBBB_BBBBu32.to_le_bytes());
        body.push(16);
        body.extend_from_slice(&(STRING_REF.len() as u16).to_le_bytes());
        body.extend_from_slice(STRING_REF.as_bytes());
        body
    }

    fn temp_wad_with_bin(bin_hash: u64) -> WadFile {
        let prop = PropFile {
            version: 3,
            links: Vec::new(),
            entries: vec![PropEntry {
                class_hash: 0x1234_5678,
                key_hash: 0x90ab_cdef,
                body: bin_body(),
            }],
        };
        let stored = serialize_prop_file(&prop).expect("serialize bin");
        let mut writer = WadWriter::default();
        writer.insert(
            bin_hash,
            WriterEntry {
                kind: 0,
                subchunk_count: 0,
                first_subchunk: 0,
                uncompressed_size: stored.len() as u64,
                checksum: content_checksum(&stored),
                payload: Payload::Memory(Arc::from(stored)),
            },
        );
        let bytes = writer.to_bytes().expect("serialize wad");
        let name = format!(
            "dekan-binindex-{}-{}.wad.client",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        );
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, &bytes).expect("write temp wad");
        let wad = WadFile::open(&path).expect("open temp wad");
        let _ = std::fs::remove_file(&path); // ignore-ok: test temp wad teardown
        wad
    }

    #[test]
    fn index_maps_file_and_string_refs_to_the_bin_that_names_them() {
        let bin_hash = 0xDEAD_BEEF_0000_0001u64;
        let wad = temp_wad_with_bin(bin_hash);
        let index = index_wad(&wad);
        assert_eq!(index.get(&FILE_REF), Some(&vec![bin_hash]));
        assert_eq!(index.get(&wad_path_hash(STRING_REF)), Some(&vec![bin_hash]));
    }

    #[test]
    fn prop_file_references_collects_across_objects() {
        let prop = PropFile {
            version: 3,
            links: Vec::new(),
            entries: vec![PropEntry {
                class_hash: 1,
                key_hash: 2,
                body: bin_body(),
            }],
        };
        let stored = serialize_prop_file(&prop).expect("serialize");
        let (files, strings) = prop_file_references(&stored).expect("refs");
        assert_eq!(files, vec![FILE_REF]);
        assert_eq!(strings, vec![STRING_REF.as_bytes().to_vec()]);
    }
}
