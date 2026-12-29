import { useEffect, useMemo, useRef, useState } from "react";
import { api, errText } from "../lib/api";
import type { DraftUpdate, MessageView, RoomInfo, ShownAttachment } from "../lib/schemas";
import { madeLabel, RichText } from "../lib/text";
import { site } from "../lib/links";
import { postedAt } from "../lib/time";
import ReplyReceipt from "./ReplyReceipt";
import { confirmAction, KindTag, useRun } from "./ui";

function Attachment({ runId, id, n }: { runId: string; id: string; n: number }) {
  const run = useRun();
  const [a, setA] = useState<ShownAttachment | null>(null);
  const [open, setOpen] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    api.getAttachment(runId, id).then(setA).catch((e) => setErr(errText(e)));
  }, [runId, id]);
  if (err) return <div className="small faint">[attachment unavailable to this view]</div>;
  if (!a) return <div className="small faint">loading attachment…</div>;
  if (a.text == null) return <img className="att" src={a.url ?? ""} alt="Attached picture" />;
  if (a.source) {
    const s = a.source;
    return (
      <div className="file">
        <span className="row">
          <button className="btn sm" aria-expanded={open} title={s.url} onClick={() => setOpen(!open)}>{s.cited ? <b>[{n}]</b> : "🌐"} {s.title || a.name} <span className="faint">{site(s.url)} · {open ? "hide" : s.cited ? "show what was read" : "show"}</span></button>
          <button className="btn ghost sm" title={`Open ${s.url} in your browser`} onClick={() => run(() => api.openSource(runId, id))}>Open in browser ↗</button>
        </span>
        {open && <pre className="file-text">{a.text}{s.cut && !s.cited ? "\n\n(The page goes on. RoomLab kept the beginning.)" : ""}</pre>}
      </div>
    );
  }
  return (
    <div className="file">
      <button className="btn sm" aria-expanded={open} onClick={() => setOpen(!open)}>📄 {a.name} <span className="faint">{a.text.length.toLocaleString()} characters · {open ? "hide" : "show"}</span></button>
      {open && <pre className="file-text">{a.text}</pre>}
    </div>
  );
}

