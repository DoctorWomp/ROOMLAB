import { describe, expect, it } from "vitest";
import { bySection } from "./memory";
import type { Memory } from "./schemas";

const m = (id: string, status: string, kind: Memory["kind"] = "NOTE", pinned = false) => ({ id, status, kind, pinned }) as Memory;

describe("an agent's memory on screen", () => {
  it("shows every note exactly once, pinned ones first, and drops only what is settled", () => {
    const s = bySection([m("a", "KEPT"), m("b", "KEPT", "NOTE", true), m("c", "PROPOSED"), m("d", "FADED"), m("e", "REPLACED"), m("f", "OPEN", "QUESTION"), m("g", "RAISED", "PROMISE"), m("h", "DONE", "QUESTION")]);
    expect(s.kept.map((x) => x.id)).toEqual(["b", "a"]);
    expect(s.waiting.map((x) => x.id)).toEqual(["c"]);
    expect(s.old.map((x) => x.id)).toEqual(["e", "d"]);
    expect(s.open.map((x) => x.id)).toEqual(["f"]);
  });
});
