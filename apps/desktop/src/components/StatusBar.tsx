import { Gauge, WifiOff } from "lucide-react";
import { useState } from "react";
import { formatLimit, formatSpeed } from "../format";
import { msg } from "../messages";
import { useDownloads } from "../store";
import { Button, ContextMenu, Dialog } from "./ui";

const PRESETS: [string, number | null][] = [["Off", null], ["512 KB/s", 512 * 1024], ["1 MB/s", 1024 * 1024], ["5 MB/s", 5 * 1024 * 1024], ["10 MB/s", 10 * 1024 * 1024]];

export function StatusBar() {
  const items = useDownloads((s) => s.items);
  const limit = useDownloads((s) => s.settings?.speedLimit ?? null);
  const online = useDownloads((s) => s.online);
  const setLimit = useDownloads((s) => s.setSpeedLimit);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [custom, setCustom] = useState<string | null>(null);
  const all = Object.values(items);
  const active = all.filter((i) => i.state === "downloading" || i.state === "probing" || i.state === "verifying").length;
  const queued = all.filter((i) => i.state === "queued" || i.state === "waiting").length;
  const speed = all.reduce((n, i) => n + (i.state === "downloading" ? i.speed : 0), 0);
  const mb = Number(custom);
  return (
    <div className="statusbar">
      <span>{active} active · {queued} queued</span>
      {!online && <span className="offline"><WifiOff size={14} />{msg.offline}</span>}
      <span className="right">
        <button className="limit" title="Speed limit" onClick={(e) => { e.stopPropagation(); const r = e.currentTarget.getBoundingClientRect(); setMenu({ x: r.left, y: r.top - 190 }); }}>
          <Gauge size={14} />Limit: {formatLimit(limit)}
        </button>
        <span>{speed > 0 ? `↓ ${formatSpeed(speed)}` : ""}</span>
      </span>
      {menu && (
        <ContextMenu
          x={menu.x} y={menu.y} onClose={() => setMenu(null)}
          items={[...PRESETS.map(([label, rate]) => ({ label: (limit === rate ? "✓ " : "") + label, run: () => { setMenu(null); setLimit(rate); } })), { label: "Custom…", run: () => { setMenu(null); setCustom(limit ? String(limit / 1048576) : "2"); } }]}
        />
      )}
      {custom != null && (
        <Dialog title="Speed limit" onClose={() => setCustom(null)} actions={<><Button onClick={() => setCustom(null)}>Cancel</Button><Button variant="primary" disabled={!(mb > 0)} onClick={() => { setLimit(Math.round(mb * 1048576)); setCustom(null); }}>Set limit</Button></>}>
          <div className="field">
            <label htmlFor="lim">Maximum speed for all downloads (MB per second)</label>
            <input id="lim" type="number" min={0.1} step={0.5} value={custom} onChange={(e) => setCustom(e.target.value)} />
          </div>
        </Dialog>
      )}
    </div>
  );
}
