import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { browser } from "wxt/browser";
import { fileKind, hostText, sizeText } from "@/lib/format";
import { Icon, Thumb } from "@/lib/icons";
import { closestPreset, qualityName, shortName } from "@/lib/pick";
import type { DialogData, DialogDecision } from "@/lib/protocol";
import "@fontsource-variable/figtree";
import "@/lib/theme.css";
import "./style.css";

const send = <T,>(m: unknown) => browser.runtime.sendMessage(m) as Promise<T>;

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
    // When the video's real list arrives, a quality picked from the usual one stays (or the closest).
    const v = d?.video;
    if (v) setPreset((p) => (edited.current.preset ? closestPreset(v.qualities, p) : v.pick));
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
  const media = video ? d.video : undefined;
  const recommended = d.recommended > 0 ? `${d.recommended}p` : "the best quality";
  const chosen = media?.qualities.find((q) => q.preset === preset);
  const missing = !!media && !media.pending && d.recommended > 0 && !media.qualities.some((q) => q.height === d.recommended);
  const sized = !!media?.qualities.some((q) => q.size);
  return (
    <div className="d">
      {video ? (
        <header>
          <Thumb src={media?.thumbnail} />
          <div className="heading">
            <h1 title={media?.title}>{media?.title ?? "Download video"}</h1>
            {/* A long uploader's name is cut short; the site stays in view. */}
            <div className="muted from" title={d.url}>
              {media?.uploader && <span className="who">{media.uploader}</span>}
              <span className="site">{media?.uploader ? ", " : ""}{hostText(d.url)}</span>
            </div>
          </div>
        </header>
      ) : (
        <header>
          <span className="tile"><Icon name={fileKind(name)} size={24} /></span>
          <div className="heading">
            <h1>Download file</h1>
            <div className="muted from" title={d.url}>{hostText(d.url)}</div>
          </div>
        </header>
      )}

      <div className="body">
        {d.state === "checking" && <div className="checking" role="status"><span className="spin" />{video ? "Looking for the video…" : "Checking the file…"}</div>}
        {d.state === "error" && <div className="bad" role="alert">{d.message || "Download Buddy can't download this."}</div>}

        {!video && (
          <>
            <div className="field"><label htmlFor="u">Link</label><input id="u" type="text" readOnly value={d.url} title={d.url} /></div>
            <div className="field"><label htmlFor="n">Save as</label><input id="n" type="text" autoFocus value={name} disabled={!ready} onChange={(e) => ((edited.current.name = true), setName(e.target.value))} /></div>
            <div className="field">
              <span className="label">Save to</span>
              <span className="val folder">
                <Icon name="folder" />
                <span>{d.file?.folder ?? "…"}</span>
                <button className="link" disabled={!ready || busy} onClick={() => void send({ type: "dialogPick", id })}>Change</button>
              </span>
            </div>
            <div className="field">
              <span className="label">Size</span>
              <span className="val">{d.file ? (d.file.size == null ? "Unknown size" : sizeText(d.file.size)) : "…"} {d.file && (d.file.resumable ? <span className="chip">Resumable, fast</span> : <span className="chip warnchip">Can't resume</span>)}</span>
            </div>
            {ready && d.file?.exists && (
              <div className="warn" role="group" aria-label="A file with this name exists">
                <div>A file with this name is already in that folder.</div>
                <label className="check"><input type="radio" name="clash" checked={!replace} onChange={() => setReplace(false)} /> Keep both (the new one gets another name)</label>
                <label className="check"><input type="radio" name="clash" checked={replace} onChange={() => setReplace(true)} /> Replace the old file</label>
              </div>
            )}
            {ready && d.file?.inList && <div className="warn">This link is already in Download Buddy's list.</div>}
          </>
        )}

        {media && (
          <>
            {/* Above the list: a long one would scroll this out of sight. */}
            {media.live && <p className="note">This is a live stream: it is recorded until you stop it.</p>}
            <div className="qualities" role="radiogroup" aria-label="Quality">
              {media.qualities.map((q) => (
                <label key={q.preset} className={q.preset === preset ? "q on" : "q"}>
                  <input type="radio" name="q" value={q.preset} checked={q.preset === preset} onChange={() => ((edited.current.preset = true), setPreset(q.preset))} />
                  <span className="qname">{qualityName(q)}</span>
                  {q.size ? <span className="muted">{sizeText(q.size)}</span> : media.pending ? <span className="sizing" role="img" aria-label="Size is loading" /> : null}
                </label>
              ))}
            </div>
            {media.pending && (
              <p className="note">You can press Download now. {chosen && /^p\d/.test(chosen.preset) ? `If the video has no ${shortName(chosen)}, you get the closest it has. ` : ""}Sizes appear in a few seconds.</p>
            )}
            {media.failed && <p className="bad" role="alert">{media.failed} You can still press Download.</p>}
            {missing && <p className="note">This video has no {recommended}, so the closest one is picked.</p>}
            {!media.pending && sized && <p className="note">Sizes are what the site reports.</p>}
          </>
        )}
      </div>

      <div className="more">
        <label className="check"><input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} />
          <span>{video ? `Don't ask again: download videos at once (${recommended}, or the closest)` : "Don't ask again: start downloads at once, without this window"}</span></label>
        <div className="muted small hint">You can turn this window back on in Download Buddy's Settings.</div>
        {video ? <button className="link" disabled={busy} onClick={() => decide("app")}>Open in Download Buddy</button> : <button className="link" disabled={busy} onClick={() => decide("browser")}>Let the browser download it</button>}
      </div>

      <footer>
        <button className="btn plain" disabled={busy} onClick={() => decide("cancel")}>Cancel</button>
        <button className="btn" disabled={!ready || busy} onClick={() => decide("later")}>Later</button>
        <button className="btn primary" disabled={!ready || busy} onClick={() => decide("start")}>{chosen && shortName(chosen) ? `Download ${shortName(chosen)}` : "Download"}</button>
      </footer>
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<Dialog />);
