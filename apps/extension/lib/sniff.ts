/** Finding video streams (HLS and DASH playlists) that a page loads. */
export interface Sniffed {
  url: string;
  kind: "hls" | "dash";
  at: number;
}

/** What a request is, from its URL and content type. */
export function classify(url: string, contentType?: string | null): Sniffed["kind"] | null {
  let path = "";
  try {
    path = new URL(url).pathname.toLowerCase();
  } catch {
    return null;
  }
  const ct = (contentType ?? "").toLowerCase();
  if (path.endsWith(".m3u8") || ct.includes("mpegurl")) return "hls";
  if (path.endsWith(".mpd") || ct.includes("dash+xml")) return "dash";
  return null;
}

/** Adds a stream to a tab's list (no repeats, newest 20). */
export function addSniffed(list: Sniffed[], s: Sniffed): Sniffed[] {
  if (list.some((x) => x.url === s.url)) return list;
  return [...list, s].slice(-20);
}

/** Which stream to download when the user just says "this video": a master playlist beats a single quality. */
export function bestStream(list: Sniffed[]): Sniffed | undefined {
  const score = (s: Sniffed) => (/master|manifest|playlist|index/i.test(new URL(s.url).pathname.split("/").pop() ?? "") ? 2 : 0) + (s.kind === "dash" ? 1 : 0);
  return [...list].sort((a, b) => score(b) - score(a) || a.at - b.at)[0];
}
