import { describe, expect, it } from "vitest";
import { addSniffed, bestStream, classify } from "../lib/sniff";

describe("sniffing", () => {
  it("recognises playlists by path or content type", () => {
    expect(classify("https://cdn/a/master.m3u8?token=1")).toBe("hls");
    expect(classify("https://cdn/a/video", "application/vnd.apple.mpegurl")).toBe("hls");
    expect(classify("https://cdn/a/video", "application/x-mpegURL; charset=utf-8")).toBe("hls");
    expect(classify("https://cdn/manifest.MPD")).toBe("dash");
    expect(classify("https://cdn/a.mp4")).toBeNull();
    expect(classify("not a url")).toBeNull();
  });
  it("keeps each stream once and at most twenty", () => {
    let l = addSniffed([], { url: "https://c/a.m3u8", kind: "hls", at: 1 });
    expect(addSniffed(l, { url: "https://c/a.m3u8", kind: "hls", at: 2 })).toBe(l);
    for (let i = 0; i < 30; i++) l = addSniffed(l, { url: `https://c/${i}.m3u8`, kind: "hls", at: 3 + i });
    expect(l.length).toBe(20);
  });
  it("prefers the master playlist", () => {
    const l = [
      { url: "https://c/720p/chunks.m3u8", kind: "hls" as const, at: 1 },
      { url: "https://c/master.m3u8", kind: "hls" as const, at: 2 },
    ];
    expect(bestStream(l)?.url).toBe("https://c/master.m3u8");
    expect(bestStream([])).toBeUndefined();
  });
});