export default function ChatTimeline({ runId, room, tick, drafts, operator, onInspect }: { runId: string; room: RoomInfo; tick: number; drafts: DraftUpdate[]; operator: boolean; onInspect: (id: string) => void }) {
  const [msgs, setMsgs] = useState<MessageView[]>([]);
  const [err, setErr] = useState<string | null>(null);
  const [quiet, setQuiet] = useState<string[]>([]);
  const [receipt, setReceipt] = useState<MessageView | null>(null);
  const run = useRun();
  const [filter, setFilter] = useState("");
  const [kind, setKind] = useState("ALL");
  const ref = useRef<HTMLDivElement>(null);
  const stick = useRef(true);

  useEffect(() => {
    let alive = true;
    api.listMessages(runId, room.id).then((m) => alive && (setMsgs(m), setErr(null))).catch((e) => alive && setErr(errText(e)));
    api.choseSilence(runId, room.id).then((q) => alive && setQuiet(q)).catch(() => alive && setQuiet([]));
    return () => { alive = false; };
  }, [runId, room.id, tick]);

  useEffect(() => {
    const el = ref.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [msgs, drafts]);

  const shown = useMemo(() => {
    const f = filter.trim().toLowerCase();
    return msgs.filter((m) => (kind === "ALL" || m.author_kind === kind) && (!f || m.text.toLowerCase().includes(f) || m.author_name.toLowerCase().includes(f)));
  }, [msgs, filter, kind]);

  return (
    <>
      <div className="chat-tools">
        <input placeholder="Search messages or speaker…" value={filter} onChange={(e) => setFilter(e.target.value)} style={{ flex: 1, minHeight: 26 }} aria-label="Filter messages" />
        <select value={kind} onChange={(e) => setKind(e.target.value)} aria-label="Filter by author type" style={{ minHeight: 26 }}>
          {["ALL", "HUMAN", "AGENT", "NARRATOR", "WORLD", "TOOL", "SYSTEM"].map((k) => <option key={k}>{k}</option>)}
        </select>
        <span className="small faint">{shown.length}/{msgs.length}</span>
      </div>
      <div className="chat" ref={ref} onScroll={(e) => { const el = e.currentTarget; stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 60; }} role="log" aria-live="polite">
        {err && <div className="err small">{err}</div>}
        {!shown.length && !err && <div className="empty">No messages yet. Say hello — agents respond on their own schedule; silence is allowed.</div>}
        {shown.map((m) => {
          const k = m.author_kind;
          const cls = k === "WORLD" ? "world" : k === "NARRATOR" ? "narrator" : k === "SYSTEM" ? "system" : k === "TOOL" ? "tool" : "";
          const at = m.at ? postedAt(m.at) : null;
          const icon = m.author_icon || (k === "WORLD" ? "🌍" : k === "TOOL" ? "🔧" : k === "SYSTEM" ? "⚙" : "📜");
          return (
            <article key={m.message_id} className={`msg ${cls} ${m.private ? "private" : ""}`} aria-label={`${k} message from ${m.author_name}`}>
              <button className="avatar" style={{ border: 0, cursor: k === "AGENT" || k === "HUMAN" ? "pointer" : "default" }} onClick={() => (k === "AGENT" || k === "HUMAN") && onInspect(m.author_id)} aria-label={`Inspect ${m.author_name}`}>{icon}</button>
              <div>
                <div className="head">
                  <span className="name">{m.author_name}</span>
                  {at && <time className="faint small" dateTime={m.at!} title={at.full}>{at.short}</time>}
                  <KindTag kind={k} />
                  {m.is_demo && <span className="badge amber" title="Produced by a deterministic scripted policy, not a model">DEMO</span>}
                  {m.model_id && <span className="badge cyan" title="Model that produced this message">{m.model_id}</span>}
                  {m.made && <span className="badge outline" title="Time from sending the request to the last word, without waiting in the queue">{madeLabel(m.made)}</span>}
                  {m.confidence && m.confidence !== "COMMIT" && <span className={`badge ${m.confidence === "HELD_OPEN" ? "amber" : "cyan"}`} title="The model’s own word for how sure it is, not a measurement">{m.confidence}</span>}
                  {m.private && <span className="badge outline" title={`Visibility: ${m.visibility}`}>🔒 {m.visibility === "OPERATOR_ONLY" ? "operator only" : `→ ${m.recipient_names.join(", ") || "limited audience"}`}</span>}
                  {(m.visibility === "DIRECT" || m.visibility === "PARENT_ONLY") && room.kind !== "STORY" && (
                    <button
                      className="btn ghost sm"
                      title="Post a copy to everyone in this room. The original stays private."
                      onClick={async () => (await confirmAction(`Share this private message from ${m.author_name} with everyone in ${room.name}? Agents will be able to use it, and that can't be undone.`, "Share")) && run(() => api.shareMessage(runId, m.message_id), "Shared with the room")}
                    >
                      Share with room
                    </button>
                  )}
                  {operator && m.model_id && !m.held && <button className="btn ghost sm" title="Which messages, files and pictures this agent had in front of it when it wrote this" onClick={() => setReceipt(m)}>What it saw</button>}
                  <span className="faint small">#{m.seq}</span>
                </div>
                {m.held ? <div className="body faint">Has answered. Shown when everyone has.</div> : <div className="body"><RichText text={m.text} /></div>}
                {m.reaction_lane && (
                  <div className="lane" title="Reaction lane: an outward expressive trajectory, not a verified feeling">
                    <span className="owner">{m.reaction_lane.owner === "CHARACTER" ? `Character: ${m.reaction_lane.owner_name}` : m.reaction_lane.owner === "READER_HYPOTHETICAL" ? "Reader (hypothetical)" : "SOMA (expression)"}</span>
                    {m.reaction_lane.steps.join(" → ")}
                  </div>
                )}
                {m.attachments.map((a, i) => <Attachment key={a} runId={runId} id={a} n={i + 1} />)}
              </div>
            </article>
          );
        })}
        {quiet.length > 0 && !filter && kind === "ALL" && (
          <div className="quiet" title="Agents are allowed to stay silent. Mention one with @ to get an answer.">{quiet.join(" and ")} read your message and chose not to reply.</div>
        )}
        {drafts.map((d) => (
          <article key={d.job_id} className="msg draft" aria-label={`${d.agent_name} is drafting`}>
            <div className="avatar">✍</div>
            <div>
              <div className="head"><span className="name">{d.agent_name}</span><span className="badge cyan pulse">{d.held ? "answering" : "streaming · unvalidated draft"}</span></div>
              <div className="body mono small">{d.held ? "Shown when everyone has answered." : d.text || "…"}</div>
            </div>
          </article>
        ))}
      </div>
      {receipt && <ReplyReceipt runId={runId} message={receipt} onClose={() => setReceipt(null)} />}
    </>
  );
}
