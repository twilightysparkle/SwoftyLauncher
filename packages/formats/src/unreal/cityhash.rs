//! CityHash64 v1.1 (Google, MIT licence), which Unreal uses for package and container ids.

const K0: u64 = 0xc3a5_c85c_97cb_3127;
const K1: u64 = 0xb492_b66f_be98_f273;
const K2: u64 = 0x9ae1_6a3b_2f90_404f;
const KMUL: u64 = 0x9ddf_ea08_eb38_2d69;

fn fetch64(s: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(s[at..at + 8].try_into().expect("8 bytes"))
}

fn fetch32(s: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(s[at..at + 4].try_into().expect("4 bytes")) as u64
}

fn rotate(v: u64, shift: u32) -> u64 {
    v.rotate_right(shift)
}

fn shift_mix(v: u64) -> u64 {
    v ^ (v >> 47)
}

fn hash16(u: u64, v: u64) -> u64 {
    hash16_mul(u, v, KMUL)
}

fn hash16_mul(u: u64, v: u64, mul: u64) -> u64 {
    let mut a = (u ^ v).wrapping_mul(mul);
    a ^= a >> 47;
    let mut b = (v ^ a).wrapping_mul(mul);
    b ^= b >> 47;
    b.wrapping_mul(mul)
}

fn len0to16(s: &[u8]) -> u64 {
    let len = s.len();
    if len >= 8 {
        let mul = K2.wrapping_add(len as u64 * 2);
        let a = fetch64(s, 0).wrapping_add(K2);
        let b = fetch64(s, len - 8);
        let c = rotate(b, 37).wrapping_mul(mul).wrapping_add(a);
        let d = rotate(a, 25).wrapping_add(b).wrapping_mul(mul);
        return hash16_mul(c, d, mul);
    }
    if len >= 4 {
        let mul = K2.wrapping_add(len as u64 * 2);
        let a = fetch32(s, 0);
        return hash16_mul((len as u64).wrapping_add(a << 3), fetch32(s, len - 4), mul);
    }
    if len > 0 {
        let a = s[0] as u32;
        let b = s[len >> 1] as u32;
        let c = s[len - 1] as u32;
        let y = a.wrapping_add(b << 8);
        let z = (len as u32).wrapping_add(c << 2);
        return shift_mix((y as u64).wrapping_mul(K2) ^ (z as u64).wrapping_mul(K0)).wrapping_mul(K2);
    }
    K2
}

fn len17to32(s: &[u8]) -> u64 {
    let len = s.len();
    let mul = K2.wrapping_add(len as u64 * 2);
    let a = fetch64(s, 0).wrapping_mul(K1);
    let b = fetch64(s, 8);
    let c = fetch64(s, len - 8).wrapping_mul(mul);
    let d = fetch64(s, len - 16).wrapping_mul(K2);
    hash16_mul(
        rotate(a.wrapping_add(b), 43)
            .wrapping_add(rotate(c, 30))
            .wrapping_add(d),
        a.wrapping_add(rotate(b.wrapping_add(K2), 18)).wrapping_add(c),
        mul,
    )
}

fn len33to64(s: &[u8]) -> u64 {
    let len = s.len();
    let mul = K2.wrapping_add(len as u64 * 2);
    let a = fetch64(s, 0).wrapping_mul(K2);
    let b = fetch64(s, 8);
    let c = fetch64(s, len - 24);
    let d = fetch64(s, len - 32);
    let e = fetch64(s, 16).wrapping_mul(K2);
    let f = fetch64(s, 24).wrapping_mul(9);
    let g = fetch64(s, len - 8);
    let h = fetch64(s, len - 16).wrapping_mul(mul);
    let u = rotate(a.wrapping_add(g), 43).wrapping_add(rotate(b, 30).wrapping_add(c).wrapping_mul(9));
    let v = (a.wrapping_add(g) ^ d).wrapping_add(f).wrapping_add(1);
    let w = u.wrapping_add(v).wrapping_mul(mul).swap_bytes().wrapping_add(h);
    let x = rotate(e.wrapping_add(f), 42).wrapping_add(c);
    let y = v
        .wrapping_add(w)
        .wrapping_mul(mul)
        .swap_bytes()
        .wrapping_add(g)
        .wrapping_mul(mul);
    let z = e.wrapping_add(f).wrapping_add(c);
    let a = x
        .wrapping_add(z)
        .wrapping_mul(mul)
        .wrapping_add(y)
        .swap_bytes()
        .wrapping_add(b);
    let b = shift_mix(
        z.wrapping_add(a)
            .wrapping_mul(mul)
            .wrapping_add(d)
            .wrapping_add(h),
    )
    .wrapping_mul(mul);
    b.wrapping_add(x)
}

fn weak32(s: &[u8], at: usize, a: u64, b: u64) -> (u64, u64) {
    let (w, x, y, z) = (
        fetch64(s, at),
        fetch64(s, at + 8),
        fetch64(s, at + 16),
        fetch64(s, at + 24),
    );
    let mut a = a.wrapping_add(w);
    let mut b = rotate(b.wrapping_add(a).wrapping_add(z), 21);
    let c = a;
    a = a.wrapping_add(x).wrapping_add(y);
    b = b.wrapping_add(rotate(a, 44));
    (a.wrapping_add(z), b.wrapping_add(c))
}

