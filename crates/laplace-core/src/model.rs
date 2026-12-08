//! The bit predictor shared by encoder and decoder.
//!
//! Each byte is coded as 8 binary decisions, most significant bit first. Eight context models
//! (orders 0-4 and 6, a word model and a column model) each look up an adaptive counter in a
//! hashed table; a gated logistic mixer combines their stretched predictions in fixed point.
//!
//! Everything is integer arithmetic with explicit widths (`u32`/`i32`/`u64`), never `usize`
//! in hashing, so the same input produces the same predictions on 32- and 64-bit targets.

use alloc::vec;
use alloc::vec::Vec;

use crate::apm::Apm;
use crate::counter;
use crate::tables::{squash, stretch};

/// Number of context models.
pub const MODELS: usize = 8;
/// Mixer inputs: one per model plus a bias.
const INPUTS: usize = MODELS + 1;
/// Mixer learning rate as a right shift of `input * error`.
const MIXER_SHIFT: i32 = 12;
/// Initial mixer weight (16.16 fixed point, 0.3).
const MIXER_INIT: i32 = 19_661;
/// History ring buffer size (bytes) for the column model.
const HISTORY_BITS: u32 = 16;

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

    /// log2 of the number of counters in each context model's table.
    pub fn table_bits(self) -> u32 {
        match self.level {
            1 => 18,
            2 => 20,
            _ => 22,
        }
    }
}

