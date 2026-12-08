//! `laplace`: command-line front end for the Laplace Daemon compressor.

mod bench;

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use laplace_core::model::Config;
use laplace_core::retain::{self, ParamMode};
use laplace_core::surprise::{self, LineScore};
use laplace_core::tables::COST_SHIFT;
use laplace_core::{container, synth, twin};
use serde_json::json;

const USAGE: &str = "usage:
  laplace c <in> <out.ld> [--level 1..3]           compress (levels change table sizes only)
  laplace d <in.ld> <out>                          decompress and verify the CRC-32
  laplace surprise <in> --out <map.json> [--lines] [--top N] [--level 1..3]
                                                   bits per byte, per line and the top-N surprising lines
  laplace retain <log> --out <retained.ld> [--budget 12%] [--params exact|summary]
                 [--min-bpb B] [--labels anomalies.txt] [--report report.json]
                                                   keep surprising lines verbatim, template the rest
  laplace restore <retained.ld> <out>              rebuild the log from a retained file
  laplace twin <baseline.log> <canary.log> [--out report.json] [--top N] [--level 1..3]
                                                   rank how the canary's behaviour diverges from the baseline
  laplace hash <file>...                           SHA-256 of each file, one per line
  laplace synth <corpus-dir> <labels-dir> [--site <data-dir>]
                                                   write the seeded synthetic corpora (and site samples)
  laplace bench <corpus-dir> --out <mbb.json> [--quick | --full]
                                                   --full also benchmarks enwik8 (downloaded to data/)";

/// The twin moonshot is on unless the binary was built with `MOONSHOT=0`.
fn moonshot() -> bool {
    option_env!("MOONSHOT") != Some("0")
}

/// Minimal argument cursor: positional arguments plus `--flag [value]` options.
struct Args {
    items: Vec<String>,
}

impl Args {
    fn flag(&mut self, name: &str) -> bool {
        if let Some(i) = self.items.iter().position(|a| a == name) {
            self.items.remove(i);
            true
        } else {
            false
        }
    }
    fn value(&mut self, name: &str) -> Result<Option<String>> {
        if let Some(i) = self.items.iter().position(|a| a == name) {
            if i + 1 >= self.items.len() {
                bail!("{name} needs a value");
            }
            let v = self.items.remove(i + 1);
            self.items.remove(i);
            Ok(Some(v))
        } else {
            Ok(None)
        }
    }
    fn positional(&mut self, what: &str) -> Result<String> {
        match self.items.iter().position(|a| !a.starts_with("--")) {
            Some(i) => Ok(self.items.remove(i)),
            None => bail!("missing {what}\n{USAGE}"),
        }
    }
    fn finish(self) -> Result<()> {
        if let Some(extra) = self.items.first() {
            bail!("unexpected argument: {extra}\n{USAGE}");
        }
        Ok(())
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
}

fn cmd_synth(mut a: Args) -> Result<()> {
    let site = a.value("--site")?.map(PathBuf::from);
    let corpus = PathBuf::from(a.positional("corpus dir")?);
    let labels = PathBuf::from(a.positional("labels dir")?);
    a.finish()?;
    let log = synth::logs(&synth::LogSpec::default());
    write(&corpus.join("synthetic-app.log"), log.text.as_bytes())?;
    let mut lab = String::new();
    for n in &log.anomalies {
        lab.push_str(&format!("{n}\n"));
    }
    write(&labels.join("synthetic-app.anomalies.txt"), lab.as_bytes())?;
    write(
        &corpus.join("weather-stations.csv"),
        synth::csv(1234, 6000).as_bytes(),
    )?;
    eprintln!(
        "wrote synthetic corpora to {} and labels to {}",
        corpus.display(),
        labels.display()
    );
    if let Some(dir) = site {
        site_samples(&corpus, &dir)?;
    }
    Ok(())
}

/// Small samples for the site, plus the SHA-256 of each one's `.ld` from this native build,
/// which the browser's WebAssembly build must reproduce exactly.
fn site_samples(corpus: &Path, dir: &Path) -> Result<()> {
    let logs = synth::logs(&synth::LogSpec {
        seed: 77,
        lines: 400,
        anomalies: 6,
        warmup_lines: 120,
    });
    let book = fs::read_to_string(corpus.join("book-pride-and-prejudice.txt"))?;
    let start = book
        .find("It is a truth universally")
        .context("book sample start")?;
    let mut end = (start + 6000).min(book.len());
    while !book.is_char_boundary(end) {
        end -= 1;
    }
    let end = book[start..end]
        .rfind("\n\n")
        .map_or(end, |i| start + i + 1);
    let samples = [
        ("logs", "logs.txt", logs.text.clone()),
        ("book", "book.txt", book[start..end].to_string()),
        ("csv", "csv.txt", synth::csv(9, 400)),
    ];
    let mut golden = serde_json::Map::new();
    for (key, file, text) in samples {
        write(&dir.join("samples").join(file), text.as_bytes())?;
        if key == "logs" {
            let (base, canary) = synth::twin_pair(5, 400, synth::Change::NewError);
            write(&dir.join("samples/twin-baseline.txt"), base.as_bytes())?;
            write(&dir.join("samples/twin-canary.txt"), canary.as_bytes())?;
            let labels: String = logs.anomalies.iter().map(|n| format!("{n}\n")).collect();
            write(&dir.join("samples/logs.anomalies.txt"), labels.as_bytes())?;
        }
        let ld = container::compress(text.as_bytes(), Config::default());
        golden.insert(
            key.to_string(),
            json!({ "file": file, "sha256": sha256_hex(&ld), "bytes": ld.len() }),
        );
    }
    let doc = json!({ "level": 3, "samples": golden });
    write(
        &dir.join("golden-hashes.json"),
        format!("{}\n", serde_json::to_string_pretty(&doc)?).as_bytes(),
    )?;
    eprintln!("wrote site samples and golden hashes to {}", dir.display());
    Ok(())
}

/// Largest original size `d` will reconstruct (guards against hostile headers).
const MAX_OUTPUT: u64 = 1 << 36;

fn ours_compress(data: &[u8]) -> Result<Vec<u8>> {
    Ok(container::compress(data, Config::default()))
}

fn ours_decompress(packed: &[u8]) -> Result<Vec<u8>> {
    Ok(container::decompress(packed, MAX_OUTPUT)?)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("reading {}", path.display()))
}

