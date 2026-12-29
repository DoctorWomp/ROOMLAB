// What is typed, attached and chosen in each room's message box. Kept per room, so a private
// message or a file meant for one room can't go out in another after switching.
import { useSyncExternalStore } from "react";

export interface Draft {
  text: string;
  /** Agent id for a private message, or "" for everyone. */
  to: string;
  toName: string;
  /** `url`: the link in the text that this page was read from. */
  atts: { id: string; name: string; text?: boolean; url?: string }[];
  /** Links that won't be on the message: why they couldn't be opened, or "" if you took the page off. */
  links: Record<string, string>;
  /** Links being opened now. */
  reading: string[];
  sending: boolean;
  uploading: number;
}

export const EMPTY: Draft = { text: "", to: "", toName: "", atts: [], links: {}, reading: [], sending: false, uploading: 0 };

const drafts = new Map<string, Draft>();
const listeners = new Set<() => void>();

export const draftKey = (runId: string, roomId: string) => `${runId}/${roomId}`;
export const getDraft = (key: string) => drafts.get(key) ?? EMPTY;

/** Also safe after the user has moved to another room: the change lands in the room it is for. */
export function updateDraft(key: string, change: (d: Draft) => Partial<Draft>) {
  const d = getDraft(key);
  drafts.set(key, { ...d, ...change(d) });
  listeners.forEach((l) => l());
}

export const useDraft = (key: string) =>
  useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => getDraft(key));

/** Clear what was sent, and keep what was typed or attached in the meantime. */
export const afterSending = (now: Draft, sent: Draft): Partial<Draft> => ({
  sending: false,
  links: {},
  text: now.text.startsWith(sent.text) ? now.text.slice(sent.text.length) : now.text,
  atts: now.atts.filter((a) => !sent.atts.some((s) => s.id === a.id)),
});

/** Why this can't be sent right now, or null. */
export function blocked(d: Draft, reachable: string[]): string | null {
  if (d.sending) return "Sending…";
  if (d.uploading) return "Adding the file…";
  // Never fall back to everyone: the message was meant to be private.
  if (d.to && !reachable.includes(d.to)) return `${d.toName || "That agent"} can't be messaged here any more. Choose who should get this.`;
  if (!d.text.trim() && !d.atts.length) return "Type a message";
  return null;
}
