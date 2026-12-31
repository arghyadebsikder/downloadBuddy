import { Check, Download, TriangleAlert } from "lucide-react";
import { useEffect, useState } from "react";
import { api, errText, onToolProgress } from "../api";
import { formatSize } from "../format";
import type { ToolStatus } from "../types";
import { Button } from "./ui";

const INFO: Record<ToolStatus["tool"], { name: string; what: string }> = {
  "yt-dlp": { name: "yt-dlp", what: "Reads video pages: YouTube and over a thousand other sites." },
  ffmpeg: { name: "FFmpeg", what: "Joins video and audio, and makes MP3 files." },
  deno: { name: "Deno", what: "Needed by a few sites to unlock their videos." },
};

/** The helper programs Download Buddy can install for video sites. */
export function ToolsPanel({ onChanged, need }: { onChanged?(t: ToolStatus[]): void; need?: string }) {
  const [tools, setTools] = useState<ToolStatus[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [prog, setProg] = useState<{ done: number; total: number | null } | null>(null);
  const [err, setErr] = useState("");
  useEffect(() => {
    api.toolsStatus().then(setTools).catch((e) => setErr(errText(e)));
    const un = onToolProgress((e) => { if (e.done != null) setProg({ done: e.done, total: e.total ?? null }); });
    return () => { un.then((f) => f()); };
  }, []);
  const install = async (t: string) => {
    setBusy(t); setErr(""); setProg(null);
    try { const next = await api.toolsInstall(t); setTools(next); onChanged?.(next); } catch (e) { setErr(errText(e)); }
    setBusy(null); setProg(null);
  };
  const missing = tools?.filter((t) => !t.installed && t.downloadable) ?? [];
  const installAll = async () => { for (const t of missing) await install(t.tool); };
  return (
    <div className="tools">
      {tools == null && <span className="muted">Checking…</span>}
      {tools?.map((t) => (
        <div key={t.tool} className="trow" data-tool={t.tool}>
          <div className="what">
            <strong>{INFO[t.tool].name}</strong>
            <div className="help">{INFO[t.tool].what}</div>
            {busy === t.tool && prog && (
              <div className="bar" role="progressbar"><i style={{ width: `${prog.total ? (prog.done / prog.total) * 100 : 30}%` }} /></div>
            )}
          </div>
          {t.installed
            ? <span className="chip ok"><Check size={14} aria-hidden />{t.version ? `Ready, ${t.version.slice(0, 18)}` : "Ready"}</span>
            : <span className="chip warn"><TriangleAlert size={14} aria-hidden />Not installed</span>}
          {(!t.installed || t.managed) && t.downloadable && (
            <Button icon={<Download size={14} aria-hidden />} loading={busy === t.tool} disabled={busy != null} variant={!t.installed && t.tool === need && missing.length < 2 ? "primary" : "secondary"} onClick={() => install(t.tool)}>
              {busy === t.tool && prog ? formatSize(prog.done) : t.installed ? "Update" : "Install"}
            </Button>
          )}
          {!t.installed && !t.downloadable && <span className="help">Install it with your package manager.</span>}
        </div>
      ))}
      {missing.length > 1 && <Button variant="primary" icon={<Download size={14} aria-hidden />} disabled={busy != null} onClick={installAll}>Install all</Button>}
      <span className="help">Each download is checked against the publisher's SHA-256 checksum before it is used.</span>
      {err && <div className="info bad" role="alert">{err}</div>}
    </div>
  );
}
