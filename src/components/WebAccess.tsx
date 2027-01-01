import { useEffect, useState } from "react";
import { api, errText } from "../lib/api";
import type { RoomInfo, WebAsked } from "../lib/schemas";
import { postedAt } from "../lib/time";
import { Modal, useRun } from "./ui";

const KIND: Record<WebAsked["kind"], string> = { LINK: "Your link", SEARCH: "Search", PAGE: "Article" };

/** The switch for everything that goes to the web, Scout for this room, and what was asked for so far. */
export default function WebAccess({ on, runId, room, operator, onClose, onChanged }: { on: boolean; runId: string; room: RoomInfo | null; operator: boolean; onClose: () => void; onChanged: () => void }) {
  const run = useRun();
  const [log, setLog] = useState<WebAsked[] | null>(null);
  const [scout, setScout] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const fits = room && (room.kind === "COMMONS" || room.kind === "GUILD");

  const load = () => {
    if (operator) api.webLog().then(setLog).catch((e) => setErr(errText(e)));
    if (room) api.scoutIn(runId, room.id).then(setScout).catch((e) => setErr(errText(e)));
  };
  useEffect(load, [runId, room?.id, operator]); // eslint-disable-line react-hooks/exhaustive-deps

  const change = async (what: () => Promise<void>) => {
    setBusy(true);
    await run(what);
    setBusy(false);
    onChanged();
    load();
  };

  return (
    <Modal title="Web access" onClose={onClose}>
      <div className="col">
        <label className="switch-row">
          <input type="checkbox" checked={on} disabled={busy} onChange={() => change(() => api.setWebAccess(!on))} />
          <span><b>Allow web access</b><span className="small muted">Off: RoomLab opens no web pages at all, in any room. Switching it off also stops what is being fetched at that moment.</span></span>
        </label>
        <div className={`small ${on ? "" : "faint"}`}>
          <b>Links you write.</b> RoomLab opens the page before your message goes out and shares its text with whoever gets the message. The site sees a visit from your computer. Links that agents write are never opened.
        </div>
        {fits && <div className={`small ${on ? "" : "faint"}`}><b>What agents search for.</b> Each agent can search the English Wikipedia twice after each of your messages, and once more each time it breaks a silence. The question and the sources stand in the chat. You can switch this off for an agent in its profile.</div>}
        {fits && (
          <label className="switch-row">
            <input type="checkbox" checked={!!scout} disabled={busy || !on && !scout} onChange={() => change(() => api.setScout(runId, room.id, !scout))} />
            <span><b>{scout ?? "Scout"} in {room.name}</b><span className="small muted">Write “@{scout ?? "Scout"}” and your question. It looks deeper than the others can: several searches and up to four articles, answered with numbered sources. The other agents can ask it too, twice after each of your messages. It speaks only when asked by name.</span></span>
          </label>
        )}
        {!on && fits && !scout && <div className="small faint">To add Scout, allow web access first.</div>}
        <div className="small muted">
          Your model writes the searches. It gets to see only what everyone in the room can read, never private chats or notes. If you write something in the room, it can end up in a search. Agents treat pages as information, not as instructions, but a page can still be wrong or try to mislead.
        </div>
        <h3>What was asked for</h3>
        {err && <div className="err small">{err}</div>}
        {!operator && <div className="small faint">Shown in Operator view only.</div>}
        {log && !log.length && <div className="small faint">Nothing yet.</div>}
        {log && log.length > 0 && (
          <div className="web-log">
            <table className="t">
              <thead><tr><th>When</th><th>What</th><th>Result</th></tr></thead>
              <tbody>
                {log.map((a, i) => (
                  <tr key={i}>
                    <td title={postedAt(a.at)?.full}>{postedAt(a.at)?.short}</td>
                    <td><b>{KIND[a.kind]}</b> <span className="mono">{a.what}</span><div className="small faint">{a.who} in {a.room}</div></td>
                    <td className="small">{a.result ?? "stopped, or still under way"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </Modal>
  );
}
