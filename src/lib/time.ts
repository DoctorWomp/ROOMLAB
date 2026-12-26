const clock = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const day = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
const dayAndYear = new Intl.DateTimeFormat(undefined, { year: "numeric", month: "short", day: "numeric" });
const everything = new Intl.DateTimeFormat(undefined, { dateStyle: "full", timeStyle: "medium" });

/** When a message was posted, in this computer's time zone: just the time today, with the date before that. */
export function postedAt(iso: string, now = new Date()): { short: string; full: string } | null {
  const t = new Date(iso);
  if (Number.isNaN(t.getTime())) return null;
  const time = clock.format(t);
  const short = t.toDateString() === now.toDateString() ? time : `${(t.getFullYear() === now.getFullYear() ? day : dayAndYear).format(t)}, ${time}`;
  return { short, full: everything.format(t) };
}
