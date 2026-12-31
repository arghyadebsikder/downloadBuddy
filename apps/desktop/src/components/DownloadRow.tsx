import clsx from "clsx";
import { AppWindow, EllipsisVertical, File, FileArchive, FileText, Folder, Globe, Image, Music, Pause, Play, SquarePlay, X } from "lucide-react";
import { useEffect, useState } from "react";
import { formatEta, formatSize, formatSpeed, formatWhen, percent, secondsUntil } from "../format";
import { browserName } from "../browsers";
import { msg } from "../messages";
import type { Category, DownloadView } from "../types";
import { api, errText } from "../api";
import { useDownloads } from "../store";
import { Button, IconButton } from "./ui";

const BY_EXT: Record<string, typeof File> = {
  zip: FileArchive, rar: FileArchive, "7z": FileArchive, gz: FileArchive, tar: FileArchive, iso: FileArchive,
  mp4: SquarePlay, mkv: SquarePlay, avi: SquarePlay, mov: SquarePlay, webm: SquarePlay,
  mp3: Music, flac: Music, wav: Music, m4a: Music,
  pdf: FileText, doc: FileText, docx: FileText, txt: FileText,
  png: Image, jpg: Image, jpeg: Image, gif: Image, webp: Image,
  exe: AppWindow, msi: AppWindow, dmg: AppWindow, deb: AppWindow, apk: AppWindow,
};
export const CATEGORY_ICON: Record<Category, typeof File> = { video: SquarePlay, music: Music, documents: FileText, compressed: FileArchive, programs: AppWindow, images: Image, other: File };

export function FileIcon({ name, category, size = 22 }: { name: string; category?: Category; size?: number }) {
  const I = BY_EXT[name.split(".").pop()?.toLowerCase() ?? ""] ?? CATEGORY_ICON[category ?? "other"];
  return <I size={size} strokeWidth={1.8} aria-hidden />;
}

export const displayName = (v: DownloadView) => {
  if (v.fileName) return v.fileName;
  try { return new URL(v.url).pathname.split("/").pop() || new URL(v.url).host; } catch { return v.url; }
};

/** Which rows have the progress track, and so are taller. */
export const hasTrack = (v: DownloadView) => v.state === "downloading" || v.state === "probing" || v.state === "verifying" || v.state === "paused";
export const rowHeight = (v: DownloadView) => (hasTrack(v) ? 62 : v.state === "completed" ? 50 : 54);

/** "10:42" for something that ended today, otherwise "Yesterday", "3 days ago" or the date. */
const when = (ts: number | null) =>
  ts && ts >= new Date().setHours(0, 0, 0, 0) / 1000 ? new Date(ts * 1000).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" }) : formatWhen(ts);

const join = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(", ");

function waitText(v: DownloadView): string {
  if (v.waitReason === "network") return msg.waitNetwork;
  if (v.waitReason === "diskSpace") return msg.waitDisk;
  if (v.waitReason === "constraint") return msg.waitConstraint;
  const left = secondsUntil(v.retryAt);
  return left != null ? join(`Retrying in ${left} s`, v.attempt > 1 && `try ${v.attempt}`) : "Waiting";
}

/** The second line of a row: what is happening, in words. Amber = needs you, red = failed. */
function describe(v: DownloadView, startsNext: boolean, ratioLimit: number | undefined): { text: string; tone?: "warn" | "bad" } {
  const pct = percent(v.downloaded, v.size);
  const size = v.size != null ? formatSize(v.size) : null;
  const soFar = pct != null ? `${pct}% of ${size}` : `${formatSize(v.downloaded)} downloaded`;
  if (v.seeding) {
    const { ratio, peers } = v.seeding;
    return { text: join(`Seeding ${ratio.toFixed(2)}${ratioLimit ? ` / ${ratioLimit.toFixed(1)}` : ""}`, `${peers} ${peers === 1 ? "peer" : "peers"}`, size) };
  }
  const left = v.etaSecs != null && `${formatEta(v.etaSecs)} left`;
  switch (v.state) {
    case "downloading":
      if (v.live) return { text: `Recording, ${formatSize(v.downloaded)}` };
      if (v.kind === "torrent" && /peers$/.test(v.stage ?? "")) return { text: join(soFar, v.stage, left) };
      if (v.stage) return { text: join(v.stage, size, left) };
      return { text: join(soFar, left) };
    case "probing": return { text: "Connecting…" };
    case "verifying": return { text: join(v.verifyProgress != null ? `Verifying ${Math.round(v.verifyProgress * 100)}%` : "Verifying", size) };
    case "queued": return { text: join(startsNext ? "Starts next" : "Waiting", pct ? soFar : size) };
    case "waiting": {
      const text = waitText(v);
      // Only a full disk or a missing Wi-Fi/power is something the person can put right.
      return { text: v.error ? `${text}. ${v.error.message}` : text, tone: v.waitReason === "diskSpace" || v.waitReason === "constraint" ? "warn" : undefined };
    }
    case "paused": return { text: join("Paused", (pct != null || v.downloaded > 0) && soFar) };
    case "linkExpired": return { text: v.error?.message ?? msg.linkExpired, tone: "warn" };
    case "failed": return { text: v.error ? `Failed. ${v.error.message}` : "Failed", tone: "bad" };
    case "completed": return { text: join(size, when(v.completedAt)) };
  }
}

interface Props {
  item: DownloadView;
  selected: boolean;
  style?: React.CSSProperties;
  /** First in the queue. */
  startsNext?: boolean;
  onSelect(e: React.MouseEvent): void;
  onOpen(): void;
  onMenu(e: React.MouseEvent): void;
  onRetry(): void;
  onRefresh?(): void;
  /** The row's cross: asks before removing. */
  onCancel?(): void;
  draggable?: boolean;
  onDragStart?(e: React.DragEvent): void;
  onDragOver?(e: React.DragEvent): void;
  onDrop?(e: React.DragEvent): void;
  dropMark?: boolean;
}

