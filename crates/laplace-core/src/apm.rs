//! Adaptive probability maps (secondary symbol estimation): refine a probability given a
//! small context by interpolating between 33 learned points along the stretched axis.

use alloc::vec::Vec;

use crate::tables::{squash, stretch};

/// One adaptive probability map with `contexts` rows of 33 interpolation points.
#[derive(Clone, Debug)]
pub struct Apm {
    /// Points as 16-bit probabilities (`p12 * 16`).
    t: Vec<u16>,
    /// Index of the point nearest to the last query, updated on learning.
    index: usize,
}

impl Apm {
    /// A map with `contexts` rows, each initialised to the identity.
    pub fn new(contexts: usize) -> Self {
        let mut t = Vec::with_capacity(contexts * 33);
        for _ in 0..contexts {
            for j in 0..33i32 {
                t.push((squash((j - 16) * 128) * 16) as u16);
            }
        }
        Self { t, index: 0 }
    }

    /// Refine 12-bit `pr` in context `cx` (`cx < contexts`).
    #[inline]
    pub fn refine(&mut self, pr: u32, cx: usize) -> u32 {
        let s = (stretch(pr) + 2048) as u32; // 1..=4095
        let lo = (s >> 7) as usize;
        let w = s & 127;
        let row = cx * 33 + lo;
        self.index = row + usize::from(w >= 64);
        let a = u32::from(self.t[row]);
        let b = u32::from(self.t[row + 1]);
        (a * (128 - w) + b * w) >> 11
    }

    /// Move the point used by the last [`Apm::refine`] towards `bit` at rate `2^-rate`.
    #[inline]
    pub fn learn(&mut self, bit: u32, rate: u32) {
        let g = ((bit << 16) + (bit << rate)) as i32 - 2 * bit as i32;
        let v = i32::from(self.t[self.index]);
        self.t[self.index] = (v + ((g - v) >> rate)).clamp(0, 65_535) as u16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_near_identity_and_learns() {
        let mut a = Apm::new(2);
        for p in [100u32, 1000, 2048, 3000, 4000] {
            let r = a.refine(p, 1);
            assert!((r as i32 - p as i32).abs() < 60, "p={p} r={r}");
        }
        for _ in 0..200 {
            a.refine(2048, 0);
            a.learn(1, 6);
        }
        assert!(a.refine(2048, 0) > 3500);
        assert!((a.refine(2048, 1) as i32 - 2048).abs() < 60);
    }
}
