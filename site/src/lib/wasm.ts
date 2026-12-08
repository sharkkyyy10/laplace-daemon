// Loads the laplace-core WebAssembly build (crates/laplace-wasm). Everything runs locally.

export interface LaplaceWasm {
  version(): string;
  compress(data: Uint8Array, level: number): Uint8Array;
  decompress(ld: Uint8Array): Uint8Array;
  byte_costs(data: Uint8Array, level: number): Uint32Array;
}

interface WasmModule extends LaplaceWasm {
  default(input?: { module_or_path: string | URL | BufferSource }): Promise<unknown>;
  initSync(input: { module: BufferSource }): unknown;
}

/** Costs from the core are integers in units of 2^-16 bit. */
export const COST_ONE_BIT = 65536;

export async function loadWasm(base = "/wasm/"): Promise<LaplaceWasm> {
  const mod = (await import(/* @vite-ignore */ `${base}laplace.js`)) as WasmModule;
  await mod.default({ module_or_path: `${base}laplace_bg.wasm` });
  return mod;
}

/** Per-byte costs converted to bits. */
export function costsInBits(costs: Uint32Array): Float64Array {
  return Float64Array.from(costs, (c) => c / COST_ONE_BIT);
}

/** Lower-case hex SHA-256 of `bytes` (Web Crypto, available in browsers and Node). */
export async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const copy = new Uint8Array(bytes);
  const digest = await crypto.subtle.digest("SHA-256", copy);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}
