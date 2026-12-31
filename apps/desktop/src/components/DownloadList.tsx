import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDownToLine, Info, Pause, Play, Search, Trash2, X } from "lucide-react";
import { useCallback, useMemo, useRef, useState } from "react";
import { api, errText } from "../api";
import { msg } from "../messages";
import { arrange, useDownloads } from "../store";
import { DownloadRow, hasTrack, rowHeight } from "./DownloadRow";
import { SpeedLimitDialog } from "./SpeedLimitDialog";
import { Button, ContextMenu, EmptyState, IconButton, type MenuItem } from "./ui";

const RUNNING = ["downloading", "probing", "queued", "verifying", "waiting"];
const RESUMABLE = ["paused", "failed", "waiting"];

interface Props {
  onAskRemove(ids: string[]): void;
  onRefresh(id: string): void;
  onDetails(id: string): void;
  /** The download whose details are open. */
  detailsId?: string | null;
}

export function DownloadList({ onAskRemove, onRefresh, onDetails, detailsId }: Props) {
  const { items, filter, query, selection, select, toast, clearCompleted } = useDownloads();
  const entries = useMemo(() => arrange(items, filter, query), [items, filter, query]);
  const order = useMemo(() => entries.flatMap((e) => ("id" in e ? [e.id] : [])), [entries]);
  /** The queue in start order, whatever the list shows. */
  const queue = useMemo(() => Object.values(items).filter((v) => v.state === "queued").sort((a, b) => a.queuePos - b.queuePos), [items]);
  const ref = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; id: string } | null>(null);
  const [over, setOver] = useState<string | null>(null);
  // "Speed limit…" for the selected downloads.
  const [limiting, setLimiting] = useState<{ ids: string[]; current: number | null } | null>(null);

  // Headings and rows of different heights; tall rows are kept a little apart.
  const sizeOf = (i: number) => {
    const e = entries[i];
    if (!("id" in e)) return i === 0 ? 38 : 44;
    const v = items[e.id];
    const next = entries[i + 1];
    return rowHeight(v) + (hasTrack(v) && next && "id" in next ? 8 : 0);
  };
  const selected = [...selection].map((id) => items[id]).filter(Boolean);
  const bar = selected.length > 1 || (selected.length === 1 && selected[0].id !== detailsId);
  const v = useVirtualizer({
    count: entries.length,
    getScrollElement: () => ref.current,
    estimateSize: sizeOf,
    // A new function whenever the lines change, so their heights are worked out again.
    getItemKey: useCallback((i: number) => entries[i].key, [entries]),
    overscan: 8,
    paddingEnd: bar ? 68 : 20,
  });
  const reorderable = filter === "queued"; // the queue view is in start order and can be rearranged
  const move = (ids: string[], before: string | null) => api.reorder(ids, before).catch((e) => toast("error", errText(e)));
  const finished = Object.values(items).some((x) => x.state === "completed" && !x.seeding);

  if (order.length === 0) {
    const nothing = Object.keys(items).length === 0;
    const searching = !nothing && !!query.trim();
    const Art = searching ? Search : ArrowDownToLine;
    return <div className="list"><EmptyState icon={<Art size={34} strokeWidth={1.8} />} {...(nothing ? msg.empty : searching ? msg.emptySearch : msg.emptyFilter)} /></div>;
  }

  const rowMenu = (id: string): MenuItem[] => {
    const it = items[id];
    const sel = selection.has(id) ? [...selection] : [id];
    const st = useDownloads.getState();
    const m: MenuItem[] = [];
    if (RUNNING.includes(it.state)) m.push({ label: "Pause", run: () => st.pause(sel) });
    if (it.state === "queued") m.push({ label: "Download now", run: () => api.startNow(sel) });
    if (RESUMABLE.includes(it.state)) m.push({ label: it.state === "failed" ? "Retry" : it.state === "waiting" ? "Retry now" : "Resume", run: () => st.resume(sel) });
    if (it.state === "linkExpired") m.push({ label: "Refresh link…", run: () => onRefresh(id) });
    if (it.state === "completed") m.push({ label: "Open", run: () => api.openFile(id) });
    if (it.seeding) m.push({ label: "Stop seeding", run: () => st.stopSeeding(sel.filter((i) => items[i]?.seeding)) });
    if (it.fileName) m.push({ label: "Show in folder", run: () => api.showInFolder(id) });
    if (it.state === "queued") {
      m.push({ label: "Move to top", run: () => move(sel, queue.find((o) => !sel.includes(o.id))?.id ?? null) });
      m.push({ label: "Move to bottom", run: () => move(sel, null) });
    }
    if (["downloading", "queued", "waiting", "paused", "probing"].includes(it.state) && it.kind === "http") {
      m.push({ label: "Speed limit…", run: () => setLimiting({ ids: sel, current: it.speedLimit }) });
    }
    m.push({ label: "Details", run: () => onDetails(id) });
    m.push({ label: "Copy link", run: () => navigator.clipboard.writeText(it.url).then(() => toast("info", "Link copied.")) });
    m.push({ label: "Remove from list", run: () => st.remove(sel, false) });
    if (it.state === "completed") {
      m.push({ label: "Clear finished from the list", run: () => void clearCompleted() });
      m.push({ label: "Delete file", danger: true, run: () => onAskRemove(sel) });
    }
    return m;
  };

  const openMenu = (id: string, e: React.MouseEvent) => {
    e.preventDefault();
    if (!selection.has(id)) select(id, "one");
    // From the keyboard there is no pointer: open next to what had the focus.
    const r = e.clientX || e.clientY ? null : e.currentTarget.getBoundingClientRect();
    setMenu({ x: r ? r.left : e.clientX, y: r ? r.bottom : e.clientY, id });
  };

  // "Clear finished" sits with the first finished heading.
  const clearAt = entries.findIndex((e) => !("id" in e) && (e.group === "today" || e.group === "earlier"));

  return (
    <>
      <div className="list" ref={ref} role="grid" aria-label="Downloads">
        <div className="list-in" style={{ height: v.getTotalSize() }}>
          {v.getVirtualItems().map((vi) => {
            const e = entries[vi.index];
            const style = { transform: `translateY(${vi.start}px)` };
            if (!("id" in e)) {
              return (
                <div key={e.key} className="group" role="row" style={{ ...style, height: vi.size }}>
                  <h2>{e.label}</h2>
                  {vi.index === clearAt && finished && <Button variant="ghost" aria-label="Clear finished downloads from the list" onClick={() => void clearCompleted()}>Clear finished</Button>}
                </div>
              );
            }
            const id = e.id;
            const it = items[id];
            const st = useDownloads.getState();
            return (
              <DownloadRow
                key={id}
                item={it}
                selected={selection.has(id)}
                style={style}
                startsNext={queue[0]?.id === id}
                onSelect={(ev) => select(id, ev.shiftKey ? "range" : ev.ctrlKey || ev.metaKey ? "toggle" : "one")}
                onOpen={() =>
                  it.state === "completed" ? api.openFile(id)
                  : it.state === "linkExpired" ? onRefresh(id)
                  : ["paused", "failed"].includes(it.state) ? st.resume([id])
                  : it.state === "downloading" ? st.pause([id])
                  : undefined}
                onMenu={(ev) => openMenu(id, ev)}
                onRetry={() => st.resume([id])}
                onRefresh={() => onRefresh(id)}
                onCancel={() => onAskRemove([id])}
                draggable={reorderable && it.state === "queued"}
                onDragStart={(ev) => { ev.dataTransfer.setData("application/x-buddy-id", id); ev.dataTransfer.effectAllowed = "move"; }}
                onDragOver={(ev) => { if (reorderable && ev.dataTransfer.types.includes("application/x-buddy-id")) { ev.preventDefault(); setOver(id); } }}
                onDrop={(ev) => {
                  const dragged = ev.dataTransfer.getData("application/x-buddy-id");
                  setOver(null);
                  if (!reorderable || !dragged) return;
                  ev.preventDefault();
                  ev.stopPropagation();
                  if (dragged !== id) move(selection.has(dragged) ? [...selection] : [dragged], id);
                }}
                dropMark={over === id}
              />
            );
          })}
        </div>
      </div>
      {bar && <SelectionBar ids={selected.map((s) => s.id)} onAskRemove={onAskRemove} onDetails={onDetails} />}
      {limiting && <SpeedLimitDialog {...limiting} onClose={() => setLimiting(null)} />}
      {menu && items[menu.id] && <ContextMenu x={menu.x} y={menu.y} items={rowMenu(menu.id).map((i) => ({ ...i, run: () => { setMenu(null); i.run(); } }))} onClose={() => setMenu(null)} />}
    </>
  );
}

