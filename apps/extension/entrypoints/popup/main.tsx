import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { browser } from "wxt/browser";
import { fileKind, speedText } from "@/lib/format";
import { Icon, Logo, Thumb } from "@/lib/icons";
import { qualityName } from "@/lib/pick";
import { intentLink, MOBILE, type ActiveDownload, type PageVideo, type PopupState, type VideosState } from "@/lib/protocol";
import "@fontsource-variable/figtree";
import "@/lib/theme.css";
import "./style.css";

const send = <T,>(m: unknown) => browser.runtime.sendMessage(m) as Promise<T>;
const SHOWN = 4;

/** A running download: the row itself is the progress bar. */
function Row({ d }: { d: ActiveDownload }) {
  const pct = Math.round(d.progress * 100);
  // No size yet (or a site that never says): a sweep instead of a percentage.
  const unknown = d.state === "downloading" && d.progress <= 0;
  const sub = d.state === "probing" ? "Starting" : d.state === "verifying" ? "Checking the file" : unknown ? speedText(d.speed) : `${pct}%, ${speedText(d.speed)}`;
  return (
    <div className="dl">
      <div className={unknown ? "fill sweep" : "fill"} style={unknown ? undefined : { width: `${pct}%` }} role="progressbar" aria-label={d.fileName} aria-valuemin={0} aria-valuemax={100} aria-valuenow={unknown ? undefined : pct} />
      <div className="in">
        <Icon name={fileKind(d.fileName)} size={22} />
        <div className="text">
          <div className="name" title={d.fileName}>{d.fileName}</div>
          <div className="sub">{sub}</div>
        </div>
      </div>
    </div>
  );
}

