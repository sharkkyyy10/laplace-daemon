# Laplace Daemon

> Spend bits only where the world surprises you.

A bit-exact, integer-only predictive compressor with a surprise map that doubles as an anomaly detector.

**Live:** https://laplace-daemon.shantpaulchanditala.workers.dev

![The surprise map: a log shaded by what each character cost, with the injected anomalies listed underneath](docs/surprise-map.png)

## What it is, and what it is not

A predictor estimates every next bit, and arithmetic coding pays −log₂ p bits for what actually happens, so the file size approaches the model's cross-entropy. **It never beats the entropy of the source**, and nothing here claims otherwise. Laplace Daemon is a small, readable member of the context-mixing family (PAQ, lpaq, cmix) built for two properties rather than record ratios:

1. **Bit-exact reproducibility.** The core is integer-only: fixed-point logistic mixing, integer squash/stretch tables, integer learning rates. CI compresses the corpus on Linux x64, Linux arm64, macOS arm64 and Windows x64, requires identical SHA-256 hashes, and has every platform decode every other platform's files. The site's WebAssembly build reproduces the hashes pinned from the native build. The PAQ family is already integer-based, so this is a property kept and verified, not a new idea.
2. **The surprise map.** Every byte's cost in bits, measured before the byte updates the model, which is exactly what the coder pays. In logs, the expensive lines are the unusual ones.

## Results

Every number below comes from [`results/mbb.json`](results/mbb.json), produced by `cargo run --release -p laplace-cli -- bench bench/corpus --full --out results/mbb.json`. Every method round-trips every file. Bits per byte, lower is better:

| file | bytes | Laplace Daemon | gzip -9 | xz -9 | zstd -19 |
|---|---:|---:|---:|---:|---:|
| book-frankenstein.txt | 421,540 | **2.073** | 3.039 | 2.580 | 2.611 |
| book-pride-and-prejudice.txt | 737,949 | **1.852** | 2.870 | 2.341 | 2.370 |
| book-sherlock-holmes.txt | 575,803 | **2.028** | 3.027 | 2.518 | 2.551 |
| source-laplace-core.rs.txt | 58,709 | **2.112** | 2.501 | 2.356 | 2.388 |
| synthetic-app.log | 589,859 | **0.656** | 1.261 | 1.001 | 1.045 |
| weather-stations.csv | 308,102 | **0.519** | 1.351 | 0.820 | 0.964 |
| bundled corpus (aggregate) | 2,691,962 | **1.515** | 2.395 | 1.949 | 1.996 |
| enwik8 (not in the aggregate) | 100,000,000 | **1.962** | 2.917 | 1.989 | 2.155 |

Honest reading:

- It beats xz -9 by about 20% on the books, and by a hair (1.4%) on enwik8. It is far below cmix and the neural compressors, which this repository does not measure.
- It is slow: compressing and then decompressing enwik8 took 120 s, against 84 s for xz -9, 50 s for zstd -19 and 4 s for gzip -9 (same machine, single thread).
- **Anomaly ranking** on the synthetic log (7,000 lines, 40 injected anomalies): 8 of the 10 most surprising lines are injected anomalies, 14 of the top 20, 24 of the top 40. The two misses in the top 10 are the first two lines of the file: the model starts cold.

## Surprise-gated retention

```bash
laplace retain app.log --out retained.ld --report report.json   # default budget 12%
laplace restore retained.ld app.restored.log
```

The most surprising lines are kept verbatim. Every other line becomes a template id plus parameters, stored column by column, either exactly (restore is byte-for-byte) or as per-column summaries (restore shows the template). Measured on the synthetic log:

| budget | injected anomalies kept | exact parameters, vs a plain .ld | summaries, share of the original | summaries, vs a plain .ld |
|---:|---:|---:|---:|---:|
| 3% | 36 of 40 | 93.7% | 1.47% | 18.0% |
| 5% | 37 of 40 | 95.3% | 1.78% | 21.7% |
| 12% | 40 of 40 | 99.5% | 2.75% | 33.6% |

- **The guarantee is calibrated, not universal.** Keeping every injected anomaly needs 11.44% of the lines, because a repeated anomaly stops being surprising after its first occurrence. The default budget is therefore 12%. Lines above an absolute threshold can also be forced in with `--min-bpb`.
- Exact templating saves little over plain context mixing: the model already predicts the parameters well. The savings come from summaries, which give up the exact routine values.

## Twin divergence

```bash
laplace twin baseline.log canary.log --out divergence.json
```

The model is trained on the baseline, frozen, and used to score the canary without learning. Canary lines are grouped by template and ranked by excess bits over the baseline's own self-score, plus a frequency-shift term. On seeded 3,000-line pairs, a new error type ranks 2nd, a tenfold frequency shift 6th and a parameter shift 9th. Identical logs give a divergence of exactly 0.

Limitation: the single divergence score is weak. A fresh sample of unchanged traffic already scores 0.137 bits per byte, because the self-score is measured on text the model has memorised. Read the ranking, not the score. The feature is on by default; build with `MOONSHOT=0` (CLI) or `VITE_MOONSHOT=0` (site) to hide it.

## Quickstart

```bash
cargo build --release -p laplace-cli
./target/release/laplace c input.txt input.ld          # compress (--level 1..3)
./target/release/laplace d input.ld input.out          # decompress, CRC-32 verified
./target/release/laplace surprise app.log --lines --out map.json
```

Release binaries for the four platforms are attached to tagged GitHub releases.

## How it works

- Each byte is coded as 8 binary decisions, most significant bit first.
- Eight context models predict each bit: orders 0–4 and 6, a word model, and a column model (position in the line plus the byte above it).
- Each model is a hashed table of 2^22 16-bit counters (a 12-bit probability plus a 4-bit confidence count), in 16-slot nibble buckets with a check word.
- A gated logistic mixer combines them in 16.16 fixed point, with a weight set chosen by the partial byte and an integer learning-rate shift.
- Two adaptive probability maps refine the result, and a 32-bit carryless arithmetic coder writes it.
- Encoder and decoder learn identically as they go, so there is no model file to download.
- The container: magic `LDMN`, version, level, model-configuration hash, original length, CRC-32, payload.

`crates/laplace-core` is `no_std` and contains no floating point; a test greps the crate, and `clippy::float_arithmetic` is denied.

## Builds on

Close prior art exists; what is new is the combination and the product, not a technique.

- PAQ, lpaq and cmix: context mixing.
- NNCP and ts_zip: neural compression.
- "Language Modeling Is Compression" (2023).
- CLP: compressed log stores.
- Mezmo and Elastic: log-reduction pipelines.
- lean-ctx: filtering model context.
- OpsMx: canary log comparison by clusters.
- Compression distance and cross-entropy (classical).

## Honest limits

- It cannot beat entropy, it is far below the state of the art in ratio, and it is slower than general-purpose compressors.
- It starts cold: the first lines of any file look surprising.
- Surprise is not importance: random tokens cost bits without being anomalous, and repeated failures stop being surprising.
- The anomaly, retention and twin numbers come from seeded synthetic logs, not production traffic.

## Privacy

The site runs entirely in your browser: pasted text is never uploaded, stored or logged, and the page loads no third-party scripts, fonts or analytics. The CLI is offline; only `bench --full` downloads enwik8 from mattmahoney.net.

## Development

```bash
bash scripts/setup.sh   # once: toolchains, site dependencies, browsers
bash scripts/check.sh   # the quality gate: Rust, WebAssembly, benchmark schema, site, deploy dry run
```

See [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md) and [CITATION.cff](CITATION.cff). MIT licensed.
