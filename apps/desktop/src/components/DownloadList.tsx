import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDownToLine } from "lucide-react";
import { useRef, useState } from "react";
import { api } from "../api";
import { msg } from "../messages";
import { useDownloads } from "../store";
import { DownloadRow } from "./DownloadRow";
import { ContextMenu, EmptyState } from "./ui";

export function DownloadList({ onAskRemove }: { onAskRemove(ids: string[]): void }) {
  const { order, items, selection, select, toast } = useDownloads();
  const ref = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; id: string } | null>(null);
  const v = useVirtualizer({ count: order.length, getScrollElement: () => ref.current, estimateSize: () => 52, overscan: 8 });

  if (order.length === 0) return <div className="list"><EmptyState icon={<ArrowDownToLine size={56} strokeWidth={1.25} />} {...msg.empty} /></div>;

  const rowMenu = (id: string) => {
    const it = items[id];
    const sel = selection.has(id) ? [...selection] : [id];
    const m: { label: string; run: () => void; danger?: boolean }[] = [];
    if (it.state === "downloading" || it.state === "probing" || it.state === "queued") m.push({ label: "Pause", run: () => useDownloads.getState().pause(sel) });
    if (it.state === "paused" || it.state === "failed") m.push({ label: it.state === "failed" ? "Retry" : "Resume", run: () => useDownloads.getState().resume(sel) });
    if (it.state === "completed") m.push({ label: "Open", run: () => api.openFile(id) });
    if (it.fileName) m.push({ label: "Show in folder", run: () => api.showInFolder(id) });
    m.push({ label: "Copy link", run: () => navigator.clipboard.writeText(it.url).then(() => toast("info", "Link copied.")) });
    m.push({ label: "Remove from list", run: () => useDownloads.getState().remove(sel, false) });
    if (it.state === "completed") m.push({ label: "Delete file", danger: true, run: () => onAskRemove(sel) });
    return m;
  };

  return (
    <>
      <div className="list-head">
        <span />
        <span>Name</span>
        <span className="num">Size</span>
        <span>Status</span>
        <span className="num">Speed</span>
        <span className="num">Left</span>
      </div>
      <div className="list" ref={ref} role="grid">
        <div style={{ height: v.getTotalSize(), position: "relative" }}>
          {v.getVirtualItems().map((vi) => {
            const id = order[vi.index];
            const it = items[id];
            return (
              <DownloadRow
                key={id}
                item={it}
                selected={selection.has(id)}
                style={{ transform: `translateY(${vi.start}px)` }}
                onSelect={(e) => select(id, e.shiftKey ? "range" : e.ctrlKey || e.metaKey ? "toggle" : "one")}
                onOpen={() => (it.state === "completed" ? api.openFile(id) : it.state === "paused" || it.state === "failed" ? useDownloads.getState().resume([id]) : it.state === "downloading" ? useDownloads.getState().pause([id]) : undefined)}
                onMenu={(e) => { e.preventDefault(); if (!selection.has(id)) select(id, "one"); setMenu({ x: e.clientX, y: e.clientY, id }); }}
                onRetry={() => useDownloads.getState().resume([id])}
              />
            );
          })}
        </div>
      </div>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={rowMenu(menu.id).map((i) => ({ ...i, run: () => { setMenu(null); i.run(); } }))} onClose={() => setMenu(null)} />}
    </>
  );
}
