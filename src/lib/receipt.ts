// Words for what a reply was given (see crates/roomlab-core/src/receipt.rs).
import type { CopiedFrom, SawFile, SawPicture } from "./schemas";

export const shownOf = (f: SawFile): string => {
  if (f.shown >= f.total) return "all of it";
  if (f.shown === 0) return `nothing, there was no room (${f.total.toLocaleString("en-US")} characters)`;
  // Never round up to a whole file.
  return `the first ${Math.min(99, Math.max(1, Math.round((f.shown / f.total) * 100)))}% (${f.shown.toLocaleString("en-US")} of ${f.total.toLocaleString("en-US")} characters)`;
};

const PICTURE: Record<string, string> = {
  SENT: "sent",
  CANNOT_SEE: "not sent: this model can't see pictures",
  UNREADABLE: "not sent: the file couldn't be read",
  REFUSED: "refused by the model, so it only got the name",
};
export const pictureOf = (p: SawPicture): string => PICTURE[p.status] ?? p.status;

const COPIED: Record<string, string> = {
  REWRITTEN: "It was asked for its own words and wrote this instead.",
  SILENT: "It was asked for its own words and chose to say nothing.",
  STILL_COPIED: "It was asked for its own words, but copied again.",
  KEPT: "There was no usable second try, so the copy was posted.",
};
export const copiedOf = (c: CopiedFrom, who: string): string => `The first version repeated ${c.words} words in a row from ${who}. ${COPIED[c.outcome] ?? ""}`.trim();
