// The surprise map: compress the text in the browser, shade every character by its cost.
import { formatBits, heat, scoreLines, topLines } from "./lib/heat";
import { costsInBits, type LaplaceWasm, sha256Hex } from "./lib/wasm";

/** Level used on the site (the same level as the CLI default). */
export const LEVEL = 3;
/** Characters with the same shade are grouped into one span; this many shades exist. */
const SHADES = 8;

export interface Golden {
  level: number;
  samples: Record<string, { file: string; sha256: string; bytes: number }>;
}

/** Group characters into runs of equal shade. Returns [text, shade, bits] triples. */
export function shadeRuns(bytes: Uint8Array, bits: ArrayLike<number>): [string, number, number][] {
  const runs: [string, number, number][] = [];
  const decoder = new TextDecoder();
  let i = 0;
  while (i < bytes.length) {
    const b = bytes[i] ?? 0;
    const width = b < 0x80 ? 1 : b >= 0xf0 ? 4 : b >= 0xe0 ? 3 : b >= 0xc0 ? 2 : 1;
    let cost = 0;
    for (let k = 0; k < width && i + k < bytes.length; k++) cost += bits[i + k] ?? 0;
    const ch = decoder.decode(bytes.subarray(i, i + width));
    const shade = Math.round(heat(cost / width) * SHADES);
    const last = runs[runs.length - 1];
    if (last && last[1] === shade && ch !== "\n") {
      last[0] += ch;
      last[2] += cost;
    } else {
      runs.push([ch, shade, cost]);
    }
    i += width;
  }
  return runs;
}

/** Gzip size via the browser's CompressionStream (default level). */
async function gzipSize(bytes: Uint8Array): Promise<number> {
  const stream = new Blob([new Uint8Array(bytes)]).stream().pipeThrough(new CompressionStream("gzip"));
  return (await new Response(stream).arrayBuffer()).byteLength;
}

function el<T extends HTMLElement>(sel: string): T {
  const e = document.querySelector<T>(sel);
  if (!e) throw new Error(`missing ${sel}`);
  return e;
}

export async function setupFigure(wasm: LaplaceWasm, golden: Golden): Promise<void> {
  const input = el<HTMLTextAreaElement>("#input");
  const sample = el<HTMLSelectElement>("#sample");
  const map = el<HTMLDivElement>("#map");
  const stat = el<HTMLParagraphElement>("#stat");
  const found = el<HTMLOListElement>("#found");
  const foundWrap = el<HTMLDivElement>("#found-wrap");
  const badge = el<HTMLParagraphElement>("#badge");
  const hover = el<HTMLParagraphElement>("#hover");
  const texts = new Map<string, string>();
  const goldenByHash = new Map(Object.values(golden.samples).map((s) => [s.sha256, s.file]));

  const loadSample = async (name: string) => {
    const meta = golden.samples[name];
    if (!meta) return;
    let text = texts.get(name);
    if (text === undefined) {
      text = await (await fetch(`/data/samples/${meta.file}`)).text();
      texts.set(name, text);
    }
    input.value = text;
    await run();
  };

  let seq = 0;
  const run = async () => {
    const mine = ++seq;
    const bytes = new TextEncoder().encode(input.value);
    let costs: Uint32Array;
    let ld: Uint8Array;
    try {
      costs = wasm.byte_costs(bytes, LEVEL);
      ld = wasm.compress(bytes, LEVEL);
    } catch (e) {
      stat.textContent = e instanceof Error ? e.message : String(e);
      return;
    }
    const bits = costsInBits(costs);
    const total = bits.reduce((a, b) => a + b, 0);
    const [gz, hash] = await Promise.all([gzipSize(bytes), sha256Hex(ld)]);
    if (mine !== seq) return;

    const frag = document.createDocumentFragment();
    for (const [text, shade, cost] of shadeRuns(bytes, bits)) {
      const span = document.createElement("span");
      span.textContent = text;
      span.className = `s${shade}`;
      span.dataset.bits = (cost / Math.max(1, new TextEncoder().encode(text).length)).toFixed(2);
      frag.append(span);
    }
    map.replaceChildren(frag);

    const n = bytes.length;
    const bpb = n ? total / n : 0;
    stat.textContent =
      `${n.toLocaleString("en-US")} bytes → ${ld.length.toLocaleString("en-US")} bytes as .ld ` +
      `(${bpb.toFixed(3)} bits per byte, ${formatBits(total)} of surprise). ` +
      `Browser gzip: ${gz.toLocaleString("en-US")} bytes; the daemon's file is ${n ? ((ld.length / gz) * 100).toFixed(0) : 0}% of that.`;

    const match = goldenByHash.get(hash);
    badge.dataset.state = match ? "match" : "own";
    badge.textContent = match
      ? `same bytes on every machine ✓  sha256 ${hash.slice(0, 16)}… equals the hash pinned from the native build for ${match}`
      : `sha256 of this .ld: ${hash.slice(0, 16)}…  (integer-only, so \`laplace c\` on any machine gives the same bytes)`;
    badge.title = hash;

    const lines = scoreLines(bytes, bits);
    if (lines.length >= 20) {
      // The model starts cold, so the first tenth of the lines is excluded from the ranking.
      const warm = Math.floor(lines.length / 10);
      const top = topLines(
        lines.filter((l) => l.index >= warm),
        5,
      );
      const note = document.querySelector<HTMLElement>("#found-note");
      if (note) {
        note.textContent =
          `The five lines with the most bits per byte, each measured before it taught the model anything. ` +
          `The first ${warm} lines are left out: the model starts cold, so everything there is surprising.`;
      }
      found.replaceChildren(
        ...top.map((l) => {
          const li = document.createElement("li");
          const code = document.createElement("code");
          code.textContent = l.text;
          li.append(
            `line ${l.index + 1}, ${(l.bits / Math.max(1, l.bytes)).toFixed(2)} bits per byte: `,
            code,
          );
          return li;
        }),
      );
      foundWrap.hidden = false;
    } else {
      foundWrap.hidden = true;
    }
  };

  map.addEventListener("mouseover", (e) => {
    const t = e.target;
    if (t instanceof HTMLElement && t.dataset.bits)
      hover.textContent = `${t.dataset.bits} bits per byte here`;
  });

  let timer: ReturnType<typeof setTimeout> | undefined;
  input.addEventListener("input", () => {
    sample.value = "own";
    clearTimeout(timer);
    timer = setTimeout(run, 150);
  });
  sample.addEventListener("change", () => {
    if (sample.value !== "own") void loadSample(sample.value);
  });
  await loadSample(sample.value);
}
