//! Raw payload coding: the predictor driving the arithmetic coder, plus per-byte costs.

use alloc::vec::Vec;

use crate::coder::{Decoder, Encoder};
use crate::model::{Config, Predictor};
use crate::tables::bit_cost;

/// Compress `data` into a raw payload (no header).
pub fn encode(data: &[u8], cfg: Config) -> Vec<u8> {
    let mut model = Predictor::new(cfg);
    let mut enc = Encoder::new();
    for &byte in data {
        for i in (0..8).rev() {
            let bit = u32::from(byte >> i) & 1;
            enc.encode(bit, model.p());
            model.update(bit);
        }
    }
    enc.finish()
}

/// Decompress `len` bytes from a raw payload produced by [`encode`] with the same `cfg`.
///
/// Returns `None` once the decoder has read more than 4 bytes past the end of the payload: a
/// valid payload never does (it reads 4 bytes ahead and the encoder flushes at least 1), so
/// the declared length was a lie or the payload is damaged. Output capacity is never
/// reserved from `len` up front, so a hostile length cannot force a huge allocation.
pub fn decode(payload: &[u8], len: usize, cfg: Config) -> Option<Vec<u8>> {
    let mut model = Predictor::new(cfg);
    let mut dec = Decoder::new(payload);
    let mut out = Vec::with_capacity(len.min(payload.len().saturating_mul(16) + 4096));
    for _ in 0..len {
        let mut byte = 0u32;
        for _ in 0..8 {
            let bit = dec.decode(model.p());
            model.update(bit);
            byte = (byte << 1) | bit;
        }
        out.push(byte as u8);
        if dec.overrun() > 4 {
            return None;
        }
    }
    Some(out)
}

/// The cost of every byte of `data` in Q16 bits (see [`crate::tables::COST_SHIFT`]), measured
/// before the byte updates the model, exactly as the encoder pays it.
pub fn byte_costs(data: &[u8], cfg: Config) -> Vec<u32> {
    let mut model = Predictor::new(cfg);
    data.iter()
        .map(|&byte| {
            let mut c = 0u32;
            for i in (0..8).rev() {
                let bit = u32::from(byte >> i) & 1;
                c += bit_cost(bit, model.p());
                model.update(bit);
            }
            c
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth;
    use alloc::vec;

    fn rt(data: &[u8]) -> usize {
        let cfg = Config::default();
        let packed = encode(data, cfg);
        assert_eq!(decode(&packed, data.len(), cfg).unwrap(), data);
        packed.len()
    }

    #[test]
    fn edge_inputs_round_trip() {
        assert!(rt(b"") <= 1);
        rt(b"x");
        rt(&[0u8; 1]);
        rt(&[255u8; 3]);
        let same = rt(&vec![b'a'; 100_000]);
        assert!(same < 300, "{same}");
        let all: Vec<u8> = (0..=255).collect();
        rt(&all);
    }

    #[test]
    fn text_compresses() {
        let log = synth::logs(&synth::LogSpec::default()).text;
        let n = rt(log.as_bytes());
        assert!(n < log.len() * 3 / 4, "{n} of {}", log.len());
    }
}
