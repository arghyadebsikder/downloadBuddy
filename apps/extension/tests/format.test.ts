import { describe, expect, it } from "vitest";
import { fileKind, hostText, sizeText, speedText } from "../lib/format";

describe("formatting", () => {
  it("shows sizes and speeds with sensible digits", () => {
    expect(sizeText(100)).toBe("1 KB");
    expect(sizeText(12.6 * 1048576)).toBe("12.6 MB");
    expect(sizeText(38 * 1048576)).toBe("38 MB");
    expect(sizeText(610 * 1048576)).toBe("610 MB");
    expect(sizeText(1.4 * 1073741824)).toBe("1.4 GB");
    expect(speedText(512 * 1024)).toBe("512 KB/s");
    expect(speedText(18.4 * 1048576)).toBe("18.4 MB/s");
  });
  it("picks an icon by file type", () => {
    expect(["a.MP4", "b.flac", "c.pdf", "d.tar.gz", "setup.exe", "noext", "x.unknown"].map(fileKind)).toEqual(["video", "music", "document", "archive", "program", "file", "file"]);
  });
  it("shows a link's site", () => {
    expect(hostText("https://www.youtube.com/watch?v=1")).toBe("youtube.com");
    expect(hostText("magnet:?xt=urn:btih:ab")).toBe("magnet:?xt=urn:btih:ab");
    expect(hostText("not a url")).toBe("not a url");
  });
});
