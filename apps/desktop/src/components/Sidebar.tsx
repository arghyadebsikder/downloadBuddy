import clsx from "clsx";
import { Check, CircleAlert, Clock, Download, Menu } from "lucide-react";
import { matches, useDownloads, type Filter } from "../store";
import type { Category } from "../types";
import { CATEGORY_ICON } from "./DownloadRow";
import { StatusBar } from "./StatusBar";

const VIEWS: [Filter, string, typeof Menu][] = [
  ["all", "All", Menu],
  ["downloading", "Downloading", Download],
  ["queued", "Waiting", Clock],
  ["completed", "Finished", Check],
  ["attention", "Needs you", CircleAlert],
];
const CATS: [Category, string][] = [["video", "Video"], ["music", "Music"], ["documents", "Documents"], ["compressed", "Archives"], ["programs", "Programs"], ["images", "Images"], ["other", "Other"]];

export function Sidebar() {
  const items = useDownloads((s) => s.items);
  const filter = useDownloads((s) => s.filter);
  const setFilter = useDownloads((s) => s.setFilter);
  const all = Object.values(items);
  const btn = (f: Filter, label: string, I: typeof Menu) => {
    const n = all.filter((v) => matches(v, f)).length;
    return (
      <button type="button" key={f} className={clsx("nav", filter === f && "on")} aria-current={filter === f} onClick={() => setFilter(f)} data-filter={f}>
        <I size={18} strokeWidth={1.8} aria-hidden />
        <span>{label}</span>
        <em>{n || ""}</em>
      </button>
    );
  };
  return (
    <div className="sidebar">
      <nav className="views" aria-label="Views">
        {VIEWS.map(([f, label, I]) => btn(f, label, I))}
        <div className="divider" role="separator" />
        {CATS.map(([c, label]) => btn(`cat:${c}`, label, CATEGORY_ICON[c]))}
      </nav>
      <StatusBar />
    </div>
  );
}
