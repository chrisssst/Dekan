mod dds;
mod dxt;
mod tex;

pub use dds::{smaller_textures, tex_to_dds};
pub use dxt::{bgra_tex_as_dxt5, encode_dxt5};
pub use tex::{TexInfo, tex_info};
