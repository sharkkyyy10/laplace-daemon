//! `laplace`: command-line front end for the Laplace Daemon compressor.

mod bench;

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use laplace_core::model::Config;
use laplace_core::{codec, synth};

const USAGE: &str = "usage:
  laplace synth <corpus-dir> <labels-dir>          write the seeded synthetic corpora
  laplace bench <corpus-dir> --out <mbb.json> [--quick | --full]";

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
    Ok(())
}

/// Length-prefixed raw payload; replaced by the `.ld` container once it exists.
fn ours_compress(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = (data.len() as u64).to_le_bytes().to_vec();
    out.extend(codec::encode(data, Config::default()));
    Ok(out)
}

fn ours_decompress(packed: &[u8]) -> Result<Vec<u8>> {
    let (len, payload) = packed.split_at_checked(8).context("truncated payload")?;
    let mut n = [0u8; 8];
    n.copy_from_slice(len);
    let n = usize::try_from(u64::from_le_bytes(n))?;
    Ok(codec::decode(payload, n, Config::default()))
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
            extra: Vec::new(),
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
        "synth" => cmd_synth(args),
        "bench" => cmd_bench(args),
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => bail!("unknown command '{other}'\n{USAGE}"),
    }
}
