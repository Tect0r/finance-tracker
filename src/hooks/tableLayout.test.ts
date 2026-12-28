import { describe, it, expect } from "vitest";
import { computeFitWidths } from "./tableLayout";

describe("computeFitWidths", () => {
  it("returns null when columns already fit", () => {
    expect(computeFitWidths([100, 100, 100], 300)).toBeNull();
    expect(computeFitWidths([100, 100, 100], 400)).toBeNull();
    expect(computeFitWidths([], 300)).toBeNull();
    expect(computeFitWidths([100], 0)).toBeNull();
  });

  it("scales over-wide columns to sum exactly to the available width", () => {
    const out = computeFitWidths([200, 200, 200], 300)!;
    expect(out).toHaveLength(3);
    expect(out.reduce((a, b) => a + b, 0)).toBe(300);
  });

  it("the last column absorbs rounding so the total is exact", () => {
    const out = computeFitWidths([100, 100, 100], 301);
    // 301 >= 300 → still fits, no change.
    expect(out).toBeNull();
    const out2 = computeFitWidths([333, 333, 334], 500)!;
    expect(out2.reduce((a, b) => a + b, 0)).toBe(500);
  });

  it("keeps a 1px floor per column even when that nudges the total over", () => {
    // Pathological: tiny columns hit the 1px floor, so an exact sum isn't
    // possible — the floor wins (never collapse a column to 0).
    const out = computeFitWidths([1000, 1, 1], 100)!;
    expect(out.every((w) => w >= 1)).toBe(true);
    expect(out.reduce((a, b) => a + b, 0)).toBeGreaterThanOrEqual(100);
  });
});
