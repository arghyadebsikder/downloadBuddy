import type { MediaInit, RequestContext } from "./types";

export const BROWSER_NAMES: Record<string, string> = { chrome: "Chrome", edge: "Edge", firefox: "Firefox", brave: "Brave", chromium: "Chromium" };
export const browserName = (id: string | null | undefined) => (id && BROWSER_NAMES[id]) || "your browser";

/** Cookie, Referer and User-Agent as request headers (what the browser would have sent). */
export function headersOf(c: { cookies?: string | null; referrer?: string | null; userAgent?: string }): [string, string][] {
  const h: [string, string][] = [];
  if (c.cookies?.trim()) h.push(["Cookie", c.cookies.trim()]);
  if (c.referrer) h.push(["Referer", c.referrer]);
  if (c.userAgent?.trim()) h.push(["User-Agent", c.userAgent.trim()]);
  return h;
}

export type AddInit = {
  url: string;
  fileName?: string;
  headers?: [string, string][];
  source?: string;
  /** Known to be a plain file (a browser download, or what the video lookup found): don't send it to the video window. */
  direct?: boolean;
};

export const initFromRequest = (r: RequestContext): AddInit => ({
  url: r.url,
  fileName: r.fileName || undefined,
  headers: headersOf(r),
  source: r.browser,
  // The browser was already downloading a file: a video site in its address doesn't make it a video page.
  direct: r.fileName || r.mime || r.size ? true : undefined,
});

export type LinkKind = "archive" | "video" | "audio" | "document" | "image" | "other";
const KINDS: Record<LinkKind, string> = {
  archive: "zip rar 7z gz tgz bz2 xz tar iso img dmg pkg deb rpm exe msi apk appimage",
  video: "mp4 mkv avi mov webm flv wmv m4v mpg mpeg ts",
  audio: "mp3 flac wav m4a aac ogg opus wma",
  document: "pdf doc docx xls xlsx ppt pptx txt epub csv odt",
  image: "png jpg jpeg gif webp bmp svg tif tiff heic avif",
  other: "",
};
const BY_EXT = new Map<string, LinkKind>(
  (Object.entries(KINDS) as [LinkKind, string][]).flatMap(([k, exts]) => exts.split(" ").filter(Boolean).map((e) => [e, k] as const)),
);

export function nameOf(url: string): string {
  try {
    const p = new URL(url).pathname.split("/").filter(Boolean).pop() ?? "";
    return decodeURIComponent(p) || new URL(url).host;
  } catch {
    return url;
  }
}

export const kindOf = (url: string): LinkKind => BY_EXT.get(nameOf(url).split(".").pop()?.toLowerCase() ?? "") ?? "other";

export const mediaFromRequest = (r: RequestContext): MediaInit => ({
  url: r.url,
  title: r.fileName || undefined,
  headers: headersOf(r),
  source: r.browser,
});
