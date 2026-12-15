import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("../api", () => ({
  api: { probeUrl: vi.fn(), addDownload: vi.fn(), pickFolder: vi.fn(), list: vi.fn(), getSettings: vi.fn(), refreshLink: vi.fn(), getDetails: vi.fn().mockResolvedValue(null) },
  errText: (e: unknown) => (e as { message: string }).message,
}));

import { api } from "../api";
import { AddDialog } from "../components/AddDialog";
import { SegmentMap } from "../components/DetailsPanel";
import { DownloadRow } from "../components/DownloadRow";
import { RefreshDialog } from "../components/RefreshDialog";
import { SelectLinksDialog } from "../components/SelectLinksDialog";
import { headersOf, kindOf } from "../browsers";
import { Sidebar } from "../components/Sidebar";
import { formatEta, formatSize, formatWhen } from "../format";
import { useDownloads } from "../store";
import type { DownloadView, State } from "../types";

const view = (o: Partial<DownloadView> = {}): DownloadView => ({
  id: "1", url: "http://h/file.zip", fileName: "file.zip", dir: "C:/d", category: "compressed", size: 1000, downloaded: 640, speed: 100, etaSecs: 4,
  state: "downloading", error: null, waitReason: null, attempt: 0, retryAt: null, verifyProgress: null, connectionsActive: 8, resumable: true,
  speedLimit: null, queuePos: 1, createdAt: 1, completedAt: null, source: null, ...o,
});
const SETTINGS = { downloadDir: "C:/d", maxConnections: 8, maxActive: 3, minSegment: 1, userAgent: "", theme: "system" as const, closeToTray: true, autoResume: true, keepAwake: true, verifyFiles: true, retryAttempts: 10, connectTimeoutS: 30, readTimeoutS: 60, speedLimit: null, categoryFolders: false, askBeforeCaptured: false, captureExtensions: ["zip"], captureMinSize: 1048576, captureExcludedSites: [], capturePrivate: false };

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
afterEach(cleanup);

describe("format", () => {
  it("sizes, eta, dates", () => {
    expect(formatSize(812)).toBe("812 B");
    expect(formatSize(4.2 * 1024 * 1024)).toBe("4.2 MB");
    expect(formatSize(1.8 * 1024 ** 3)).toBe("1.8 GB");
    expect(formatEta(45)).toBe("45 s");
    expect(formatEta(200)).toBe("3 min 20 s");
    expect(formatEta(3900)).toBe("1 h 5 min");
    expect(formatEta(null)).toBe("—");
    expect(formatWhen(1000, 1120)).toBe("2 min ago");
  });
});

describe("store", () => {
  it("applies events", () => {
    const s = useDownloads.getState();
    act(() => {
      s.onAdded(view({ state: "queued", downloaded: 0 }));
      s.onState(view({ state: "downloading", fileName: "a.zip", downloaded: 0 }));
      s.onProgress([{ id: "1", downloaded: 500, speed: 50, etaSecs: 10, connectionsActive: 4 }]);
    });
    let it = useDownloads.getState().items["1"];
    expect(it.fileName).toBe("a.zip");
    expect(it.downloaded).toBe(500);
    act(() => useDownloads.getState().onState(view({ state: "completed", fileName: "a.zip" })));
    it = useDownloads.getState().items["1"];
    expect(it.downloaded).toBe(1000);
    expect(it.speed).toBe(0);
    act(() => useDownloads.getState().onRemoved("1"));
    expect(useDownloads.getState().visible()).toEqual([]);
  });
});

describe("row", () => {
  const noop = () => {};
  const states: [State, Partial<DownloadView>, string][] = [
    ["queued", { downloaded: 0 }, "Queued"],
    ["probing", {}, "Connecting…"],
    ["downloading", {}, "64%"],
    ["downloading", { size: null }, "640 B"],
    ["paused", {}, "Paused"],
    ["completed", { completedAt: 1 }, "Done"],
    ["failed", { error: { code: "E_HTTP_404", message: "File not found on the server." } }, "Failed"],
    ["verifying", { verifyProgress: 0.4 }, "Verifying 40%"],
    ["waiting", { waitReason: "network", error: { code: "E_NET_OFFLINE", message: "Waiting for the internet connection." } }, "Waiting for network"],
    ["waiting", { waitReason: "retry", retryAt: Date.now() / 1000 + 12, attempt: 2 }, "Retrying in"],
    ["waiting", { waitReason: "diskSpace" }, "Not enough disk space"],
    ["linkExpired", { error: { code: "E_HTTP_403", message: "The download link has expired. Refresh it to continue." } }, "Refresh link"],
  ];
  it.each(states)("renders %s", (state, o, text) => {
    const { container } = render(<DownloadRow item={view({ state, ...o })} selected={false} onSelect={noop} onOpen={noop} onMenu={noop} onRetry={noop} />);
    expect(container.textContent).toContain(text);
    if (state === "failed") expect(container.textContent).toContain("File not found on the server.");
  });
  it("never shows 100% before completion", () => {
    const { container } = render(<DownloadRow item={view({ downloaded: 1000 })} selected={false} onSelect={noop} onOpen={noop} onMenu={noop} onRetry={noop} />);
    expect(container.textContent).toContain("99%");
  });
});

