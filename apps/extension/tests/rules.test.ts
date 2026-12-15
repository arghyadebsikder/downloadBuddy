import { describe, expect, it } from "vitest";
import { DEFAULT_SETTINGS } from "../lib/protocol";
import { cookieHeader, extensionOf, shouldCapture, siteMatches } from "../lib/rules";

const S = { ...DEFAULT_SETTINGS };
const cap = (c: Parameters<typeof shouldCapture>[0], s = S) => shouldCapture(c, s, 1_000);

describe("shouldCapture", () => {
  it("captures configured file types by name or URL path", () => {
    expect(cap({ url: "https://h/files/app.zip" })).toBe(true);
    expect(cap({ url: "https://h/dl?id=3", filename: "C:\\Users\\me\\Downloads\\report.pdf" })).toBe(true);
    expect(cap({ url: "https://h/page.html" })).toBe(false);
  });
  it("captures large unlisted files, skips small ones, and lets the app judge unknown sizes", () => {
    expect(cap({ url: "https://h/dl?id=3", fileSize: 5_000_000 })).toBe(true);
    expect(cap({ url: "https://h/dl?id=3", fileSize: 1000 })).toBe(false);
    expect(cap({ url: "https://h/dl?id=3", fileSize: -1 })).toBe(true);
    expect(cap({ url: "https://h/dl?id=3" })).toBe(true);
    expect(cap({ url: "https://h/dl?id=3", fileSize: -1, mime: "text/html; charset=utf-8" })).toBe(false);
    expect(cap({ url: "https://h/dl?id=3", fileSize: 5_000_000 }, { ...S, minSizeBytes: 0 })).toBe(false);
  });
  it("leaves blob:, data:, file: and the extension's own downloads alone", () => {
    expect(cap({ url: "blob:https://h/uuid", filename: "a.zip" })).toBe(false);
    expect(cap({ url: "data:text/plain,hi", filename: "a.zip" })).toBe(false);
    expect(cap({ url: "file:///c:/a.zip" })).toBe(false);
    expect(cap({ url: "https://h/a.zip", byExtension: true })).toBe(false);
  });
  it("uses the final URL after redirects", () => {
    expect(cap({ url: "https://h/go", finalUrl: "https://cdn/x.iso" })).toBe(true);
    expect(cap({ url: "https://h/a.zip", finalUrl: "blob:x" })).toBe(false);
  });
  it("respects off, pause, private windows and excluded sites", () => {
    expect(cap({ url: "https://h/a.zip" }, { ...S, captureEnabled: false })).toBe(false);
    expect(cap({ url: "https://h/a.zip" }, { ...S, pausedUntil: 5_000 })).toBe(false);
    expect(shouldCapture({ url: "https://h/a.zip" }, { ...S, pausedUntil: 5_000 }, 6_000)).toBe(true); // the pause ended
    expect(cap({ url: "https://h/a.zip", incognito: true })).toBe(false);
    expect(cap({ url: "https://h/a.zip", incognito: true }, { ...S, capturePrivate: true })).toBe(true);
    expect(cap({ url: "https://files.mybank.com/a.zip" }, { ...S, excludedSites: ["*.mybank.com"] })).toBe(false);
    expect(cap({ url: "https://mybank.com/a.zip" }, { ...S, excludedSites: ["*.mybank.com"] })).toBe(false);
    expect(cap({ url: "https://notmybank.com/a.zip" }, { ...S, excludedSites: ["mybank.com"] })).toBe(true);
  });
  it("helpers", () => {
    expect(extensionOf("a/b\\Report.FINAL.PDF")).toBe("pdf");
    expect(extensionOf(".bashrc")).toBe("");
    expect(siteMatches("a.b.example.com", "example.com")).toBe(true);
  });
  it("builds cookie headers longest path first", () => {
    expect(cookieHeader([{ name: "a", value: "1", path: "/" }, { name: "b", value: "2", path: "/files" }])).toBe("b=2; a=1");
    expect(cookieHeader([])).toBe("");
  });
});
