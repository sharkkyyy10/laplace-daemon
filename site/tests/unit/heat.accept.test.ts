import { describe, expect, it } from "vitest";
import { bitsPerByte, formatBits, heat, scoreLines, topLines } from "../../src/lib/heat";

describe("heat helpers (acceptance)", () => {
  it("heat is clamped and linear", () => {
    expect(heat(0)).toBe(0);
    expect(heat(0.5)).toBe(0);
    expect(heat(8)).toBe(1);
    expect(heat(100)).toBe(1);
    expect(heat(4.25)).toBeCloseTo(0.5, 6);
    expect(heat(2, 0, 4)).toBeCloseTo(0.5, 6);
  });
  it("scores lines from per-byte costs", () => {
    const bytes = new TextEncoder().encode("ab\ncde\n\nf");
    const costs = [1, 1, 2, 3, 3, 3, 1, 5, 4];
    const lines = scoreLines(bytes, costs);
    expect(lines.map((l) => l.text)).toEqual(["ab", "cde", "", "f"]);
    expect(lines.map((l) => l.bits)).toEqual([4, 10, 5, 4]);
    expect(lines.map((l) => l.bytes)).toEqual([3, 4, 1, 1]);
    expect(lines.map((l) => l.index)).toEqual([0, 1, 2, 3]);
    expect(bitsPerByte(lines[1] ?? { bits: 0, bytes: 0 })).toBeCloseTo(2.5, 6);
    expect(bitsPerByte({ bits: 3, bytes: 0 })).toBe(0);
  });
  it("ranks top lines by bits per byte with stable ties", () => {
    const mk = (index: number, bits: number, bytes: number) => ({
      index,
      text: "x".repeat(bytes),
      bits,
      bytes,
    });
    const lines = [mk(0, 80, 10), mk(1, 90, 10), mk(2, 80, 10), mk(3, 50, 2), mk(4, 10, 10)];
    expect(topLines(lines, 3).map((l) => l.index)).toEqual([1, 0, 2]);
    expect(topLines(lines, 10, 1).map((l) => l.index)).toEqual([3, 1, 0, 2, 4]);
  });
  it("formats bits", () => {
    expect(formatBits(3.14259)).toBe("3.14 bits");
    expect(formatBits(42.27)).toBe("42.3 bits");
    expect(formatBits(1234.4)).toBe("1,234 bits");
    expect(formatBits(1)).toBe("1.00 bit");
  });
});
