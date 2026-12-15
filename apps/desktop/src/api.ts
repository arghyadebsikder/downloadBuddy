import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { AddRequest, DownloadView, ProbeInfo, ProgressItem, Settings, StateEvent } from "./types";

export const api = {
  probeUrl: (url: string, dir?: string) => invoke<ProbeInfo>("probe_url", { url, dir }),
  addDownload: (req: AddRequest) => invoke<string>("add_download", { req }),
  pause: (ids: string[]) => invoke<void>("pause", { ids }),
  resume: (ids: string[]) => invoke<void>("resume", { ids }),
  remove: (ids: string[], deleteFile: boolean) => invoke<void>("remove", { ids, deleteFile }),
  list: () => invoke<DownloadView[]>("list_downloads"),
  openFile: (id: string) => invoke<void>("open_file", { id }),
  showInFolder: (id: string) => invoke<void>("show_in_folder", { id }),
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (settings: Settings) => invoke<Settings>("set_settings", { settings }),
  pickFolder: async (defaultPath?: string) => (await open({ directory: true, defaultPath })) as string | null,
};

export interface Handlers {
  added(v: DownloadView): void;
  state(e: StateEvent): void;
  progress(p: ProgressItem[]): void;
  removed(id: string): void;
  trayHint(): void;
}

export async function listenAll(h: Handlers) {
  await Promise.all([
    listen<DownloadView>("buddy://added", (e) => h.added(e.payload)),
    listen<StateEvent>("buddy://state", (e) => h.state(e.payload)),
    listen<ProgressItem[]>("buddy://progress", (e) => h.progress(e.payload)),
    listen<{ id: string }>("buddy://removed", (e) => h.removed(e.payload.id)),
    listen("buddy://tray-hint", () => h.trayHint()),
  ]);
}

/** Commands reject with { code, message }; show the message. */
export const errText = (e: unknown) =>
  typeof e === "object" && e && "message" in e ? String((e as { message: unknown }).message) : String(e);
