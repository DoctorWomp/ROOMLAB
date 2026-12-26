import type { Clip } from "./schemas";

/** Longer pauses than this are drawn at a fixed width, so a night doesn't push the chat off the screen. */
export const LONG_PAUSE = 15_000;
export const PAUSE_WIDTH = 46;
const EDGE = 18;

export interface Stretch { from: number; to: number; x: number }
export interface Pause { x: number; ms: number }
export interface Scale { stretches: Stretch[]; pauses: Pause[]; width: number; x: (ms: number) => number }

/** Where each moment goes. Within a stretch of activity time is true to scale. */
export function scale(clips: Clip[], now: number, perSecond: number): Scale {
  const spans = clips
    .map((c) => {
      const from = c.asked_ms ?? c.start_ms ?? now;
      const busy = c.state === "WAITING" || c.state === "WRITING";
      return [from, Math.max(from, busy ? now : c.end_ms ?? c.start_ms ?? from)] as const;
    })
    .sort((a, b) => a[0] - b[0]);
  const stretches: Stretch[] = [];
  const pauses: Pause[] = [];
  let x = EDGE;
  for (const [from, to] of spans) {
    const last = stretches[stretches.length - 1];
    if (last && from - last.to <= LONG_PAUSE) {
      last.to = Math.max(last.to, to);
      continue;
    }
    if (last) {
      x = last.x + ((last.to - last.from) / 1000) * perSecond;
      pauses.push({ x, ms: from - last.to });
      x += PAUSE_WIDTH;
    }
    stretches.push({ from, to, x });
  }
  const at = (ms: number) => {
    let s = stretches[0];
    for (const t of stretches) if (t.from <= ms) s = t;
    if (!s) return EDGE;
    return s.x + ((Math.min(Math.max(ms, s.from), s.to) - s.from) / 1000) * perSecond;
  };
  const end = stretches[stretches.length - 1];
  return { stretches, pauses, x: at, width: (end ? at(end.to) : EDGE) + 160 };
}

/** The closest look that still shows everything, or a middling one when there is too much for that. */
export function fit(clips: Clip[], now: number, room: number): number {
  for (let z = 60; z >= 6; z -= 2) if (scale(clips, now, z).width <= room) return z;
  return 12;
}

/** Even steps for the time grid, with room for a label between two lines. */
export function gridStep(perSecond: number): number {
  return [1, 2, 5, 10, 15, 30, 60, 120, 300, 600].find((s) => s * perSecond >= 70) ?? 600;
}

export function span(ms: number): string {
  const s = Math.max(0, ms) / 1000;
  if (s < 10) return `${s.toFixed(1)} s`;
  if (s < 90) return `${Math.round(s)} s`;
  if (s < 90 * 60) return `${Math.round(s / 60)} min`;
  if (s < 36 * 3600) return `${Math.round(s / 3600)} h`;
  return `${Math.round(s / 86400)} days`;
}
