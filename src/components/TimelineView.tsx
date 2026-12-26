import { useEffect, useMemo, useRef, useState } from "react";
import { api, errText } from "../lib/api";
import type { Clip, ClipState, RoomInfo, Timeline } from "../lib/schemas";
import { fit, gridStep, scale, span } from "../lib/timeline";

const STATE: Record<ClipState, { name: string; mark: string }> = {
  SAID: { name: "spoke", mark: "" },
  QUIET: { name: "said nothing here", mark: "–" },
  FAILED: { name: "failed", mark: "✕" },
  DROPPED: { name: "dropped", mark: "⊘" },
  WAITING: { name: "waiting", mark: "" },
  WRITING: { name: "writing now", mark: "…" },
};
const ROW = 46;
const clock = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit", second: "2-digit" });
const day = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });

/** A room as tracks of turns. Read only. */
export default function TimelineView({ runId, rooms, roomId, operator, tick }: { runId: string; rooms: RoomInfo[]; roomId: string | null; operator: boolean; tick: number }) {
  const [room, setRoom] = useState(roomId && rooms.some((r) => r.id === roomId) ? roomId : rooms[0]?.id ?? "");
  const [data, setData] = useState<Timeline | null>(null);
  const [err, setErr] = useState<string | null>(null);
  // Chosen by hand. Until then: whatever shows the most.
  const [chosenZoom, setZoom] = useState<number | null>(null);
  const [wide, setWide] = useState(900);
  const frame = useRef<HTMLDivElement>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);

  useEffect(() => { setData(null); setPicked(null); setZoom(null); atEnd.current = true; }, [room, operator]);
  useEffect(() => {
    let gone = false;
    if (room) api.timeline(runId, room).then((t) => { if (!gone) { setData(t); setErr(null); } }).catch((e) => { if (!gone) setErr(errText(e)); });
    return () => { gone = true; };
  }, [runId, room, operator, tick]);

  useEffect(() => {
    const look = new ResizeObserver(([e]) => setWide(e.contentRect.width));
    if (frame.current) look.observe(frame.current);
    return () => look.disconnect();
  }, []);
  const zoom = useMemo(() => chosenZoom ?? (data ? fit(data.clips, data.now_ms, wide - 134) : 12), [chosenZoom, data, wide]);
  const s = useMemo(() => (data ? scale(data.clips, data.now_ms, zoom) : null), [data, zoom]);
  useEffect(() => {
    if (box.current && atEnd.current) box.current.scrollLeft = box.current.scrollWidth;
  }, [s]);

  const clips = data?.clips ?? [];
  const chosen = clips.find((c) => c.id === picked) ?? null;
  const cause = chosen?.because ? clips.find((c) => c.message_id === chosen.because) ?? null : null;
  const effects = chosen?.message_id ? clips.filter((c) => c.because === chosen.message_id) : [];
  const near = new Set([cause?.id, ...effects.map((c) => c.id)]);
  const name = (c: Clip) => data?.tracks.find((t) => t.id === c.track)?.name ?? c.track;
  const go = (c: Clip) => {
    setPicked(c.id);
    atEnd.current = false;
    document.getElementById(`clip-${c.id}`)?.scrollIntoView({ block: "nearest", inline: "center" });
  };
  const step = gridStep(zoom);

  return (
    <div className="col" ref={frame} style={{ height: "100%", minHeight: 0 }}>
      <div className="row">
        <select value={room} onChange={(e) => setRoom(e.target.value)} aria-label="Room">{rooms.map((r) => <option key={r.id} value={r.id}>{r.name}</option>)}</select>
        <label className="row small muted">Zoom <input type="range" min={1} max={60} value={zoom} onChange={(e) => setZoom(Number(e.target.value))} aria-label="Zoom" /></label>
        <span className="row small muted" aria-label="Legend">
          <i className="tl-key SAID" /> spoke <i className="tl-key wait" /> waiting <i className="tl-key QUIET" /> said nothing <i className="tl-key FAILED" /> failed or dropped <i className="tl-key you" /> you
        </span>
      </div>
      {err && <div className="banner err">{err}</div>}
      {data && s && (clips.length === 0 ? <div className="empty">Nobody has said anything in this room yet.</div> : (
        <div className="tl" ref={box} onScroll={(e) => { const b = e.currentTarget; atEnd.current = b.scrollLeft + b.clientWidth > b.scrollWidth - 40; }}>
          <div className="tl-names">
            <div className="tl-top" />
            {data.tracks.map((t) => <div key={t.id} className="tl-name" style={{ height: ROW }}><span>{t.icon}</span><span className="ellipsis">{t.name}</span></div>)}
          </div>
          <div className="tl-area" style={{ width: s.width }}>
            <div className="tl-top">
              {s.stretches.map((r) => <span key={r.from} className="tl-when" style={{ left: r.x }}>{(r.to - r.from) / 1000 * zoom > 60 || s.stretches.length < 3 ? day.format(r.from) : ""}</span>)}
            </div>
            {s.stretches.flatMap((r) => Array.from({ length: Math.min(400, Math.floor((r.to - r.from) / 1000 / step)) }, (_, i) => (
              <span key={`${r.from}-${i}`} className="tl-line" style={{ left: r.x + (i + 1) * step * zoom }}><em>{span((i + 1) * step * 1000)}</em></span>
            )))}
            {s.pauses.map((p) => <span key={p.x} className="tl-pause" style={{ left: p.x }} title={`Quiet for ${span(p.ms)}`}>{span(p.ms)}</span>)}
            {data.tracks.map((t) => (
              <div key={t.id} className="tl-row" style={{ height: ROW }}>
                {clips.filter((c) => c.track === t.id).map((c) => <ClipView key={c.id} c={c} now={data.now_ms} x={s.x} who={t.name} picked={c.id === picked} near={near.has(c.id)} onPick={() => setPicked(c.id === picked ? null : c.id)} />)}
              </div>
            ))}
          </div>
        </div>
      ))}
      {data?.more && <div className="small faint">Only the newest 400 turns are shown.</div>}
      {chosen ? (
        <div className="card col small tl-card">
          <div className="row">
            <b>{name(chosen)}</b><span className="badge outline">{STATE[chosen.state].name}</span>
            {chosen.private && <span className="badge violet">private</span>}
            {chosen.blind && <span className="badge violet" title="Written without seeing the others' answers">blind</span>}
            <span className="muted">{clock.format(chosen.start_ms ?? chosen.asked_ms ?? 0)}</span>
            {chosen.asked_ms != null && chosen.start_ms != null && <span className="muted">waited {span(chosen.start_ms - chosen.asked_ms)}</span>}
            {chosen.asked_ms != null && chosen.start_ms != null && chosen.end_ms != null && <span className="muted">worked {span(chosen.end_ms - chosen.start_ms)}</span>}
            {chosen.model && <span className="muted">{chosen.model}{chosen.thinking ? `, thinking ${chosen.thinking.toLowerCase()}` : ""}</span>}
          </div>
          {chosen.text != null ? <div style={{ whiteSpace: "pre-wrap" }}>{chosen.text}</div> : chosen.state === "SAID" && <div className="faint">Its words appear once everyone has answered.</div>}
          {chosen.reason && <div className="muted">Got a turn because: {chosen.reason}.{chosen.outcome && chosen.state !== "SAID" ? ` Ended with: ${chosen.outcome}.` : ""}</div>}
          <div className="row">
            {cause && <button className="btn sm" onClick={() => go(cause)}>← set off by {name(cause)}</button>}
            {effects.map((c) => <button key={c.id} className="btn sm" onClick={() => go(c)}>→ {name(c)} {STATE[c.state].name}</button>)}
          </div>
        </div>
      ) : clips.length > 0 && <div className="small faint">Click a block to see what was said, how long it took, what set it off and what came of it. Pauses over 15 seconds are shortened.</div>}
    </div>
  );
}

function ClipView({ c, now, x, who, picked, near, onPick }: { c: Clip; now: number; x: (ms: number) => number; who: string; picked: boolean; near: boolean; onPick: () => void }) {
  const cls = `${picked ? " picked" : ""}${near ? " near" : ""}`;
  const label = `${who} ${STATE[c.state].name}${c.text ? `: ${c.text}` : ""}`;
  if (c.asked_ms == null) {
    return <button id={`clip-${c.id}`} className={`tl-dot${cls}`} style={{ left: x(c.start_ms ?? 0) }} onClick={onPick} aria-label={label} title={label} />;
  }
  const from = x(c.asked_ms);
  const start = x(c.start_ms ?? now);
  const end = x(c.end_ms ?? now);
  return (
    <>
      <span className="tl-wait" style={{ left: from, width: Math.max(0, start - from) }} />
      <button id={`clip-${c.id}`} className={`tl-clip ${c.state}${c.private ? " private" : ""}${cls}`} style={{ left: c.start_ms == null ? from : start, width: Math.max(c.start_ms == null ? 14 : 8, end - (c.start_ms == null ? from : start) - 2) }} onClick={onPick} aria-label={label} title={label}>
        {STATE[c.state].mark}{c.text}
      </button>
    </>
  );
}
