import "@fontsource/newsreader/400.css";
import "@fontsource/newsreader/600.css";
import "@fontsource/ibm-plex-mono/400.css";
import "./style.css";
import { type Golden, setupFigure } from "./figure";
import { dotPlot, type Mbb, paretoChart, resultsTable } from "./lib/chart";
import { motionPreference } from "./lib/motion";
import { loadWasm } from "./lib/wasm";

document.documentElement.dataset.motion = motionPreference(window);

interface AnomalyRow {
  file: string;
  lines: number;
  labelled_anomalies: number;
  precision_at: Record<string, { hits: number; k: number; precision: number }>;
}

function bind(name: string, text: string): void {
  for (const e of document.querySelectorAll<HTMLElement>(`[data-bind="${name}"]`)) e.textContent = text;
}

function html(id: string, markup: string): void {
  const e = document.getElementById(id);
  if (e) e.innerHTML = markup;
}

async function results(): Promise<void> {
  const mbb = (await (await fetch("/data/mbb.json")).json()) as Mbb & { anomaly_detection?: AnomalyRow[] };
  const budget = (m: string) => mbb.runs.find((r) => r.method === m)?.points[0]?.budget;
  bind("ours-bpb", String(budget("ours") ?? "n/a"));
  bind("xz-bpb", String(budget("baseline:xz-9") ?? "n/a"));
  bind("generated-by", mbb.generated_by);
  html("pareto", paretoChart(mbb));
  html("dots", dotPlot(mbb));
  html("table", resultsTable(mbb));
  const a = mbb.anomaly_detection?.[0];
  if (a) {
    const p = (k: string) => a.precision_at[k];
    bind(
      "anomaly",
      `Anomaly ranking on ${a.file} (${a.lines.toLocaleString("en-US")} lines, ${a.labelled_anomalies} injected anomalies): ` +
        ["10", "20", "40"].map((k) => `${p(k)?.hits ?? 0} of the top ${k}`).join(", ") +
        " most surprising lines are injected anomalies.",
    );
  }
}

async function main(): Promise<void> {
  const resultsDone = results().catch((e: unknown) => console.warn("results unavailable", e));
  const [wasm, golden] = await Promise.all([
    loadWasm(),
    fetch("/data/golden-hashes.json").then((r) => r.json() as Promise<Golden>),
  ]);
  await setupFigure(wasm, golden);
  document.documentElement.dataset.ready = "true";
  await resultsDone;
}

void main();
