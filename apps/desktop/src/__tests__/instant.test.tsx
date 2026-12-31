import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../api", () => ({
  api: {
    linkClass: vi.fn(), mediaPreview: vi.fn(), mediaResolve: vi.fn(), mediaAdd: vi.fn(), mediaAddPlaylist: vi.fn(), streamAdd: vi.fn(), mediaWarm: vi.fn(), freeSpace: vi.fn(),
    probeUrl: vi.fn(), addDownload: vi.fn(), pickFolder: vi.fn(), torrentInfo: vi.fn(), toolsStatus: vi.fn(), toolsInstall: vi.fn(), takeOpened: vi.fn(), pause: vi.fn(), resume: vi.fn(), startNow: vi.fn(), showInFolder: vi.fn(), getDetails: vi.fn(),
  },
  errText: (e: unknown) => (e as { message: string }).message,
  listenAll: vi.fn(),
  onToolProgress: vi.fn(),
}));

import App from "../App";
import { api, onToolProgress } from "../api";
import { initFromRequest } from "../browsers";
import { AddDialog } from "../components/AddDialog";
import { DownloadList } from "../components/DownloadList";
import { MediaDialog } from "../components/MediaDialog";
import { Sidebar } from "../components/Sidebar";
import { ContextMenu, Dialog } from "../components/ui";
import { instantList } from "../media";
import { arrange, useDownloads } from "../store";
import type { DownloadView, Preview, Resolution, Settings } from "../types";

const SETTINGS: Settings = { settingsVersion: 3, downloadDir: "C:/Users/me/Downloads", maxConnections: 8, maxActive: 3, minSegment: 1, userAgent: "", theme: "system", closeToTray: true, autoResume: true, keepAwake: true, verifyFiles: true, retryAttempts: 10, connectTimeoutS: 30, readTimeoutS: 60, speedLimit: null, categoryFolders: true, askBeforeDownload: true, showFinishedWindow: true, finishedSound: false, clipboardWatch: false, proxyMode: "system", proxyUrl: "", captureExtensions: ["zip"], captureMinSize: 1048576, captureExcludedSites: [], capturePrivate: false, mediaQuality: "p1080", mediaContainer: "mp4", mediaSubs: false, mediaCookies: true, ytdlpAutoUpdate: true, torrentRatio: 1, torrentDht: true, torrentSeedMinutes: 60, schedules: [], startWithSystem: false, checkUpdates: false };

const LINK = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
const PREVIEW: Preview = { title: "Kayaking the Lofoten Islands in winter", uploader: "North Shore Films", thumbnail: "https://i.ytimg.com/vi/x/hq.jpg" };
const MB = 1024 ** 2;
const MEDIA: Resolution = {
  kind: "media", id: "x", title: "Kayaking in winter (full)", uploader: "North Shore Films", duration: 93, thumbnail: null, live: false, formats: [], heights: [2160, 1080, 720], hasAudio: true, subtitles: [], url: LINK, drm: false, playlistUrl: null,
  qualities: [{ preset: "best", height: 2160, size: 2900 * MB }, { preset: "p1080", height: 1080, size: 1400 * MB }, { preset: "p720", height: 720, size: 610 * MB }, { preset: "audioM4a", height: null, size: 38 * MB }, { preset: "audioMp3", height: null, size: 71 * MB }],
};
const view = (o: Partial<DownloadView> = {}): DownloadView => ({
  id: "1", url: "http://h/file.zip", fileName: "file.zip", dir: "C:/d", category: "compressed", size: 1000, downloaded: 640, speed: 100, etaSecs: 4,
  state: "downloading", error: null, waitReason: null, attempt: 0, retryAt: null, verifyProgress: null, connectionsActive: 8, resumable: true,
  speedLimit: null, queuePos: 1, createdAt: 1, completedAt: null, source: null, kind: "http", stage: null, thumbnail: null, live: false, ...o,
});

