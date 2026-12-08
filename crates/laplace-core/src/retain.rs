//! Surprise-gated log retention.
//!
//! Every line's surprise (bits per byte under the online model, measured before the line
//! updates it) is computed; the most surprising lines, up to a budget, are kept verbatim.
//! Every other line becomes a template id plus parameters, stored column by column, either
//! exactly (restore reproduces the log byte for byte) or as a per-column summary (restore
//! gives the template with `<*>` slots). The result is one stream packed in a normal `.ld`
//! container.
//!
//! Stream layout (all integers LEB128 varints):
//!
//! ```text
//! "LDRT" version:u8 mode:u8 lines final_newline:u8
//! kept_count  { index_delta len bytes }*
//! template_count { token_count { param:u8 prefix_len prefix }* }*
//! template id per templated line, in line order
//! exact:   per template, per column: values separated by '\n'
//! summary: per template, per column: count distinct numeric:u8 min_len min max_len max
//! ```

use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use crate::container;
use crate::model::Config;
use crate::surprise::{byte_costs, line_scores, top_lines};
use crate::templates::{Miner, Template, Token, parse};

const MAGIC: &[u8; 4] = b"LDRT";

/// Budget (basis points) calibrated on the bundled synthetic log so that recall of the
/// injected anomalies is at least 0.99 at the default level; see [`calibrate`].
pub const CALIBRATED_BUDGET_BP: u32 = 1200;
const VERSION: u8 = 1;

/// How the parameters of templated lines are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamMode {
    /// Every value, column by column: restore is exact.
    Exact,
    /// Count, distinct count and range per column: restore is approximate.
    Summary,
}

/// Retention settings.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Fraction of lines kept verbatim, in basis points (500 = 5%).
    pub budget_bp: u32,
    /// Lines at or above this surprise (Q16 bits per byte) are kept even beyond the budget.
    pub floor_q16: Option<u64>,
    /// Parameter storage.
    pub params: ParamMode,
    /// Model configuration for scoring and for the container.
    pub config: Config,
}

/// What [`retain`] did.
#[derive(Clone, Debug)]
pub struct Stats {
    /// Lines in the input.
    pub lines: usize,
    /// 0-based indices of the lines kept verbatim, ascending.
    pub kept: Vec<usize>,
    /// Surprise of the least surprising line kept by the budget (Q16 bits per byte); every
    /// line above it is kept.
    pub threshold_q16: u64,
    /// Distinct templates among the other lines.
    pub templates: usize,
    /// Input size in bytes.
    pub original_bytes: usize,
}

/// Why a retained file could not be restored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The `.ld` container itself failed.
    Container(container::Error),
    /// The container decoded, but its contents are not a valid retention stream.
    Malformed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Container(e) => write!(f, "{e}"),
            Error::Malformed => write!(f, "not a valid retention stream"),
        }
    }
}

impl core::error::Error for Error {}

fn put(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn put_bytes(out: &mut Vec<u8>, b: &[u8]) {
    put(out, b.len() as u64);
    out.extend_from_slice(b);
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8, Error> {
        let v = *self.b.get(self.at).ok_or(Error::Malformed)?;
        self.at += 1;
        Ok(v)
    }
    fn num(&mut self) -> Result<u64, Error> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            v |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(Error::Malformed)
    }
    fn size(&mut self) -> Result<usize, Error> {
        let v = usize::try_from(self.num()?).map_err(|_| Error::Malformed)?;
        // No count can exceed the bytes left in the stream by more than its own length.
        if v > self.b.len().saturating_mul(2) + 1 {
            return Err(Error::Malformed);
        }
        Ok(v)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.at.checked_add(n).ok_or(Error::Malformed)?;
        let s = self.b.get(self.at..end).ok_or(Error::Malformed)?;
        self.at = end;
        Ok(s)
    }
    fn bytes(&mut self) -> Result<&'a [u8], Error> {
        let n = self.size()?;
        self.take(n)
    }
}

/// Order for summaries: plain digit strings compare numerically, anything else bytewise.
fn numeric(v: &[u8]) -> bool {
    !v.is_empty() && v.iter().all(u8::is_ascii_digit) && (v.len() == 1 || v[0] != b'0')
}

/// Split `data` into lines without their `\n`.
fn lines_of(data: &[u8]) -> Vec<&[u8]> {
    let mut v: Vec<&[u8]> = data.split(|&b| b == b'\n').collect();
    if data.is_empty() || data.ends_with(b"\n") {
        v.pop();
    }
    v
}

