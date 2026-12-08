//! A 32-bit carryless binary arithmetic coder.
//!
//! The interval `[x1, x2]` is split in proportion to a 12-bit probability with integer
//! arithmetic only; once the top bytes of both bounds agree, that byte is final and shifted
//! out. Encoder and decoder perform exactly the same integer operations, so they stay in
//! lock step on every platform.

use alloc::vec::Vec;

/// Split point of `[x1, x2]` for `P(1) = p1 / 4096`; always in `x1..x2`.
#[inline]
fn split(x1: u32, x2: u32, p1: u32) -> u32 {
    let range = x2 - x1;
    // (range * p1) / 4096 without 64-bit arithmetic: high part plus low part.
    x1 + (range >> 12) * p1 + (((range & 0xfff) * p1) >> 12)
}

/// Clamp a probability into the range the coder accepts (`1..=4095`).
#[inline]
pub fn clamp_p(p: i32) -> u32 {
    p.clamp(1, 4095) as u32
}

/// Encodes bits into a byte vector.
#[derive(Debug)]
pub struct Encoder {
    x1: u32,
    x2: u32,
    out: Vec<u8>,
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Encoder {
    /// An empty encoder.
    pub fn new() -> Self {
        Self {
            x1: 0,
            x2: u32::MAX,
            out: Vec::new(),
        }
    }

    /// Encode `bit` (0 or 1) given `P(1) = p1 / 4096` with `p1` in `1..=4095`.
    #[inline]
    pub fn encode(&mut self, bit: u32, p1: u32) {
        debug_assert!((1..4096).contains(&p1));
        let xmid = split(self.x1, self.x2, p1);
        if bit != 0 {
            self.x2 = xmid;
        } else {
            self.x1 = xmid + 1;
        }
        while (self.x1 ^ self.x2) & 0xff00_0000 == 0 {
            self.out.push((self.x2 >> 24) as u8);
            self.x1 <<= 8;
            self.x2 = (self.x2 << 8) | 255;
        }
    }

    /// Bytes written so far (excluding the final flush).
    pub fn len(&self) -> usize {
        self.out.len()
    }

    /// True if nothing has been written yet.
    pub fn is_empty(&self) -> bool {
        self.out.is_empty()
    }

    /// Flush the shortest byte string that identifies a value in `[x1, x2]` and return the
    /// payload. The decoder pads missing bytes with zeros.
    pub fn finish(mut self) -> Vec<u8> {
        for k in 1..=4u32 {
            let shift = 32 - 8 * k;
            let unit: u64 = 1 << shift;
            // Smallest multiple of `unit` that is >= x1.
            let v = (u64::from(self.x1) + unit - 1) & !(unit - 1);
            if v <= u64::from(self.x2) {
                for j in 0..k {
                    self.out.push((v >> (24 - 8 * j)) as u8);
                }
                return self.out;
            }
        }
        // k = 4 always succeeds (v = x1); kept for completeness.
        self.out.extend_from_slice(&self.x1.to_be_bytes());
        self.out
    }
}

/// Decodes bits from a byte slice produced by [`Encoder`].
#[derive(Debug)]
pub struct Decoder<'a> {
    x1: u32,
    x2: u32,
    x: u32,
    input: &'a [u8],
    pos: usize,
}

impl<'a> Decoder<'a> {
    /// A decoder reading `input`.
    pub fn new(input: &'a [u8]) -> Self {
        let mut d = Self {
            x1: 0,
            x2: u32::MAX,
            x: 0,
            input,
            pos: 0,
        };
        for _ in 0..4 {
            d.x = (d.x << 8) | d.next_byte();
        }
        d
    }

    #[inline]
    fn next_byte(&mut self) -> u32 {
        let b = self.input.get(self.pos).copied().unwrap_or(0);
        self.pos += 1;
        u32::from(b)
    }

    /// Decode one bit given the same `p1` the encoder used.
    #[inline]
    pub fn decode(&mut self, p1: u32) -> u32 {
        let xmid = split(self.x1, self.x2, p1);
        let bit = if self.x <= xmid {
            self.x2 = xmid;
            1
        } else {
            self.x1 = xmid + 1;
            0
        };
        while (self.x1 ^ self.x2) & 0xff00_0000 == 0 {
            self.x1 <<= 8;
            self.x2 = (self.x2 << 8) | 255;
            self.x = (self.x << 8) | self.next_byte();
        }
        bit
    }

    /// Bytes consumed beyond the end of the input (zero padding); large values mean the
    /// payload was truncated or corrupt.
    pub fn overrun(&self) -> usize {
        self.pos.saturating_sub(self.input.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::Rng;
    use alloc::vec;

    fn round_trip(bits: &[(u32, u32)]) -> Vec<u8> {
        let mut e = Encoder::new();
        for &(b, p) in bits {
            e.encode(b, p);
        }
        let out = e.finish();
        let mut d = Decoder::new(&out);
        for (i, &(b, p)) in bits.iter().enumerate() {
            assert_eq!(d.decode(p), b, "bit {i}");
        }
        out
    }

    #[test]
    fn empty_stream_is_tiny() {
        assert!(round_trip(&[]).len() <= 1);
    }

    #[test]
    fn extreme_probabilities_round_trip() {
        let mut rng = Rng::new(9);
        let mut bits = vec![];
        for _ in 0..20_000 {
            let p = match rng.below(4) {
                0 => 1,
                1 => 4095,
                2 => 2048,
                _ => 1 + rng.below(4095) as u32,
            };
            bits.push((rng.below(2) as u32, p));
        }
        round_trip(&bits);
    }

    #[test]
    fn confident_correct_predictions_are_cheap() {
        // 80,000 bits predicted correctly at p = 4095/4096 cost about 28 bits.
        let bits = vec![(1u32, 4095u32); 80_000];
        let out = round_trip(&bits);
        assert!(out.len() < 8, "{} bytes", out.len());
    }

    #[test]
    fn wrong_confident_predictions_still_decode() {
        let bits: Vec<(u32, u32)> = (0..5000).map(|i| (i % 2, 4095)).collect();
        round_trip(&bits);
    }
}
