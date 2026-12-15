import { Download, Info, Pause, Play, Plus, Settings as Cog, Trash2 } from "lucide-react";
import { useState } from "react";
import { isLink } from "../format";
import { useDownloads } from "../store";
import { Button, IconButton } from "./ui";

interface Props {
  onAdd(url: string): void;
  onSettings(): void;
  onAskRemove(ids: string[]): void;
  onDetails(id: string): void;
}

export function Toolbar({ onAdd, onSettings, onAskRemove, onDetails }: Props) {
  const [url, setUrl] = useState("");
  const { items, selection, pause, resume } = useDownloads();
  const sel = [...selection].map((id) => items[id]).filter(Boolean);
  const RESUMABLE = ["paused", "failed", "waiting"];
  const canResume = sel.some((s) => RESUMABLE.includes(s.state));
  const canPause = sel.some((s) => ["queued", "probing", "downloading", "waiting", "verifying"].includes(s.state));
  const add = () => { onAdd(url.trim()); setUrl(""); };
  return (
    <div className="toolbar">
      <Download size={20} color="var(--accent)" aria-hidden />
      <input className="link" placeholder="Paste a link to download…" value={url} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === "Enter" && add()} aria-label="Download link" title={url && !isLink(url) ? "Enter a link that starts with http:// or https://" : undefined} />
      <Button variant="primary" icon={<Plus size={16} />} onClick={add}>Add</Button>
      <span className="sep" />
      <IconButton icon={<Play size={20} />} label="Resume" disabled={!canResume} onClick={() => resume(sel.filter((s) => RESUMABLE.includes(s.state)).map((s) => s.id))} />
      <IconButton icon={<Pause size={20} />} label="Pause" disabled={!canPause} onClick={() => pause(sel.map((s) => s.id))} />
      <IconButton icon={<Info size={20} />} label="Details (Alt+Enter)" disabled={sel.length !== 1} onClick={() => onDetails(sel[0].id)} />
      <IconButton icon={<Trash2 size={20} />} label="Delete" disabled={sel.length === 0} onClick={() => onAskRemove(sel.map((s) => s.id))} />
      <IconButton icon={<Cog size={20} />} label="Settings (Ctrl+,)" onClick={onSettings} />
    </div>
  );
}
