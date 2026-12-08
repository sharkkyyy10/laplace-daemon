//! The bit predictor shared by encoder and decoder.
//!
//! Each byte is coded as 8 binary decisions, most significant bit first. `c0` is the partial
//! byte with a leading 1 bit (`1..=255`), which is the context for the next decision.

use alloc::vec;
use alloc::vec::Vec;

use crate::counter;

/// Model configuration. `level` changes table sizes only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Compression level, `1..=3`.
    pub level: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self { level: 3 }
    }
}

impl Config {
    /// A configuration for `level` (clamped to `1..=3`).
    pub fn new(level: u8) -> Self {
        Self {
            level: level.clamp(1, 3),
        }
    }
}

/// Predicts the next bit and learns from the actual one.
#[derive(Clone, Debug)]
pub struct Predictor {
    /// Order-0 counters indexed by the partial byte.
    order0: Vec<u16>,
    /// Partial byte with a leading 1.
    c0: u32,
    /// Cached prediction for the next bit.
    pr: u32,
}

impl Predictor {
    /// A fresh predictor; encoder and decoder must use the same configuration.
    pub fn new(_cfg: Config) -> Self {
        Self {
            order0: vec![counter::FRESH; 256],
            c0: 1,
            pr: 2048,
        }
    }

    /// `P(next bit = 1)` as a 12-bit probability in `1..=4095`.
    #[inline]
    pub fn p(&self) -> u32 {
        self.pr
    }

    /// Learn from `bit` and prepare the next prediction.
    #[inline]
    pub fn update(&mut self, bit: u32) {
        counter::update(&mut self.order0[self.c0 as usize], bit, 15);
        self.advance(bit);
    }

    /// Advance the context by `bit` without learning (used to score text against a frozen
    /// model).
    #[inline]
    pub fn advance(&mut self, bit: u32) {
        self.c0 = (self.c0 << 1) | bit;
        if self.c0 >= 256 {
            self.c0 = 1;
        }
        self.pr = counter::p(self.order0[self.c0 as usize]).clamp(1, 4095);
    }
}
