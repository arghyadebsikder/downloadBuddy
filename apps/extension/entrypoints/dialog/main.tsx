import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { browser } from "wxt/browser";
import { qualityName } from "@/lib/pick";
import type { DialogData, DialogDecision } from "@/lib/protocol";
import "./style.css";

const send = <T,>(m: unknown) => browser.runtime.sendMessage(m) as Promise<T>;

const size = (n: number | null | undefined) =>
  n == null ? "Unknown size" : n >= 1073741824 ? `${(n / 1073741824).toFixed(2)} GB` : n >= 1048576 ? `${(n / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`;

function Dialog() {
  const id = new URLSearchParams(location.search).get("id") ?? "";
  const [d, setD] = useState<DialogData | null | undefined>(undefined);
  const [name, setName] = useState("");
  const [preset, setPreset] = useState("");
  const [auto, setAuto] = useState(false);
  const [replace, setReplace] = useState(false);
  const [busy, setBusy] = useState(false);
  const edited = useRef({ name: false, preset: false });

  // The background fills the window in as the app answers; the pings also keep it awake while we wait.
  useEffect(() => {
    let stop = false;
    let n = 0;
    const tick = async () => {
      const data = await send<DialogData | null>({ type: "dialogGet", id }).catch(() => null);
      if (stop) return;
      setD(data);
      if (++n % 25 === 0) void send({ type: "ping" });
      if (data == null) setTimeout(() => window.close(), 800);
    };
    void tick();
    const t = setInterval(tick, 400);
    return () => ((stop = true), clearInterval(t));
  }, [id]);

  useEffect(() => {
    if (d?.file && !edited.current.name) setName(d.file.fileName);
    if (d?.video && !edited.current.preset) setPreset(d.video.pick);
  }, [d]);

  const decide = async (action: DialogDecision["action"]) => {
    setBusy(true);
    await send({ type: "dialogDecide", id, decision: { action, fileName: name, preset, autoNext: auto, replace } satisfies DialogDecision });
    window.close();
  };

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") void decide("cancel");
      else if (e.key === "Enter" && d?.state === "ready" && !busy && !["SELECT", "BUTTON"].includes((e.target as HTMLElement)?.tagName)) void decide("start");
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  });

  if (d === undefined) return <div className="d checking"><span className="spin" /> Loading…</div>;
  if (d === null) return <div className="d muted">This download was already handled.</div>;

  const ready = d.state === "ready";
  const video = d.kind === "video";
  const recommended = d.recommended > 0 ? `${d.recommended}p` : "the best quality";
  return (
    <div className="d">
      <h1><span className="logo">⬇</span>{video ? "Download video" : "Download File Info"}</h1>

      {d.state === "checking" && <div className="checking"><span className="spin" />{video ? "Looking for the video…" : "Checking the file…"}</div>}
      {d.state === "error" && <div className="bad">{d.message || "Download Buddy can't download this."}</div>}

      {!video && (
        <>
          <div className="field"><label>Link</label><input type="text" readOnly value={d.url} title={d.url} /></div>
          <div className="field"><label htmlFor="n">Save as</label><input id="n" type="text" autoFocus value={name} disabled={!ready} onChange={(e) => ((edited.current.name = true), setName(e.target.value))} /></div>
          <div className="field"><label>Save to</label><span className="val">{d.file?.folder ?? "…"} <button className="link" disabled={!ready || busy} onClick={() => void send({ type: "dialogPick", id })}>Change…</button></span></div>
          {ready && d.file?.exists && (
            <div className="warn" role="group" aria-label="A file with this name exists">
              <div>A file with this name is already in that folder.</div>
              <label className="check"><input type="radio" name="clash" checked={!replace} onChange={() => setReplace(false)} /> Keep both (the new one gets another name)</label>
              <label className="check"><input type="radio" name="clash" checked={replace} onChange={() => setReplace(true)} /> Replace the old file</label>
            </div>
          )}
          {ready && d.file?.inList && <div className="warn">This link is already in Download Buddy's list.</div>}
          <div className="field"><label>Size</label>
            <span className="val">{d.file ? size(d.file.size) : "…"} {d.file && (d.file.resumable ? <span className="chip">Resumable · fast</span> : <span className="chip warn">Can't resume</span>)}</span>
          </div>
        </>
      )}

      {video && d.video && (
        <>
          <div className="vid">
            {d.video.thumbnail ? <img className="thumb" src={d.video.thumbnail} alt="" onError={(e) => ((e.target as HTMLImageElement).style.display = "none")} /> : null}
            <div><div className="title">{d.video.title}</div><div className="muted">{d.url.replace(/^https?:\/\/(www\.)?/, "").slice(0, 60)}</div></div>
          </div>
          <div className="field"><label htmlFor="q">Quality</label>
            <select id="q" value={preset} onChange={(e) => ((edited.current.preset = true), setPreset(e.target.value))}>
              {d.video.qualities.map((q) => (
                <option key={q.preset} value={q.preset}>{qualityName(q)}{q.preset === d.video!.pick ? " · recommended" : ""}{q.size ? ` · ${size(q.size)}` : ""}</option>
              ))}
            </select>
          </div>
          <div className="muted">Recommended: {recommended}{d.video.qualities.some((q) => q.height === d.recommended) || d.recommended <= 0 ? "" : " (not offered by this video, so the closest one is picked)"}. {d.video.live ? "This is a live stream: it is recorded until you stop it." : ""}</div>
        </>
      )}

      <div className="spacer" />
      <label className="check"><input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} />
        {video ? `Don't ask again: download videos at once (${recommended}, or the closest)` : "Don't ask again: start downloads at once, without this window"}</label>
      <div className="muted small">You can turn this window back on in Download Buddy's Settings.</div>
      <div className="foot">
        {video ? <button className="link" disabled={busy} onClick={() => decide("app")}>Open in Download Buddy</button> : <button className="link" disabled={busy} onClick={() => decide("browser")}>Let the browser download it</button>}
        <div className="buttons">
          <button className="primary" disabled={!ready || busy} onClick={() => decide("start")}>Start Download</button>
          <button disabled={!ready || busy} onClick={() => decide("later")}>Download Later</button>
          <button disabled={busy} onClick={() => decide("cancel")}>Cancel</button>
        </div>
      </div>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<Dialog />);
