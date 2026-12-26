import { describe, expect, it } from "vitest";
import { typedMove } from "./move";

const places: [string, string][] = [["courtyard", "Courtyard"], ["great_hall", "Great Hall"], ["library", "Library"]];
const does = (t: string) => { const m = typedMove(t, places); return m && `${m.does} ${m.to}`; };

describe("typing a move in a Story room", () => {
  it("moves you", () => {
    for (const t of ["move to the great hall", "Go to Great Hall.", "I walk into the Great Hall", "enter the great hall!", "*heads back to the great hall*", "/go great_hall", "I sneak quietly into the great hall"]) expect(does(t), t).toBe("move great_hall");
  });
  it("is speech when there is more to it, and says so", () => {
    for (const t of ["go to the library and grab the map", "go to the library?", "Return to the library, Vex"]) expect(does(t), t).toBe("say library");
  });
  it("is plain speech otherwise", () => {
    for (const t of ["\"go to the library\"", "“go to the library”", "Vex, go to the library", "@Vex go to the library", "let's go to the library", "who is in the library?", "go to hell", "I love the library", "", "run!"]) expect(does(t), t).toBeNull();
  });
  it("treats a place you don't know like one that doesn't exist", () => {
    expect(does("go to the crypt")).toBe(does("go to the kitchen"));
  });
});