pub fn city_hash64(s: &[u8]) -> u64 {
    let len = s.len();
    if len <= 16 {
        return len0to16(s);
    }
    if len <= 32 {
        return len17to32(s);
    }
    if len <= 64 {
        return len33to64(s);
    }
    let mut x = fetch64(s, len - 40);
    let mut y = fetch64(s, len - 16).wrapping_add(fetch64(s, len - 56));
    let mut z = hash16(
        fetch64(s, len - 48).wrapping_add(len as u64),
        fetch64(s, len - 24),
    );
    let mut v = weak32(s, len - 64, len as u64, z);
    let mut w = weak32(s, len - 32, y.wrapping_add(K1), x);
    x = x.wrapping_mul(K1).wrapping_add(fetch64(s, 0));
    let mut at = 0;
    let mut left = (len - 1) & !63;
    loop {
        x = rotate(
            x.wrapping_add(y)
                .wrapping_add(v.0)
                .wrapping_add(fetch64(s, at + 8)),
            37,
        )
        .wrapping_mul(K1);
        y = rotate(y.wrapping_add(v.1).wrapping_add(fetch64(s, at + 48)), 42).wrapping_mul(K1);
        x ^= w.1;
        y = y.wrapping_add(v.0).wrapping_add(fetch64(s, at + 40));
        z = rotate(z.wrapping_add(w.0), 33).wrapping_mul(K1);
        v = weak32(s, at, v.1.wrapping_mul(K1), x.wrapping_add(w.0));
        w = weak32(
            s,
            at + 32,
            z.wrapping_add(w.1),
            y.wrapping_add(fetch64(s, at + 16)),
        );
        std::mem::swap(&mut z, &mut x);
        at += 64;
        left -= 64;
        if left == 0 {
            break;
        }
    }
    hash16(
        hash16(v.0, w.0)
            .wrapping_add(shift_mix(y).wrapping_mul(K1))
            .wrapping_add(z),
        hash16(v.1, w.1).wrapping_add(x),
    )
}

/// The id Unreal gives a package or container name: CityHash64 of the lowercased name as UTF-16LE.
pub fn name_id(name: &str) -> u64 {
    let bytes: Vec<u8> = name
        .to_lowercase()
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    city_hash64(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_name_hashes_in_a_cooked_package() {
        let names: &[(&str, u64)] = &[
            ("None", 0x75370f5ba6352dc2),
            ("Class", 0x6bdbb66e823a2bad),
            ("Daytime", 0x0a9578262222121d),
            ("Lvl_Baku", 0x4cc55ede35d0f136),
            ("Lvl_Imola", 0x7b442d2c7d863b7b),
            ("Lvl_Hungaroring", 0x6346e74c049d87ef),
            ("ERaceTrack::Baku", 0x1ee22d692beb32f6),
            ("ERaceTrack::Imola", 0x8a36edc4cee7afb2),
            ("/Script/CoreUObject", 0x040ddb344f8a1052),
            ("ERaceTrack::ERaceTrack_MAX", 0xdc3ab66058b107db),
            ("/Game/Circuits/Baku/Lvl_Baku", 0x74ff7fddc63a72a2),
            ("AutogeneratedRaceTrackDataAsset", 0xa1b44eb48719b786),
            ("/Game/Circuits/Jeddah/Lvl_Jeddah", 0x1889e6b9f6524eea),
            ("/Game/Circuits/Bahrain/Lvl_Bahrain", 0x5c90419eaa161099),
            (
                "/Game/RaceSim/AutogeneratedRaceTrackDataAsset",
                0x0fa4aeb87d747087,
            ),
            (
                "/Game/Circuits/CircuitOfTheAmericas/Lvl_CircuitOfTheAmericas",
                0x3dbecb91624898a7,
            ),
        ];
        assert_eq!(city_hash64(b""), K2);
        for &(name, hash) in names {
            assert_eq!(city_hash64(name.to_lowercase().as_bytes()), hash, "{name}");
        }
    }

    #[test]
    fn matches_the_ids_in_a_cooked_container() {
        assert_eq!(name_id("/Game/Database/Volta"), 0xa2db_ef00_9c63_2949);
        assert_eq!(name_id("/Game/RaceSim/RaceTrackDataAsset"), 0x3c2d_f704_ee5e_bf25);
        assert_eq!(
            name_id("/Game/Circuits/Bahrain/Lvl_Bahrain"),
            0x26e1_d9be_2ef1_9da1
        );
        assert_eq!(
            name_id(
                "/Game/Circuits/Bahrain/CameraCinematics/RaceIntroShots/Cine_Prerace_StartingGrid/Bah_PreRaceStartingGrid_Cam2_SafetyC"
            ),
            0xd442_ea19_9163_4e69
        );
        assert_eq!(name_id("SepangMod_1109_P"), 0x774b_599b_181b_2f18);
    }
}
