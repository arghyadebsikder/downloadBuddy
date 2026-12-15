import clsx from "clsx";
import { File, FileArchive, FileAudio, FileImage, FileText, FileVideo, Package } from "lucide-react";
import { useEffect, useState } from "react";
import { formatEta, formatSize, formatSpeed, formatWhen, percent } from "../format";
import type { DownloadView } from "../types";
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
}

export function DownloadRow({ item: v, selected, style, onSelect, onOpen, onMenu, onRetry }: Props) {
  const pct = percent(v.downloaded, v.size);
  const [, tick] = useState(0);
  // The green bar of a finished download disappears after 3 s.
  const recent = v.state === "completed" && v.completedAt != null && Date.now() / 1000 - v.completedAt < 3;
  useEffect(() => { if (recent) { const t = setTimeout(() => tick((n) => n + 1), 3100); return () => clearTimeout(t); } }, [recent]);

  let status: React.ReactNode;
  if (v.state === "downloading") {
    const label = pct != null ? `${pct}%` : formatSize(v.downloaded);
    status = <StatusBadge state="downloading" detail={label} />;
  } else status = <StatusBadge state={v.state} />;

  const bar =
    v.state === "completed" ? (recent ? <ProgressBar value={1} state="completed" /> : null)
    : v.state === "probing" || (v.state === "downloading" && pct == null) ? <ProgressBar value={null} state={v.state} />
    : v.state === "queued" ? <ProgressBar value={0} state="queued" />
    : <ProgressBar value={pct == null ? 0 : v.downloaded / (v.size || 1)} state={v.state} />;

  return (
    <div className={clsx("row", selected && "selected")} style={style} data-state={v.state} role="row" aria-selected={selected} onClick={onSelect} onDoubleClick={onOpen} onContextMenu={onMenu}>
      <span className="ficon"><FileIcon name={displayName(v)} /></span>
      <div className="name">
        <span className="t" title={displayName(v)}>{displayName(v)}</span>
        {v.state === "failed" && v.error ? <span className="err" title={v.error.message}>{v.error.message}</span> : bar}
      </div>
      <span className="num">{v.size != null ? formatSize(v.size) : "—"}</span>
      <span title={v.state === "downloading" ? `${v.connectionsActive} connections` : undefined}>{status}</span>
      <span className="num">{v.state === "downloading" && v.speed > 0 ? formatSpeed(v.speed) : ""}</span>
      <span className="num muted">
        {v.state === "downloading" ? formatEta(v.etaSecs)
          : v.state === "completed" ? formatWhen(v.completedAt)
          : v.state === "failed" ? <Button variant="secondary" onClick={(e) => { e.stopPropagation(); onRetry(); }}>Retry</Button>
          : ""}
      </span>
    </div>
  );
}
