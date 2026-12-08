import { describe, expect, it } from "vitest";
import { scoreLines, topLines } from "../../src/lib/heat";

describe("heat helpers", () => {
  it("scores a 4 MiB input in linear time", () => {
    const line = new TextEncoder().encode("2026-03-14T08:00:00Z INFO request ok\n");
    const bytes = new Uint8Array(4 << 20);
    for (let i = 0; i + line.length <= bytes.length; i += line.length) bytes.set(line, i);
    const costs = new Float64Array(bytes.length).fill(0.25);
    const t = performance.now();
    const lines = scoreLines(bytes, costs);
    expect(performance.now() - t).toBeLessThan(3000);
    expect(lines[0]?.bits).toBeCloseTo(line.length * 0.25, 6);
  });

  it("keeps multi-byte characters intact and counts bytes", () => {
    const bytes = new TextEncoder().encode("café ☕\nnaïve\n");
    const lines = scoreLines(bytes, new Array(bytes.length).fill(1));
    expect(lines.map((l) => l.text)).toEqual(["café ☕", "naïve"]);
    expect(lines[0]?.bytes).toBe(new TextEncoder().encode("café ☕\n").length);
  });

  it("does not reorder the caller's array", () => {
    const lines = [0, 1, 2].map((index) => ({ index, text: "abcdefgh", bits: index * 10, bytes: 8 }));
    topLines(lines, 2);
    expect(lines.map((l) => l.index)).toEqual([0, 1, 2]);
  });
});
