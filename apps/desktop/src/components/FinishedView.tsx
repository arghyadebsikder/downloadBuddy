import { CheckCircle2, XCircle } from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { api } from "../api";
import { formatSize, formatSpeed } from "../format";
import { applyTheme } from "../store";
import type { Finished, Settings } from "../types";
import { Button } from "./ui";
import { FileIcon } from "./DownloadRow";

const took = (s: number) => (s < 1 ? "under a second" : s < 60 ? `${s} s` : s < 3600 ? `${Math.floor(s / 60)} min ${s % 60} s` : `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`);

/** A short, soft beep: no sound file to ship. */
function beep() {
  try {
    const ctx = new AudioContext();
    const o = ctx.createOscillator();
    const g = ctx.createGain();
    o.frequency.value = 880;
    g.gain.value = 0.08;
    o.connect(g).connect(ctx.destination);
    o.start();
    o.stop(ctx.currentTime + 0.18);
    o.onended = () => void ctx.close();
  } catch { /* no audio device */ }
}

/** The video's picture if the download has one, else the icon for its type. */
function Picture({ id, name }: { id: string; name: string }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    void Promise.resolve().then(() => api.list()).then((all) => setSrc(all.find((v) => v.id === id)?.thumbnail ?? null)).catch(() => {});
  }, [id]);
  return src
    ? <img className="shot" src={src} alt="" onError={() => setSrc(null)} />
    : <span className="shot" aria-hidden><FileIcon name={name} size={28} /></span>;
}

/**
 * The small window that opens when downloads finish, like IDM's "Download complete": what it is,
 * how big, how long it took, and Open file / Show in folder / Close. Several downloads that end
 * together are listed in the same window.
 */
export function FinishedView() {
  const [items, setItems] = useState<Finished[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [off, setOff] = useState(false);

  useEffect(() => {
    // One beep each time more downloads have ended than the window showed, when the setting is on.
    let shown = 0;
    const load = async () => {
      const [list, s] = await Promise.all([api.finishedItems(), api.getSettings()]);
      if (list.length > shown && s.finishedSound) beep();
      shown = list.length;
      setItems(list);
      setSettings(s);
      applyTheme(s.theme);
    };
    void load();
    const un = listen("buddy://finished", () => void load());
    const key = (e: KeyboardEvent) => e.key === "Escape" && void api.closeFinished();
    addEventListener("keydown", key);
    return () => { void un.then((f) => f()); removeEventListener("keydown", key); };
  }, []);

  const close = async () => {
    if (off && settings) await api.setSettings({ ...settings, showFinishedWindow: false });
    await api.closeFinished();
  };
  if (!items.length) return <div className="fin" />;

  const many = items.length > 1;
  const one = items[0];
  const okCount = items.filter((i) => i.ok).length;
  return (
    <div className="fin" role="dialog" aria-label="Download finished">
      {many ? (
        <>
          <h1>{okCount === items.length ? `${items.length} downloads finished` : `${okCount} finished, ${items.length - okCount} failed`}</h1>
          <ul className="fin-list">
            {items.map((i) => (
              <li key={i.id} title={i.error ?? i.fileName}>
                {i.ok ? <CheckCircle2 size={16} aria-label="Finished" /> : <XCircle size={16} className="bad" aria-label="Failed" />}
                <span className="n">{i.fileName}</span>
                <span className="s">{i.size != null ? formatSize(i.size) : ""}</span>
                {i.ok ? <button type="button" className="link" onClick={() => api.openFile(i.id)}>Open</button> : <button type="button" className="link" onClick={() => { void api.resume([i.id]); }}>Retry</button>}
              </li>
            ))}
          </ul>
        </>
      ) : (
        <div className="fin-one">
          <Picture key={one.id} id={one.id} name={one.fileName} />
          <div>
            <h1>{one.ok ? "Download finished" : "Download failed"}</h1>
            <div className="n" title={one.fileName}>{one.fileName}</div>
            {one.ok
              ? <div className="muted">{one.size != null ? `${formatSize(one.size)} in ` : "Took "}{took(one.seconds)}{one.size != null && one.seconds > 0 ? `, ${formatSpeed(one.size / one.seconds)} on average` : ""}</div>
              : <div className="bad">{one.error ?? "It could not be downloaded."}</div>}
            <div className="muted path" title={one.dir}>{one.dir}</div>
          </div>
        </div>
      )}
      <label className="check"><input type="checkbox" checked={off} onChange={(e) => setOff(e.target.checked)} /> Don't show this window again (turn it back on in Settings)</label>
      <div className="actions">
        {!many && one.ok && <Button variant="primary" className="grow" onClick={async () => { await api.openFile(one.id); await close(); }}>Open file</Button>}
        {!many && one.ok && <Button className="grow" onClick={async () => { await api.showInFolder(one.id); await close(); }}>Show in folder</Button>}
        {!many && !one.ok && <Button variant="primary" className="grow" onClick={async () => { await api.resume([one.id]); await close(); }}>Retry</Button>}
        {many && okCount > 0 && <Button onClick={async () => { await api.showInFolder(items.find((i) => i.ok)!.id); }}>Show in folder</Button>}
        <Button variant="ghost" className={many ? "end" : ""} onClick={close}>Close</Button>
      </div>
    </div>
  );
}
