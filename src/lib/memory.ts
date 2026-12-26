// How an agent's memory is shown (see crates/roomlab-core/src/memory.rs).
import type { Memory } from "./schemas";

export const NOTE_CHARS = 240;

export const HOW: Record<string, string> = {
  ASKED: "saved on request",
  REVIEW: "picked by the model",
};

/** Settled questions and promises aren't shown: there is nothing left to do about them. */
export function bySection(all: Memory[]): { waiting: Memory[]; kept: Memory[]; open: Memory[]; old: Memory[] } {
  const notes = all.filter((m) => m.kind === "NOTE");
  const kept = notes.filter((m) => m.status === "KEPT");
  return {
    waiting: notes.filter((m) => m.status === "PROPOSED"),
    kept: [...kept.filter((m) => m.pinned), ...kept.filter((m) => !m.pinned)],
    open: all.filter((m) => m.kind !== "NOTE" && m.status === "OPEN"),
    old: notes.filter((m) => m.status === "REPLACED" || m.status === "FADED").reverse(),
  };
}
