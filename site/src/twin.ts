// Twin divergence demo: two log streams side by side; canary lines the baseline would not
// have predicted glow amber.
import { heat } from "./lib/heat";
import { COST_ONE_BIT, type LaplaceWasm } from "./lib/wasm";

export interface TwinWasm extends LaplaceWasm {
  twin_demo(baseline: Uint8Array, canary: Uint8Array, level: number): Int32Array;
}

/** The moonshot is on unless the site was built with VITE_MOONSHOT=0. */
export const MOONSHOT = import.meta.env.VITE_MOONSHOT !== "0";

const SHADES = 8;

function lines(text: string): string[] {
  const l = text.split("\n");
  if (l[l.length - 1] === "") l.pop();
  return l;
}

function fill(list: HTMLOListElement, rows: string[], shades?: number[]): void {
  list.replaceChildren(
    ...rows.map((row, i) => {
      const li = document.createElement("li");
      li.textContent = row;
      const s = shades?.[i] ?? 0;
      li.className = `s${s}`;
      return li;
    }),
  );
}

export async function setupTwin(wasm: TwinWasm, level: number): Promise<void> {
  const section = document.querySelector<HTMLElement>("#twin");
  if (!section) return;
  if (!MOONSHOT) {
    section.remove();
    return;
  }
  const [base, canary] = await Promise.all([
    fetch("/data/samples/twin-baseline.txt").then((r) => r.text()),
    fetch("/data/samples/twin-canary.txt").then((r) => r.text()),
  ]);
  const enc = new TextEncoder();
  const out = wasm.twin_demo(enc.encode(base), enc.encode(canary), level);
  const canaryLines = lines(canary);
  const shades = canaryLines.map((line, i) => {
    const excess = (out[i] ?? 0) / COST_ONE_BIT;
    const perByte = excess / Math.max(1, enc.encode(line).length + 1);
    return Math.round(heat(perByte, 0.25, 3) * SHADES);
  });
  const baseList = section.querySelector<HTMLOListElement>("#twin-base");
  const canaryList = section.querySelector<HTMLOListElement>("#twin-canary");
  if (baseList) fill(baseList, lines(base));
  if (canaryList) fill(canaryList, canaryLines, shades);
  const divergence = (out[out.length - 1] ?? 0) / COST_ONE_BIT;
  const stat = section.querySelector<HTMLParagraphElement>("#twin-stat");
  if (stat) {
    const hot = shades.filter((s) => s >= SHADES / 2).length;
    stat.textContent = `Divergence ${divergence >= 0 ? "+" : ""}${divergence.toFixed(3)} bits per byte; ${hot} canary lines glow.`;
  }
}
