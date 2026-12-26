import { describe, expect, it } from "vitest";
import type { Clip } from "./schemas";
import { fit, gridStep, LONG_PAUSE, PAUSE_WIDTH, scale, span } from "./timeline";

const clip = (from: number, to: number, more: Partial<Clip> = {}): Clip => ({ id: String(from), track: "a", asked_ms: from, start_ms: from, end_ms: to, state: "SAID", private: false, blind: false, ...more });

describe("the timeline's scale", () => {
  it("keeps time true within a stretch of activity", () => {
    const s = scale([clip(0, 4000), clip(6000, 10_000)], 0, 10);
    expect(s.stretches.length).toBe(1);
    expect(s.x(10_000) - s.x(0)).toBe(100);
    expect(s.x(6000) - s.x(4000)).toBe(20);
  });
  it("draws a night as wide as a coffee break", () => {
    const night = scale([clip(0, 1000), clip(36_000_000, 36_001_000)], 0, 10);
    const coffee = scale([clip(0, 1000), clip(600_000, 601_000)], 0, 10);
    expect(night.width).toBe(coffee.width);
    expect(night.x(36_000_000) - night.x(1000)).toBe(PAUSE_WIDTH);
    expect(night.pauses).toEqual([{ x: night.x(1000), ms: 36_000_000 - 1000 }]);
    expect(scale([clip(0, 1000), clip(1000 + LONG_PAUSE, 20_000)], 0, 10).pauses).toEqual([]);
  });
  it("never draws a later moment before an earlier one", () => {
    const s = scale([clip(0, 30_000), clip(5000, 6000), clip(100_000, 100_000), clip(200_000, 0, { start_ms: null, end_ms: null, state: "WAITING" })], 210_000, 7);
    const xs = [-5, 0, 3000, 30_000, 60_000, 100_000, 150_000, 200_000, 210_000, 999_999].map(s.x);
    expect([...xs].sort((a, b) => a - b)).toEqual(xs);
    expect(s.x(210_000) - s.x(200_000)).toBe(70);
  });
  it("copes with nothing at all", () => {
    expect(scale([], 5, 10).pauses).toEqual([]);
  });
  it("starts zoomed so that a short chat fills the screen", () => {
    const short = [clip(0, 10_000)];
    expect(fit(short, 0, 2000)).toBe(60);
    const z = fit(short, 0, 500);
    expect(scale(short, 0, z).width).toBeLessThanOrEqual(500);
    expect(scale(short, 0, z + 2).width).toBeGreaterThan(500);
    expect(fit([clip(0, 3_600_000)], 0, 1000)).toBe(12);
  });
  it("labels", () => {
    expect([10, 1, 40].map(gridStep)).toEqual([10, 120, 2]);
    expect([400, 12_400, 300_000, 10_800_000, 260_000_000].map(span)).toEqual(["0.4 s", "12 s", "5 min", "3 h", "3 days"]);
  });
});
