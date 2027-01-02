import { useState } from "react";
import { api } from "../lib/api";
import type { RoomInfo, RoomSettings } from "../lib/schemas";
import { Modal, useRun } from "./ui";

type Switch = "blind_first" | "shuffle_order" | "copy_check" | "fact_check" | "recall" | "memory_card" | "memory_ask" | "memory_everywhere" | "follow_up";
const ANSWERS: { key: Switch; name: string; what: string }[] = [
  { key: "blind_first", name: "Answer blind first", what: "Everyone answers you without seeing what the others say. Their answers appear together, and then they can react to each other. Shows what each one thinks by itself." },
  { key: "shuffle_order", name: "Shuffle who goes first", what: "A new order for each of your messages. In their own talk the order is loose, and one of them at a time only listens for a few messages. Off: the same agent always opens, and they talk in a fixed round." },
  { key: "copy_check", name: "Catch copied passages", what: "If a reply repeats 20 or more words in a row from another agent, it gets one try to say it in its own words. That reply takes about twice as long. Quotes are fine." },
  { key: "fact_check", name: "Check facts before answering", what: "The model is first asked about dates, numbers and names in your message without seeing what you wrote. If it says something else twice, the agent is told to speak up. Adds a few seconds to messages that hold such facts. It only knows what the model knows, so it can miss mistakes or be wrong itself." },
];
const MEMORY: typeof ANSWERS = [
  { key: "recall", name: "Look up old messages", what: "Finds up to four older messages that have to do with yours and shows them to the agent. Takes no extra time at the model." },
  { key: "memory_card", name: "Keep notes", what: "Each agent keeps a short list of lasting facts. The model picks them when the chat is quiet, and RoomLab checks each one against the message it came from. See an agent’s Memory tab." },
  { key: "memory_ask", name: "Ask me before a note is kept", what: "Notes the model picked wait for your yes. What you ask an agent to remember is always kept." },
  { key: "memory_everywhere", name: "Also use other rooms", what: "Old messages and notes from other Commons rooms count too, but only if every agent in this room was there." },
  { key: "follow_up", name: "Bring up open questions", what: "If a question an agent asked was never answered, or it promised to come back to something, it is reminded once at a quiet moment." },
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
  const row = (s: (typeof ANSWERS)[number]) => (
    <label key={s.key} className="switch-row">
      <input type="checkbox" checked={now[s.key]} disabled={s.key === "memory_ask" && !now.memory_card} onChange={() => flip(s.key)} />
      <span><b>{s.name}</b><span className="small muted">{s.what}</span></span>
    </label>
  );
  return (
    <Modal title={`How agents answer in ${room.name}`} onClose={onClose}>
      <div className="col">
        {ANSWERS.map(row)}
        <h3>Memory</h3>
        {MEMORY.map(row)}
        <div className="small faint">Changes count from your next message. To compare, use Tests in the Observatory, or ask the same thing with a switch on and off and look at “What it saw” on the replies.</div>
      </div>
    </Modal>
  );
}
