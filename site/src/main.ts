import "@fontsource/newsreader/400.css";
import "@fontsource/newsreader/600.css";
import "@fontsource/ibm-plex-mono/400.css";
import "./style.css";
import { type Golden, LEVEL, setupFigure } from "./figure";
import { dotPlot, type Mbb, paretoChart, resultsTable } from "./lib/chart";
import { motionPreference } from "./lib/motion";
import { loadWasm } from "./lib/wasm";
import { type RetainWasm, setupRetain } from "./retain";
import { MOONSHOT, setupTwin, type TwinWasm } from "./twin";

document.documentElement.dataset.motion = motionPreference(window);

interface RetentionRow {
  kept_ratio: number;
  params: string;
  recall: number;
  anomalies_kept_verbatim: number;
  labelled_anomalies: number;
  storage_ratio: number;
  storage_vs_plain_ld: number;
  calibrated_budget_for_recall_0_99: number;
}

const pct = (x: number) => `${(x * 100).toFixed(1).replace(/\.0$/, "")}%`;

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
  const ret = (mbb as Mbb & { retention?: { file: string; settings: RetentionRow[] }[] }).retention?.[0];
  if (ret) {
    const row = (ratio: number, params: string) =>
      ret.settings.find((r) => Math.abs(r.kept_ratio - ratio) < 0.003 && r.params === params);
    const five = row(0.05, "summary");
    const cal = ret.settings.find((r) => r.recall >= 0.99 && r.params === "summary");
    const calExact = ret.settings.find((r) => r.recall >= 0.99 && r.params === "exact");
    if (five && cal && calExact) {
      bind(
        "retention",
        `Measured on ${ret.file}: keeping ${pct(five.kept_ratio)} of lines keeps ${five.anomalies_kept_verbatim} of ${five.labelled_anomalies} injected anomalies. ` +
          `Every one of them needs ${pct(cal.calibrated_budget_for_recall_0_99)} of lines (a repeated anomaly stops being surprising), so the default budget is ${pct(cal.kept_ratio)}. ` +
          `There, summaries shrink the log to ${pct(cal.storage_ratio)} of its size (${pct(cal.storage_vs_plain_ld)} of a plain .ld); exact parameters save almost nothing over a plain .ld (${pct(calExact.storage_vs_plain_ld)}).`,
      );
    }
  }
  const tw = (
    mbb as Mbb & {
      twin?: {
        pairs: {
          change: string;
          rank_of_change: number | null;
          divergence_bits_per_byte: number;
          identical_logs_divergence: number;
        }[];
      };
    }
  ).twin;
  if (tw && MOONSHOT) {
    const by = (c: string) => tw.pairs.find((p) => p.change === c);
    const ranks = ["NewError", "FrequencyShift", "ParameterShift"].map((c) => by(c)?.rank_of_change ?? "n/a");
    bind(
      "twin",
      `Measured on seeded pairs of 3,000-line logs: a new error type ranks #${ranks[0]}, a tenfold frequency shift #${ranks[1]} and a parameter shift #${ranks[2]} among divergent templates. ` +
        `Identical logs give a divergence of ${by("None")?.identical_logs_divergence ?? "n/a"} bits per byte. ` +
        `The single divergence score is weak, though: a fresh sample of unchanged traffic already scores ${by("None")?.divergence_bits_per_byte ?? "n/a"} bits per byte (the baseline's self-score is measured on text the model memorised), so read the ranking, not the score.`,
    );
  }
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
  await Promise.all([
    setupFigure(wasm, golden),
    setupRetain(wasm as RetainWasm, LEVEL),
    setupTwin(wasm as TwinWasm, LEVEL),
  ]);
  document.documentElement.dataset.ready = "true";
  await resultsDone;
}

void main();
