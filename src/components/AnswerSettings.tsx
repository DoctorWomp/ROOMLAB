import { useState } from "react";
import { api } from "../lib/api";
import type { RoomInfo, RoomSettings } from "../lib/schemas";
import { Modal, useRun } from "./ui";

type Switch = "blind_first" | "shuffle_order" | "copy_check";
const SWITCHES: { key: Switch; name: string; what: string }[] = [
  { key: "blind_first", name: "Answer blind first", what: "Everyone answers you without seeing what the others say. Their answers appear together, and then they can react to each other. Shows what each one thinks by itself." },
  { key: "shuffle_order", name: "Shuffle who goes first", what: "A new order for each of your messages. Off: the same agent always opens, and the later ones tend to follow it." },
  { key: "copy_check", name: "Catch copied passages", what: "If a reply repeats 20 or more words in a row from another agent, it gets one try to say it in its own words. That reply takes about twice as long. Quotes are fine." },
];

/** Switches for how agents answer in a Commons room. Each takes effect with your next message. */
export default function AnswerSettings({ runId, room, onClose }: { runId: string; room: RoomInfo; onClose: () => void }) {
  const run = useRun();
  // What was just switched here, until the room is loaded again.
  const [mine, setMine] = useState<Partial<RoomSettings>>({});
  const now = { ...room.settings, ...mine };
  const flip = async (key: Switch) => {
    const was = now[key];
    setMine((m) => ({ ...m, [key]: !was }));
    if ((await run(() => api.updateRoomSettings(runId, room.id, { [key]: !was }).then(() => true))) === undefined) setMine((m) => ({ ...m, [key]: was }));
  };
  return (
    <Modal title={`How agents answer in ${room.name}`} onClose={onClose}>
      <div className="col">
        {SWITCHES.map((s) => (
          <label key={s.key} className="switch-row">
            <input type="checkbox" checked={now[s.key]} onChange={() => flip(s.key)} />
            <span><b>{s.name}</b><span className="small muted">{s.what}</span></span>
          </label>
        ))}
        <div className="small faint">Changes count from your next message. To compare, ask the same thing with a switch on and off, then look at “What it saw” on the replies.</div>
      </div>
    </Modal>
  );
}
