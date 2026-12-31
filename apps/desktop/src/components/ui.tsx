import clsx from "clsx";
import { Check, Loader2, TriangleAlert } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import { useDownloads } from "../store";

type BtnProps = React.ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "primary" | "secondary" | "ghost" | "danger";
  icon?: ReactNode;
  loading?: boolean;
};

/** Enter in a field. The key stops here: it would otherwise press whatever button gets the focus next. */
export const onEnter = (run: () => void) => (e: React.KeyboardEvent) => {
  if (e.key !== "Enter") return;
  e.preventDefault();
  run();
};

export function Button({ variant = "secondary", icon, loading, children, className, ...p }: BtnProps) {
  return (
    <button type="button" {...p} disabled={p.disabled || loading} className={clsx("btn", variant, className)}>
      {loading ? <Loader2 size={16} className="spin" aria-hidden /> : icon}
      {children}
    </button>
  );
}

/** Icon-only button; the label is both tooltip and aria-label. */
export function IconButton({ icon, label, ...p }: Omit<BtnProps, "children"> & { icon: ReactNode; label: string }) {
  return <Button title={label} aria-label={label} {...p} icon={icon} className={clsx("icon", "ghost", p.className)} />;
}

const FOCUSABLE = "input, select, textarea, button:not(:disabled), summary";

/** What Tab stops at, in order: one radio of each group (the ticked one), nothing inside a closed "details". */
function tabStops(root: HTMLElement) {
  const all = [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => !el.matches(":disabled") && (el.tagName === "SUMMARY" || !el.closest("details:not([open])")));
  return all.filter((el) => {
    if (!(el instanceof HTMLInputElement) || el.type !== "radio" || el.checked) return true;
    const group = all.filter((o): o is HTMLInputElement => o instanceof HTMLInputElement && o.type === "radio" && o.name === el.name);
    return group[0] === el && !group.some((r) => r.checked);
  });
}

interface DialogProps {
  title?: string;
  /** The dialog's name for screen readers, when its head isn't just the title. */
  label?: string;
  /** Drawn instead of the title. */
  head?: ReactNode;
  children?: ReactNode;
  /** Stays put above the buttons while the middle scrolls. */
  foot?: ReactNode;
  actions: ReactNode;
  wide?: boolean;
  onClose: () => void;
}

export function Dialog({ title, label, head, children, foot, actions, wide, onClose }: DialogProps) {
  const ref = useRef<HTMLDivElement>(null);
  /** Windows can stack: the keyboard belongs to the one drawn on top. */
  const onTop = () => {
    const open = document.querySelectorAll(".overlay");
    return open[open.length - 1] === ref.current?.parentElement;
  };
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    if (onTop()) (ref.current?.querySelector<HTMLElement>("[data-autofocus]") ?? ref.current?.querySelector<HTMLElement>(FOCUSABLE))?.focus();
    return () => prev?.focus?.();
  }, []);
  // A window that changes what it shows can take away what had the focus, and closing the window above
  // hands it to the page behind: the keyboard comes back into the window on top.
  useEffect(() => {
    if (onTop() && !ref.current?.contains(document.activeElement)) (ref.current?.querySelector<HTMLElement>("[data-autofocus]") ?? ref.current)?.focus({ preventScroll: true });
  });
  useEffect(() => {
    // Escape closes the window on top, not every window that is open.
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || !onTop()) return;
      e.preventDefault();
      onClose();
    };
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [onClose]);
  const onKey = (e: React.KeyboardEvent) => {
    if (e.key !== "Tab") return;
    const f = tabStops(ref.current!);
    const at = document.activeElement;
    if (e.shiftKey && (at === f[0] || at === ref.current)) { e.preventDefault(); f[f.length - 1]?.focus(); }
    else if (!e.shiftKey && at === f[f.length - 1]) { e.preventDefault(); f[0]?.focus(); }
  };
  return (
    // Not on the second press of a double click, whose first one opened the window.
    <div className="overlay" onMouseDown={(e) => e.target === e.currentTarget && e.detail < 2 && onClose()}>
      <div className={clsx("dialog", wide && "wide")} role="dialog" aria-modal="true" aria-label={label ?? title} ref={ref} tabIndex={-1} onKeyDown={onKey}>
        {head ?? <h1>{title}</h1>}
        {children != null && <div className="dialog-body">{children}</div>}
        {foot}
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
      {kind === "error" && <TriangleAlert size={16} aria-hidden />}
      <span>{message}</span>
      {action && <Button onClick={() => { action.run(); dismiss(id); }}>{action.label}</Button>}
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
      <span className="art" aria-hidden>{icon}</span>
      <h2>{title}</h2>
      <p>{hint}</p>
    </div>
  );
}

export interface MenuItem {
  label: string;
  run: () => void;
  danger?: boolean;
  /** The current choice. */
  checked?: boolean;
}

export function ContextMenu({ x, y, items, onClose }: { x: number; y: number; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const close = () => onClose();
    // A press anywhere else, seen before its target can keep it to itself (the row buttons do).
    const outside = (e: Event) => { if (!ref.current?.contains(e.target as Node)) onClose(); };
    window.addEventListener("mousedown", outside, true);
    window.addEventListener("click", close);
    window.addEventListener("blur", close);
    return () => { window.removeEventListener("mousedown", outside, true); window.removeEventListener("click", close); window.removeEventListener("blur", close); };
  }, [onClose]);
  // Below the pointer, or above it where there is no room: never slid under it.
  useLayoutEffect(() => {
    const el = ref.current!;
    el.style.left = `${Math.max(8, Math.min(x, window.innerWidth - el.offsetWidth - 8))}px`;
    el.style.top = `${Math.max(8, y + el.offsetHeight > window.innerHeight - 8 ? y - el.offsetHeight : y)}px`;
  }, [x, y, items.length]);
  // The keyboard goes into the menu, and back where it was afterwards.
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    ref.current?.querySelector("button")?.focus({ preventScroll: true });
    return () => { if (!document.activeElement || document.activeElement === document.body) prev?.focus?.({ preventScroll: true }); };
  }, []);
  const onKey = (e: React.KeyboardEvent) => {
    const all = [...ref.current!.querySelectorAll("button")];
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const to = e.key === "ArrowDown" ? at + 1 : e.key === "ArrowUp" ? at - 1 : e.key === "Home" ? 0 : e.key === "End" ? all.length - 1 : null;
    // Keys stay in the menu: Escape must not also clear the selection behind it.
    e.stopPropagation();
    if (to != null) { e.preventDefault(); all[(to + all.length) % all.length]?.focus(); }
    else if (e.key === "Escape" || e.key === "Tab") { e.preventDefault(); onClose(); }
  };
  return (
    <div className="menu" ref={ref} onKeyDown={onKey}>
      {items.map((i) => (
        // The second click of a double click (on "More", say) is not a choice.
        <button type="button" key={i.label} className={i.danger ? "danger" : ""} aria-pressed={i.checked} onClick={(e) => e.detail < 2 && i.run()}>
          {i.label}{i.checked && <Check size={16} aria-hidden />}
        </button>
      ))}
    </div>
  );
}
