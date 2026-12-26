import { describe, expect, it } from "vitest";
import { copiedOf, pictureOf, shownOf } from "./receipt";

const file = (shown: number, total: number) => shownOf({ id: "f", name: "a.md", shown, total });

describe("what a reply saw, in words", () => {
  it("never calls a part of a file all of it", () => {
    expect(file(500, 500)).toBe("all of it");
    expect(file(9999, 10000)).toContain("the first 99%");
    expect(file(1, 10000)).toContain("the first 1%");
    expect(file(0, 10000)).toContain("nothing");
    expect(file(5333, 16000)).toBe("the first 33% (5,333 of 16,000 characters)");
  });
  it("says when a picture was not seen, and shows unknown states as they are", () => {
    expect(pictureOf({ id: "p", name: "a.png", status: "SENT" })).toBe("sent");
    expect(pictureOf({ id: "p", name: "a.png", status: "REFUSED" })).toContain("refused");
    expect(pictureOf({ id: "p", name: "a.png", status: "NEW_STATE" })).toBe("NEW_STATE");
  });
  it("tells what came of a copied passage", () => {
    expect(copiedOf({ message_id: "m", author_id: "x", words: 28, outcome: "STILL_COPIED" }, "Agent-X")).toBe("The first version repeated 28 words in a row from Agent-X. It was asked for its own words, but copied again.");
  });
});
