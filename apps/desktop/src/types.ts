export type State = "queued" | "probing" | "downloading" | "verifying" | "waiting" | "linkExpired" | "paused" | "completed" | "failed";
export type WaitReason = "retry" | "network" | "diskSpace";
export type Category = "video" | "music" | "documents" | "compressed" | "programs" | "images" | "other";

export interface ErrorInfo {
  code: string;
  message: string;
}

export interface DownloadView {
  id: string;
  url: string;
  fileName: string;
  dir: string;
  category: Category;
  size: number | null;
  downloaded: number;
  speed: number;
  etaSecs: number | null;
  state: State;
  error: ErrorInfo | null;
  waitReason: WaitReason | null;
  attempt: number;
  retryAt: number | null;
  verifyProgress: number | null;
  connectionsActive: number;
  resumable: boolean;
  speedLimit: number | null;
  queuePos: number;
  createdAt: number;
  completedAt: number | null;
  source: string | null;
}

export interface ProgressItem {
  id: string;
  downloaded: number;
  speed: number;
  etaSecs: number | null;
  connectionsActive: number;
}

export interface Segment {
  start: number;
  end: number;
  done: number;
  active: boolean;
}

export interface LogLine {
  ts: number;
  level: string;
  message: string;
}

export interface DownloadDetails {
  view: DownloadView;
  finalUrl: string | null;
  etag: string | null;
  lastModified: string | null;
  mime: string | null;
  checksumExpected: string | null;
  checksumActual: string | null;
  segments: Segment[];
  log: LogLine[];
}

export type RefreshOutcome = { result: "accepted" } | { result: "mismatch"; reason: string };

export interface ProbeInfo {
  finalUrl: string;
  size: number | null;
  ranges: boolean;
  suggestedName: string;
  baseName: string;
}

export interface Settings {
  downloadDir: string;
  maxConnections: number;
  maxActive: number;
  minSegment: number;
  userAgent: string;
  theme: "system" | "light" | "dark";
  closeToTray: boolean;
  autoResume: boolean;
  keepAwake: boolean;
  verifyFiles: boolean;
  retryAttempts: number;
  connectTimeoutS: number;
  readTimeoutS: number;
  speedLimit: number | null;
  categoryFolders: boolean;
  askBeforeCaptured: boolean;
  captureExtensions: string[];
  captureMinSize: number;
  captureExcludedSites: string[];
  capturePrivate: boolean;
}

/** A download the browser extension asked us to add. */
export interface RequestContext {
  url: string;
  finalUrl?: string | null;
  referrer?: string | null;
  fileName?: string | null;
  mime?: string | null;
  size?: number | null;
  cookies?: string | null;
  userAgent: string;
  incognito: boolean;
  browser: string;
}

export interface PageLink {
  url: string;
  text: string;
}

export interface AddBatch {
  links: PageLink[];
  referrer?: string | null;
  cookies?: string | null;
  userAgent: string;
  browser: string;
}

export interface BrowserRow {
  id: string;
  name: string;
  installed: boolean;
  registered: boolean;
  sandboxed: boolean;
  extensionSeen: boolean;
}

export interface AddRequest {
  url: string;
  dir?: string;
  fileName?: string;
  connections?: number;
  start: boolean;
  startNow?: boolean;
  checksum?: string;
  headers?: [string, string][];
  source?: string;
}
