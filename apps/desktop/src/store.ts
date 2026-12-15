import { create } from "zustand";
import { api, errText } from "./api";
import type { DownloadView, ProgressItem, Settings, StateEvent } from "./types";

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  message: string;
  action?: { label: string; run: () => void };
}

interface S {
  items: Record<string, DownloadView>;
  order: string[]; // newest first
  selection: Set<string>;
  anchor: string | null;
  settings: Settings | null;
  toasts: Toast[];
  init(): Promise<void>;
  onAdded(v: DownloadView): void;
  onState(e: StateEvent): void;
  onProgress(p: ProgressItem[]): void;
  onRemoved(id: string): void;
  select(id: string, mode: "one" | "toggle" | "range"): void;
  selectAll(): void;
  clearSelection(): void;
  toast(kind: Toast["kind"], message: string, action?: Toast["action"]): void;
  dismiss(id: number): void;
  pause(ids: string[]): Promise<void>;
  resume(ids: string[]): Promise<void>;
  remove(ids: string[], deleteFile: boolean): Promise<void>;
  saveSettings(s: Settings): Promise<void>;
}

let toastId = 1;

export const applyTheme = (t: Settings["theme"]) => {
  if (t === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = t;
};

export const useDownloads = create<S>((set, get) => ({
  items: {},
  order: [],
  selection: new Set(),
  anchor: null,
  settings: null,
  toasts: [],

  async init() {
    const [list, settings] = await Promise.all([api.list(), api.getSettings()]);
    const sorted = [...list].sort((a, b) => b.createdAt - a.createdAt);
    set({ items: Object.fromEntries(sorted.map((v) => [v.id, v])), order: sorted.map((v) => v.id), settings });
    applyTheme(settings.theme);
  },

  onAdded: (v) => set((s) => (s.items[v.id] ? s : { items: { ...s.items, [v.id]: v }, order: [v.id, ...s.order] })),

  onState: (e) =>
    set((s) => {
      const it = s.items[e.id];
      if (!it) return s;
      const done = e.state === "completed";
      const next: DownloadView = {
        ...it,
        state: e.state,
        error: e.error,
        fileName: e.fileName || it.fileName,
        size: e.size ?? it.size,
        speed: e.state === "downloading" ? it.speed : 0,
        etaSecs: e.state === "downloading" ? it.etaSecs : null,
        connectionsActive: e.state === "downloading" ? it.connectionsActive : 0,
        completedAt: done ? Date.now() / 1000 : it.completedAt,
        downloaded: done ? (e.size ?? it.size ?? it.downloaded) : it.downloaded,
      };
      return { items: { ...s.items, [e.id]: next } };
    }),

  onProgress: (batch) =>
    set((s) => {
      const items = { ...s.items };
      for (const p of batch) if (items[p.id]) items[p.id] = { ...items[p.id], ...p };
      return { items };
    }),

  onRemoved: (id) =>
    set((s) => {
      const { [id]: _gone, ...items } = s.items;
      const selection = new Set(s.selection);
      selection.delete(id);
      return { items, order: s.order.filter((i) => i !== id), selection };
    }),

  select(id, mode) {
    const { order, selection, anchor } = get();
    if (mode === "toggle") {
      const n = new Set(selection);
      n.has(id) ? n.delete(id) : n.add(id);
      set({ selection: n, anchor: id });
    } else if (mode === "range" && anchor) {
      const [a, b] = [order.indexOf(anchor), order.indexOf(id)];
      set({ selection: new Set(order.slice(Math.min(a, b), Math.max(a, b) + 1)) });
    } else set({ selection: new Set([id]), anchor: id });
  },
  selectAll: () => set((s) => ({ selection: new Set(s.order) })),
  clearSelection: () => set({ selection: new Set() }),

  toast(kind, message, action) {
    const id = toastId++;
    set((s) => ({ toasts: [...s.toasts.slice(-2), { id, kind, message, action }] }));
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),

  async pause(ids) {
    await api.pause(ids).catch((e) => get().toast("error", errText(e)));
  },
  async resume(ids) {
    await api.resume(ids).catch((e) => get().toast("error", errText(e)));
  },
  async remove(ids, deleteFile) {
    await api.remove(ids, deleteFile).catch((e) => get().toast("error", errText(e)));
  },
  async saveSettings(s) {
    const saved = await api.setSettings(s);
    set({ settings: saved });
    applyTheme(saved.theme);
  },
}));
