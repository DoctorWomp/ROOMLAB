import { useState } from "react";
import { api } from "../lib/api";
import type { AgentSummary } from "../lib/schemas";
import IconPicker from "./IconPicker";
import { Modal, useRun } from "./ui";

/** The person's own name and icon. */
export default function EditYou({ you, onClose, onSaved }: { you: AgentSummary; onClose: () => void; onSaved: () => void }) {
  const run = useRun();
  const [name, setName] = useState(you.display_name);
  const [icon, setIcon] = useState(you.icon);
  const save = async () => {
    if (await run(() => api.setYou(name, icon).then(() => true), "Saved")) onSaved();
  };
  return (
    <Modal title="You" onClose={onClose}>
      <form className="col" onSubmit={(e) => { e.preventDefault(); save(); }}>
        <div className="grid2">
          <label className="field">Your name, as agents see it<input autoFocus value={name} maxLength={40} onChange={(e) => setName(e.target.value)} /></label>
          <IconPicker value={icon} onChange={setIcon} />
        </div>
        <div className="small faint">Used in all your sandboxes, also on messages you already sent. Recordings and controlled trials keep the old one. Agents see your name, not your icon.</div>
        <div className="row" style={{ justifyContent: "flex-end" }}>
          <button type="button" className="btn" onClick={onClose}>Cancel</button>
          <button className="btn primary" disabled={!name.trim() || !icon}>Save</button>
        </div>
      </form>
    </Modal>
  );
}
