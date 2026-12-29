// Links in a message that is being written. While web access is on, RoomLab opens them before the message
// goes out, so everyone in the room gets the page's text and nobody guesses what is behind the address.
import { api, errText } from "./api";
import { getDraft, updateDraft, type Draft } from "./drafts";

/** Per message, so a pasted list doesn't open a hundred pages. */
export const MAX_LINKS = 3;
const MAX_ATTACHED = 4;
/** The person took the page off the message again: don't open it a second time. */
export const LEFT_OUT = "";

/** The addresses in a message, each once, without the punctuation around them. As in `web::links_in`. */
export function linksIn(text: string): string[] {
  const out: string[] = [];
  for (const m of text.matchAll(/https?:\/\/[^\s<>"`“”|]+/gi)) {
    let l = m[0];
    for (;;) {
      let cut = l.replace(/[.,;:!?'’*_…\]}]+$/, "");
      if (cut.endsWith(")") && cut.split(")").length > cut.split("(").length) cut = cut.slice(0, -1);
      if (cut === l) break;
      l = cut;
    }
    if (URL.canParse(l) && new URL(l).host && !out.includes(l)) out.push(l);
  }
  return out;
}

/** Links that nobody has tried to open yet. */
export const unopened = (d: Draft): string[] => linksIn(d.text).slice(0, MAX_LINKS).filter((l) => !(l in d.links) && !d.atts.some((a) => a.url === l));

/** Links that couldn't be opened, and why. */
export const troubles = (d: Draft): [string, string][] => linksIn(d.text).filter((l) => d.links[l]).map((l) => [l, d.links[l]]);

export const site = (url: string) => new URL(url).host.replace(/^www\./, "");

const under_way = new Map<string, Promise<void>>();

/** Open one link and put its page on the message, or note why that didn't work. */
function open(key: string, runId: string, roomId: string, url: string): Promise<void> {
  const id = `${key} ${url}`;
  const now = under_way.get(id);
  if (now) return now;
  updateDraft(key, (d) => ({ reading: [...d.reading, url] }));
  const p = (async () => {
    let change: (d: Draft) => Partial<Draft>;
    try {
      const d = getDraft(key);
      if (d.atts.length + d.uploading >= MAX_ATTACHED) throw `A message can carry up to ${MAX_ATTACHED} files and pages.`;
      const r = await api.readLink(runId, roomId, url);
      const name = `${r.title || r.site} · ${r.site}${r.cut ? " (the beginning)" : ""}`;
      change = (d) => ({ atts: [...d.atts, { id: r.id, name, text: true, url }] });
    } catch (e) {
      const why = errText(e);
      change = (d) => ({ links: { ...d.links, [url]: why } });
    }
    under_way.delete(id);
    updateDraft(key, (d) => ({ ...change(d), reading: d.reading.filter((x) => x !== url) }));
  })();
  under_way.set(id, p);
  return p;
}

/** Open what hasn't been tried, and wait for what is under way. */
export async function openLinks(key: string, runId: string, roomId: string) {
  // One after another: each needs to know how much room the message still has.
  for (const l of unopened(getDraft(key))) await open(key, runId, roomId, l);
}
