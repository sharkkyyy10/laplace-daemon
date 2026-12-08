// SVG charts drawn from results/mbb.json (copied to /data/mbb.json). Pure string building:
// every value is escaped, and the module has no DOM dependency so it is unit-testable.

export interface MbbPoint {
  budget: number;
  quality: number;
  ci_low: number;
  ci_high: number;
  n: number;
}

export interface MbbRun {
  method: string;
  points: MbbPoint[];
}

export interface CorpusRow {
  file: string;
  bytes: number;
  results: Record<string, { bytes: number; bits_per_byte: number }>;
}

export interface Mbb {
  protocol: string;
  task: string;
  budget_unit: string;
  quality_metric: string;
  generated_by: string;
  runs: MbbRun[];
  corpus: CorpusRow[];
  external?: CorpusRow[];
}

export const esc = (s: string): string => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

/** Display name of an MBB method. */
export function methodLabel(method: string): string {
  return method === "ours" ? "Laplace Daemon" : method.replace(/^baseline:/, "");
}

/** Marker shape per method: ours is a filled accent circle, baselines differ by shape. */
export function marker(method: string, x: number, y: number): string {
  const r = 5;
  if (method === "ours") return `<circle cx="${x}" cy="${y}" r="${r + 1}" class="m-ours"/>`;
  if (method.includes("gzip")) return `<circle cx="${x}" cy="${y}" r="${r}" class="m-base"/>`;
  if (method.includes("xz"))
    return `<rect x="${x - r}" y="${y - r}" width="${2 * r}" height="${2 * r}" class="m-base"/>`;
  return `<path d="M${x} ${y - r - 1}L${x + r + 1} ${y + r}L${x - r - 1} ${y + r}Z" class="m-base"/>`;
}

/** Evenly spaced "nice" ticks from 0 to at least `max`. */
export function ticks(max: number, step: number): number[] {
  const out: number[] = [];
  for (let v = 0; v <= max + 1e-9; v += step) out.push(Math.round(v * 1000) / 1000);
  return out;
}

function legend(methods: string[], x0: number, y: number): string {
  return methods
    .map((m, i) => {
      const x = x0 + i * 140;
      return `${marker(m, x, y)}<text x="${x + 12}" y="${y + 4}" class="t-small">${esc(methodLabel(m))}</text>`;
    })
    .join("");
}

/** Per-file dot plot: one row per corpus file, x = bits per byte. */
export function dotPlot(mbb: Mbb): string {
  const rows = [...mbb.corpus, ...(mbb.external ?? [])];
  const methods = mbb.runs.map((r) => r.method);
  const left = 232;
  const right = 24;
  const width = 680;
  const top = 48;
  const rowH = 30;
  const plotW = width - left - right;
  const maxBpb = Math.max(...rows.flatMap((r) => Object.values(r.results).map((v) => v.bits_per_byte)), 1);
  const xMax = Math.ceil(maxBpb * 2) / 2;
  const sx = (v: number) => left + (v / xMax) * plotW;
  const height = top + rows.length * rowH + 56;
  const grid = ticks(xMax, 0.5)
    .map(
      (t) =>
        `<line x1="${sx(t)}" x2="${sx(t)}" y1="${top - 8}" y2="${top + rows.length * rowH}" class="grid"/>` +
        `<text x="${sx(t)}" y="${top + rows.length * rowH + 18}" class="t-small" text-anchor="middle">${t}</text>`,
    )
    .join("");
  const body = rows
    .map((r, i) => {
      const y = top + i * rowH + rowH / 2;
      const marks = methods
        .map((m) => {
          const v = r.results[m];
          return v
            ? `<g><title>${esc(`${methodLabel(m)}: ${v.bits_per_byte} bits per byte`)}</title>${marker(m, sx(v.bits_per_byte), y)}</g>`
            : "";
        })
        .join("");
      return `<text x="${left - 12}" y="${y + 4}" class="t-small" text-anchor="end">${esc(r.file)}</text>${marks}`;
    })
    .join("");
  const axis = `<text x="${left + plotW / 2}" y="${top + rows.length * rowH + 42}" class="t-axis" text-anchor="middle">bits per byte (lower is better)</text>`;
  return `<svg viewBox="0 0 ${width} ${height}" role="img" aria-labelledby="dot-title dot-desc" class="chart">
<title id="dot-title">Bits per byte by corpus file and compressor</title>
<desc id="dot-desc">${esc(rows.map((r) => `${r.file}: ${methods.map((m) => `${methodLabel(m)} ${r.results[m]?.bits_per_byte ?? "n/a"}`).join(", ")}`).join("; "))}</desc>
${legend(methods, 24, 20)}${grid}${body}${axis}</svg>`;
}

