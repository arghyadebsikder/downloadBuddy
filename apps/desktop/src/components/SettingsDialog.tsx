import { Check, Globe, TriangleAlert } from "lucide-react";
import { useEffect, useState } from "react";
import { api, errText } from "../api";
import { msg } from "../messages";
import { useDownloads } from "../store";
import { CHOICES, LABEL } from "../media";
import type { BrowserRow, Preset, Settings } from "../types";
import { ToolsPanel } from "./ToolsPanel";
import { ScheduleTab } from "./ScheduleTab";
import { UpdateSettings } from "./UpdateBar";
import { Button, Dialog } from "./ui";

export function SettingsDialog({ onClose }: { onClose(): void }) {
  const current = useDownloads((s) => s.settings)!;
  const save = useDownloads((s) => s.saveSettings);
  const toast = useDownloads((s) => s.toast);
  const [s, setS] = useState<Settings>(current);
  const [err, setErr] = useState("");
  const [tab, setTab] = useState<"general" | "browser" | "media" | "schedule">("general");
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setS((p) => ({ ...p, [k]: v }));
  const submit = async () => {
    try { await save(s); toast("success", msg.settingsSaved); onClose(); } catch (e) { setErr(errText(e)); }
  };
  return (
    <Dialog
      label="Settings"
      wide
      head={<>
        <h1>Settings</h1>
        <div className="tabs" role="tablist">
          {(["general", "browser", "media", "schedule"] as const).map((t) => <button type="button" key={t} role="tab" aria-selected={tab === t} className={"tab" + (tab === t ? " on" : "")} onClick={() => setTab(t)}>{t === "general" ? "General" : t === "browser" ? "Browser" : t === "media" ? "Media" : "Scheduler"}</button>)}
        </div>
      </>}
      onClose={onClose}
      actions={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" onClick={submit}>Save</Button></>}
    >
      {tab === "browser" ? <BrowserTab s={s} set={set} /> : tab === "media" ? <MediaTab s={s} set={set} /> : tab === "schedule" ? <ScheduleTab s={s} set={set} /> : <>
      <h3>Downloads</h3>
      <div className="field">
        <label htmlFor="s-dir">Download folder</label>
        <div className="with-btn">
          <input id="s-dir" type="text" value={s.downloadDir} onChange={(e) => set("downloadDir", e.target.value)} />
          <Button onClick={async () => { const d = await api.pickFolder(s.downloadDir); if (d) set("downloadDir", d); }}>Browse</Button>
        </div>
      </div>
      <div className="field">
        <label htmlFor="s-conn">Connections per download: {s.maxConnections}</label>
        <input id="s-conn" type="range" min={1} max={16} value={s.maxConnections} onChange={(e) => set("maxConnections", +e.target.value)} />
        <span className="help">More connections can be faster but some servers block too many.</span>
      </div>
      <div className="field">
        <label htmlFor="s-act">Simultaneous downloads</label>
        <input id="s-act" type="number" min={1} max={10} value={s.maxActive} onChange={(e) => set("maxActive", Math.max(1, Math.min(10, +e.target.value || 1)))} />
      </div>
      <div className="field check"><label><input type="checkbox" checked={s.categoryFolders} onChange={(e) => set("categoryFolders", e.target.checked)} /> Sort downloads into folders by type inside the download folder (Video, Music, Documents, Compressed, Programs, Images, Other)</label></div>
      <div className="field check"><label><input type="checkbox" checked={s.autoResume} onChange={(e) => set("autoResume", e.target.checked)} /> Continue unfinished downloads when the app starts</label></div>
      <div className="field check"><label><input type="checkbox" checked={s.keepAwake} onChange={(e) => set("keepAwake", e.target.checked)} /> Keep the computer awake while downloading</label></div>
      <div className="field check"><label><input type="checkbox" checked={s.verifyFiles} onChange={(e) => set("verifyFiles", e.target.checked)} /> Check finished files (checksum) when one is known</label></div>
      <h3>App</h3>
      <div className="field">
        <label htmlFor="s-theme">Theme</label>
        <select id="s-theme" value={s.theme} onChange={(e) => set("theme", e.target.value as Settings["theme"])}>
          <option value="system">System</option><option value="light">Light</option><option value="dark">Dark</option>
        </select>
      </div>
      <div className="field">
        <label htmlFor="s-close">Close button</label>
        <select id="s-close" value={s.closeToTray ? "tray" : "quit"} onChange={(e) => set("closeToTray", e.target.value === "tray")}>
          <option value="tray">Minimise to tray</option><option value="quit">Quit</option>
        </select>
      </div>
      <div className="field check"><label><input type="checkbox" checked={s.startWithSystem} onChange={(e) => set("startWithSystem", e.target.checked)} /> Start Download Buddy when I sign in (in the tray)</label></div>
      <div className="field check"><label><input type="checkbox" checked={s.checkUpdates} onChange={(e) => set("checkUpdates", e.target.checked)} /> Check for new versions of Download Buddy once a day</label></div>
      <UpdateSettings />
      <h3>Windows</h3>
      <div className="field check"><label><input type="checkbox" checked={s.askBeforeDownload} onChange={(e) => set("askBeforeDownload", e.target.checked)} /> Ask me before each download starts (name, size and folder, from the browser and from links added here)</label></div>
      <div className="field check"><label><input type="checkbox" checked={s.showFinishedWindow} onChange={(e) => set("showFinishedWindow", e.target.checked)} /> Show a window when a download finishes</label></div>
      <div className="field check"><label><input type="checkbox" checked={s.finishedSound} disabled={!s.showFinishedWindow} onChange={(e) => set("finishedSound", e.target.checked)} /> Play a sound with it</label></div>
      <div className="field check"><label><input type="checkbox" checked={s.clipboardWatch} onChange={(e) => set("clipboardWatch", e.target.checked)} /> Offer to download a file link when I copy one</label></div>
      <h3>Network</h3>
      <div className="field">
        <label htmlFor="s-proxy">Proxy</label>
        <select id="s-proxy" value={s.proxyMode} onChange={(e) => set("proxyMode", e.target.value as Settings["proxyMode"])}>
          <option value="system">Use the system's proxy</option><option value="none">No proxy</option><option value="manual">My own proxy</option>
        </select>
        {s.proxyMode === "manual" && <input id="s-proxy-url" type="text" aria-label="Proxy address" placeholder="http://host:8080 or socks5://host:1080 (a login can go in front: user:password@host)" value={s.proxyUrl} onChange={(e) => set("proxyUrl", e.target.value)} />}
      </div>
      <div className="field">
        <label htmlFor="s-retry">Retries before giving up (0 = never give up)</label>
        <input id="s-retry" type="number" min={0} max={1000} value={s.retryAttempts} onChange={(e) => set("retryAttempts", Math.max(0, +e.target.value || 0))} />
      </div>
      <div className="field">
        <label htmlFor="s-ct">Connect timeout (seconds)</label>
        <input id="s-ct" type="number" min={1} max={600} value={s.connectTimeoutS} onChange={(e) => set("connectTimeoutS", Math.max(1, +e.target.value || 30))} />
      </div>
      <div className="field">
        <label htmlFor="s-rt">Read timeout (seconds)</label>
        <input id="s-rt" type="number" min={1} max={600} value={s.readTimeoutS} onChange={(e) => set("readTimeoutS", Math.max(1, +e.target.value || 60))} />
      </div>
      <h3>Torrents</h3>
      <div className="field">
        <label htmlFor="s-ratio">Torrents: keep uploading until this ratio (0 = don't upload after finishing)</label>
        <input id="s-ratio" type="number" min={0} max={100} step={0.1} value={s.torrentRatio} onChange={(e) => set("torrentRatio", Math.max(0, +e.target.value || 0))} />
      </div>
      <div className="field">
        <label htmlFor="s-seed">Torrents: stop seeding after (minutes, 0 = no time limit)</label>
        <input id="s-seed" type="number" min={0} value={s.torrentSeedMinutes} onChange={(e) => set("torrentSeedMinutes", Math.max(0, Math.floor(+e.target.value || 0)))} />
      </div>
      <div className="field check"><label><input type="checkbox" checked={s.torrentDht} onChange={(e) => set("torrentDht", e.target.checked)} /> Torrents: find peers without a tracker (DHT)</label></div>
      </>}
      {err && <div className="info bad" role="alert">{err}</div>}
    </Dialog>
  );
}

function BrowserTab({ s, set }: { s: Settings; set: <K extends keyof Settings>(k: K, v: Settings[K]) => void }) {
  const [rows, setRows] = useState<BrowserRow[] | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => { api.checkBrowsers().then(setRows).catch(() => setRows([])); }, []);
  const chip = (r: BrowserRow) =>
    r.sandboxed ? <span className="chip warn"><TriangleAlert size={14} aria-hidden />Not available for sandboxed browsers</span>
    : !r.registered ? <span className="chip bad"><TriangleAlert size={14} aria-hidden />Not registered</span>
    : r.extensionSeen ? <span className="chip ok"><Check size={14} aria-hidden />Ready</span>
    : <span className="chip warn"><TriangleAlert size={14} aria-hidden />Extension not detected</span>;
  return (
    <>
      <p className="muted">Install the Download Buddy extension in your browser to capture downloads automatically.</p>
      <div className="browsers">
        {rows == null && <span className="muted">Checking…</span>}
        {rows?.length === 0 && <span className="muted">No supported browser found.</span>}
        {rows?.map((r) => <div key={r.id} className="brow"><Globe size={18} aria-hidden /><span className="n">{r.name}</span>{chip(r)}</div>)}
      </div>
      <div><Button loading={busy} onClick={async () => { setBusy(true); try { setRows(await api.repairIntegration()); } finally { setBusy(false); } }}>Repair integration</Button></div>
      <div className="field check"><label><input type="checkbox" checked={s.capturePrivate} onChange={(e) => set("capturePrivate", e.target.checked)} /> Also capture downloads from private windows</label></div>
      <div className="field">
        <label htmlFor="s-min">Capture files larger than (MB)</label>
        <input id="s-min" type="number" min={0} value={Math.round(s.captureMinSize / 1048576)} onChange={(e) => set("captureMinSize", Math.max(0, +e.target.value || 0) * 1048576)} />
      </div>
      <div className="field">
        <label htmlFor="s-ext">File types to capture (separated by spaces)</label>
        <input id="s-ext" type="text" value={s.captureExtensions.join(" ")} onChange={(e) => set("captureExtensions", e.target.value.toLowerCase().split(/[\s,]+/).filter(Boolean))} />
      </div>
      <div className="field">
        <label htmlFor="s-ex">Sites that are never captured (one per line, e.g. *.mybank.com)</label>
        <textarea id="s-ex" rows={3} value={s.captureExcludedSites.join("\n")} onChange={(e) => set("captureExcludedSites", e.target.value.split(/\n/).map((x) => x.trim()).filter(Boolean))} />
      </div>
    </>
  );
}

const QUALITIES: [Preset, string][] = CHOICES.map((p) => [p, LABEL[p]]);

function MediaTab({ s, set }: { s: Settings; set: <K extends keyof Settings>(k: K, v: Settings[K]) => void }) {
  return (
    <>
      <div className="field">
        <label htmlFor="s-mq">Default quality</label>
        <select id="s-mq" value={s.mediaQuality} onChange={(e) => set("mediaQuality", e.target.value as Preset)}>
          {QUALITIES.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
        </select>
      </div>
      <div className="field">
        <label htmlFor="s-mc">Video file type</label>
        <select id="s-mc" value={s.mediaContainer} onChange={(e) => set("mediaContainer", e.target.value as Settings["mediaContainer"])}>
          <option value="mp4">MP4</option><option value="mkv">MKV</option><option value="webm">WebM</option>
        </select>
      </div>
      <div className="field check"><label><input type="checkbox" checked={s.mediaSubs} onChange={(e) => set("mediaSubs", e.target.checked)} /> Include subtitles when the video has them</label></div>
      <div className="field check"><label><input type="checkbox" checked={s.mediaCookies} onChange={(e) => set("mediaCookies", e.target.checked)} /> Use my browser's sign-in for the page (for sites that need an account)</label></div>
      <div className="field check"><label><input type="checkbox" checked={s.ytdlpAutoUpdate} onChange={(e) => set("ytdlpAutoUpdate", e.target.checked)} /> Update yt-dlp every week</label></div>
      <div className="field"><label>Helper programs</label><ToolsPanel /></div>
    </>
  );
}
