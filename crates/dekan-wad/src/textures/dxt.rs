use super::tex::{TEX_BGRA8, TEX_DXT5, TEX_HEADER, tex_info};

fn to_565(c: [i32; 3]) -> u32 {
    let r = ((c[0] * 31 + 127) / 255) as u32;
    let g = ((c[1] * 63 + 127) / 255) as u32;
    let b = ((c[2] * 31 + 127) / 255) as u32;
    (r << 11) | (g << 5) | b
}

fn from_565(v: u32) -> [i32; 3] {
    let r = (v >> 11) & 31;
    let g = (v >> 5) & 63;
    let b = v & 31;
    [
        ((r * 255 + 15) / 31) as i32,
        ((g * 255 + 31) / 63) as i32,
        ((b * 255 + 15) / 31) as i32,
    ]
}

fn encode_block(bgra: &[u8], width: usize, bx: usize, by: usize, out: &mut Vec<u8>) {
    let mut r = [0i32; 16];
    let mut g = [0i32; 16];
    let mut b = [0i32; 16];
    let mut a = [0i32; 16];
    for ly in 0..4 {
        for lx in 0..4 {
            let i = ly * 4 + lx;
            let off = (((by * 4 + ly) * width) + (bx * 4 + lx)) * 4;
            if let Some(px) = bgra.get(off..off + 4) {
                b[i] = px[0] as i32;
                g[i] = px[1] as i32;
                r[i] = px[2] as i32;
                a[i] = px[3] as i32;
            }
        }
    }

    let a0 = a.iter().copied().max().unwrap_or(0);
    let a1 = a.iter().copied().min().unwrap_or(0);
    let span = (a0 - a1).max(1);
    let mut a_bits: u64 = 0;
    if a0 != a1 {
        for (i, &av) in a.iter().enumerate() {
            let level = ((a0 - av) * 14 + span) / (2 * span);
            let idx = if level == 0 {
                0u64
            } else if level == 7 {
                1
            } else {
                (level + 1) as u64
            };
            a_bits |= idx << (3 * i);
        }
    }

    let mut high = [-1i32; 3];
    let mut low = [256i32; 3];
    let mut any_shown = false;
    for i in 0..16 {
        if a[i] > 0 {
            any_shown = true;
            let px = [r[i], g[i], b[i]];
            for ch in 0..3 {
                high[ch] = high[ch].max(px[ch]);
                low[ch] = low[ch].min(px[ch]);
            }
        }
    }
    if !any_shown {
        high = [0, 0, 0];
        low = [0, 0, 0];
    }

    let mut c0 = to_565(high);
    let mut c1 = to_565(low);
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    let e0 = from_565(c0);
    let e1 = from_565(c1);
    let axis = [e0[0] - e1[0], e0[1] - e1[1], e0[2] - e1[2]];
    let length = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).max(1);
    let mut c_bits: u32 = 0;
    if c0 != c1 {
        for i in 0..16 {
            let along =
                (r[i] - e1[0]) * axis[0] + (g[i] - e1[1]) * axis[1] + (b[i] - e1[2]) * axis[2];
            let step = ((along * 6 + length) / (2 * length)).clamp(0, 3);
            let idx: u32 = match step {
                0 => 1,
                1 => 3,
                2 => 2,
                _ => 0,
            };
            c_bits |= idx << (2 * i);
        }
    }

    out.push(a0 as u8);
    out.push(a1 as u8);
    for k in 0..6 {
        out.push(((a_bits >> (8 * k)) & 0xff) as u8);
    }
    out.push((c0 & 0xff) as u8);
    out.push(((c0 >> 8) & 0xff) as u8);
    out.push((c1 & 0xff) as u8);
    out.push(((c1 >> 8) & 0xff) as u8);
    for k in 0..4 {
        out.push(((c_bits >> (8 * k)) & 0xff) as u8);
    }
}

pub fn encode_dxt5(bgra: &[u8], width: u32, height: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let blocks_x = w / 4;
    let blocks_y = h / 4;
    let mut out = Vec::with_capacity(blocks_x * blocks_y * 16);
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            encode_block(bgra, w, bx, by, &mut out);
        }
    }
    out
}

pub fn bgra_tex_as_dxt5(tex: &[u8]) -> Option<Vec<u8>> {
    let info = tex_info(tex)?;
    let w = info.width;
    let h = info.height;
    if info.format != TEX_BGRA8 || info.has_mipmaps || w == 0 || h == 0 || w % 4 != 0 || h % 4 != 0
    {
        return None;
    }
    let body_len = (w as usize) * (h as usize) * 4;
    if tex.len() != TEX_HEADER + body_len {
        return None;
    }
    let mut out = tex[..TEX_HEADER].to_vec();
    out[9] = TEX_DXT5;
    out.extend_from_slice(&encode_dxt5(&tex[TEX_HEADER..], w, h));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bgra_tex(width: u16, height: u16, pixel: [u8; 4]) -> Vec<u8> {
        let mut t = Vec::new();
        t.extend_from_slice(b"TEX\x00");
        t.extend_from_slice(&width.to_le_bytes());
        t.extend_from_slice(&height.to_le_bytes());
        t.push(0);
        t.push(TEX_BGRA8);
        t.push(0);
        t.push(0);
        for _ in 0..(width as usize * height as usize) {
            t.extend_from_slice(&pixel);
        }
        t
    }

    #[test]
    fn encode_output_size_is_one_dxt5_block_per_4x4() {
        let bgra = vec![0u8; 8 * 8 * 4];
        let out = encode_dxt5(&bgra, 8, 8);
        assert_eq!(out.len(), (8 / 4) * (8 / 4) * 16);
    }

    #[test]
    fn encode_larger_output_size() {
        let bgra = vec![127u8; 64 * 32 * 4];
        let out = encode_dxt5(&bgra, 64, 32);
        assert_eq!(out.len(), (64 / 4) * (32 / 4) * 16);
    }

    #[test]
    fn solid_opaque_block_round_trips_endpoints() {
        let bgra = {
            let mut v = Vec::new();
            for _ in 0..16 {
                v.extend_from_slice(&[0x20, 0x40, 0x80, 0xff]);
            }
            v
        };
        let out = encode_dxt5(&bgra, 4, 4);
        assert_eq!(out.len(), 16);
        assert_eq!(out[0], 0xff);
        assert_eq!(out[1], 0xff);
    }

    #[test]
    fn bgra_tex_without_mipmaps_becomes_dxt5() {
        let tex = bgra_tex(4, 4, [10, 20, 30, 255]);
        let out = bgra_tex_as_dxt5(&tex).expect("convertible");
        assert_eq!(out.len(), TEX_HEADER + 16);
        assert_eq!(out[9], TEX_DXT5);
        assert_eq!(&out[0..4], b"TEX\x00");
    }

    #[test]
    fn rejects_non_bgra_and_mipmapped() {
        let mut mip = bgra_tex(4, 4, [0, 0, 0, 0]);
        mip[11] = 1;
        assert!(bgra_tex_as_dxt5(&mip).is_none());
        let mut odd = bgra_tex(4, 4, [0, 0, 0, 0]);
        odd[9] = TEX_DXT5;
        assert!(bgra_tex_as_dxt5(&odd).is_none());
        assert!(bgra_tex_as_dxt5(b"not a tex").is_none());
    }

    #[test]
    fn rejects_dimensions_not_multiple_of_four() {
        let tex = bgra_tex(6, 4, [0, 0, 0, 0]);
        assert!(bgra_tex_as_dxt5(&tex).is_none());
    }
}
