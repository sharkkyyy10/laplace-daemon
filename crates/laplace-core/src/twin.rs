//! Twin divergence: train the model on a baseline log, freeze it, and score a canary log
//! against it. Lines the baseline would not have predicted cost extra bits.
//!
//! Both logs are scored from the same trained state without learning, so identical logs give
//! a divergence of exactly zero. Canary lines are grouped by their template (internally; no
//! configuration) and each group is ranked by:
//!
//! * excess bits: the group's cost minus what the same bytes would cost at the baseline's own
//!   self-score (bits per byte), and
//! * a frequency term: `n_c * (log2 share_canary - log2 share_baseline)` for groups that grew,
//!   with add-one smoothing so new templates count too.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::model::{Config, Predictor};
use crate::surprise::{LineScore, line_scores};
use crate::tables::{COST_SHIFT, bit_cost, log2_q16};
use crate::templates::parse;

/// One group of divergent canary lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Template text (`<*>` in parameter slots).
    pub template: Vec<u8>,
    /// Lines of this template in the canary.
    pub canary_count: u64,
    /// Lines of this template in the baseline.
    pub baseline_count: u64,
    /// Excess cost in Q16 bits over the baseline self-score (can be negative).
    pub excess_q16: i64,
    /// Frequency-shift term in Q16 bits (zero unless the template's share grew).
    pub frequency_q16: i64,
    /// Ranking score: excess plus frequency term.
    pub score_q16: i64,
    /// 0-based index of the group's most surprising canary line.
    pub example: usize,
    /// That line's cost in Q16 bits per byte.
    pub example_per_byte_q16: u64,
}

/// Result of [`twin`].
#[derive(Clone, Debug)]
pub struct Report {
    /// Baseline self-score: Q16 bits per byte of the baseline under the trained model.
    pub baseline_q16: u64,
    /// Canary score under the same frozen model (Q16 bits per byte).
    pub canary_q16: u64,
    /// `canary - baseline` in Q16 bits per byte.
    pub divergence_q16: i64,
    /// Per-line scores of the canary.
    pub lines: Vec<LineScore>,
    /// Groups ranked by score, highest first; only groups with a positive score.
    pub ranked: Vec<Group>,
}

fn costs(model: &Predictor, data: &[u8], learn: bool) -> (Vec<u32>, Predictor) {
    let mut m = model.clone();
    let mut out = Vec::with_capacity(data.len());
    for &byte in data {
        let mut c = 0u32;
        for i in (0..8).rev() {
            let bit = u32::from(byte >> i) & 1;
            c += bit_cost(bit, m.p());
            if learn {
                m.update(bit);
            } else {
                m.advance(bit);
            }
        }
        out.push(c);
    }
    (out, m)
}

fn template_of(data: &[u8], l: &LineScore) -> Vec<u8> {
    let line = &data[l.start..l.start + l.len];
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    parse(line).0.render(&[])
}

