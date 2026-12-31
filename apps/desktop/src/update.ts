import { create } from "zustand";
import { api, errText, onUpdateProgress } from "./api";
import type { UpdateInfo } from "./types";

interface U {
  info: UpdateInfo | null;
  /** "Later" was pressed for this version. */
  later: string | null;
  installing: boolean;
  percent: number | null;
  error: string;
  /** Asks GitHub for a newer release. Rejects when it can't be asked. */
  check(): Promise<UpdateInfo | null>;
  install(): Promise<void>;
  postpone(): void;
}

export const useUpdate = create<U>((set, get) => ({
  info: null,
  later: null,
  installing: false,
  percent: null,
  error: "",

  async check() {
    if (get().installing) return get().info;
    const info = await api.checkUpdate();
    set({ info, error: "" });
    return info;
  },

  async install() {
    set({ installing: true, percent: null, error: "" });
    let stop: (() => void) | undefined;
    try {
      stop = await onUpdateProgress((e) => set({ percent: e.total ? Math.min(100, Math.floor((e.done * 100) / e.total)) : null }));
      await api.installUpdate(); // the app restarts
    } catch (e) {
      set({ installing: false, error: errText(e) });
    } finally {
      stop?.();
    }
  },

  postpone: () => set((s) => ({ later: s.info?.version ?? null })),
}));
