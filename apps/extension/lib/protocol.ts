export const NATIVE_HOST = "com.downloadbuddy.host";
export const PROTOCOL = 1;

export interface RequestContext {
  url: string;
  finalUrl?: string;
  referrer?: string;
  fileName?: string;
  mime?: string;
  size?: number;
  cookies?: string;
  userAgent: string;
  incognito: boolean;
  browser: string;
}

export interface Settings {
  captureEnabled: boolean;
  /** Epoch ms until which capture is paused (the popup's "pause for an hour"). */
  pausedUntil: number | null;
  extensions: string[];
  minSizeBytes: number;
  excludedSites: string[];
  capturePrivate: boolean;
  /** Show a Download button on videos. */
  showOverlay: boolean;
}

export const DEFAULT_SETTINGS: Settings = {
  captureEnabled: true,
  pausedUntil: null,
  extensions: ["zip", "rar", "7z", "iso", "exe", "msi", "dmg", "pkg", "deb", "rpm", "apk", "mp4", "mkv", "mp3", "flac", "pdf", "torrent"],
  minSizeBytes: 1_048_576,
  excludedSites: [],
  capturePrivate: false,
  showOverlay: true,
};

export interface Reply {
  v: number;
  re: string;
  ok: boolean;
  payload?: any;
  error?: { code: string; message: string };
}

export interface ActiveDownload {
  id: string;
  fileName: string;
  progress: number;
  speed: number;
  state: string;
}

export interface Status {
  active: ActiveDownload[];
  totalSpeed: number;
}

export type Connection = "connecting" | "connected" | "app-not-running" | "not-installed" | "version-mismatch";

export interface VideosState {
  pageUrl: string;
  title: string;
  streams: { url: string; kind: "hls" | "dash" }[];
}

export interface PopupState {
  connection: Connection;
  settings: Settings;
  status: Status;
  appVersion?: string;
  browser: string;
}
