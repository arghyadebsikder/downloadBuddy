const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** Binary units, one decimal above KB, none for bytes: 812 B, 4.2 MB, 1.8 GB */
export function formatSize(n: number): string {
  let v = n, u = 0;
  while (v >= 1024 && u < UNITS.length - 1) { v /= 1024; u++; }
  return u === 0 ? `${Math.round(v)} B` : `${v.toFixed(1)} ${UNITS[u]}`;
}

export const formatSpeed = (n: number) => `${formatSize(n)}/s`;

/** Two largest units; nothing when unknown. */
export function formatEta(secs: number | null): string {
  if (secs == null) return "";
  if (secs < 60) return `${secs} s`;
  if (secs < 3600) return `${Math.floor(secs / 60)} min ${secs % 60} s`;
  if (secs < 86400) return `${Math.floor(secs / 3600)} h ${Math.floor((secs % 3600) / 60)} min`;
  return `${Math.floor(secs / 86400)} d ${Math.floor((secs % 86400) / 3600)} h`;
}

/** Relative for under 7 days, then the local date. */
export function formatWhen(ts: number | null, now = Date.now() / 1000): string {
  if (!ts) return "";
  const d = now - ts;
  if (d < 60) return "just now";
  if (d < 3600) return `${Math.floor(d / 60)} min ago`;
  if (d < 86400) return `${Math.floor(d / 3600)} h ago`;
  if (d < 2 * 86400) return "Yesterday";
  if (d < 7 * 86400) return `${Math.floor(d / 86400)} days ago`;
  return new Date(ts * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}

/** Free disk space, short: 110 GB, 8.4 GB. */
export const formatFree = (n: number) => formatSize(n).replace(/^(\d{2,})\.\d /, "$1 ");

/** "youtube.com" for a link; empty for anything that isn't a web address. */
export function hostOf(url: string): string {
  try { return new URL(url).host.replace(/^www\./, ""); } catch { return ""; }
}

export const percent = (done: number, size: number | null) =>
  size && size > 0 ? Math.min(99, Math.floor((done * 100) / size)) : null;

export const isLink = (s: string) => /^https?:\/\/\S+$/i.test(s.trim());

/**
 * A link to a YouTube video, short, live stream, playlist or channel (youtube.com, m., music.,
 * youtu.be, youtube-nocookie.com). These are never files: the video dialog opens straight away.
 */
export function isYouTube(s: string): boolean {
  let u: URL;
  try { u = new URL(s.trim()); } catch { return false; }
  if (u.protocol !== "http:" && u.protocol !== "https:") return false;
  const host = u.hostname.toLowerCase().replace(/^(www|m|music)\./, "");
  if (host === "youtu.be") return u.pathname.length > 1;
  if (host !== "youtube.com" && host !== "youtube-nocookie.com") return false;
  return /^\/(watch|shorts\/|live\/|embed\/|v\/|playlist|@|channel\/|c\/|user\/)/.test(u.pathname);
}

/** A magnet link, or a link or path ending in .torrent. */
export const isTorrent = (s: string) => /^magnet:\?\S+$/i.test(s.trim()) || /\.torrent(\?\S*)?$/i.test(s.trim());

/** A torrent file by its type or name, whatever the link looks like. */
export const isTorrentFile = (mime?: string | null, name?: string | null) =>
  /^application\/x-bittorrent/i.test(mime ?? "") || /\.torrent$/i.test(name ?? "");

/** "Retrying in 12 s" style countdown from an absolute unix time. */
export const secondsUntil = (ts: number | null, now = Date.now() / 1000) => (ts == null ? null : Math.max(0, Math.ceil(ts - now)));

/** Limits are saved in bytes/s; shown as "512 KB/s" or "5 MB/s". */
export const formatLimit = (n: number | null) => (n == null ? "No speed limit" : `Limited to ${formatSpeed(n)}`);
