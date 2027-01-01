import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errText } from "../lib/api";
import type { AgentSummary, Boot, ProviderConfig, ProviderHealth, RoomInfo, RoomSettings } from "../lib/schemas";
import IconPicker from "./IconPicker";
import { Modal, useNotify, useRun } from "./ui";

// Simple vs Advanced is progressive disclosure only; it never changes privileges (§3.2).
/** Far more context than RoomLab ever fills. It is reserved on the graphics card all the same. */
const BIG_CONTEXT = 65_536;

const same = (a: object, b: object) => {
  const [x, y] = [a, b] as Record<string, unknown>[];
  return [...new Set([...Object.keys(x), ...Object.keys(y)])].every((k) => (x[k] ?? null) === (y[k] ?? null));
};

export default function SimpleAdvancedSettings({ boot, runId, room, you, onClose, onSaved, onAbout, onWeb }: { boot: Boot; runId: string; room: RoomInfo | null; you: AgentSummary | null; onClose: () => void; onSaved: () => void; onAbout: () => void; onWeb: () => void }) {
  const notify = useNotify();
  const run = useRun();
  const s = boot.settings;
  const [mode, setMode] = useState(s.settings_mode);
  const [spawnMode, setSpawnMode] = useState(s.spawn_mode);
  const [maxChildren, setMaxChildren] = useState(s.max_children);
  const [soma, setSoma] = useState(s.soma_default);
  const [delay, setDelay] = useState(s.demo_turn_delay_ms);
  const [motion, setMotion] = useState(s.reduced_motion);
  const [pauseCancels, setPauseCancels] = useState(s.pause_cancels_inflight);
  const [prov, setProv] = useState<ProviderConfig>(s.provider);
  const [key, setKey] = useState("");
  const [health, setHealth] = useState<ProviderHealth | null>(null);
  const [rs, setRs] = useState<RoomSettings | null>(room?.settings ?? null);
  // As they were when this dialog opened: only what is changed here is saved.
  const [rsWas, setRsWas] = useState(rs);
  const [exe, setExe] = useState(s.managed_llama_exe ?? "");
  const [gguf, setGguf] = useState(s.managed_model_path ?? "");
  const [ctx, setCtx] = useState(4096);
  const [managed, setManaged] = useState<Record<string, unknown> | null>(null);
  const [busy, setBusy] = useState(false);
  const [name, setName] = useState(you?.display_name ?? "");
  const [icon, setIcon] = useState(you?.icon ?? "");
  const [saved, setSaved] = useState<string | null>(null);
  const adv = mode === "ADVANCED";
  const remote = !/^https?:\/\/(127\.0\.0\.1|localhost|\[::1\])(:|\/|$)/i.test(prov.base_url);

  const general = { settings_mode: mode, spawn_mode: spawnMode, max_children: maxChildren, soma_default: soma, demo_turn_delay_ms: delay, reduced_motion: motion, pause_cancels_inflight: pauseCancels };
  const provChanged = !same(prov, s.provider) || key !== "";
  const generalChanged = (Object.keys(general) as (keyof typeof general)[]).some((k) => general[k] !== s[k]);
  const roomChanged = adv && !!room && !!rs && !!rsWas && !same(rs, rsWas);
  const youChanged = !!you && (name.trim() !== you.display_name || icon !== you.icon);
  const changed = provChanged || generalChanged || roomChanged || youChanged;

  useEffect(() => { api.managedStatus().then(setManaged).catch(() => {}); }, []);
  // Know what the server offers without having to ask first. Only for a server on this computer.
  useEffect(() => {
    if (s.provider.provider_kind === "LOCAL_CONNECTED" && !remote) api.providerTest(s.provider.base_url, null, false).then((h) => h.ok && setHealth(h)).catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // One button for everything on this page, so nothing changed here can be left behind.
  const save = async () => {
    setBusy(true);
    setSaved(null);
    try {
      if (youChanged) await api.setYou(name, icon);
      let again = 0;
      if (provChanged) {
        const r = await api.providerSet({ ...prov, api_key: key || null });
        again = r.tried_again;
        setProv(r.provider);
        setKey("");
      }
      if (generalChanged) await api.saveSettings(general);
      if (roomChanged) {
        await api.updateRoomSettings(runId, room!.id, Object.fromEntries(Object.entries(rs!).filter(([k, v]) => v !== rsWas![k as keyof RoomSettings])));
        setRsWas(rs);
      }
      const uses = !provChanged ? "" : prov.provider_kind === "DEMO" ? " No model is connected: only scripted agents talk." : ` The agents now use ${prov.model_id ?? "no model"}.`;
      const msg = `Saved.${uses}${again ? ` ${again} missed ${again > 1 ? "replies are" : "reply is"} being asked for again.` : ""}`;
      setSaved(msg);
      notify(msg);
      onSaved();
    } catch (e) {
      notify(errText(e), true);
    } finally {
      setBusy(false);
    }
  };

  const chosen = health?.models.find((m) => m.id === prov.model_id);
  const ready = health?.models.find((m) => m.loaded) ?? health?.models[0];
  const missing = !!health?.ok && !!ready && !!prov.model_id && !chosen;
  const idle = chosen?.loaded === false && ready?.loaded === true;

  const test = async () => {
    setBusy(true);
    try {
      const h = await api.providerTest(prov.base_url, key || null, prov.remote_acknowledged);
      setHealth(h);
      // The list can only show what the server has now, so a model that is gone can't stay chosen unseen.
      const now = h.models.find((m) => m.loaded) ?? h.models[0];
      if (h.ok && now && !h.models.some((m) => m.id === prov.model_id)) setProv({ ...prov, model_id: now.id });
    } catch (e) {
      notify(errText(e), true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal title="Settings" onClose={onClose} wide>
      <div className="col">
        <h3>About</h3>
        <div className="card row">
          <div className="grow">
            <b>RoomLab {boot.app_version}</b>
            {boot.exe && <div className="small muted">Running from <span className="mono">{boot.exe}</span></div>}
          </div>
          <button className="btn sm" onClick={onAbout}>More about RoomLab</button>
        </div>
        <div className="row">
          <div className="tabs">
            <button className={`tab ${!adv ? "sel" : ""}`} onClick={() => setMode("SIMPLE")}>Simple</button>
            <button className={`tab ${adv ? "sel" : ""}`} onClick={() => setMode("ADVANCED")}>Advanced</button>
          </div>
          <span className="small faint">Switching views never changes permissions or research conditions.</span>
        </div>

        <h3>Inference</h3>
        <div className="card col">
          <div className="grid3">
            <label className="field">Provider
              <select value={prov.provider_kind} onChange={(e) => setProv({ ...prov, provider_kind: e.target.value as ProviderConfig["provider_kind"] })}>
                <option value="DEMO">Demo only (no model)</option>
                <option value="LOCAL_CONNECTED">Connected local (LM Studio / Ollama / OpenAI-compatible)</option>
                <option value="MANAGED_LOCAL">Managed llama-server (started by RoomLab)</option>
                {adv && <option value="CLOUD_OPT_IN">Remote / cloud (opt-in)</option>}
              </select>
            </label>
            <label className="field">Endpoint URL<input value={prov.base_url} onChange={(e) => setProv({ ...prov, base_url: e.target.value })} disabled={prov.provider_kind === "DEMO" || prov.provider_kind === "MANAGED_LOCAL"} /></label>
            <label className="field">API key (optional; memory only, never saved)<input type="password" value={key} onChange={(e) => setKey(e.target.value)} placeholder={boot.secret_set ? "•••• set for this session" : "none"} /></label>
          </div>
          {remote && prov.provider_kind !== "DEMO" && prov.provider_kind !== "MANAGED_LOCAL" && (
            <label className="check warn"><input type="checkbox" checked={prov.remote_acknowledged} onChange={(e) => setProv({ ...prov, remote_acknowledged: e.target.checked })} />
              This is not a local address. I understand compiled prompts for model-backed agents will leave this computer. Pictures leave it only if Pictures is set to “Always send”. (Costs are shown as raw tokens; price unknown.)</label>
          )}
          <div className="row">
            <button className="btn cyan" onClick={test} disabled={busy || prov.provider_kind === "DEMO" || prov.provider_kind === "MANAGED_LOCAL"}>Test /models</button>
            {health && <span className={health.ok ? "ok small" : "err small"}>{health.ok ? "✔" : "✖"} {health.diagnosis}</span>}
          </div>
          <div className="grid3">
            <label className="field">Model
              {health?.ok ? (
                <select value={prov.model_id ?? ""} onChange={(e) => setProv({ ...prov, model_id: e.target.value })}>{!chosen && <option value={prov.model_id ?? ""}>{prov.model_id ? `${prov.model_id} (not on this server)` : "Choose a model"}</option>}{health.models.map((m) => <option key={m.id} value={m.id}>{m.id}{m.loaded ? " (loaded)" : ""}{m.vision ? " 👁 sees pictures" : ""}</option>)}</select>
              ) : <input value={prov.model_id ?? ""} onChange={(e) => setProv({ ...prov, model_id: e.target.value })} placeholder="Test the endpoint to list models" />}
            </label>
            <label className="field" title="How much a thinking model may use for hidden thinking before each reply. If it runs out, RoomLab gives it 4,000.">Room for thinking (tokens)
              <input type="number" min={0} max={8000} value={prov.reasoning_allowance_tokens} onChange={(e) => setProv({ ...prov, reasoning_allowance_tokens: Number(e.target.value) })} />
            </label>
            <label className="field">Pictures
              <select value={prov.pictures ?? "AUTO"} onChange={(e) => setProv({ ...prov, pictures: e.target.value as ProviderConfig["pictures"] })}>
                <option value="AUTO">Auto: local models that can see</option>
                <option value="ON">Always send to the model</option>
                <option value="OFF">Never send</option>
              </select>
            </label>
            <label className="field">Thinking before replying
              <select value={prov.thinking ?? "ON"} onChange={(e) => setProv({ ...prov, thinking: e.target.value as ProviderConfig["thinking"] })}>
                <option value="ON">On: slower, more careful</option>
                <option value="OFF">Off: much faster</option>
              </select>
            </label>
            <label className="field">Agents replying at once
              <select value={prov.parallel_replies ?? 2} onChange={(e) => setProv({ ...prov, parallel_replies: Number(e.target.value) })}>
                <option value={1}>1: one after another</option>
                <option value={2}>2</option>
                <option value={3}>3</option>
                <option value={4}>4</option>
              </select>
            </label>
            {adv && <label className="field">Temperature<input type="number" step={0.1} min={0} max={2} value={prov.temperature} onChange={(e) => setProv({ ...prov, temperature: Number(e.target.value) })} /></label>}
            {adv && <label className="field" title="A reply that is still being written is never cut off, however long it takes.">Give up after silence of (s)<input type="number" min={5} max={900} value={prov.timeout_secs} onChange={(e) => setProv({ ...prov, timeout_secs: Number(e.target.value) })} /></label>}
          </div>
          {(missing || idle) && (
            <div className="banner err row">
              <span className="grow">{missing ? <><b>{prov.model_id}</b> is chosen here, but the server doesn’t offer it now.</> : <><b>{prov.model_id}</b> is chosen here, but isn’t loaded.</>} It has <b>{ready!.id}</b>{ready!.loaded ? " loaded" : ""}.</span>
              <button className="btn sm primary" onClick={() => setProv({ ...prov, model_id: ready!.id })}>Use {ready!.id}</button>
            </div>
          )}
          {(chosen?.context ?? 0) > BIG_CONTEXT && (
            <div className="banner info">This model is loaded with room for {chosen!.context!.toLocaleString()} tokens. RoomLab needs about 32,000. The rest still takes up graphics memory, and when that is full, replies slow down or stop. Reload it in LM Studio with a context length of 32,768 and at most 4 parallel requests.</div>
          )}
          <div className="small faint">Agents marked DEMO are scripted and don't use the model. Switch them with the button above the chat, or edit an agent. If the provider is unavailable, RoomLab reports it and never substitutes another model or invents replies.</div>
        </div>

        {adv && (
          <>
            <h3>Managed llama-server (optional)</h3>
            <div className="card col">
              <div className="small muted">Select your own llama-server.exe (and its DLLs in the same folder) and a .gguf model. RoomLab binds it to 127.0.0.1 on a free port with a one-time key, and stops only that process on exit. No binary or model is bundled.</div>
              <div className="row">
                <input className="grow" value={exe} onChange={(e) => setExe(e.target.value)} placeholder="…\llama-server.exe" />
                <button className="btn sm" onClick={async () => { const p = await open({ filters: [{ name: "llama-server", extensions: ["exe"] }] }); if (typeof p === "string") setExe(p); }}>Browse…</button>
              </div>
              <div className="row">
                <input className="grow" value={gguf} onChange={(e) => setGguf(e.target.value)} placeholder="…\model.gguf" />
                <button className="btn sm" onClick={async () => { const p = await open({ filters: [{ name: "GGUF model", extensions: ["gguf"] }] }); if (typeof p === "string") setGguf(p); }}>Browse…</button>
                <label className="field">ctx<input type="number" value={ctx} onChange={(e) => setCtx(Number(e.target.value))} style={{ width: 90 }} /></label>
              </div>
              <div className="row">
                <button className="btn primary sm" disabled={busy || !exe || !gguf} onClick={async () => { setBusy(true); const r = await run(() => api.managedStart(exe, gguf, ctx), "llama-server ready"); setBusy(false); if (r) { setManaged(r); onSaved(); } }}>{busy ? "Starting…" : "Start"}</button>
                <button className="btn sm danger" onClick={() => run(async () => { await api.managedStop(); setManaged(null); }, "Stopped (only the RoomLab-owned process)")}>Stop</button>
              </div>
              {managed && <pre className="json">{JSON.stringify(managed, null, 2)}</pre>}
            </div>
          </>
        )}

        <h3>Web access</h3>
        <div className="card row">
          <span className="grow small">{boot.web_access ? "On. RoomLab opens links you write, and agents can search Wikipedia." : "Off. RoomLab opens no web pages."}</span>
          <button className="btn sm" onClick={onWeb}>Web access…</button>
        </div>

        <h3>You and new rooms</h3>
        <div className="card grid3">
          {you && <label className="field">Your name, as agents see it<input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} /></label>}
          {you && <IconPicker label="Your icon" value={icon} onChange={setIcon} />}
          <label className="field">Sub-agent spawning<select value={spawnMode} onChange={(e) => setSpawnMode(e.target.value as typeof spawnMode)}><option value="OFF">OFF</option><option value="ASK">ASK (approval required)</option><option value="AUTO_WITH_CAP">AUTO with cap</option></select></label>
          <label className="field">Max active children per room<input type="number" min={0} max={10} value={maxChildren} onChange={(e) => setMaxChildren(Number(e.target.value))} /></label>
          <label className="field">SOMA expression default<select value={soma} onChange={(e) => setSoma(e.target.value as typeof soma)}>{["OFF", "LIGHT", "STANDARD", "EXPRESSIVE"].map((m) => <option key={m}>{m}</option>)}</select></label>
          <label className="field">Demo pacing (ms between scripted turns)<input type="number" min={0} max={5000} value={delay} onChange={(e) => setDelay(Number(e.target.value))} /></label>
          <label className="field">Motion<select value={motion} onChange={(e) => setMotion(e.target.value)}><option value="FOLLOW_OS">Follow Windows setting</option><option value="REDUCE">Always reduce</option></select></label>
          {adv && <label className="check"><input type="checkbox" checked={pauseCancels} onChange={(e) => setPauseCancels(e.target.checked)} /> Pause also cancels the in-flight generation</label>}
        </div>

        {adv && room && rs && (
          <>
            <h3>Current room: {room.name} (changes are journaled interventions)</h3>
            <div className="card grid3">
              <label className="field">Spawn policy<select value={rs.spawn_policy} onChange={(e) => setRs({ ...rs, spawn_policy: e.target.value as RoomSettings["spawn_policy"] })}><option>DISABLED</option><option>APPROVAL_REQUIRED</option><option>UNIVERSAL_CAPPED</option></select></label>
              <label className="field">Max active children<input type="number" min={0} max={10} value={rs.max_active_children} onChange={(e) => setRs({ ...rs, max_active_children: Number(e.target.value) })} /></label>
              <label className="field">Max per parent<input type="number" min={0} max={5} value={rs.max_children_per_parent} onChange={(e) => setRs({ ...rs, max_children_per_parent: Number(e.target.value) })} /></label>
              <label className="field">Child max turns<input type="number" min={1} max={50} value={rs.child_max_turns} onChange={(e) => setRs({ ...rs, child_max_turns: Number(e.target.value) })} /></label>
              <label className="field">Child TTL (s)<input type="number" min={10} max={3600} value={rs.child_ttl_seconds} onChange={(e) => setRs({ ...rs, child_ttl_seconds: Number(e.target.value) })} /></label>
              <label className="field">Narrative resolution<select value={rs.narrative_resolution} onChange={(e) => setRs({ ...rs, narrative_resolution: e.target.value as RoomSettings["narrative_resolution"] })}><option>MINIMAL</option><option>BALANCED</option><option>CINEMATIC</option></select></label>
              <label className="check"><input type="checkbox" checked={rs.soma_enabled} onChange={(e) => setRs({ ...rs, soma_enabled: e.target.checked })} /> SOMA expression enabled</label>
              <label className="check"><input type="checkbox" checked={rs.plain_text_as_speak} onChange={(e) => setRs({ ...rs, plain_text_as_speak: e.target.checked })} /> Accept plain prose as SPEAK</label>
              <label className="check"><input type="checkbox" checked={rs.read_only} onChange={(e) => setRs({ ...rs, read_only: e.target.checked })} /> Read-only for agents</label>
              <label className="field">Private information in public<select value={rs.private_info_policy} onChange={(e) => setRs({ ...rs, private_info_policy: e.target.value as RoomSettings["private_info_policy"] })}><option value="BLOCK">Block (recommended)</option><option value="TRUSTED_DISCRETION">Trusted discretion (experiments)</option></select></label>
              {rs.private_info_policy === "TRUSTED_DISCRETION" && <div className="warn small">Agents here can see your DMs and private notes while speaking to everyone. Expect leaks; use it only to study discretion.</div>}
            </div>
          </>
        )}
        <div className="mf">
          <span className="grow small" role="status">{changed ? "Not saved yet" : saved && <span className="ok">✔ {saved}</span>}</span>
          <button className="btn primary" onClick={save} disabled={busy || !changed}>{busy ? "Working…" : "Save"}</button>
        </div>
      </div>
    </Modal>
  );
}