describe("add dialog", () => {
  it("shows probe result and enables download", async () => {
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 5 * 1024 * 1024, ranges: true, suggestedName: "a 1.iso", baseName: "a.iso" });
    useDownloads.setState({ settings: SETTINGS, items: {} });
    render(<AddDialog initialUrl="http://h/a.iso" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByText(/Resumable/)).toBeTruthy());
    expect((screen.getByLabelText("Save as") as HTMLInputElement).value).toBe("a 1.iso");
    expect(screen.getByText(/It will be saved as a 1.iso/)).toBeTruthy();
    expect(screen.getByText("Download")).toBeTruthy();
  });
  it("shows probe failure and offers Try anyway", async () => {
    vi.mocked(api.probeUrl).mockRejectedValue({ code: "E_HTTP_404", message: "File not found on the server." });
    render(<AddDialog initialUrl="http://h/missing" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByText("File not found on the server.")).toBeTruthy());
    expect(screen.getByText("Try anyway")).toBeTruthy();
  });
  it("warns when the server can't resume", async () => {
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 10, ranges: false, suggestedName: "a.bin", baseName: "a.bin" });
    render(<AddDialog initialUrl="http://h/a.bin" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByText(/Not resumable · 1 connection/)).toBeTruthy());
  });
  it("rejects non-links", () => {
    render(<AddDialog initialUrl="hello" onClose={() => {}} />);
    expect(screen.getByText(/starts with http/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Link"), { target: { value: "http://ok/x" } });
  });
});

describe("v0.2 screens", () => {
  it("refresh dialog accepts a matching link and explains a mismatch", async () => {
    useDownloads.setState({ items: { "1": view({ state: "linkExpired" }) } });
    const onClose = vi.fn();
    render(<RefreshDialog id="1" onClose={onClose} />);
    fireEvent.change(screen.getByLabelText("New link"), { target: { value: "http://h/new" } });
    vi.mocked(api.refreshLink).mockResolvedValueOnce({ result: "mismatch", reason: "This link points to a different file (2.0 MB instead of 1.0 MB)." });
    fireEvent.click(screen.getByText("Check and continue"));
    await waitFor(() => expect(screen.getByText(/different file/)).toBeTruthy());
    expect(onClose).not.toHaveBeenCalled();
    vi.mocked(api.refreshLink).mockResolvedValueOnce({ result: "accepted" });
    fireEvent.click(screen.getByText("Restart with this link"));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(api.refreshLink).toHaveBeenLastCalledWith("1", "http://h/new", true);
  });

  it("sidebar counts and filters", () => {
    useDownloads.setState({
      filter: "all",
      items: {
        a: view({ id: "a", state: "downloading" }),
        b: view({ id: "b", state: "queued", category: "video" }),
        c: view({ id: "c", state: "waiting" }),
        d: view({ id: "d", state: "linkExpired" }),
      },
    });
    render(<Sidebar />);
    const count = (f: string) => document.querySelector(`[data-filter="${f}"] em`)?.textContent;
    expect(count("all")).toBe("4");
    expect(count("queued")).toBe("2"); // queued + waiting
    expect(count("attention")).toBe("1");
    expect(count("cat:video")).toBe("1");
    fireEvent.click(screen.getByText("Queued"));
    expect(useDownloads.getState().visible().sort()).toEqual(["b", "c"]);
  });

  it("segment map draws one block per segment", () => {
    const { container } = render(<SegmentMap size={100} segs={[{ start: 0, end: 49, done: 50, active: false }, { start: 50, end: 99, done: 10, active: true }]} />);
    expect(container.querySelectorAll(".seg").length).toBe(2);
    expect(container.querySelector(".seg.active")).toBeTruthy();
  });
});

describe("v0.3 screens", () => {
  it("builds request headers and classifies links", () => {
    expect(headersOf({ cookies: " a=1; b=2 ", referrer: "http://x/", userAgent: "UA" })).toEqual([["Cookie", "a=1; b=2"], ["Referer", "http://x/"], ["User-Agent", "UA"]]);
    expect(headersOf({ cookies: "", userAgent: "" })).toEqual([]);
    expect(kindOf("http://h/a/Movie.MP4?x=1")).toBe("video");
    expect(kindOf("http://h/files.tar.gz")).toBe("archive");
    expect(kindOf("http://h/page")).toBe("other");
  });

  it("select-links filters, selects all matching and adds with the browser's headers", async () => {
    useDownloads.setState({ settings: SETTINGS, items: {} });
    vi.mocked(api.addDownload).mockResolvedValue("id");
    const links = [
      { url: "http://h/a.zip", text: "Archive A" },
      { url: "http://h/b.zip", text: "" },
      { url: "http://h/c.mp4", text: "Clip" },
      { url: "http://h/a.zip", text: "duplicate" },
    ];
    render(<SelectLinksDialog batch={{ links, cookies: "s=1", referrer: "http://h/", userAgent: "UA", browser: "chrome" }} onClose={() => {}} />);
    expect(screen.getAllByRole("listitem").length).toBe(3); // duplicates are merged
    fireEvent.click(screen.getByText(/^Archives/));
    expect(screen.getAllByRole("listitem").length).toBe(2);
    fireEvent.click(screen.getByLabelText(/Select all matching/));
    fireEvent.click(screen.getByText("Download 2 files"));
    await waitFor(() => expect(api.addDownload).toHaveBeenCalledTimes(2));
    expect(vi.mocked(api.addDownload).mock.calls[0][0]).toMatchObject({ url: "http://h/a.zip", start: true, source: "chrome", headers: [["Cookie", "s=1"], ["Referer", "http://h/"], ["User-Agent", "UA"]] });
  });
});
