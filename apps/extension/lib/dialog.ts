import { browser } from "wxt/browser";
import { MOBILE, type DialogData, type DialogDecision } from "./protocol";

/**
 * The download window (like IDM's "Download File Info"): a small popup window that shows what is
 * about to be downloaded and waits for Start, Later or Cancel. The background page owns the data;
 * the window asks for it by id.
 */
interface Pending {
  data: DialogData;
  resolve(d: DialogDecision): void;
  windowId?: number;
  pick?: () => Promise<void>;
}

const pending = new Map<string, Pending>();
const SIZE = { file: { width: 560, height: 480 }, video: { width: 560, height: 500 } };

/** Mobile browsers have no popup windows; the download just starts. */
export const canShowDialog = () => !MOBILE && typeof browser.windows?.create === "function";

export interface DialogHandle {
  id: string;
  /** What the person decided (Cancel when the window is closed). */
  decision: Promise<DialogDecision>;
  set(patch: Partial<DialogData>): void;
  /** What "Change…" next to the folder does (the window can't open a folder picker itself). */
  onPick(fn: () => Promise<void>): void;
  /** Decide for the person (the check showed the app can't take it) and close the window. */
  finish(d: DialogDecision): void;
}

export function openDialog(initial: Omit<DialogData, "id">): DialogHandle {
  const id = crypto.randomUUID();
  let resolve!: (d: DialogDecision) => void;
  const decision = new Promise<DialogDecision>((r) => (resolve = r));
  const p: Pending = { data: { ...initial, id }, resolve };
  pending.set(id, p);
  void (async () => {
    try {
      const { width, height } = SIZE[initial.kind];
      let left: number | undefined;
      let top: number | undefined;
      try {
        const w = await browser.windows.getLastFocused();
        if (w.left != null && w.top != null && w.width && w.height) {
          left = Math.max(0, Math.round(w.left + (w.width - width) / 2));
          top = Math.max(0, Math.round(w.top + Math.min(120, (w.height - height) / 3)));
        }
      } catch {
        /* the browser picks the place */
      }
      const win = await browser.windows.create({ url: browser.runtime.getURL(`/dialog.html?id=${id}` as never), type: "popup", width, height, left, top, focused: true });
      p.windowId = win?.id;
      // Closed before we knew its id.
      if (!pending.has(id) && win?.id != null) void browser.windows.remove(win.id).catch(() => {});
    } catch {
      end(id, { action: "browser" }); // no window: the browser keeps the download
    }
  })();
  return { id, decision, set: (patch) => void Object.assign(p.data, patch), onPick: (fn) => void (p.pick = fn), finish: (d) => end(id, d) };
}

function end(id: string, d: DialogDecision) {
  const p = pending.get(id);
  if (!p) return;
  pending.delete(id);
  p.resolve(d);
  if (p.windowId != null) void browser.windows.remove(p.windowId).catch(() => {});
}

export const dialogData = (id: string) => pending.get(id)?.data ?? null;
export const decide = (id: string, d: DialogDecision) => end(id, d);
export const pickFolder = (id: string) => pending.get(id)?.pick?.() ?? Promise.resolve();

/** Closing the window with the X is Cancel. */
export function watchDialogs() {
  browser.windows?.onRemoved?.addListener((windowId) => {
    for (const [id, p] of pending) if (p.windowId === windowId) end(id, { action: "cancel" });
  });
}