/** A lookup that answers when the test says so. */
function later<T>() {
  let answer!: (v: T) => void, fail!: (e: unknown) => void;
  const promise = new Promise<T>((a, b) => { answer = a; fail = b; });
  return { promise, answer, fail };
}
let found: ReturnType<typeof later<Resolution>>;

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
beforeEach(() => {
  vi.resetAllMocks();
  found = later<Resolution>();
  vi.mocked(api.linkClass).mockResolvedValue("video");
  vi.mocked(api.mediaPreview).mockResolvedValue(PREVIEW);
  vi.mocked(api.mediaResolve).mockReturnValue(found.promise);
  vi.mocked(api.mediaAdd).mockResolvedValue("id");
  vi.mocked(api.mediaWarm).mockResolvedValue(undefined);
  vi.mocked(api.freeSpace).mockResolvedValue(110 * 1024 ** 3);
  vi.mocked(api.takeOpened).mockResolvedValue(null);
  vi.mocked(api.toolsStatus).mockResolvedValue([]);
  vi.mocked(api.torrentInfo).mockReturnValue(new Promise(() => {}));
  vi.mocked(api.getDetails).mockResolvedValue(null);
  vi.mocked(onToolProgress).mockResolvedValue(() => {});
  useDownloads.setState({ settings: SETTINGS, items: {}, filter: "all", query: "", selection: new Set(), toasts: [] });
});
afterEach(() => { cleanup(); vi.useRealTimers(); });

const radios = () => within(screen.getByRole("radiogroup", { name: "Quality" })).getAllByRole("radio") as HTMLInputElement[];
const names = () => radios().map((r) => r.closest("label")!.querySelector(".what")!.textContent);
const checked = () => radios().find((r) => r.checked)?.closest("label")?.querySelector(".what")?.textContent;
const download = () => screen.getByRole("button", { name: /^Download/ }) as HTMLButtonElement;
const open = (onClose = vi.fn(), onDirect = vi.fn()) => {
  render(<MediaDialog init={{ url: LINK }} onClose={onClose} onDirect={onDirect} />);
  return { onClose, onDirect };
};
const instant = async () => { await screen.findByRole("radiogroup", { name: "Quality" }); };
const answer = async (r: Resolution) => { await act(async () => { found.answer(r); }); };

