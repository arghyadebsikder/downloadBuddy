import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("../api", () => ({
  api: { probeUrl: vi.fn(), addDownload: vi.fn(), pickFolder: vi.fn(), list: vi.fn(), getSettings: vi.fn(), setSettings: vi.fn(), refreshLink: vi.fn(), getDetails: vi.fn().mockResolvedValue(null), mediaResolve: vi.fn(), mediaAdd: vi.fn(), mediaAddPlaylist: vi.fn(), streamAdd: vi.fn(), stopRecording: vi.fn(), toolsStatus: vi.fn().mockResolvedValue([]), toolsInstall: vi.fn(), stopSeeding: vi.fn().mockResolvedValue(undefined), torrentInfo: vi.fn(), torrentAdd: vi.fn(), takeOpened: vi.fn().mockResolvedValue(null), cancelFinish: vi.fn(), pickTorrentFile: vi.fn(), linkClass: vi.fn().mockResolvedValue("other"), mediaPreview: vi.fn().mockResolvedValue(null), mediaWarm: vi.fn().mockResolvedValue(undefined), freeSpace: vi.fn().mockResolvedValue(null) },
  errText: (e: unknown) => (e as { message: string }).message,
  listenAll: vi.fn(),
  onToolProgress: vi.fn().mockResolvedValue(() => {}),
}));

import App from "../App";
import { api, listenAll } from "../api";
import { AddDialog } from "../components/AddDialog";
import { DetailsPanel, SegmentMap } from "../components/DetailsPanel";
import { MediaDialog } from "../components/MediaDialog";
import { TorrentDialog } from "../components/TorrentDialog";
import { ScheduleTab } from "../components/ScheduleTab";
import { FinishCountdown } from "../components/FinishCountdown";
import { DownloadRow } from "../components/DownloadRow";
import { DownloadList } from "../components/DownloadList";
import { SettingsDialog } from "../components/SettingsDialog";
import { RefreshDialog } from "../components/RefreshDialog";
import { SelectLinksDialog } from "../components/SelectLinksDialog";
import { headersOf, kindOf } from "../browsers";
import { Sidebar } from "../components/Sidebar";
import { formatEta, formatSize, formatWhen, isYouTube } from "../format";
import { pickPreset, qualityList } from "../media";
import { matches, useDownloads } from "../store";
import type { DownloadView, Quality, State } from "../types";

const view = (o: Partial<DownloadView> = {}): DownloadView => ({
  id: "1", url: "http://h/file.zip", fileName: "file.zip", dir: "C:/d", category: "compressed", size: 1000, downloaded: 640, speed: 100, etaSecs: 4,
  state: "downloading", error: null, waitReason: null, attempt: 0, retryAt: null, verifyProgress: null, connectionsActive: 8, resumable: true,
  speedLimit: null, queuePos: 1, createdAt: 1, completedAt: null, source: null, kind: "http", stage: null, thumbnail: null, live: false, ...o,
});
const SETTINGS = { settingsVersion: 3, downloadDir: "C:/d", maxConnections: 8, maxActive: 3, minSegment: 1, userAgent: "", theme: "system" as const, closeToTray: true, autoResume: true, keepAwake: true, verifyFiles: true, retryAttempts: 10, connectTimeoutS: 30, readTimeoutS: 60, speedLimit: null, categoryFolders: false, askBeforeDownload: true, showFinishedWindow: true, finishedSound: false, clipboardWatch: false, proxyMode: "system" as const, proxyUrl: "", captureExtensions: ["zip"], captureMinSize: 1048576, captureExcludedSites: [], capturePrivate: false, mediaQuality: "best" as const, mediaContainer: "mp4" as const, mediaSubs: false, mediaCookies: true, ytdlpAutoUpdate: true, torrentRatio: 1, torrentDht: true, torrentSeedMinutes: 60, schedules: [], startWithSystem: false, checkUpdates: false };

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
    expect(formatEta(null)).toBe("");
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
    ["queued", { downloaded: 0 }, "Waiting, 1000 B"],
    ["probing", {}, "Connecting…"],
    ["downloading", {}, "64%"],
    ["downloading", { size: null }, "640 B"],
    ["paused", {}, "Paused"],
    ["completed", { completedAt: 1 }, "1000 B"],
    ["failed", { error: { code: "E_HTTP_404", message: "File not found on the server." } }, "Failed"],
    ["verifying", { verifyProgress: 0.4 }, "Verifying 40%"],
    ["waiting", { waitReason: "network", error: { code: "E_NET_OFFLINE", message: "Waiting for the internet connection." } }, "Waiting for network"],
    ["waiting", { waitReason: "retry", retryAt: Date.now() / 1000 + 12, attempt: 2 }, "Retrying in"],
    ["waiting", { waitReason: "diskSpace" }, "Not enough disk space"],
    ["waiting", { waitReason: "constraint" }, "Waiting for Wi-Fi/power"],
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
  it("fills the row up to its percentage and says it in words", () => {
    const { container } = render(<DownloadRow item={view({ state: "downloading", downloaded: 640, size: 1000 })} selected={false} onSelect={noop} onOpen={noop} onMenu={noop} onRetry={noop} />);
    const bar = container.querySelector("[role=progressbar]") as HTMLElement;
    expect(bar.getAttribute("aria-valuenow")).toBe("64");
    expect(bar.style.width).toBe("64%");
    expect(container.textContent).toContain("64% of 1000 B, 4 s left");
  });
});

