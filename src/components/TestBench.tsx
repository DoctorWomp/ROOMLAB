import { useCallback, useEffect, useState } from "react";
import { api, errText } from "../lib/api";
import { useServerModels } from "../lib/models";
import { postedAt } from "../lib/time";
import type { BenchAnswer, BenchMark, BenchOverview, BenchPlan, BenchSetting, BenchView, ProviderConfig } from "../lib/schemas";
import { span } from "../lib/timeline";
import { confirmAction, useNotify, useRun } from "./ui";

const SETTINGS: { id: BenchSetting; name: string; what: string }[] = [
  { id: "NONE", name: "Nothing, just measure", what: "How agents do as they are set now." },
  { id: "THINKING", name: "Thinking on or off", what: "Is slower, more careful thinking worth the wait?" },
  { id: "BLIND_FIRST", name: "Blind first answers on or off", what: "Do agents do better when they can’t see each other’s answers?" },
  { id: "COPY_CHECK", name: "Copy check on or off", what: "Does it help to send copied passages back once?" },
  { id: "SOMA", name: "SOMA on or off", what: "Do emoji and tone instructions cost anything?" },
  { id: "RECALL", name: "Looking up old messages on or off", what: "Use it with one of the remembering sets." },
  { id: "MEMORY_CARD", name: "Notes on or off", what: "Looking up stays on in both halves, so this shows what notes add. Writing them makes a test much slower." },
  { id: "FACT_CHECK", name: "Fact check on or off", what: "Use it with “Mistakes in my notes” or your own judgement." },
  { id: "MODEL", name: "Two models", what: "The model from Settings against another one." },
];
const STATUS = { RUNNING: "running", DONE: "finished", STOPPED: "stopped by you", FAILED: "ended early", INTERRUPTED: "cut off when RoomLab closed" };
const MARKS: { id: BenchMark; name: string }[] = [{ id: "RIGHT", name: "✔ Right" }, { id: "PARTLY", name: "◐ Partly" }, { id: "UNSURE", name: "? Doesn’t know" }, { id: "WRONG", name: "✖ Wrong" }];
const markName = (m: BenchMark) => MARKS.find((x) => x.id === m)?.name ?? "not judged";
const secs = (ms?: number | null) => (ms == null ? "—" : span(ms));

