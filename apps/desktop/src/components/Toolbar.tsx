import { ArrowDownToLine, Link2, Search, SlidersHorizontal, X } from "lucide-react";
import { useState } from "react";
import { isLink, isTorrent } from "../format";
import { warm } from "../links";
import { useDownloads } from "../store";
import { Button, IconButton, onEnter } from "./ui";

interface Props {
  onAdd(url: string): void;
  onSettings(): void;
}

/** The header: logo, the link field, search and settings. */
export function Toolbar({ onAdd, onSettings }: Props) {
  const [url, setUrl] = useState("");
  const query = useDownloads((s) => s.query);
  const setQuery = useDownloads((s) => s.setQuery);
  const [searching, setSearching] = useState(false);
  const add = () => { onAdd(url.trim()); setUrl(""); };
  // A link pasted into the empty field opens its window at once; several lines stay several links.
  const paste = (e: React.ClipboardEvent<HTMLInputElement>) => {
    const t = e.clipboardData.getData("text").trim();
    const all = e.currentTarget.selectionStart === 0 && e.currentTarget.selectionEnd === url.length;
    if (!all || !(isLink(t) || isTorrent(t) || t.split(/\s+/).filter(isLink).length > 1)) return;
    e.preventDefault();
    setUrl("");
    onAdd(t);
  };
  // Closing the search hands the keyboard back to the button that opened it.
  const [closed, setClosed] = useState(false);
  const closeSearch = () => { setQuery(""); setSearching(false); setClosed(true); };
  return (
    <header className="topbar">
      <span className="logo" aria-hidden><ArrowDownToLine size={19} strokeWidth={2.4} /></span>
      <div className="linkbar">
        <Link2 size={20} strokeWidth={1.8} aria-hidden />
        <input placeholder="Paste a link from any site" value={url} onChange={(e) => setUrl(e.target.value)} onPaste={paste} onFocus={warm} onKeyDown={onEnter(add)} aria-label="Download link" title={url && !isLink(url) ? "Enter a link that starts with http:// or https://" : undefined} />
        {/* The second click of a double click must not ask for another, empty window. */}
        <Button variant="primary" onClick={(e) => e.detail < 2 && add()}>Download</Button>
      </div>
      {searching || query ? (
        <div className="searchbox">
          <Search size={18} strokeWidth={1.8} aria-hidden />
          <input type="search" autoFocus placeholder="Search by name or link" aria-label="Search downloads" value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Escape" && closeSearch()} />
          <IconButton label="Close search" icon={<X size={16} aria-hidden />} onClick={closeSearch} />
        </div>
      ) : (
        <IconButton label="Search" autoFocus={closed} icon={<Search size={20} strokeWidth={1.8} aria-hidden />} onClick={() => { setSearching(true); setClosed(false); }} />
      )}
      <IconButton label="Settings (Ctrl+,)" icon={<SlidersHorizontal size={20} strokeWidth={1.8} aria-hidden />} onClick={onSettings} />
    </header>
  );
}
