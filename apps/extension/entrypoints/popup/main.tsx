import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { browser } from "wxt/browser";
import type { PopupState, VideosState } from "@/lib/protocol";
import "./style.css";

const send = <T,>(m: unknown) => browser.runtime.sendMessage(m) as Promise<T>;
const speed = (b: number) => (b >= 1048576 ? `${(b / 1048576).toFixed(1)} MB/s` : `${Math.round(b / 1024)} KB/s`);

function Popup() {
  const [s, setS] = useState<PopupState | null>(null);
  const [v, setV] = useState<VideosState | null>(null);
  const [sent, setSent] = useState("");
  const refresh = () => {
    void send<VideosState>({ type: "getVideos" }).then(setV);
    return send<PopupState>({ type: "getState" }).then(setS);
  };
  const grab = async (msg: object, label: string) => {
    setSent("Sending…");
    setSent((await send<boolean>(msg)) ? `Sent to Download Buddy${label}` : "Couldn't reach Download Buddy.");
  };
  useEffect(() => {
    void refresh();
    const t = setInterval(refresh, 1000);
    return () => clearInterval(t);
  }, []);
  if (!s) return <div className="p">Loading…</div>;
  const paused = !s.settings.captureEnabled || (s.settings.pausedUntil != null && s.settings.pausedUntil > Date.now());

  const body = {
    connecting: <p className="muted">Connecting…</p>,
    "not-installed": (
      <>
        <h2>Download Buddy isn't installed</h2>
        <p className="muted">Install the Download Buddy app and open it once. This extension connects by itself.</p>
        <button onClick={() => send({ type: "retry" }).then(refresh)}>Check again</button>
      </>
    ),
    "version-mismatch": (
      <>
        <h2>Please update Download Buddy</h2>
        <p className="muted">This extension is newer than the app. Update the app, then reopen the browser.</p>
      </>
    ),
    "app-not-running": (
      <>
        <h2>Download Buddy isn't running</h2>
        <p className="muted">Downloads stay with the browser until it is.</p>
        <button className="primary" onClick={async () => { await send({ type: "openApp" }); await send({ type: "retry" }); void refresh(); }}>Start Download Buddy</button>
      </>
    ),
    connected: (
      <>
        <div className="row">
          <b>{s.status.active.length ? `${s.status.active.length} downloading` : "Nothing downloading"}</b>
          <span className="muted">{s.status.active.length ? speed(s.status.totalSpeed) : ""}</span>
        </div>
        {s.status.active.slice(0, 4).map((d) => (
          <div key={d.id} className="dl">
            <div className="name" title={d.fileName}>{d.fileName}</div>
            <div className="bar"><i style={{ width: `${Math.round(d.progress * 100)}%` }} /></div>
          </div>
        ))}
        {v && /^https?:/.test(v.pageUrl) && (
          <div className="videos">
            <b>Videos on this page</b>
            {v.streams.map((x) => (
              <div key={x.url} className="row">
                <span className="name" title={x.url}>{x.kind.toUpperCase()} · {new URL(x.url).pathname.split("/").pop() || x.url}</span>
                <button onClick={() => grab({ type: "grabStream", url: x.url }, ".")}>Download</button>
              </div>
            ))}
            <button onClick={() => grab({ type: "grab" }, ".")}>Download this page's video</button>
            {sent && <p className="muted small">{sent}</p>}
          </div>
        )}
        <div className="row actions"><button onClick={() => send({ type: "openApp" })}>Open Download Buddy</button></div>
      </>
    ),
  }[s.connection];

  return (
    <div className="p">
      <header>
        <span className={`dot ${s.connection}`} /> <b>Download Buddy</b>
        {s.appVersion && <span className="muted"> v{s.appVersion}</span>}
      </header>
      {body}
      <hr />
      <label className="toggle">
        <input
          type="checkbox"
          checked={!paused}
          onChange={(e) => send({ type: "save", patch: { captureEnabled: true, pausedUntil: e.target.checked ? null : Date.now() + 3600_000 } }).then(refresh)}
        />
        {paused ? "Capturing paused" : "Capture downloads"}
      </label>
      {paused && s.settings.captureEnabled && s.settings.pausedUntil && (
        <p className="muted small">Resumes in {Math.max(1, Math.round((s.settings.pausedUntil - Date.now()) / 60000))} min. Turn it on to resume now.</p>
      )}
      <p className="small"><a href="#" onClick={(e) => { e.preventDefault(); void browser.runtime.openOptionsPage(); }}>Options</a></p>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<Popup />);
