import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../api", () => ({
  api: {
    probeUrl: vi.fn(), addDownload: vi.fn().mockResolvedValue("id"), pickFolder: vi.fn(), setSettings: vi.fn(), getSettings: vi.fn(),
    remove: vi.fn().mockResolvedValue(undefined), finishedItems: vi.fn(), closeFinished: vi.fn().mockResolvedValue(undefined),
    openFile: vi.fn().mockResolvedValue(undefined), showInFolder: vi.fn().mockResolvedValue(undefined), resume: vi.fn().mockResolvedValue(undefined),
    setSpeedLimit: vi.fn().mockResolvedValue({}), toolsStatus: vi.fn().mockResolvedValue([]), checkBrowsers: vi.fn().mockResolvedValue([]),
  },
  errText: (e: unknown) => (e as { message: string }).message,
  listenAll: vi.fn(),
  onToolProgress: vi.fn().mockResolvedValue(() => {}),
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

import { api } from "../api";
import { AddDialog } from "../components/AddDialog";
import { FinishedView } from "../components/FinishedView";
import { SettingsDialog } from "../components/SettingsDialog";
import { DownloadList } from "../components/DownloadList";
import { matchesQuery, useDownloads } from "../store";
import type { DownloadView, Settings } from "../types";

const view = (o: Partial<DownloadView> = {}): DownloadView => ({
  id: "1", url: "http://h/file.zip", fileName: "file.zip", dir: "C:/d", category: "compressed", size: 1000, downloaded: 1000, speed: 0, etaSecs: null,
  state: "completed", error: null, waitReason: null, attempt: 0, retryAt: null, verifyProgress: null, connectionsActive: 0, resumable: true,
  speedLimit: null, queuePos: 1, createdAt: 1, completedAt: 2, source: null, kind: "http", stage: null, thumbnail: null, live: false, ...o,
});
const SETTINGS: Settings = { settingsVersion: 3, downloadDir: "C:/d", maxConnections: 8, maxActive: 3, minSegment: 1, userAgent: "", theme: "system", closeToTray: true, autoResume: true, keepAwake: true, verifyFiles: true, retryAttempts: 10, connectTimeoutS: 30, readTimeoutS: 60, speedLimit: null, categoryFolders: false, askBeforeDownload: true, showFinishedWindow: true, finishedSound: false, clipboardWatch: false, proxyMode: "system", proxyUrl: "", captureExtensions: ["zip"], captureMinSize: 1048576, captureExcludedSites: [], capturePrivate: false, mediaQuality: "best", mediaContainer: "mp4", mediaSubs: false, mediaCookies: true, ytdlpAutoUpdate: true, torrentRatio: 1, torrentDht: true, torrentSeedMinutes: 60, schedules: [], startWithSystem: false, checkUpdates: false };

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
beforeEach(() => { vi.clearAllMocks(); useDownloads.setState({ settings: SETTINGS, items: {}, query: "", selection: new Set() }); });
afterEach(cleanup);

