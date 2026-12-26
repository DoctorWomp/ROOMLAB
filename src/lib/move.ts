/** What typing something about a place in a Story room does: move there, or say it aloud although it sounds like a move. */
export type Typed = { does: "move" | "say"; to: string; name: string } | null;

const words = (s: string) => s.toLowerCase().replace(/[_\s]+/g, " ").replace(/^the /, "").trim();
const VERB = String.raw`(?:go|goes|move|moves|walk|walks|run|runs|head|heads|step|steps|enter|enters|return|returns|travel|travels|proceed|proceeds|sneak|sneaks|climb|climbs)`;
const MOVE = new RegExp(String.raw`^\/?(?:i\s+)?${VERB}(?:\s+(?:back|over|down|up|quietly|slowly|quickly))*(?:\s+(?:to|into|in|towards?|through|inside))?\s+(.+)$`, "i");

/**
 * "move to the great hall", "I walk into the cellar" or "*heads back to the courtyard*" is a move. Anything more than that
 * is speech, and so is anything in quotes or addressed to someone.
 * `places` holds only what the player may know, so a hidden place is treated like one that doesn't exist.
 */
export function typedMove(text: string, places: [id: string, name: string][]): Typed {
  const t = text.trim().replace(/^([*_(])(.*?)[*_)]$/s, "$2").trim();
  const m = MOVE.exec(t.replace(/[.!]+$/, ""));
  if (!m) return null;
  const rest = words(m[1]);
  const exact = places.find(([id, name]) => rest === words(name) || rest === words(id));
  if (exact) return { does: "move", to: exact[0], name: exact[1] };
  const named = places.find(([, name]) => ` ${rest.replace(/[^\p{L}\p{N}]+/gu, " ")} `.includes(` ${words(name)} `));
  return named ? { does: "say", to: named[0], name: named[1] } : null;
}
