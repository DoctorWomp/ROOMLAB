import { useEffect, useRef, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import type { AgentSummary, DeletedRoom, DraftUpdate, RoomInfo, RoomKind, SpawnRow } from "../lib/schemas";
import DeletedRooms from "./DeletedRooms";
import { CognitionBadge, confirmAction, roomIcon, StatusDot, useRun } from "./ui";

export default function RoomNavigator(p: {
  runId: string; rooms: RoomInfo[]; roomId: string | null; agents: AgentSummary[]; spawns: SpawnRow[]; drafts: Record<string, DraftUpdate>; deleted: DeletedRoom[]; readOnly: boolean;
  onRoom: (id: string) => void; onInspect: (id: string) => void; onNewAgent: () => void;
}) {
  const run = useRun();
  const [adding, setAdding] = useState(false);
  const [kind, setKind] = useState<RoomKind | "OPEN" | "THIRD_BELL">("OPEN");
  const [name, setName] = useState("");
  const [menu, setMenu] = useState<{ room: RoomInfo; x: number; y: number } | null>(null);
  const [bin, setBin] = useState(false);
  const room = p.rooms.find((r) => r.id === p.roomId);
  const drafting = new Set(Object.values(p.drafts).map((d) => d.agent_id));
  const agentById = new Map(p.agents.map((a) => [a.id, a]));
  const top = room?.members.filter((m) => !m.parent_agent_id) ?? [];
  const children = (pid: string) => room?.members.filter((m) => m.parent_agent_id === pid) ?? [];

  const create = async () => {
    const id = await run(() => (kind === "OPEN" ? api.createOpenChat(p.runId, name.trim() || "open-chat") : kind === "THIRD_BELL" ? api.createStory(p.runId, "third_bell", name.trim() || "the-third-bell") : api.createRoom(p.runId, kind, name.trim() || kind.toLowerCase())), "Room created");
    if (id) {
      setAdding(false);
      setName("");
      p.onRoom(id);
    }
  };

  const remove = async (r: RoomInfo) => {
    setMenu(null);
    if (await confirmAction(`Delete ${r.name}? Replies being written there are stopped.\n\nYou can bring it back from “Deleted rooms” under the list of rooms.`, "Delete room")) await run(() => api.deleteRoom(p.runId, r.id), `${r.name} is now in Deleted rooms`);
  };

  return (
    <>
      <div className="nav-section">
        <div className="nav-title"><span>Rooms</span><button className="btn ghost sm" onClick={() => setAdding(!adding)} aria-label="New room">＋</button></div>
        {adding && (
          <div className="card col" style={{ marginBottom: 8 }}>
            <select value={kind} onChange={(e) => setKind(e.target.value as RoomKind | "OPEN" | "THIRD_BELL")} aria-label="Room type">
              <option value="OPEN">💬 Open chat (Agent-X, Agent-Y, Agent-Z)</option>
              <option value="COMMONS">💬 Commons (Lumen, Moth, Sable)</option><option value="GUILD">🧩 Guild</option><option value="THIRD_BELL">📜 Story: The Third Bell (you keep the gate)</option><option value="STORY">📜 Story: The Forgotten Keep (scripted)</option><option value="CRUCIBLE">🧪 Crucible</option>
            </select>
            <input placeholder="Room name" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && create()} />
            <button className="btn primary sm" onClick={create}>Create from template</button>
          </div>
        )}
        {p.rooms.map((r) => (
          <div key={r.id} className="nav-room" onContextMenu={(e) => { if (p.readOnly) return; e.preventDefault(); setMenu({ room: r, x: e.clientX, y: e.clientY }); }}>
          <button className={`nav-item ${r.id === p.roomId ? "sel" : ""}`} onClick={() => p.onRoom(r.id)} aria-current={r.id === p.roomId}>
            <span className="icon">{roomIcon(r.kind)}</span>
            <span className="grow" style={{ overflow: "hidden", textOverflow: "ellipsis" }}>{r.name}</span>
            <span className="meta">{r.members.length}</span>
          </button>
          {!p.readOnly && <button className="btn ghost sm more" aria-label={`Options for ${r.name}`} aria-haspopup="menu" title="Options" onClick={(e) => { const b = e.currentTarget.getBoundingClientRect(); setMenu({ room: r, x: b.left, y: b.bottom }); }}>⋯</button>}
          </div>
        ))}
        {p.deleted.length > 0 && <button className="btn ghost sm" onClick={() => setBin(true)}>🗑 Deleted rooms ({p.deleted.length})</button>}
      </div>
      {room && (
        <div className="nav-section">
          <div className="nav-title"><span>Members</span><button className="btn ghost sm" onClick={p.onNewAgent} aria-label="Create agent">＋ agent</button></div>
          {top.map((m) => {
            const a = agentById.get(m.agent_id);
            return (
              <div key={m.agent_id}>
                <button className="nav-item member" onClick={() => p.onInspect(m.agent_id)} title={`${m.role} · ${m.cognition}`}>
                  <StatusDot status={m.status} />
                  <span className="icon">{m.icon}</span>
                  <span className="grow" style={{ overflow: "hidden", textOverflow: "ellipsis" }}>{m.display_name}</span>
                  {drafting.has(m.agent_id) ? <span className="badge cyan pulse">drafting</span> : a && a.running_jobs > 0 ? <span className="badge cyan">active</span> : a && a.queued_jobs > 0 ? <span className="badge">queued</span> : null}
                  {m.kind === "HUMAN" ? <span className="badge outline">you</span> : m.kind === "NARRATOR" ? <span className="badge violet">narr.</span> : <CognitionBadge c={m.cognition} route={m.model_route} model={a?.model_id} />}
                </button>
                {children(m.agent_id).length > 0 && <div className="faint small" style={{ paddingLeft: 26 }}>▾ sub-agents</div>}
                {children(m.agent_id).map((c) => (
                  <button key={c.agent_id} className="nav-item member child" onClick={() => p.onInspect(c.agent_id)}>
                    <StatusDot status={c.status} /><span className="icon">{c.icon}</span><span className="grow">{c.display_name}</span>
                    <span className="badge outline">{c.status === "ARCHIVED" ? "archived" : "child"}</span>
                  </button>
                ))}
              </div>
            );
          })}
        </div>
      )}
      {p.spawns.some((s) => s.state === "AWAIT_APPROVAL") && (
        <div className="nav-section">
          <div className="nav-title"><span>Spawn approvals</span></div>
          {p.spawns.filter((s) => s.state === "AWAIT_APPROVAL").map((s) => (
            <div key={s.request_id} className="card small">
              <div><b>{s.parent_name}</b> requests <b>{s.display_name}</b></div>
              <div className="muted">{s.objective}</div>
              <div className="row" style={{ marginTop: 6 }}>
                <button className="btn primary sm" onClick={() => run(() => api.decideSpawn(p.runId, s.request_id, true), "Approved")}>Approve</button>
                <button className="btn danger sm" onClick={() => run(() => api.decideSpawn(p.runId, s.request_id, false), "Denied")}>Deny</button>
              </div>
            </div>
          ))}
        </div>
      )}
      {menu && <Menu x={menu.x} y={menu.y} onClose={() => setMenu(null)}><button role="menuitem" className="btn ghost sm danger" autoFocus onClick={() => remove(menu.room)}>🗑 Delete room…</button></Menu>}
      {bin && <DeletedRooms runId={p.runId} rooms={p.deleted} onRestored={(id) => { setBin(false); p.onRoom(id); }} onClose={() => setBin(false)} />}
    </>
  );
}

function Menu({ x, y, onClose, children }: { x: number; y: number; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const away = (e: Event) => !ref.current?.contains(e.target as Node) && close.current();
    const key = (e: KeyboardEvent) => (e.key === "Escape" || e.key === "Tab") && close.current();
    const gone = () => close.current();
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("keydown", key);
    window.addEventListener("blur", gone);
    return () => {
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("keydown", key);
      window.removeEventListener("blur", gone);
    };
  }, []);
  return <div className="menu" role="menu" ref={ref} style={{ left: x, top: Math.min(y, window.innerHeight - 60) }}>{children}</div>;
}
