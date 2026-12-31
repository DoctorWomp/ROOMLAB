import { useEffect, useState } from "react";
import { api, errText } from "../lib/api";
import { copiedOf, pictureOf, shownOf } from "../lib/receipt";
import type { MessageView, ReplyReceipt as Shown } from "../lib/schemas";
import { Modal } from "./ui";

const secs = (ms?: number | null) => (ms == null ? "" : `${(ms / 1000).toFixed(1)} s`);

/** What the agent really had in front of it when it wrote this message. */
export default function ReplyReceipt({ runId, message, onClose }: { runId: string; message: MessageView; onClose: () => void }) {
  const [r, setR] = useState<Shown | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [all, setAll] = useState(false);
  useEffect(() => {
    api.replyReceipt(runId, message.message_id).then(setR).catch((e) => setErr(errText(e)));
  }, [runId, message.message_id]);

  const x = r?.receipt;
  const by = (id: string) => r?.seen.find((s) => s.message_id === id);
  const oldest = r?.seen[0];
  return (
    <Modal title={`What ${message.author_name} saw for #${message.seq}`} onClose={onClose}>
      {err && <div className="err">{err}</div>}
      {!r && !err && <div className="faint">Loading…</div>}
      {r && !x && <div>Not recorded. This reply was made by an older version of RoomLab, which didn’t keep this.</div>}
      {r && x && (
        <div className="col receipt">
          {x.saw.blind && <div className="banner info">Answered blind: what the other agents said to the same message was withheld.</div>}
          {x.copied && <div className={`banner ${x.copied.outcome === "REWRITTEN" ? "info" : "err"}`}>{copiedOf(x.copied, by(x.copied.message_id) ? `${by(x.copied.message_id)!.author} (#${by(x.copied.message_id)!.seq})` : x.copied.author_id)}</div>}
          <table className="t">
            <tbody>
              <tr><th>Model</th><td>{r.model ?? "not reported"}{r.requested_model && r.requested_model !== r.model ? ` (asked for ${r.requested_model})` : ""}</td></tr>
              <tr><th>Written for</th><td>{x.audience.startsWith("PRIVATE") ? "one person, in private" : "everyone in the room"}</td></tr>
              <tr>
                <th>Messages in view</th>
                <td>
                  {r.seen.length}
                  {oldest && `, back to #${oldest.seq}`}
                  {r.earlier > 0 && <span className="amber-text"> · {r.earlier} earlier message{r.earlier === 1 ? " was" : "s were"} out of view</span>}
                </td>
              </tr>
              {r.recalled.length > 0 && <tr><th>Looked up</th><td>{r.recalled.map((s) => <div key={s.message_id}><span className="faint">#{s.seq}</span> <b>{s.author}</b> {s.start}</div>)}</td></tr>}
              {x.saw.remembered.length > 0 && <tr><th>Its notes</th><td>{x.saw.remembered.map((n, i) => <div key={i}>{n.replace(/^- /, "")}</div>)}</td></tr>}
              {x.saw.reminded && <tr><th>Reminded</th><td>of a question or promise it had left open</td></tr>}
              {x.saw.doubts.map((d, i) => <tr key={i}><th>Fact check</th><td>{d.question} The message says “{d.said}”. Asked without seeing it, the model said “{d.known}”.</td></tr>)}
              {x.looked_up.length > 0 && <tr><th>On the web</th><td>{x.looked_up.map((l, i) => <div key={i}>{l.kind === "SEARCH" ? "🔎 searched for" : l.kind === "LEFT_OUT" ? "✂ left out" : "📄 opened"} <b>{l.what}</b>: <span className="muted">{l.result}</span></div>)}</td></tr>}
              <tr><th>Files</th><td>{x.saw.files.length ? x.saw.files.map((f) => <div key={f.id}>📄 {f.name}: <span className={f.shown < f.total ? "amber-text" : ""}>{shownOf(f)}</span></div>) : "none in view"}</td></tr>
              <tr><th>Pictures</th><td>{x.pictures.length ? x.pictures.map((p) => <div key={p.id}>🖼 {p.name}: <span className={p.status === "SENT" ? "" : "amber-text"}>{pictureOf(p)}</span></div>) : "none in view"}</td></tr>
              {x.saw.notes.length > 0 && <tr><th>Knowledge</th><td>{x.saw.notes.map((n) => <div key={n.id}>{n.title} (version {n.version}, a short excerpt)</div>)}</td></tr>}
              <tr>
                <th>Requests</th>
                <td>
                  {x.sent.length === 1 ? "one" : x.sent.length}{r.ms != null && `, ${secs(r.ms)} in all`}{r.prompt_tokens != null && ` · ${r.prompt_tokens.toLocaleString("en-US")} tokens read`}
                  {x.sent.length > 1 && <ol>{x.sent.map((s, i) => <li key={i}>{s.why}: <span className="muted">{s.result ?? "stopped"}</span></li>)}</ol>}
                </td>
              </tr>
              <tr><th>Its confidence</th><td>{message.confidence ? `${message.confidence} — the model’s own word, not a measurement` : "it gave none"}</td></tr>
              <tr><th>For comparing</th><td className="mono small">{x.template} · rules {x.rule_revision} · request {x.sent[x.sent.length - 1]?.fingerprint ?? "–"}</td></tr>
            </tbody>
          </table>
          {r.seen.length > 0 && (
            <div>
              <button className="btn sm" aria-expanded={all} onClick={() => setAll(!all)}>{all ? "Hide the messages" : `Show the ${r.seen.length} messages it had in view`}</button>
              {all && <ol className="seen">{r.seen.map((s) => <li key={s.message_id}><span className="faint">#{s.seq}</span> <b>{s.author}</b> {s.start}</li>)}</ol>}
            </div>
          )}
          <div className="small faint">This shows what was sent to the model. It can’t show what the model paid attention to.</div>
        </div>
      )}
    </Modal>
  );
}