describe("instant video window", () => {
  it("offers the usual qualities, with the preferred one ticked, before the lookup answers", async () => {
    open();
    await instant();
    expect(names()).toEqual(["Best the video has", "1080p", "720p", "480p", "360p", "Sound only, M4A", "Sound only, MP3"]);
    expect(checked()).toBe("1080p");
    expect(screen.getAllByRole("img", { name: "Size is loading" })).toHaveLength(7);
    await screen.findByText(PREVIEW.title!);
    expect(screen.getByText("North Shore Films, youtube.com")).toBeTruthy();
    expect(screen.getByText("Downloads, Video")).toBeTruthy();
    expect(screen.getByText(/If the video has no 1080p, you get the closest it has/)).toBeTruthy();
    // Both were asked at the same time: the lookup has not answered yet.
    expect(api.mediaResolve).toHaveBeenCalledTimes(1);
    expect(api.mediaPreview).toHaveBeenCalledWith(LINK, []);
  });

  it("adds the preferred quality that the usual list doesn't have", () => {
    expect(instantList("p2160")).toEqual(["best", "p2160", "p1080", "p720", "p480", "p360", "audioM4a", "audioMp3"]);
    expect(instantList("p240")).toEqual(["best", "p1080", "p720", "p480", "p360", "p240", "audioM4a", "audioMp3"]);
    expect(instantList("audioMp3")).toEqual(["best", "p1080", "p720", "p480", "p360", "audioM4a", "audioMp3"]);
  });

  it("downloads straight away with the chosen quality and the preview's title", async () => {
    const { onClose } = open();
    await instant();
    await waitFor(() => expect(download().disabled).toBe(false));
    fireEvent.click(screen.getByLabelText("720p"));
    expect(download().textContent).toBe("Download 720p");
    fireEvent.click(download());
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    const [url, spec] = vi.mocked(api.mediaAdd).mock.calls[0];
    expect(url).toBe(LINK);
    expect(spec).toMatchObject({ preset: "p720", formatId: null, title: PREVIEW.title, thumbnail: PREVIEW.thumbnail, live: false, container: "mp4" });
  });

  it("lets Download be pressed after 1.5 s even if the site has said nothing", async () => {
    vi.useFakeTimers();
    vi.mocked(api.mediaPreview).mockReturnValue(new Promise(() => {}));
    open();
    await act(async () => { await vi.advanceTimersByTimeAsync(10); });
    expect(download().disabled).toBe(true);
    await act(async () => { await vi.advanceTimersByTimeAsync(1400); });
    expect(download().disabled).toBe(true);
    await act(async () => { await vi.advanceTimersByTimeAsync(200); });
    expect(download().disabled).toBe(false);
    await act(async () => { fireEvent.click(download()); });
    expect(vi.mocked(api.mediaAdd).mock.calls[0][1]).toMatchObject({ preset: "p1080", title: null, thumbnail: null });
  });

  it("can be pressed when the preview fails", async () => {
    vi.mocked(api.mediaPreview).mockRejectedValue({ message: "offline" });
    open();
    await instant();
    await waitFor(() => expect(download().disabled).toBe(false));
  });

  it("fills in the real list and sizes and keeps the choice", async () => {
    open();
    await instant();
    fireEvent.click(screen.getByLabelText("720p"));
    await answer(MEDIA);
    expect(names()).toEqual(["Best, 2160p", "1080p", "720p", "Sound only, M4A", "Sound only, MP3"]);
    expect(checked()).toBe("720p");
    expect(screen.getByText("610.0 MB")).toBeTruthy();
    expect(screen.queryByRole("img", { name: "Size is loading" })).toBeNull();
    expect(screen.getByText("Sizes are what the site reports.")).toBeTruthy();
    fireEvent.click(download());
    await waitFor(() => expect(api.mediaAdd).toHaveBeenCalled());
    expect(vi.mocked(api.mediaAdd).mock.calls[0][1]).toMatchObject({ preset: "p720", title: "Kayaking in winter (full)" });
  });

  it("takes the closest quality when the video has not got the chosen one", async () => {
    open();
    await instant();
    fireEvent.click(screen.getByLabelText("480p"));
    await answer(MEDIA);
    expect(checked()).toBe("720p");
    expect(download().textContent).toBe("Download 720p");
  });

  it("switches to the other views when the link is not a single video", async () => {
    open();
    await instant();
    await answer({ kind: "playlist", title: "Mix", url: LINK, entries: [{ id: "a", url: "http://s/a", title: "One", duration: 10 }] });
    expect(screen.getByRole("button", { name: "Download 1 video" })).toBeTruthy();
    cleanup();

    found = later<Resolution>();
    vi.mocked(api.mediaResolve).mockReturnValue(found.promise);
    open();
    await instant();
    await answer({ kind: "protected" });
    expect(screen.getByTestId("protected")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Download/ })).toBeNull();
    cleanup();

    found = later<Resolution>();
    vi.mocked(api.mediaResolve).mockReturnValue(found.promise);
    const { onDirect } = open();
    await instant();
    await answer({ kind: "direct" });
    expect(onDirect).toHaveBeenCalledWith(LINK);
  });

  it("does not open a second window when the answer arrives after Download", async () => {
    const { onClose, onDirect } = open();
    await instant();
    await waitFor(() => expect(download().disabled).toBe(false));
    fireEvent.click(download());
    await answer({ kind: "direct" });
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(onDirect).not.toHaveBeenCalled();
  });

  it("shows a failed lookup but still lets Download be pressed", async () => {
    open();
    await instant();
    await act(async () => { found.fail({ message: "The site did not answer." }); });
    expect(screen.getByRole("alert").textContent).toContain("The site did not answer.");
    expect(screen.queryByRole("img", { name: "Size is loading" })).toBeNull();
    await waitFor(() => expect(download().disabled).toBe(false));
  });

  it("waits for the lookup on other pages of a video site", async () => {
    vi.mocked(api.linkClass).mockResolvedValue("videoSite");
    open();
    await screen.findByText("Looking up the page…");
    expect(screen.queryByRole("button", { name: /^Download/ })).toBeNull();
    await answer(MEDIA);
    expect(download()).toBeTruthy();
  });
});

