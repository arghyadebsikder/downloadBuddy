import { CheckCircle2, Lock, Loader2, XCircle } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api, errText } from "../api";
import { formatSize } from "../format";
import { useDownloads } from "../store";
import type { FormatInfo, MediaInfo, MediaInit, MediaSpec, Preset, Resolution, StreamInfo } from "../types";
import { Button, Dialog } from "./ui";
import { ToolsPanel } from "./ToolsPanel";

const duration = (s: number | null) => (s == null ? "" : `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`);
const LABEL: Record<Preset, string> = { best: "Best quality", p1080: "1080p", p720: "720p", p480: "480p", audioMp3: "Audio only (MP3)", audioM4a: "Audio only (M4A)" };
const HEIGHT: Partial<Record<Preset, number>> = { p1080: 1080, p720: 720, p480: 480 };

/** Which quality presets make sense for videos up to `max` pixels tall. */
const presetsFor = (heights: number[], audio: boolean): Preset[] => {
  const max = heights[0] ?? 0;
  const v: Preset[] = ["best", ...((["p1080", "p720", "p480"] as Preset[]).filter((p) => (HEIGHT[p] ?? 0) < max))];
  return audio ? [...v, "audioMp3", "audioM4a"] : v;
};

interface Props {
  init: MediaInit;
  onClose(): void;
  /** The link turned out to be a normal file. */
  onDirect(url: string): void;
}