function Popup() {
  const [s, setS] = useState<PopupState | null>(null);
  const [v, setV] = useState<VideosState | null>(null);
  const [card, setCard] = useState<PageVideo | null>(null);
  const [choice, setChoice] = useState("");
  const [sent, setSent] = useState("");
  const [onCard, setOnCard] = useState(false); // the answer is shown beside the button that was pressed
  const [fallback, setFallback] = useState(""); // mobile: the page or stream to open in the app instead
  const refresh = () => {
    void send<VideosState>({ type: "getVideos" }).then(setV);
    return send<PopupState>({ type: "getState" }).then(setS);
  };
  const grab = async (msg: object, label: string, url: string, fromCard = false) => {
    setOnCard(fromCard);
    setSent("Sending…");
    setFallback("");
    const r = await send<{ ok: boolean; label?: string } | boolean>(msg);
    const ok = typeof r === "object" ? !!r?.ok : !!r;
    setSent(ok ? (typeof r === "object" && r?.label ? r.label : `Sent to Download Buddy${label}`) : "Couldn't reach Download Buddy.");
    if (!ok && MOBILE) setFallback(url);
  };
  useEffect(() => {
    void refresh();
    const t = setInterval(refresh, 1000);
    return () => clearInterval(t);
  }, []);
  // Once per page: is this tab one video? Then it gets its own card.
  useEffect(() => {
    setCard(null);
    setChoice("");
    if (s?.connection !== "connected" || !/^https?:/.test(v?.pageUrl ?? "")) return;
    let stale = false;
    void send<PageVideo | null>({ type: "getPreview" }).then((c) => !stale && setCard(c ?? null));
    return () => void (stale = true);
  }, [s?.connection, v?.pageUrl]);
  if (!s) return <div className="popup"><p className="wait muted">Loading…</p></div>;
  const paused = !s.settings.captureEnabled || (s.settings.pausedUntil != null && s.settings.pausedUntil > Date.now());

  const openOptions = () => void browser.runtime.openOptionsPage();
  const web = !!v && /^https?:/.test(v.pageUrl);
  const note = (
    <>
      {sent && <p className="small muted" role="status">{sent}</p>}
      {fallback && <p className="small"><a href={intentLink(fallback)} target="_blank">Open in the app instead</a></p>}
    </>
  );
  // The card stands for "this page's video"; without it there is a plain button for that.
  const others = web && (!card || v.streams.length > 0);
  const active = s.status.active;
  const cardTitle = card?.title || v?.title || "Video";
  // The card's Download adds at once; the window with the video's real sizes stays one press away.
  const hasWindow = !MOBILE && s.settings.askBeforeDownload && !s.settings.videoAuto;

  const body = {
    "not-paired": (
      <section className="state">
        <h2>Pair with the Android app</h2>
        <p className="muted">In Download Buddy on this device, open Settings, then Browser pairing, and enter the code in this extension's options.</p>
        <button className="btn primary" onClick={openOptions}>Enter code</button>
      </section>
    ),
    connecting: <section className="state"><p className="muted">Connecting…</p></section>,
    "not-installed": (
      <section className="state">
        <h2>Download Buddy isn't installed</h2>
        <p className="muted">Install the Download Buddy app and open it once. This extension connects by itself.</p>
        <button className="btn primary" onClick={() => send({ type: "retry" }).then(refresh)}>Check again</button>
      </section>
    ),
    "version-mismatch": (
      <section className="state">
        <h2>Please update Download Buddy</h2>
        <p className="muted">This extension is newer than the app. Update the app, then reopen the browser.</p>
      </section>
    ),
    "app-not-running": (
      <section className="state">
        <h2>Download Buddy isn't running</h2>
        <p className="muted">Downloads stay with the browser until it is.</p>
        {MOBILE ? (
          <a className="btn primary" href={intentLink()} target="_blank">Start Download Buddy</a>
        ) : (
          <button className="btn primary" onClick={async () => { await send({ type: "openApp" }); await send({ type: "retry" }); void refresh(); }}>Start Download Buddy</button>
        )}
      </section>
    ),
    connected: (
      <>
        {card && (
          <section className="card" aria-label="Video on this page">
            <div className="cardhead">
              <Thumb src={card.thumbnail} />
              <div className="text">
                <div className="title" title={cardTitle}>{cardTitle}</div>
                <div className="sub">Video on this page</div>
              </div>
            </div>
            <div className="cardrow">
              <span className="select">
                <select aria-label="Quality" value={choice || card.pick} onChange={(e) => setChoice(e.target.value)}>
                  {card.qualities.map((q) => <option key={q.preset} value={q.preset}>{qualityName(q)}</option>)}
                </select>
                <Icon name="chevron" size={18} />
              </span>
              <button
                className="btn primary"
                disabled={onCard && sent === "Sending…"}
                onClick={() => grab({ type: "grab", preset: choice || card.pick, url: card.url, title: card.title, thumbnail: card.thumbnail }, ".", card.url, true)}
              >
                Download
              </button>
            </div>
            {hasWindow && <button className="link" onClick={() => grab({ type: "grab" }, ".", card.url, true)}>See all qualities and sizes</button>}
            {onCard && note}
          </section>
        )}
        <section className="list">
          <h2>{active.length ? `Downloading, ${speedText(s.status.totalSpeed)}` : "Nothing downloading"}</h2>
          {active.slice(0, SHOWN).map((d) => <Row key={d.id} d={d} />)}
          {active.length > SHOWN && <p className="more muted small">{active.length - SHOWN} more in Download Buddy</p>}
        </section>
        {others && (
          <section className="list">
            <h2>{card ? "Streams this page loaded" : "Videos on this page"}</h2>
            {v.streams.map((x) => {
              const file = new URL(x.url).pathname.split("/").pop() || x.url;
              return (
                <div key={x.url} className="stream">
                  <Icon name="video" size={22} />
                  <div className="text">
                    <div className="name" title={x.url}>{file}</div>
                    <div className="sub">{x.kind.toUpperCase()} stream</div>
                  </div>
                  <button className="btn" onClick={() => grab({ type: "grabStream", url: x.url }, ".", x.url)}>Download</button>
                </div>
              );
            })}
            {!card && <button className="btn" onClick={() => grab({ type: "grab" }, ".", v.pageUrl)}>Download this page's video</button>}
            {!(onCard && card) && note}
          </section>
        )}
      </>
    ),
  }[s.connection];

  return (
    <div className="popup">
      <header>
        <Logo />
        <h1>Download Buddy</h1>
        {s.appVersion && <span className="muted small">v{s.appVersion}</span>}
        <button className="iconbtn" aria-label="Options" title="Options" onClick={openOptions}><Icon name="options" /></button>
      </header>
      <main>
        {body}
        {MOBILE && s.connection !== "connected" && web && (
          <section className="links">
            {v.streams.map((x) => (
              <p key={x.url}><a href={intentLink(x.url)} target="_blank">Open the {x.kind.toUpperCase()} video in the app</a></p>
            ))}
            <p><a href={intentLink(v.pageUrl)} target="_blank">Send this page to the app</a></p>
            <p className="muted small">Downloads that need your sign-in only work while the app is connected.</p>
          </section>
        )}
      </main>
      <footer>
        <label className="toggle">
          <span>Catch downloads from this browser</span>
          <input
            type="checkbox"
            role="switch"
            checked={!paused}
            onChange={(e) => send({ type: "save", patch: { captureEnabled: true, pausedUntil: e.target.checked ? null : Date.now() + 3600_000 } }).then(refresh)}
          />
        </label>
        {paused && (
          <p className="muted small paused">
            {s.settings.captureEnabled && s.settings.pausedUntil
              ? `Paused, resumes in ${Math.max(1, Math.round((s.settings.pausedUntil - Date.now()) / 60000))} min. Turn it on to resume now.`
              : "Turned off: downloads stay with the browser."}
          </p>
        )}
        {s.connection === "connected" && <button className="btn" onClick={() => send({ type: "openApp" })}>Open Download Buddy</button>}
      </footer>
    </div>
  );
}

if (MOBILE) document.body.classList.add("mobile");
createRoot(document.getElementById("root")!).render(<Popup />);
