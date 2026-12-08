# Contributing

Thanks for helping. Every change goes through the same quality gate the maintainers use.

## Set up once

Requirements: Node 22 or newer with npm, Rust stable via rustup, git, curl and bash.

```bash
bash scripts/setup.sh
git config core.hooksPath scripts/hooks
```

`setup.sh` adds `rustfmt`, `clippy` and the `wasm32-unknown-unknown` target, installs the site's
dependencies and the Playwright Chromium browser. It is idempotent.

## Before every commit

```bash
bash scripts/check.sh
```

It runs `cargo fmt`, `clippy -D warnings`, all Rust tests, the WebAssembly build, a quick benchmark
with a result-schema check, the site's lint, type check, unit and end-to-end tests, and a deploy dry
run. A pull request is reviewed only once it passes.

## Ground rules

- `crates/laplace-core` must stay free of floating point: encoder and decoder have to agree to the
  bit on every platform. A test enforces this.
- Any change to the model changes the compressed bytes. Update `tests/golden.txt` deliberately and
  say why in the commit message.
- No `unwrap()` or `expect()` outside tests, and no `unsafe`.
- Numbers in the README or on the site must come from a committed result file.
- Commit messages follow Conventional Commits (`feat:`, `fix:`, `docs:` and so on).