export function MediaDialog({ init, onClose, onDirect }: Props) {
  const settings = useDownloads((s) => s.settings);
  const toast = useDownloads((s) => s.toast);
  const [url, setUrl] = useState(init.url);
  const [res, setRes] = useState<Resolution | null>(null);
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  const [preset, setPreset] = useState<Preset>(settings?.mediaQuality ?? "best");
  const [formatId, setFormatId] = useState<string | null>(null);
  const [streamH, setStreamH] = useState<number | null | "audio">(null);
  const [subs, setSubs] = useState(settings?.mediaSubs ?? false);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [dir, setDir] = useState(localStorage.getItem("lastDir") || settings?.downloadDir || "");

  const headers = useMemo(
    () => (init.headers ?? []).filter(([k]) => settings?.mediaCookies !== false || k.toLowerCase() !== "cookie"),
    [init.headers, settings?.mediaCookies],
  );

  const resolve = (u = url, playlist = false) => {
    setRes(null); setErr("");
    api.mediaResolve(u, headers, playlist).then((r) => {
      setRes(r);
      if (r.kind === "playlist") setPicked(new Set(r.entries.map((e) => e.url)));
      if (r.kind === "direct") onDirect(u);
    }).catch((e) => setErr(errText(e)));
  };
  useEffect(() => { resolve(); }, []);

  const opts = { headers, dir: dir || undefined, source: init.source };
  const run = async (f: () => Promise<unknown>, done: string) => {
    setBusy(true); setErr("");
    try { await f(); localStorage.setItem("lastDir", dir); toast("success", done); onClose(); } catch (e) { setErr(errText(e)); setBusy(false); }
  };
  const specOf = (title?: string | null, thumb?: string | null, live = false): MediaSpec => ({
    preset, formatId, container: settings?.mediaContainer ?? "mp4", subs, subLangs: "en.*,en", title, thumbnail: thumb, live,
  });

  const folder = (
    <div className="field">
      <label htmlFor="m-dir">Folder</label>
      <div className="with-btn">
        <input id="m-dir" type="text" value={dir} onChange={(e) => setDir(e.target.value)} />
        <Button onClick={async () => { const d = await api.pickFolder(dir); if (d) setDir(d); }}>Browse</Button>
      </div>
    </div>
  );

  let body: React.ReactNode;
  let actions: React.ReactNode = <Button onClick={onClose}>Close</Button>;
  let title = "Download video";

  if (err && !res) {
    body = <div className="info bad"><XCircle size={16} />{err}</div>;
  } else if (!res) {
    body = <div className="info wait"><Loader2 size={16} className="spin" />Looking for the video…</div>;
  } else if (res.kind === "toolsMissing") {
    title = "One-time setup";
    body = (<>
      <p className="muted" style={{ margin: 0 }}>To download from video sites, Download Buddy needs a helper program. It is downloaded once and checked before use.</p>
      <ToolsPanel need="yt-dlp" onChanged={(t) => t.find((x) => x.tool === "yt-dlp")?.installed && resolve()} />
    </>);
  } else if (res.kind === "protected") {
    body = <div className="info bad" data-testid="protected"><Lock size={16} />This video is protected by DRM. Download Buddy can't save protected videos.</div>;
  } else if (res.kind === "needsSignIn") {
    body = <div className="info warn">This site wants you to be signed in. Sign in with your browser, then use the extension's “Download video” button again.</div>;
  } else if (res.kind === "unsupported") {
    body = <div className="info warn">This page isn't supported. If the video starts playing in your browser, the extension's video list may show a direct stream you can download instead.</div>;
  } else if (res.kind === "direct") {
    body = <div className="info wait"><Loader2 size={16} className="spin" />Opening the file…</div>;
  } else if (res.kind === "playlist") {
    title = "Download playlist";
    const all = picked.size === res.entries.length;
    const presets = presetsFor([2160], true);
    body = (<>
      <div className="field"><label>{res.title} · {res.entries.length} videos</label>
        <div className="field check"><label><input type="checkbox" checked={all} onChange={(e) => setPicked(new Set(e.target.checked ? res.entries.map((x) => x.url) : []))} /> Select all</label></div>
        <div className="plist" role="group" aria-label="Videos">
          {res.entries.map((e) => (
            <label key={e.url} className="prow"><input type="checkbox" checked={picked.has(e.url)} onChange={() => setPicked((p) => { const n = new Set(p); n.has(e.url) ? n.delete(e.url) : n.add(e.url); return n; })} /><span>{e.title}</span><span className="muted">{duration(e.duration)}</span></label>
          ))}
        </div>
      </div>
      <div className="field"><label htmlFor="m-q">Quality</label>
        <select id="m-q" value={preset} onChange={(e) => setPreset(e.target.value as Preset)}>{presets.map((p) => <option key={p} value={p}>{LABEL[p]}</option>)}</select></div>
      {folder}
    </>);
    actions = (<>
      <Button onClick={onClose}>Cancel</Button>
      <Button variant="primary" loading={busy} disabled={picked.size === 0} onClick={() => run(
        () => api.mediaAddPlaylist(res.entries.filter((e) => picked.has(e.url)).map((e) => [e.url, e.title]), specOf(), opts),
        `Added ${picked.size} videos.`)}>Download {picked.size} videos</Button>
    </>);
  } else if (res.kind === "stream") {
    const s: StreamInfo = res;
    title = s.live ? "Record live stream" : "Download stream";
    body = (<>
      <div className="info ok"><CheckCircle2 size={16} />{s.format === "hls" ? "HLS" : "DASH"} stream{s.duration ? ` · ${duration(s.duration)}` : ""}{s.live ? " · live" : ""}</div>
      <div className="field" role="radiogroup" aria-label="Quality">
        <label>Quality</label>
        <label className="radio"><input type="radio" name="q" checked={streamH === null} onChange={() => setStreamH(null)} /> Best quality</label>
        {s.heights.map((h) => <label key={h} className="radio"><input type="radio" name="q" checked={streamH === h} onChange={() => setStreamH(h)} /> {h}p</label>)}
        {s.hasAudioOnly && <label className="radio"><input type="radio" name="q" checked={streamH === "audio"} onChange={() => setStreamH("audio")} /> Audio only</label>}
      </div>
      {folder}
    </>);
    actions = (<>
      <Button onClick={onClose}>Cancel</Button>
      <Button variant="primary" loading={busy} onClick={() => run(
        () => api.streamAdd(url, { height: typeof streamH === "number" ? streamH : null, audioOnly: streamH === "audio", title: init.title }, opts),
        s.live ? "Recording started." : "Download started.")}>{s.live ? "Record live" : "Download"}</Button>
    </>);
  } else {
    const m: MediaInfo = res;
    const presets = presetsFor(m.heights, m.hasAudio);
    const shown = presets.includes(preset) ? preset : "best";
    title = m.live ? "Record live video" : "Download video";
    body = (<>
      <div className="mhead">
        {m.thumbnail && <img src={m.thumbnail} alt="" onError={(e) => ((e.target as HTMLImageElement).style.display = "none")} />}
        <div><strong>{m.title}</strong><div className="muted">{[m.uploader, duration(m.duration)].filter(Boolean).join(" · ")}</div></div>
      </div>
      <div className="field" role="radiogroup" aria-label="Quality">
        <label>Quality</label>
        {presets.map((p) => (
          <label key={p} className="radio"><input type="radio" name="q" checked={!formatId && shown === p} onChange={() => { setFormatId(null); setPreset(p); }} /> {p === "best" && m.heights[0] ? `Best quality (${m.heights[0]}p)` : LABEL[p]}</label>
        ))}
      </div>
      {m.subtitles.length > 0 && <div className="field check"><label><input type="checkbox" checked={subs} onChange={(e) => setSubs(e.target.checked)} /> Include subtitles ({m.subtitles.slice(0, 4).join(", ")})</label></div>}
      <details>
        <summary>More formats</summary>
        <div className="plist" role="radiogroup" aria-label="Formats">
          {m.formats.filter((f) => f.vcodec || f.acodec).reverse().map((f: FormatInfo) => (
            <label key={f.id} className="prow"><input type="radio" name="fmt" checked={formatId === f.id} onChange={() => setFormatId(f.id)} />
              <span>{[f.height ? `${f.height}p` : "audio", f.ext, f.note].filter(Boolean).join(" · ")}</span><span className="muted">{f.size ? formatSize(f.size) : ""}</span></label>
          ))}
        </div>
      </details>
      {m.playlistUrl && <button className="link" onClick={() => resolve(m.playlistUrl!, true)}>This video is part of a playlist. Download the whole playlist…</button>}
      {folder}
    </>);
    actions = (<>
      <Button onClick={onClose}>Cancel</Button>
      <Button variant="primary" loading={busy} onClick={() => run(() => api.mediaAdd(m.url || url, specOf(m.title, m.thumbnail, m.live), opts), m.live ? "Recording started." : `Downloading ${m.title}`)}>{m.live ? "Record live" : "Download"}</Button>
    </>);
  }
  void setUrl;
  return (
    <Dialog title={title} onClose={onClose} actions={actions}>
      {body}
      {err && res && <div className="info bad"><XCircle size={16} />{err}</div>}
    </Dialog>
  );
}
