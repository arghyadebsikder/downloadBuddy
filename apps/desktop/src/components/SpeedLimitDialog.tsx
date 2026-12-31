import { useState } from "react";
import { api, errText } from "../api";
import { useDownloads } from "../store";
import { Button, Dialog, onEnter } from "./ui";

/** A speed limit for particular downloads: MB per second, empty for no limit. */
export function SpeedLimitDialog({ ids, current, onClose }: { ids: string[]; current: number | null; onClose(): void }) {
  const toast = useDownloads((s) => s.toast);
  const [value, setValue] = useState(current ? String(current / 1048576) : "");
  const mb = Number(value);
  const apply = (rate: number | null) => { ids.forEach((i) => api.setSpeedLimit(i, rate).catch((e) => toast("error", errText(e)))); onClose(); };
  const set = () => mb > 0 && apply(Math.round(mb * 1048576));
  return (
    <Dialog title="Speed limit for this download" onClose={onClose} actions={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button onClick={() => apply(null)}>No limit</Button><Button variant="primary" disabled={!(mb > 0)} onClick={set}>Set limit</Button></>}>
      <div className="field">
        <label htmlFor="dl-lim">Maximum speed (MB per second)</label>
        <input id="dl-lim" type="number" min={0.1} step={0.5} autoFocus value={value} onChange={(e) => setValue(e.target.value)} onKeyDown={onEnter(set)} />
        <span className="help">Only this download is slowed down. The limit for all downloads is in the sidebar.</span>
      </div>
    </Dialog>
  );
}
