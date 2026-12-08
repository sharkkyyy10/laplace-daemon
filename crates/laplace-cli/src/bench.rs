//! `laplace bench`: compress every corpus file with our codec and the baselines, verify each
//! round trip, and write a Meaning Budget Benchmark (MBB) result file.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

/// The seed used for bootstrap resampling.
pub const SEED: u64 = 1234;
/// Bytes per file in `--quick` mode.
pub const QUICK_BYTES: usize = 256 * 1024;

/// A lossless codec under test.
pub struct Method {
    /// MBB method name (`ours` or `baseline:<name>`).
    pub name: &'static str,
    /// Compress.
    pub compress: fn(&[u8]) -> Result<Vec<u8>>,
    /// Decompress.
    pub decompress: fn(&[u8]) -> Result<Vec<u8>>,
}

fn gzip_c(data: &[u8]) -> Result<Vec<u8>> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(9));
    e.write_all(data)?;
    Ok(e.finish()?)
}
fn gzip_d(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(data).read_to_end(&mut out)?;
    Ok(out)
}
fn xz_c(data: &[u8]) -> Result<Vec<u8>> {
    let mut e = xz2::write::XzEncoder::new(Vec::new(), 9);
    e.write_all(data)?;
    Ok(e.finish()?)
}
fn xz_d(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    xz2::read::XzDecoder::new(data).read_to_end(&mut out)?;
    Ok(out)
}
fn zstd_c(data: &[u8]) -> Result<Vec<u8>> {
    Ok(zstd::bulk::compress(data, 19)?)
}
fn zstd_d(data: &[u8]) -> Result<Vec<u8>> {
    Ok(zstd::stream::decode_all(data)?)
}

/// The baselines every run is compared against.
pub fn baselines() -> Vec<Method> {
    vec![
        Method {
            name: "baseline:gzip-9",
            compress: gzip_c,
            decompress: gzip_d,
        },
        Method {
            name: "baseline:xz-9",
            compress: xz_c,
            decompress: xz_d,
        },
        Method {
            name: "baseline:zstd-19",
            compress: zstd_c,
            decompress: zstd_d,
        },
    ]
}

/// One corpus file, possibly truncated.
pub struct Input {
    /// File name relative to the corpus directory.
    pub name: String,
    /// Bytes to compress.
    pub data: Vec<u8>,
}

/// Corpus files in name order; `quick` keeps only the first [`QUICK_BYTES`] of each.
pub fn load_corpus(dir: &Path, quick: bool) -> Result<Vec<Input>> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("reading corpus dir {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    if paths.is_empty() {
        bail!("no files in {}", dir.display());
    }
    let mut out = Vec::new();
    for p in paths {
        let mut data = fs::read(&p).with_context(|| format!("reading {}", p.display()))?;
        if quick {
            data.truncate(QUICK_BYTES);
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.push(Input { name, data });
    }
    Ok(out)
}

/// Result of one method on one file.
pub struct Cell {
    /// Compressed size in bytes.
    pub bytes: usize,
    /// Whether decompression reproduced the input exactly.
    pub lossless: bool,
    /// Compression plus decompression time in milliseconds.
    pub millis: u128,
}

/// Run one method on one input and verify the round trip.
pub fn run_cell(m: &Method, data: &[u8]) -> Result<Cell> {
    let t = Instant::now();
    let packed = (m.compress)(data).with_context(|| format!("{} compress", m.name))?;
    let back = (m.decompress)(&packed).with_context(|| format!("{} decompress", m.name))?;
    Ok(Cell {
        bytes: packed.len(),
        lossless: back == data,
        millis: t.elapsed().as_millis(),
    })
}

fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

/// SplitMix64, for seeded bootstrap resampling.
fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Bootstrap 95% interval of the mean of `xs` over 1,000 seeded resamples.
pub fn bootstrap_ci(xs: &[f64], seed: u64) -> (f64, f64) {
    if xs.is_empty() {
        return (0.0, 0.0);
    }
    let mut state = seed;
    let mut means: Vec<f64> = (0..1000)
        .map(|_| {
            let sum: f64 = (0..xs.len())
                .map(|_| xs[(splitmix(&mut state) % xs.len() as u64) as usize])
                .sum();
            sum / xs.len() as f64
        })
        .collect();
    means.sort_by(f64::total_cmp);
    (means[25], means[974])
}