export function DownloadRow({ item: v, selected, style, startsNext, onSelect, onOpen, onMenu, onRetry, onRefresh, onCancel, draggable, onDragStart, onDragOver, onDrop, dropMark }: Props) {
  const ratioLimit = useDownloads((s) => s.settings?.torrentRatio);
  const { pause, resume, stopSeeding, toast } = useDownloads.getState();
  const [, tick] = useState(0);
  // Waiting rows count down once a second.
  useEffect(() => { if (v.state === "waiting" && v.waitReason === "retry") { const t = setInterval(() => tick((n) => n + 1), 1000); return () => clearInterval(t); } }, [v.state, v.waitReason]);

  const name = displayName(v);
  const { text, tone } = describe(v, !!startsNext, ratioLimit);
  const track = hasTrack(v);
  // How much of the row is filled; null = the size isn't known, so it sweeps.
  const done =
    v.state === "verifying" ? v.verifyProgress
    : v.state === "probing" || (v.state === "downloading" && (v.live || !v.size)) ? null
    : v.size ? Math.min(1, v.downloaded / v.size) : 0;
  const pct = v.state === "verifying" || v.state === "paused" ? Math.round((done ?? 0) * 100) : percent(v.downloaded, v.size);

  /** A button in the row: it acts without selecting or opening the row. */
  const press = (run: () => void) => (e: React.MouseEvent) => { e.stopPropagation(); run(); };
  const icon = (label: string, I: typeof File, run: () => void) => <IconButton key={label} label={label} icon={<I size={20} strokeWidth={1.8} aria-hidden />} onClick={press(run)} />;
  const word = (label: string, run: () => void) => <Button key={label} onClick={press(run)}>{label}</Button>;
  const cancel = onCancel && <IconButton key="cancel" label="Cancel" icon={<X size={20} strokeWidth={1.8} aria-hidden />} onClick={press(onCancel)} />;
  const folder = icon("Show in folder", Folder, () => void api.showInFolder(v.id).catch((e) => toast("error", errText(e))));
  const more = <IconButton key="more" label="More" icon={<EllipsisVertical size={20} strokeWidth={2.4} aria-hidden />} onClick={(e) => { e.stopPropagation(); onMenu(e); }} />;

  const actions =
    v.seeding ? <>{word("Stop seeding", () => void stopSeeding([v.id]))}{folder}{more}</>
    : v.state === "downloading" && v.live ? <>{word("Stop recording", () => void api.stopRecording(v.id))}{cancel}</>
    : v.state === "downloading" || v.state === "probing" || v.state === "verifying" ? <>{icon("Pause", Pause, () => void pause([v.id]))}{cancel}</>
    : v.state === "queued" ? <>{icon("Start now", Play, () => void api.startNow([v.id]).catch((e) => toast("error", errText(e))))}{cancel}</>
    : v.state === "waiting" ? <>{icon("Retry now", Play, () => void resume([v.id]))}{cancel}</>
    : v.state === "paused" ? <>{icon("Resume", Play, () => void resume([v.id]))}{cancel}</>
    : v.state === "failed" ? word("Retry", onRetry)
    : v.state === "linkExpired" ? word("Refresh link", () => onRefresh?.())
    : <>{folder}{more}</>;

  const rate = v.seeding ? `${formatSpeed(v.seeding.upSpeed)} up` : v.state === "downloading" && v.speed > 0 ? formatSpeed(v.speed) : "";
  // Where the second line is taken up by a sentence, the size stands at the right.
  const aside = v.size != null && (v.state === "waiting" || v.state === "failed" || v.state === "linkExpired" || v.state === "probing") ? formatSize(v.size) : "";
  const connections = v.state === "downloading" && v.connectionsActive > 0 ? `${v.connectionsActive} connections` : undefined;

  return (
    <div className={clsx("row", track && "track", v.state === "paused" && "paused", selected && "selected", dropMark && "drop")} style={{ height: rowHeight(v), ...style }} data-state={v.state} role="row" aria-selected={selected} draggable={draggable} onDragStart={onDragStart} onDragOver={onDragOver} onDrop={onDrop} onClick={onSelect} onDoubleClick={onOpen} onContextMenu={onMenu}>
      {track && (done == null
        ? <div className="sweep" role="progressbar" aria-label="Progress" />
        : <div className={clsx("fill", done === 0 && "empty")} role="progressbar" aria-label="Progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct ?? 0} style={{ width: `${done * 100}%` }} />)}
      <div className="row-in" role="gridcell">
        <span className="ficon">{v.thumbnail ? <img className="thumb" src={v.thumbnail} alt="" onError={(e) => ((e.target as HTMLImageElement).style.display = "none")} /> : <FileIcon name={name} category={v.category} />}</span>
        <div className="name">
          <div className="title">
            <span className="t" title={name}>{name}</span>
            {v.source && v.source !== "manual" && <span className="src" title={`Captured from ${browserName(v.source)}`}><Globe size={13} aria-hidden /></span>}
          </div>
          <div className={clsx("sub", tone)} title={tone || v.error ? text : connections}>
            {v.state === "downloading" && v.live && <i className="rec" aria-hidden />}
            <span>{text}</span>
          </div>
        </div>
        {rate && <span className="rate" title={connections}>{rate}</span>}
        {aside && <span className="size">{aside}</span>}
        {/* Double-clicking a button must not also open the row. */}
        <span className="acts" onDoubleClick={(e) => e.stopPropagation()}>{actions}</span>
      </div>
    </div>
  );
}
