import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { describe, expect, it } from "vitest";

// Seeded fuzzing of the WebAssembly decoder: every malformed .ld must fail with an ordinary
// error (or decode to something whose CRC matches), never trap (a Rust panic) or hang.

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

interface Wasm {
  compress(data: Uint8Array, level: number): Uint8Array;
  decompress(ld: Uint8Array): Uint8Array;
}

describe("decoder fuzzing", () => {
  it("fails safely on malformed .ld files", async () => {
    const root = `${process.cwd()}/public`;
    const mod = (await import(pathToFileURL(`${root}/wasm/laplace.js`).href)) as Wasm & {
      initSync(input: { module: BufferSource }): unknown;
    };
    mod.initSync({ module: readFileSync(`${root}/wasm/laplace_bg.wasm`) });
    const rng = mulberry32(20261208);
    const int = (n: number) => Math.floor(rng() * n);
    const enc = new TextEncoder();
    const inputs = [
      new Uint8Array(0),
      new Uint8Array([42]),
      enc.encode("AAAA".repeat(100)),
      Uint8Array.from({ length: 1024 }, () => int(256)),
      enc.encode("2026-01-01T12:00:00Z INFO request ok id=17\n".repeat(60)),
    ];
    const valid = inputs.map((d) => mod.compress(d, 1));
    const variants: { kind: string; data: Uint8Array }[] = [];
    const add = (kind: string, data: Uint8Array) => variants.push({ kind, data });
    for (const [v, file] of valid.entries()) {
      for (let k = 0; k < 60; k++) {
        const m = new Uint8Array(file);
        const at = int(m.length);
        m[at] = (m[at] ?? 0) ^ (1 << int(8));
        add(`file ${v}: bit flip at ${at}`, m);
      }
      for (let k = 0; k < 22; k++) {
        const m = new Uint8Array(file);
        m[k] = (m[k] ?? 0) ^ (1 + int(255));
        add(`file ${v}: header byte ${k}`, m);
      }
      for (let len = 0; len <= 30; len++) add(`file ${v}: truncated to ${len}`, file.slice(0, len));
      add(`file ${v}: truncated payload`, file.slice(0, Math.max(22, file.length - 1 - int(4))));
      const tail = Uint8Array.from({ length: 16 + int(64) }, () => int(256));
      add(`file ${v}: appended garbage`, new Uint8Array([...file, ...tail]));
      for (const n of [0n, 1n << 32n, 1n << 40n, (1n << 53n) - 1n, (1n << 64n) - 1n]) {
        const m = new Uint8Array(file);
        new DataView(m.buffer).setBigUint64(10, n, true);
        add(`file ${v}: length ${n}`, m);
      }
      for (const [at, value, what] of [
        [0, 0x58, "magic"],
        [4, 2, "version"],
        [5, 0, "level 0"],
        [5, 4, "level 4"],
      ] as const) {
        const m = new Uint8Array(file);
        m[at] = value;
        add(`file ${v}: ${what}`, m);
      }
      const noise = new Uint8Array(file);
      for (let i = 22; i < noise.length; i++) noise[i] = int(256);
      add(`file ${v}: random payload`, noise);
    }
    expect(variants.length).toBeGreaterThanOrEqual(600);

    const failures: string[] = [];
    for (const { kind, data } of variants) {
      const t = performance.now();
      try {
        const out = mod.decompress(data);
        if (!(out instanceof Uint8Array)) failures.push(`${kind}: returned a non-array`);
      } catch (e) {
        if (e instanceof WebAssembly.RuntimeError || String(e).includes("unreachable")) {
          failures.push(`${kind}: trapped (${String(e)})`);
        }
      }
      const ms = performance.now() - t;
      if (ms > 2000) failures.push(`${kind}: took ${ms.toFixed(0)} ms`);
    }
    expect(failures).toEqual([]);
  }, 120_000);
});
