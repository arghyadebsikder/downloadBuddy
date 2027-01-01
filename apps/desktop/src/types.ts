export type State = "queued" | "probing" | "downloading" | "verifying" | "waiting" | "linkExpired" | "paused" | "completed" | "failed";
export type WaitReason = "retry" | "network" | "diskSpace" | "constraint";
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
  kind: "http" | "stream" | "media" | "torrent";
  stage: string | null;
  thumbnail: string | null;
  live: boolean;
  /** Present only while a finished torrent is still uploading. */
  seeding?: Seeding;
  /** Content URI of the published file (Android). */
  location?: string;
}

export interface Seeding {
  uploaded: number;
  ratio: number;
  upSpeed: number;
  peers: number;
}

export interface ProgressItem {
  id: string;
  downloaded: number;
  size?: number;
  stage?: string;
  speed: number;
  etaSecs: number | null;
  connectionsActive: number;
  seeding?: Seeding;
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
  mime: string | null;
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
  settingsVersion: number;
  categoryFolders: boolean;
  /** One switch for the window before every download (browser captures, video grabs, links added here). */
  askBeforeDownload: boolean;
  showFinishedWindow: boolean;
  finishedSound: boolean;
  clipboardWatch: boolean;
  proxyMode: "system" | "none" | "manual";
  proxyUrl: string;
  captureExtensions: string[];
  captureMinSize: number;
  captureExcludedSites: string[];
  capturePrivate: boolean;
  mediaQuality: Preset;
  mediaContainer: "mp4" | "mkv" | "webm";
  mediaSubs: boolean;
  mediaCookies: boolean;
  ytdlpAutoUpdate: boolean;
  torrentRatio: number;
  torrentDht: boolean;
  /** 0 = no time limit. */
  torrentSeedMinutes: number;
  schedules: Schedule[];
  startWithSystem: boolean;
  checkUpdates: boolean;
}

/** A newer release than the version that is running. */
export interface UpdateInfo {
  version: string;
  current: string;
}

export type FinishAction = "nothing" | "quit" | "sleep" | "shutdown";

export interface Schedule {
  enabled: boolean;
  /** "HH:MM" */
  start: string;
  stop: string | null;
  /** 0 = Monday */
  days: number[];
  onFinish: FinishAction;
}

export interface TorrentInfo {
  name: string;
  infoHash: string;
  files: { index: number; path: string; size: number }[];
  total: number;
  torrentPath: string;
}

export type Preset = "best" | "p4320" | "p2160" | "p1440" | "p1080" | "p720" | "p480" | "p360" | "p240" | "p144" | "audioMp3" | "audioM4a";

/** One line of a video's quality list: a resolution or an audio format, and about how big it is. */
export interface Quality {
  preset: Preset;
  height: number | null;
  size: number | null;
}

export interface FormatInfo {
  id: string;
  ext: string;
  height: number | null;
  fps: number | null;
  vcodec: string | null;
  acodec: string | null;
  tbr: number | null;
  size: number | null;
  note: string;
  channels?: number | null;
}

export interface MediaInfo {
  id: string;
  title: string;
  uploader: string | null;
  duration: number | null;
  thumbnail: string | null;
  live: boolean;
  formats: FormatInfo[];
  heights: number[];
  hasAudio: boolean;
  /** Best, each smaller resolution the video has, then the audio choices. */
  qualities?: Quality[];
  subtitles: string[];
  url: string;
  drm: boolean;
  playlistUrl: string | null;
}

export interface PlaylistEntry {
  id: string;
  url: string;
  title: string;
  duration: number | null;
}

export interface PlaylistInfo {
  title: string;
  url: string;
  entries: PlaylistEntry[];
}

export interface StreamInfo {
  format: "hls" | "dash";
  heights: number[];
  hasAudioOnly: boolean;
  live: boolean;
  duration: number | null;
}

export type Resolution =
  | { kind: "direct" }
  | ({ kind: "stream" } & StreamInfo)
  | ({ kind: "media" } & MediaInfo)
  | ({ kind: "playlist" } & PlaylistInfo)
  | { kind: "protected" }
  | { kind: "unsupported" }
  | { kind: "needsSignIn" }
  | { kind: "toolsMissing"; tool: string };

export interface MediaSpec {
  preset: Preset;
  formatId?: string | null;
  container: string;
  subs: boolean;
  subLangs: string;
  title?: string | null;
  thumbnail?: string | null;
  live: boolean;
}

export interface StreamSpec {
  height?: number | null;
  audioOnly: boolean;
  title?: string | null;
}

export interface ToolStatus {
  tool: "yt-dlp" | "ffmpeg" | "deno";
  installed: boolean;
  managed: boolean;
  version: string | null;
  path: string | null;
  downloadable: boolean;
}

/** A page that is one video, another page of a video site, or anything else (files included). */
export type LinkClass = "video" | "videoSite" | "other";

/** What a site says about a link before the full lookup: any part may be missing. */
export interface Preview {
  title: string | null;
  uploader: string | null;
  thumbnail: string | null;
}

/** A video the browser extension (or the Add dialog) wants to download. */
export interface MediaInit {
  url: string;
  title?: string;
  headers?: [string, string][];
  source?: string;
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
  /** The name is taken: delete the old file and use it. */
  replaceExisting?: boolean;
}

/** One line of the window that opens when downloads finish. */
export interface Finished {
  id: string;
  fileName: string;
  size: number | null;
  dir: string;
  seconds: number;
  ok: boolean;
  error: string | null;
}