/// Keep the most surprising lines of `data` verbatim and template the rest.
pub fn retain(data: &[u8], opts: Options) -> (Vec<u8>, Stats) {
    let costs = byte_costs(data, opts.config);
    let scores = line_scores(data, &costs);
    let lines = lines_of(data);
    let n = lines.len();
    let k = ((n as u64 * u64::from(opts.budget_bp.min(10_000)) + 5_000) / 10_000) as usize;
    let top = top_lines(&scores, k, 0);
    let threshold_q16 = top.last().map_or(u64::MAX, |l| l.per_byte());
    let mut keep = vec![false; n];
    for l in &top {
        keep[l.index] = true;
    }
    if let Some(floor) = opts.floor_q16 {
        for l in &scores {
            if l.per_byte() >= floor {
                keep[l.index] = true;
            }
        }
    }

    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.push(match opts.params {
        ParamMode::Exact => 0,
        ParamMode::Summary => 1,
    });
    put(&mut out, n as u64);
    out.push(u8::from(data.is_empty() || data.ends_with(b"\n")));

    let kept: Vec<usize> = (0..n).filter(|&i| keep[i]).collect();
    put(&mut out, kept.len() as u64);
    let mut prev = 0;
    for &i in &kept {
        put(&mut out, (i - prev) as u64);
        put_bytes(&mut out, lines[i]);
        prev = i;
    }

    let mut miner = Miner::new();
    let mut ids = Vec::new();
    let mut columns: Vec<Vec<Vec<&[u8]>>> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if keep[i] {
            continue;
        }
        let (t, params) = parse(line);
        let arity = t.arity();
        let id = miner.intern(t) as usize;
        if id == columns.len() {
            columns.push(vec![Vec::new(); arity]);
        }
        for (col, p) in columns[id].iter_mut().zip(params) {
            col.push(p);
        }
        ids.push(id);
    }
    put(&mut out, miner.templates.len() as u64);
    for t in &miner.templates {
        put(&mut out, t.tokens.len() as u64);
        for tok in &t.tokens {
            out.push(u8::from(tok.param));
            put_bytes(&mut out, &tok.prefix);
        }
    }
    for &id in &ids {
        put(&mut out, id as u64);
    }
    for cols in &columns {
        for col in cols {
            match opts.params {
                ParamMode::Exact => {
                    for (j, v) in col.iter().enumerate() {
                        if j > 0 {
                            out.push(b'\n');
                        }
                        out.extend_from_slice(v);
                    }
                    out.push(b'\n');
                }
                ParamMode::Summary => {
                    let num = col.iter().all(|v| numeric(v));
                    // Numeric columns order by (length, bytes), which is numeric order for
                    // digit strings without leading zeros; others order bytewise.
                    let key = |v: &[u8]| (if num { v.len() } else { 0 }, v.to_vec());
                    let distinct: BTreeSet<&[u8]> = col.iter().copied().collect();
                    let min = col.iter().copied().min_by_key(|v| key(v)).unwrap_or(b"");
                    let max = col.iter().copied().max_by_key(|v| key(v)).unwrap_or(b"");
                    put(&mut out, col.len() as u64);
                    put(&mut out, distinct.len() as u64);
                    out.push(u8::from(num));
                    put_bytes(&mut out, min);
                    put_bytes(&mut out, max);
                }
            }
        }
    }

    let stats = Stats {
        lines: n,
        kept,
        threshold_q16,
        templates: miner.templates.len(),
        original_bytes: data.len(),
    };
    (container::compress(&out, opts.config), stats)
}

/// Recall of labelled anomalies among the lines kept: `(kept_anomalies, anomalies)`.
/// `anomalies` holds 1-based line numbers; `kept` 0-based indices (as in [`Stats::kept`]).
pub fn recall(kept: &[usize], anomalies: &[usize]) -> (usize, usize) {
    let hits = anomalies
        .iter()
        .filter(|&&a| a >= 1 && kept.binary_search(&(a - 1)).is_ok())
        .count();
    (hits, anomalies.len())
}

/// The smallest budget, in basis points, whose top-surprise lines include at least
/// `num / den` of the labelled `anomalies` (1-based line numbers). This is how the budget
/// behind the retention guarantee is calibrated.
pub fn calibrate(data: &[u8], anomalies: &[usize], num: usize, den: usize, config: Config) -> u32 {
    let costs = byte_costs(data, config);
    let scores = line_scores(data, &costs);
    let n = scores.len().max(1);
    let ranked = top_lines(&scores, scores.len(), 0);
    let need = (anomalies.len() * num).div_ceil(den.max(1));
    let mut found = 0;
    for (rank, l) in ranked.iter().enumerate() {
        if anomalies.binary_search(&(l.index + 1)).is_ok() {
            found += 1;
        }
        if found >= need {
            // Smallest basis points b with round(n * b / 10000) >= rank + 1.
            let k = (rank + 1) as u64;
            let b = ((k * 10_000).saturating_sub(5_000)).div_ceil(n as u64);
            return b.min(10_000) as u32;
        }
    }
    10_000
}

