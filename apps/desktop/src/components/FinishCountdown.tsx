import { useEffect, useState } from "react";
import type { FinishAction } from "../types";
import { Button, Dialog } from "./ui";

const TEXT: Record<FinishAction, string> = { nothing: "", quit: "Download Buddy quits", sleep: "The computer goes to sleep", shutdown: "The computer shuts down" };

export function FinishCountdown({ action, seconds, onCancel, onDone }: { action: FinishAction; seconds: number; onCancel(): void; onDone(): void }) {
  const [left, setLeft] = useState(seconds);
  useEffect(() => {
    const t = setInterval(() => setLeft((n) => n - 1), 1000);
    return () => clearInterval(t);
  }, []);
  useEffect(() => { if (left <= 0) onDone(); }, [left]);
  return (
    <Dialog title="Scheduled downloads finished" onClose={onCancel} actions={<Button variant="primary" onClick={onCancel}>Cancel</Button>}>
      <p style={{ margin: 0 }}>{TEXT[action]} in {Math.max(0, left)} s.</p>
    </Dialog>
  );
}
