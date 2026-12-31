/** How sizes, speeds and file types are shown in the popup and the download window. */
import { extensionOf } from "./rules";

/** One decimal at most: "38 MB", "12.6 MB", "1.4 GB". */
export function sizeText(n: number): string {
  if (n >= 1073741824) return `${+(n / 1073741824).toFixed(1)} GB`;
  if (n >= 104857600) return `${Math.round(n / 1048576)} MB`;
  if (n >= 1048576) return `${+(n / 1048576).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(n / 1024))} KB`;
}

export const speedText = (b: number) => (b >= 1048576 ? `${(b / 1048576).toFixed(1)} MB/s` : `${Math.round(b / 1024)} KB/s`);

const KINDS = {
  video: ["mp4", "mkv", "webm", "avi", "mov", "m4v", "wmv", "flv", "ts", "mpg", "mpeg"],
  music: ["mp3", "flac", "m4a", "aac", "ogg", "opus", "wav", "wma"],
  archive: ["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst", "iso"],
  program: ["exe", "msi", "msix", "dmg", "pkg", "deb", "rpm", "apk", "appimage"],
  document: ["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "csv", "epub", "odt", "ods", "md"],
} as const;

export type FileKind = keyof typeof KINDS | "file";

/** Which icon a file gets, from its name. */
export function fileKind(name: string): FileKind {
  const ext = extensionOf(name);
  return (Object.keys(KINDS) as (keyof typeof KINDS)[]).find((k) => (KINDS[k] as readonly string[]).includes(ext)) ?? "file";
}

/** "youtube.com" for a link; the link itself if it can't be read. */
export function hostText(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "") || url;
  } catch {
    return url;
  }
}