describe("a link given to the app", () => {
  it("goes to the video window at once, without asking the server, when it was pasted or shared", async () => {
    const onVideo = vi.fn();
    render(<AddDialog initialUrl={LINK} onClose={() => {}} onVideo={onVideo} />);
    await waitFor(() => expect(onVideo).toHaveBeenCalledWith({ url: LINK, headers: undefined, source: undefined }), { timeout: 100 });
    expect(api.probeUrl).not.toHaveBeenCalled();
  });

  it("waits for typing to stop before it goes to the video window", async () => {
    vi.useFakeTimers();
    const onVideo = vi.fn();
    render(<AddDialog initialUrl="" onClose={() => {}} onVideo={onVideo} />);
    await act(async () => { fireEvent.change(screen.getByLabelText("Link"), { target: { value: LINK } }); });
    await act(async () => { await vi.advanceTimersByTimeAsync(500); });
    expect(onVideo).not.toHaveBeenCalled();
    await act(async () => { await vi.advanceTimersByTimeAsync(200); });
    expect(onVideo).toHaveBeenCalledTimes(1);
  });

  it("still sends a video page to the video window if Enter is pressed during that pause", async () => {
    vi.useFakeTimers();
    const onVideo = vi.fn();
    render(<AddDialog initialUrl="" onClose={() => {}} onVideo={onVideo} />);
    const box = screen.getByLabelText("Link");
    await act(async () => { fireEvent.change(box, { target: { value: LINK } }); });
    await act(async () => { fireEvent.keyDown(box, { key: "Enter" }); });
    expect(onVideo).toHaveBeenCalledTimes(1);
    expect(api.addDownload).not.toHaveBeenCalled();
  });

  it("keeps Enter in the header field from pressing a button in the window it opens", () => {
    useDownloads.setState({ init: async () => {} });
    render(<App />);
    const box = screen.getByLabelText("Download link");
    fireEvent.change(box, { target: { value: "magnet:?xt=urn:btih:abc" } });
    // false: the browser's own action for the key was cancelled.
    expect(fireEvent.keyDown(box, { key: "Enter" })).toBe(false);
  });

  it("stays in the Add dialog when a link on a video site turns out to be a plain file", async () => {
    useDownloads.setState({ init: async () => {} });
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: LINK, size: 5, ranges: true, suggestedName: "clip.mp4", baseName: "clip.mp4", mime: "video/mp4" });
    render(<App />);
    fireEvent.paste(screen.getByLabelText("Download link"), { clipboardData: { getData: () => LINK } });
    await instant();
    await answer({ kind: "direct" });
    await screen.findByRole("dialog", { name: "Add download" });
    await waitFor(() => expect(api.probeUrl).toHaveBeenCalled());
    expect(screen.queryByRole("dialog", { name: "Download video" })).toBeNull();
    expect(api.mediaResolve).toHaveBeenCalledTimes(1);
  });

  it("opens the preset list as soon as a video link is pasted into the header field", async () => {
    useDownloads.setState({ init: async () => {} });
    render(<App />);
    fireEvent.paste(screen.getByLabelText("Download link"), { clipboardData: { getData: () => LINK } });
    await instant();
    expect(screen.getByRole("dialog", { name: "Download video" })).toBeTruthy();
    expect(api.probeUrl).not.toHaveBeenCalled();
  });
});

