import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { Finished, AddBatch, AddRequest, BrowserRow, DownloadDetails, DownloadView, LinkClass, MediaSpec, Preview, ProbeInfo, ProgressItem, RefreshOutcome, RequestContext, Resolution, Settings, StreamSpec, ToolStatus, TorrentInfo, FinishAction, UpdateInfo } from "./types";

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
  mediaResolve: (url: string, headers?: [string, string][], playlist = false) => invoke<Resolution>("media_resolve", { url, headers, playlist }),
  mediaAdd: (url: string, spec: MediaSpec, o: { headers?: [string, string][]; dir?: string; source?: string } = {}) => invoke<string>("media_add", { url, spec, ...o }),
  mediaAddPlaylist: (entries: [string, string][], spec: MediaSpec, o: { headers?: [string, string][]; dir?: string; source?: string } = {}) => invoke<string[]>("media_add_playlist", { entries, spec, ...o }),
  streamAdd: (url: string, spec: StreamSpec, o: { headers?: [string, string][]; dir?: string; source?: string } = {}) => invoke<string>("stream_add", { url, spec, ...o }),
  linkClass: (url: string) => invoke<LinkClass>("link_class", { url }),
  mediaPreview: (url: string, headers?: [string, string][]) => invoke<Preview>("media_preview", { url, headers }),
  mediaWarm: () => invoke<void>("media_warm"),
  freeSpace: (dir: string) => invoke<number | null>("free_space", { dir }),
  stopRecording: (id: string) => invoke<void>("stop_recording", { id }),
  stopSeeding: (ids: string[]) => invoke<void>("stop_seeding", { ids }),
  toolsStatus: () => invoke<ToolStatus[]>("tools_status"),
  toolsInstall: (tool: string) => invoke<ToolStatus[]>("tools_install", { tool }),
  torrentInfo: (source: string) => invoke<TorrentInfo>("torrent_info", { source }),
  torrentAdd: (info: TorrentInfo, files: number[] | null, dir?: string) => invoke<string>("torrent_add", { info, files, dir }),
  takeOpened: () => invoke<string | null>("take_opened"),
  cancelFinish: () => invoke<void>("cancel_finish"),
  finishedItems: () => invoke<Finished[]>("finished_items"),
  closeFinished: () => invoke<void>("close_finished"),
  checkUpdate: () => invoke<UpdateInfo | null>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  pickTorrentFile: async () => (await open({ filters: [{ name: "Torrent files", extensions: ["torrent"] }] })) as string | null,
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
  openMedia(r: RequestContext): void;
  captured(e: { id: string; fileName: string; browser: string; refreshed: boolean }): void;
  openTorrent(): void;
  queueFinished(e: { action: FinishAction; seconds: number }): void;
  settings(s: Settings): void;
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
    listen<RequestContext>("buddy://open-media", (e) => h.openMedia(e.payload)),
    listen("buddy://open-torrent", () => h.openTorrent()),
    listen<Settings>("buddy://settings", (e) => h.settings(e.payload)),
    listen<{ action: FinishAction; seconds: number }>("buddy://queue-finished", (e) => h.queueFinished(e.payload)),
    listen<{ id: string; fileName: string; browser: string; refreshed: boolean }>("buddy://captured", (e) => h.captured(e.payload)),
  ]);
}

/** Commands reject with { code, message }; show the message. */
export const errText = (e: unknown) =>
  typeof e === "object" && e && "message" in e ? String((e as { message: unknown }).message) : String(e);

export interface ToolEvent {
  tool: string;
  done?: number;
  total?: number | null;
  finished?: boolean;
  error?: string | null;
}

export const onUpdateProgress = (f: (e: { done: number; total: number | null }) => void) => listen<{ done: number; total: number | null }>("buddy://update", (e) => f(e.payload));

export const onToolProgress = (f: (e: ToolEvent) => void) => listen<ToolEvent>("buddy://tools", (e) => f(e.payload));