describe("add dialog", () => {
  it("shows probe result and enables download", async () => {
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 5 * 1024 * 1024, ranges: true, suggestedName: "a 1.iso", baseName: "a.iso", mime: null });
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
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 10, ranges: false, suggestedName: "a.bin", baseName: "a.bin", mime: null });
    render(<AddDialog initialUrl="http://h/a.bin" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByText(/Not resumable, 1 connection/)).toBeTruthy());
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
    fireEvent.click(screen.getByText("Waiting"));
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

const MEDIA = { kind: "media" as const, id: "x", title: "Clip", uploader: "Me", duration: 93, thumbnail: null, live: false, formats: [{ id: "137", ext: "mp4", height: 1080, fps: null, vcodec: "avc1", acodec: null, tbr: null, size: 5e6, note: "" }], heights: [1080, 720], hasAudio: true, qualities: [{ preset: "best" as const, height: 1080, size: null }, { preset: "p720" as const, height: 720, size: null }, { preset: "audioM4a" as const, height: null, size: null }, { preset: "audioMp3" as const, height: null, size: null }], subtitles: ["en"], url: "http://site/watch?v=1", drm: false, playlistUrl: null };

describe("v0.4 screens", () => {
  const init = { url: "http://site/watch?v=1", headers: [["Cookie", "a=1"]] as [string, string][], source: "chrome" };
  it("media dialog offers the qualities the video has and starts the download", async () => {
    useDownloads.setState({ settings: SETTINGS, items: {} });
    vi.mocked(api.mediaResolve).mockResolvedValue(MEDIA);
    vi.mocked(api.mediaAdd).mockResolvedValue("id");
    const onClose = vi.fn();
    render(<MediaDialog init={init} onClose={onClose} onDirect={() => {}} />);
    await waitFor(() => expect(screen.getByText("Clip")).toBeTruthy());
    expect(screen.getByText("Best, 1080p")).toBeTruthy();
    expect(screen.getByText("720p")).toBeTruthy();
    expect(screen.queryByText("1080p")).toBeNull(); // best is already 1080p
    expect(screen.getByText("Sound only, MP3")).toBeTruthy();
    fireEvent.click(screen.getByLabelText("720p"));
    fireEvent.click(screen.getByLabelText(/Include subtitles/));
    fireEvent.click(screen.getByRole("button", { name: "Download 720p" }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    const [url, spec, o] = vi.mocked(api.mediaAdd).mock.calls[0];
    expect(url).toBe("http://site/watch?v=1");
    expect(spec).toMatchObject({ preset: "p720", subs: true, container: "mp4", title: "Clip" });
    expect(o).toMatchObject({ source: "chrome", headers: [["Cookie", "a=1"]] });
  });

  it("drops the browser's cookies when that setting is off", async () => {
    useDownloads.setState({ settings: { ...SETTINGS, mediaCookies: false }, items: {} });
    vi.mocked(api.mediaResolve).mockResolvedValue(MEDIA);
    render(<MediaDialog init={init} onClose={() => {}} onDirect={() => {}} />);
    await waitFor(() => expect(screen.getByText("Clip")).toBeTruthy());
    expect(vi.mocked(api.mediaResolve).mock.calls.at(-1)![1]).toEqual([]);
  });

  it("shows a lock for protected videos and no download button", async () => {
    vi.mocked(api.mediaResolve).mockResolvedValue({ kind: "protected" });
    render(<MediaDialog init={init} onClose={() => {}} onDirect={() => {}} />);
    await waitFor(() => expect(screen.getByTestId("protected")).toBeTruthy());
    expect(screen.queryByRole("button", { name: /^Download/ })).toBeNull();
  });

  it("asks for the one-time setup when yt-dlp is missing", async () => {
    vi.mocked(api.mediaResolve).mockResolvedValue({ kind: "toolsMissing", tool: "yt-dlp" });
    vi.mocked(api.toolsStatus).mockResolvedValue([{ tool: "yt-dlp", installed: false, managed: false, version: null, path: null, downloadable: true }]);
    render(<MediaDialog init={init} onClose={() => {}} onDirect={() => {}} />);
    await waitFor(() => expect(screen.getByText("One-time setup")).toBeTruthy());
    await waitFor(() => expect(screen.getByText("Install")).toBeTruthy());
  });

  it("hands a plain file back to the add dialog", async () => {
    vi.mocked(api.mediaResolve).mockResolvedValue({ kind: "direct" });
    const onDirect = vi.fn();
    render(<MediaDialog init={init} onClose={() => {}} onDirect={onDirect} />);
    await waitFor(() => expect(onDirect).toHaveBeenCalledWith("http://site/watch?v=1"));
  });

  it("lists a stream's qualities and records a live one", async () => {
    useDownloads.setState({ settings: SETTINGS, items: {} });
    vi.mocked(api.mediaResolve).mockResolvedValue({ kind: "stream", format: "hls", heights: [720, 360], hasAudioOnly: false, live: true, duration: null });
    vi.mocked(api.streamAdd).mockResolvedValue("id");
    const onClose = vi.fn();
    render(<MediaDialog init={{ url: "http://cdn/live.m3u8" }} onClose={onClose} onDirect={() => {}} />);
    await waitFor(() => expect(screen.getByText("Record live")).toBeTruthy());
    fireEvent.click(screen.getByLabelText("360p"));
    fireEvent.click(screen.getByText("Record live"));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(vi.mocked(api.streamAdd).mock.calls[0][1]).toMatchObject({ height: 360, audioOnly: false });
  });

  it("downloads the ticked playlist entries", async () => {
    useDownloads.setState({ settings: SETTINGS, items: {} });
    vi.mocked(api.mediaResolve).mockResolvedValue({ kind: "playlist", title: "Mix", url: "http://s/list", entries: [{ id: "a", url: "http://s/a", title: "One", duration: 10 }, { id: "b", url: "http://s/b", title: "Two", duration: null }] });
    vi.mocked(api.mediaAddPlaylist).mockResolvedValue(["1", "2"]);
    render(<MediaDialog init={{ url: "http://s/list" }} onClose={() => {}} onDirect={() => {}} />);
    await waitFor(() => expect(screen.getByText("Download 2 videos")).toBeTruthy());
    fireEvent.click(screen.getByLabelText(/^One/));
    fireEvent.click(screen.getByText("Download 1 video"));
    await waitFor(() => expect(api.mediaAddPlaylist).toHaveBeenCalled());
    expect(vi.mocked(api.mediaAddPlaylist).mock.calls[0][0]).toEqual([["http://s/b", "Two"]]);
  });

  it("rows show the merge stage and a stop button for live recordings", () => {
    const noop = () => {};
    const a = render(<DownloadRow item={view({ kind: "media", stage: "Merging video and audio..." })} selected={false} onSelect={noop} onOpen={noop} onMenu={noop} onRetry={noop} />);
    expect(a.container.textContent).toContain("Merging video and audio");
    a.unmount();
    const b = render(<DownloadRow item={view({ kind: "stream", live: true, size: null })} selected={false} onSelect={noop} onOpen={noop} onMenu={noop} onRetry={noop} />);
    expect(b.container.textContent).toContain("Recording");
    fireEvent.click(screen.getByText("Stop recording"));
    expect(api.stopRecording).toHaveBeenCalledWith("1");
  });

  it("store keeps the growing size estimate and stage from progress events", () => {
    const s = useDownloads.getState();
    act(() => {
      s.onAdded(view({ id: "m", kind: "media", size: null, state: "downloading", downloaded: 0 }));
      s.onProgress([{ id: "m", downloaded: 100, size: 900, stage: "Merging", speed: 5, etaSecs: 3, connectionsActive: 0 }]);
    });
    expect(useDownloads.getState().items["m"]).toMatchObject({ size: 900, stage: "Merging", downloaded: 100 });
  });
});

describe("v0.5 screens", () => {
  const info = { name: "stuff", infoHash: "ab", total: 30, torrentPath: "t", files: [{ index: 0, path: "one.bin", size: 10 }, { index: 1, path: "two.bin", size: 20 }] };

  it("torrent picker downloads only the ticked files", async () => {
    useDownloads.setState({ settings: SETTINGS, items: {} });
    vi.mocked(api.torrentInfo).mockResolvedValue(info);
    vi.mocked(api.torrentAdd).mockResolvedValue("id");
    const onClose = vi.fn();
    render(<TorrentDialog source="magnet:?xt=urn:btih:ab" onClose={onClose} />);
    await waitFor(() => expect(screen.getByText("stuff")).toBeTruthy());
    fireEvent.click(screen.getByLabelText("two.bin"));
    fireEvent.click(screen.getByText("Start torrent"));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(vi.mocked(api.torrentAdd).mock.calls[0][1]).toEqual([0]);
  });

  it("torrent picker explains a failure", async () => {
    vi.mocked(api.torrentInfo).mockRejectedValue({ code: "E_TORRENT", message: "No peers answered." });
    render(<TorrentDialog source="magnet:?x" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByText("No peers answered.")).toBeTruthy());
  });

  const seeding = { uploaded: 420, ratio: 0.42, upSpeed: 2048, peers: 3 };
  const seeded = (o: Partial<DownloadView> = {}) => view({ state: "completed", completedAt: 1, kind: "torrent", speed: 0, downloaded: 1000, seeding, ...o });

  it("a seeding torrent counts as done, shows its upload and can be stopped", () => {
    useDownloads.setState({ settings: SETTINGS, items: {} });
    const onOpen = vi.fn();
    const onSelect = vi.fn();
    const { container } = render(<DownloadRow item={seeded()} selected={false} onSelect={onSelect} onOpen={onOpen} onMenu={() => {}} onRetry={() => {}} />);
    for (const text of ["Seeding 0.42 / 1.0", "3 peers", "2.0 KB/s up"]) expect(container.textContent).toContain(text);
    fireEvent.click(screen.getByText("Stop seeding"));
    expect(api.stopSeeding).toHaveBeenCalledWith(["1"]);
    expect(onSelect).not.toHaveBeenCalled();
    fireEvent.doubleClick(screen.getByRole("row"));
    expect(onOpen).toHaveBeenCalled();
    expect(matches(seeded(), "completed")).toBe(true);
    expect(matches(seeded(), "downloading")).toBe(false);
  });

  it("seeding numbers follow progress events and end with the state event", () => {
    const s = useDownloads.getState();
    act(() => {
      useDownloads.setState({ items: { "1": seeded() } });
      s.onProgress([{ id: "1", downloaded: 1000, speed: 0, etaSecs: null, connectionsActive: 0, seeding: { ...seeding, ratio: 0.9 } }]);
    });
    expect(useDownloads.getState().items["1"].seeding?.ratio).toBe(0.9);
    act(() => s.onState(view({ state: "completed", kind: "torrent" })));
    expect(useDownloads.getState().items["1"].seeding).toBeUndefined();
  });

  it("the context menu stops the selected seeders only", async () => {
    // jsdom has no layout: give the virtual list a height so it draws rows.
    const size = vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(600);
    vi.mocked(api.stopSeeding).mockClear();
    useDownloads.setState({ settings: SETTINGS, filter: "all", selection: new Set(["a", "b"]), items: { a: seeded({ id: "a", fileName: "seeded" }), b: view({ id: "b", state: "paused" }) } });
    render(<DownloadList onAskRemove={() => {}} onRefresh={() => {}} onDetails={() => {}} />);
    fireEvent.contextMenu(await screen.findByText("seeded"));
    fireEvent.click(screen.getAllByRole("button", { name: "Stop seeding" }).at(-1)!);
    expect(api.stopSeeding).toHaveBeenCalledWith(["a"]);
    size.mockRestore();
  });

  it("details show peers, ratio and uploaded while seeding", async () => {
    useDownloads.setState({ items: { "1": seeded() } });
    const { container } = render(<DetailsPanel id="1" onClose={() => {}} />);
    for (const text of ["Peers", "Ratio", "0.42", "Uploaded", "420 B"]) expect(container.textContent).toContain(text);
  });

  it("settings saves the seeding time limit", async () => {
    useDownloads.setState({ settings: SETTINGS, items: {} });
    vi.mocked(api.setSettings).mockImplementation(async (s) => s);
    render(<SettingsDialog onClose={() => {}} />);
    fireEvent.change(screen.getByLabelText(/stop seeding after \(minutes/), { target: { value: "90" } });
    fireEvent.click(screen.getByText("Save"));
    await waitFor(() => expect(vi.mocked(api.setSettings).mock.calls[0][0].torrentSeedMinutes).toBe(90));
  });

  it("scheduler adds a rule and toggles its days", () => {
    const set = vi.fn();
    const a = render(<ScheduleTab s={SETTINGS} set={set} />);
    fireEvent.click(screen.getByText("Add a time rule"));
    expect(set.mock.calls[0][1]).toHaveLength(1);
    a.unmount();
    render(<ScheduleTab s={{ ...SETTINGS, schedules: set.mock.calls[0][1] }} set={set} />);
    fireEvent.click(screen.getByText("Sun"));
    expect(set.mock.calls[1][1][0].days).toEqual([0, 1, 2, 3, 4, 5]);
  });

  it("finish countdown can be cancelled", () => {
    const onCancel = vi.fn();
    render(<FinishCountdown action="shutdown" seconds={60} onCancel={onCancel} onDone={() => {}} />);
    expect(screen.getByText(/shuts down in 60 s/)).toBeTruthy();
    fireEvent.click(screen.getByText("Cancel"));
    expect(onCancel).toHaveBeenCalled();
  });
});

describe("torrents found by type or name", () => {
  const torrent = { name: "stuff", infoHash: "ab", total: 10, torrentPath: "t", files: [{ index: 0, path: "one.bin", size: 10 }] };

  it("hands a link the server calls a torrent to the file picker", async () => {
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 10, ranges: false, suggestedName: "x.torrent", baseName: "x.torrent", mime: null });
    useDownloads.setState({ settings: SETTINGS, items: {} });
    const onTorrent = vi.fn();
    render(<AddDialog initialUrl="http://t/download.php?id=1" onClose={() => {}} onTorrent={onTorrent} />);
    await waitFor(() => expect(onTorrent).toHaveBeenCalledWith("http://t/download.php?id=1"));
  });

  it("queues captured requests instead of replacing the open one", async () => {
    let handlers!: Parameters<typeof listenAll>[0];
    vi.mocked(listenAll).mockImplementation(async (h) => { handlers = h; });
    vi.mocked(api.torrentInfo).mockImplementation(async (source) => ({ ...torrent, name: source }));
    useDownloads.setState({ settings: SETTINGS, items: {}, init: async () => {} });
    render(<App />);
    const req = { userAgent: "UA", incognito: false, browser: "chrome" };
    act(() => {
      handlers.openAdd({ ...req, url: "http://t/dl?id=1", mime: "application/x-bittorrent" });
      handlers.openAdd({ ...req, url: "http://t/dl?id=2", fileName: "b.torrent" });
    });
    await waitFor(() => expect(screen.getByText("http://t/dl?id=1")).toBeTruthy());
    expect(screen.queryByText("http://t/dl?id=2")).toBeNull();
    fireEvent.click(screen.getByText("Cancel"));
    await waitFor(() => expect(screen.getByText("http://t/dl?id=2")).toBeTruthy());
    fireEvent.click(screen.getByText("Cancel"));
    expect(screen.queryByText("Download torrent")).toBeNull();
  });
});

