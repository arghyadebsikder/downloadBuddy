import { useEffect, useState } from "react";
import { api } from "../api";
import { formatFree, formatLimit, formatSpeed } from "../format";
import { msg } from "../messages";
import { useDownloads } from "../store";
import { Button, ContextMenu, Dialog, onEnter } from "./ui";

const PRESETS: [string, number | null][] = [["No limit", null], ["512 KB/s", 512 * 1024], ["1 MB/s", 1024 * 1024], ["5 MB/s", 5 * 1024 * 1024], ["10 MB/s", 10 * 1024 * 1024]];

/** Free space on the download folder's drive: asked again now and then, and after each download. */
function useFreeSpace() {
  const dir = useDownloads((s) => s.settings?.downloadDir);
  const finished = useDownloads((s) => Object.values(s.items).filter((v) => v.state === "completed").length);
  const [free, setFree] = useState<number | null>(null);
  useEffect(() => {
    if (!dir) return;
    let on = true;
    const ask = () => void Promise.resolve().then(() => api.freeSpace(dir)).then((n) => on && setFree(typeof n === "number" ? n : null)).catch(() => on && setFree(null));
    ask();
    const t = setInterval(ask, 30000);
    return () => { on = false; clearInterval(t); };
  }, [dir, finished]);
  return free;
}

/** The bottom of the sidebar: total speed, the speed limit and free space. */
export function StatusBar() {
  const items = useDownloads((s) => s.items);
  const limit = useDownloads((s) => s.settings?.speedLimit ?? null);
  const online = useDownloads((s) => s.online);
  const setLimit = useDownloads((s) => s.setSpeedLimit);
  const free = useFreeSpace();
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [custom, setCustom] = useState<string | null>(null);
  const speed = Object.values(items).reduce((n, i) => n + (i.state === "downloading" ? i.speed : 0), 0);
  const mb = Number(custom);
  const apply = () => { if (mb > 0) { setLimit(Math.round(mb * 1048576)); setCustom(null); } };
  return (
    <div className="speed">
      <div className="big" title="Total download speed">{formatSpeed(speed)}</div>
      <button type="button" className="limit" title="Speed limit for all downloads" aria-haspopup="menu" onClick={(e) => { e.stopPropagation(); const r = e.currentTarget.getBoundingClientRect(); setMenu({ x: r.left, y: r.top - 232 }); }}>
        {formatLimit(limit)}
      </button>
      {free != null && <div className="free">{formatFree(free)} free</div>}
      {!online && <div className="offline" role="status">{msg.offline}</div>}
      {menu && (
        <ContextMenu
          x={menu.x} y={menu.y} onClose={() => setMenu(null)}
          items={[...PRESETS.map(([label, rate]) => ({ label, checked: limit === rate, run: () => { setMenu(null); setLimit(rate); } })), { label: "Custom…", run: () => { setMenu(null); setCustom(limit ? String(limit / 1048576) : "2"); } }]}
        />
      )}
      {custom != null && (
        <Dialog title="Speed limit" onClose={() => setCustom(null)} actions={<><Button variant="ghost" onClick={() => setCustom(null)}>Cancel</Button><Button variant="primary" disabled={!(mb > 0)} onClick={apply}>Set limit</Button></>}>
          <div className="field">
            <label htmlFor="lim">Maximum speed for all downloads (MB per second)</label>
            <input id="lim" type="number" min={0.1} step={0.5} value={custom} onChange={(e) => setCustom(e.target.value)} onKeyDown={onEnter(apply)} />
          </div>
        </Dialog>
      )}
    </div>
  );
}
