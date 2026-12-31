import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { browser } from "wxt/browser";
import { Logo, Icon } from "@/lib/icons";
import { DEFAULT_SETTINGS, MOBILE, type Connection, type PopupState, type Settings } from "@/lib/protocol";
import { QUALITY_CHOICES } from "@/lib/pick";
import "@fontsource-variable/figtree";
import "@/lib/theme.css";
import "./style.css";

const send = <T,>(m: unknown) => browser.runtime.sendMessage(m) as Promise<T>;
const TYPES = ["zip", "rar", "7z", "iso", "exe", "msi", "dmg", "pkg", "deb", "rpm", "apk", "mp4", "mkv", "avi", "mov", "mp3", "flac", "wav", "pdf"];
const CONNECTION: Record<Connection, string> = {
  connected: "Connected",
  connecting: "Connecting…",
  "app-not-running": "Download Buddy isn't running",
  "not-installed": "Download Buddy isn't installed",
  "version-mismatch": "Download Buddy needs an update",
  "not-paired": "Not paired yet",
};
/** States the person has to do something about. */
const NEEDS_YOU: Connection[] = ["app-not-running", "not-installed", "version-mismatch", "not-paired"];

function Pairing({ onDone }: { onDone(): void }) {
  const [code, setCode] = useState("");
  const [note, setNote] = useState("");
  return (
    <section>
      <h2>Pair with the Android app</h2>
      <div className="panel">
        <p>In Download Buddy on this device, open Settings, then Browser pairing, and enter the 6-digit code here.</p>
        <form
          onSubmit={async (e) => {
            e.preventDefault();
            setNote("Pairing…");
            setNote((await send<string>({ type: "pair", code })) || "Paired.");
            onDone();
          }}
        >
          <input type="text" className="code" inputMode="numeric" autoComplete="one-time-code" aria-label="Pairing code" value={code} onChange={(e) => setCode(e.target.value.replace(/\D/g, "").slice(0, 6))} />
          <button className="btn primary" disabled={code.length !== 6}>Pair</button>
        </form>
        {note && <p role="status" className={note === "Paired." || note === "Pairing…" ? "muted" : "bad"}>{note}</p>}
      </div>
    </section>
  );
}

function Options() {
  const [s, setS] = useState<Settings | null>(null);
  const [conn, setConn] = useState<Connection>("connecting");
  const [test, setTest] = useState("");
  const load = () => send<PopupState>({ type: "getState" }).then((st) => { setS(st.settings); setConn(st.connection); });
  useEffect(() => { void load(); }, []);
  if (!s) return null;
  const save = (patch: Partial<Settings>) => { setS({ ...s, ...patch }); void send({ type: "save", patch }); };
  const toggle = (e: string) => save({ extensions: s.extensions.includes(e) ? s.extensions.filter((x) => x !== e) : [...s.extensions, e] });
  const custom = s.extensions.filter((e) => !TYPES.includes(e) && e !== "torrent"); // torrents are always captured
  const box = (checked: boolean, change: (on: boolean) => void, text: string) => (
    <label className="opt"><input type="checkbox" checked={checked} onChange={(e) => change(e.target.checked)} /> <span>{text}</span></label>
  );

  return (
    <main>
      <header>
        <Logo size={32} />
        <h1>Download Buddy</h1>
      </header>
      {MOBILE && <Pairing onDone={load} />}
      <section>
        <h2>Capture</h2>
        <div className="panel">
          {box(s.captureEnabled, (on) => save({ captureEnabled: on, pausedUntil: null }), "Send browser downloads to Download Buddy")}
          {box(s.capturePrivate, (on) => save({ capturePrivate: on }), "Also capture in private windows")}
          {!MOBILE && box(s.captureMagnets, (on) => save({ captureMagnets: on }), "Open magnet links you click in Download Buddy")}
          <label className="opt inline">
            Capture any file larger than
            <input type="number" min={0} value={Math.round(s.minSizeBytes / 1048576)} onChange={(e) => save({ minSizeBytes: Math.max(0, +e.target.value || 0) * 1048576 })} /> MB
          </label>
        </div>
      </section>
      {!MOBILE && (
        <section>
          <h2>Download window</h2>
          <div className="panel">
            <p>The window before each download (name, size, folder, then Download, Later or Cancel) is <b>{s.askBeforeDownload ? "on" : "off"}</b>.</p>
            <p className="muted small">This is one switch for the browser and the app. Change it in Download Buddy: Settings, "Ask me before each download starts".</p>
          </div>
        </section>
      )}
      <section>
        <h2>Videos</h2>
        <div className="panel">
          {box(s.showOverlay, (on) => save({ showOverlay: on }), "Show a Download button on videos")}
          {box(s.videoAuto, (on) => save({ videoAuto: on }), "Download videos automatically, without asking for a quality")}
          <label className="opt inline">
            Recommended resolution
            <span className="select">
              <select value={s.videoQuality} onChange={(e) => save({ videoQuality: +e.target.value })}>
                {QUALITY_CHOICES.map((h) => <option key={h} value={h}>{h ? `${h}p` : "Best available"}</option>)}
              </select>
              <Icon name="chevron" size={18} />
            </span>
          </label>
          <p className="muted small">If a video doesn't have the recommended resolution, the closest one is used. This is also what the video window suggests.</p>
        </div>
      </section>
      <section>
        <h2>File types</h2>
        <div className="panel">
          <p className="muted small">Torrent files are always captured.</p>
          <div className="chips">
            {[...TYPES, ...custom].map((e) => (
              <button key={e} className={s.extensions.includes(e) ? "chip on" : "chip"} aria-pressed={s.extensions.includes(e)} onClick={() => toggle(e)}>{e}</button>
            ))}
          </div>
          <button className="link" onClick={() => save({ extensions: DEFAULT_SETTINGS.extensions })}>Reset to defaults</button>
        </div>
      </section>
      <section>
        <h2>Excluded sites</h2>
        <div className="panel">
          <p className="muted small" id="excluded">Downloads from these sites stay with the browser. One per line, for example <code>*.mybank.com</code>.</p>
          <textarea rows={4} aria-label="Excluded sites" aria-describedby="excluded" value={s.excludedSites.join("\n")} onChange={(e) => save({ excludedSites: e.target.value.split("\n").map((x) => x.trim()).filter(Boolean) })} />
        </div>
      </section>
      <section>
        <h2>Connection</h2>
        <div className="panel">
          <p>Status: <b data-testid="conn" data-state={conn} className={NEEDS_YOU.includes(conn) ? "needs" : undefined}>{CONNECTION[conn]}</b></p>
          <div className="row">
            <button className="btn" onClick={async () => { setTest("Testing…"); const ok = await send<boolean>({ type: "retry" }); setTest(ok ? "Connected." : "Can't reach Download Buddy. Is the app installed and running?"); void load(); }}>Test connection</button>
            <span className="muted" role="status">{test}</span>
          </div>
        </div>
      </section>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Options />);
