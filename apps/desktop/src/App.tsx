import clsx from "clsx";
import { useEffect, useState } from "react";
import { api, listenAll } from "./api";
import { AddDialog } from "./components/AddDialog";
import { MediaDialog } from "./components/MediaDialog";
import { DetailsPanel } from "./components/DetailsPanel";
import { DownloadList } from "./components/DownloadList";
import { RefreshDialog } from "./components/RefreshDialog";
import { SelectLinksDialog } from "./components/SelectLinksDialog";
import { Sidebar } from "./components/Sidebar";
import { SettingsDialog } from "./components/SettingsDialog";
import { TorrentDialog } from "./components/TorrentDialog";
import { FinishCountdown } from "./components/FinishCountdown";
import { Toolbar } from "./components/Toolbar";
import { UpdateBar, useUpdateCheck } from "./components/UpdateBar";
import { Button, Dialog, Toasts } from "./components/ui";
import { browserName, initFromRequest, mediaFromRequest, type AddInit } from "./browsers";
import { isLink, isTorrent, isTorrentFile } from "./format";
import { warm } from "./links";
import { msg } from "./messages";
import { applyTheme, useDownloads } from "./store";
import type { AddBatch, FinishAction, MediaInit } from "./types";

let listening = false; // register the Tauri listeners once, even under StrictMode

/** A link waiting for the Add dialog or, for a torrent, the file picker. */
type Pending = AddInit & { key: number; torrent: boolean };
let keys = 0;