fn cmd_c(mut a: Args) -> Result<()> {
    let level = match a.value("--level")? {
        Some(v) => v
            .parse::<u8>()
            .ok()
            .filter(|l| (1..=3).contains(l))
            .context("--level must be 1, 2 or 3")?,
        None => 3,
    };
    let input = PathBuf::from(a.positional("input")?);
    let output = PathBuf::from(a.positional("output")?);
    a.finish()?;
    let data = read(&input)?;
    let ld = container::compress(&data, Config::new(level));
    write(&output, &ld)?;
    eprintln!(
        "{} -> {}: {} -> {} bytes ({:.4} bits per byte)",
        input.display(),
        output.display(),
        data.len(),
        ld.len(),
        8.0 * ld.len() as f64 / data.len().max(1) as f64
    );
    Ok(())
}

fn cmd_d(mut a: Args) -> Result<()> {
    let input = PathBuf::from(a.positional("input")?);
    let output = PathBuf::from(a.positional("output")?);
    a.finish()?;
    let ld = read(&input)?;
    let data = container::decompress(&ld, MAX_OUTPUT)
        .with_context(|| format!("decoding {}", input.display()))?;
    write(&output, &data)?;
    eprintln!(
        "{} -> {}: {} bytes, CRC-32 verified",
        input.display(),
        output.display(),
        data.len()
    );
    Ok(())
}