/** A YouTube answer: every resolution the video has with its size, then the audio choices. */
const GB = 1024 ** 3, MB = 1024 ** 2;
const YT_QUALITIES: Quality[] = [
  { preset: "best", height: 2160, size: 1.4 * GB },
  { preset: "p1440", height: 1440, size: 521 * MB },
  { preset: "p1080", height: 1080, size: 280 * MB },
  { preset: "p720", height: 720, size: 160 * MB },
  { preset: "p480", height: 480, size: 40 * MB },
  { preset: "p360", height: 360, size: 29 * MB },
  { preset: "p240", height: 240, size: 19 * MB },
  { preset: "p144", height: 144, size: 14 * MB },
  { preset: "audioM4a", height: null, size: 9.8 * MB },
  { preset: "audioMp3", height: null, size: 18 * MB },
];
const YT = { ...MEDIA, title: "Big Buck Bunny", url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ", heights: [2160, 1440, 1080, 720, 480, 360, 240, 144], qualities: YT_QUALITIES };

describe("YouTube", () => {
  const init = { url: YT.url };
  const open = async () => {
    vi.mocked(api.mediaAdd).mockClear();
    useDownloads.setState({ settings: SETTINGS, items: {} });
    vi.mocked(api.mediaResolve).mockResolvedValue(YT);
    vi.mocked(api.mediaAdd).mockResolvedValue("id");
    render(<MediaDialog init={init} onClose={() => {}} onDirect={() => {}} />);
    await waitFor(() => expect(screen.getByText("Big Buck Bunny")).toBeTruthy());
  };
  /** The tick box in the Quality list (the "More formats" list has its own). */
  const quality = (label: RegExp) => within(screen.getByRole("radiogroup", { name: "Quality" })).getByLabelText(label);
  const started = async () => {
    fireEvent.click(screen.getByRole("button", { name: /^Download/ }));
    await waitFor(() => expect(api.mediaAdd).toHaveBeenCalled());
    return vi.mocked(api.mediaAdd).mock.calls.at(-1)![1];
  };

  it("recognises the ways a YouTube link is written", () => {
    for (const u of [
      "https://www.youtube.com/watch?v=aqz-KE-bpKQ", "https://youtube.com/watch?v=aqz-KE-bpKQ&t=30s", "https://m.youtube.com/watch?v=aqz-KE-bpKQ",
      "https://music.youtube.com/watch?v=aqz-KE-bpKQ", "https://youtu.be/aqz-KE-bpKQ?si=x", "https://www.youtube.com/shorts/abc123",
      "https://www.youtube.com/live/abc123", "https://www.youtube.com/embed/abc123", "https://www.youtube-nocookie.com/embed/abc123",
      "https://www.youtube.com/playlist?list=PL1", "https://www.youtube.com/@blender", "  https://youtu.be/aqz-KE-bpKQ  ",
    ]) expect(isYouTube(u), u).toBe(true);
    for (const u of ["https://www.youtube.com/", "https://youtu.be/", "https://notyoutube.com/watch?v=1", "https://youtube.com.evil.example/watch?v=1", "https://example.com/youtube.com/watch?v=1", "ftp://youtube.com/watch?v=1", "youtube.com/watch?v=1", "not a link"])
      expect(isYouTube(u), u).toBe(false);
  });

  it("lists every resolution with its size, and the audio choices apart", async () => {
    await open();
    expect(screen.getByText("Best, 2160p")).toBeTruthy();
    for (const l of ["1440p", "1080p", "720p", "480p", "360p", "240p", "144p"]) expect(screen.getByText(l), l).toBeTruthy();
    expect(screen.getByText("1.4 GB")).toBeTruthy();
    expect(screen.getByText("160.0 MB")).toBeTruthy();
    expect(screen.getByText("Sound only, M4A")).toBeTruthy();
    expect(screen.getByText("Sound only, MP3")).toBeTruthy();
    expect(screen.getByText("9.8 MB")).toBeTruthy();
  });

  it("downloads the best quality when nothing is ticked", async () => {
    await open();
    expect(await started()).toMatchObject({ preset: "best", container: "mp4", title: "Big Buck Bunny" });
  });

  it.each([
    [/^1440p/, "p1440"], [/^1080p/, "p1080"], [/^720p/, "p720"], [/^480p/, "p480"], [/^360p/, "p360"], [/^240p/, "p240"], [/^144p/, "p144"],
  ])("downloads the resolution that was ticked: %s", async (label, preset) => {
    await open();
    fireEvent.click(quality(label));
    expect(await started()).toMatchObject({ preset, container: "mp4", title: "Big Buck Bunny" });
  });

  it.each([[/Sound only, M4A/, "audioM4a"], [/Sound only, MP3/, "audioMp3"]])("downloads just the audio: %s", async (label, preset) => {
    await open();
    fireEvent.click(quality(label));
    expect(await started()).toMatchObject({ preset });
  });

  it("ticks the choice nearest the quality set in Settings", async () => {
    useDownloads.setState({ settings: { ...SETTINGS, mediaQuality: "p720" as const }, items: {} });
    vi.mocked(api.mediaResolve).mockResolvedValue(YT);
    render(<MediaDialog init={init} onClose={() => {}} onDirect={() => {}} />);
    await waitFor(() => expect(screen.getByText("Big Buck Bunny")).toBeTruthy());
    expect((within(screen.getByRole("radiogroup", { name: "Quality" })).getByLabelText(/^720p/) as HTMLInputElement).checked).toBe(true);
  });

  it("picks the nearest offered quality when the preferred one is missing", () => {
    // A 1080p video and a preference for 480p: the smallest it has, not the biggest.
    const l: Quality[] = [{ preset: "best", height: 1080, size: null }, { preset: "p720", height: 720, size: null }, { preset: "audioMp3", height: null, size: null }];
    expect(pickPreset("p480", l)).toBe("p720");
    expect(pickPreset("p1080", l)).toBe("best"); // 1080p is the best this video has
    expect(pickPreset("p2160", l)).toBe("best");
    expect(pickPreset("audioM4a", l)).toBe("best"); // no M4A: not an audio-only surprise
    expect(pickPreset("p720", l)).toBe("p720");
    // A 360p video and a preference for 144p.
    expect(pickPreset("p144", [{ preset: "best", height: 360, size: null }, { preset: "p240", height: 240, size: null }])).toBe("p240");
  });

  it("falls back to a basic list when the site gave no formats", () => {
    const l = qualityList({ heights: [1080, 720], hasAudio: true });
    expect(l.map((q) => q.preset)).toEqual(["best", "p720", "p480", "audioM4a", "audioMp3"]); // what the dialog offered before the engine sent a list
    expect(qualityList({ heights: [], hasAudio: false }).map((q) => q.preset)).toEqual(["best"]);
  });

  it("a pasted YouTube link opens the video dialog without asking the server first", async () => {
    useDownloads.setState({ settings: SETTINGS, items: {} });
    vi.mocked(api.probeUrl).mockClear();
    vi.mocked(api.linkClass).mockResolvedValueOnce("video");
    const onVideo = vi.fn();
    render(<AddDialog initialUrl="https://youtu.be/aqz-KE-bpKQ" init={{ headers: [["Cookie", "a=1"]], source: "chrome" } as never} onClose={() => {}} onVideo={onVideo} />);
    await waitFor(() => expect(onVideo).toHaveBeenCalledWith({ url: "https://youtu.be/aqz-KE-bpKQ", headers: [["Cookie", "a=1"]], source: "chrome" }));
    expect(api.probeUrl).not.toHaveBeenCalled();
  });

  it("other links still go through the Add dialog", async () => {
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 5, ranges: true, suggestedName: "a.iso", baseName: "a.iso", mime: null });
    useDownloads.setState({ settings: SETTINGS, items: {} });
    const onVideo = vi.fn();
    render(<AddDialog initialUrl="http://h/a.iso" onClose={() => {}} onVideo={onVideo} />);
    await waitFor(() => expect(screen.getByText(/Resumable/)).toBeTruthy());
    expect(onVideo).not.toHaveBeenCalled();
  });
});
