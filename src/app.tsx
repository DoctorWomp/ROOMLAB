import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, errText, onChanged, onDraft, onRunnerError } from "./lib/api";
import type { AgentSummary, Boot, DeletedRoom, DraftUpdate, RoomInfo, RoomSettings, RuntimeStatus as RS, SpawnRow } from "./lib/schemas";
import { ConfirmHost, confirmAction, NotifyCtx, roomIcon } from "./components/ui";
import FirstRun from "./components/FirstRun";
import RoomNavigator from "./components/RoomNavigator";
import AnswerSettings from "./components/AnswerSettings";
import ChatTimeline from "./components/ChatTimeline";
import MessageComposer from "./components/MessageComposer";
import Inspector from "./components/Inspector";
import OrgChart from "./components/OrgChart";
import StoryPanel from "./components/StoryPanel";
import CruciblePanel from "./components/CruciblePanel";
import Observatory from "./components/Observatory";
import RuntimeStatus from "./components/RuntimeStatus";
import SimpleAdvancedSettings from "./components/SimpleAdvancedSettings";
import RunsModal from "./components/RunsModal";
import Diagnostics from "./components/Diagnostics";
import About from "./components/About";
import WebAccess from "./components/WebAccess";
import AgentFoundry from "./components/AgentFoundry";
import EditYou from "./components/EditYou";
import RoomNotice from "./components/RoomNotice";

type View = "room" | "observatory";
type Dialog = null | "answers" | "web" | "runs" | "settings" | "diagnostics" | "about" | "you" | { foundry: string | null };

