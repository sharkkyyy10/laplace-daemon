// Surprise-gated retention demo: a log scrolls by and only the glowing lines are kept.
import type { LaplaceWasm } from "./lib/wasm";

export interface RetainWasm extends LaplaceWasm {
  retain_demo(
    data: Uint8Array,
    budgetBp: number,
    level: number,
  ): {
    kept: Uint32Array;
    templated: string;
    exact_bytes: number;
    summary_bytes: number;
    plain_bytes: number;
    templates: number;
    free(): void;
  };
}

function el<T extends HTMLElement>(sel: string): T {
  const e = document.querySelector<T>(sel);
  if (!e) throw new Error(`missing ${sel}`);
  return e;
}

export async function setupRetain(wasm: RetainWasm, level: number): Promise<void> {
  const [text, labels] = await Promise.all([
    fetch("/data/samples/logs.txt").then((r) => r.text()),
    fetch("/data/samples/logs.anomalies.txt").then((r) => r.text()),
  ]);
  const anomalies = new Set(labels.split("\n").filter(Boolean).map(Number));
  const bytes = new TextEncoder().encode(text);
  const lines = text.split("\n");
  if (lines[lines.length - 1] === "") lines.pop();
  const budget = el<HTMLInputElement>("#budget");
  const out = el<HTMLOutputElement>("#budget-out");
  const stat = el<HTMLParagraphElement>("#retain-stat");
  const list = el<HTMLOListElement>("#ticker-lines");
  const ticker = el<HTMLElement>("#ticker");

  const render = () => {
    const pct = Number(budget.value);
    out.textContent = `${pct}%`;
    const r = wasm.retain_demo(bytes, pct * 100, level);
    const kept = new Set(r.kept);
    const templated = r.templated.split("\n");
    const items = lines.map((line, i) => {
      const li = document.createElement("li");
      const isKept = kept.has(i);
      li.className = isKept ? "kept" : "routine";
      li.textContent = isKept ? line : (templated[i] ?? "");
      if (anomalies.has(i + 1)) {
        li.classList.add("anomaly");
        const flag = document.createElement("span");
        flag.className = "flag";
        flag.textContent = isKept ? " ← injected anomaly, kept" : " ← injected anomaly, lost";
        li.append(flag);
      }
      return li;
    });
    list.replaceChildren(...items);
    const hit = [...anomalies].filter((a) => kept.has(a - 1)).length;
    stat.textContent =
      `${kept.size} of ${lines.length} lines kept verbatim; ${hit} of ${anomalies.size} injected anomalies kept. ` +
      `Retained file: ${r.exact_bytes.toLocaleString("en-US")} bytes with exact parameters, ` +
      `${r.summary_bytes.toLocaleString("en-US")} bytes with parameter summaries ` +
      `(a plain .ld of the whole log: ${r.plain_bytes.toLocaleString("en-US")} bytes).`;
    r.free();
    ticker.style.setProperty("--ticker-h", `${list.scrollHeight}px`);
  };
  let timer: ReturnType<typeof setTimeout> | undefined;
  budget.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(render, 120);
  });
  render();
}
