import { describe, expect, it } from "vitest";
import { motionPreference } from "../../src/lib/motion";

const fake = (reduce: boolean) => ({
  matchMedia: (q: string) => ({ matches: reduce && q.includes("reduce") }) as MediaQueryList,
});

describe("motionPreference", () => {
  it("turns motion off when reduced motion is requested", () => {
    expect(motionPreference(fake(true))).toBe("off");
    expect(motionPreference(fake(false))).toBe("on");
  });
});