export default function App() {
  const [boot, setBoot] = useState<Boot | null>(null);
  const [bootErr, setBootErr] = useState<string | null>(null);
  const [runId, setRunId] = useState<string | null>(null);
  const [rooms, setRooms] = useState<RoomInfo[]>([]);
  const [roomId, setRoomId] = useState<string | null>(null);
  const [agents, setAgents] = useState<AgentSummary[]>([]);
  const [status, setStatus] = useState<RS | null>(null);
  const [spawns, setSpawns] = useState<SpawnRow[]>([]);
  const [deleted, setDeleted] = useState<DeletedRoom[]>([]);
  const [view, setView] = useState<View>("room");
  const [dialog, setDialog] = useState<Dialog>(null);
  const [inspect, inspectAgent] = useState<string | null>(null);
  const [openTab, setOpenTab] = useState<"memory" | undefined>();
  const setInspect = useCallback((id: string | null, tab?: "memory") => { setOpenTab(tab); inspectAgent(id); }, []);
  const [drafts, setDrafts] = useState<Record<string, DraftUpdate>>({});
  const [tick, setTick] = useState(0);
  const [toast, setToast] = useState<{ msg: string; err: boolean } | null>(null);
  const [roomTab, setRoomTab] = useState<"chat" | "panel">("chat");
  const toastTimer = useRef<number>();

  const notify = useCallback((msg: string, err = false) => {
    setToast({ msg, err });
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), err ? 7000 : 3200);
  }, []);

  const loadBoot = useCallback(async () => {
    try {
      const b = await api.bootstrap();
      setBoot(b);
      setRunId(b.settings.active_run_id ?? null);
    } catch (e) {
      setBootErr(errText(e));
    }
  }, []);
  useEffect(() => { loadBoot(); }, [loadBoot]);

  // Live updates from the backend runner.
  useEffect(() => {
    let t: number | undefined;
    const un1 = onChanged(() => {
      window.clearTimeout(t);
      t = window.setTimeout(() => setTick((x) => x + 1), 90);
    });
    const un2 = onDraft((d) =>
      setDrafts((m) => {
        const n = { ...m };
        if (d.done) delete n[d.job_id];
        else n[d.job_id] = d;
        return n;
      }),
    );
    const un3 = onRunnerError((m) => notify(`Runner: ${m}`, true));
    const poll = window.setInterval(() => setTick((x) => x + 1), 4000);
    return () => {
      un1.then((f) => f());
      un2.then((f) => f());
      un3.then((f) => f());
      window.clearInterval(poll);
    };
  }, [notify]);

  const reload = useCallback(async () => {
    if (!runId) return;
    try {
      const [r, a, s, sp, del] = await Promise.all([api.listRooms(runId), api.listAgents(runId), api.runtimeStatus(runId), api.listSpawns(runId), api.listDeletedRooms(runId)]);
      setRooms(r);
      setAgents(a);
      setStatus(s);
      setSpawns(sp);
      setDeleted(del);
      setRoomId((cur) => (cur && r.some((x) => x.id === cur) ? cur : r[0]?.id ?? null));
    } catch (e) {
      notify(errText(e), true);
    }
  }, [runId, notify]);
  useEffect(() => { reload(); }, [reload, tick]);

  const switchRun = useCallback(async (id: string) => {
    await api.setActiveRun(id);
    setRunId(id);
    setRoomId(null);
    setInspect(null);
    setDrafts({});
    setTick((x) => x + 1);
  }, []);

  const room = useMemo(() => rooms.find((r) => r.id === roomId) ?? null, [rooms, roomId]);
  // Make the window wide enough for the bars: when they first have their real contents, and again when
  // something long in them changes, such as the model's name. Not after the user picked their own size.
  const fitted = useRef<number | null>(null);
  const barText = status && boot?.settings.first_run_complete ? [status.status.run_name, status.provider_kind, status.model_id, room?.name].join("|") : null;
  useEffect(() => {
    const bars = [...document.querySelectorAll<HTMLElement>(".topbar, .statusbar")];
    if (!barText || !bars.length || (fitted.current !== null && Math.abs(fitted.current - window.innerWidth) > 2)) return;
    const need = Math.max(...bars.map((el) => {
      const old = el.style.cssText;
      el.style.cssText = "width: max-content; flex-wrap: nowrap";
      const w = el.offsetWidth;
      el.style.cssText = old;
      return w;
    }));
    fitted.current = window.innerWidth;
    if (need + 40 <= window.innerWidth) return;
    // A little spare room, because the counters in the status bar grow.
    const note = () => { fitted.current = window.innerWidth; };
    window.addEventListener("resize", note);
    api.fitWindow((need + 40) / window.innerWidth).catch(() => {}).then(() => window.setTimeout(() => window.removeEventListener("resize", note), 500));
  }, [barText]);

  // A story is played from its World panel.
  useEffect(() => { if (room?.kind === "STORY") setRoomTab("panel"); }, [room?.id, room?.kind]);

  const viewRole = status?.view_role ?? boot?.view_role ?? "OPERATOR";
  const you = agents.find((a) => a.kind === "HUMAN") ?? null;
  const isPlayback = status?.status.mode === "PLAYBACK";
  const reduced = boot?.settings.reduced_motion === "REDUCE";

  if (bootErr) return <div className="empty"><div><h2>RoomLab could not start</h2><p className="err">{bootErr}</p></div></div>;
  if (!boot) return <div className="empty">Starting RoomLab…</div>;
  if (!boot.settings.first_run_complete || !runId) {
    return (
      <NotifyCtx.Provider value={notify}>
        <FirstRun boot={boot} onDone={loadBoot} />
        {toast && <div className={`toast ${toast.err ? "err" : ""}`} role="status">{toast.msg}</div>}
      </NotifyCtx.Provider>
    );
  }

  const control = async (a: "pause" | "resume" | "step") => {
    try { await api.runControl(runId, a); } catch (e) { notify(errText(e), true); }
  };
  const exportLog = async () => {
    if (!room) return;
    try {
      const file = await api.exportRoomLog(runId, room.id);
      notify(`Log saved: ${file.split(/[\\/]/).pop()}. It contains private messages.`);
      await api.openFolder("exports");
    } catch (e) { notify(errText(e), true); }
  };
  const toggleRole = async () => {
    const to = viewRole === "OPERATOR" ? "PARTICIPANT" : "OPERATOR";
    try {
      await api.setViewRole(to, false);
    } catch (e) {
      const m = errText(e);
      if (m.includes("Acknowledge") && (await confirmAction(`${m}\n\nOpen operator truth anyway and mark this trial contaminated?`, "Open and mark contaminated"))) {
        await api.setViewRole(to, true).catch((x) => notify(errText(x), true));
      } else notify(m, true);
    }
    setTick((x) => x + 1);
  };
  const pending = spawns.filter((s) => s.state === "AWAIT_APPROVAL").length;
  const provider = boot.settings.provider;

  return (
    <NotifyCtx.Provider value={notify}>
      <div className={`shell ${inspect ? "" : "no-insp"} ${reduced ? "reduced-motion" : ""}`}>
        <header className="topbar">
          <div className="brand"><span className="brand-mark" aria-hidden /> RoomLab</div>
          <button className="btn" onClick={() => setDialog("runs")} title="Runs, scenarios, import">
            🗂 {status?.status.run_name ?? "Run"} ▾
          </button>
          {room && <span className="badge outline">{roomIcon(room.kind)} {room.name}</span>}
          <span className="sep" />
          <RuntimeBadge status={status} providerKind={provider.provider_kind} />
          <span className="sep" />
          {status?.status.paused ? (
            <button className="btn primary" onClick={() => control("resume")} disabled={isPlayback} aria-label="Run simulation">▶ Run</button>
          ) : (
            <button className="btn" onClick={() => control("pause")} disabled={isPlayback} aria-label="Pause simulation">❚❚ Pause</button>
          )}
          <button className="btn" onClick={() => control("step")} disabled={isPlayback} title="Process exactly one queued turn, then stay paused">▷ Step</button>
          <button className="btn ghost" onClick={() => api.cancelInflight().then(() => notify("Cancelling the replies being written now"))} title="Cancel every reply being written now (nothing is posted). Queued turns still run.">⨯ Cancel gen</button>
          <button className="btn" onClick={async () => { const n = window.prompt("Name for the fork:", "Fork"); if (n !== null) { try { const f = await api.forkRun(runId, n); await switchRun(f); notify("Forked: new run id " + f); } catch (e) { notify(errText(e), true); } } }}>⤴ Fork</button>
          <span className="sep" />
          <button className={`btn ${view === "observatory" ? "active" : ""}`} onClick={() => setView(view === "observatory" ? "room" : "observatory")}>🔭 Observatory</button>
          <button className={`btn ${viewRole === "OPERATOR" ? "cyan" : ""}`} onClick={toggleRole} title="Backend-enforced view: Operator sees truth; Participant sees only what 'You' observed">
            {viewRole === "OPERATOR" ? "👁 Operator view" : "🧑 Participant view"}
          </button>
          <span style={{ flex: 1 }} />
          <button className="btn ghost" onClick={() => setDialog("settings")} aria-label="Settings">⚙ Settings</button>
          <button className="btn ghost" onClick={() => setDialog("diagnostics")}>🩺 Diagnostics</button>
          <button className="btn ghost" onClick={() => setDialog("about")}>ⓘ About</button>
        </header>

        <nav className="nav" aria-label="Rooms and members">
          <RoomNavigator runId={runId} rooms={rooms} roomId={roomId} agents={agents} spawns={spawns} onRoom={(id) => { setRoomId(id); setView("room"); setRoomTab("chat"); }} onInspect={setInspect} onNewAgent={() => setDialog({ foundry: null })} drafts={drafts} deleted={deleted} readOnly={isPlayback} />
        </nav>

        <main className="main">
          {status?.status.contaminated && <div className="banner err">⚠ This controlled trial is CONTAMINATED (an intervention or operator-truth view occurred). See Observatory → Interventions.</div>}
          {isPlayback && <div className="banner playback">PLAYBACK run — recorded events only. No model calls, no new actions.</div>}
          {boot.notice && <div className="banner info">{boot.notice}</div>}
          {view === "observatory" ? (
            <Observatory runId={runId} rooms={rooms} roomId={roomId} agents={agents} provider={provider} viewRole={viewRole} tick={tick} />
          ) : room ? (
            <>
              <div className="room-head">
                <span style={{ fontSize: 18 }}>{roomIcon(room.kind)}</span>
                <span className="title">{room.name}</span>
                <span className="badge">{room.kind}</span>
                {room.kind !== "COMMONS" && (
                  <div className="tabs" role="tablist">
                    <button role="tab" aria-selected={roomTab === "chat"} className={`tab ${roomTab === "chat" ? "sel" : ""}`} onClick={() => setRoomTab("chat")}>Chat</button>
                    <button role="tab" aria-selected={roomTab === "panel"} className={`tab ${roomTab === "panel" ? "sel" : ""}`} onClick={() => setRoomTab("panel")}>
                      {room.kind === "GUILD" ? `Org & tasks${pending ? ` (${pending})` : ""}` : room.kind === "STORY" ? "World" : "Cases"}
                    </button>
                  </div>
                )}
                <span style={{ flex: 1 }} />
                {room.kind === "COMMONS" && !isPlayback && viewRole === "OPERATOR" && (
                  <button
                    className={`btn sm ${room.settings.open_chat ? "cyan" : ""}`}
                    aria-pressed={room.settings.open_chat}
                    title="On: agents also answer each other, one at a time, and may bring something up when it goes quiet. Off: they only answer you."
                    onClick={async () => { try { await api.updateRoomSettings(runId, room.id, { open_chat: !room.settings.open_chat }); } catch (e) { notify(errText(e), true); } }}
                  >
                    💬 Open conversation {room.settings.open_chat ? "on" : "off"}
                  </button>
                )}
                {room.kind === "COMMONS" && !isPlayback && viewRole === "OPERATOR" && room.settings.open_chat && (
                  <select
                    className="btn sm"
                    aria-label="How long they keep talking"
                    title="How long they go on without you. Short: about 12 messages. Long: about 50. Until I pause: they don't stop by themselves, and your graphics card stays busy until you press Pause."
                    value={room.settings.talk_length}
                    onChange={async (e) => { try { await api.updateRoomSettings(runId, room.id, { talk_length: e.target.value as RoomSettings["talk_length"] }); } catch (x) { notify(errText(x), true); } }}
                  >
                    <option value="SHORT">Short talk</option>
                    <option value="LONG">Long talk</option>
                    <option value="UNTIL_PAUSED">Until I pause</option>
                  </select>
                )}
                {room.kind === "COMMONS" && !isPlayback && viewRole === "OPERATOR" && (
                  <button className={`btn sm ${room.settings.blind_first ? "cyan" : ""}`} title="Blind first answers, the speaking order, and copied passages" onClick={() => setDialog("answers")}>
                    🎭 {room.settings.blind_first ? "Blind first answers on" : "How they answer"}
                  </button>
                )}
                {(room.kind === "COMMONS" || room.kind === "GUILD") && !isPlayback && (
                  <button className={`btn sm ${boot.web_access ? "cyan" : ""}`} title="Let RoomLab open links you write, and look things up with Scout" onClick={() => setDialog("web")}>🌐 Web {boot.web_access ? "on" : "off"}</button>
                )}
                {viewRole === "OPERATOR" && !isPlayback && (status?.status.notes_waiting.length ?? 0) > 0 && (
                  <button className="btn sm cyan" title="Notes your agents want to keep" onClick={() => setInspect(status!.status.notes_waiting[0].agent_id, "memory")}>🧠 {status!.status.notes_waiting.reduce((n, w) => n + w.notes, 0)} to approve</button>
                )}
                {viewRole === "OPERATOR" && (
                  <button className="btn sm ghost" title="Save this room as a debug log: the chat, and for each reply why that agent spoke, how long it took, what the model used and what went wrong. Contains private messages." onClick={exportLog}>🧾 Export log</button>
                )}
                {room.settings.private_info_policy === "TRUSTED_DISCRETION" && <span className="badge red" title="Agents can see private messages while speaking publicly in this room">DMs MAY LEAK · experiment</span>}
                {viewRole === "OPERATOR" ? <span className="badge amber" title="You see private messages and operator-only notices">OPERATOR TRUTH</span> : <span className="badge cyan">Participant: only what “You” observed</span>}
              </div>
              {!isPlayback && <RoomNotice runId={runId} room={room} provider={provider} status={status} operator={viewRole === "OPERATOR"} onSettings={() => setDialog("settings")} />}
              <div className="split">
                <div className="left">
                  <ChatTimeline runId={runId} room={room} tick={tick} drafts={Object.values(drafts).filter((d) => d.room_id === room.id)} operator={viewRole === "OPERATOR"} onInspect={setInspect} />
                  <MessageComposer key={room.id} runId={runId} room={room} tick={tick} disabledReason={isPlayback ? "Playback runs are read-only" : room.settings.read_only ? "Room is read-only" : null} thinking={provider.provider_kind === "DEMO" ? null : provider.thinking ?? "ON"} onThinking={loadBoot} web={boot.web_access} onWeb={() => setDialog("web")} />
                </div>
                {room.kind !== "COMMONS" && roomTab === "panel" && (
                  <div className="right">
                    {room.kind === "GUILD" && <OrgChart runId={runId} room={room} spawns={spawns} tick={tick} />}
                    {room.kind === "STORY" && <StoryPanel key={`${viewRole}${room.id}`} runId={runId} room={room} tick={tick} viewRole={viewRole} playback={isPlayback} onRoom={(id) => { setRoomId(id); setTick((x) => x + 1); }} onRole={toggleRole} />}
                    {room.kind === "CRUCIBLE" && <CruciblePanel runId={runId} room={room} tick={tick} viewRole={viewRole} />}
                  </div>
                )}
              </div>
            </>
          ) : (
            <div className="empty">No rooms yet — create one from the left panel.</div>
          )}
        </main>

        <aside className="insp" aria-label="Inspector">
          {inspect && <Inspector key={`${inspect}${openTab}${viewRole}`} openTab={openTab} runId={runId} agentId={inspect} rooms={rooms} roomId={roomId} viewRole={viewRole} fixed={isPlayback || status?.status.session_type === "CONTROLLED_TRIAL"} tick={tick} onClose={() => setInspect(null)} onEdit={(id) => setDialog(id === you?.id ? "you" : { foundry: id })} />}
        </aside>

        <RuntimeStatus status={status} pendingSpawns={pending} drafts={Object.keys(drafts).length} />
      </div>

      {dialog === "answers" && room && <AnswerSettings runId={runId} room={room} onClose={() => setDialog(null)} />}
      {dialog === "web" && <WebAccess on={boot.web_access} runId={runId} room={room ?? null} operator={viewRole === "OPERATOR"} onClose={() => setDialog(null)} onChanged={() => { loadBoot(); setTick((x) => x + 1); }} />}
      {dialog === "runs" && <RunsModal current={runId} onClose={() => setDialog(null)} onSwitch={async (id) => { await switchRun(id); setDialog(null); }} />}
      {dialog === "settings" && <SimpleAdvancedSettings onAbout={() => setDialog("about")} onWeb={() => setDialog("web")} boot={boot} runId={runId} room={room} you={you} onClose={() => setDialog(null)} onSaved={() => { loadBoot(); setTick((x) => x + 1); }} />}
      {dialog === "diagnostics" && <Diagnostics onClose={() => setDialog(null)} />}
      {dialog === "about" && <About boot={boot} onClose={() => setDialog(null)} />}
      {dialog && typeof dialog === "object" && "foundry" in dialog && (
        <AgentFoundry runId={runId} rooms={rooms} roomId={roomId} agents={agents} agentId={dialog.foundry} provider={provider} onClose={() => setDialog(null)} onSaved={() => { setDialog(null); setTick((x) => x + 1); }} />
      )}
      {dialog === "you" && you && <EditYou you={you} onClose={() => setDialog(null)} onSaved={() => { setDialog(null); setTick((x) => x + 1); }} />}
      {/* Last, so a question lies on top of the dialog that asks it. */}
      <ConfirmHost />
      {toast && <div className={`toast ${toast.err ? "err" : ""}`} role="status" aria-live="polite">{toast.msg}</div>}
    </NotifyCtx.Provider>
  );
}

function RuntimeBadge({ status, providerKind }: { status: RS | null; providerKind: string }) {
  if (!status) return null;
  if (providerKind === "DEMO") return <span className="badge amber" title="No inference provider. Scripted Demo agents only.">◉ DEMO MODE</span>;
  const reach = status.provider_reachable;
  return (
    <span className={`badge ${reach === false ? "red" : "green"}`} title={`${status.endpoint} — ${status.endpoint_loopback ? "local (loopback)" : "REMOTE endpoint"}`}>
      ◉ {status.endpoint_loopback ? "LOCAL" : "REMOTE"} · {status.model_id ?? "no model selected"}
    </span>
  );
}
