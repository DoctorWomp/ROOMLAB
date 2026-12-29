import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../lib/api";
import type { RoomInfo, Thinking } from "../lib/schemas";
import { afterSending, blocked, draftKey, getDraft, updateDraft, useDraft } from "../lib/drafts";
import { LEFT_OUT, linksIn, openLinks, site, troubles, unopened } from "../lib/links";
import { mentionQuery } from "../lib/text";
import { typedMove } from "../lib/move";
import { useRun } from "./ui";

const toB64 = (buf: ArrayBuffer) => {
  let s = "";
  const b = new Uint8Array(buf);
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
};

/** Per message, as the backend enforces too. */
const MAX_FILES = 4;
const ACCEPT = ".md,.markdown,.txt,image/png,image/jpeg,image/webp,image/gif";

export default function MessageComposer({ runId, room, tick, disabledReason, thinking, onThinking, web, onWeb }: { runId: string; room: RoomInfo; tick: number; disabledReason: string | null; thinking: Thinking | null; onThinking: () => void; web: boolean; onWeb: () => void }) {
  const run = useRun();
  const key = draftKey(runId, room.id);
  const draft = useDraft(key);
  const { text, to, atts } = draft;
  const setText = (t: string) => updateDraft(key, () => ({ text: t }));
  const [caret, setCaret] = useState(0);
  const [sel, setSel] = useState(0);
  const fileRef = useRef<HTMLInputElement>(null);
  const taRef = useRef<HTMLTextAreaElement>(null);
  const others = room.members.filter((m) => m.kind !== "HUMAN" && m.status !== "ARCHIVED");
  // A worker's replies go to its parent, so it can't hold a private conversation with you.
  const reachable = others.filter((m) => m.post_scope !== "PARENT_ONLY");
  const q = mentionQuery(text, caret);
  const suggestions = useMemo(() => (q === null ? [] : others.filter((m) => m.display_name.toLowerCase().startsWith(q.toLowerCase())).slice(0, 6)), [q, others]);

  const reason = disabledReason ?? blocked(draft, reachable.map((m) => m.agent_id));

  // In a Story room, typing "go to the library" moves you there. A whisper is always speech.
  const story = room.kind === "STORY";
  const [places, setPlaces] = useState<[string, string][]>([]);
  const loadPlaces = async () => (await api.storyView(runId, room.id)).locations as [string, string][];
  useEffect(() => { if (story) loadPlaces().then(setPlaces).catch(() => setPlaces([])); }, [runId, room.id, story, tick]);
  const typed = story && !to && !disabledReason ? typedMove(text, places) : null;

  const deliver = async () => {
    const m = story && !to ? typedMove(text, await loadPlaces()) : null;
    if (m?.does !== "move") return api.postMessage(runId, room.id, text, to ? "DIRECT" : "ROOM_MEMBERS", to ? [to] : [], getDraft(key).atts.map((a) => a.id));
    const r = await api.humanAction(runId, room.id, "MOVE", { to: m.to });
    if (!r.accepted) throw `You didn't move: ${r.detail ?? r.reason_code}`;
    return r;
  };

  // Pages can't be shared in stories, and a recording takes no messages.
  const opens = web && !story && !disabledReason;
  const links = linksIn(text);
  const failed = troubles(draft);

  const send = async () => {
    if (reason) return;
    updateDraft(key, () => ({ sending: true }));
    if (opens) {
      const before = failed.length;
      await openLinks(key, runId, room.id);
      // Say so before it goes out. Sending again posts the message without that page.
      if (troubles({ ...getDraft(key), text }).length > before) return updateDraft(key, () => ({ sending: false }));
    }
    const sent = { ...getDraft(key), text };
    const ok = await run(deliver);
    // The recipient stays chosen for the next message in this room.
    updateDraft(key, (d) => (ok ? afterSending(d, sent) : { sending: false }));
  };

  const shout = async () => {
    if (reason) return;
    updateDraft(key, () => ({ sending: true }));
    const ok = await run(async () => {
      const r = await api.humanAction(runId, room.id, "SHOUT", {}, text);
      if (!r.accepted) throw `You can't shout now: ${r.detail ?? r.reason_code}`;
      return r;
    });
    updateDraft(key, (d) => (ok ? afterSending(d, draft) : { sending: false }));
  };

  const pick = (name: string) => {
    const before = text.slice(0, caret).replace(/@[\p{L}\p{N}_-]*$/u, `@${name} `);
    const next = before + text.slice(caret);
    setText(next);
    setCaret(before.length);
    setTimeout(() => taRef.current?.setSelectionRange(before.length, before.length), 0);
  };

  const noFiles = disabledReason ?? (room.kind === "STORY" ? "Pictures and files aren't supported in Story rooms yet" : null);
  const fail = (why: string) => run(() => Promise.reject(why));

  const addFiles = async (files: File[]) => {
    if (!files.length) return;
    if (noFiles) return fail(noFiles);
    const now = getDraft(key);
    if (now.atts.length + now.uploading + files.length > MAX_FILES) return fail(`A message can carry up to ${MAX_FILES} files.`);
    updateDraft(key, (d) => ({ uploading: d.uploading + files.length }));
    for (const f of files) {
      const r = f.size > 8 * 1024 * 1024 ? await fail(`${f.name} is too large (max 8 MB)`) : await run(async () => api.attachFile(runId, room.id, f.name, toB64(await f.arrayBuffer())));
      const text = !!r && r.width === 0;
      const size = r && (text ? `${Math.max(1, Math.round(r.size_bytes / 1024))} KB` : `${r.width}×${r.height}`);
      updateDraft(key, (d) => ({ uploading: d.uploading - 1, atts: r ? [...d.atts, { id: r.id, name: `${f.name} (${size})`, text }] : d.atts }));
    }
  };

  // Files can be dropped anywhere in the window. "over" fades by itself when the pointer leaves.
  const [over, setOver] = useState(false);
  const drop = useRef(addFiles);
  drop.current = addFiles;
  useEffect(() => {
    let t: number | undefined;
    const hasFiles = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files") && !document.querySelector("[role=dialog]");
    const onOver = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      setOver(true);
      window.clearTimeout(t);
      t = window.setTimeout(() => setOver(false), 250);
    };
    const onDrop = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      setOver(false);
      drop.current([...(e.dataTransfer?.files ?? [])]);
    };
    window.addEventListener("dragover", onOver);
    window.addEventListener("drop", onDrop);
    return () => {
      window.clearTimeout(t);
      window.removeEventListener("dragover", onOver);
      window.removeEventListener("drop", onDrop);
    };
  }, []);

  return (
    <div className="composer">
      {over && <div className="drop-hint" role="status">{noFiles ?? `Drop to add to your message in ${room.name}`}</div>}
      {suggestions.length > 0 && (
        <div className="mention-pop" role="listbox" aria-label="Mention suggestions">
          {suggestions.map((m, i) => (
            <button key={m.agent_id} role="option" aria-selected={i === sel} className={i === sel ? "sel" : ""} onMouseDown={(e) => { e.preventDefault(); pick(m.display_name); }}>
              <span>{m.icon}</span><span>{m.display_name}</span><span className="faint small">{m.role}</span>
            </button>
          ))}
        </div>
      )}
      {atts.length > 0 && (
        <div className="row small" style={{ marginBottom: 6 }}>
          {atts.map((a) => <span key={a.id} className="badge outline">{a.url ? "🌐" : a.text ? "📄" : "🖼"} {a.name} <button className="btn ghost sm" onClick={() => updateDraft(key, (d) => ({ atts: d.atts.filter((x) => x.id !== a.id), links: a.url ? { ...d.links, [a.url]: LEFT_OUT } : d.links }))} aria-label="Remove attachment">✕</button></span>)}
          <span className="faint">Agents that use a model get these (pictures only if the model can see). Scripted DEMO agents can’t open them.</span>
        </div>
      )}
      <div className="row" style={{ alignItems: "flex-end" }}>
        <button className="btn add" onClick={() => fileRef.current?.click()} disabled={!!noFiles} aria-label="Add files" title={noFiles ?? "Add text files (.md, .txt) or pictures. You can also drop them anywhere in the window."}>＋</button>
        <input ref={fileRef} type="file" multiple accept={ACCEPT} hidden onChange={(e) => { addFiles([...(e.target.files ?? [])]); e.target.value = ""; }} />
        <textarea
          ref={taRef}
          className="grow"
          rows={1}
          value={text}
          placeholder={disabledReason ?? (room.kind === "STORY" ? `Say something, or “go to …” to move. Only characters in your location hear you.` : `Message #${room.name} — @mention to address someone…`)}
          disabled={!!disabledReason}
          onChange={(e) => { setText(e.target.value); setCaret(e.target.selectionStart); setSel(0); }}
          onPaste={() => opens && setTimeout(() => unopened(getDraft(key)).length > 0 && openLinks(key, runId, room.id), 0)}
          onKeyUp={(e) => setCaret(e.currentTarget.selectionStart)}
          onClick={(e) => setCaret(e.currentTarget.selectionStart)}
          onKeyDown={(e) => {
            if (suggestions.length) {
              if (e.key === "ArrowDown") { e.preventDefault(); setSel((sel + 1) % suggestions.length); return; }
              if (e.key === "ArrowUp") { e.preventDefault(); setSel((sel - 1 + suggestions.length) % suggestions.length); return; }
              if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) { e.preventDefault(); pick(suggestions[sel].display_name); return; }
            }
            if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(); }
          }}
          aria-label="Message"
        />
        <select value={to} onChange={(e) => { const id = e.target.value; updateDraft(key, () => ({ to: id, toName: others.find((m) => m.agent_id === id)?.display_name ?? "" })); }} aria-label="Visibility" title="Visibility" disabled={!!disabledReason}>
          <option value="">{room.kind === "STORY" ? "📍 Nearby" : "👥 Everyone"}</option>
          {to && !reachable.some((m) => m.agent_id === to) && <option value={to}>⚠ {draft.toName || to} (not here)</option>}
          {reachable.map((m) => <option key={m.agent_id} value={m.agent_id}>🔒 Direct → {m.display_name}</option>)}
        </select>
        {thinking && (
          <button
            className={`btn ${thinking === "ON" ? "cyan" : ""}`}
            aria-pressed={thinking === "ON"}
            title="Whether the model thinks before it replies. On is slower and more careful. Off is much faster. Applies to replies that haven't started yet."
            onClick={() => run(async () => { await api.setThinking(thinking === "ON" ? "OFF" : "ON"); onThinking(); })}
          >
            🧠 Thinking {thinking === "ON" ? "on" : "off"}
          </button>
        )}
        {story && <button className="btn" onClick={shout} disabled={!!reason || !!to} title="Also understood one room away. Two rooms away they only hear that someone shouts.">📣 Shout</button>}
        <button className="btn primary" onClick={send} disabled={!!reason} title={reason ?? "Send (Enter). Shift+Enter for a new line."}>Send ➤</button>
      </div>
      {opens && draft.reading.map((l) => <div key={l} className="why" role="status">Opening {site(l)}…</div>)}
      {opens && failed.map(([l, why]) => <div key={l} className="why" role="status">⚠ {site(l)} wasn’t opened: {why.replace(/\.?$/, ".")} You can still send the message. The agents will be told that nobody has seen the page.</div>)}
      {!web && !story && !disabledReason && links.length > 0 && <div className="why row" role="status"><span>Agents can’t see what is behind a link.</span><button className="btn ghost sm" onClick={onWeb}>Web access…</button></div>}
      {typed && <div className="why" role="status">{typed.does === "move" ? `Enter moves you to ${typed.name}. To say it aloud instead, put it in quotes.` : `Enter says this aloud. To move, type only “go to ${typed.name}”.`}</div>}
      {(disabledReason || (to && !reachable.some((m) => m.agent_id === to))) && <div className="why">{reason}</div>}
    </div>
  );
}
