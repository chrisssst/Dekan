pub(crate) const TEX_MAGIC: [u8; 4] = [b'T', b'E', b'X', 0];
pub(crate) const TEX_HEADER: usize = 12;
pub(crate) const TEX_DXT1: u8 = 10;
pub(crate) const TEX_DXT5: u8 = 12;
pub(crate) const TEX_BGRA8: u8 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TexInfo {
    pub width: u32,
    pub height: u32,
    pub format: u8,
    pub has_mipmaps: bool,
}

pub fn tex_info(tex: &[u8]) -> Option<TexInfo> {
    if tex.len() < TEX_HEADER || tex[0..4] != TEX_MAGIC {
        return None;
    }
    let width = u16::from_le_bytes([tex[4], tex[5]]) as u32;
    let height = u16::from_le_bytes([tex[6], tex[7]]) as u32;
    let format = tex[9];
    let flags = tex[11];
    Some(TexInfo {
        width,
        height,
        format,
        has_mipmaps: flags & 1 != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(width: u16, height: u16, format: u8, flags: u8) -> Vec<u8> {
        let mut h = Vec::from(TEX_MAGIC);
        h.extend_from_slice(&width.to_le_bytes());
        h.extend_from_slice(&height.to_le_bytes());
        h.push(0);
        h.push(format);
        h.push(0);
        h.push(flags);
        h
    }

    #[test]
    fn reads_a_valid_header() {
        let info = tex_info(&header(256, 128, TEX_BGRA8, 1)).expect("valid TEX");
        assert_eq!(info.width, 256);
        assert_eq!(info.height, 128);
        assert_eq!(info.format, TEX_BGRA8);
        assert!(info.has_mipmaps);
    }

    #[test]
    fn no_mipmaps_flag_clear() {
        let info = tex_info(&header(4, 4, TEX_DXT5, 0)).expect("valid TEX");
        assert!(!info.has_mipmaps);
        assert_eq!(info.format, TEX_DXT5);
    }

    #[test]
    fn rejects_invalid_bytes() {
        assert!(tex_info(b"").is_none());
        assert!(tex_info(b"PROP\x00\x00\x00\x00\x00\x00\x00\x00").is_none());
        assert!(tex_info(b"TEX").is_none());
    }
}
