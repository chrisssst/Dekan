use super::constructions::{SolveError, prefix_budget, solve_xxh3_64_suffix};
use crate::wad::{CompressionType, WadFile};
use std::collections::HashMap;
use xxhash_rust::xxh3::xxh3_64;

pub const SKIP_MAGIC: u32 = 0x184D_2A50;
pub const SKIPPABLE_HEADER: usize = 8;

const ZSTD_LEVELS: [i32; 6] = [3, 6, 9, 14, 19, 22];
const RAW_HEADROOM: usize = 2048;
const MIN_SLOT_CSZ: usize = 241;

#[derive(Debug)]
pub enum AlignError {
    UncompressedTooLarge {
        payload: usize,
        usz: usize,
    },
    PayloadTooLarge {
        compressed: usize,
        budget: usize,
        csz: usize,
    },
    RawTooLarge {
        data: usize,
        csz: usize,
    },
    HashMismatch {
        got: u64,
        want: u64,
    },
    DecodeMismatch,
    UnsupportedKind(u8),
    Zstd(std::io::Error),
    Solve(SolveError),
}

impl std::fmt::Display for AlignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UncompressedTooLarge { payload, usz } => {
                write!(
                    f,
                    "payload decompresses to {payload} bytes, slot holds {usz}"
                )
            }
            Self::PayloadTooLarge {
                compressed,
                budget,
                csz,
            } => write!(
                f,
                "compressed payload ({compressed} B + 8) exceeds slot budget {budget} B (csz {csz})"
            ),
            Self::RawTooLarge { data, csz } => {
                write!(
                    f,
                    "{data} B leave no room in an uncompressed slot of {csz} B"
                )
            }
            Self::HashMismatch { got, want } => {
                write!(
                    f,
                    "aligned chunk xxh3_64 {got:#018x} does not match slot checksum {want:#018x}"
                )
            }
            Self::DecodeMismatch => write!(f, "aligned chunk does not decompress to the payload"),
            Self::UnsupportedKind(kind) => {
                write!(
                    f,
                    "slot compression kind {kind} cannot host an aligned chunk"
                )
            }
            Self::Zstd(e) => write!(f, "zstd error: {e}"),
            Self::Solve(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for AlignError {}

#[must_use = "the aligned chunk must be written into the slot"]
pub fn align_zstd_chunk(
    payload: &[u8],
    csz: usize,
    usz: usize,
    checksum: u64,
) -> Result<Vec<u8>, AlignError> {
    if payload.len() > usz {
        return Err(AlignError::UncompressedTooLarge {
            payload: payload.len(),
            usz,
        });
    }
    let budget = prefix_budget(csz);
    let mut frame = None;
    let mut smallest = usize::MAX;
    for level in ZSTD_LEVELS {
        let candidate = zstd::bulk::compress(payload, level).map_err(AlignError::Zstd)?;
        smallest = smallest.min(candidate.len());
        if candidate.len() + 8 <= budget {
            frame = Some(candidate);
            break;
        }
    }
    let frame = frame.ok_or(AlignError::PayloadTooLarge {
        compressed: smallest + 8,
        budget,
        csz,
    })?;

    let mut prefix = frame;
    let skip_len = csz - prefix.len() - 8;
    prefix.extend_from_slice(&SKIP_MAGIC.to_le_bytes());
    prefix.extend_from_slice(&(skip_len as u32).to_le_bytes());
    let filler = vec![0u8; csz - prefix.len()];

    let aligned =
        solve_xxh3_64_suffix(&prefix, csz, checksum, &filler).map_err(AlignError::Solve)?;
    verify(&aligned, checksum, payload)?;
    Ok(aligned)
}

#[must_use = "the aligned chunk must be written into the slot"]
pub fn align_zstd_compressed(
    compressed: &[u8],
    csz: usize,
    checksum: u64,
) -> Result<Vec<u8>, AlignError> {
    let budget = prefix_budget(csz);
    if compressed.len() + SKIPPABLE_HEADER > budget {
        return Err(AlignError::PayloadTooLarge {
            compressed: compressed.len() + SKIPPABLE_HEADER,
            budget,
            csz,
        });
    }
    let mut prefix = compressed.to_vec();
    let skip_len = csz - prefix.len() - SKIPPABLE_HEADER;
    prefix.extend_from_slice(&SKIP_MAGIC.to_le_bytes());
    prefix.extend_from_slice(&(skip_len as u32).to_le_bytes());
    let filler = vec![0u8; csz - prefix.len()];

    let aligned =
        solve_xxh3_64_suffix(&prefix, csz, checksum, &filler).map_err(AlignError::Solve)?;
    let got = xxh3_64(&aligned);
    if got != checksum {
        return Err(AlignError::HashMismatch {
            got,
            want: checksum,
        });
    }
    if &aligned[..compressed.len()] != compressed {
        return Err(AlignError::DecodeMismatch);
    }
    Ok(aligned)
}

#[must_use = "the aligned chunk must be written into the slot"]
pub fn align_raw_chunk(data: &[u8], csz: usize, checksum: u64) -> Result<Vec<u8>, AlignError> {
    if data.len() + RAW_HEADROOM > csz {
        return Err(AlignError::RawTooLarge {
            data: data.len(),
            csz,
        });
    }
    let filler = vec![0u8; csz - data.len()];
    let aligned = solve_xxh3_64_suffix(data, csz, checksum, &filler).map_err(AlignError::Solve)?;
    let got = xxh3_64(&aligned);
    if got != checksum {
        return Err(AlignError::HashMismatch {
            got,
            want: checksum,
        });
    }
    if &aligned[..data.len()] != data {
        return Err(AlignError::DecodeMismatch);
    }
    Ok(aligned)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotSpec {
    pub csz: usize,
    pub usz: usize,
    pub checksum: u64,
    pub kind: CompressionType,
}

impl SlotSpec {
    #[must_use]
    pub fn budget(&self) -> usize {
        prefix_budget(self.csz)
    }

    #[must_use]
    pub fn can_host_zstd(&self, uncompressed_len: usize) -> bool {
        self.kind == CompressionType::Zstd
            && uncompressed_len <= self.usz
            && self.budget() > SKIPPABLE_HEADER
    }

    #[must_use]
    pub fn can_host_raw(&self, data_len: usize) -> bool {
        self.kind == CompressionType::Raw
            && self.usz == self.csz
            && data_len + RAW_HEADROOM <= self.csz
    }
}

#[derive(Debug, Clone)]
pub struct GameSlot {
    pub path_hash: u64,
    pub data_offset: u64,
    pub spec: SlotSpec,
    pub shared: bool,
}

#[must_use]
pub fn slots_from_wad(wad: &WadFile) -> Vec<GameSlot> {
    let mut offset_counts: HashMap<usize, u32> = HashMap::new();
    for entry in wad.toc() {
        *offset_counts.entry(entry.offset).or_default() += 1;
    }
    let mut slots: Vec<GameSlot> = wad
        .toc()
        .filter(|e| e.subchunk_count == 0 && e.compressed_size >= MIN_SLOT_CSZ)
        .filter(|e| matches!(e.compression, CompressionType::Zstd | CompressionType::Raw))
        .map(|e| GameSlot {
            path_hash: e.path_hash,
            data_offset: e.offset as u64,
            spec: SlotSpec {
                csz: e.compressed_size,
                usz: e.uncompressed_size,
                checksum: e.checksum,
                kind: e.compression,
            },
            shared: offset_counts.get(&e.offset).copied().unwrap_or(0) > 1,
        })
        .collect();
    slots.sort_by_key(|s| std::cmp::Reverse(s.spec.budget()));
    slots
}

fn verify(aligned: &[u8], checksum: u64, payload: &[u8]) -> Result<(), AlignError> {
    let got = xxh3_64(aligned);
    if got != checksum {
        return Err(AlignError::HashMismatch {
            got,
            want: checksum,
        });
    }
    match zstd::decode_all(aligned) {
        Ok(decoded) if decoded == payload => Ok(()),
        Ok(_) => Err(AlignError::DecodeMismatch),
        Err(e) => Err(AlignError::Zstd(e)),
    }
}