/// Everything `bench` needs besides the corpus.
pub struct BenchArgs<'a> {
    /// Our codec.
    pub ours: Method,
    /// MBB task id.
    pub task: &'a str,
    /// Command recorded in `generated_by`.
    pub generated_by: String,
    /// Extra top-level sections (anomaly evaluation and so on).
    pub extra: Vec<(&'static str, Value)>,
}

/// Results on external corpora (not part of the aggregate points): per method, compressed
/// bytes and bits per byte, each round trip verified.
pub fn run_external(inputs: &[Input]) -> Result<Value> {
    let mut methods = vec![Method {
        name: "ours",
        compress: |d| {
            Ok(laplace_core::container::compress(
                d,
                laplace_core::model::Config::default(),
            ))
        },
        decompress: |d| Ok(laplace_core::container::decompress(d, 1 << 36)?),
    }];
    methods.extend(baselines());
    let mut out = Vec::new();
    for input in inputs {
        let mut results = serde_json::Map::new();
        for m in &methods {
            let cell = run_cell(m, &input.data)?;
            if !cell.lossless {
                bail!("{} did not round-trip {}", m.name, input.name);
            }
            let bpb = 8.0 * cell.bytes as f64 / input.data.len().max(1) as f64;
            eprintln!(
                "  {:<34} {:<18} {:>9} -> {:>9} bytes  {:.4} bpb  {} ms",
                input.name,
                m.name,
                input.data.len(),
                cell.bytes,
                bpb,
                cell.millis
            );
            results.insert(
                m.name.to_string(),
                json!({ "bytes": cell.bytes, "bits_per_byte": round4(bpb), "seconds": round4(cell.millis as f64 / 1000.0) }),
            );
        }
        out.push(json!({ "file": input.name, "bytes": input.data.len(), "results": results }));
    }
    Ok(Value::Array(out))
}

/// Run the benchmark and return the MBB document.
pub fn run(inputs: &[Input], args: BenchArgs<'_>) -> Result<Value> {
    let mut methods = vec![args.ours];
    methods.extend(baselines());
    let mut per_file = Vec::new();
    let mut totals = vec![(0usize, 0usize, Vec::<f64>::new()); methods.len()];
    for input in inputs {
        let mut results = serde_json::Map::new();
        for (k, m) in methods.iter().enumerate() {
            let cell = run_cell(m, &input.data)?;
            if !cell.lossless {
                bail!("{} did not round-trip {}", m.name, input.name);
            }
            let bpb = 8.0 * cell.bytes as f64 / input.data.len().max(1) as f64;
            eprintln!(
                "  {:<34} {:<18} {:>9} -> {:>9} bytes  {:.4} bpb  {} ms",
                input.name,
                m.name,
                input.data.len(),
                cell.bytes,
                bpb,
                cell.millis
            );
            totals[k].0 += input.data.len();
            totals[k].1 += cell.bytes;
            totals[k].2.push(if cell.lossless { 1.0 } else { 0.0 });
            results.insert(
                m.name.to_string(),
                json!({ "bytes": cell.bytes, "bits_per_byte": round4(bpb) }),
            );
        }
        per_file.push(json!({ "file": input.name, "bytes": input.data.len(), "results": results }));
    }
    let runs: Vec<Value> = methods
        .iter()
        .zip(&totals)
        .map(|(m, (raw, packed, ok))| {
            let quality = ok.iter().sum::<f64>() / ok.len().max(1) as f64;
            let (lo, hi) = bootstrap_ci(ok, SEED);
            json!({
                "method": m.name,
                "points": [{
                    "budget": round4(8.0 * *packed as f64 / (*raw).max(1) as f64),
                    "quality": quality,
                    "ci_low": lo,
                    "ci_high": hi,
                    "n": ok.len(),
                }],
            })
        })
        .collect();
    let mut doc = json!({
        "mbb_version": 1,
        "protocol": "laplace-daemon",
        "protocol_version": env!("CARGO_PKG_VERSION"),
        "task": args.task,
        "quality_metric": "lossless_roundtrip_rate",
        "budget_unit": "bits_per_byte",
        "runs": runs,
        "environment": {
            "rust_edition": "2024",
            "platform": format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
            "seed": SEED,
        },
        "generated_by": args.generated_by,
        "notes": "Each point aggregates every corpus file: budget = 8 * total compressed bytes / total input bytes. Quality is the fraction of files that decompress byte-for-byte; bootstrap 95% CIs over 1,000 seeded resamples of files.",
        "corpus": per_file,
    });
    if let Some(obj) = doc.as_object_mut() {
        for (k, v) in args.extra {
            obj.insert(k.to_string(), v);
        }
    }
    Ok(doc)
}
