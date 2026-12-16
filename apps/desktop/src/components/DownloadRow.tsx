import clsx from "clsx";
import { ArrowUp, Globe, File, FileArchive, FileAudio, FileImage, FileText, FileVideo, Package } from "lucide-react";
import { useEffect, useState } from "react";
import { formatEta, formatSize, formatSpeed, formatWhen, percent, secondsUntil } from "../format";
import { browserName } from "../browsers";
import { msg } from "../messages";
import type { DownloadView } from "../types";
import { api } from "../api";
import { useDownloads } from "../store";
import { Button, ProgressBar, StatusBadge } from "./ui";

const EXT: Record<string, typeof File> = {
  zip: FileArchive, rar: FileArchive, "7z": FileArchive, gz: FileArchive, tar: FileArchive, iso: FileArchive,
  mp4: FileVideo, mkv: FileVideo, avi: FileVideo, mov: FileVideo, webm: FileVideo,
  mp3: FileAudio, flac: FileAudio, wav: FileAudio, m4a: FileAudio,
  pdf: FileText, doc: FileText, docx: FileText, txt: FileText,
  png: FileImage, jpg: FileImage, jpeg: FileImage, gif: FileImage, webp: FileImage,
  exe: Package, msi: Package, dmg: Package, deb: Package, apk: Package,
};

export function FileIcon({ name }: { name: string }) {
  const I = EXT[name.split(".").pop()?.toLowerCase() ?? ""] ?? File;
  return <I size={18} />;
}

const displayName = (v: DownloadView) => {
  if (v.fileName) return v.fileName;
  try { return new URL(v.url).pathname.split("/").pop() || new URL(v.url).host; } catch { return v.url; }
};

interface Props {
  item: DownloadView;
  selected: boolean;
  style?: React.CSSProperties;
  onSelect(e: React.MouseEvent): void;
  onOpen(): void;
  onMenu(e: React.MouseEvent): void;
  onRetry(): void;
  onRefresh?(): void;
  draggable?: boolean;
  onDragStart?(e: React.DragEvent): void;
  onDragOver?(e: React.DragEvent): void;
  onDrop?(e: React.DragEvent): void;
  dropMark?: boolean;
}

