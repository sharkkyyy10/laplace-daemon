//! Surprise maps: what each byte and each line cost under the online model.
//!
//! A byte's cost is measured before the byte updates the model, which is exactly what the
//! arithmetic coder pays for it. Costs are integers in units of `2^-16` bit
//! ([`crate::tables::COST_SHIFT`]).

use alloc::vec::Vec;
use core::cmp::Ordering;

pub use crate::codec::byte_costs;

/// One line's position and cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineScore {
    /// 0-based line number.
    pub index: usize,
    /// Byte offset of the line's first byte.
    pub start: usize,
    /// Length in bytes, including the terminating `\n` if present.
    pub len: usize,
    /// Total cost of the line's bytes in Q16 bits.
    pub cost: u64,
}

impl LineScore {
    /// Mean cost per byte in Q16 bits (0 for an empty line).
    pub fn per_byte(&self) -> u64 {
        if self.len == 0 {
            0
        } else {
            self.cost / self.len as u64
        }
    }

    /// Order by cost per byte, highest first, ties broken by lower index. Compares exactly
    /// by cross-multiplication, without division.
    pub fn more_surprising(&self, other: &Self) -> Ordering {
        let a = u128::from(self.cost) * other.len as u128;
        let b = u128::from(other.cost) * self.len as u128;
        b.cmp(&a).then(self.index.cmp(&other.index))
    }
}

/// Split `data` into `\n`-terminated lines and total each line's byte costs.
pub fn line_scores(data: &[u8], costs: &[u32]) -> Vec<LineScore> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut cost = 0u64;
    for (i, (&b, &c)) in data.iter().zip(costs).enumerate() {
        cost += u64::from(c);
        if b == b'\n' {
            out.push(LineScore {
                index: out.len(),
                start,
                len: i + 1 - start,
                cost,
            });
            start = i + 1;
            cost = 0;
        }
    }
    if start < data.len() {
        out.push(LineScore {
            index: out.len(),
            start,
            len: data.len() - start,
            cost,
        });
    }
    out
}

/// The `n` most surprising lines (by cost per byte) among those at least `min_len` bytes.
pub fn top_lines(lines: &[LineScore], n: usize, min_len: usize) -> Vec<LineScore> {
    let mut v: Vec<LineScore> = lines.iter().filter(|l| l.len >= min_len).copied().collect();
    v.sort_by(LineScore::more_surprising);
    v.truncate(n);
    v
}

/// Precision at `k`: how many of the `k` most surprising lines are labelled anomalous.
/// `anomalies` holds 1-based line numbers. Returns `(hits, k_used)`.
pub fn precision_at(lines: &[LineScore], anomalies: &[usize], k: usize) -> (usize, usize) {
    let top = top_lines(lines, k, 1);
    let hits = top
        .iter()
        .filter(|l| anomalies.binary_search(&(l.index + 1)).is_ok())
        .count();
    (hits, top.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Config;
    use crate::synth;
    use crate::tables::COST_SHIFT;

    #[test]
    fn lines_partition_the_input() {
        let data = b"ab\ncde\n\nf";
        let costs = [1, 1, 2, 3, 3, 3, 1, 5, 4];
        let l = line_scores(data, &costs);
        assert_eq!(l.len(), 4);
        assert_eq!(
            l.iter()
                .map(|x| (x.start, x.len, x.cost))
                .collect::<Vec<_>>(),
            [(0, 3, 4), (3, 4, 10), (7, 1, 5), (8, 1, 4)]
        );
        let top = top_lines(&l, 2, 1);
        assert_eq!(top[0].index, 2);
        assert_eq!(top[1].index, 3);
    }

    #[test]
    fn byte_costs_sum_to_the_payload_size() {
        for (name, data) in [
            (
                "log",
                synth::logs(&synth::LogSpec::default()).text.into_bytes(),
            ),
            ("csv", synth::csv(5, 2000).into_bytes()),
            (
                "text",
                b"Predictable prose costs little; surprises glow. ".repeat(400),
            ),
        ] {
            let cfg = Config::new(2);
            let costs = byte_costs(&data, cfg);
            let total_bits = costs.iter().map(|&c| u64::from(c)).sum::<u64>() >> COST_SHIFT;
            let payload = crate::codec::encode(&data, cfg).len() as i64;
            let ideal = (total_bits / 8) as i64;
            assert!(
                (payload - ideal).abs() <= 4,
                "{name}: payload {payload} bytes vs sum of costs {ideal} bytes"
            );
        }
    }

    #[test]
    fn injected_anomalies_top_the_surprise_ranking() {
        let log = synth::logs(&synth::LogSpec::default());
        let data = log.text.as_bytes();
        let costs = byte_costs(data, Config::default());
        let lines = line_scores(data, &costs);
        let (hits, k) = precision_at(&lines, &log.anomalies, 10);
        assert_eq!(k, 10);
        assert!(hits >= 8, "precision@10 = {hits}/10");
    }
}
