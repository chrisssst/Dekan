const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
const SKIPPABLE_MIN: u32 = 0x184D_2A50;
const SKIPPABLE_MAX: u32 = 0x184D_2A5F;
const DID_SIZES: [usize; 4] = [0, 1, 2, 4];
const FCS_SIZES: [usize; 4] = [0, 2, 4, 8];
const RESERVED_DESCRIPTOR_BIT: u8 = 0x08;
const SINGLE_SEGMENT_BIT: u8 = 0x20;
const CONTENT_CHECKSUM_BIT: u8 = 0x04;

#[must_use]
pub fn zstd_frame_end(chunk: &[u8]) -> Option<usize> {
    let n = chunk.len();
    if n < 6 || chunk.get(..4)? != ZSTD_MAGIC {
        return None;
    }
    let descriptor = *chunk.get(4)?;
    if descriptor & RESERVED_DESCRIPTOR_BIT != 0 {
        return None;
    }
    let single_segment = descriptor & SINGLE_SEGMENT_BIT != 0;
    let mut at = 5 + usize::from(!single_segment) + DID_SIZES[usize::from(descriptor & 3)];
    at += match descriptor >> 6 {
        0 => usize::from(single_segment),
        other => FCS_SIZES[usize::from(other)],
    };
    loop {
        let header = u32::from(*chunk.get(at)?)
            | u32::from(*chunk.get(at + 1)?) << 8
            | u32::from(*chunk.get(at + 2)?) << 16;
        let kind = header >> 1 & 3;
        if kind == 3 {
            return None;
        }
        let size = if kind == 1 { 1 } else { header >> 3 };
        at = at
            .checked_add(3)?
            .checked_add(usize::try_from(size).ok()?)?;
        if header & 1 == 1 {
            break;
        }
    }
    if descriptor & CONTENT_CHECKSUM_BIT != 0 {
        at = at.checked_add(4)?;
    }
    (at <= n).then_some(at)
}

#[must_use]
pub fn holds_patch(chunk: &[u8]) -> bool {
    let Some(end) = zstd_frame_end(chunk) else {
        return false;
    };
    let Some(magic) = chunk.get(end..end + 4) else {
        return false;
    };
    if chunk.len() - end < 8 {
        return false;
    }
    let value = u32::from_le_bytes([magic[0], magic[1], magic[2], magic[3]]);
    (SKIPPABLE_MIN..=SKIPPABLE_MAX).contains(&value)
}

#[cfg(test)]
mod tests;
