import { describe, expect, it } from "vitest";
import { EMPTY, afterSending, blocked, draftKey, getDraft, updateDraft } from "./drafts";

describe("message box drafts", () => {
  it("keeps each room's text, picture and recipient apart", () => {
    const a = draftKey("run", "a"), b = draftKey("run", "b");
    updateDraft(a, () => ({ text: "secret", to: "ada", toName: "Ada" }));
    // The upload finishes after the user has moved to room b.
    updateDraft(a, (d) => ({ atts: [...d.atts, { id: "att_1", name: "p.png" }] }));
    expect(getDraft(b)).toEqual(EMPTY);
    expect(getDraft(draftKey("other", "a"))).toEqual(EMPTY);
    expect(getDraft(a)).toMatchObject({ text: "secret", to: "ada", atts: [{ id: "att_1" }] });
  });
  it("never sends a private message to everyone because its recipient left", () => {
    const d = { ...EMPTY, text: "hi", to: "ada", toName: "Ada" };
    expect(blocked(d, ["ada", "bo"])).toBeNull();
    expect(blocked(d, ["bo"])).toContain("Ada can't be messaged");
  });
  it("clears only what was sent", () => {
    const sent = { ...EMPTY, text: "hi", to: "ada", toName: "Ada", atts: [{ id: "a", name: "a" }] };
    const k = draftKey("run", "sending");
    updateDraft(k, () => ({ ...sent, sending: true }));
    expect({ ...getDraft(k), ...afterSending(getDraft(k), sent) }).toEqual({ ...EMPTY, to: "ada", toName: "Ada" });
    // More typed, and another picture started, before the send finished.
    updateDraft(k, () => ({ text: "hi there", uploading: 1 }));
    updateDraft(k, (d) => afterSending(d, sent));
    updateDraft(k, (d) => ({ uploading: d.uploading - 1, atts: [...d.atts, { id: "b", name: "b" }] }));
    expect(getDraft(k)).toMatchObject({ text: " there", uploading: 0, sending: false, atts: [{ id: "b" }] });
    expect(blocked(getDraft(k), ["ada"])).toBeNull();
  });
  it("waits for pictures and needs something to send", () => {
    expect(blocked({ ...EMPTY, text: "hi", uploading: 1 }, [])).toContain("picture");
    expect(blocked(EMPTY, [])).toBe("Type a message");
    expect(blocked({ ...EMPTY, atts: [{ id: "x", name: "x" }] }, [])).toBeNull();
  });
});
