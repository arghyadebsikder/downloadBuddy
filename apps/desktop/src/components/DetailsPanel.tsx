import clsx from "clsx";
import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../api";
import { formatSize, formatSpeed, formatWhen } from "../format";
import { useDownloads } from "../store";
import type { DownloadDetails, Segment } from "../types";
import { IconButton } from "./ui";

/** One thin bar for the whole file; filled where bytes are saved, striped where a connection is working. */
export function SegmentMap({ segs, size }: { segs: Segment[]; size: number | null }) {
  const total = size ?? segs.reduce((n, s) => Math.max(n, s.end + 1), 0);
  if (!total || segs.length === 0) return <div className="segmap empty">No segments yet</div>;
  return (
    <div className="segmap" role="img" aria-label="Which parts of the file are downloaded">
      {segs.map((s, i) => {
        const len = s.end - s.start + 1;
        return (
          <div key={i} className={clsx("seg", s.active && "active")} style={{ left: `${(s.start / total) * 100}%`, width: `${(len / total) * 100}%` }} title={`${formatSize(s.start)} – ${formatSize(s.end + 1)}`}>
            <i style={{ width: `${Math.min(100, (s.done / len) * 100)}%` }} />
          </div>
        );
      })}
    </div>
  );
}

export function DetailsPanel({ id, onClose }: { id: string; onClose(): void }) {
  const live = useDownloads((s) => s.items[id]);
  const [tab, setTab] = useState<"general" | "segments" | "log">("general");
  const [d, setD] = useState<DownloadDetails | null>(null);
  useEffect(() => {
    let on = true;
    const load = () => api.getDetails(id).then((x) => on && setD(x)).catch(() => {});
    load();
    const t = setInterval(load, 1000);
    return () => { on = false; clearInterval(t); };
  }, [id]);
  if (!live) return null;
  const v = d?.view ?? live;
  const rows: [string, string | null][] = [
    ["File", v.fileName],
    ["Folder", v.dir],
    ["Link", v.url],
    ["Final link", d?.finalUrl && d.finalUrl !== v.url ? d.finalUrl : null],
    ["Size", v.size != null ? `${formatSize(v.size)} (${v.size.toLocaleString()} bytes)` : "Unknown"],
    ["Type", d?.mime ?? null],
    ["Resumable", v.resumable ? "Yes" : "No"],
    ["Peers", v.seeding ? String(v.seeding.peers) : null],
    ["Ratio", v.seeding ? v.seeding.ratio.toFixed(2) : null],
    ["Uploaded", v.seeding ? `${formatSize(v.seeding.uploaded)} · ↑ ${formatSpeed(v.seeding.upSpeed)}` : null],
    ["Added", formatWhen(v.createdAt)],
    ["Checksum", d?.checksumActual ? `${d.checksumActual} ✓` : d?.checksumExpected ? `${d.checksumExpected} (expected)` : null],
    ["ETag", d?.etag ?? null],
    ["Source", v.source],
  ];
  return (
    <section className="details" aria-label="Download details">
      <div className="tabs" role="tablist">
        {(["general", "segments", "log"] as const).map((t) => (
          <button key={t} role="tab" aria-selected={tab === t} className={clsx("tab", tab === t && "on")} onClick={() => setTab(t)}>{t === "general" ? "General" : t === "segments" ? "Segments" : "Log"}</button>
        ))}
        <span style={{ flex: 1 }} />
        <IconButton icon={<X size={16} />} label="Close details" onClick={onClose} />
      </div>
      <div className="tabbody">
        {tab === "general" && (
          <dl>{rows.filter((r) => r[1]).map(([k, val]) => <div key={k}><dt>{k}</dt><dd title={val!}>{val}</dd></div>)}</dl>
        )}
        {tab === "segments" && (
          <>
            <SegmentMap segs={d?.segments ?? []} size={v.size} />
            <p className="muted" style={{ margin: "8px 0 0" }}>{v.connectionsActive} of {d?.segments.length ?? 0} connections working · {d?.segments.filter((s) => s.done > s.end - s.start).length ?? 0} parts finished</p>
          </>
        )}
        {tab === "log" && (
          <ul className="log">{(d?.log ?? []).slice().reverse().map((l, i) => <li key={i} className={l.level}><time>{new Date(l.ts * 1000).toLocaleTimeString()}</time> {l.message}</li>)}</ul>
        )}
      </div>
    </section>
  );
}
