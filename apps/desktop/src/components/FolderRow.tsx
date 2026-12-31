import { Folder } from "lucide-react";
import { useState } from "react";
import { api } from "../api";
import { useDownloads } from "../store";
import { Button } from "./ui";

/** "Downloads, Video  Change": where a download will be saved. Change opens the path for editing. */
export function FolderRow({ dir, onChange, kind }: { dir: string; onChange(d: string): void; kind: "Video" | "Music" }) {
  const settings = useDownloads((s) => s.settings);
  const [editing, setEditing] = useState(false);
  const last = dir.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || dir || "Download folder";
  // In the download folder itself, files are sorted into a folder for their type.
  const where = settings?.categoryFolders && dir === settings.downloadDir ? `${last}, ${kind}` : last;
  if (!editing) {
    return (
      <div className="folder">
        <Folder size={20} strokeWidth={1.8} aria-hidden />
        <span className="where" title={dir}>{where}</span>
        <button type="button" className="link" aria-label="Change folder" onClick={() => setEditing(true)}>Change</button>
      </div>
    );
  }
  return (
    <div className="field">
      <label htmlFor="m-dir">Folder</label>
      <div className="with-btn">
        <input id="m-dir" type="text" autoFocus value={dir} onChange={(e) => onChange(e.target.value)} />
        <Button onClick={async () => { const d = await api.pickFolder(dir); if (d) onChange(d); }}>Browse</Button>
      </div>
    </div>
  );
}
