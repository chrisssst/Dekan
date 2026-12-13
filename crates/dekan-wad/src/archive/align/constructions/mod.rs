#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Construction {
    Tail,
    Block,
    Last32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SolveError {
    TooShort(usize),
    FillerLength {
        prefix: usize,
        filler: usize,
        total: usize,
    },
    NoWindow {
        prefix: usize,
        total: usize,
    },
    BlockOutOfRange {
        block: usize,
        blocks: usize,
    },
    PrefixTooDeep,
}

impl std::fmt::Display for SolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooShort(n) => {
                write!(f, "chunk of {n} bytes is too short to align (needs > 240)")
            }
            Self::FillerLength {
                prefix,
                filler,
                total,
            } => write!(
                f,
                "prefix ({prefix}) + filler ({filler}) must equal total length ({total})"
            ),
            Self::NoWindow { prefix, total } => {
                write!(
                    f,
                    "no closed-form window fits a {total}-byte chunk with a {prefix}-byte prefix"
                )
            }
            Self::BlockOutOfRange { block, blocks } => {
                write!(
                    f,
                    "solve block {block} out of range (full blocks: {blocks})"
                )
            }
            Self::PrefixTooDeep => {
                write!(
                    f,
                    "prefix reaches too far into the last full block to solve"
                )
            }
        }
    }
}

impl std::error::Error for SolveError {}

fn tail_plan(total_len: usize, last_start: usize, prefix_len: usize) -> Option<(usize, usize)> {
    let nb_stripes = ((total_len - 1) - last_start) / 64;
    let num = prefix_len as i64 - last_start as i64 + 63;
    let s0 = num.div_euclid(64).max(0) as usize;
    let s1 = s0 + 1;
    if s1 >= nb_stripes {
        return None;
    }
    if last_start + s1 * 64 + 16 > total_len - 64 {
        return None;
    }
    Some((s0, s1))
}

fn block_s0(nb_blocks: usize, prefix_len: usize) -> usize {
    let base = (nb_blocks - 1) * 1024;
    let mut s0 = 0usize;
    while base + s0 * 64 < prefix_len {
        s0 += 2;
    }
    s0
}

fn block_ok(total_len: usize, nb_blocks: usize, prefix_len: usize) -> bool {
    if nb_blocks < 1 {
        return false;
    }
    let base = (nb_blocks - 1) * 1024;
    let s0 = block_s0(nb_blocks, prefix_len);
    s0 + 1 < 16 && base + (s0 + 1) * 64 + 16 <= total_len - 64
}

fn last32_ok(total_len: usize, prefix_len: usize) -> bool {
    (total_len - 1) % 64 >= 31 && prefix_len <= total_len - 32
}

#[must_use]
pub fn prefix_budget(csz: usize) -> usize {
    if csz <= 240 {
        return 0;
    }
    let nb_blocks = (csz - 1) / 1024;
    let last_start = nb_blocks * 1024;
    let mut tail = 0;
    if tail_plan(csz, last_start, 1).is_some() {
        let (mut lo, mut hi) = (1usize, csz);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if tail_plan(csz, last_start, mid).is_some() {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        tail = lo;
    }
    let mut block = 0;
    if nb_blocks >= 1 {
        let base = (nb_blocks - 1) * 1024;
        let mut s0 = std::cmp::min(14i64, (csz as i64 - base as i64 - 80) / 64 - 1);
        s0 -= s0.rem_euclid(2);
        if s0 >= 0 {
            block = base + s0 as usize * 64;
        }
    }
    let last32 = if (csz - 1) % 64 >= 31 { csz - 32 } else { 0 };
    tail.max(block).max(last32)
}

#[must_use]
pub fn choose_construction(prefix_len: usize, total_len: usize) -> Option<Construction> {
    if total_len <= 240 {
        return None;
    }
    let nb_blocks = (total_len - 1) / 1024;
    let last_start = nb_blocks * 1024;
    if tail_plan(total_len, last_start, prefix_len).is_some() {
        Some(Construction::Tail)
    } else if block_ok(total_len, nb_blocks, prefix_len) {
        Some(Construction::Block)
    } else if last32_ok(total_len, prefix_len) {
        Some(Construction::Last32)
    } else {
        None
    }
}

mod solve;

pub use solve::{solve_xxh3_64_at_block, solve_xxh3_64_suffix};
