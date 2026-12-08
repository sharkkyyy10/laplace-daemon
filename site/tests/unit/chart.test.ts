import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import {
  dotPlot,
  esc,
  type Mbb,
  methodLabel,
  paretoChart,
  paretoFront,
  resultsTable,
  ticks,
} from "../../src/lib/chart";

const mbb = JSON.parse(readFileSync(new URL("../../public/data/mbb.json", import.meta.url), "utf8")) as Mbb;

describe("charts from mbb.json", () => {
  it("labels methods and escapes text", () => {
    expect(methodLabel("ours")).toBe("Laplace Daemon");
    expect(methodLabel("baseline:xz-9")).toBe("xz-9");
    expect(esc(`<a href="x">&'`)).toBe("&#60;a href=&#34;x&#34;&#62;&#38;&#39;");
  });
  it("finds the Pareto front", () => {
    const pts = [
      { method: "a", budget: 1, quality: 1 },
      { method: "b", budget: 2, quality: 1 },
      { method: "c", budget: 0.5, quality: 0.5 },
    ];
    expect(paretoFront(pts)).toEqual(["a", "c"]);
  });
  it("draws charts with titles, axis labels and every method", () => {
    const p = paretoChart(mbb);
    expect(p).toContain("<title");
    expect(p).toContain("bits per byte");
    expect(p).toContain("quality (lossless rate)");
    const d = dotPlot(mbb);
    for (const row of mbb.corpus) expect(d).toContain(row.file);
    for (const run of mbb.runs) expect(d).toContain(methodLabel(run.method));
    const t = resultsTable(mbb);
    expect(t).toContain("aggregate");
    expect(ticks(1.5, 0.5)).toEqual([0, 0.5, 1, 1.5]);
  });
});
