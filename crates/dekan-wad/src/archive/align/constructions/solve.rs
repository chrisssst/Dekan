use super::super::SECRET;
use super::super::xxh3::{
    PRIME64_1, acc_512, acc_init, accumulate_blocks, inv_avalanche, inv_scramble_lane, le64,
    mul128_fold64, put_le64, scramble, scramble_lane, target_mix, write_window,
};
use super::{Construction, SolveError, block_s0, choose_construction, tail_plan};

fn solve_tail(
    acc: &mut [u64; 8],
    buf: &mut [u8],
    total_len: usize,
    target_hash: u64,
    nb_blocks: usize,
    last_start: usize,
    plan: (usize, usize),
) {
    let (s0, s1) = plan;
    accumulate_blocks(acc, buf, 0, nb_blocks);

    let nb_stripes = ((total_len - 1) - last_start) / 64;
    for s in 0..nb_stripes {
        let start_lane = if s == s0 || s == s1 { 2 } else { 0 };
        acc_512(
            acc,
            &buf[last_start + s * 64..],
            &SECRET[s * 8..],
            start_lane,
        );
    }
    acc_512(acc, &buf[total_len - 64..], &SECRET[121..185], 0);

    let target_mix0 = target_mix(target_hash, total_len, acc);
    let k0 = le64(SECRET, 11);
    let k1 = le64(SECRET, 19);
    let want_acc0 = target_mix0 ^ k0;
    let want_acc1 = 1u64 ^ k1;
    let want_d0 = want_acc0.wrapping_sub(acc[0]);
    let want_d1 = want_acc1.wrapping_sub(acc[1]);

    let k0_a = le64(SECRET, 8 * s0);
    let k1_a = le64(SECRET, 8 * s0 + 8);
    let k0_b = le64(SECRET, 8 * s1);
    let k1_b = le64(SECRET, 8 * s1 + 8);
    write_window(
        buf,
        last_start + s0 * 64,
        last_start + s1 * 64,
        want_d0,
        want_d1,
        k0_a,
        k1_a,
        k0_b,
        k1_b,
    );
}

fn solve_block(
    acc: &mut [u64; 8],
    buf: &mut [u8],
    total_len: usize,
    target_hash: u64,
    nb_blocks: usize,
    last_start: usize,
    prefix_len: usize,
) -> Result<(), SolveError> {
    let base = (nb_blocks - 1) * 1024;
    let s0 = block_s0(nb_blocks, prefix_len);
    if s0 + 1 >= 16 {
        return Err(SolveError::PrefixTooDeep);
    }
    let s1 = s0 + 1;

    accumulate_blocks(acc, buf, 0, nb_blocks - 1);
    let bb = (nb_blocks - 1) * 1024;
    for s in 0..16 {
        let start_lane = if s == s0 || s == s1 { 2 } else { 0 };
        acc_512(acc, &buf[bb + s * 64..], &SECRET[s * 8..], start_lane);
    }
    let pre = *acc;
    scramble(acc, &SECRET[128..192]);

    let nb_stripes = ((total_len - 1) - last_start) / 64;
    for s in 0..nb_stripes {
        acc_512(acc, &buf[last_start + s * 64..], &SECRET[s * 8..], 0);
    }
    acc_512(acc, &buf[total_len - 64..], &SECRET[121..185], 0);

    let target_mix0 = target_mix(target_hash, total_len, acc);
    let k0 = le64(SECRET, 11);
    let k1 = le64(SECRET, 19);
    let want_acc0 = target_mix0 ^ k0;
    let want_acc1 = 1u64 ^ k1;

    let sk0 = le64(SECRET, 128);
    let sk1 = le64(SECRET, 136);
    let d0 = want_acc0.wrapping_sub(acc[0]);
    let d1 = want_acc1.wrapping_sub(acc[1]);
    let pre0 = inv_scramble_lane(scramble_lane(pre[0], sk0).wrapping_add(d0), sk0);
    let pre1 = inv_scramble_lane(scramble_lane(pre[1], sk1).wrapping_add(d1), sk1);
    let delta0 = pre0.wrapping_sub(pre[0]);
    let delta1 = pre1.wrapping_sub(pre[1]);

    let k0_a = le64(SECRET, 8 * s0);
    let k1_a = le64(SECRET, 8 * s0 + 8);
    let k0_b = le64(SECRET, 8 * s1);
    let k1_b = le64(SECRET, 8 * s1 + 8);
    write_window(
        buf,
        base + s0 * 64,
        base + s1 * 64,
        delta0,
        delta1,
        k0_a,
        k1_a,
        k0_b,
        k1_b,
    );
    Ok(())
}

