import { useState } from "react";

const ICONS = [
  "🧑", "👩", "👨", "🧔", "👱", "👵", "🧑‍💻", "🧑‍🚀", "🧑‍🎨", "🧑‍🎤", "🤠", "👑",
  "🤖", "🧠", "👾", "👽", "🛸", "🚀", "🛰️", "⚙️", "🔧", "🔮", "🧪", "🧬",
  "🦊", "🐺", "🐱", "🐶", "🐻", "🐼", "🦉", "🦅", "🐦‍⬛", "🐉", "🐙", "🦋",
  "😀", "😎", "🤓", "🧐", "🤡", "😈", "👹", "💀", "👻", "🧙", "🥷", "🕵️",
  "🔥", "⚡", "❄️", "🌊", "🌙", "☀️", "⭐", "🌀", "🌿", "🍄", "🌶️", "💎",
  "🔴", "🟠", "🟡", "🟢", "🔵", "🟣", "⚫", "⚪", "🎭", "🎲", "🎧", "📚",
];

/** The last whole character typed: an emoji is often several code points long. */
export function lastCharacter(text: string): string {
  const parts = [...new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(text.trim())];
  return parts[parts.length - 1]?.segment ?? "";
}

export default function IconPicker({ value, onChange, label = "Icon" }: { label?: string; value: string; onChange: (icon: string) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="field">
      <span>{label}</span>
      <div className="row" style={{ flexWrap: "nowrap" }}>
        <button type="button" className="btn" aria-expanded={open} aria-label="Choose an icon" onClick={() => setOpen(!open)}>{value || "–"} ▾</button>
        <input aria-label="Icon, or type your own" value={value} onFocus={(e) => e.target.select()} onChange={(e) => onChange(lastCharacter(e.target.value))} placeholder="Win + ." title="Pick one from the list, or press Windows + . for every emoji" />
      </div>
      {open && (
        <div className="icon-grid" role="group" aria-label="Icons">
          {ICONS.map((i) => <button type="button" key={i} className={`btn ghost ${i === value ? "active" : ""}`} aria-label={`Use ${i}`} onClick={() => { onChange(i); setOpen(false); }}>{i}</button>)}
        </div>
      )}
    </div>
  );
}
