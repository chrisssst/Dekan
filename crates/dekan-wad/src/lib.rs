#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod archive;
mod hashing;
mod meshes;
mod properties;
mod textures;

pub use archive::{align, fantome, modpkg, wad, writer};
pub use hashing::{hash, hash_index};
pub use meshes::trim_skn_to_fit;
pub use properties::prop;
pub use textures::{
    TexInfo, bgra_tex_as_dxt5, encode_dxt5, smaller_textures, tex_info, tex_to_dds,
};

pub mod error;

pub use wad::{CompressionType, WadArchive, WadEntry, WadFile, WadHeader};
pub use writer::{WadWriter, WriteOutcome, WriterEntry};