describe("add dialog: taken names, batches, sign-in", () => {
  it("offers to replace a file that already has the name, and sends the choice", async () => {
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 5, ranges: true, suggestedName: "a 1.iso", baseName: "a.iso", mime: null } as never);
    render(<AddDialog initialUrl="http://h/a.iso" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByText("Replace the old file")).toBeTruthy());
    expect((screen.getByLabelText("Save as") as HTMLInputElement).value).toBe("a 1.iso");
    fireEvent.click(screen.getByText("Replace the old file"));
    expect((screen.getByLabelText("Save as") as HTMLInputElement).value).toBe("a.iso");
    fireEvent.click(screen.getByText("Download"));
    await waitFor(() => expect(api.addDownload).toHaveBeenCalled());
    expect(vi.mocked(api.addDownload).mock.calls[0][0]).toMatchObject({ fileName: "a.iso", replaceExisting: true });
  });

  it("keeps both by default", async () => {
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 5, ranges: true, suggestedName: "a 1.iso", baseName: "a.iso", mime: null } as never);
    render(<AddDialog initialUrl="http://h/a.iso" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByText("Keep both")).toBeTruthy());
    fireEvent.click(screen.getByText("Download"));
    await waitFor(() => expect(api.addDownload).toHaveBeenCalled());
    const req = vi.mocked(api.addDownload).mock.calls[0][0];
    expect(req.fileName).toBe("a 1.iso");
    expect(req.replaceExisting).toBeUndefined();
  });

  it("adds several pasted links to the queue without asking the server about each", async () => {
    const onClose = vi.fn();
    render(<AddDialog initialUrl={"http://h/a.zip\nhttp://h/b.zip\n http://h/c.zip"} onClose={onClose} />);
    expect(screen.getByText(/3 links found/)).toBeTruthy();
    expect(screen.queryByLabelText("Save as")).toBeNull();
    fireEvent.click(screen.getByText("Add 3 to queue"));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(vi.mocked(api.addDownload).mock.calls.map((c) => c[0].url)).toEqual(["http://h/a.zip", "http://h/b.zip", "http://h/c.zip"]);
    expect(vi.mocked(api.addDownload).mock.calls.every((c) => c[0].start === true)).toBe(true);
    expect(api.probeUrl).not.toHaveBeenCalled();
  });

  it("opens the sign-in when the server wants a password, and sends it as a Basic login", async () => {
    vi.mocked(api.probeUrl).mockRejectedValueOnce({ code: "E_HTTP_401", message: "The server wants a username and password, or the link has expired." });
    render(<AddDialog initialUrl="http://h/secret.zip" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByLabelText("Username")).toBeTruthy());
    fireEvent.change(screen.getByLabelText("Username"), { target: { value: "ann" } });
    fireEvent.change(screen.getByLabelText("Password"), { target: { value: "pä:ss" } });
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 5, ranges: true, suggestedName: "secret.zip", baseName: "secret.zip", mime: null } as never);
    fireEvent.click(screen.getByText("Check"));
    await waitFor(() => expect(vi.mocked(api.probeUrl).mock.calls.length).toBe(2));
    const sent = vi.mocked(api.probeUrl).mock.calls[1][2]!;
    const basic = sent.find(([k]) => k === "Authorization")![1];
    expect(atob(basic.replace("Basic ", ""))).toBe(unescape(encodeURIComponent("ann:pä:ss")));
    fireEvent.click(screen.getByText("Download"));
    await waitFor(() => expect(api.addDownload).toHaveBeenCalled());
    expect(vi.mocked(api.addDownload).mock.calls[0][0].headers).toEqual([["Authorization", basic]]);
  });
});

