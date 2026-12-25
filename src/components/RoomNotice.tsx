import { useState } from "react";
import { api } from "../lib/api";
import type { ProviderConfig, RoomInfo, RuntimeStatus } from "../lib/schemas";
import { useRun } from "./ui";

const list = (names: string[]) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`);

/** Says why agents here are limited or silent, with the way out next to it. */
export default function RoomNotice({ runId, room, provider, status, operator, onSettings }: {
  runId: string; room: RoomInfo; provider: ProviderConfig; status: RuntimeStatus | null; operator: boolean; onSettings: () => void;
}) {
  const run = useRun();
  const key = `keep-scripted/${runId}/${room.id}`;
  const [kept, setKept] = useState<Record<string, boolean>>({});
  const s = status?.status;

  if (s && (s.used_turns >= s.budget_turns || s.used_output_tokens >= s.budget_output_tokens)) {
    return (
      <div className="banner err row">
        <span className="grow">The agents have stopped: this run has used up its budget of {s.budget_turns.toLocaleString()} turns or {s.budget_output_tokens.toLocaleString()} tokens.</span>
        {operator && s.session_type !== "CONTROLLED_TRIAL" && (
          <button className="btn sm" onClick={() => run(() => api.directorEdit(runId, { type: "SET_BUDGET", output_tokens: s.used_output_tokens + 1_000_000, agent_turns: s.used_turns + 5000 }, "budget raised", false), "The agents can go on")}>Let them go on</button>
        )}
      </div>
    );
  }

  const lost = s?.lost_turns.filter((t) => t.room_id === room.id) ?? [];
  if (lost.length) {
    const names = [...new Set(lost.map((t) => t.agent_name))];
    const why = lost.find((t) => t.why)?.why;
    return (
      <div className="banner err row">
        <span className="grow"><b>{list(names)} couldn’t answer you</b>, because the model didn’t respond.{why && <span className="small"> {why}</span>}</span>
        {operator && <button className="btn sm primary" onClick={() => run(() => api.retryLost(runId), "Asking the model again")}>Try again</button>}
        {operator && <button className="btn sm" onClick={onSettings}>Settings</button>}
      </div>
    );
  }

  const scripted = room.members.filter((m) => m.kind === "AGENT" && m.cognition === "L0_SCRIPTED" && !m.parent_agent_id && m.status !== "ARCHIVED").map((m) => m.display_name);
  if (!scripted.length || kept[key] || localStorage.getItem(key)) return null;
  const connected = provider.provider_kind !== "DEMO";
  const model = provider.model_id ?? "your model";
  return (
    <div className="banner demo row">
      <span className="grow">
        <b>DEMO</b> means scripted: {list(scripted)} {scripted.length > 1 ? "play" : "plays"} fixed lines and can’t think, see pictures or read files.
        {!connected && " Connect a model to talk with them for real."}
      </span>
      {operator && (connected ? (
        <button className="btn sm primary" title={`Let ${list(scripted)} use ${model}, in every room of this run`} onClick={() => run(() => api.setRoomModel(runId, room.id, true), `${list(scripted)} now ${scripted.length > 1 ? "use" : "uses"} your model`)}>Use {model}</button>
      ) : (
        <button className="btn sm primary" onClick={onSettings}>Connect a model</button>
      ))}
      <button className="btn sm ghost" title="Hide this message in this room" onClick={() => { localStorage.setItem(key, "1"); setKept({ ...kept, [key]: true }); }}>Keep the script</button>
    </div>
  );
}
