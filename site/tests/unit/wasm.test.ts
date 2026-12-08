import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { describe, expect, it } from "vitest";
import { sha256Hex } from "../../src/lib/wasm";

// The WebAssembly build must produce exactly the bytes the native build pinned.
describe("wasm build is bit-exact with the native build", () => {
  it("reproduces golden hashes and round-trips", async () => {
    const root = `${process.cwd()}/public`;
    const mod = await import(pathToFileURL(`${root}/wasm/laplace.js`).href);
    mod.initSync({ module: readFileSync(`${root}/wasm/laplace_bg.wasm`) });
    const golden = JSON.parse(readFileSync(`${root}/data/golden-hashes.json`, "utf8")) as {
      samples: Record<string, { file: string; sha256: string }>;
    };
    for (const s of Object.values(golden.samples)) {
      const text = readFileSync(`${root}/data/samples/${s.file}`);
      const ld = mod.compress(new Uint8Array(text), 3) as Uint8Array;
      expect(await sha256Hex(ld)).toBe(s.sha256);
      expect(Buffer.from(mod.decompress(ld) as Uint8Array).equals(text)).toBe(true);
      const costs = mod.byte_costs(new Uint8Array(text), 3) as Uint32Array;
      expect(costs.length).toBe(text.length);
    }
  }, 60_000);
});
