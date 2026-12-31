import clsx from "clsx";
import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { api, errText } from "../api";
import { browserName } from "../browsers";
import { formatSize, formatSpeed, formatWhen, hostOf } from "../format";
import { useDownloads } from "../store";
import type { DownloadDetails, DownloadView, Segment } from "../types";
import { displayName } from "./DownloadRow";
import { SpeedLimitDialog } from "./SpeedLimitDialog";
import { Button, IconButton } from "./ui";

/** One block for each part of the file, filling from the bottom as its connection saves bytes. */
export function SegmentMap({ segs, size }: { segs: Segment[]; size: number | null }) {
  const total = size ?? segs.reduce((n, s) => Math.max(n, s.end + 1), 0);
  if (!total || segs.length === 0) return <div className="segmap empty">No segments yet</div>;
  return (
    <div className="segmap" role="img" aria-label="Which parts of the file are downloaded">
      {segs.map((s, i) => {
        const len = s.end - s.start + 1;
        return (
          <div key={i} className={clsx("seg", s.active && "active", s.done >= len && "done")} title={`${formatSize(s.start)} to ${formatSize(s.end + 1)}`}>
            <i style={{ height: `${Math.min(100, (s.done / len) * 100)}%` }} />
          </div>
        );
      })}
    </div>
  );
}

interface Props {
  id: string;
  onClose(): void;
  onRefresh?(id: string): void;
}

export function DetailsPanel({ id, onClose, onRefresh }: Props) {
  const live = useDownloads((s) => s.items[id]);
  const { pause, resume, toast } = useDownloads.getState();
  const [d, setD] = useState<DownloadDetails | null>(null);
  const [limiting, setLimiting] = useState(false);
  useEffect(() => {
    let on = true;
    const load = () => api.getDetails(id).then((x) => on && setD(x)).catch(() => {});
    setD(null);
    load();
    const t = setInterval(load, 1000);
    return () => { on = false; clearInterval(t); };
  }, [id]);
  if (!live) return null;
  // The numbers that change fast come from the list; the rest from the engine's details.
  const v: DownloadView = d?.view ? { ...d.view, downloaded: live.downloaded, connectionsActive: live.connectionsActive, state: live.state, seeding: live.seeding } : live;
  type Row = [string, string | null];
  const facts: Row[] = [
    ["Size", v.size != null ? `${formatSize(v.size)} (${v.size.toLocaleString()} bytes)` : "Unknown"],
    ["Saved in", v.dir],
    ["From", hostOf(v.url) || null],
    ["Added", formatWhen(v.createdAt)],
    ["Peers", v.seeding ? String(v.seeding.peers) : null],
    ["Ratio", v.seeding ? v.seeding.ratio.toFixed(2) : null],
    ["Uploaded", v.seeding ? `${formatSize(v.seeding.uploaded)}, ${formatSpeed(v.seeding.upSpeed)} up` : null],
    ["Checksum", d?.checksumActual ? `${d.checksumActual} (matches)` : d?.checksumExpected ? `${d.checksumExpected} (expected)` : null],
  ];
  const more: Row[] = [
    ["File", v.fileName],
    ["Link", v.url],
    ["Final link", d?.finalUrl && d.finalUrl !== v.url ? d.finalUrl : null],
    ["Type", d?.mime ?? null],
    ["Resumable", v.resumable ? "Yes" : "No"],
    ["ETag", d?.etag ?? null],
    ["Source", v.source && v.source !== "manual" ? browserName(v.source) : v.source],
  ];
  const list = (rows: Row[]) => <dl>{rows.filter((r) => r[1]).map(([k, val]) => <div key={k}><dt>{k}</dt><dd title={val!}>{val}</dd></div>)}</dl>;
  const segs = d?.segments ?? [];
  const parts = segs.filter((s) => s.done > s.end - s.start).length;
  const running = ["downloading", "probing", "queued", "verifying", "waiting"].includes(v.state);
  const limitable = v.kind === "http" && ["downloading", "queued", "waiting", "paused", "probing"].includes(v.state);
  const open = (f: (i: string) => Promise<unknown>) => () => void f(v.id).catch((e) => toast("error", errText(e)));

  const main =
    v.state === "completed" ? <><Button variant="primary" onClick={open(api.openFile)}>Open file</Button><Button onClick={open(api.showInFolder)}>Show in folder</Button></>
    : v.state === "linkExpired" ? onRefresh && <Button variant="primary" onClick={() => onRefresh(v.id)}>Refresh link</Button>
    : v.state === "failed" ? <Button variant="primary" onClick={() => void resume([v.id])}>Retry</Button>
    : v.state === "paused" ? <Button variant="primary" onClick={() => void resume([v.id])}>Resume</Button>
    : running ? <Button variant="primary" onClick={() => void pause([v.id])}>Pause</Button>
    : null;

  return (
    <aside className="details" aria-label="Download details">
      <div className="details-head">
        <h2>{displayName(v)}</h2>
        <IconButton icon={<X size={18} aria-hidden />} label="Close details" onClick={onClose} />
      </div>
      <div className="details-body">
        {v.thumbnail && <img className="art" src={v.thumbnail} alt="" onError={(e) => ((e.target as HTMLImageElement).style.display = "none")} />}
        {segs.length > 0 && (
          <div>
            <SegmentMap segs={segs} size={v.size} />
            <p className="segnote">{v.connectionsActive} of {segs.length} connections working, each filling its own part. {parts} {parts === 1 ? "part" : "parts"} finished.</p>
          </div>
        )}
        {list(facts)}
        <details>
          <summary>File and link</summary>
          {list(more)}
        </details>
        <details>
          <summary>Log</summary>
          <ul className="log">{(d?.log ?? []).slice().reverse().map((l, i) => <li key={i} className={l.level}><time>{new Date(l.ts * 1000).toLocaleTimeString()}</time>{l.message}</li>)}</ul>
          {!d?.log.length && <p className="segnote">Nothing has been logged yet.</p>}
        </details>
      </div>
      <div className="details-actions">
        {main}
        {limitable && <Button onClick={() => setLimiting(true)}>Limit speed</Button>}
      </div>
      {limiting && <SpeedLimitDialog ids={[v.id]} current={v.speedLimit} onClose={() => setLimiting(false)} />}
    </aside>
  );
}
