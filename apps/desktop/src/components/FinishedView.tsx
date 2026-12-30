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

/**
 * The small window that opens when downloads finish, like IDM's "Download complete": what it is,
 * how big, how long it took, and Open / Open folder / Close. Several downloads that end together
 * are listed in the same window.
 */
export function FinishedView() {
  const [items, setItems] = useState<Finished[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [off, setOff] = useState(false);

  useEffect(() => {
    let sound = false;
    const load = async () => {
      const [list, s] = await Promise.all([api.finishedItems(), api.getSettings()]);
      setItems((old) => { if (list.length > old.length && sound) beep(); return list; });
      setSettings(s);
      applyTheme(s.theme);
      sound = s.finishedSound;
    };
    void load().then(() => { /* the first load beeps only if sound is on */ });
    const un = listen("buddy://finished", () => void load());
    const key = (e: KeyboardEvent) => e.key === "Escape" && void api.closeFinished();
    addEventListener("keydown", key);
    return () => { void un.then((f) => f()); removeEventListener("keydown", key); };
  }, []);

  // Beep once for the first batch, when the setting is on.
  useEffect(() => { if (items.length && settings?.finishedSound && !beeped) { beeped = true; beep(); } }, [items.length, settings?.finishedSound]);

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
      <h1>
        {many ? <><CheckCircle2 size={20} className="ok" />{okCount === items.length ? `${items.length} downloads finished` : `${okCount} finished, ${items.length - okCount} failed`}</>
          : one.ok ? <><CheckCircle2 size={20} className="ok" />Download complete</> : <><XCircle size={20} className="bad" />Download failed</>}
      </h1>
      {many ? (
        <ul className="fin-list">
          {items.map((i) => (
            <li key={i.id} title={i.error ?? i.fileName}>
              {i.ok ? <CheckCircle2 size={14} className="ok" /> : <XCircle size={14} className="bad" />}
              <span className="n">{i.fileName}</span>
              <span className="s">{i.size != null ? formatSize(i.size) : ""}</span>
              {i.ok ? <button className="link" onClick={() => api.openFile(i.id)}>Open</button> : <button className="link" onClick={() => { void api.resume([i.id]); }}>Retry</button>}
            </li>
          ))}
        </ul>
      ) : (
        <div className="fin-one">
          <span className="ficon"><FileIcon name={one.fileName} /></span>
          <div>
            <div className="n" title={one.fileName}>{one.fileName}</div>
            {one.ok
              ? <div className="muted">{one.size != null ? `${formatSize(one.size)} · ` : ""}took {took(one.seconds)}{one.size != null && one.seconds > 0 ? ` · ${formatSpeed(one.size / one.seconds)} on average` : ""}</div>
              : <div className="bad">{one.error ?? "It could not be downloaded."}</div>}
            <div className="muted path" title={one.dir}>{one.dir}</div>
          </div>
        </div>
      )}
      <label className="check"><input type="checkbox" checked={off} onChange={(e) => setOff(e.target.checked)} /> Don't show this window again (turn it back on in Settings)</label>
      <div className="actions">
        {!many && one.ok && <Button variant="primary" onClick={async () => { await api.openFile(one.id); await close(); }}>Open</Button>}
        {!many && one.ok && <Button onClick={async () => { await api.showInFolder(one.id); await close(); }}>Open folder</Button>}
        {!many && !one.ok && <Button variant="primary" onClick={async () => { await api.resume([one.id]); await close(); }}>Retry</Button>}
        {many && okCount > 0 && <Button onClick={async () => { await api.showInFolder(items.find((i) => i.ok)!.id); }}>Open folder</Button>}
        <Button onClick={close}>Close</Button>
      </div>
    </div>
  );
}

let beeped = false;