fn bits(q16: u64) -> f64 {
    q16 as f64 / f64::from(1u32 << COST_SHIFT)
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn line_json(data: &[u8], l: &LineScore) -> serde_json::Value {
    let text = String::from_utf8_lossy(&data[l.start..l.start + l.len]);
    json!({
        "line": l.index + 1,
        "bits": round3(bits(l.cost)),
        "bytes": l.len,
        "bits_per_byte": round3(bits(l.cost) / l.len.max(1) as f64),
        "text": text.trim_end_matches('\n'),
    })
}

fn parse_level(a: &mut Args) -> Result<u8> {
    match a.value("--level")? {
        Some(v) => v
            .parse::<u8>()
            .ok()
            .filter(|l| (1..=3).contains(l))
            .context("--level must be 1, 2 or 3"),
        None => Ok(3),
    }
}

fn cmd_surprise(mut a: Args) -> Result<()> {
    let out = PathBuf::from(a.value("--out")?.context("--out <map.json> is required")?);
    let top_n: usize = a
        .value("--top")?
        .map(|v| v.parse())
        .transpose()?
        .unwrap_or(20);
    let level = parse_level(&mut a)?;
    let lines = a.flag("--lines");
    let input = PathBuf::from(a.positional("input")?);
    a.finish()?;
    let data = read(&input)?;
    let cfg = Config::new(level);
    let costs = surprise::byte_costs(&data, cfg);
    let total: u64 = costs.iter().map(|&c| u64::from(c)).sum();
    let mut doc = json!({
        "file": input.display().to_string(),
        "level": level,
        "bytes": data.len(),
        "total_bits": round3(bits(total)),
        "bits_per_byte": round3(bits(total) / data.len().max(1) as f64),
        "unit": "bits",
        "byte_bits": costs.iter().map(|&c| round3(bits(u64::from(c)))).collect::<Vec<_>>(),
    });
    if lines {
        let scores = surprise::line_scores(&data, &costs);
        let top = surprise::top_lines(&scores, top_n, 8);
        doc["lines"] = json!({
            "count": scores.len(),
            "bits": scores.iter().map(|l| round3(bits(l.cost))).collect::<Vec<_>>(),
            "top": top.iter().map(|l| line_json(&data, l)).collect::<Vec<_>>(),
        });
        eprintln!(
            "the daemon found these (top {} of {} lines by bits per byte):",
            top.len(),
            scores.len()
        );
        for l in top.iter().take(10) {
            let j = line_json(&data, l);
            eprintln!(
                "  {:>6}  {:>6.2} bpb  {}",
                l.index + 1,
                j["bits_per_byte"],
                j["text"].as_str().unwrap_or("")
            );
        }
    }
    write(
        &out,
        format!("{}\n", serde_json::to_string(&doc)?).as_bytes(),
    )?;
    eprintln!(
        "{}: {} bytes, {:.4} bits per byte -> {}",
        input.display(),
        data.len(),
        bits(total) / data.len().max(1) as f64,
        out.display()
    );
    Ok(())
}

/// Precision@k of the surprise ranking for every corpus file that has a label file.
fn anomaly_section(dir: &Path, inputs: &[bench::Input]) -> Result<serde_json::Value> {
    let labels = dir.join("../labels");
    let mut out = Vec::new();
    for input in inputs {
        let stem = input
            .name
            .rsplit_once('.')
            .map_or(input.name.as_str(), |(s, _)| s);
        let path = labels.join(format!("{stem}.anomalies.txt"));
        if !path.exists() {
            continue;
        }
        let mut anomalies: Vec<usize> = fs::read_to_string(&path)?
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.trim().parse::<usize>())
            .collect::<Result<_, _>>()?;
        anomalies.sort_unstable();
        let costs = surprise::byte_costs(&input.data, Config::default());
        let lines = surprise::line_scores(&input.data, &costs);
        // Only labels inside the (possibly truncated) input count.
        anomalies.retain(|&n| n <= lines.len());
        let mut at = serde_json::Map::new();
        for k in [10usize, 20, 40] {
            let (hits, used) = surprise::precision_at(&lines, &anomalies, k);
            at.insert(k.to_string(), json!({ "hits": hits, "k": used, "precision": round3(hits as f64 / used.max(1) as f64) }));
        }
        out.push(json!({
            "file": input.name,
            "lines": lines.len(),
            "labelled_anomalies": anomalies.len(),
            "ranking": "lines by bits per byte under the online model, measured before each line updates it",
            "precision_at": at,
        }));
    }
    Ok(serde_json::Value::Array(out))
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn cmd_hash(a: Args) -> Result<()> {
    if a.items.is_empty() {
        bail!("missing files\n{USAGE}");
    }
    for f in &a.items {
        let p = PathBuf::from(f);
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        println!("{}  {name}", sha256_hex(&read(&p)?));
    }
    Ok(())
}

/// enwik8 (the first 10^8 bytes of an English Wikipedia dump), fetched once into `data/`.
fn enwik8() -> Result<Option<bench::Input>> {
    let path = PathBuf::from("data/enwik8");
    if !path.exists() {
        fs::create_dir_all("data")?;
        eprintln!("downloading enwik8 into data/ (about 36 MB)");
        let ok = std::process::Command::new("curl")
            .args([
                "-sSfL",
                "-o",
                "data/enwik8.zip",
                "https://mattmahoney.net/dc/enwik8.zip",
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            && std::process::Command::new("unzip")
                .args(["-o", "-q", "data/enwik8.zip", "-d", "data"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
        if !ok {
            eprintln!("warning: could not fetch enwik8 (needs curl and unzip); skipping it");
            return Ok(None);
        }
    }
    let data = read(&path)?;
    if data.len() != 100_000_000 {
        bail!("data/enwik8 is not the expected 100,000,000 bytes");
    }
    Ok(Some(bench::Input {
        name: "enwik8".into(),
        data,
    }))
}

fn parse_budget(v: &str) -> Result<u32> {
    let pct: f64 = v
        .trim_end_matches('%')
        .parse()
        .context("--budget takes a percentage such as 5%")?;
    if !(0.0..=100.0).contains(&pct) {
        bail!("--budget must be between 0% and 100%");
    }
    Ok((pct * 100.0).round() as u32)
}

fn read_labels(path: &Path) -> Result<Vec<usize>> {
    let mut v: Vec<usize> = fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().parse::<usize>())
        .collect::<Result<_, _>>()?;
    v.sort_unstable();
    Ok(v)
}

/// Retention summary as JSON (shared by `retain` and the benchmark).
fn retain_json(
    data: &[u8],
    opts: retain::Options,
    labels: Option<&[usize]>,
) -> (Vec<u8>, serde_json::Value) {
    let (ld, stats) = retain::retain(data, opts);
    let plain = container::compress(data, opts.config).len();
    let mut doc = json!({
        "lines": stats.lines,
        "kept_lines": stats.kept.len(),
        "kept_ratio": round4(stats.kept.len() as f64 / stats.lines.max(1) as f64),
        "budget": round4(f64::from(opts.budget_bp) / 10_000.0),
        "threshold_bits_per_byte": if stats.threshold_q16 == u64::MAX { serde_json::Value::Null } else { json!(round3(bits(stats.threshold_q16))) },
        "params": match opts.params { ParamMode::Exact => "exact", ParamMode::Summary => "summary" },
        "templates": stats.templates,
        "original_bytes": stats.original_bytes,
        "retained_bytes": ld.len(),
        "plain_ld_bytes": plain,
        "storage_ratio": round4(ld.len() as f64 / stats.original_bytes.max(1) as f64),
        "storage_vs_plain_ld": round4(ld.len() as f64 / plain.max(1) as f64),
    });
    if let Some(anomalies) = labels {
        let (hits, total) = retain::recall(&stats.kept, anomalies);
        doc["labelled_anomalies"] = json!(total);
        doc["anomalies_kept_verbatim"] = json!(hits);
        doc["recall"] = json!(round4(hits as f64 / total.max(1) as f64));
        doc["calibrated_budget_for_recall_0_99"] = json!(round4(
            f64::from(retain::calibrate(data, anomalies, 99, 100, opts.config)) / 10_000.0
        ));
    }
    (ld, doc)
}

fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn cmd_retain(mut a: Args) -> Result<()> {
    let out = PathBuf::from(
        a.value("--out")?
            .context("--out <retained.ld> is required")?,
    );
    let budget_bp = match a.value("--budget")? {
        Some(v) => parse_budget(&v)?,
        None => retain::CALIBRATED_BUDGET_BP,
    };
    let params = match a.value("--params")?.as_deref() {
        None | Some("exact") => ParamMode::Exact,
        Some("summary") => ParamMode::Summary,
        Some(other) => bail!("--params must be exact or summary, not {other}"),
    };
    let floor_q16 = a
        .value("--min-bpb")?
        .map(|v| {
            v.parse::<f64>()
                .map(|b| (b * f64::from(1u32 << COST_SHIFT)) as u64)
        })
        .transpose()?;
    let labels = a.value("--labels")?.map(PathBuf::from);
    let report = a.value("--report")?.map(PathBuf::from);
    let level = parse_level(&mut a)?;
    let input = PathBuf::from(a.positional("input")?);
    a.finish()?;
    let data = read(&input)?;
    let labels = labels.map(|p| read_labels(&p)).transpose()?;
    let opts = retain::Options {
        budget_bp,
        floor_q16,
        params,
        config: Config::new(level),
    };
    let (ld, doc) = retain_json(&data, opts, labels.as_deref());
    write(&out, &ld)?;
    let text = format!("{}\n", serde_json::to_string_pretty(&doc)?);
    match report {
        Some(p) => write(&p, text.as_bytes())?,
        None => print!("{text}"),
    }
    eprintln!(
        "kept {} of {} lines verbatim; {} -> {} bytes",
        doc["kept_lines"], doc["lines"], doc["original_bytes"], doc["retained_bytes"]
    );
    Ok(())
}

fn cmd_restore(mut a: Args) -> Result<()> {
    let input = PathBuf::from(a.positional("input")?);
    let output = PathBuf::from(a.positional("output")?);
    a.finish()?;
    let r = retain::restore(&read(&input)?, MAX_OUTPUT)
        .with_context(|| format!("restoring {}", input.display()))?;
    write(&output, &r.text)?;
    eprintln!(
        "{} -> {}: {} bytes ({})",
        input.display(),
        output.display(),
        r.text.len(),
        if r.exact {
            "exact"
        } else {
            "approximate: routine lines show templates with <*> slots"
        }
    );
    Ok(())
}

/// Retention trade-offs on every labelled corpus file.
fn retention_section(dir: &Path, inputs: &[bench::Input]) -> Result<serde_json::Value> {
    let mut out = Vec::new();
    for input in inputs {
        let stem = input
            .name
            .rsplit_once('.')
            .map_or(input.name.as_str(), |(s, _)| s);
        let path = dir.join("../labels").join(format!("{stem}.anomalies.txt"));
        if !path.exists() {
            continue;
        }
        let mut labels = read_labels(&path)?;
        let n_lines = input.data.split(|&b| b == b'\n').count();
        labels.retain(|&l| l < n_lines);
        let mut rows = Vec::new();
        for bp in [300u32, 500, retain::CALIBRATED_BUDGET_BP] {
            for params in [ParamMode::Exact, ParamMode::Summary] {
                let opts = retain::Options {
                    budget_bp: bp,
                    floor_q16: None,
                    params,
                    config: Config::default(),
                };
                rows.push(retain_json(&input.data, opts, Some(&labels)).1);
            }
        }
        out.push(json!({ "file": input.name, "settings": rows }));
    }
    Ok(serde_json::Value::Array(out))
}

fn signed_bits(q16: i64) -> f64 {
    q16 as f64 / f64::from(1u32 << COST_SHIFT)
}

/// The twin report as JSON.
fn twin_json(canary: &[u8], r: &twin::Report, top: usize) -> serde_json::Value {
    json!({
        "baseline_bits_per_byte": round3(bits(r.baseline_q16)),
        "canary_bits_per_byte": round3(bits(r.canary_q16)),
        "divergence_bits_per_byte": round4(signed_bits(r.divergence_q16)),
        "ranked": r.ranked.iter().take(top).enumerate().map(|(i, g)| {
            let l = &r.lines[g.example];
            json!({
                "rank": i + 1,
                "template": String::from_utf8_lossy(&g.template),
                "canary_lines": g.canary_count,
                "baseline_lines": g.baseline_count,
                "excess_bits": round3(signed_bits(g.excess_q16)),
                "frequency_bits": round3(signed_bits(g.frequency_q16)),
                "score_bits": round3(signed_bits(g.score_q16)),
                "example": line_json(canary, l),
            })
        }).collect::<Vec<_>>(),
    })
}

fn cmd_twin(mut a: Args) -> Result<()> {
    let out = a.value("--out")?.map(PathBuf::from);
    let top: usize = a
        .value("--top")?
        .map(|v| v.parse())
        .transpose()?
        .unwrap_or(10);
    let level = parse_level(&mut a)?;
    let base_path = PathBuf::from(a.positional("baseline log")?);
    let canary_path = PathBuf::from(a.positional("canary log")?);
    a.finish()?;
    let base = read(&base_path)?;
    let canary = read(&canary_path)?;
    let r = twin::twin(&base, &canary, Config::new(level));
    let doc = twin_json(&canary, &r, top);
    eprintln!(
        "divergence {:+.4} bits per byte (baseline {:.3}, canary {:.3})",
        signed_bits(r.divergence_q16),
        bits(r.baseline_q16),
        bits(r.canary_q16)
    );
    for g in doc["ranked"].as_array().into_iter().flatten().take(10) {
        eprintln!(
            "  {:>3}  {:>10} bits  x{:<5} {}",
            g["rank"],
            g["score_bits"],
            g["canary_lines"],
            g["template"].as_str().unwrap_or("")
        );
    }
    let text = format!("{}\n", serde_json::to_string_pretty(&doc)?);
    match out {
        Some(p) => write(&p, text.as_bytes())?,
        None => print!("{text}"),
    }
    Ok(())
}

/// Twin divergence on seeded baseline/canary pairs, one per injected change.
fn twin_section() -> serde_json::Value {
    use synth::Change;
    let rows: Vec<serde_json::Value> = [
        Change::None,
        Change::NewError,
        Change::FrequencyShift,
        Change::ParameterShift,
    ]
    .into_iter()
    .map(|change| {
        let (base, canary) = synth::twin_pair(11, 3000, change);
        let r = twin::twin(base.as_bytes(), canary.as_bytes(), Config::default());
        let marker = synth::change_marker(change);
        let rank = if marker.is_empty() {
            None
        } else {
            r.ranked
                .iter()
                .position(|g| String::from_utf8_lossy(&g.template).contains(marker))
                .map(|k| k + 1)
        };
        let self_r = twin::twin(base.as_bytes(), base.as_bytes(), Config::default());
        json!({
            "change": format!("{change:?}"),
            "marker": marker,
            "rank_of_change": rank,
            "divergence_bits_per_byte": round4(signed_bits(r.divergence_q16)),
            "identical_logs_divergence": round4(signed_bits(self_r.divergence_q16)),
        })
    })
    .collect();
    json!({ "pairs": rows, "lines_per_log": 3000, "seed": 11 })
}

fn cmd_bench(mut a: Args) -> Result<()> {
    let dir = PathBuf::from(a.positional("corpus dir")?);
    let out = PathBuf::from(
        a.value("--out")?
            .unwrap_or_else(|| "results/mbb.json".into()),
    );
    let quick = a.flag("--quick");
    let full = a.flag("--full");
    a.finish()?;
    if quick && full {
        bail!("--quick and --full are exclusive");
    }
    let inputs = bench::load_corpus(&dir, quick)?;
    let external = if full {
        enwik8()?.into_iter().collect()
    } else {
        Vec::new()
    };
    let mode = if quick { "--quick" } else { "--full" };
    let doc = bench::run(
        &inputs,
        bench::BenchArgs {
            ours: bench::Method {
                name: "ours",
                compress: ours_compress,
                decompress: ours_decompress,
            },
            task: if quick {
                "lossless-bundled-corpus-quick"
            } else {
                "lossless-bundled-corpus"
            },
            generated_by: format!(
                "cargo run --release -p laplace-cli -- bench {} {mode} --out {}",
                dir.display(),
                out.display()
            ),
            extra: vec![
                ("anomaly_detection", anomaly_section(&dir, &inputs)?),
                ("retention", retention_section(&dir, &inputs)?),
                (
                    "twin",
                    if moonshot() {
                        twin_section()
                    } else {
                        serde_json::Value::Null
                    },
                ),
                ("external", bench::run_external(&external)?),
            ],
        },
    )?;
    write(
        &out,
        format!("{}\n", serde_json::to_string_pretty(&doc)?).as_bytes(),
    )?;
    eprintln!("wrote {}", out.display());
    Ok(())
}

fn main() -> Result<()> {
    let mut items: Vec<String> = std::env::args().skip(1).collect();
    if items.is_empty() {
        bail!("{USAGE}");
    }
    let cmd = items.remove(0);
    let args = Args { items };
    match cmd.as_str() {
        "c" => cmd_c(args),
        "d" => cmd_d(args),
        "surprise" => cmd_surprise(args),
        "hash" => cmd_hash(args),
        "twin" if moonshot() => cmd_twin(args),
        "retain" => cmd_retain(args),
        "restore" => cmd_restore(args),
        "synth" => cmd_synth(args),
        "bench" => cmd_bench(args),
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => bail!("unknown command '{other}'\n{USAGE}"),
    }
}