/** The same questions in fresh rooms with one setting changed, judged without knowing which is which. */
export default function TestBench({ provider, tick }: { provider: ProviderConfig; tick: number }) {
  const run = useRun();
  const notify = useNotify();
  const [all, setAll] = useState<BenchOverview | null>(null);
  const [plan, setPlan] = useState<BenchPlan>({ set: "PUZZLES", setting: "THINKING", agents: 1, repeats: 1 });
  const [open, setOpen] = useState<string | null>(null);
  const [shown, setShown] = useState<BenchView | null>(null);
  const [began, setBegan] = useState<{ id: string; at: number; done: number } | null>(null);
  const { models, one } = useServerModels(provider);

  const load = useCallback(() => api.benchOverview().then(setAll).catch((e) => notify(errText(e), true)), [notify]);
  useEffect(() => { load(); }, [load, tick]);
  const listed = all?.tests.find((t) => t.id === open);
  // Its results change only while it runs, and by judging, which returns them.
  const stage = listed ? `${listed.status}${listed.revealed}` : "";
  useEffect(() => {
    if (!open) return setShown(null);
    let gone = false;
    api.benchGet(open).then((v) => { if (!gone) setShown(v); }).catch((e) => notify(errText(e), true));
    return () => { gone = true; };
  }, [open, stage, notify]);

  const live = all?.tests.find((t) => t.id === all.live);
  useEffect(() => {
    if (live && began?.id !== live.id) setBegan({ id: live.id, at: Date.now(), done: live.done });
  }, [live, began]);

  const set = all?.sets.find((s) => s.id === plan.set);
  const pair = plan.setting !== "NONE";
  const rooms = (set?.cases ?? 0) * plan.repeats * (pair ? 2 : 1);
  const needsTwo = plan.setting === "BLIND_FIRST" || plan.setting === "COPY_CHECK";
  const others = (models ?? []).filter((m) => m.id !== provider.model_id && m.loaded !== false);
  const blocked =
    provider.provider_kind === "DEMO" ? "Tests need a model. Connect one in Settings."
    : provider.provider_kind === "CLOUD_OPT_IN" ? "Tests run only on a model on this computer, because they send many requests."
    : plan.setting === "MODEL" && one ? "The connected server runs only one model."
    : plan.setting === "MODEL" && !others.length ? "Load a second model in LM Studio first. Only loaded models can be compared."
    : plan.setting === "MODEL" && !plan.other_model ? "Choose the second model."
    : needsTwo && plan.agents < 2 ? "This is about agents seeing each other, so choose at least 2 agents." : null;
  const speed = live && began && live.done > began.done ? (Date.now() - began.at) / (live.done - began.done) : null;

  const start = async () => {
    const id = await run(() => api.benchStart({ ...plan, other_model: plan.setting === "MODEL" ? plan.other_model : null }));
    if (id) { setOpen(id); load(); }
  };
  const change = (p: Partial<BenchPlan>) => setPlan((x) => ({ ...x, ...p }));

  if (!all) return <div className="empty">Loading…</div>;
  return (
    <div className="col" style={{ maxWidth: 980 }}>
      {live ? (
        <div className="card col">
          <div className="row"><b className="grow">Testing: {all.sets.find((s) => s.id === live.plan.set)?.name}, {live.arms.join(" / ")}</b><button className="btn danger sm" onClick={() => run(() => api.benchStop(), "Stopping after the current reply")}>■ Stop</button></div>
          <div className="bench-progress" role="progressbar" aria-valuenow={live.done} aria-valuemax={live.total}><div style={{ width: `${(100 * live.done) / Math.max(1, live.total)}%` }} /></div>
          <div className="small muted">{live.done} of {live.total} rooms done{speed ? `, about ${span(speed * (live.total - live.done))} to go` : ""}. You can keep using RoomLab, but chatting with agents meanwhile makes the times unfair.</div>
        </div>
      ) : (
        <div className="card col">
          <b>New test</b>
          <div className="small muted">Every question gets a fresh room with agents who have never met. Your chats aren’t touched.</div>
          <div className="grid2">
            <label className="field">Questions
              <select value={plan.set} onChange={(e) => change({ set: e.target.value })}>{all.sets.map((s) => <option key={s.id} value={s.id}>{s.name} ({s.cases})</option>)}</select>
              <span className="small faint">{set?.about}</span>
            </label>
            <label className="field">What to compare
              <select value={plan.setting} onChange={(e) => change({ setting: e.target.value as BenchSetting, agents: ["BLIND_FIRST", "COPY_CHECK"].includes(e.target.value) ? Math.max(3, plan.agents) : plan.agents })}>{SETTINGS.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}</select>
              <span className="small faint">{SETTINGS.find((s) => s.id === plan.setting)?.what}</span>
            </label>
          </div>
          <div className="grid3">
            <label className="field">Agents in each room<select value={plan.agents} onChange={(e) => change({ agents: Number(e.target.value) })}>{[1, 2, 3].map((n) => <option key={n}>{n}</option>)}</select></label>
            <label className="field">Rounds<select value={plan.repeats} onChange={(e) => change({ repeats: Number(e.target.value) })}>{[1, 2, 3, 5, 10].map((n) => <option key={n}>{n}</option>)}</select></label>
            {plan.setting === "MODEL" && <label className="field">Second model<select value={plan.other_model ?? ""} onChange={(e) => change({ other_model: e.target.value || null })}><option value="">— choose —</option>{others.map((m) => <option key={m.id}>{m.id}</option>)}</select></label>}
          </div>
          <div className="row">
            <button className="btn primary" disabled={!!blocked} onClick={start}>▶ Start test</button>
            <span className={`small ${blocked ? "warn" : "muted"}`}>{blocked ?? `${rooms} rooms, ${rooms * plan.agents} answers. One round can be luck: use more before you trust a difference.`}</span>
          </div>
        </div>
      )}

      {all.tests.some((t) => t.id !== all.live) && (
        <div className="bench-list">
          <h3>Results</h3>
          {all.tests.filter((t) => t.id !== all.live).map((t) => (
            <button key={t.id} className={`nav-item ${open === t.id ? "sel" : ""}`} aria-expanded={open === t.id} onClick={() => setOpen(open === t.id ? null : t.id)}>
              <span className="grow">{all.sets.find((s) => s.id === t.plan.set)?.name ?? t.plan.set}: {t.arms.join(" / ")}<span className="small faint"> · {t.plan.agents} agent{t.plan.agents > 1 ? "s" : ""} · {t.done} of {t.total} rooms · {STATUS[t.status]}</span></span>
              {!t.revealed && <span className="badge amber">{t.to_judge > 0 ? `${t.to_judge} to judge` : "ready to reveal"}</span>}
              <span className="small faint">{postedAt(t.created_at)?.short}</span>
            </button>
          ))}
        </div>
      )}
      {shown && shown.id === open && shown.status !== "RUNNING" && <Result v={shown} onView={(v) => { setShown(v); load(); }} onGone={() => { setOpen(null); load(); }} />}
    </div>
  );
}

