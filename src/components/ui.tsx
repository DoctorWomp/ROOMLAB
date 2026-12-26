import { createContext, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { errText } from "../lib/api";

export function Modal({ title, onClose, children, wide }: { title: ReactNode; onClose: () => void; children: ReactNode; wide?: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  // Only when it opens. Callers pass a new onClose each time they redraw, which happens every few
  // seconds, and taking the focus then would pull it out of the box being typed in.
  useEffect(() => {
    // With a question on top of a dialog, Escape only answers the question.
    const k = (e: KeyboardEvent) => e.key === "Escape" && [...document.querySelectorAll(".modal")].pop() === ref.current && close.current();
    window.addEventListener("keydown", k);
    if (!ref.current?.contains(document.activeElement)) ref.current?.focus();
    return () => window.removeEventListener("keydown", k);
  }, []);
  return (
    <div className="overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal" role="dialog" aria-modal="true" aria-label={typeof title === "string" ? title : undefined} ref={ref} tabIndex={-1} style={wide ? { width: "min(1100px, 100%)" } : undefined}>
        <div className="mh">
          <h2 style={{ margin: 0 }}>{title}</h2>
          <button className="btn ghost" onClick={onClose} aria-label="Close dialog">✕</button>
        </div>
        <div className="mb">{children}</div>
      </div>
    </div>
  );
}

export type Notify = (msg: string, err?: boolean) => void;
export const NotifyCtx = createContext<Notify>(() => {});
export const useNotify = () => useContext(NotifyCtx);

/** Run an async action and report errors as a toast. Returns the result or undefined. */
export function useRun() {
  const notify = useNotify();
  return async <T,>(f: () => Promise<T>, ok?: string): Promise<T | undefined> => {
    try {
      const r = await f();
      if (ok) notify(ok);
      return r;
    } catch (e) {
      notify(errText(e), true);
      return undefined;
    }
  };
}

// In the desktop app window.confirm/alert are replaced by an async, permission-blocked version whose
// result is always truthy, so they must not be used. Ask with this instead.
let openConfirm: ((q: { text: string; yes: string; done: (ok: boolean) => void }) => void) | null = null;
export const confirmAction = (text: string, yes: string): Promise<boolean> =>
  new Promise((done) => (openConfirm ? openConfirm({ text, yes, done }) : done(false)));

export function ConfirmHost() {
  const [q, setQ] = useState<{ text: string; yes: string; done: (ok: boolean) => void } | null>(null);
  useEffect(() => {
    openConfirm = (n) => setQ((old) => { old?.done(false); return n; });
    return () => { openConfirm = null; };
  }, []);
  if (!q) return null;
  const close = (ok: boolean) => { q.done(ok); setQ(null); };
  return (
    <Modal title="Are you sure?" onClose={() => close(false)}>
      <p style={{ whiteSpace: "pre-line" }}>{q.text}</p>
      <div className="row" style={{ justifyContent: "flex-end" }}>
        <button className="btn" onClick={() => close(false)}>Cancel</button>
        <button className="btn danger" onClick={() => close(true)}>{q.yes}</button>
      </div>
    </Modal>
  );
}

export function KindTag({ kind }: { kind: string }) {
  return <span className={`kind ${kind}`}>{kind}</span>;
}

export function StatusDot({ status }: { status: string }) {
  const c = status === "ACTIVE" ? "on" : status === "DORMANT" ? "dormant" : "off";
  return <span className={`dot ${c}`} role="img" aria-label={status.toLowerCase()} title={status} />;
}

export function CognitionBadge({ c, route, model }: { c: string; route: string; model?: string | null }) {
  if (c === "L0_SCRIPTED") return <span className="badge amber" title="DEMO: plays fixed, scripted lines. It can't think, see pictures or read files.">DEMO</span>;
  if (model) return <span className="badge cyan" title={`${c}, with its own model: ${model}`} style={{ maxWidth: 130 }}><span className="ellipsis">{model}</span></span>;
  return <span className="badge cyan" title={`Model-backed (${c}) via ${route}`}>{c.split("_")[0]} · model</span>;
}

export const roomIcon = (k: string) => (k === "COMMONS" ? "💬" : k === "GUILD" ? "🧩" : k === "STORY" ? "📜" : "🧪");