export function DownloadRow({ item: v, selected, style, onSelect, onOpen, onMenu, onRetry, onRefresh, draggable, onDragStart, onDragOver, onDrop, dropMark }: Props) {
  const pct = percent(v.downloaded, v.size);
  const ratioLimit = useDownloads((s) => s.settings?.torrentRatio);
  const stopSeeding = useDownloads((s) => s.stopSeeding);
  const [, tick] = useState(0);
  // The green bar of a finished download disappears after 3 s.
  const recent = v.state === "completed" && v.completedAt != null && Date.now() / 1000 - v.completedAt < 3;
  useEffect(() => { if (recent) { const t = setTimeout(() => tick((n) => n + 1), 3100); return () => clearTimeout(t); } }, [recent]);
  // Waiting rows count down once a second.
  useEffect(() => { if (v.state === "waiting" && v.waitReason === "retry") { const t = setInterval(() => tick((n) => n + 1), 1000); return () => clearInterval(t); } }, [v.state, v.waitReason]);

  const left = secondsUntil(v.retryAt);
  const waitText =
    v.waitReason === "network" ? msg.waitNetwork
    : v.waitReason === "diskSpace" ? msg.waitDisk
    : v.waitReason === "constraint" ? msg.waitConstraint
    : left != null ? `Retrying in ${left} s${v.attempt > 1 ? ` · try ${v.attempt}` : ""}` : "Waiting";

  let status: React.ReactNode;
  if (v.seeding) {
    // Done, and still uploading: the status column keeps the icon + text pattern.
    status = <StatusBadge state="downloading" icon={<ArrowUp size={14} />} detail={`Seeding ${v.seeding.ratio.toFixed(2)}${ratioLimit ? ` / ${ratioLimit.toFixed(1)}` : ""}`} />;
  } else if (v.state === "downloading" && v.live) {
    status = <span className="badge live" style={{ "--c": "var(--st-error)" } as React.CSSProperties}>● Recording {formatSize(v.downloaded)}</span>;
  } else if (v.state === "downloading" && v.kind === "torrent" && /peers$/.test(v.stage ?? "")) {
    status = <StatusBadge state="downloading" detail={`${pct ?? 0}% · ${v.stage}`} />;
  } else if (v.state === "downloading" && v.stage) {
    status = <StatusBadge state="verifying" detail={v.stage} />;
  } else if (v.state === "downloading") {
    const label = pct != null ? `${pct}%` : formatSize(v.downloaded);
    status = <StatusBadge state="downloading" detail={label} />;
  } else if (v.state === "verifying") {
    status = <StatusBadge state="verifying" detail={v.verifyProgress != null ? `Verifying ${Math.round(v.verifyProgress * 100)}%` : "Verifying"} />;
  } else if (v.state === "waiting") {
    status = <StatusBadge state="waiting" detail={waitText} />;
  } else status = <StatusBadge state={v.state} />;

  const bar =
    v.seeding ? <span className="sub">{v.seeding.peers} {v.seeding.peers === 1 ? "peer" : "peers"}</span>
    : v.state === "completed" ? (recent ? <ProgressBar value={1} state="completed" /> : null)
    : v.state === "probing" || (v.state === "downloading" && pct == null) ? <ProgressBar value={null} state={v.state} />
    : v.state === "queued" ? <ProgressBar value={0} state="queued" />
    : v.state === "verifying" ? <ProgressBar value={v.verifyProgress ?? null} state="verifying" />
    : <ProgressBar value={pct == null ? 0 : v.downloaded / (v.size || 1)} state={v.state} />;

  // A bar sits beside its percentage, so progress can be read at a glance (also in the tray window).
  const showPct = v.state === "downloading" && pct != null && !v.live && !v.stage;
  const barLine = bar && v.state !== "failed" && !v.seeding
    ? <div className="barline">{bar}{showPct && <span className="pct">{pct}%</span>}</div>
    : bar;

  return (
    <div className={clsx("row", selected && "selected", dropMark && "drop")} style={style} data-state={v.state} role="row" aria-selected={selected} draggable={draggable} onDragStart={onDragStart} onDragOver={onDragOver} onDrop={onDrop} onClick={onSelect} onDoubleClick={onOpen} onContextMenu={onMenu}>
      <span className="ficon">{v.thumbnail ? <img className="thumb" src={v.thumbnail} alt="" onError={(e) => ((e.target as HTMLImageElement).style.display = "none")} /> : <FileIcon name={displayName(v)} />}</span>
      <div className="name">
        <span className="t" title={displayName(v)}>{displayName(v)}{v.source && v.source !== "manual" && <span className="src" title={`Captured from ${browserName(v.source)}`}><Globe size={12} /></span>}</span>
        {(v.state === "failed" || v.state === "linkExpired" || (v.state === "waiting" && v.error)) && v.error ? <span className={v.state === "failed" ? "err" : "err warn"} title={v.error.message}>{v.error.message}</span> : barLine}
      </div>
      <span className="num">{v.size != null ? formatSize(v.size) : "—"}</span>
      <span title={v.state === "downloading" ? `${v.connectionsActive} connections` : undefined}>{status}</span>
      <span className="num">{v.seeding ? `↑ ${formatSpeed(v.seeding.upSpeed)}` : v.state === "downloading" && v.speed > 0 ? formatSpeed(v.speed) : ""}</span>
      <span className="num muted">
        {v.seeding ? <Button variant="secondary" onClick={(e) => { e.stopPropagation(); void stopSeeding([v.id]); }}>Stop seeding</Button>
          : v.state === "downloading" && v.live ? <Button variant="secondary" onClick={(e) => { e.stopPropagation(); api.stopRecording(v.id); }}>Stop recording</Button>
          : v.state === "downloading" ? formatEta(v.etaSecs)
          : v.state === "completed" ? formatWhen(v.completedAt)
          : v.state === "failed" ? <Button variant="secondary" onClick={(e) => { e.stopPropagation(); onRetry(); }}>Retry</Button>
          : v.state === "linkExpired" ? <Button variant="primary" onClick={(e) => { e.stopPropagation(); onRefresh?.(); }}>Refresh link</Button>
          : ""}
      </span>
    </div>
  );
}
