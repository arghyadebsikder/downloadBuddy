import type { Settings } from "./protocol";

/** The parts of a browser download item that the rules look at. */
export interface Candidate {
  url: string;
  finalUrl?: string;
  filename?: string;
  mime?: string;
  fileSize?: number;
  incognito?: boolean;
  byExtension?: boolean;
}

export const extensionOf = (name: string) => {
  const base = name.split(/[\\/]/).pop() ?? "";
  const dot = base.lastIndexOf(".");
  return dot > 0 ? base.slice(dot + 1).toLowerCase() : "";
};

function pathOf(url: string): string {
  try {
    return decodeURIComponent(new URL(url).pathname);
  } catch {
    return "";
  }
}

/** `*.example.com` also matches `example.com`; a bare host matches itself and its subdomains. */
export function siteMatches(host: string, pattern: string): boolean {
  const p = pattern.trim().toLowerCase().replace(/^\*\./, "");
  const h = host.toLowerCase();
  return !!p && (h === p || h.endsWith("." + p));
}

/** Extensions that are web pages, never files worth capturing by size. */
const PAGES = new Set(["html", "htm", "xhtml", "php", "asp", "aspx", "jsp"]);

export const isWebUrl = (u: string) => /^https?:\/\//i.test(u);

/** Should this browser download go to Download Buddy? Cheap checks only: the app makes the final call. */
export function shouldCapture(c: Candidate, s: Settings, now = Date.now()): boolean {
  if (!s.captureEnabled || (s.pausedUntil != null && now < s.pausedUntil)) return false;
  if (c.byExtension) return false;
  if (c.incognito && !s.capturePrivate) return false;
  const url = c.finalUrl || c.url;
  if (!isWebUrl(url)) return false; // blob:, data:, file: stay with the browser
  let host = "";
  try {
    host = new URL(url).hostname;
  } catch {
    return false;
  }
  if (s.excludedSites.some((p) => siteMatches(host, p))) return false;
  const ext = extensionOf(c.filename ?? "") || extensionOf(pathOf(url));
  // Torrent files are tiny and only useful in the app: size and the type list don't apply.
  if (ext === "torrent" || /^application\/x-bittorrent/i.test(c.mime ?? "")) return true;
  if (ext && s.extensions.includes(ext)) return true;
  if (PAGES.has(ext) || s.minSizeBytes <= 0) return false;
  // Firefox (and chunked replies) don't know the size yet: the app checks it and decides.
  const size = c.fileSize ?? -1;
  if (size < 0) return !/^(text\/html|application\/xhtml)/i.test(c.mime ?? "");
  return size >= s.minSizeBytes;
}

export const isMagnet = (u: string) => /^magnet:\?/i.test(u);

/** Should a magnet link clicked on this site go to the app? */
export function takesMagnets(host: string, s: Settings, incognito: boolean, now = Date.now()): boolean {
  if (!s.captureMagnets || !s.captureEnabled || (s.pausedUntil != null && now < s.pausedUntil)) return false;
  if (incognito && !s.capturePrivate) return false;
  return !s.excludedSites.some((p) => siteMatches(host, p));
}

export interface CookieLike {
  name: string;
  value: string;
  path?: string;
}

/** Cookie header the way a browser builds it: longest path first. */
export function cookieHeader(cookies: CookieLike[]): string {
  return [...cookies]
    .sort((a, b) => (b.path?.length ?? 0) - (a.path?.length ?? 0))
    .map((c) => `${c.name}=${c.value}`)
    .join("; ");
}

/** Chrome fills in the file name late; use it only when it is there. */
export const fileNameOf = (filename?: string) => (filename ? filename.split(/[\\/]/).pop() : undefined) || undefined;