/** Points on the Pareto front (lowest budget for each quality level, then dominance). */
export function paretoFront(points: { method: string; budget: number; quality: number }[]): string[] {
  return points
    .filter(
      (p) =>
        !points.some(
          (q) =>
            q !== p &&
            q.budget <= p.budget &&
            q.quality >= p.quality &&
            (q.budget < p.budget || q.quality > p.quality),
        ),
    )
    .map((p) => p.method);
}

/** Quality-versus-budget chart of the aggregate MBB points; the Pareto front is ringed. */
export function paretoChart(mbb: Mbb): string {
  const pts = mbb.runs.flatMap((r) =>
    r.points.map((p) => ({ method: r.method, budget: p.budget, quality: p.quality })),
  );
  const front = new Set(paretoFront(pts));
  const left = 64;
  const width = 680;
  const top = 48;
  const plotH = 180;
  const plotW = width - left - 24;
  const xMax = Math.ceil(Math.max(...pts.map((p) => p.budget), 1) * 2) / 2;
  const sx = (v: number) => left + (v / xMax) * plotW;
  const sy = (q: number) => top + (1 - q) * plotH;
  const grid =
    ticks(xMax, 0.5)
      .map(
        (t) =>
          `<line x1="${sx(t)}" x2="${sx(t)}" y1="${top}" y2="${top + plotH}" class="grid"/>` +
          `<text x="${sx(t)}" y="${top + plotH + 18}" class="t-small" text-anchor="middle">${t}</text>`,
      )
      .join("") +
    [0, 0.5, 1]
      .map(
        (q) =>
          `<line x1="${left}" x2="${left + plotW}" y1="${sy(q)}" y2="${sy(q)}" class="grid"/>` +
          `<text x="${left - 8}" y="${sy(q) + 4}" class="t-small" text-anchor="end">${q}</text>`,
      )
      .join("");
  const marks = pts
    .map((p) => {
      const ring = front.has(p.method)
        ? `<circle cx="${sx(p.budget)}" cy="${sy(p.quality)}" r="11" class="front"/>`
        : "";
      return `<g><title>${esc(`${methodLabel(p.method)}: ${p.budget} bits per byte, quality ${p.quality}`)}</title>${ring}${marker(p.method, sx(p.budget), sy(p.quality))}</g>`;
    })
    .join("");
  const methods = mbb.runs.map((r) => r.method);
  return `<svg viewBox="0 0 ${width} ${top + plotH + 60}" role="img" aria-labelledby="par-title par-desc" class="chart">
<title id="par-title">Quality versus budget (Pareto chart)</title>
<desc id="par-desc">${esc(pts.map((p) => `${methodLabel(p.method)}: ${p.budget} bits per byte at quality ${p.quality}`).join("; "))}. Ringed: Pareto front.</desc>
${legend(methods, left, 20)}${grid}${marks}
<text x="${left + plotW / 2}" y="${top + plotH + 44}" class="t-axis" text-anchor="middle">budget: bits per byte over the bundled corpus (lower is better)</text>
<text x="16" y="${top + plotH / 2}" class="t-axis" text-anchor="middle" transform="rotate(-90 16 ${top + plotH / 2})">quality (lossless rate)</text>
</svg>`;
}

/** Plain table of per-file results (bits per byte), ours first. */
export function resultsTable(mbb: Mbb): string {
  const methods = mbb.runs.map((r) => r.method);
  const rows = [...mbb.corpus, ...(mbb.external ?? [])];
  const head = `<tr><th scope="col">file</th><th scope="col" class="num">bytes</th>${methods.map((m) => `<th scope="col" class="num">${esc(methodLabel(m))}</th>`).join("")}</tr>`;
  const body = rows
    .map((r) => {
      const best = Math.min(...methods.map((m) => r.results[m]?.bits_per_byte ?? Number.POSITIVE_INFINITY));
      const cells = methods
        .map((m) => {
          const v = r.results[m]?.bits_per_byte;
          const cls = v === best ? "num best" : "num";
          return `<td class="${cls}">${v === undefined ? "n/a" : v.toFixed(3)}</td>`;
        })
        .join("");
      return `<tr><th scope="row">${esc(r.file)}</th><td class="num">${r.bytes.toLocaleString("en-US")}</td>${cells}</tr>`;
    })
    .join("");
  const agg = `<tr class="agg"><th scope="row">bundled corpus (aggregate)</th><td class="num">${mbb.corpus.reduce((n, r) => n + r.bytes, 0).toLocaleString("en-US")}</td>${mbb.runs.map((r) => `<td class="num">${(r.points[0]?.budget ?? 0).toFixed(3)}</td>`).join("")}</tr>`;
  return `<table class="results"><caption>Bits per byte (lower is better); best per row in bold.</caption><thead>${head}</thead><tbody>${body}${agg}</tbody></table>`;
}