function Result({ v, onView, onGone }: { v: BenchView; onView: (v: BenchView) => void; onGone: () => void }) {
  const run = useRun();
  const notify = useNotify();
  const judge = async (trial: number, agent: string, mark: BenchMark | null) => { const r = await run(() => api.benchJudge(v.id, trial, agent, mark)); if (r) onView(r); };
  const reveal = async () => {
    if (v.to_judge > 0 && !(await confirmAction(`${v.to_judge} answers aren’t judged yet, and marks can’t be changed after this.`, "Show the settings"))) return;
    const r = await run(() => api.benchReveal(v.id));
    if (r) onView(r);
  };
  const remove = async () => {
    if (await confirmAction("Delete this result? It can’t be brought back.", "Delete")) { await run(() => api.benchDelete(v.id)); onGone(); }
  };
  const one = v.arms.length === 1;
  const given = v.trials.reduce((n, t) => n + t.answers.filter((a) => a.text != null).length, 0);
  return (
    <div className="card col">
      {v.why && <div className="banner err">The model stopped answering, so the test ended early: {v.why}</div>}
      {v.revealed ? <Summary v={v} /> : (
        <div className="col">
          <b>{v.to_judge > 0 ? `${v.to_judge} of ${given} answers need your judgement` : "Everything is judged"}</b>
          <div className="small muted">{one ? "Each question says what a good answer looks like." : "You can’t see which answer had which setting, so your marks stay fair. RoomLab marked the others, and you can change its marks. Each question says what a good answer looks like."}</div>
        </div>
      )}
      <div className="row">
        {!v.revealed && <button className={`btn ${v.to_judge ? "" : "primary"}`} onClick={reveal}>{one ? "Show the result" : "Show which is which"}</button>}
        {v.revealed && <button className="btn" onClick={() => run(async () => { const f = await api.benchReport(v.id); notify(`Saved: ${f.split(/[\\/]/).pop()}`); await api.openFolder("exports"); })}>Save as a report</button>}
        <button className="btn ghost danger" onClick={remove}>Delete</button>
      </div>
      {v.cases.map((c) => <Question key={`${v.id}-${c.id}`} v={v} c={c} onMark={judge} />)}
    </div>
  );
}

const unjudged = (a: BenchAnswer) => a.text != null && a.auto === "CHECK" && !a.mark;

function Question({ v, c, onMark }: { v: BenchView; c: BenchView["cases"][number]; onMark: (trial: number, agent: string, m: BenchMark | null) => void }) {
  const trials = v.trials.filter((t) => t.case === c.id);
  const left = v.revealed ? 0 : trials.reduce((n, t) => n + t.answers.filter(unjudged).length, 0);
  // Open where there is something to do, and it stays open after the last mark.
  const [open, setOpen] = useState(left > 0);
  return (
    <details open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary><b>{c.id}</b> {left > 0 && <span className="badge amber">{left} to judge</span>} <span className="muted">{c.question.length > 110 ? `${c.question.slice(0, 110)}…` : c.question}</span></summary>
      <div className="col" style={{ paddingLeft: 14 }}>
        {c.before.length > 0 && <div className="small muted">Said {c.filler} messages earlier: {c.before.join(" / ")}</div>}
        <div style={{ whiteSpace: "pre-wrap" }}>{c.question}</div>
        <div className="small" style={{ color: "var(--amber)" }}>{c.about}</div>
        {trials.map((t, i) => t.answers.map((a) => (
          <Answer key={`${t.n}-${a.agent_id}`} a={a} from={v.revealed ? `${v.arms[t.arm ?? 0]}` : `Answer ${i + 1}`} many={t.answers.length > 1} revealed={v.revealed} onMark={(m) => onMark(t.n, a.agent_id, m)} />
        )))}
      </div>
    </details>
  );
}

