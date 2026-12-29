import { beforeEach, describe, expect, it, vi } from "vitest";
import { afterSending, draftKey, EMPTY, getDraft, updateDraft } from "./drafts";
import { linksIn, openLinks, troubles, unopened } from "./links";

const readLink = vi.fn();
vi.mock("./api", () => ({ api: { readLink: (...a: unknown[]) => readLink(...a) }, errText: (e: unknown) => String(e) }));

describe("links in a message", () => {
  beforeEach(() => { readLink.mockReset(); });
  it("are found without the punctuation around them", () => {
    expect(linksIn("See https://a.org/x_(y), (https://b.org/z). And https://a.org/x_(y)! http:// nothttp ftp://c.org")).toEqual(["https://a.org/x_(y)", "https://b.org/z"]);
    expect(linksIn("**https://a.org/b**")).toEqual(["https://a.org/b"]);
    expect(linksIn("no links")).toEqual([]);
  });
  it("are opened once, and what fails says why", async () => {
    const k = draftKey("run", "links");
    readLink.mockImplementation(async (_r, _o, url) => { if (url.includes("bad")) throw "this is a PDF"; return { id: "att_1", title: "A page", site: "a.org", chars: 10, cut: false }; });
    updateDraft(k, () => ({ text: "https://a.org/1 https://bad.org/2" }));
    await Promise.all([openLinks(k, "run", "links"), openLinks(k, "run", "links")]);
    expect(readLink).toHaveBeenCalledTimes(2);
    expect(getDraft(k)).toMatchObject({ reading: [], atts: [{ id: "att_1", name: "A page · a.org", url: "https://a.org/1" }] });
    expect(troubles(getDraft(k))).toEqual([["https://bad.org/2", "this is a PDF"]]);
    expect(unopened(getDraft(k))).toEqual([]);
    // Sent: the next message starts fresh.
    const sent = getDraft(k);
    updateDraft(k, (d) => afterSending(d, sent));
    expect(getDraft(k)).toEqual(EMPTY);
  });
  it("stay within what a message can carry", async () => {
    const k = draftKey("run", "full");
    updateDraft(k, () => ({ text: "https://a.org/1 https://a.org/2 https://a.org/3 https://a.org/4", atts: ["w", "x", "y", "z"].map((id) => ({ id, name: id })) }));
    expect(unopened(getDraft(k))).toHaveLength(3);
    await openLinks(k, "run", "full");
    expect(readLink).not.toHaveBeenCalled();
    expect(troubles(getDraft(k))[0][1]).toContain("up to 4");
  });
});
