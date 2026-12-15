import { formatSpeed } from "../format";
import { useDownloads } from "../store";

export function StatusBar() {
  const items = useDownloads((s) => s.items);
  const all = Object.values(items);
  const active = all.filter((i) => i.state === "downloading" || i.state === "probing").length;
  const queued = all.filter((i) => i.state === "queued").length;
  const speed = all.reduce((n, i) => n + (i.state === "downloading" ? i.speed : 0), 0);
  return (
    <div className="statusbar">
      <span>{active} active · {queued} queued</span>
      <span>{speed > 0 ? `↓ ${formatSpeed(speed)}` : ""}</span>
    </div>
  );
}
