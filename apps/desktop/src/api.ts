import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { AddBatch, AddRequest, BrowserRow, DownloadDetails, DownloadView, ProbeInfo, ProgressItem, RefreshOutcome, RequestContext, Settings } from "./types";

export const api = {
  probeUrl: (url: string, dir?: string, headers?: [string, string][]) => invoke<ProbeInfo>("probe_url", { url, dir, headers }),
  checkBrowsers: () => invoke<BrowserRow[]>("check_browsers"),
  repairIntegration: () => invoke<BrowserRow[]>("repair_integration"),
  addDownload: (req: AddRequest) => invoke<string>("add_download", { req }),
  pause: (ids: string[]) => invoke<void>("pause", { ids }),
  resume: (ids: string[]) => invoke<void>("resume", { ids }),
  startNow: (ids: string[]) => invoke<void>("start_now", { ids }),
  reorder: (ids: string[], before: string | null) => invoke<void>("reorder", { ids, before }),
  setSpeedLimit: (id: string | null, rate: number | null) => invoke<Settings>("set_speed_limit", { id, rate }),
  getDetails: (id: string) => invoke<DownloadDetails | null>("get_details", { id }),
  refreshLink: (id: string, url: string, force = false) => invoke<RefreshOutcome>("refresh_link", { id, url, force }),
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
  state(v: DownloadView): void;
  progress(p: ProgressItem[]): void;
  verify(id: string, progress: number): void;
  network(online: boolean): void;
  notice(id: string, message: string): void;
  removed(id: string): void;
  trayHint(): void;
  openAdd(r: RequestContext): void;
  selectLinks(b: AddBatch): void;
  captured(e: { id: string; fileName: string; browser: string; refreshed: boolean }): void;
}

export async function listenAll(h: Handlers) {
  await Promise.all([
    listen<DownloadView>("buddy://added", (e) => h.added(e.payload)),
    listen<DownloadView>("buddy://state", (e) => h.state(e.payload)),
    listen<ProgressItem[]>("buddy://progress", (e) => h.progress(e.payload)),
    listen<{ id: string; progress: number }>("buddy://verify", (e) => h.verify(e.payload.id, e.payload.progress)),
    listen<{ online: boolean }>("buddy://network", (e) => h.network(e.payload.online)),
    listen<{ id: string; message: string }>("buddy://notice", (e) => h.notice(e.payload.id, e.payload.message)),
    listen<{ id: string }>("buddy://removed", (e) => h.removed(e.payload.id)),
    listen("buddy://tray-hint", () => h.trayHint()),
    listen<RequestContext>("buddy://open-add", (e) => h.openAdd(e.payload)),
    listen<AddBatch>("buddy://select-links", (e) => h.selectLinks(e.payload)),
    listen<{ id: string; fileName: string; browser: string; refreshed: boolean }>("buddy://captured", (e) => h.captured(e.payload)),
  ]);
}

/** Commands reject with { code, message }; show the message. */
export const errText = (e: unknown) =>
  typeof e === "object" && e && "message" in e ? String((e as { message: unknown }).message) : String(e);
