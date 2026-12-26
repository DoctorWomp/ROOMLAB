import { describe, expect, it } from "vitest";
import { postedAt } from "./time";

const now = new Date(2026, 11, 26, 15, 0);
const at = (...d: [number, number, number, number, number]) => postedAt(new Date(...d).toISOString(), now)!;

describe("when a message was posted", () => {
  it("is only the time today, in this computer's time zone", () => {
    const t = at(2026, 11, 26, 9, 5);
    expect(t.short).toMatch(/9[:.]05/);
    expect(t.short).not.toMatch(/26/);
    expect(t.full).toContain("2026");
  });
  it("has the date for another day, even less than a day ago", () => {
    expect(at(2026, 11, 25, 23, 59).short).toMatch(/25/);
    expect(at(2026, 11, 25, 23, 59).short).not.toMatch(/2026/);
    expect(at(2025, 11, 26, 15, 0).short).toMatch(/2025/);
  });
  it("is left out when it isn't known", () => expect(postedAt("unknown", now)).toBeNull());
});
