import { AlertTriangle, CheckCircle2, Loader2, XCircle } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, errText } from "../api";
import { browserName, type AddInit } from "../browsers";
import { isLink, isTorrent, isTorrentFile } from "../format";
import { formatSize } from "../format";
import { classOf } from "../links";
import { msg } from "../messages";
import { useDownloads } from "../store";
import type { LinkClass, MediaInit, ProbeInfo } from "../types";
import { Button, Dialog, onEnter } from "./ui";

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
  // A link that is typed gets a moment to be finished; a pasted or shared one doesn't wait.
  const typed = useRef(false);
  const known = useRef<{ url: string; cls: LinkClass } | null>(null);
  // A link we were handed may be a video: show nothing until that is known (no network involved).
  const [classing, setClassing] = useState(() => !!onVideo && !init?.direct && isLink(initialUrl) && !isTorrent(initialUrl));

  // Several links, one per line, are added together to the queue.
  const links = url.split(/\s+/).filter(isLink);
  const batch = links.length > 1;
  const headers = (): [string, string][] | undefined => {
    const h = [...(init?.headers ?? [])];
    if (user) h.push(["Authorization", "Basic " + btoa(unescape(encodeURIComponent(`${user}:${pass}`)))]);
    return h.length ? h : undefined;
  };
  const toVideo = () => onVideo?.({ url: url.trim(), headers: init?.headers, source: init?.source });

  useEffect(() => {
    const n = ++seq.current;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const stop = () => clearTimeout(timer);
    if (batch) { setClassing(false); return setCheck({ s: "idle" }); }
    if (isTorrent(url) && onTorrent) return onTorrent(url.trim());
    if (!isLink(url)) { setClassing(false); return setCheck({ s: "idle" }); }
    setCheck({ s: "checking" });
    const probe = () => {
      timer = setTimeout(async () => {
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
    };
    // A link the video lookup has already called a plain file would only go round in circles.
    if (!onVideo || (init?.direct && url === initialUrl)) { probe(); return stop; }
    // A video page is never a file: it goes to the video window without asking the server first.
    void classOf(url.trim()).then((cls) => {
      if (n !== seq.current) return;
      known.current = { url: url.trim(), cls };
      if (cls === "other") { setClassing(false); probe(); } else timer = setTimeout(toVideo, typed.current ? 650 : 0);
    });
    return () => { seq.current++; stop(); };
  }, [url, dir, loginTick]);

  const dup = Object.values(items).find((i) => i.url === url.trim() && i.state !== "failed");
  const add = async (start: boolean, startNow = false) => {
    // Pressed before the typing pause was over: a video page still goes to the video window.
    if (!batch && onVideo && known.current?.url === url.trim() && known.current.cls !== "other") return toVideo();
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
  const size = info?.size != null ? `${formatSize(info.size)}. ` : "";
  if (classing) return null;
  return (
    <Dialog
      title="Add download"
      onClose={onClose}
      wide
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button disabled={!valid} loading={busy} onClick={() => add(false)}>Add paused</Button>
          <Button disabled={!valid} loading={busy} onClick={() => add(true)}>{batch ? `Add ${links.length} to queue` : "Add to queue"}</Button>
          {!batch && <Button variant="primary" disabled={!valid} loading={busy} onClick={() => add(true, true)}>{check.s === "bad" ? "Try anyway" : "Download"}</Button>}
        </>
      }
    >
      {init?.source && <div className="info box">Sent from {browserName(init.source)}, using your browser's sign-in for this site.</div>}
      <div className="field">
        <label htmlFor="add-url">Link</label>
        <textarea id="add-url" rows={Math.min(5, Math.max(1, url.trim().split(/\n/).length))} value={url}
          onChange={(e) => { typed.current = !/^insertFrom(Paste|Drop)/.test((e.nativeEvent as InputEvent).inputType ?? ""); setUrl(e.target.value); }}
          onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); if (valid && !busy) void add(true, !batch); } }} />
        {url && !valid && <span className="msg">{msg.invalidLink}</span>}
        {batch && <span className="help">{msg.batch(links.length)}</span>}
        {onTorrent && <button type="button" className="link" onClick={async () => { const f = await api.pickTorrentFile(); if (f) onTorrent(f); }}>Open .torrent file</button>}
      </div>
      {dup && dupAsked && <div className="info warn" role="alert"><AlertTriangle size={16} aria-hidden />{msg.duplicate(dup.state)}</div>}
      {check.s === "checking" && <div className="info" role="status"><Loader2 size={16} className="spin" aria-hidden />{msg.checking}</div>}
      {info && /html|xml/i.test(info.mime ?? "") && !/mpegurl|dash/i.test(info.mime ?? "") && onVideo && (
        <div className="info box warn"><AlertTriangle size={16} aria-hidden />This is a web page, not a file.
          <Button onClick={toVideo}>Find the video on this page</Button></div>
      )}
      {info && info.ranges && <div className="info"><CheckCircle2 size={16} aria-hidden />{size}Resumable, {conns} connections</div>}
      {info && !info.ranges && <div className="info warn"><AlertTriangle size={16} aria-hidden />{size}{msg.notResumable}</div>}
      {check.s === "bad" && <div className="info bad" role="alert"><XCircle size={16} aria-hidden />{check.message}</div>}
      {err && <div className="info bad" role="alert"><XCircle size={16} aria-hidden />{err}</div>}
      {!batch && <div className="field">
        <label htmlFor="add-name">Save as</label>
        <input id="add-name" type="text" value={name} onChange={(e) => { edited.current = true; setReplace(false); setName(e.target.value); }} onKeyDown={onEnter(() => { if (valid && !busy) void add(true); })} />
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
    </Dialog>
  );
}