fn solve_last32(
    acc: &mut [u64; 8],
    buf: &mut [u8],
    total_len: usize,
    target_hash: u64,
    nb_blocks: usize,
    last_start: usize,
) {
    accumulate_blocks(acc, buf, 0, nb_blocks);

    let nb_stripes = ((total_len - 1) - last_start) / 64;
    for s in 0..nb_stripes {
        acc_512(acc, &buf[last_start + s * 64..], &SECRET[s * 8..], 0);
    }

    let off = total_len - 64;
    let sec = &SECRET[121..185];
    for i in 0..4 {
        let dv = le64(buf, off + i * 8);
        let sk = le64(sec, i * 8);
        let dk = dv ^ sk;
        acc[i ^ 1] = acc[i ^ 1].wrapping_add(dv);
        acc[i] = acc[i].wrapping_add((dk & 0xFFFF_FFFF).wrapping_mul(dk >> 32));
    }

    let k0 = le64(SECRET, 11);
    let k1 = le64(SECRET, 19);
    let k2 = le64(SECRET, 27);
    let k3 = le64(SECRET, 35);
    let k4 = le64(SECRET, 43);
    let k5 = le64(SECRET, 51);
    let k6 = le64(SECRET, 59);
    let k7 = le64(SECRET, 67);
    let head_mix = mul128_fold64(acc[0] ^ k0, acc[1] ^ k1)
        .wrapping_add(mul128_fold64(acc[2] ^ k2, acc[3] ^ k3));
    let want_sum =
        inv_avalanche(target_hash).wrapping_sub((total_len as u64).wrapping_mul(PRIME64_1));
    let want_45_67 = want_sum.wrapping_sub(head_mix);

    let sk4 = le64(sec, 32);
    let sk5 = le64(sec, 40);
    let sk6 = le64(sec, 48);
    let sk7 = le64(sec, 56);
    let dv4 = (1u64 ^ k5).wrapping_sub(acc[5]);
    let dv6 = ((1u64 << 32) ^ k7).wrapping_sub(acc[7]);

    let d4 = dv4 ^ sk4;
    let d6 = dv6 ^ sk6;
    let sk5_lo = sk5 & 0xFFFF_FFFF;
    let sk7_lo = sk7 & 0xFFFF_FFFF;
    let acc4_base = acc[4]
        .wrapping_add(sk5_lo)
        .wrapping_add((d4 & 0xFFFF_FFFF).wrapping_mul(d4 >> 32));
    let acc6_base = acc[6]
        .wrapping_add(sk7_lo)
        .wrapping_add((d6 & 0xFFFF_FFFF).wrapping_mul(d6 >> 32));

    let x6_lo = (acc6_base ^ k6) & 0xFFFF_FFFF;
    let m45_lo = (acc4_base ^ k4) & 0xFFFF_FFFF;
    let want_m67_lo = want_45_67.wrapping_sub(m45_lo) & 0xFFFF_FFFF;
    let dv7_hi = (want_m67_lo ^ (k6 >> 32)).wrapping_sub(acc6_base >> 32) & 0xFFFF_FFFF;
    let mix67 = (x6_lo << 32) | want_m67_lo;

    let want_m45 = want_45_67.wrapping_sub(mix67);
    let want_acc4_hi = (want_m45 ^ k4) >> 32;
    let dv5_hi = want_acc4_hi.wrapping_sub(acc4_base >> 32) & 0xFFFF_FFFF;

    let dv5 = (dv5_hi << 32) | sk5_lo;
    let dv7 = (dv7_hi << 32) | sk7_lo;
    put_le64(buf, off + 32, dv4);
    put_le64(buf, off + 40, dv5);
    put_le64(buf, off + 48, dv6);
    put_le64(buf, off + 56, dv7);
}

