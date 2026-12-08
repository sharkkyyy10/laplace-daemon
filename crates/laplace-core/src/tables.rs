//! Integer lookup tables: the logistic `squash`, its inverse `stretch`, and the cost in bits
//! of an event of a given probability. All are built by `const fn` from integer constants,
//! so they are identical on every platform and cost nothing at run time.
//!
//! Conventions: probabilities are 12-bit (`0..=4095` means `p / 4096`), and the logistic
//! domain is fixed point with 8 fractional bits, clamped to `-2047..=2047` (about ±8 nats).

/// Logistic function in fixed point: `4096 / (1 + e^(-d / 256))`, clamped to `0..=4095`.
///
/// Interpolates a 33-point integer table, so the result is exact and platform independent.
pub const fn squash(d: i32) -> i32 {
    const T: [i32; 33] = [
        1, 2, 3, 6, 10, 16, 27, 45, 73, 120, 194, 310, 488, 747, 1101, 1546, 2047, 2549, 2994,
        3348, 3607, 3785, 3901, 3975, 4022, 4050, 4068, 4079, 4085, 4089, 4092, 4093, 4094,
    ];
    if d > 2047 {
        return 4095;
    }
    if d < -2047 {
        return 0;
    }
    let w = d & 127;
    let i = ((d >> 7) + 16) as usize;
    (T[i] * (128 - w) + T[i + 1] * w + 64) >> 7
}

const fn build_stretch() -> [i16; 4096] {
    let mut t = [0i16; 4096];
    let mut pi: i32 = 0;
    let mut x: i32 = -2047;
    while x <= 2047 {
        let v = squash(x);
        let mut i = pi;
        while i <= v {
            t[i as usize] = x as i16;
            i += 1;
        }
        pi = v + 1;
        x += 1;
    }
    let mut i = pi;
    while i < 4096 {
        t[i as usize] = 2047;
        i += 1;
    }
    t
}

static STRETCH: [i16; 4096] = build_stretch();

/// Inverse of [`squash`]: `256 * ln(p / (1 - p))` for a 12-bit probability, `-2047..=2047`.
#[inline]
pub fn stretch(p: u32) -> i32 {
    i32::from(STRETCH[(p & 4095) as usize])
}

/// `log2(x)` in Q16 fixed point for `x >= 1`, rounded to nearest.
pub const fn log2_q16(x: u32) -> u32 {
    if x == 0 {
        return 0;
    }
    let ip = 31 - x.leading_zeros();
    // Normalise x into [1, 2) with 32 fractional bits, then square repeatedly: each squaring
    // that overflows 2.0 contributes one more fractional bit of the logarithm.
    let mut y: u64 = ((x as u64) << 32) >> ip;
    let mut frac: u32 = 0;
    let mut i = 0;
    while i < 20 {
        y = ((y as u128 * y as u128) >> 32) as u64;
        frac <<= 1;
        if y >= 1u64 << 33 {
            y >>= 1;
            frac |= 1;
        }
        i += 1;
    }
    (ip << 16) + ((frac + 8) >> 4)
}

const fn build_cost() -> [u32; 4096] {
    let mut t = [0u32; 4096];
    let mut p = 1;
    while p < 4096 {
        t[p] = (12 << 16) - log2_q16(p as u32);
        p += 1;
    }
    t[0] = t[1];
    t
}

static COST: [u32; 4096] = build_cost();

/// Fractional bits in a [`cost`] value: costs are in units of `2^-16` bit.
pub const COST_SHIFT: u32 = 16;

/// Cost in Q16 bits of an event whose probability was `p / 4096` (`p` in `1..=4095`).
#[inline]
pub fn cost(p: u32) -> u32 {
    COST[(p & 4095) as usize]
}

/// Cost in Q16 bits of coding `bit` when the model said `P(1) = p1 / 4096`.
#[inline]
pub fn bit_cost(bit: u32, p1: u32) -> u32 {
    if bit != 0 { cost(p1) } else { cost(4096 - p1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squash_is_monotone_and_centred() {
        assert_eq!(squash(0), 2047);
        assert_eq!(squash(-5000), 0);
        assert_eq!(squash(5000), 4095);
        for d in -2047..2047 {
            assert!(squash(d) <= squash(d + 1));
        }
    }

    #[test]
    fn stretch_inverts_squash() {
        for p in 1..4095u32 {
            let back = squash(stretch(p));
            assert!((back - p as i32).abs() <= 40, "p={p} back={back}");
        }
        assert!(stretch(1) < -1500 && stretch(4094) > 1500);
        for p in 0..4095u32 {
            assert!(stretch(p) <= stretch(p + 1));
        }
    }

    #[test]
    fn log2_matches_powers_of_two_and_known_values() {
        for k in 0..31 {
            assert_eq!(log2_q16(1 << k), k << 16);
        }
        // log2(3) = 1.5849625 -> 103872.4 in Q16
        assert!((i64::from(log2_q16(3)) - 103_872).abs() <= 1);
        // log2(10) = 3.3219281 -> 217706.7
        assert!((i64::from(log2_q16(10)) - 217_707).abs() <= 1);
    }

    #[test]
    fn costs_are_sensible() {
        assert_eq!(cost(2048), 1 << 16);
        assert_eq!(cost(1024), 2 << 16);
        assert_eq!(bit_cost(1, 2048), bit_cost(0, 2048));
        assert!(cost(1) > 11 << 16);
    }
}
