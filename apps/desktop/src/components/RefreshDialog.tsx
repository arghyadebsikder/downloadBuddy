import { AlertTriangle, Loader2, XCircle } from "lucide-react";
import { useState } from "react";
import { api, errText } from "../api";
import { isLink } from "../format";
import { msg } from "../messages";
import { useDownloads } from "../store";
import { Button, Dialog } from "./ui";

type Phase = { s: "idle" } | { s: "checking" } | { s: "mismatch"; reason: string } | { s: "error"; message: string };

/** Gives an expired download a fresh link, after checking it is the same file. */
export function RefreshDialog({ id, onClose }: { id: string; onClose(): void }) {
  const item = useDownloads((s) => s.items[id]);
  const toast = useDownloads((s) => s.toast);
  const [url, setUrl] = useState("");
  const [phase, setPhase] = useState<Phase>({ s: "idle" });
  const run = async (force: boolean) => {
    setPhase({ s: "checking" });
    try {
      const r = await api.refreshLink(id, url.trim(), force);
      if (r.result === "accepted") { toast("success", msg.refreshOk); onClose(); }
      else setPhase({ s: "mismatch", reason: r.reason });
    } catch (e) {
      setPhase({ s: "error", message: errText(e) });
    }
  };
  const busy = phase.s === "checking";
  return (
    <Dialog
      title="Refresh link"
      onClose={onClose}
      actions={
        <>
          <Button onClick={onClose}>Cancel</Button>
          {phase.s === "mismatch" && <Button variant="danger" onClick={() => run(true)}>Restart with this link</Button>}
          <Button variant="primary" disabled={!isLink(url)} loading={busy} onClick={() => run(false)}>Check and continue</Button>
        </>
      }
    >
      <p style={{ margin: 0, color: "var(--text-muted)" }}>{item?.fileName ? `${item.fileName}: ` : ""}{msg.refreshIntro}</p>
      <div className="field">
        <label htmlFor="r-url">New link</label>
        <input id="r-url" type="text" value={url} onChange={(e) => { setUrl(e.target.value); setPhase({ s: "idle" }); }} onKeyDown={(e) => e.key === "Enter" && isLink(url) && !busy && run(false)} />
      </div>
      {busy && <div className="info wait"><Loader2 size={16} className="spin" />{msg.refreshChecking}</div>}
      {phase.s === "mismatch" && <div className="info warn"><AlertTriangle size={16} />{phase.reason}</div>}
      {phase.s === "error" && <div className="info bad"><XCircle size={16} />{phase.message}</div>}
    </Dialog>
  );
}