pub fn solve_xxh3_64_suffix(
    prefix: &[u8],
    total_len: usize,
    target_hash: u64,
    filler: &[u8],
) -> Result<Vec<u8>, SolveError> {
    if total_len <= 240 {
        return Err(SolveError::TooShort(total_len));
    }
    if prefix.len() + filler.len() != total_len {
        return Err(SolveError::FillerLength {
            prefix: prefix.len(),
            filler: filler.len(),
            total: total_len,
        });
    }
    let nb_blocks = (total_len - 1) / 1024;
    let last_start = nb_blocks * 1024;

    let mut buf = Vec::with_capacity(total_len);
    buf.extend_from_slice(prefix);
    buf.extend_from_slice(filler);

    let mut acc = acc_init();
    match choose_construction(prefix.len(), total_len) {
        Some(Construction::Tail) => {
            let plan =
                tail_plan(total_len, last_start, prefix.len()).ok_or(SolveError::NoWindow {
                    prefix: prefix.len(),
                    total: total_len,
                })?;
            solve_tail(
                &mut acc,
                &mut buf,
                total_len,
                target_hash,
                nb_blocks,
                last_start,
                plan,
            );
        }
        Some(Construction::Block) => {
            solve_block(
                &mut acc,
                &mut buf,
                total_len,
                target_hash,
                nb_blocks,
                last_start,
                prefix.len(),
            )?;
        }
        Some(Construction::Last32) => {
            solve_last32(
                &mut acc,
                &mut buf,
                total_len,
                target_hash,
                nb_blocks,
                last_start,
            );
        }
        None => {
            return Err(SolveError::NoWindow {
                prefix: prefix.len(),
                total: total_len,
            });
        }
    }
    Ok(buf)
}

pub fn solve_xxh3_64_at_block(
    buf: &[u8],
    target_hash: u64,
    solve_block_idx: usize,
) -> Result<Vec<u8>, SolveError> {
    let total_len = buf.len();
    let nb_blocks = (total_len - 1) / 1024;
    let last_start = nb_blocks * 1024;
    if solve_block_idx >= nb_blocks {
        return Err(SolveError::BlockOutOfRange {
            block: solve_block_idx,
            blocks: nb_blocks,
        });
    }
    let mut out = buf.to_vec();

    let mut acc = acc_init();
    accumulate_blocks(&mut acc, &out, 0, solve_block_idx);

    let base = solve_block_idx * 1024;
    for s in 0..16 {
        let start_lane = if s < 2 { 2 } else { 0 };
        acc_512(
            &mut acc,
            &out[base + s * 64..],
            &SECRET[s * 8..],
            start_lane,
        );
    }
    let pre_solve = acc;
    scramble(&mut acc, &SECRET[128..192]);

    let mut block_deltas: Vec<(u64, u64)> = Vec::new();
    for block in (solve_block_idx + 1)..nb_blocks {
        let mut d = [0u64; 8];
        let bb = block * 1024;
        for s in 0..16 {
            acc_512(&mut d, &out[bb + s * 64..], &SECRET[s * 8..], 0);
        }
        for i in 0..8 {
            acc[i] = acc[i].wrapping_add(d[i]);
        }
        block_deltas.push((d[0], d[1]));
        scramble(&mut acc, &SECRET[128..192]);
    }

    let mut tail_d = [0u64; 8];
    let nb_stripes = ((total_len - 1) - last_start) / 64;
    for s in 0..nb_stripes {
        acc_512(
            &mut tail_d,
            &out[last_start + s * 64..],
            &SECRET[s * 8..],
            0,
        );
    }
    acc_512(&mut tail_d, &out[total_len - 64..], &SECRET[121..185], 0);
    for i in 0..8 {
        acc[i] = acc[i].wrapping_add(tail_d[i]);
    }

    let target_mix0 = target_mix(target_hash, total_len, &acc);
    let k0 = le64(SECRET, 11);
    let k1 = le64(SECRET, 19);
    let mut w0 = (target_mix0 ^ k0).wrapping_sub(tail_d[0]);
    let mut w1 = (1u64 ^ k1).wrapping_sub(tail_d[1]);
    let sk0 = le64(SECRET, 128);
    let sk1 = le64(SECRET, 136);
    for (d0, d1) in block_deltas.iter().rev() {
        w0 = inv_scramble_lane(w0, sk0).wrapping_sub(*d0);
        w1 = inv_scramble_lane(w1, sk1).wrapping_sub(*d1);
    }
    w0 = inv_scramble_lane(w0, sk0);
    w1 = inv_scramble_lane(w1, sk1);

    let delta0 = w0.wrapping_sub(pre_solve[0]);
    let delta1 = w1.wrapping_sub(pre_solve[1]);
    let k0_a = le64(SECRET, 0);
    let k1_a = le64(SECRET, 8);
    let k0_b = le64(SECRET, 8);
    let k1_b = le64(SECRET, 16);
    write_window(
        &mut out,
        base,
        base + 64,
        delta0,
        delta1,
        k0_a,
        k1_a,
        k0_b,
        k1_b,
    );
    Ok(out)
}
