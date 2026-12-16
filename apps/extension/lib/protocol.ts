export const NATIVE_HOST = "com.downloadbuddy.host";
export const PROTOCOL = 1;
/** The `wxt build -b mobile` target (Chromium browsers on Android): HTTP bridge instead of native messaging. */
export const MOBILE = import.meta.env.BROWSER === "mobile";

/** Opens the Android app's Add sheet. Only the link travels, never cookies. */
export const intentLink = (url?: string) =>
  `intent://add${url ? `?url=${encodeURIComponent(url)}` : ""}#Intent;scheme=downloadbuddy;package=com.downloadbuddy.android;end`;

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
  /** Hand clicked magnet links to the app. */
  captureMagnets: boolean;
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
  captureMagnets: true,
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

export type Connection = "connecting" | "connected" | "app-not-running" | "not-installed" | "version-mismatch" | "not-paired";

/** What the rest of the extension needs from the app, however it is reached. */
export interface App {
  connection: Connection;
  appVersion?: string;
  status: Status;
  onChange: () => void;
  onPush: (kind: string, payload: any) => void;
  start(): void;
  hello(): Promise<Reply>;
  request(type: string, payload: unknown, timeoutMs?: number): Promise<Reply>;
  /** Bridge only: HTTP has no push, so status is asked for while the popup is open. */
  poll?(): Promise<void>;
  /** Bridge only. Returns what went wrong, or "". */
  pair?(code: string): Promise<string>;
}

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
