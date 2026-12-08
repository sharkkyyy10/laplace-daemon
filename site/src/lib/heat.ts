/** @file Provides utilities for calculating and formatting 'heat' metrics based on per-byte costs.
 *
 * @module heat
 */

/** One line of text with its total cost. */
export interface LineScore {
  /** 0-based line number. */
  index: number;
  /** The line's text without its newline. */
  text: string;
  /** Total cost of the line's bytes, newline included, in bits. */
  bits: number;
  /** Length in bytes, newline included. */
  bytes: number;
}

/**
 * Calculates the bits per byte for a given line score.
 * Returns 0 if the byte count is zero to avoid division by zero.
 *
 * @param line - The line score containing bits and bytes.
 * @returns The bits per byte, or 0 if bytes is 0.
 */
export function bitsPerByte(line: { bits: number; bytes: number }): number {
  if (line.bytes === 0) {
    return 0;
  }
  return line.bits / line.bytes;
}

/**
 * Calculates the opacity (heat) for a given bit count.
 * The opacity is 0 when bits are at or below the floor, 1 when at or above the ceil,
 * and linearly interpolated in between.
 *
 * @param bits - The number of bits.
 * @param floor - The lower bound for opacity 0 (default 0.5).
 * @param ceil - The upper bound for opacity 1 (default 8).
 * @returns The opacity value between 0 and 1.
 */
export function heat(bits: number, floor: number = 0.5, ceil: number = 8): number {
  if (bits <= floor) {
    return 0;
  }
  if (bits >= ceil) {
    return 1;
  }
  const range = ceil - floor;
  if (range === 0) {
    return 0.5;
  }
  return (bits - floor) / range;
}

/**
 * Splits a UTF-8 byte array into lines based on newline characters (byte 10).
 * The newline byte is included in the line it ends and its cost is added to that line.
 * A final line without a newline is included if it is non-empty.
 *
 * @param bytes - The UTF-8 encoded byte array.
 * @param costs - The per-byte cost array.
 * @returns An array of line scores.
 */
export function scoreLines(bytes: Uint8Array, costs: ArrayLike<number>): LineScore[] {
  const decoder = new TextDecoder("utf-8");
  const lines: LineScore[] = [];
  let start = 0;
  let cost = 0;
  for (let i = 0; i < bytes.length; i++) {
    cost += costs[i] ?? 0;
    if (bytes[i] === 10) {
      lines.push({
        index: lines.length,
        text: decoder.decode(bytes.subarray(start, i)),
        bits: cost,
        bytes: i + 1 - start,
      });
      start = i + 1;
      cost = 0;
    }
  }
  if (start < bytes.length) {
    lines.push({
      index: lines.length,
      text: decoder.decode(bytes.subarray(start)),
      bits: cost,
      bytes: bytes.length - start,
    });
  }
  return lines;
}

/**
 * Selects the top N lines based on bits per byte, with stable tie-breaking by index.
 * Only includes lines with at least minBytes bytes.
 *
 * @param lines - The array of line scores.
 * @param n - The number of top lines to return.
 * @param minBytes - The minimum number of bytes to consider a line (default 8).
 * @returns The top N lines sorted by bits per byte descending, then by index ascending.
 */
export function topLines(lines: LineScore[], n: number, minBytes: number = 8): LineScore[] {
  const filtered = lines.filter((line) => line.bytes >= minBytes);
  const sorted = [...filtered].sort((a, b) => {
    const bitsPerByteA = bitsPerByte(a);
    const bitsPerByteB = bitsPerByte(b);
    if (bitsPerByteB !== bitsPerByteA) {
      return bitsPerByteB - bitsPerByteA;
    }
    return a.index - b.index;
  });

  return sorted.slice(0, n);
}

/**
 * Formats a number of bits into a human-readable string.
 * - Below 10: two decimal places.
 * - Below 100: one decimal place.
 * - Otherwise: rounded integer with comma thousands separators.
 * - Appends ' bit' if the formatted number is exactly '1.00', else ' bits'.
 *
 * @param bits - The number of bits to format.
 * @returns The formatted string.
 */
export function formatBits(bits: number): string {
  let formatted: string;

  if (bits < 10) {
    formatted = bits.toFixed(2);
  } else if (bits < 100) {
    formatted = bits.toFixed(1);
  } else {
    formatted = Math.round(bits).toLocaleString("en-US");
  }

  if (formatted === "1.00") {
    return `${formatted} bit`;
  }

  return `${formatted} bits`;
}