export default function App() {
  const st = useDownloads();
  // Shown one at a time, so a second request never replaces or mixes with the first.
  const [pending, setPending] = useState<Pending[]>([]);
  const [finishing, setFinishing] = useState<{ action: FinishAction; seconds: number } | null>(null);
  // Magnet links and .torrent files get the file picker, everything else the Add dialog.
  const ask = (init: AddInit, torrent = isTorrent(init.url)) => {
    const key = ++keys;
    setPending((q) => [...q, { ...init, key, torrent }]);
  };
  const setAdding = (url: string) => ask({ url: url.trim() });
  const openedByTheSystem = () => void api.takeOpened().then((s) => s && ask({ url: s }, true));
  const next = pending[0];
  const done = () => setPending((q) => q.filter((p) => p.key !== next.key));
  const [links, setLinks] = useState<AddBatch | null>(null);
  // Video windows take turns too. Asking for the same link again starts its window over, with the newer sign-in.
  const [videos, setVideos] = useState<(MediaInit & { key: number })[]>([]);
  const openVideo = (m: MediaInit) => {
    const v = { ...m, key: ++keys };
    setVideos((q) => (q.some((o) => o.url === v.url) ? q.map((o) => (o.url === v.url ? v : o)) : [...q, v]));
  };
  const video = videos[0];
  const closeVideo = () => setVideos((q) => q.filter((v) => v.key !== video.key));
  const [settings, setSettings] = useState(false);
  const [removing, setRemoving] = useState<string[] | null>(null);
  const [refreshing, setRefreshing] = useState<string | null>(null);
  const [details, setDetails] = useState<string | null>(null);
  const ready = st.settings != null;
  useUpdateCheck(st.settings?.checkUpdates ?? false);

  useEffect(() => {
    const s = useDownloads.getState();
    s.init();
    if (listening) return;
    listening = true;
    openedByTheSystem();
    listenAll({
      added: s.onAdded, state: s.onState, progress: s.onProgress, verify: s.onVerify, removed: s.onRemoved,
      network: (online) => useDownloads.setState({ online }),
      notice: (_id, message) => s.toast("info", message),
      trayHint: () => s.toast("info", msg.trayHint),
      openAdd: (r) => ask(initFromRequest(r), isTorrent(r.url) || isTorrentFile(r.mime, r.fileName)),
      selectLinks: (b) => setLinks(b),
      openMedia: (r) => openVideo(mediaFromRequest(r)),
      openTorrent: openedByTheSystem,
      queueFinished: (e) => setFinishing(e),
      settings: (c) => { useDownloads.setState({ settings: c }); applyTheme(c.theme); },
      captured: (e) =>
        e.refreshed
          ? s.toast("success", `Continuing ${e.fileName} with the new link.`)
          : s.toast("info", `Captured from ${browserName(e.browser)}: ${e.fileName}`, { label: "Undo", run: () => useDownloads.getState().remove([e.id], true) }),
    });
  }, []);

  // Keyboard shortcuts, paste and drag-and-drop of links.
  useEffect(() => {
    const modal = () => !!document.querySelector(".overlay");
    const typing = () => /^(INPUT|SELECT|TEXTAREA)$/.test(document.activeElement?.tagName ?? "");
    const onControl = () => !!document.activeElement?.closest("button, summary");
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const s = useDownloads.getState();
      if (modal()) return;
      if (mod && e.key === "n") { e.preventDefault(); setAdding(""); }
      else if (mod && e.key === ",") { e.preventDefault(); setSettings(true); }
      else if (typing()) return;
      else if (onControl() && (e.key === " " || (e.key === "Enter" && !e.altKey))) return; // the button's own keys
      else if (mod && e.key === "a") {
        e.preventDefault();
        s.selectAll();
        // Space and Enter are now meant for what is selected, not for a button that still had the focus.
        if (onControl()) (document.activeElement as HTMLElement).blur();
      }
      else if (e.key === " " && s.selection.size) {
        e.preventDefault();
        const sel = [...s.selection].map((id) => s.items[id]);
        if (sel.every((i) => ["paused", "failed", "waiting"].includes(i.state))) s.resume(sel.map((i) => i.id));
        else s.pause(sel.map((i) => i.id));
      } else if (e.key === "Delete" && s.selection.size) setRemoving([...s.selection]);
      else if (e.key === "Enter" && e.altKey && s.selection.size === 1) setDetails([...s.selection][0]);
      else if (e.key === "Enter" && s.selection.size === 1) { const i = s.items[[...s.selection][0]]; if (i.state === "completed") api.openFile(i.id); }
      else if (e.key === "Escape") s.clearSelection();
    };
    const onPaste = (e: ClipboardEvent) => {
      const t = e.clipboardData?.getData("text")?.trim() ?? "";
      const several = t.split(/\s+/).filter(isLink).length > 1;
      // Cancelled: the header field has taken this link already.
      if (!e.defaultPrevented && !modal() && !typing() && (isLink(t) || isTorrent(t) || several)) setAdding(t);
    };
    const onDrop = (e: DragEvent) => {
      e.preventDefault();
      const t = (e.dataTransfer?.getData("text/uri-list") || e.dataTransfer?.getData("text/plain") || "").split("\n")[0].trim();
      if (isLink(t) || isTorrent(t)) setAdding(t);
    };
    const over = (e: DragEvent) => e.preventDefault();
    // Coming back to the window usually means a link is about to be pasted.
    window.addEventListener("focus", warm);
    window.addEventListener("keydown", onKey);
    window.addEventListener("paste", onPaste);
    window.addEventListener("drop", onDrop);
    window.addEventListener("dragover", over);
    return () => { window.removeEventListener("focus", warm); window.removeEventListener("keydown", onKey); window.removeEventListener("paste", onPaste); window.removeEventListener("drop", onDrop); window.removeEventListener("dragover", over); };
  }, []);

  if (!ready) return null;
  const doomed = removing?.map((id) => st.items[id]).filter(Boolean) ?? [];
  const anyDone = doomed.some((d) => d.state === "completed");
  const open = details && st.items[details] ? details : null;
  return (
    <div className="app">
      <Toolbar onAdd={setAdding} onSettings={() => setSettings(true)} />
      <UpdateBar />
      <div className={clsx("body", open && "with-details")}>
        <Sidebar />
        <main className="main">
          <DownloadList onAskRemove={setRemoving} onRefresh={setRefreshing} onDetails={setDetails} detailsId={open} />
        </main>
        {open && <DetailsPanel id={open} onClose={() => setDetails(null)} onRefresh={setRefreshing} />}
      </div>
      {refreshing && <RefreshDialog id={refreshing} onClose={() => setRefreshing(null)} />}
      {next && (next.torrent
        ? <TorrentDialog key={next.key} source={next.url} onClose={done} />
        : <AddDialog key={next.key} initialUrl={next.url} init={next} onClose={done} onVideo={(m) => { done(); openVideo(m); }} onTorrent={(url) => setPending((q) => q.map((p) => (p.key === next.key ? { ...p, url, torrent: true } : p)))} />)}
      {finishing && <FinishCountdown {...finishing} onDone={() => setFinishing(null)} onCancel={() => { void api.cancelFinish(); setFinishing(null); }} />}
      {video && <MediaDialog key={video.key} init={video} onClose={closeVideo} onDirect={(url) => { closeVideo(); ask({ ...video, url, direct: true }); }} />}
      {links && <SelectLinksDialog batch={links} onClose={() => setLinks(null)} />}
      {settings && <SettingsDialog onClose={() => setSettings(false)} />}
      {removing && doomed.length > 0 && (
        <Dialog
          title={msg.confirmRemove(doomed.length)}
          onClose={() => setRemoving(null)}
          actions={
            <>
              <Button variant="ghost" onClick={() => setRemoving(null)}>Cancel</Button>
              <Button variant={anyDone ? "secondary" : "primary"} onClick={() => { st.remove(removing, false); setRemoving(null); }}>Remove from list</Button>
              {anyDone && <Button variant="danger" onClick={() => { st.remove(removing, true); setRemoving(null); }}>Delete file</Button>}
            </>
          }
        >
          <p className="muted">{msg.removeHint}</p>
        </Dialog>
      )}
      <Toasts />
    </div>
  );
}
