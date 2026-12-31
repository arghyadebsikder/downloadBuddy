import { Loader2, XCircle } from "lucide-react";
import { useEffect, useState } from "react";
import { api, errText } from "../api";
import { formatSize } from "../format";
import { useDownloads } from "../store";
import type { TorrentInfo } from "../types";
import { Button, Dialog } from "./ui";

/** Pick which files of a torrent to download. */
export function TorrentDialog({ source, onClose }: { source: string; onClose(): void }) {
  const settings = useDownloads((s) => s.settings);
  const toast = useDownloads((s) => s.toast);
  const [info, setInfo] = useState<TorrentInfo | null>(null);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [dir, setDir] = useState(localStorage.getItem("lastDir") || settings?.downloadDir || "");
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let on = true;
    api.torrentInfo(source).then((i) => {
      if (!on) return;
      setInfo(i);
      setPicked(new Set(i.files.map((f) => f.index)));
    }).catch((e) => on && setErr(errText(e)));
    return () => { on = false; };
  }, [source]);

  const size = info?.files.filter((f) => picked.has(f.index)).reduce((a, f) => a + f.size, 0) ?? 0;
  const toggle = (i: number) => {
    const next = new Set(picked);
    if (!next.delete(i)) next.add(i);
    setPicked(next);
  };
  const start = async () => {
    setBusy(true); setErr("");
    try {
      const all = picked.size === info!.files.length;
      await api.torrentAdd(info!, all ? null : [...picked], dir || undefined);
      localStorage.setItem("lastDir", dir);
      toast("success", `Added ${info!.name}`);
      onClose();
    } catch (e) { setErr(errText(e)); setBusy(false); }
  };

  return (
    <Dialog
      title="Download torrent"
      wide
      onClose={onClose}
      actions={<><Button variant="ghost" onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!info || picked.size === 0} loading={busy} onClick={start}>Start torrent</Button></>}
    >
      {!info && !err && <div className="info box" role="status"><Loader2 size={16} className="spin" aria-hidden />Getting the list of files… This can take a minute for magnet links.</div>}
      {info && (
        <>
          <div>
            <p><strong>{info.name}</strong></p>
            <p className="help">{picked.size} of {info.files.length} files, {formatSize(size)}</p>
          </div>
          <ul className="picklist">
            {info.files.map((f) => (
              <li key={f.index}><label><input type="checkbox" checked={picked.has(f.index)} onChange={() => toggle(f.index)} /> <span className="t" title={f.path}>{f.path}</span></label><span className="num">{formatSize(f.size)}</span></li>
            ))}
          </ul>
          <div className="field">
            <label htmlFor="t-dir">Folder</label>
            <div className="with-btn">
              <input id="t-dir" type="text" value={dir} onChange={(e) => setDir(e.target.value)} />
              <Button onClick={async () => { const d = await api.pickFolder(dir); if (d) setDir(d); }}>Browse</Button>
            </div>
          </div>
        </>
      )}
      {err && <div className="info bad" role="alert"><XCircle size={16} aria-hidden />{err}</div>}
    </Dialog>
  );
}
