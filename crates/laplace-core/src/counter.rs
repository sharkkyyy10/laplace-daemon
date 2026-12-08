//! Adaptive bit counters: a 12-bit probability and a 4-bit confidence count packed in a
//! `u16` (`p << 4 | n`). The adaptation rate is `1 / (n + 1.5)`, so a fresh context learns
//! fast and a well-seen one settles, while the cap on `n` keeps it able to track change.

/// A fresh counter: `P(1) = 1/2`, never seen.
pub const FRESH: u16 = 2048 << 4;

const fn build_rates() -> [i32; 16] {
    let mut t = [0i32; 16];
    let mut n = 0;
    while n < 16 {
        // 65536 / (n + 1.5), rounded.
        let d = 2 * n as i32 + 3;
        t[n] = (131_072 + d / 2) / d;
        n += 1;
    }
    t
}

static RATES: [i32; 16] = build_rates();

/// 12-bit `P(1)` of a counter.
#[inline]
pub fn p(s: u16) -> u32 {
    u32::from(s >> 4)
}

/// How many times the counter has been updated, saturating at 15.
#[inline]
pub fn count(s: u16) -> u32 {
    u32::from(s & 15)
}

/// Move the counter towards `bit`; `limit` (at most 15) caps the confidence count.
#[inline]
pub fn update(s: &mut u16, bit: u32, limit: u16) {
    let n = *s & 15;
    let p = i32::from(*s >> 4);
    let target = if bit != 0 { 4095 } else { 0 };
    let next = p + (((target - p) * RATES[usize::from(n)] + 32_768) >> 16);
    let n2 = if n < limit { n + 1 } else { n };
    *s = ((next.clamp(0, 4095) as u16) << 4) | n2;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_learn_and_stay_in_range() {
        let mut s = FRESH;
        for _ in 0..1000 {
            update(&mut s, 1, 15);
        }
        assert!(p(s) > 4000, "{}", p(s));
        assert_eq!(count(s), 15);
        for _ in 0..1000 {
            update(&mut s, 0, 15);
        }
        assert!(p(s) < 100, "{}", p(s));
    }

    #[test]
    fn first_update_moves_two_thirds_of_the_way() {
        let mut s = FRESH;
        update(&mut s, 1, 15);
        assert_eq!(p(s), 2048 + (2047 * 2 + 1) / 3);
    }
}