/// Murmur3's 32-bit finaliser: a cheap, well-mixed integer hash.
#[inline]
pub fn fmix32(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

/// Hash of two words.
#[inline]
pub fn hash2(a: u32, b: u32) -> u32 {
    fmix32(a.wrapping_mul(0x9E37_79B1) ^ fmix32(b.wrapping_add(0x7F4A_7C15)))
}

/// One hashed context model: a table of counters grouped in buckets of 16 `u16`.
/// Slot 0 of a bucket is a check word identifying its context; slots 1..=15 form the binary
/// tree of a nibble (partial nibble with a leading 1).
#[derive(Clone, Debug)]
struct ContextModel {
    table: Vec<u16>,
    shift: u32,
    /// Bucket start for the current nibble, if the bucket belongs to the current context.
    base: Option<usize>,
}

impl ContextModel {
    fn new(bits: u32) -> Self {
        Self {
            table: vec![counter::FRESH; 1usize << bits],
            shift: 32 - (bits - 4),
            base: None,
        }
    }

    /// Select the bucket for context hash `h`; claim it (resetting it) when `claim` is set
    /// and it holds another context.
    #[inline]
    fn select(&mut self, h: u32, claim: bool) {
        let x = fmix32(h);
        let base = ((x >> self.shift) as usize) << 4;
        let check = (x & 0xffff) as u16;
        if self.table[base] == check {
            self.base = Some(base);
        } else if claim {
            self.table[base] = check;
            self.table[base + 1..base + 16].fill(counter::FRESH);
            self.base = Some(base);
        } else {
            self.base = None;
        }
    }

    #[inline]
    fn slot(&self, nib: u32) -> Option<u16> {
        self.base.map(|b| self.table[b + nib as usize])
    }

    #[inline]
    fn learn(&mut self, nib: u32, bit: u32) {
        if let Some(b) = self.base {
            counter::update(&mut self.table[b + nib as usize], bit, 15);
        }
    }
}

/// Predicts the next bit and learns from the actual one.
#[derive(Clone, Debug)]
pub struct Predictor {
    models: Vec<ContextModel>,
    hashes: [u32; MODELS],
    inputs: [i32; INPUTS],
    weights: Vec<i32>,
    weight_set: usize,
    /// Mixer output (12-bit), before any refinement.
    pr_mix: i32,
    /// Refinement by the partial byte.
    apm0: Apm,
    /// Refinement by the partial byte and the previous byte.
    apm1: Apm,
    /// Final prediction for the next bit.
    pr: u32,
    /// Partial byte with a leading 1.
    c0: u32,
    /// Partial nibble with a leading 1.
    nib: u32,
    /// Bits of the current byte already coded.
    nbits: u32,
    /// Last four bytes, most recent in the low byte.
    c4: u32,
    /// The four bytes before those.
    c8: u32,
    word: u32,
    prev_word: u32,
    history: Vec<u8>,
    pos: u32,
    line_start: u32,
    prev_line_start: u32,
}

impl Predictor {
    /// A fresh predictor; encoder and decoder must use the same configuration.
    pub fn new(cfg: Config) -> Self {
        let bits = cfg.table_bits();
        let mut p = Self {
            models: (0..MODELS).map(|_| ContextModel::new(bits)).collect(),
            hashes: [0; MODELS],
            inputs: [0; INPUTS],
            weights: vec![MIXER_INIT; 256 * INPUTS],
            weight_set: 0,
            pr_mix: 2048,
            apm0: Apm::new(256),
            apm1: Apm::new(1 << 16),
            pr: 2048,
            c0: 1,
            nib: 1,
            nbits: 0,
            c4: 0,
            c8: 0,
            word: 0,
            prev_word: 0,
            history: vec![0; 1 << HISTORY_BITS],
            pos: 0,
            line_start: 0,
            prev_line_start: 0,
        };
        p.byte_contexts();
        p.select_buckets(true);
        p.predict();
        p
    }

    /// `P(next bit = 1)` as a 12-bit probability in `1..=4095`.
    #[inline]
    pub fn p(&self) -> u32 {
        self.pr
    }

    /// Learn from `bit` and prepare the next prediction.
    #[inline]
    pub fn update(&mut self, bit: u32) {
        self.learn(bit);
        self.step(bit, true);
    }

    /// Advance the context by `bit` without learning anything, so text can be scored against
    /// a frozen model.
    #[inline]
    pub fn advance(&mut self, bit: u32) {
        self.step(bit, false);
    }

    fn learn(&mut self, bit: u32) {
        for m in &mut self.models {
            m.learn(self.nib, bit);
        }
        self.apm0.learn(bit, 7);
        self.apm1.learn(bit, 7);
        let err = ((bit as i32) << 12) - self.pr_mix;
        let w = &mut self.weights[self.weight_set..self.weight_set + INPUTS];
        for (wi, &x) in w.iter_mut().zip(&self.inputs) {
            *wi = (*wi + ((x * err) >> MIXER_SHIFT)).clamp(-(1 << 22), 1 << 22);
        }
    }

    fn step(&mut self, bit: u32, learn: bool) {
        self.c0 = (self.c0 << 1) | bit;
        self.nib = (self.nib << 1) | bit;
        self.nbits += 1;
        if self.nbits == 8 {
            self.end_byte((self.c0 & 255) as u8);
            self.c0 = 1;
            self.nib = 1;
            self.nbits = 0;
            self.byte_contexts();
            self.select_buckets(learn);
        } else if self.nbits == 4 {
            self.nib = 1;
            self.select_buckets(learn);
        }
        self.predict();
    }

    fn end_byte(&mut self, byte: u8) {
        self.c8 = (self.c8 << 8) | (self.c4 >> 24);
        self.c4 = (self.c4 << 8) | u32::from(byte);
        self.history[(self.pos & ((1 << HISTORY_BITS) - 1)) as usize] = byte;
        self.pos = self.pos.wrapping_add(1);
        if byte.is_ascii_alphanumeric() {
            let lower = u32::from(byte.to_ascii_lowercase());
            self.word = (self.word ^ lower)
                .wrapping_mul(0x0100_0193)
                .wrapping_add(1);
        } else if self.word != 0 {
            self.prev_word = self.word;
            self.word = 0;
        }
        if byte == b'\n' {
            self.prev_line_start = self.line_start;
            self.line_start = self.pos;
        }
    }

    /// Byte-aligned context hashes, one per model (salted by model index).
    fn byte_contexts(&mut self) {
        let c4 = self.c4;
        let col = self.pos.wrapping_sub(self.line_start);
        let above_pos = self.prev_line_start.wrapping_add(col);
        let above = if above_pos < self.line_start
            && self.pos.wrapping_sub(above_pos) < (1 << HISTORY_BITS)
        {
            u32::from(self.history[(above_pos & ((1 << HISTORY_BITS) - 1)) as usize])
        } else {
            0
        };
        let ctx = [
            0,
            c4 & 0xff,
            c4 & 0xffff,
            c4 & 0x00ff_ffff,
            c4,
            hash2(c4, self.c8 & 0xffff),
            hash2(self.word, self.prev_word),
            hash2(col.min(255), above),
        ];
        for (i, (h, c)) in self.hashes.iter_mut().zip(ctx).enumerate() {
            *h = hash2(c, i as u32);
        }
    }

    fn select_buckets(&mut self, claim: bool) {
        // The second nibble's bucket depends on the first nibble too.
        let salt = if self.nbits == 4 { fmix32(self.c0) } else { 0 };
        for (m, &h) in self.models.iter_mut().zip(&self.hashes) {
            m.select(h ^ salt, claim);
        }
    }

    fn predict(&mut self) {
        for (x, m) in self.inputs.iter_mut().zip(&self.models) {
            *x = match m.slot(self.nib) {
                Some(s) if counter::count(s) > 0 => stretch(counter::p(s)),
                _ => 0,
            };
        }
        self.inputs[MODELS] = 256;
        self.weight_set = self.c0 as usize * INPUTS;
        let w = &self.weights[self.weight_set..self.weight_set + INPUTS];
        let dot: i64 = w
            .iter()
            .zip(&self.inputs)
            .map(|(&wi, &x)| i64::from(wi) * i64::from(x))
            .sum();
        let d = (dot >> 16).clamp(-2047, 2047) as i32;
        self.pr_mix = squash(d);
        let pm = self.pr_mix.clamp(1, 4095) as u32;
        let a0 = self.apm0.refine(pm, self.c0 as usize);
        let a1 = self
            .apm1
            .refine(pm, (self.c0 | ((self.c4 & 0xff) << 8)) as usize);
        self.pr = ((pm + a0 + 2 * a1 + 2) >> 2).clamp(1, 4095);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(p: &mut Predictor, data: &[u8], learn: bool) -> u64 {
        let mut cost = 0u64;
        for &byte in data {
            for i in (0..8).rev() {
                let bit = u32::from(byte >> i) & 1;
                cost += u64::from(crate::tables::bit_cost(bit, p.p()));
                if learn {
                    p.update(bit);
                } else {
                    p.advance(bit);
                }
            }
        }
        cost
    }

    #[test]
    fn repeated_text_becomes_cheap() {
        let mut p = Predictor::new(Config::new(1));
        let phrase = b"spend bits only where the world surprises you. ";
        let first = feed(&mut p, phrase, true);
        for _ in 0..20 {
            feed(&mut p, phrase, true);
        }
        let later = feed(&mut p, phrase, true);
        assert!(later * 10 < first, "first={first} later={later}");
    }

    #[test]
    fn frozen_scoring_never_changes_the_model() {
        let mut p = Predictor::new(Config::new(1));
        feed(
            &mut p,
            b"alpha beta gamma delta\nalpha beta gamma delta\n",
            true,
        );
        let tables: Vec<Vec<u16>> = p.models.iter().map(|m| m.table.clone()).collect();
        let weights = p.weights.clone();
        let mut q = p.clone();
        let a = feed(&mut q, b"zeta eta theta, something entirely new\n", false);
        assert_eq!(weights, q.weights);
        for (t, m) in tables.iter().zip(&q.models) {
            assert_eq!(t, &m.table);
        }
        // Scoring the same text again from the same state gives the same cost.
        let mut r = p.clone();
        assert_eq!(
            a,
            feed(&mut r, b"zeta eta theta, something entirely new\n", false)
        );
    }

    #[test]
    fn hashing_is_width_independent() {
        assert_eq!(fmix32(0), 0);
        assert_eq!(hash2(1, 2), hash2(1, 2));
        assert_ne!(hash2(1, 2), hash2(2, 1));
        // Pinned value: any change here changes every compressed file.
        assert_eq!(fmix32(0xDEAD_BEEF), 0x0DE5_C6A9);
    }
}
