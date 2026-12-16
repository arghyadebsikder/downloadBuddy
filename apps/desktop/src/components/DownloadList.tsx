import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDownToLine } from "lucide-react";
import { useRef, useState } from "react";
import { api, errText } from "../api";
import { msg } from "../messages";
import { sortFor, matches, useDownloads } from "../store";
import { DownloadRow } from "./DownloadRow";
import { ContextMenu, EmptyState } from "./ui";

const RUNNING = ["downloading", "probing", "queued", "verifying", "waiting"];

interface Props {
  onAskRemove(ids: string[]): void;
  onRefresh(id: string): void;
  onDetails(id: string): void;
}

export function DownloadList({ onAskRemove, onRefresh, onDetails }: Props) {
  const { items, filter, selection, select, toast } = useDownloads();
  const order = sortFor(Object.values(items).filter((v) => matches(v, filter)), filter).map((v) => v.id);
  const ref = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; id: string } | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const v = useVirtualizer({ count: order.length, getScrollElement: () => ref.current, estimateSize: () => 52, overscan: 8 });
  const reorderable = filter === "queued"; // the queue view is in start order and can be rearranged
  const move = (ids: string[], before: string | null) => api.reorder(ids, before).catch((e) => toast("error", errText(e)));

  if (order.length === 0) return <div className="list"><EmptyState icon={<ArrowDownToLine size={56} strokeWidth={1.25} />} {...(Object.keys(items).length === 0 ? msg.empty : msg.emptyFilter)} /></div>;

  const rowMenu = (id: string) => {
    const it = items[id];
    const sel = selection.has(id) ? [...selection] : [id];
    const st = useDownloads.getState();
    const m: { label: string; run: () => void; danger?: boolean }[] = [];
    if (RUNNING.includes(it.state)) m.push({ label: "Pause", run: () => st.pause(sel) });
    if (it.state === "queued") m.push({ label: "Download now", run: () => api.startNow(sel) });
    if (["paused", "failed", "waiting"].includes(it.state)) m.push({ label: it.state === "failed" ? "Retry" : it.state === "waiting" ? "Retry now" : "Resume", run: () => st.resume(sel) });
    if (it.state === "linkExpired") m.push({ label: "Refresh link…", run: () => onRefresh(id) });
    if (it.state === "completed") m.push({ label: "Open", run: () => api.openFile(id) });
    if (it.seeding) m.push({ label: "Stop seeding", run: () => st.stopSeeding(sel.filter((i) => items[i]?.seeding)) });
    if (it.fileName) m.push({ label: "Show in folder", run: () => api.showInFolder(id) });
    if (it.state === "queued") {
      m.push({ label: "Move to top", run: () => move(sel, order.find((o) => items[o].state === "queued" && !sel.includes(o)) ?? null) });
      m.push({ label: "Move to bottom", run: () => move(sel, null) });
    }
    m.push({ label: "Details", run: () => onDetails(id) });
    m.push({ label: "Copy link", run: () => navigator.clipboard.writeText(it.url).then(() => toast("info", "Link copied.")) });
    m.push({ label: "Remove from list", run: () => st.remove(sel, false) });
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
            const st = useDownloads.getState();
            return (
              <DownloadRow
                key={id}
                item={it}
                selected={selection.has(id)}
                style={{ transform: `translateY(${vi.start}px)` }}
                onSelect={(e) => select(id, e.shiftKey ? "range" : e.ctrlKey || e.metaKey ? "toggle" : "one")}
                onOpen={() =>
                  it.state === "completed" ? api.openFile(id)
                  : it.state === "linkExpired" ? onRefresh(id)
                  : ["paused", "failed"].includes(it.state) ? st.resume([id])
                  : it.state === "downloading" ? st.pause([id])
                  : undefined}
                onMenu={(e) => { e.preventDefault(); if (!selection.has(id)) select(id, "one"); setMenu({ x: e.clientX, y: e.clientY, id }); }}
                onRetry={() => st.resume([id])}
                onRefresh={() => onRefresh(id)}
                draggable={reorderable && it.state === "queued"}
                onDragStart={(e) => { e.dataTransfer.setData("application/x-buddy-id", id); e.dataTransfer.effectAllowed = "move"; }}
                onDragOver={(e) => { if (reorderable && e.dataTransfer.types.includes("application/x-buddy-id")) { e.preventDefault(); setOver(id); } }}
                onDrop={(e) => {
                  const dragged = e.dataTransfer.getData("application/x-buddy-id");
                  setOver(null);
                  if (!reorderable || !dragged) return;
                  e.preventDefault();
                  e.stopPropagation();
                  if (dragged !== id) move(selection.has(dragged) ? [...selection] : [dragged], id);
                }}
                dropMark={over === id}
              />
            );
          })}
        </div>
      </div>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={rowMenu(menu.id).map((i) => ({ ...i, run: () => { setMenu(null); i.run(); } }))} onClose={() => setMenu(null)} />}
    </>
  );
}
