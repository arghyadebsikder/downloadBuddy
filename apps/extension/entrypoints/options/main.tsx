import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { browser } from "wxt/browser";
import { DEFAULT_SETTINGS, MOBILE, type PopupState, type Settings } from "@/lib/protocol";
import { QUALITY_CHOICES } from "@/lib/pick";
import "./style.css";

const send = <T,>(m: unknown) => browser.runtime.sendMessage(m) as Promise<T>;
const TYPES = ["zip", "rar", "7z", "iso", "exe", "msi", "dmg", "pkg", "deb", "rpm", "apk", "mp4", "mkv", "avi", "mov", "mp3", "flac", "wav", "pdf"];

function Pairing({ onDone }: { onDone(): void }) {
  const [code, setCode] = useState("");
  const [note, setNote] = useState("");
  return (
    <section>
      <h2>Pair with the Android app</h2>
      <p className="muted">In Download Buddy on this device, open Settings, then Browser pairing, and enter the 6-digit code here.</p>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          setNote("Pairing…");
          setNote((await send<string>({ type: "pair", code })) || "Paired.");
          onDone();
        }}
      >
        <input className="code" inputMode="numeric" autoComplete="one-time-code" aria-label="Pairing code" value={code} onChange={(e) => setCode(e.target.value.replace(/\D/g, "").slice(0, 6))} />{" "}
        <button disabled={code.length !== 6}>Pair</button> <span className="muted">{note}</span>
      </form>
    </section>
  );
}

function Options() {
  const [s, setS] = useState<Settings | null>(null);
  const [conn, setConn] = useState("");
  const [test, setTest] = useState("");
  const load = () => send<PopupState>({ type: "getState" }).then((st) => { setS(st.settings); setConn(st.connection); });
  useEffect(() => { void load(); }, []);
  if (!s) return null;
  const save = (patch: Partial<Settings>) => { setS({ ...s, ...patch }); void send({ type: "save", patch }); };
  const toggle = (e: string) => save({ extensions: s.extensions.includes(e) ? s.extensions.filter((x) => x !== e) : [...s.extensions, e] });
  const custom = s.extensions.filter((e) => !TYPES.includes(e) && e !== "torrent"); // torrents are always captured

  return (
    <main>
      <h1>Download Buddy</h1>
      {MOBILE && <Pairing onDone={load} />}
      <section>
        <h2>Capture</h2>
        <label><input type="checkbox" checked={s.captureEnabled} onChange={(e) => save({ captureEnabled: e.target.checked, pausedUntil: null })} /> Send browser downloads to Download Buddy</label>
        <label><input type="checkbox" checked={s.capturePrivate} onChange={(e) => save({ capturePrivate: e.target.checked })} /> Also capture in private windows</label>
        {!MOBILE && <label><input type="checkbox" checked={s.captureMagnets} onChange={(e) => save({ captureMagnets: e.target.checked })} /> Open magnet links you click in Download Buddy</label>}
        <label>
          Capture any file larger than{" "}
          <input type="number" min={0} value={Math.round(s.minSizeBytes / 1048576)} onChange={(e) => save({ minSizeBytes: Math.max(0, +e.target.value || 0) * 1048576 })} /> MB
        </label>
      </section>
      {!MOBILE && (
        <section>
          <h2>Download window</h2>
          <label><input type="checkbox" checked={s.askBeforeDownload} onChange={(e) => save({ askBeforeDownload: e.target.checked })} /> Show a download window before each download (name, size, folder, Start / Later / Cancel)</label>
          <p className="muted">Off = automatic: downloads start at once, without a window.</p>
        </section>
      )}
      <section>
        <h2>Videos</h2>
        <label><input type="checkbox" checked={s.showOverlay} onChange={(e) => save({ showOverlay: e.target.checked })} /> Show a Download button on videos</label>
        <label><input type="checkbox" checked={s.videoAuto} onChange={(e) => save({ videoAuto: e.target.checked })} /> Download videos automatically, without asking for a quality</label>
        <label>
          Recommended resolution{" "}
          <select value={s.videoQuality} onChange={(e) => save({ videoQuality: +e.target.value })}>
            {QUALITY_CHOICES.map((h) => <option key={h} value={h}>{h ? `${h}p` : "Best available"}</option>)}
          </select>
        </label>
        <p className="muted">If a video doesn't have the recommended resolution, the closest one is used. This is also what the video window suggests.</p>
      </section>
      <section>
        <h2>File types</h2>
        <p className="muted">Torrent files are always captured.</p>
        <div className="chips">
          {[...TYPES, ...custom].map((e) => (
            <button key={e} className={s.extensions.includes(e) ? "chip on" : "chip"} aria-pressed={s.extensions.includes(e)} onClick={() => toggle(e)}>{e}</button>
          ))}
        </div>
        <button className="link" onClick={() => save({ extensions: DEFAULT_SETTINGS.extensions })}>Reset to defaults</button>
      </section>
      <section>
        <h2>Excluded sites</h2>
        <p className="muted">Downloads from these sites stay with the browser. One per line, for example <code>*.mybank.com</code>.</p>
        <textarea rows={4} value={s.excludedSites.join("\n")} onChange={(e) => save({ excludedSites: e.target.value.split("\n").map((x) => x.trim()).filter(Boolean) })} />
      </section>
      <section>
        <h2>Connection</h2>
        <p>Status: <b data-testid="conn">{conn}</b></p>
        <button onClick={async () => { setTest("Testing…"); const ok = await send<boolean>({ type: "retry" }); setTest(ok ? "Connected." : "Can't reach Download Buddy. Is the app installed and running?"); void load(); }}>Test connection</button>{" "}
        <span className="muted">{test}</span>
      </section>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Options />);
