import { CircleSlash, Loader2, Lock, SquarePlay, XCircle } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, errText } from "../api";
import { formatSize, hostOf } from "../format";
import { classOf } from "../links";
import { useDownloads } from "../store";
import { CHOICES, HEIGHT, LABEL, instantList, pickPreset, qualityLabel, qualityList, shortLabel } from "../media";
import type { FormatInfo, LinkClass, MediaInfo, MediaInit, MediaSpec, Preset, Preview, Resolution, StreamInfo } from "../types";
import { Button, Dialog } from "./ui";
import { FolderRow } from "./FolderRow";
import { ToolsPanel } from "./ToolsPanel";

const duration = (s: number | null) => (s == null ? "" : `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`);
const join = (...parts: (string | null | undefined)[]) => parts.filter(Boolean).join(", ");

interface Props {
  init: MediaInit;
  onClose(): void;
  /** The link turned out to be a normal file. */
  onDirect(url: string): void;
}

/** Picture, title and "who, which site" at the top of the window. No title yet: grey bars. */
function Head({ thumbnail, title, meta }: { thumbnail?: string | null; title?: string | null; meta: string }) {
  const [broken, setBroken] = useState<string | null>(null);
  return (
    <div className="mhead">
      {thumbnail && thumbnail !== broken
        ? <img className="shot" src={thumbnail} alt="" onError={() => setBroken(thumbnail)} />
        : <span className="shot" aria-hidden><SquarePlay size={28} strokeWidth={1.5} /></span>}
      <div>
        {title ? <h1>{title}</h1> : <><span className="skel" style={{ width: "90%" }} role="img" aria-label="Title is loading" /><br /><span className="skel" style={{ width: "55%" }} aria-hidden /></>}
        <div className="meta">{meta}</div>
      </div>
    </div>
  );
}

interface Choice {
  id: string;
  label: string;
  /** Shown at the right: the size, or a grey bar while it is on its way. */
  size?: React.ReactNode;
}

/** The radio list of qualities. Enter on a choice starts the download. */
function Choices({ items, value, onPick, onEnter }: { items: Choice[]; value: string | null; onPick(id: string): void; onEnter(): void }) {
  const ref = useRef<HTMLDivElement>(null);
  // The list takes the keyboard when it appears: the person has had no time to go anywhere else.
  useEffect(() => {
    const at = document.activeElement;
    if (!at || at === document.body || at.classList.contains("dialog") || at.closest(".actions")) ref.current?.querySelector<HTMLInputElement>("input:checked")?.focus();
  }, []);
  return (
    <div className="choices" role="radiogroup" aria-label="Quality" ref={ref} onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); onEnter(); } }}>
      {items.map((c) => (
        <label key={c.id} className={c.id === value ? "choice on" : "choice"}>
          <input type="radio" name="q" checked={c.id === value} onChange={() => onPick(c.id)} data-autofocus={c.id === value || undefined} />
          <span className="what">{c.label}</span>
          {c.size && <span className="size">{c.size}</span>}
        </label>
      ))}
    </div>
  );
}

