import { useState } from "react";
import { api, errText } from "../api";
import { msg } from "../messages";
import { useDownloads } from "../store";
import type { Settings } from "../types";
import { Button, Dialog } from "./ui";

export function SettingsDialog({ onClose }: { onClose(): void }) {
  const current = useDownloads((s) => s.settings)!;
  const save = useDownloads((s) => s.saveSettings);
  const toast = useDownloads((s) => s.toast);
  const [s, setS] = useState<Settings>(current);
  const [err, setErr] = useState("");
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setS((p) => ({ ...p, [k]: v }));
  const submit = async () => {
    try { await save(s); toast("success", msg.settingsSaved); onClose(); } catch (e) { setErr(errText(e)); }
  };
  return (
    <Dialog title="Settings" onClose={onClose} actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" onClick={submit}>Save</Button></>}>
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
      {err && <div className="info bad">{err}</div>}
    </Dialog>
  );
}
