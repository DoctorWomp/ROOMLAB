import { useEffect, useState } from "react";
import { api, errText } from "../lib/api";
import { bySection, HOW, NOTE_CHARS } from "../lib/memory";
import type { Memory, MemoryChange, RoomInfo } from "../lib/schemas";
import { postedAt } from "../lib/time";
import { confirmAction, useRun } from "./ui";

/** What one agent remembers. You can read, change and remove all of it. */
export default function MemoryTab(p: { runId: string; agentId: string; name: string; rooms: RoomInfo[]; roomId: string | null; fixed: boolean; tick: number }) {
  const run = useRun();
  const [all, setAll] = useState<Memory[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [again, setAgain] = useState(0);
  const [text, setText] = useState("");
  const [secret, setSecret] = useState(false);
  const [edit, setEdit] = useState<{ id: string; text: string } | null>(null);
  useEffect(() => {
    let gone = false;
    api.listMemories(p.runId, p.agentId).then((m) => { if (!gone) { setAll(m); setErr(null); } }).catch((e) => { if (!gone) setErr(errText(e)); });
    return () => { gone = true; };
  }, [p.runId, p.agentId, p.tick, again]);

  const here = p.rooms.find((r) => r.id === p.roomId);
  const off = here?.kind === "COMMONS" && !here.settings.memory_card;
  const act = async (f: () => Promise<unknown>) => { const ok = (await run(() => f().then(() => true))) === true; setAgain((x) => x + 1); return ok; };
  const change = (id: string, c: MemoryChange) => act(() => api.changeMemory(p.runId, id, c));
  const remove = async (m: Memory) => (await confirmAction(`Delete this for good?\n\n“${m.text}”\n\nThe chat message it came from stays.`, "Delete")) && act(() => api.forgetMemory(p.runId, m.id));
  const add = async () => { if (await act(() => api.writeMemory(p.runId, p.agentId, p.roomId!, text, secret))) setText(""); };

  if (err) return <div className="err small">{err}</div>;
  if (!all) return <div className="faint small">Loading…</div>;
  const s = bySection(all);

  const item = (m: Memory) => (
    <div key={m.id} className="card memory" role="group" aria-label={m.text}>
      {edit?.id === m.id ? (
        <form className="col" onSubmit={async (e) => { e.preventDefault(); if (await change(m.id, { text: edit.text })) setEdit(null); }}>
          <textarea autoFocus rows={3} maxLength={NOTE_CHARS} aria-label="Note" value={edit.text} onChange={(e) => setEdit({ id: m.id, text: e.target.value })} />
          <div className="row"><button className="btn sm primary" disabled={!edit.text.trim()}>Save</button><button type="button" className="btn sm" onClick={() => setEdit(null)}>Cancel</button></div>
        </form>
      ) : <div className="memory-text">{m.pinned && "📌 "}{m.private && <span title="Said in private. Never used where others can read it.">🔒 </span>}{m.text}</div>}
      <div className="faint">
        {m.message_id ? `${m.author_name} said this` : "You wrote this"} · {p.rooms.find((r) => r.id === m.room_id)?.name ?? "another room"} · {postedAt(m.at)?.short ?? ""}{m.kind === "NOTE" && m.message_id ? ` · ${HOW[m.made_by] ?? m.made_by}` : ""}
      </div>
      {!p.fixed && edit?.id !== m.id && (
        <div className="row">
          {m.status === "PROPOSED" && <button className="btn sm cyan" onClick={() => change(m.id, { status: "KEPT" })}>✓ Keep</button>}
          {m.kind === "NOTE" && (m.status === "FADED" || m.status === "REPLACED") && <button className="btn sm" onClick={() => change(m.id, { status: "KEPT" })}>Use again</button>}
          {m.kind === "NOTE" && <button className="btn sm" onClick={() => setEdit({ id: m.id, text: m.text })}>Edit</button>}
          {m.status === "KEPT" && <button className="btn sm" aria-pressed={m.pinned} title="Pinned notes are never put away to make room" onClick={() => change(m.id, { pinned: !m.pinned })}>{m.pinned ? "Unpin" : "Pin"}</button>}
          {m.kind === "NOTE" && <button className="btn sm" title={m.private ? "Lets this agent use the note where others can read it" : "Only used when talking to you alone"} onClick={async () => (!m.private || (await confirmAction(`Let ${p.name} use this in front of everyone?\n\n“${m.text}”`, "Allow"))) && change(m.id, { private: !m.private })}>{m.private ? "Allow in public" : "Make private"}</button>}
          {m.kind !== "NOTE" && m.status === "OPEN" && <button className="btn sm" onClick={() => change(m.id, { status: "DROPPED" })}>Let it go</button>}
          <button className="btn sm danger" onClick={() => remove(m)}>{m.status === "PROPOSED" ? "Discard" : "Delete"}</button>
        </div>
      )}
    </div>
  );

  return (
    <div className="col small">
      {off && <div className="banner info">Notes are switched off in {here!.name}. {p.name} doesn’t use these there, and writes no new ones.</div>}
      {s.waiting.length > 0 && <><h3>Waiting for your yes ({s.waiting.length})</h3>{s.waiting.map(item)}</>}
      <h3>Notes ({s.kept.length})</h3>
      {s.kept.length === 0 && <div className="faint">None yet. {p.name} picks them from the chat when it’s quiet, or say “remember that …”.</div>}
      {s.kept.map(item)}
      {!p.fixed && here?.kind === "COMMONS" && (
        <form className="col" onSubmit={(e) => { e.preventDefault(); add(); }}>
          <textarea rows={2} maxLength={NOTE_CHARS} aria-label="New note" placeholder={`Something ${p.name} should know in ${here.name}`} value={text} onChange={(e) => setText(e.target.value)} />
          <div className="row"><button className="btn sm" disabled={!text.trim()}>Add note</button><label className="check"><input type="checkbox" checked={secret} onChange={(e) => setSecret(e.target.checked)} /> 🔒 private</label></div>
        </form>
      )}
      {s.open.length > 0 && <><h3>Open questions and promises</h3><div className="faint">{p.name} is reminded of each once, at a quiet moment.</div>{s.open.map(item)}</>}
      {s.old.length > 0 && <details><summary>Put away ({s.old.length})</summary><div className="faint">Replaced by a newer note, or moved out to make room. Not used.</div>{s.old.map(item)}</details>}
    </div>
  );
}
