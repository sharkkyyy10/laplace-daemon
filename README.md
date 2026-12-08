# Laplace Daemon

> Spend bits only where the world surprises you.

A bit-exact, integer-only predictive compressor with a surprise map that doubles as an anomaly detector.

**Status:** under construction. The compressor, measured results and live site arrive phase by phase (see [docs/BUILD_PLAN.md](docs/BUILD_PLAN.md)). No result is claimed until it comes from a committed result file.

## Development

```bash
bash scripts/setup.sh   # once: toolchains, site dependencies, browsers
bash scripts/check.sh   # the quality gate: Rust, WebAssembly, benchmark schema, site, deploy dry run
```

## License

MIT
