export type State = "queued" | "probing" | "downloading" | "paused" | "completed" | "failed";

export interface ErrorInfo {
  code: string;
  message: string;
}

export interface DownloadView {
  id: string;
  url: string;
  fileName: string;
  dir: string;
  size: number | null;
  downloaded: number;
  speed: number;
  etaSecs: number | null;
  state: State;
  error: ErrorInfo | null;
  connectionsActive: number;
  resumable: boolean;
  createdAt: number;
  completedAt: number | null;
}

export interface ProgressItem {
  id: string;
  downloaded: number;
  speed: number;
  etaSecs: number | null;
  connectionsActive: number;
}

export interface StateEvent {
  id: string;
  state: State;
  error: ErrorInfo | null;
  fileName: string | null;
  size: number | null;
}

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
}

export interface AddRequest {
  url: string;
  dir?: string;
  fileName?: string;
  connections?: number;
  start: boolean;
}
