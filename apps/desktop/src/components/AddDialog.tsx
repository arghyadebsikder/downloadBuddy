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
  // Sign-in for servers that ask for a username and password (HTTP Basic), and "replace the old file".
  const [user, setUser] = useState("");
  const [pass, setPass] = useState("");
  const [loginTick, setLoginTick] = useState(0);
  const [loginOpen, setLoginOpen] = useState(false);
  const [replace, setReplace] = useState(false);
  const [dupAsked, setDupAsked] = useState(false);
  const items = useDownloads((s) => s.items);
  const [check, setCheck] = useState<Check>({ s: "idle" });
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const seq = useRef(0);
  const edited = useRef(!!init?.fileName);

  // Several links, one per line, are added together to the queue.
  const links = url.split(/\s+/).filter(isLink);
  const batch = links.length > 1;
  const headers = (): [string, string][] | undefined => {
    const h = [...(init?.headers ?? [])];
    if (user) h.push(["Authorization", "Basic " + btoa(unescape(encodeURIComponent(`${user}:${pass}`)))]);
    return h.length ? h : undefined;
  };

  useEffect(() => {
    const n = ++seq.current;
    if (batch) return setCheck({ s: "idle" });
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
        const info = await api.probeUrl(url.trim(), dir || undefined, headers());
        if (n !== seq.current) return;
        if (onTorrent && isTorrentFile(info.mime, info.baseName)) return onTorrent(url.trim());
        setCheck({ s: "ok", info });
        if (!edited.current) setName(info.suggestedName);
      } catch (e) {
        if (n === seq.current) {
          const message = errText(e);
          setCheck({ s: "bad", message });
          if (/username and password/i.test(message)) setLoginOpen(true);
        }
      }
    }, 300);
    return () => clearTimeout(t);
  }, [url, dir, loginTick]);

  const dup = Object.values(items).find((i) => i.url === url.trim() && i.state !== "failed");
  const add = async (start: boolean, startNow = false) => {
    if (dup && !dupAsked && !batch) return setDupAsked(true); // ask once before adding the same link again
    setBusy(true);
    setErr("");
    try {
      if (batch) {
        for (const l of links) await api.addDownload({ url: l, dir: dir || undefined, connections: settings?.maxConnections, start, headers: headers(), source: init?.source });
        localStorage.setItem("lastDir", dir);
        return onClose();
      }
      await api.addDownload({ url: url.trim(), dir: dir || undefined, fileName: name || undefined, connections: settings?.maxConnections, start, startNow, checksum: sum.trim() || undefined, headers: headers(), source: init?.source, replaceExisting: replace || undefined });
      localStorage.setItem("lastDir", dir);
      onClose();
    } catch (e) {
      setErr(errText(e));
      setBusy(false);
    }
  };

  const valid = batch || isLink(url);
  const info = check.s === "ok" ? check.info : null;
  const taken = !!info && info.baseName !== info.suggestedName && name === info.suggestedName;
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
          <Button disabled={!valid} loading={busy} onClick={() => add(true)}>{batch ? `Add ${links.length} to queue` : "Add to queue"}</Button>
          {!batch && <Button variant="primary" disabled={!valid} loading={busy} onClick={() => add(true, true)}>{check.s === "bad" ? "Try anyway" : "Download"}</Button>}
        </>
      }
    >
      {init?.source && <div className="info wait">Sent from {browserName(init.source)}, using your browser's sign-in for this site.</div>}
      <div className="field">
        <label htmlFor="add-url">Link</label>
        <textarea id="add-url" rows={Math.min(5, Math.max(1, url.trim().split(/\n/).length))} value={url} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); if (valid && !busy) void add(true, !batch); } }} />
        {url && !valid && <span className="msg">{msg.invalidLink}</span>}
        {batch && <span className="help">{msg.batch(links.length)}</span>}
      </div>
      {!batch && <div className="field">
        <label htmlFor="add-name">Save as</label>
        <input id="add-name" type="text" value={name} onChange={(e) => { edited.current = true; setReplace(false); setName(e.target.value); }} onKeyDown={(e) => e.key === "Enter" && valid && !busy && add(true)} />
        {taken && !replace && <span className="help">{msg.nameExists(info!.suggestedName)}</span>}
        {(taken || replace) && (
          <div className="chips">
            <button type="button" className={"chip" + (!replace ? " on" : "")} aria-pressed={!replace} onClick={() => { setReplace(false); if (info) setName(info.suggestedName); }}>Keep both</button>
            <button type="button" className={"chip" + (replace ? " on" : "")} aria-pressed={replace} onClick={() => { setReplace(true); if (info) setName(info.baseName); }}>Replace the old file</button>
          </div>
        )}
      </div>}
      <div className="field">
        <label htmlFor="add-dir">Folder</label>
        <div className="with-btn">
          <input id="add-dir" type="text" value={dir} onChange={(e) => setDir(e.target.value)} />
          <Button onClick={async () => { const d = await api.pickFolder(dir); if (d) setDir(d); }}>Browse</Button>
        </div>
        {settings?.categoryFolders && dir === settings.downloadDir && <span className="help">Saved in a folder for its type here: Video, Music, Documents, Compressed, Programs, Images or Other. Pick another folder to save everything there.</span>}
      </div>
      {!batch && <div className="field">
        <label htmlFor="add-sum">Checksum (optional)</label>
        <input id="add-sum" type="text" placeholder="SHA-256, SHA-1 or MD5" value={sum} onChange={(e) => setSum(e.target.value)} />
        <span className="help">{msg.checksumHint}</span>
      </div>}
      <div className="field">
        <button type="button" className="link" aria-expanded={loginOpen} onClick={() => setLoginOpen((o) => !o)}>{loginOpen ? "Hide sign-in" : "This site needs a username and password"}</button>
        {loginOpen && (
          <>
            <div className="with-btn">
              <input type="text" aria-label="Username" placeholder="Username" autoComplete="off" value={user} onChange={(e) => setUser(e.target.value)} />
              <input type="password" aria-label="Password" placeholder="Password" autoComplete="off" value={pass} onChange={(e) => setPass(e.target.value)} />
              <Button disabled={!user} onClick={() => setLoginTick((n) => n + 1)}>Check</Button>
            </div>
            <span className="help">{msg.loginHint}</span>
          </>
        )}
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
