use super::SECRET;

pub const PRIME32_1: u64 = 0x9E37_79B1;
pub const PRIME32_2: u64 = 0x85EB_CA77;
pub const PRIME32_3: u64 = 0xC2B2_AE3D;
pub const PRIME64_1: u64 = 0x9E37_79B1_85EB_CA87;
pub const PRIME64_2: u64 = 0xC2B2_AE3D_27D4_EB4F;
pub const PRIME64_3: u64 = 0x1656_67B1_9E37_79F9;
pub const PRIME64_4: u64 = 0x85EB_CA77_C2B2_AE63;
pub const PRIME64_5: u64 = 0x27D4_EB2F_1656_67C5;

pub const AVALANCHE_PRIME: u64 = 0x1656_6791_9E37_79F9;

const fn inv_u64(a: u64) -> u64 {
    let mut x = a.wrapping_mul(3) ^ 2;
    let mut i = 0;
    while i < 5 {
        x = x.wrapping_mul(2u64.wrapping_sub(a.wrapping_mul(x)));
        i += 1;
    }
    x
}

pub const INV_AVALANCHE_PRIME: u64 = inv_u64(AVALANCHE_PRIME);
pub const INV_PRIME32_1: u64 = inv_u64(PRIME32_1);

pub fn le64(data: &[u8], off: usize) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&data[off..off + 8]);
    u64::from_le_bytes(b)
}

fn put64(data: &mut [u8], off: usize, value: u64) {
    data[off..off + 8].copy_from_slice(&value.to_le_bytes());
}

pub fn acc_init() -> [u64; 8] {
    [
        PRIME32_3, PRIME64_1, PRIME64_2, PRIME64_3, PRIME64_4, PRIME32_2, PRIME64_5, PRIME32_1,
    ]
}

pub fn acc_512(acc: &mut [u64; 8], data: &[u8], sec: &[u8], start_lane: usize) {
    for i in start_lane..8 {
        let dv = le64(data, i * 8);
        let sk = le64(sec, i * 8);
        let dk = dv ^ sk;
        acc[i ^ 1] = acc[i ^ 1].wrapping_add(dv);
        acc[i] = acc[i].wrapping_add((dk & 0xFFFF_FFFF).wrapping_mul(dk >> 32));
    }
}

pub fn scramble(acc: &mut [u64; 8], sec: &[u8]) {
    for (i, lane) in acc.iter_mut().enumerate() {
        let sk = le64(sec, i * 8);
        *lane ^= *lane >> 47;
        *lane ^= sk;
        *lane = lane.wrapping_mul(PRIME32_1);
    }
}

pub fn accumulate_blocks(acc: &mut [u64; 8], buf: &[u8], first: usize, last: usize) {
    let mut block = first;
    while block < last {
        let base = block * 1024;
        for s in 0..16 {
            acc_512(acc, &buf[base + s * 64..], &SECRET[s * 8..], 0);
        }
        scramble(acc, &SECRET[128..192]);
        block += 1;
    }
}

pub fn scramble_lane(mut x: u64, sk: u64) -> u64 {
    x ^= x >> 47;
    x ^= sk;
    x.wrapping_mul(PRIME32_1)
}

pub fn inv_scramble_lane(mut x: u64, sk: u64) -> u64 {
    x = x.wrapping_mul(INV_PRIME32_1);
    x ^= sk;
    x ^ (x >> 47)
}

pub fn inv_avalanche(out: u64) -> u64 {
    let h2 = out ^ (out >> 32);
    let h1 = h2.wrapping_mul(INV_AVALANCHE_PRIME);
    h1 ^ (h1 >> 37)
}

pub fn mul128_fold64(a: u64, b: u64) -> u64 {
    let p = (a as u128).wrapping_mul(b as u128);
    (p as u64) ^ ((p >> 64) as u64)
}

pub fn target_mix(target_hash: u64, total_len: usize, acc: &[u64; 8]) -> u64 {
    let target_res = inv_avalanche(target_hash);
    let mut other_mix = (total_len as u64).wrapping_mul(PRIME64_1);
    for i in 1..4 {
        let s0 = le64(SECRET, 11 + i * 16);
        let s1 = le64(SECRET, 11 + i * 16 + 8);
        other_mix = other_mix.wrapping_add(mul128_fold64(acc[2 * i] ^ s0, acc[2 * i + 1] ^ s1));
    }
    target_res.wrapping_sub(other_mix)
}

#[allow(clippy::too_many_arguments)]
pub fn write_window(
    buf: &mut [u8],
    off_a: usize,
    off_b: usize,
    delta0: u64,
    delta1: u64,
    k0_a: u64,
    k1_a: u64,
    k0_b: u64,
    k1_b: u64,
) {
    let t0 = delta0
        .wrapping_sub(k1_a & 0xFFFF_FFFF)
        .wrapping_sub((k1_b >> 32) << 32);
    let d1_a = ((t0 >> 32) << 32) | (k1_a & 0xFFFF_FFFF);
    let d1_b = (k1_b & 0xFFFF_FFFF_0000_0000) | (t0 & 0xFFFF_FFFF);

    let t1 = delta1
        .wrapping_sub(k0_a & 0xFFFF_FFFF)
        .wrapping_sub((k0_b >> 32) << 32);
    let d0_a = ((t1 >> 32) << 32) | (k0_a & 0xFFFF_FFFF);
    let d0_b = (k0_b & 0xFFFF_FFFF_0000_0000) | (t1 & 0xFFFF_FFFF);

    put64(buf, off_a, d0_a);
    put64(buf, off_a + 8, d1_a);
    put64(buf, off_b, d0_b);
    put64(buf, off_b + 8, d1_b);
}

pub fn put_le64(data: &mut [u8], off: usize, value: u64) {
    put64(data, off, value);
}
