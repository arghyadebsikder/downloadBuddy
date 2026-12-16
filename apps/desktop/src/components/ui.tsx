import clsx from "clsx";
import { AlertCircle, ArrowDown, CheckCircle2, Clock, Hourglass, Link2Off, Loader2, Pause, ShieldCheck } from "lucide-react";
import { useEffect, useRef, type ReactNode } from "react";
import { useDownloads } from "../store";
import type { State } from "../types";

type BtnProps = React.ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "primary" | "secondary" | "ghost" | "danger";
  icon?: ReactNode;
  loading?: boolean;
};

export function Button({ variant = "secondary", icon, loading, children, className, ...p }: BtnProps) {
  return (
    <button {...p} disabled={p.disabled || loading} className={clsx("btn", variant, className)}>
      {loading ? <Loader2 size={16} className="spin" /> : icon}
      {children}
    </button>
  );
}

/** Icon-only button; the label is both tooltip and aria-label. */
export function IconButton({ icon, label, ...p }: Omit<BtnProps, "children"> & { icon: ReactNode; label: string }) {
  return <Button {...p} icon={icon} title={label} aria-label={label} className={clsx("icon", "ghost", p.className)} />;
}

const COLOR: Record<State, string> = {
  queued: "var(--st-idle)",
  probing: "var(--st-idle)",
  downloading: "var(--st-active)",
  verifying: "var(--st-process)",
  waiting: "var(--st-wait)",
  linkExpired: "var(--st-wait)",
  paused: "var(--st-wait)",
  completed: "var(--st-done)",
  failed: "var(--st-error)",
};
const BAR: Record<State, string> = { ...COLOR, paused: "var(--bar-wait)" };
const LABEL: Record<State, string> = { queued: "Queued", probing: "Connecting…", downloading: "Downloading", verifying: "Verifying", waiting: "Waiting", linkExpired: "Link expired", paused: "Paused", completed: "Done", failed: "Failed" };
const ICON: Record<State, ReactNode> = {
  queued: <Clock size={14} />,
  probing: <Loader2 size={14} className="spin" />,
  downloading: <ArrowDown size={14} />,
  verifying: <ShieldCheck size={14} />,
  waiting: <Hourglass size={14} />,
  linkExpired: <Link2Off size={14} />,
  paused: <Pause size={14} />,
  completed: <CheckCircle2 size={14} />,
  failed: <AlertCircle size={14} />,
};

/** Icon + text, so state never relies on colour alone. */
export function StatusBadge({ state, detail, icon }: { state: State; detail?: string; icon?: ReactNode }) {
  return (
    <span className="badge" style={{ "--c": COLOR[state] } as React.CSSProperties} title={detail}>
      {icon ?? ICON[state]}
      {detail ?? LABEL[state]}
    </span>
  );
}

export function ProgressBar({ value, state }: { value: number | null; state: State }) {
  return (
    <div className={clsx("bar", value == null && "indet")} role="progressbar" aria-valuenow={value == null ? undefined : Math.round(value * 100)} style={{ "--c": BAR[state] } as React.CSSProperties}>
      <i style={{ width: `${(value ?? 0) * 100}%` }} />
    </div>
  );
}

export function Dialog({ title, children, actions, onClose }: { title: string; children: ReactNode; actions: ReactNode; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    ref.current?.querySelector<HTMLElement>("input, select, button, textarea")?.focus();
    return () => prev?.focus?.();
  }, []);
  useEffect(() => {
    const esc = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [onClose]);
  const onKey = (e: React.KeyboardEvent) => {
    if (e.key !== "Tab") return;
    const f = ref.current!.querySelectorAll<HTMLElement>("input, select, textarea, button:not(:disabled)");
    const [first, last] = [f[0], f[f.length - 1]];
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  };
  return (
    <div className="overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="dialog" role="dialog" aria-modal="true" aria-label={title} ref={ref} onKeyDown={onKey}>
        <h1>{title}</h1>
        {children}
        <div className="actions">{actions}</div>
      </div>
    </div>
  );
}

function ToastItem({ id, kind, message, action }: ReturnType<typeof useDownloads.getState>["toasts"][number]) {
  const dismiss = useDownloads((s) => s.dismiss);
  const timer = useRef<number>(0);
  const start = () => { timer.current = window.setTimeout(() => dismiss(id), 5000); };
  useEffect(() => { start(); return () => clearTimeout(timer.current); }, []);
  return (
    <div className={clsx("toast", kind)} onMouseEnter={() => clearTimeout(timer.current)} onMouseLeave={start} role="status">
      <span>{message}</span>
      {action && <Button variant="ghost" onClick={() => { action.run(); dismiss(id); }}>{action.label}</Button>}
    </div>
  );
}

export function Toasts() {
  const toasts = useDownloads((s) => s.toasts);
  return <div className="toasts">{toasts.map((t) => <ToastItem key={t.id} {...t} />)}</div>;
}

export function EmptyState({ icon, title, hint }: { icon: ReactNode; title: string; hint: string }) {
  return (
    <div className="empty">
      {icon}
      <h2>{title}</h2>
      <p>{hint}</p>
    </div>
  );
}

export function ContextMenu({ x, y, items, onClose }: { x: number; y: number; items: { label: string; run: () => void; danger?: boolean }[]; onClose: () => void }) {
  useEffect(() => {
    const close = () => onClose();
    window.addEventListener("click", close);
    window.addEventListener("blur", close);
    return () => { window.removeEventListener("click", close); window.removeEventListener("blur", close); };
  }, [onClose]);
  return (
    <div className="menu" style={{ left: Math.min(x, window.innerWidth - 200), top: Math.min(y, window.innerHeight - items.length * 34 - 16) }}>
      {items.map((i) => <button key={i.label} className={i.danger ? "danger" : ""} onClick={i.run}>{i.label}</button>)}
    </div>
  );
}