function Answer({ a, from, many, revealed, onMark }: { a: BenchAnswer; from: string; many: boolean; revealed: boolean; onMark: (m: BenchMark | null) => void }) {
  const m = a.mark ?? a.auto;
  return (
    <div className={`bench-answer ${a.text == null ? "WRONG" : m}`}>
      <div className="row small muted">
        <b>{from}</b>{many && <span>{a.agent}</span>}
        {revealed && a.ms != null && <span>after {secs(a.ms)}{a.thinking_tokens ? `, ${a.thinking_tokens} tokens of thinking` : ""}</span>}
        {a.saw_others > 0 && <span>saw {a.saw_others} other answer{a.saw_others > 1 ? "s" : ""}</span>}
        {a.had_it_in_view === false && <span className="badge amber" title="It was further back than the 30 items an agent sees">no longer in view</span>}
        {a.copied_words != null && <span className="badge red">{a.copied_words} words copied</span>}
        {a.text != null && (m === "CHECK" ? <span className="badge amber">not judged</span> : <span>{markName(m)}{a.mark ? " (you)" : " (RoomLab)"}</span>)}
      </div>
      <div style={{ whiteSpace: "pre-wrap" }}>{a.text ?? <span className="faint">No answer</span>}</div>
      {!revealed && a.text != null && (
        <div className="row" role="group" aria-label="Your mark">
          {MARKS.map((x) => <button key={x.id} className={`btn sm ${a.mark === x.id ? "active" : ""}`} aria-pressed={a.mark === x.id} onClick={() => onMark(a.mark === x.id ? null : x.id)}>{x.name}</button>)}
        </div>
      )}
    </div>
  );
}

function Summary({ v }: { v: BenchView }) {
  const d = v.verdict;
  const [a, b] = v.arms;
  const uneven = d ? d.first_better + d.second_better : 0;
  return (
    <div className="col">
      {d && (
        <div>
          <b>{uneven === 0 ? "No difference on any question." : d.chance >= 0.05 ? "No clear winner." : `${d.first_better > d.second_better ? a : b} did better.`}</b>{" "}
          <span className="muted">
            {uneven > 0 && `${a} did better on ${d.first_better}, ${b} on ${d.second_better}, and ${d.same} came out the same. `}
            {uneven > 0 && (d.chance < 0.05 ? `Luck alone gives a split like this in only ${Math.max(1, Math.round(d.chance * 100))}% of tests, so this is probably real.` : `Luck alone gives a split like this in ${Math.round(d.chance * 100)}% of tests. More rounds would tell you more.`)}
          </span>
        </div>
      )}
      <table className="t">
        <thead><tr><th /><th>right</th><th>partly</th><th>doesn’t know</th><th>wrong</th><th>not judged</th><th>no answer</th><th>copied</th><th>first answer</th><th>everyone</th></tr></thead>
        <tbody>
          {v.summary.map((s) => (
            <tr key={s.name}><td><b>{s.name}</b></td><td>{s.right} of {s.expected}</td><td>{s.partly}</td><td>{s.unsure}</td><td>{s.wrong}</td><td>{s.unjudged}</td><td>{s.silent}</td><td>{s.copied}</td><td>{secs(s.first_ms)}</td><td>{secs(s.all_ms)}</td></tr>
          ))}
        </tbody>
      </table>
      <div className="small faint">Times are medians, from your question to the delivered answer. For the comparison, right counts 2, partly or an honest “I don’t know” 1, and wrong or no answer 0. Everything else was the same: {v.plan.setting === "MODEL" ? "" : `${String(v.fixed.model)}, `}thinking {String(v.fixed.thinking).toLowerCase()} unless compared, {v.plan.agents} agent{v.plan.agents > 1 ? "s" : ""}, RoomLab {v.app_version}.</div>
    </div>
  );
}
