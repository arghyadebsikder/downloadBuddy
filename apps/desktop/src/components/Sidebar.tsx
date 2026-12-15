import clsx from "clsx";
import { AlertCircle, CheckCircle2, Clock, Download, List } from "lucide-react";
import { matches, useDownloads, type Filter } from "../store";

const VIEWS: { f: Filter; label: string; icon: React.ReactNode }[] = [
  { f: "all", label: "All downloads", icon: <List size={16} /> },
  { f: "downloading", label: "Downloading", icon: <Download size={16} /> },
  { f: "queued", label: "Queued", icon: <Clock size={16} /> },
  { f: "completed", label: "Completed", icon: <CheckCircle2 size={16} /> },
  { f: "attention", label: "Needs attention", icon: <AlertCircle size={16} /> },
];
const CATS = [["video", "Video"], ["music", "Music"], ["documents", "Documents"], ["compressed", "Compressed"], ["programs", "Programs"], ["images", "Images"], ["other", "Other"]];

export function Sidebar() {
  const items = useDownloads((s) => s.items);
  const filter = useDownloads((s) => s.filter);
  const setFilter = useDownloads((s) => s.setFilter);
  const all = Object.values(items);
  const btn = (f: Filter, label: string, icon?: React.ReactNode) => {
    const n = all.filter((v) => matches(v, f)).length;
    return (
      <button key={f} className={clsx("nav", filter === f && "on")} aria-current={filter === f} onClick={() => setFilter(f)} data-filter={f}>
        {icon}
        <span>{label}</span>
        <em>{n || ""}</em>
      </button>
    );
  };
  return (
    <nav className="sidebar" aria-label="Views">
      {VIEWS.map((v) => btn(v.f, v.label, v.icon))}
      <h3>Categories</h3>
      {CATS.map(([c, label]) => btn(`cat:${c}`, label))}
    </nav>
  );
}