describe("the grouped list", () => {
  const now = Math.floor(Date.now() / 1000);
  const items = {
    old: view({ id: "old", fileName: "old.zip", state: "completed", completedAt: 100, createdAt: 9 }),
    fresh: view({ id: "fresh", fileName: "fresh.zip", state: "completed", completedAt: now }),
    hold: view({ id: "hold", fileName: "hold.zip", state: "paused" }),
    later: view({ id: "later", fileName: "later.zip", state: "queued", queuePos: 5, createdAt: 8, downloaded: 0 }),
    next: view({ id: "next", fileName: "next.zip", state: "queued", queuePos: 2, createdAt: 2, downloaded: 0 }),
    lost: view({ id: "lost", fileName: "lost.zip", state: "linkExpired" }),
    run: view({ id: "run", fileName: "run.zip" }),
  };
  const layout = () => vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(900);

  it("puts downloads under headings, in an order that matches selecting them", () => {
    const entries = arrange(items, "all", "");
    expect(entries.map((e) => ("id" in e ? e.id : e.label))).toEqual(["Downloading", "run", "Needs you", "lost", "Waiting", "next", "later", "Paused", "hold", "Finished today", "fresh", "Finished earlier", "old"]);
    useDownloads.setState({ items });
    expect(useDownloads.getState().visible()).toEqual(["run", "lost", "next", "later", "hold", "fresh", "old"]);
    expect(arrange({ old: items.old }, "all", "")[0]).toMatchObject({ label: "Finished" });
  });

  it("says which download starts next, and offers each row's own actions", async () => {
    const size = layout();
    vi.mocked(api.pause).mockResolvedValue(undefined);
    vi.mocked(api.startNow).mockResolvedValue(undefined);
    useDownloads.setState({ items });
    const onAskRemove = vi.fn();
    const { container } = render(<DownloadList onAskRemove={onAskRemove} onRefresh={() => {}} onDetails={() => {}} />);
    const row = async (name: string) => within((await screen.findByText(name)).closest(".row") as HTMLElement);
    expect((await row("next.zip")).getByText("Starts next, 1000 B")).toBeTruthy();
    expect((await row("later.zip")).getByText("Waiting, 1000 B")).toBeTruthy();
    fireEvent.click((await row("run.zip")).getByRole("button", { name: "Pause" }));
    expect(api.pause).toHaveBeenCalledWith(["run"]);
    fireEvent.click((await row("next.zip")).getByRole("button", { name: "Start now" }));
    expect(api.startNow).toHaveBeenCalledWith(["next"]);
    fireEvent.click((await row("run.zip")).getByRole("button", { name: "Cancel" }));
    expect(onAskRemove).toHaveBeenCalledWith(["run"]);
    expect(useDownloads.getState().selection.size).toBe(0); // pressing a button does not select the row
    expect(container.querySelectorAll(".row")).toHaveLength(7);
    size.mockRestore();
  });

  it("has a bar for the selection and a menu that the keyboard can use", async () => {
    const size = layout();
    useDownloads.setState({ items, selection: new Set(["run", "hold"]) });
    const onAskRemove = vi.fn();
    render(<DownloadList onAskRemove={onAskRemove} onRefresh={() => {}} onDetails={() => {}} />);
    const bar = within(screen.getByRole("toolbar", { name: "Selected downloads" }));
    expect(bar.getByText("2 selected")).toBeTruthy();
    fireEvent.click(bar.getByRole("button", { name: "Remove" }));
    expect(onAskRemove).toHaveBeenCalledWith(["run", "hold"]);
    fireEvent.contextMenu(await screen.findByText("run.zip"));
    expect(document.activeElement?.textContent).toBe("Pause");
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement).toBe(document.querySelectorAll(".menu button")[1]);
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(document.querySelector(".menu")).toBeNull();
    expect(useDownloads.getState().selection.size).toBe(2);
    size.mockRestore();
  });

  it("keeps the size and the time left on rows whose second line says something else", () => {
    const size = layout();
    useDownloads.setState({ items: {
      t: view({ id: "t", fileName: "t.iso", kind: "torrent", stage: "3 peers", size: 2 * MB, downloaded: MB, etaSecs: 9 }),
      m: view({ id: "m", fileName: "m.mp4", kind: "media", stage: "Merging video and audio", size: 2 * MB, etaSecs: 7 }),
      x: view({ id: "x", fileName: "x.zip", state: "failed", size: 3 * MB, error: { code: "x", message: "Gone." } }),
    } });
    const { container } = render(<DownloadList onAskRemove={() => {}} onRefresh={() => {}} onDetails={() => {}} />);
    for (const text of ["50% of 2.0 MB, 3 peers, 9 s left", "Merging video and audio, 2.0 MB, 7 s left", "Failed. Gone.", "3.0 MB"]) expect(container.textContent).toContain(text);
    size.mockRestore();
  });

  it("shows the total speed and the free space in the sidebar", async () => {
    useDownloads.setState({ items: { run: view({ speed: 18.4 * MB }) } });
    render(<Sidebar />);
    expect(screen.getByText("18.4 MB/s")).toBeTruthy();
    expect(screen.getByRole("button", { name: "No speed limit" })).toBeTruthy();
    await screen.findByText("110 GB free");
    expect(api.freeSpace).toHaveBeenCalledWith("C:/Users/me/Downloads");
  });
});