/// A per-column parameter summary (summary mode only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnSummary {
    /// Template id.
    pub template: usize,
    /// Parameter position within the template.
    pub column: usize,
    /// Number of values.
    pub count: u64,
    /// Number of distinct values.
    pub distinct: u64,
    /// Whether min and max compare numerically.
    pub numeric: bool,
    /// Smallest value.
    pub min: Vec<u8>,
    /// Largest value.
    pub max: Vec<u8>,
}

/// The result of [`restore`].
#[derive(Clone, Debug)]
pub struct Restored {
    /// The reconstructed log.
    pub text: Vec<u8>,
    /// True if every line is reproduced exactly.
    pub exact: bool,
    /// Rendered templates (`<*>` in parameter slots).
    pub templates: Vec<Vec<u8>>,
    /// Parameter summaries (summary mode only).
    pub summaries: Vec<ColumnSummary>,
}

/// Rebuild the log from a retained `.ld` file (declared sizes above `limit` are refused).
pub fn restore(ld: &[u8], limit: u64) -> Result<Restored, Error> {
    let stream = container::decompress(ld, limit).map_err(Error::Container)?;
    let mut r = Reader { b: &stream, at: 0 };
    if r.take(4)? != MAGIC || r.byte()? != VERSION {
        return Err(Error::Malformed);
    }
    let exact = match r.byte()? {
        0 => true,
        1 => false,
        _ => return Err(Error::Malformed),
    };
    let n = r.size()?;
    let final_newline = r.byte()? != 0;
    let mut lines: Vec<Option<Vec<u8>>> = vec![None; n];
    let kept = r.size()?;
    let mut at = 0usize;
    for j in 0..kept {
        let delta = r.size()?;
        at = at.checked_add(delta).ok_or(Error::Malformed)?;
        if (j > 0 && delta == 0) || at >= n {
            return Err(Error::Malformed);
        }
        lines[at] = Some(r.bytes()?.to_vec());
    }
    let t_count = r.size()?;
    let mut templates = Vec::with_capacity(t_count);
    for _ in 0..t_count {
        let tokens = r.size()?;
        let mut t = Template {
            tokens: Vec::with_capacity(tokens),
        };
        for _ in 0..tokens {
            let param = match r.byte()? {
                0 => false,
                1 => true,
                _ => return Err(Error::Malformed),
            };
            t.tokens.push(Token {
                prefix: r.bytes()?.to_vec(),
                param,
            });
        }
        templates.push(t);
    }
    let templated = n - kept;
    let mut ids = Vec::with_capacity(templated);
    let mut uses = vec![0usize; t_count];
    for _ in 0..templated {
        let id = r.size()?;
        *uses.get_mut(id).ok_or(Error::Malformed)? += 1;
        ids.push(id);
    }
    // Columns: values[template][column] -> list of values.
    let mut values: Vec<Vec<Vec<&[u8]>>> = Vec::with_capacity(t_count);
    let mut summaries = Vec::new();
    for (tid, t) in templates.iter().enumerate() {
        let mut cols = Vec::with_capacity(t.arity());
        for c in 0..t.arity() {
            if exact {
                let mut col = Vec::with_capacity(uses[tid]);
                for _ in 0..uses[tid] {
                    let rest = &r.b[r.at..];
                    let end = rest
                        .iter()
                        .position(|&b| b == b'\n')
                        .ok_or(Error::Malformed)?;
                    col.push(r.take(end)?);
                    r.byte()?;
                }
                cols.push(col);
            } else {
                summaries.push(ColumnSummary {
                    template: tid,
                    column: c,
                    count: r.num()?,
                    distinct: r.num()?,
                    numeric: r.byte()? != 0,
                    min: r.bytes()?.to_vec(),
                    max: r.bytes()?.to_vec(),
                });
                cols.push(Vec::new());
            }
        }
        values.push(cols);
    }
    if r.at != stream.len() {
        return Err(Error::Malformed);
    }
    let mut next = vec![0usize; t_count];
    let mut ids = ids.into_iter();
    let mut text = Vec::with_capacity(stream.len());
    for (i, line) in lines.into_iter().enumerate() {
        match line {
            Some(l) => text.extend_from_slice(&l),
            None => {
                let id = ids.next().ok_or(Error::Malformed)?;
                let params: Vec<&[u8]> = values[id]
                    .iter()
                    .map(|col| col.get(next[id]).copied().unwrap_or(b"<*>"))
                    .collect();
                next[id] += 1;
                text.extend_from_slice(&templates[id].render(&params));
            }
        }
        if i + 1 < n || final_newline {
            text.push(b'\n');
        }
    }
    let rendered = templates.iter().map(|t| t.render(&[])).collect();
    Ok(Restored {
        text,
        exact,
        templates: rendered,
        summaries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth;

    fn opts(bp: u32, params: ParamMode) -> Options {
        Options {
            budget_bp: bp,
            floor_q16: None,
            params,
            config: Config::new(2),
        }
    }

    /// The guarantee: at the budget calibrated on the seeded synthetic corpus, every injected
    /// anomaly is kept verbatim (recall 1.0 >= 0.99).
    #[test]
    fn every_injected_anomaly_is_kept_verbatim() {
        let log = synth::logs(&synth::LogSpec::default());
        let data = log.text.as_bytes();
        let cfg = Config::default();
        let budget = calibrate(data, &log.anomalies, 99, 100, cfg);
        assert!(
            budget <= CALIBRATED_BUDGET_BP,
            "calibrated budget grew to {budget} bp"
        );
        let (ld, stats) = retain(
            data,
            Options {
                budget_bp: CALIBRATED_BUDGET_BP,
                floor_q16: None,
                params: ParamMode::Exact,
                config: cfg,
            },
        );
        let (hits, total) = recall(&stats.kept, &log.anomalies);
        assert_eq!(hits, total, "recall {hits}/{total}");
        let r = restore(&ld, 1 << 30).unwrap();
        assert_eq!(r.text, data);
        let lines: Vec<&[u8]> = r.text.split(|&b| b == b'\n').collect();
        for a in &log.anomalies {
            let original = log.text.lines().nth(a - 1).unwrap();
            assert_eq!(lines[a - 1], original.as_bytes());
        }
    }

    /// Regression guard on the tighter, cheaper setting the README reports.
    #[test]
    fn five_percent_budget_keeps_most_anomalies() {
        let log = synth::logs(&synth::LogSpec::default());
        let (_, stats) = retain(log.text.as_bytes(), opts(500, ParamMode::Summary));
        let (hits, total) = recall(&stats.kept, &log.anomalies);
        assert!(hits * 100 >= total * 90, "recall at 5%: {hits}/{total}");
    }

    #[test]
    fn exact_mode_restores_byte_for_byte() {
        for text in [
            synth::logs(&synth::LogSpec {
                lines: 900,
                anomalies: 5,
                warmup_lines: 100,
                seed: 3,
            })
            .text,
            alloc::string::String::from("no trailing newline\nx=1  y=22"),
            alloc::string::String::new(),
            alloc::string::String::from("\n\n\n"),
        ] {
            let (ld, _) = retain(text.as_bytes(), opts(300, ParamMode::Exact));
            let r = restore(&ld, 1 << 30).unwrap();
            assert!(r.exact);
            assert_eq!(r.text, text.as_bytes());
        }
    }

    #[test]
    fn retention_ratio_is_within_half_a_percent_of_budget() {
        let log = synth::logs(&synth::LogSpec::default());
        for bp in [100u32, 300, 500, 1000] {
            let (_, s) = retain(log.text.as_bytes(), opts(bp, ParamMode::Summary));
            let ratio_bp = (s.kept.len() * 10_000 / s.lines) as i64;
            assert!(
                (ratio_bp - i64::from(bp)).abs() <= 50,
                "budget {bp}: kept {ratio_bp}"
            );
        }
    }

    #[test]
    fn summary_mode_keeps_shape_and_summaries() {
        let log = synth::logs(&synth::LogSpec {
            lines: 600,
            anomalies: 4,
            warmup_lines: 100,
            seed: 8,
        });
        let (ld, s) = retain(log.text.as_bytes(), opts(500, ParamMode::Summary));
        let r = restore(&ld, 1 << 30).unwrap();
        assert!(!r.exact);
        assert_eq!(r.text.split(|&b| b == b'\n').count() - 1, s.lines);
        assert!(!r.summaries.is_empty());
        assert!(r.summaries.iter().all(|c| c.distinct <= c.count));
    }

    #[test]
    fn malformed_streams_are_rejected() {
        let bogus = container::compress(
            b"LDRT\x01\x00\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01",
            Config::new(1),
        );
        assert!(restore(&bogus, 1 << 20).is_err());
        let bogus = container::compress(b"LDRT\x01\x00\x02\x01\x01\x05\x00", Config::new(1));
        assert!(restore(&bogus, 1 << 20).is_err());
        assert!(restore(b"junk", 1 << 20).is_err());
    }
}