/** What can be done with everything that is selected. */
function SelectionBar({ ids, onAskRemove, onDetails }: { ids: string[]; onAskRemove(ids: string[]): void; onDetails(id: string): void }) {
  const { items, pause, resume, clearSelection } = useDownloads();
  const sel = ids.map((id) => items[id]).filter(Boolean);
  const resumable = sel.filter((s) => RESUMABLE.includes(s.state));
  const canPause = sel.some((s) => RUNNING.includes(s.state));
  return (
    <div className="selbar" role="toolbar" aria-label="Selected downloads">
      <span className="count">{sel.length} selected</span>
      {resumable.length > 0 && <Button variant="ghost" icon={<Play size={16} aria-hidden />} onClick={() => void resume(resumable.map((s) => s.id))}>Resume</Button>}
      {canPause && <Button variant="ghost" icon={<Pause size={16} aria-hidden />} onClick={() => void pause(ids)}>Pause</Button>}
      {sel.length === 1 && <Button variant="ghost" title="Details (Alt+Enter)" icon={<Info size={16} aria-hidden />} onClick={() => onDetails(sel[0].id)}>Details</Button>}
      <Button variant="ghost" title="Remove (Delete)" icon={<Trash2 size={16} aria-hidden />} onClick={() => onAskRemove(ids)}>Remove</Button>
      <IconButton label="Clear selection" icon={<X size={16} aria-hidden />} onClick={clearSelection} />
    </div>
  );
}