describe("double presses, the keyboard and taking turns", () => {
  const LINK2 = "https://www.youtube.com/watch?v=second";
  const pasteInHeader = (url: string) => fireEvent.paste(screen.getByLabelText("Download link"), { clipboardData: { getData: () => url } });

  it("keeps a second video waiting behind the first instead of mixing the two", async () => {
    useDownloads.setState({ init: async () => {} });
    render(<App />);
    pasteInHeader(LINK);
    await instant();
    pasteInHeader(LINK2);
    await waitFor(() => expect(api.linkClass).toHaveBeenCalledWith(LINK2));
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(api.mediaResolve).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(api.mediaResolve).toHaveBeenLastCalledWith(LINK2, [], false));
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  it("keeps the keyboard in the window when the answer takes the focused choice away", async () => {
    open();
    await instant();
    fireEvent.click(screen.getByLabelText("480p"));
    screen.getByLabelText("480p").focus();
    await answer(MEDIA);
    expect((document.activeElement as HTMLInputElement).closest("label")?.textContent).toContain("720p");
  });

  it("does not let Shift+Tab leave the window from a ticked choice that isn't the first", async () => {
    open();
    await instant();
    await waitFor(() => expect(download().disabled).toBe(false));
    const ticked = radios().find((r) => r.checked)!;
    ticked.focus();
    expect(fireEvent.keyDown(ticked, { key: "Tab", shiftKey: true })).toBe(false);
    expect(document.activeElement).toBe(download());
  });

  it("closes only the window on top with Escape, and not on the second press of a double click", () => {
    const under = vi.fn(), top = vi.fn();
    const { container } = render(<><Dialog title="Under" onClose={under} actions={<button>a</button>} /><Dialog title="Top" onClose={top} actions={<button>b</button>} /></>);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(top).toHaveBeenCalledTimes(1);
    expect(under).not.toHaveBeenCalled();
    fireEvent.mouseDown(container.querySelector(".overlay")!, { detail: 2 });
    expect(under).not.toHaveBeenCalled();
  });

  it("gives the keyboard to the window underneath once the one on top is closed", () => {
    const view = (both: boolean) => <><button>page</button><Dialog title="Under" onClose={() => {}} actions={<button>a</button>} />{both && <Dialog title="Top" onClose={() => {}} actions={<button>b</button>} />}</>;
    const { rerender } = render(view(false));
    screen.getByRole("button", { name: "page" }).focus();
    rerender(view(true));
    rerender(view(false));
    expect(document.activeElement?.closest("[role=dialog]")?.getAttribute("aria-label")).toBe("Under");
  });

  it("ignores the second click of a double click in the row menu", () => {
    const run = vi.fn();
    render(<ContextMenu x={0} y={0} items={[{ label: "Delete file", run }]} onClose={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Delete file" }), { detail: 2 });
    expect(run).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Delete file" }), { detail: 1 });
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("keeps a failed lookup's reason while adding, then says why adding failed", async () => {
    const add = later<string>();
    vi.mocked(api.mediaAdd).mockReturnValue(add.promise);
    open();
    await instant();
    await act(async () => { found.fail({ message: "The site did not answer." }); });
    await waitFor(() => expect(download().disabled).toBe(false));
    fireEvent.click(download());
    expect(screen.getByRole("alert").textContent).toContain("The site did not answer.");
    expect(screen.queryByRole("img", { name: "Size is loading" })).toBeNull();
    await act(async () => { add.fail({ message: "The disk is full." }); });
    expect(screen.getByRole("alert").textContent).toContain("The disk is full.");
  });

  it("goes on to the plain file when the add fails and the lookup had said it is one", async () => {
    const add = later<string>();
    vi.mocked(api.mediaAdd).mockReturnValue(add.promise);
    const { onDirect } = open();
    await instant();
    await waitFor(() => expect(download().disabled).toBe(false));
    fireEvent.click(download());
    await answer({ kind: "direct" });
    expect(onDirect).not.toHaveBeenCalled();
    await act(async () => { add.fail({ message: "Not a video." }); });
    expect(onDirect).toHaveBeenCalledWith(LINK);
  });

  it("keeps a file the browser was downloading away from the video window", () => {
    const request = { url: LINK, userAgent: "x", incognito: false, browser: "chrome" };
    expect(initFromRequest({ ...request, fileName: "clip.mp4" }).direct).toBe(true);
    expect(initFromRequest(request).direct).toBeUndefined(); // "Download with Buddy" on a link
  });

  it("leaves Space for the selection after Ctrl+A, not for the button that had the focus", async () => {
    useDownloads.setState({ init: async () => {}, items: { run: view({ id: "run" }) } });
    render(<App />);
    const settings = screen.getByRole("button", { name: "Settings (Ctrl+,)" });
    settings.focus();
    fireEvent.keyDown(settings, { key: "a", ctrlKey: true });
    expect(document.activeElement).toBe(document.body);
    expect(useDownloads.getState().selection.size).toBe(1);
    await screen.findByText("110 GB free"); // the sidebar has finished asking
  });
});