describe("the finished window", () => {
  it("shows one finished download with Open, Open folder and Close", async () => {
    vi.mocked(api.getSettings).mockResolvedValue(SETTINGS);
    vi.mocked(api.finishedItems).mockResolvedValue([{ id: "7", fileName: "movie.mkv", size: 3 * 1048576, dir: "C:/d/Video", seconds: 30, ok: true, error: null }]);
    render(<FinishedView />);
    await waitFor(() => expect(screen.getByText("Download finished")).toBeTruthy());
    expect(screen.getByText("movie.mkv")).toBeTruthy();
    expect(screen.getByText(/MB in 30 s, .*\/s on average/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Open file" })).toBeTruthy();
    fireEvent.click(screen.getByText("Show in folder"));
    await waitFor(() => expect(api.showInFolder).toHaveBeenCalledWith("7"));
    expect(api.closeFinished).toHaveBeenCalled();
  });

  it("lists several together, with failures marked", async () => {
    vi.mocked(api.getSettings).mockResolvedValue(SETTINGS);
    vi.mocked(api.finishedItems).mockResolvedValue([
      { id: "1", fileName: "a.zip", size: 10, dir: "C:/d", seconds: 1, ok: true, error: null },
      { id: "2", fileName: "b.zip", size: null, dir: "C:/d", seconds: 1, ok: false, error: "File not found on the server." },
    ]);
    render(<FinishedView />);
    await waitFor(() => expect(screen.getByText("1 finished, 1 failed")).toBeTruthy());
    fireEvent.click(screen.getByText("Retry"));
    expect(api.resume).toHaveBeenCalledWith(["2"]);
  });

  it("plays a short beep only when the sound setting is on", async () => {
    const starts = vi.fn();
    class FakeAudio {
      currentTime = 0;
      destination = {};
      createOscillator() { return { frequency: { value: 0 }, connect: (n: unknown) => n, start: starts, stop: () => {}, onended: null as null | (() => void) }; }
      createGain() { return { gain: { value: 0 }, connect: (n: unknown) => n }; }
      close() { return Promise.resolve(); }
    }
    vi.stubGlobal("AudioContext", FakeAudio);
    const one = [{ id: "1", fileName: "a.zip", size: 10, dir: "C:/d", seconds: 1, ok: true, error: null }];
    vi.mocked(api.finishedItems).mockResolvedValue(one);
    vi.mocked(api.getSettings).mockResolvedValue(SETTINGS);
    const quiet = render(<FinishedView />);
    await waitFor(() => expect(screen.getByText("Download finished")).toBeTruthy());
    expect(starts).not.toHaveBeenCalled();
    quiet.unmount();
    vi.mocked(api.getSettings).mockResolvedValue({ ...SETTINGS, finishedSound: true });
    render(<FinishedView />);
    await waitFor(() => expect(starts).toHaveBeenCalledTimes(1));
    vi.unstubAllGlobals();
  });

  it("turns itself off from the window", async () => {
    vi.mocked(api.getSettings).mockResolvedValue(SETTINGS);
    vi.mocked(api.finishedItems).mockResolvedValue([{ id: "1", fileName: "a.zip", size: 10, dir: "C:/d", seconds: 1, ok: true, error: null }]);
    render(<FinishedView />);
    await waitFor(() => expect(screen.getByText("Download finished")).toBeTruthy());
    fireEvent.click(screen.getByLabelText(/Don't show this window again/));
    fireEvent.click(screen.getByText("Close"));
    await waitFor(() => expect(api.setSettings).toHaveBeenCalledWith({ ...SETTINGS, showFinishedWindow: false }));
  });
});

describe("settings", () => {
  it("has the windows on by default and saves what is switched off", async () => {
    vi.mocked(api.setSettings).mockResolvedValue({ ...SETTINGS, askBeforeDownload: false });
    render(<SettingsDialog onClose={() => {}} />);
    const ask = screen.getByLabelText(/Ask me before each download starts/) as HTMLInputElement;
    const fin = screen.getByLabelText(/Show a window when a download finishes/) as HTMLInputElement;
    expect(ask.checked).toBe(true);
    expect(fin.checked).toBe(true);
    fireEvent.click(ask);
    fireEvent.click(screen.getByText("Save"));
    await waitFor(() => expect(api.setSettings).toHaveBeenCalled());
    expect(vi.mocked(api.setSettings).mock.calls[0][0]).toMatchObject({ askBeforeDownload: false, showFinishedWindow: true });
  });

  it("takes a manual proxy address", async () => {
    vi.mocked(api.setSettings).mockResolvedValue(SETTINGS);
    render(<SettingsDialog onClose={() => {}} />);
    fireEvent.change(screen.getByLabelText("Proxy"), { target: { value: "manual" } });
    fireEvent.change(screen.getByLabelText("Proxy address"), { target: { value: "socks5://127.0.0.1:1080" } });
    fireEvent.click(screen.getByText("Save"));
    await waitFor(() => expect(api.setSettings).toHaveBeenCalled());
    expect(vi.mocked(api.setSettings).mock.calls[0][0]).toMatchObject({ proxyMode: "manual", proxyUrl: "socks5://127.0.0.1:1080" });
  });
});

describe("search and clear finished", () => {
  it("matches the name or the link, ignoring case", () => {
    expect(matchesQuery(view({ fileName: "Holiday.MP4", url: "http://x/y" }), "holi")).toBe(true);
    expect(matchesQuery(view({ fileName: "a.zip", url: "http://cdn.example/Pack" }), "pack")).toBe(true);
    expect(matchesQuery(view({ fileName: "a.zip" }), "nope")).toBe(false);
    expect(matchesQuery(view(), "  ")).toBe(true);
  });

  it("the list shows only what the search matches", () => {
    useDownloads.setState({ items: { a: view({ id: "a", fileName: "holiday.mp4" }), b: view({ id: "b", fileName: "report.pdf", url: "http://h/report.pdf" }) } });
    render(<DownloadList onAskRemove={() => {}} onRefresh={() => {}} onDetails={() => {}} />);
    act(() => useDownloads.getState().setQuery("report"));
    expect(useDownloads.getState().visible()).toEqual(["b"]);
  });

  it("clears finished downloads from the list but not running ones", async () => {
    // jsdom has no layout: give the virtual list a height so it draws its headings.
    const size = vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(600);
    useDownloads.setState({ filter: "all", items: { a: view({ id: "a" }), b: view({ id: "b", state: "downloading", downloaded: 5 }) } });
    render(<DownloadList onAskRemove={() => {}} onRefresh={() => {}} onDetails={() => {}} />);
    fireEvent.click(await screen.findByLabelText("Clear finished downloads from the list"));
    await waitFor(() => expect(api.remove).toHaveBeenCalledWith(["a"], false));
    size.mockRestore();
  });
});
