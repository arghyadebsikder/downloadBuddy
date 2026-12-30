import { create } from "zustand";
import { api, errText } from "./api";
import type { DownloadView, ProgressItem, Settings } from "./types";

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  message: string;
  action?: { label: string; run: () => void };
}

export type Filter = "all" | "downloading" | "queued" | "completed" | "attention" | `cat:${string}`;

export const matches = (v: DownloadView, f: Filter) => {
  switch (f) {
    case "all": return true;
    case "downloading": return v.state === "probing" || v.state === "downloading" || v.state === "verifying";
    case "queued": return v.state === "queued" || v.state === "waiting";
    case "completed": return v.state === "completed";
    case "attention": return v.state === "failed" || v.state === "linkExpired";
    default: return v.category === f.slice(4);
  }
};

/** The search box: matches the file name or the link. */
export const matchesQuery = (v: DownloadView, q: string) => {
  const t = q.trim().toLowerCase();
  return !t || v.fileName.toLowerCase().includes(t) || v.url.toLowerCase().includes(t);
};

interface S {
  items: Record<string, DownloadView>;
  filter: Filter;
  query: string;
  setQuery(q: string): void;
  clearCompleted(): Promise<void>;
  selection: Set<string>;
  anchor: string | null;
  settings: Settings | null;
  online: boolean;
  toasts: Toast[];
  init(): Promise<void>;
  onAdded(v: DownloadView): void;
  onState(v: DownloadView): void;
  onProgress(p: ProgressItem[]): void;
  onVerify(id: string, progress: number): void;
  onRemoved(id: string): void;
  setFilter(f: Filter): void;
  visible(): string[];
  select(id: string, mode: "one" | "toggle" | "range"): void;
  selectAll(): void;
  clearSelection(): void;
  toast(kind: Toast["kind"], message: string, action?: Toast["action"]): void;
  dismiss(id: number): void;
  pause(ids: string[]): Promise<void>;
  resume(ids: string[]): Promise<void>;
  remove(ids: string[], deleteFile: boolean): Promise<void>;
  stopSeeding(ids: string[]): Promise<void>;
  saveSettings(s: Settings): Promise<void>;
  setSpeedLimit(rate: number | null): Promise<void>;
}

let toastId = 1;

export const applyTheme = (t: Settings["theme"]) => {
  if (t === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = t;
};

/** Newest first, except the queue view which is in start order. */
export const sortFor = (items: DownloadView[], f: Filter) =>
  [...items].sort(f === "queued" ? (a, b) => a.queuePos - b.queuePos : (a, b) => b.createdAt - a.createdAt || b.queuePos - a.queuePos);

export const useDownloads = create<S>((set, get) => ({
  items: {},
  filter: "all",
  query: "",
  setQuery: (query) => set({ query, selection: new Set() }),
  async clearCompleted() {
    const ids = Object.values(get().items).filter((v) => v.state === "completed" && !v.seeding).map((v) => v.id);
    if (!ids.length) return get().toast("info", "No finished downloads to clear.");
    await api.remove(ids, false).catch((e) => get().toast("error", errText(e)));
    get().toast("success", `Cleared ${ids.length} finished ${ids.length === 1 ? "download" : "downloads"} from the list. The files are still on your disk.`);
  },
  selection: new Set(),
  anchor: null,
  settings: null,
  online: true,
  toasts: [],

  async init() {
    const [list, settings] = await Promise.all([api.list(), api.getSettings()]);
    set({ items: Object.fromEntries(list.map((v) => [v.id, v])), settings });
    applyTheme(settings.theme);
  },

  onAdded: (v) => set((s) => (s.items[v.id] ? s : { items: { ...s.items, [v.id]: v } })),

  onState: (v) =>
    set((s) => {
      const it = s.items[v.id];
      if (!it) return s;
      const live = v.state === "downloading";
      return {
        items: {
          ...s.items,
          [v.id]: { ...v, speed: live ? it.speed : 0, etaSecs: live ? it.etaSecs : null, downloaded: v.state === "completed" ? (v.size ?? v.downloaded) : Math.max(v.downloaded, live ? it.downloaded : 0) },
        },
      };
    }),

  onProgress: (batch) =>
    set((s) => {
      const items = { ...s.items };
      for (const p of batch) {
        if (!items[p.id]) continue;
        const { stage, size, ...rest } = p;
        items[p.id] = { ...items[p.id], ...rest, ...(size != null ? { size } : {}), stage: stage ?? null };
      }
      return { items };
    }),

  onVerify: (id, progress) => set((s) => (s.items[id] ? { items: { ...s.items, [id]: { ...s.items[id], verifyProgress: progress } } } : s)),

  onRemoved: (id) =>
    set((s) => {
      const { [id]: _gone, ...items } = s.items;
      const selection = new Set(s.selection);
      selection.delete(id);
      return { items, selection };
    }),

  setFilter: (filter) => set({ filter, selection: new Set(), anchor: null }),
  visible: () => {
    const { items, filter, query } = get();
    return sortFor(Object.values(items).filter((v) => matches(v, filter) && matchesQuery(v, query)), filter).map((v) => v.id);
  },

  select(id, mode) {
    const { selection, anchor } = get();
    const order = get().visible();
    if (mode === "toggle") {
      const n = new Set(selection);
      n.has(id) ? n.delete(id) : n.add(id);
      set({ selection: n, anchor: id });
    } else if (mode === "range" && anchor) {
      const [a, b] = [order.indexOf(anchor), order.indexOf(id)];
      set({ selection: new Set(order.slice(Math.min(a, b), Math.max(a, b) + 1)) });
    } else set({ selection: new Set([id]), anchor: id });
  },
  selectAll: () => set({ selection: new Set(get().visible()) }),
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
  async stopSeeding(ids) {
    await api.stopSeeding(ids).catch((e) => get().toast("error", errText(e)));
  },
  async saveSettings(s) {
    const saved = await api.setSettings(s);
    set({ settings: saved });
    applyTheme(saved.theme);
  },
  async setSpeedLimit(rate) {
    try {
      set({ settings: await api.setSpeedLimit(null, rate) });
    } catch (e) {
      get().toast("error", errText(e));
    }
  },
}));
