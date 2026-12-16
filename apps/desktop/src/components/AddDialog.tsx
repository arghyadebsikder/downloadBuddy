import { CheckCircle2, AlertTriangle, Loader2, XCircle } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, errText } from "../api";
import { browserName, type AddInit } from "../browsers";
import { isLink, isTorrent, isTorrentFile, isYouTube } from "../format";
import { formatSize } from "../format";
import { msg } from "../messages";
import { useDownloads } from "../store";
import type { MediaInit, ProbeInfo } from "../types";
import { Button, Dialog } from "./ui";

type Check = { s: "idle" } | { s: "checking" } | { s: "ok"; info: ProbeInfo } | { s: "bad"; message: string };

export function AddDialog({ initialUrl, init, onClose, onVideo, onTorrent }: { initialUrl: string; init?: AddInit; onClose(): void; onVideo?(init: MediaInit): void; onTorrent?(source: string): void }) {
  const settings = useDownloads((s) => s.settings);
  const [url, setUrl] = useState(initialUrl);
  const [name, setName] = useState(init?.fileName ?? "");
  const [dir, setDir] = useState(localStorage.getItem("lastDir") || settings?.downloadDir || "");
  const [sum, setSum] = useState("");
  const [dupAsked, setDupAsked] = useState(false);
  const items = useDownloads((s) => s.items);
  const [check, setCheck] = useState<Check>({ s: "idle" });
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const seq = useRef(0);
  const edited = useRef(!!init?.fileName);

  useEffect(() => {
    const n = ++seq.current;
    if (isTorrent(url) && onTorrent) return onTorrent(url.trim());
    // A YouTube link is a video page, never a file: skip the "this is a web page" step.
    // Waiting a moment keeps a link that is being typed from opening half written.
    if (onVideo && isYouTube(url)) {
      setCheck({ s: "checking" });
      const t = setTimeout(() => onVideo({ url: url.trim(), headers: init?.headers, source: init?.source }), 600);
      return () => clearTimeout(t);
    }
    if (!isLink(url)) return setCheck({ s: "idle" });
    setCheck({ s: "checking" });
    const t = setTimeout(async () => {
      try {
        const info = await api.probeUrl(url.trim(), dir || undefined, init?.headers);
        if (n !== seq.current) return;
        if (onTorrent && isTorrentFile(info.mime, info.baseName)) return onTorrent(url.trim());
        setCheck({ s: "ok", info });
        if (!edited.current) setName(info.suggestedName);
      } catch (e) {
        if (n === seq.current) setCheck({ s: "bad", message: errText(e) });
      }
    }, 300);
    return () => clearTimeout(t);
  }, [url, dir]);

  const dup = Object.values(items).find((i) => i.url === url.trim() && i.state !== "failed");
  const add = async (start: boolean, startNow = false) => {
    if (dup && !dupAsked) return setDupAsked(true); // ask once before adding the same link again
    setBusy(true);
    setErr("");
    try {
      await api.addDownload({ url: url.trim(), dir: dir || undefined, fileName: name || undefined, connections: settings?.maxConnections, start, startNow, checksum: sum.trim() || undefined, headers: init?.headers, source: init?.source });
      localStorage.setItem("lastDir", dir);
      onClose();
    } catch (e) {
      setErr(errText(e));
      setBusy(false);
    }
  };

  const valid = isLink(url);
  const info = check.s === "ok" ? check.info : null;
  const conns = info?.ranges ? Math.min(settings?.maxConnections ?? 8, 16) : 1;
  return (
    <Dialog
      title="Add download"
      onClose={onClose}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          {onTorrent && <Button onClick={async () => { const f = await api.pickTorrentFile(); if (f) onTorrent(f); }}>Open .torrent file</Button>}
          <Button disabled={!valid} loading={busy} onClick={() => add(false)}>Add paused</Button>
          <Button disabled={!valid} loading={busy} onClick={() => add(true)}>Add to queue</Button>
          <Button variant="primary" disabled={!valid} loading={busy} onClick={() => add(true, true)}>{check.s === "bad" ? "Try anyway" : "Download"}</Button>
        </>
      }
    >
      {init?.source && <div className="info wait">Sent from {browserName(init.source)}, using your browser's sign-in for this site.</div>}
      <div className="field">
        <label htmlFor="add-url">Link</label>
        <input id="add-url" type="text" value={url} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === "Enter" && valid && !busy && add(true, true)} />
        {url && !valid && <span className="msg">{msg.invalidLink}</span>}
      </div>
      <div className="field">
        <label htmlFor="add-name">Save as</label>
        <input id="add-name" type="text" value={name} onChange={(e) => { edited.current = true; setName(e.target.value); }} onKeyDown={(e) => e.key === "Enter" && valid && !busy && add(true)} />
        {info && info.baseName !== info.suggestedName && name === info.suggestedName && <span className="help">{msg.nameExists(info.suggestedName)}</span>}
      </div>
      <div className="field">
        <label htmlFor="add-dir">Folder</label>
        <div className="with-btn">
          <input id="add-dir" type="text" value={dir} onChange={(e) => setDir(e.target.value)} />
          <Button onClick={async () => { const d = await api.pickFolder(dir); if (d) setDir(d); }}>Browse</Button>
        </div>
        {settings?.categoryFolders && dir === settings.downloadDir && <span className="help">Saved in a folder for its type here: Video, Music, Documents, Compressed, Programs, Images or Other. Pick another folder to save everything there.</span>}
      </div>
      <div className="field">
        <label htmlFor="add-sum">Checksum (optional)</label>
        <input id="add-sum" type="text" placeholder="SHA-256, SHA-1 or MD5" value={sum} onChange={(e) => setSum(e.target.value)} />
        <span className="help">{msg.checksumHint}</span>
      </div>
      {dup && dupAsked && <div className="info warn"><AlertTriangle size={16} />{msg.duplicate(dup.state)}</div>}
      {check.s === "checking" && <div className="info wait"><Loader2 size={16} className="spin" />{msg.checking}</div>}
      {info && /html|xml/i.test(info.mime ?? "") && !/mpegurl|dash/i.test(info.mime ?? "") && onVideo && (
        <div className="info warn"><AlertTriangle size={16} />This is a web page, not a file.
          <Button onClick={() => onVideo({ url: url.trim(), headers: init?.headers, source: init?.source })}>Find the video on this page</Button></div>
      )}
      {info && info.ranges && <div className="info ok"><CheckCircle2 size={16} />{info.size != null ? `${formatSize(info.size)} · ` : ""}✓ Resumable · {conns} connections</div>}
      {info && !info.ranges && <div className="info warn"><AlertTriangle size={16} />{info.size != null ? `${formatSize(info.size)} · ` : ""}{msg.notResumable}</div>}
      {check.s === "bad" && <div className="info bad"><XCircle size={16} />{check.message}</div>}
      {err && <div className="info bad"><XCircle size={16} />{err}</div>}
    </Dialog>
  );
}