/// Compare `canary` against a model trained on `baseline`.
pub fn twin(baseline: &[u8], canary: &[u8], cfg: Config) -> Report {
    let fresh = Predictor::new(cfg);
    let (_, trained) = costs(&fresh, baseline, true);
    let (base_costs, _) = costs(&trained, baseline, false);
    let (can_costs, _) = costs(&trained, canary, false);
    let sum = |c: &[u32]| c.iter().map(|&x| u64::from(x)).sum::<u64>();
    let per_byte = |total: u64, n: usize| if n == 0 { 0 } else { total / n as u64 };
    let baseline_q16 = per_byte(sum(&base_costs), baseline.len());
    let canary_q16 = per_byte(sum(&can_costs), canary.len());

    let base_lines = line_scores(baseline, &base_costs);
    let lines = line_scores(canary, &can_costs);
    let mut base_counts: BTreeMap<Vec<u8>, u64> = BTreeMap::new();
    for l in &base_lines {
        *base_counts.entry(template_of(baseline, l)).or_insert(0) += 1;
    }
    let mut groups: BTreeMap<Vec<u8>, Group> = BTreeMap::new();
    for l in &lines {
        let t = template_of(canary, l);
        let excess = l.cost as i64 - (baseline_q16 * l.len as u64) as i64;
        let g = groups.entry(t.clone()).or_insert(Group {
            baseline_count: base_counts.get(&t).copied().unwrap_or(0),
            template: t,
            canary_count: 0,
            excess_q16: 0,
            frequency_q16: 0,
            score_q16: 0,
            example: l.index,
            example_per_byte_q16: l.per_byte(),
        });
        g.canary_count += 1;
        g.excess_q16 += excess;
        if l.per_byte() > g.example_per_byte_q16 {
            g.example = l.index;
            g.example_per_byte_q16 = l.per_byte();
        }
    }
    let n_c = lines.len() as u64;
    let n_b = base_lines.len() as u64;
    let kinds = (base_counts.len() + groups.len()) as u64;
    let log2 = |x: u64| i64::from(log2_q16(x.min(u64::from(u32::MAX)) as u32));
    for g in groups.values_mut() {
        // log2(c / n_c) - log2((b + 1) / (n_b + kinds)), in Q16, times c.
        let share_c = log2(g.canary_count) - log2(n_c.max(1));
        let share_b = log2(g.baseline_count + 1) - log2(n_b + kinds);
        let delta = share_c - share_b;
        g.frequency_q16 = if delta > 0 {
            delta * g.canary_count as i64
        } else {
            0
        };
        g.score_q16 = g.excess_q16 + g.frequency_q16;
    }
    let mut ranked: Vec<Group> = groups.into_values().filter(|g| g.score_q16 > 0).collect();
    ranked.sort_by(|a, b| {
        b.score_q16
            .cmp(&a.score_q16)
            .then(a.example.cmp(&b.example))
    });
    Report {
        baseline_q16,
        canary_q16,
        divergence_q16: canary_q16 as i64 - baseline_q16 as i64,
        lines,
        ranked,
    }
}

/// Q16 fixed point to whole bits, rounded toward zero (for display without floats).
pub fn whole_bits(q16: i64) -> i64 {
    q16 >> COST_SHIFT
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{Change, change_marker, twin_pair};

    fn rank_of(report: &Report, marker: &str) -> Option<usize> {
        report.ranked.iter().position(|g| {
            g.template
                .windows(marker.len())
                .any(|w| w == marker.as_bytes())
        })
    }

    #[test]
    fn each_injected_change_ranks_in_the_top_ten() {
        for change in [
            Change::NewError,
            Change::FrequencyShift,
            Change::ParameterShift,
        ] {
            let (base, canary) = twin_pair(11, 3000, change);
            let r = twin(base.as_bytes(), canary.as_bytes(), Config::new(2));
            let rank = rank_of(&r, change_marker(change));
            assert!(rank.is_some_and(|k| k < 10), "{change:?} ranked {rank:?}");
        }
    }

    #[test]
    fn identical_logs_do_not_diverge() {
        let (base, _) = twin_pair(5, 2000, Change::None);
        let r = twin(base.as_bytes(), base.as_bytes(), Config::new(2));
        assert_eq!(r.divergence_q16, 0);
        // <= 0.01 bits per byte, the acceptance bound, holds trivially.
        assert!(r.divergence_q16.abs() <= (1 << COST_SHIFT) / 100);
    }

    #[test]
    fn changed_canary_diverges_more_than_a_fresh_sample() {
        let (base, same) = twin_pair(21, 2000, Change::None);
        let (_, changed) = twin_pair(21, 2000, Change::NewError);
        let a = twin(base.as_bytes(), same.as_bytes(), Config::new(2));
        let b = twin(base.as_bytes(), changed.as_bytes(), Config::new(2));
        assert!(b.divergence_q16 > a.divergence_q16);
    }
}
