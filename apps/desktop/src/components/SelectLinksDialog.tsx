import clsx from "clsx";
import { useMemo, useState } from "react";
import { api, errText } from "../api";
import { headersOf, kindOf, nameOf, type LinkKind } from "../browsers";
import { useDownloads } from "../store";
import type { AddBatch } from "../types";
import { Button, Dialog } from "./ui";

const CHIPS: [LinkKind | "all", string][] = [["all", "All"], ["archive", "Archives"], ["video", "Video"], ["audio", "Audio"], ["document", "Documents"], ["image", "Images"]];
const SHOW = 500;

/** "Download all links": tick what you want from the page. */
export function SelectLinksDialog({ batch, onClose }: { batch: AddBatch; onClose(): void }) {
  const settings = useDownloads((s) => s.settings);
  const toast = useDownloads((s) => s.toast);
  const rows = useMemo(() => {
    const seen = new Set<string>();
    return batch.links.filter((l) => !seen.has(l.url) && seen.add(l.url)).map((l) => ({ ...l, name: l.text.trim() || nameOf(l.url), kind: kindOf(l.url) }));
  }, [batch]);
  const [kind, setKind] = useState<LinkKind | "all">("all");
  const [q, setQ] = useState("");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [dir, setDir] = useState(settings?.downloadDir ?? "");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");

  const shown = useMemo(() => {
    const needle = q.trim().toLowerCase();
    return rows.filter((r) => (kind === "all" || r.kind === kind) && (!needle || r.name.toLowerCase().includes(needle) || r.url.toLowerCase().includes(needle)));
  }, [rows, kind, q]);
  const toggle = (u: string) => setPicked((p) => { const n = new Set(p); n.has(u) ? n.delete(u) : n.add(u); return n; });
  const allShown = shown.length > 0 && shown.every((r) => picked.has(r.url));

  const go = async () => {
    setBusy(true);
    setErr("");
    const headers = headersOf(batch);
    let added = 0, failed = 0;
    for (const r of rows.filter((r) => picked.has(r.url))) {
      try {
        await api.addDownload({ url: r.url, dir: dir || undefined, connections: settings?.maxConnections, start: true, headers, source: batch.browser });
        added++;
      } catch { failed++; }
    }
    if (added === 0) { setBusy(false); return setErr(errText("None of the links could be added. Check that they are web links.")); }
    toast("success", `Added ${added} download${added === 1 ? "" : "s"}${failed ? ` (${failed} skipped)` : ""}.`);
    onClose();
  };

  return (
    <Dialog
      title="Select links to download"
      wide
      onClose={onClose}
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={picked.size === 0} loading={busy} onClick={go}>{`Download ${picked.size} file${picked.size === 1 ? "" : "s"}`}</Button>
        </>
      }
    >
      <div className="chips" role="group" aria-label="Filter by type">
        {CHIPS.map(([k, label]) => (
          <button type="button" key={k} className={clsx("chip", kind === k && "on")} aria-pressed={kind === k} onClick={() => setKind(k)}>{label}{k === "all" ? ` ${rows.length}` : ` ${rows.filter((r) => r.kind === k).length}`}</button>
        ))}
      </div>
      <div className="field"><input type="text" placeholder="Filter by name or link" aria-label="Filter links" value={q} onChange={(e) => setQ(e.target.value)} /></div>
      <label className="selall"><input type="checkbox" checked={allShown} onChange={() => setPicked((p) => { const n = new Set(p); shown.forEach((r) => (allShown ? n.delete(r.url) : n.add(r.url))); return n; })} /> Select all matching ({shown.length})</label>
      <div className="linklist" role="list">
        {shown.slice(0, SHOW).map((r) => (
          <label key={r.url} className="linkrow" role="listitem">
            <input type="checkbox" checked={picked.has(r.url)} onChange={() => toggle(r.url)} />
            <span className="n" title={r.name}>{r.name}</span>
            <span className="k">{r.kind === "other" ? "" : r.kind}</span>
            <span className="u" title={r.url}>{r.url}</span>
          </label>
        ))}
        {shown.length > SHOW && <p className="help" style={{ margin: 8 }}>Showing the first {SHOW}. Use the filter to narrow the list.</p>}
        {shown.length === 0 && <p className="help" style={{ margin: 8 }}>No links match.</p>}
      </div>
      <div className="field">
        <label htmlFor="sl-dir">Folder</label>
        <div className="with-btn">
          <input id="sl-dir" type="text" value={dir} onChange={(e) => setDir(e.target.value)} />
          <Button onClick={async () => { const d = await api.pickFolder(dir); if (d) setDir(d); }}>Browse</Button>
        </div>
      </div>
      {err && <div className="info bad" role="alert">{err}</div>}
    </Dialog>
  );
}