export function MediaDialog({ init, onClose, onDirect }: Props) {
  const settings = useDownloads((s) => s.settings);
  const toast = useDownloads((s) => s.toast);
  const [url] = useState(init.url);
  const [res, setRes] = useState<Resolution | null>(null);
  // Why the lookup failed, and why adding did: one must not wipe the other.
  const [lookupErr, setLookupErr] = useState("");
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  const [preset, setPreset] = useState<Preset>(settings?.mediaQuality ?? "best");
  const [formatId, setFormatId] = useState<string | null>(null);
  const [streamH, setStreamH] = useState<number | null | "audio">(null);
  const [subs, setSubs] = useState(settings?.mediaSubs ?? false);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [dir, setDir] = useState(localStorage.getItem("lastDir") || settings?.downloadDir || "");
  // What can be shown before the lookup answers: the kind of link, and what the site says about it.
  const [cls, setCls] = useState<LinkClass | null>(null);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [ready, setReady] = useState(false);
  const [wholeList, setWholeList] = useState(false);
  const alive = useRef(true);
  const lookup = useRef(0);
  const added = useRef(false);
  const plain = useRef<string | null>(null);

  const headers = useMemo(
    () => (init.headers ?? []).filter(([k]) => settings?.mediaCookies !== false || k.toLowerCase() !== "cookie"),
    [init.headers, settings?.mediaCookies],
  );

  const resolve = (u = url, playlist = false) => {
    const n = ++lookup.current;
    // A late answer must not touch a window that was closed, or one that has asked again.
    const stale = () => !alive.current || n !== lookup.current;
    setRes(null); setErr(""); setLookupErr(""); setWholeList(playlist);
    api.mediaResolve(u, headers, playlist).then((r) => {
      if (stale()) return;
      // Once Download has been pressed, another window for the same link would be one too many.
      // That it is a plain file is kept, in case the add fails.
      if (r.kind === "direct" && added.current) { plain.current = u; return; }
      setRes(r);
      if (r.kind === "playlist") setPicked(new Set(r.entries.map((e) => e.url)));
      if (r.kind === "direct") onDirect(u);
    }).catch((e) => !stale() && setLookupErr(errText(e)));
  };

  useEffect(() => {
    alive.current = true;
    resolve();
    let timer: ReturnType<typeof setTimeout> | undefined;
    void classOf(url).then((c) => {
      if (!alive.current) return;
      setCls(c);
      if (c === "other") return;
      // Download waits for the title, but never longer than this.
      timer = setTimeout(() => setReady(true), 1500);
      void Promise.resolve()
        .then(() => api.mediaPreview(url, headers))
        .then((p) => { if (alive.current && p) setPreview(p); })
        .catch(() => {})
        .finally(() => { if (alive.current) setReady(true); });
    });
    return () => { alive.current = false; clearTimeout(timer); };
  }, []);

  const opts = { headers, dir: dir || undefined, source: init.source };
  const run = async (f: () => Promise<unknown>, done: string) => {
    if (added.current) return; // one add at a time, however fast the presses
    added.current = true;
    setBusy(true); setErr("");
    try { await f(); localStorage.setItem("lastDir", dir); toast("success", done); onClose(); } catch (e) {
      added.current = false;
      if (plain.current) return onDirect(plain.current);
      setErr(errText(e)); setBusy(false);
    }
  };
  const specOf = (title?: string | null, thumb?: string | null, live = false): MediaSpec => ({
    preset, formatId, container: settings?.mediaContainer ?? "mp4", subs, subLangs: "en.*,en", title, thumbnail: thumb, live,
  });
  const folder = <FolderRow dir={dir} onChange={setDir} kind={preset === "audioMp3" || preset === "audioM4a" ? "Music" : "Video"} />;
  const failed = (err || lookupErr) && <div className="info bad" role="alert"><XCircle size={16} aria-hidden />{err || lookupErr}</div>;
  const cancel = <Button variant="ghost" onClick={onClose}>Cancel</Button>;
  const main = (label: string, onClick: () => void, disabled = false) => <Button variant="primary" className="grow" loading={busy} disabled={disabled} onClick={onClick}>{label}</Button>;

  const host = hostOf(url);
  const early = <Head thumbnail={preview?.thumbnail} title={preview?.title ?? init.title} meta={join(preview?.uploader, host)} />;

  // One video on a known site: the choices are here before the lookup is.
  if (!res && !wholeList && cls === "video") {
    const waiting = !lookupErr && <span className="skel" style={{ width: 54 }} role="img" aria-label="Size is loading" />;
    const start = () => {
      if (!ready || busy) return;
      const title = preview?.title ?? null;
      void run(() => api.mediaAdd(url, { ...specOf(title, preview?.thumbnail ?? null), formatId: null }, opts), title ? `Downloading ${title}` : "Download started.");
    };
    return (
      <Dialog label="Download video" head={early} onClose={onClose} foot={folder} actions={<>{cancel}{main(`Download ${shortLabel(preset)}`, start, !ready)}</>}>
        <Choices items={instantList(settings?.mediaQuality ?? "best").map((p) => ({ id: p, label: LABEL[p], size: waiting }))} value={preset} onPick={(p) => setPreset(p as Preset)} onEnter={start} />
        {failed || <div className="help" role="status">{preset !== "best" && HEIGHT[preset] ? `You can press Download now. If the video has no ${shortLabel(preset)}, you get the closest it has. Sizes appear in a few seconds.` : "You can press Download now. Sizes appear in a few seconds."}</div>}
      </Dialog>
    );
  }

  if (!res) {
    const site = cls === "videoSite" || cls === "video"; // "video" here: its whole playlist was asked for
    return (
      <Dialog title="Download video" label="Download video" head={site && preview?.title ? early : undefined} onClose={onClose} actions={<Button onClick={onClose}>Close</Button>}>
        {lookupErr ? failed : <div className="info box" role="status"><Loader2 size={16} className="spin" aria-hidden />{site ? "Looking up the page…" : "Looking for the video…"}</div>}
      </Dialog>
    );
  }

  if (res.kind === "playlist") {
    const all = picked.size === res.entries.length;
    const n = picked.size;
    return (
      <Dialog title="Download playlist" wide onClose={onClose} foot={folder} actions={<>{cancel}{main(`Download ${n} ${n === 1 ? "video" : "videos"}`, () => void run(
        () => api.mediaAddPlaylist(res.entries.filter((e) => picked.has(e.url)).map((e) => [e.url, e.title]), specOf(), opts),
        `Added ${n} ${n === 1 ? "video" : "videos"}.`), n === 0)}</>}>
        <div className="muted">{join(res.title, `${res.entries.length} videos`)}</div>
        <label className="selall"><input type="checkbox" checked={all} onChange={(e) => setPicked(new Set(e.target.checked ? res.entries.map((x) => x.url) : []))} />Select all</label>
        <div className="plist" role="group" aria-label="Videos">
          {res.entries.map((e) => (
            <label key={e.url} className="prow"><input type="checkbox" checked={picked.has(e.url)} onChange={() => setPicked((p) => { const s = new Set(p); s.has(e.url) ? s.delete(e.url) : s.add(e.url); return s; })} /><span>{e.title}</span><span className="muted">{duration(e.duration)}</span></label>
          ))}
        </div>
        <div className="field"><label htmlFor="m-q">Quality</label>
          <select id="m-q" value={preset} onChange={(e) => setPreset(e.target.value as Preset)}>{CHOICES.map((p) => <option key={p} value={p}>{LABEL[p]}</option>)}</select></div>
        {failed}
      </Dialog>
    );
  }

  if (res.kind === "stream") {
    const s: StreamInfo = res;
    const start = () => void run(
      () => api.streamAdd(url, { height: typeof streamH === "number" ? streamH : null, audioOnly: streamH === "audio", title: init.title }, opts),
      s.live ? "Recording started." : "Download started.");
    const choices: Choice[] = [
      { id: "best", label: "Best quality" },
      ...s.heights.map((h) => ({ id: String(h), label: `${h}p` })),
      ...(s.hasAudioOnly ? [{ id: "audio", label: "Sound only" }] : []),
    ];
    return (
      <Dialog title={s.live ? "Record live stream" : "Download stream"} onClose={onClose} foot={folder} actions={<>{cancel}{main(s.live ? "Record live" : typeof streamH === "number" ? `Download ${streamH}p` : "Download", start)}</>}>
        <div className="muted">{join(`${s.format === "hls" ? "HLS" : "DASH"} stream`, duration(s.duration), s.live ? "live" : "", host)}</div>
        <Choices items={choices} value={streamH === null ? "best" : String(streamH)} onPick={(id) => setStreamH(id === "best" ? null : id === "audio" ? "audio" : Number(id))} onEnter={() => !busy && start()} />
        {failed}
      </Dialog>
    );
  }

  if (res.kind === "media") {
    const m: MediaInfo = res;
    const list = qualityList(m);
    // The person's choice stays; a video that hasn't got it gets the closest it has.
    const shown = pickPreset(preset, list);
    const start = () => void run(() => api.mediaAdd(m.url || url, { ...specOf(m.title, m.thumbnail ?? preview?.thumbnail, m.live), preset: shown }, opts), m.live ? "Recording started." : `Downloading ${m.title}`);
    return (
      <Dialog
        label={m.live ? "Record live video" : "Download video"}
        head={<Head thumbnail={m.thumbnail ?? preview?.thumbnail} title={m.title} meta={join(m.uploader, duration(m.duration), m.live ? "live" : "", host)} />}
        onClose={onClose}
        foot={folder}
        actions={<>{cancel}{main(m.live ? "Record live" : formatId ? "Download" : `Download ${shortLabel(shown)}`, start)}</>}
      >
        <Choices items={list.map((q) => ({ id: q.preset, label: qualityLabel(q), size: q.size ? formatSize(q.size) : undefined }))} value={formatId ? null : shown} onPick={(p) => { setFormatId(null); setPreset(p as Preset); }} onEnter={() => !busy && start()} />
        {list.some((q) => q.size) && <div className="help">Sizes are what the site reports.</div>}
        {m.subtitles.length > 0 && <div className="field check"><label><input type="checkbox" checked={subs} onChange={(e) => setSubs(e.target.checked)} /> Include subtitles ({m.subtitles.slice(0, 4).join(", ")})</label></div>}
        <details className="more">
          <summary>More formats</summary>
          <div className="plist" role="radiogroup" aria-label="Formats">
            {m.formats.filter((f) => f.vcodec || f.acodec).reverse().map((f: FormatInfo) => (
              <label key={f.id} className="prow"><input type="radio" name="fmt" checked={formatId === f.id} onChange={() => setFormatId(f.id)} />
                <span>{join(f.height ? `${f.height}p` : "audio", f.ext, f.note === `${f.height}p` ? "" : f.note)}</span><span className="muted">{f.size ? formatSize(f.size) : ""}</span></label>
            ))}
          </div>
        </details>
        {/* A format picked for this one video must not be asked of every video in the list. */}
        {m.playlistUrl && <button type="button" className="link" onClick={() => { setFormatId(null); resolve(m.playlistUrl!, true); }}>This video is part of a playlist. Download the whole playlist…</button>}
        {failed}
      </Dialog>
    );
  }

  // Nothing to choose: say why, or set up what is missing.
  return (
    <Dialog title={res.kind === "toolsMissing" ? "One-time setup" : "Download video"} wide={res.kind === "toolsMissing"} onClose={onClose} actions={<Button onClick={onClose}>Close</Button>}>
      {res.kind === "toolsMissing" ? (<>
        <p className="muted">To download from video sites, Download Buddy needs helper programs. They are downloaded once and checked before use.</p>
        <ToolsPanel need={res.tool} onChanged={(t) => t.every((x) => x.installed || !x.downloadable) && resolve()} />
      </>)
      : res.kind === "protected" ? <div className="info box bad" data-testid="protected"><Lock size={16} aria-hidden />This video is protected by DRM. Download Buddy can't save protected videos.</div>
      : res.kind === "needsSignIn" ? <div className="info box warn">This site wants you to be signed in. Sign in with your browser, then use the extension's “Download video” button again.</div>
      : res.kind === "unsupported" ? <div className="info box warn"><CircleSlash size={16} aria-hidden />This page isn't supported. If the video starts playing in your browser, the extension's video list may show a direct stream you can download instead.</div>
      : <div className="info box"><Loader2 size={16} className="spin" aria-hidden />Opening the file…</div>}
    </Dialog>
  );
}
