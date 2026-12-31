import { beforeEach, describe, expect, it, vi } from "vitest";

const store = new Map<string, unknown>();
/** The download windows that were opened (their ids) and closed. */
const opened: string[] = [];
const closed: number[] = [];
vi.mock("wxt/browser", () => ({
  browser: {
    storage: {
      local: {
        get: async (k: string) => (store.has(k) ? { [k]: store.get(k) } : {}),
        set: async (o: Record<string, unknown>) => Object.entries(o).forEach(([k, v]) => store.set(k, v)),
      },
    },
    cookies: { getAll: async () => [] },
    runtime: { getURL: (p: string) => p },
    windows: {
      getLastFocused: async () => ({}),
      create: async (o: { url: string }) => ({ id: opened.push(o.url.split("id=")[1]) }),
      remove: async (id: number) => void closed.push(id),
    },
  },
}));

import { decide, dialogData } from "../lib/dialog";
import { DEFAULT_SETTINGS, type App, type DialogDecision, type Reply, type Settings } from "../lib/protocol";
import { grabVideo, pageVideo } from "../lib/video";

const ok = (payload: unknown): Reply => ({ v: 1, re: "", ok: true, payload });
const no = (code: string): Reply => ({ v: 1, re: "", ok: false, error: { code, message: code } });

const PAGE = "https://www.youtube.com/watch?v=abc";
const tab = { url: PAGE, title: "Tab title - YouTube" };
const preview = { class: "video", title: "Preview title", uploader: "North Shore Films", thumbnail: "https://i/p.jpg" };
const media = {
  kind: "media",
  title: "Real title",
  uploader: "North Shore Films",
  thumbnail: "https://i/real.jpg",
  live: false,
  qualities: [
    { preset: "best", height: 1080, size: 1_400_000_000 },
    { preset: "p720", height: 720, size: 610_000_000 },
    { preset: "audioM4a", height: null, size: 38_000_000 },
  ],
};

/** An app whose answers to the preview and the check are given by the test, when it likes. */
function fakeApp() {
  const calls: { type: string; payload: any }[] = [];
  const held = new Map<string, (r: Reply) => void>();
  const app = {
    request: (type: string, payload: unknown) => {
      calls.push({ type, payload });
      if (type === "media_preview" || type === "media_check") return new Promise<Reply>((r) => held.set(type, r));
      return Promise.resolve(ok({}));
    },
  } as unknown as App;
  return {
    app,
    calls,
    types: () => calls.map((c) => c.type),
    sent: (type: string) => calls.find((c) => c.type === type)?.payload,
    async answer(type: "media_preview" | "media_check", r: Reply) {
      await vi.waitFor(() => expect(held.has(type)).toBe(true));
      held.get(type)!(r);
      await new Promise((done) => setTimeout(done, 0));
    },
  };
}

const settings = (patch: Partial<Settings>) => store.set("settings", { ...DEFAULT_SETTINGS, ...patch });
/** The window that opened, once it has. */
async function windowId() {
  await vi.waitFor(() => expect(opened.length).toBe(1));
  return opened[0];
}
const press = (id: string, action: DialogDecision["action"], more: Partial<DialogDecision> = {}) => decide(id, { action, ...more });

beforeEach(() => {
  store.clear();
  opened.length = 0;
  closed.length = 0;
});

describe("the video window asks for the preview and the check together", () => {
  it("offers the usual choices as soon as the preview says it is one video", async () => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    const id = await windowId();
    await vi.waitFor(() => expect(f.types()).toEqual(["media_check", "media_preview"])); // neither waits for the other
    expect(dialogData(id)?.state).toBe("checking");

    await f.answer("media_preview", ok(preview));
    const d = dialogData(id)!;
    expect(d.state).toBe("ready");
    expect(d.video).toMatchObject({ title: "Preview title", uploader: "North Shore Films", thumbnail: "https://i/p.jpg", pick: "p1080", pending: true, live: false });
    expect(d.video!.qualities.map((q) => q.preset)).toEqual(["best", "p1080", "p720", "p480", "p360", "audioM4a", "audioMp3"]);

    await f.answer("media_check", ok(media));
    expect(dialogData(id)!.video).toMatchObject({ title: "Real title", pick: "best" });
    expect(dialogData(id)!.video!.pending).toBeUndefined();
    expect(dialogData(id)!.video!.thumbnail).toBe("https://i/p.jpg"); // the picture doesn't jump
    press(id, "cancel");
    expect(await done).toEqual({ ok: true });
  });

  it("adds at once on an early Download, on what the preview said", async () => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    const id = await windowId();
    await f.answer("media_preview", ok(preview));
    press(id, "start", { preset: "p1080" });
    expect(dialogData(id)).toBeNull();
    // The check has not answered, and the download is not waiting for it.
    expect(await done).toEqual({ ok: true, label: "Downloading 1080p" });
    expect(closed).toEqual([1]);
    expect(f.sent("media_add")).toMatchObject({ url: PAGE, title: "Preview title", thumbnail: "https://i/p.jpg", live: false, preset: "p1080", start: true });

    await f.answer("media_check", ok({ kind: "playlist" })); // too late to change anything
    expect(f.types()).toEqual(["media_check", "media_preview", "media_add"]);
  });

  it("adds Later without starting it, under no title when the site gave none", async () => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    const id = await windowId();
    await f.answer("media_preview", ok({ class: "video", title: null }));
    press(id, "later", { preset: "p720", autoNext: true });
    expect(await done).toEqual({ ok: true, label: "Added" });
    // Not the tab's title: the download takes the video's own when it learns it.
    expect(f.sent("media_add")).toMatchObject({ title: null, preset: "p720", start: false });
    expect(f.sent("set_pref")).toEqual({ askBeforeDownload: false }); // "Don't ask again" still counts
  });

  it("uses the real title, live flag and closest quality once the check has answered", async () => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    const id = await windowId();
    await f.answer("media_preview", ok(preview));
    await f.answer("media_check", ok({ ...media, live: true }));
    press(id, "start", { preset: "p1080" }); // the window had not caught up with the answer yet
    expect(await done).toEqual({ ok: true, label: "Downloading 1080p" });
    // 1080p is this video's best, so that line is the closest to what was picked
    expect(f.sent("media_add")).toMatchObject({ url: PAGE, title: "Real title", thumbnail: "https://i/real.jpg", live: true, preset: "best", start: true });
  });

  it.each([["playlist"], ["needsSignIn"], ["toolsMissing"], ["protected"]])("closes the window for the app's dialog when the check answers %s", async (kind) => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    const id = await windowId();
    await f.answer("media_preview", ok(preview));
    await f.answer("media_check", ok({ kind }));
    expect(await done).toEqual({ ok: true });
    expect(dialogData(id)).toBeNull();
    expect(f.types()).toEqual(["media_check", "media_preview", "media_grab"]);
  });

  it("says why a lookup failed and still lets Download be pressed", async () => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    const id = await windowId();
    await f.answer("media_preview", ok(preview));
    await f.answer("media_check", no("E_NET_TIMEOUT"));
    expect(dialogData(id)).toMatchObject({ state: "ready", video: { title: "Preview title", pending: false, failed: "E_NET_TIMEOUT" } });
    expect(closed).toEqual([]);
    press(id, "start", { preset: "p720" });
    expect(await done).toEqual({ ok: true, label: "Downloading 720p" });
    expect(f.sent("media_add")).toMatchObject({ title: "Preview title", live: false, preset: "p720" });
    expect(f.types()).not.toContain("media_grab");
  });

  it("hands a failed lookup to the app's dialog when no choices were up", async () => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    const id = await windowId();
    await f.answer("media_preview", no("E_UNKNOWN_TYPE"));
    await f.answer("media_check", no("E_NET_TIMEOUT"));
    expect(await done).toEqual({ ok: true });
    expect(dialogData(id)).toBeNull();
    expect(f.sent("media_grab")).toMatchObject({ url: PAGE });
  });

  it("Cancel before the check answers adds nothing and opens nothing", async () => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    press(await windowId(), "cancel");
    expect(await done).toEqual({ ok: true });
    await f.answer("media_check", ok({ kind: "playlist" }));
    expect(f.types()).toEqual(["media_check", "media_preview"]);
  });

  it("Open in Download Buddy does not wait for the check", async () => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    press(await windowId(), "app");
    expect(await done).toEqual({ ok: true });
    expect(f.types()).toContain("media_grab");
  });

  it.each([
    ["an older app that does not know the question", no("E_UNKNOWN_TYPE")],
    ["a page of a video site that is not one video", ok({ class: "videoSite", title: "A playlist" })],
    ["another kind of page", ok({ class: "other" })],
    ["no answer", no("E_TIMEOUT")],
  ])("waits for the check, as before, with %s", async (_, reply) => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    const id = await windowId();
    await f.answer("media_preview", reply);
    expect(dialogData(id)).toMatchObject({ state: "checking" });
    expect(dialogData(id)!.video).toBeUndefined();

    await f.answer("media_check", ok(media));
    expect(dialogData(id)).toMatchObject({ state: "ready", video: { title: "Real title", thumbnail: "https://i/real.jpg", pick: "best" } });
    press(id, "start", { preset: "best" });
    expect(await done).toEqual({ ok: true, label: "Downloading 1080p" });
    expect(f.sent("media_add")).toMatchObject({ title: "Real title", preset: "best", start: true });
  });

  it("ignores a preview that arrives after the check", async () => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    const id = await windowId();
    await f.answer("media_check", ok(media));
    await f.answer("media_preview", ok(preview));
    expect(dialogData(id)!.video).toMatchObject({ title: "Real title", pick: "best" });
    expect(dialogData(id)!.video!.pending).toBeUndefined();
    press(id, "cancel");
    await done;
  });

  it("uses the tab's title until the preview has one", async () => {
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    const id = await windowId();
    await f.answer("media_preview", ok({ class: "video", title: null }));
    expect(dialogData(id)!.video!.title).toBe(tab.title);
    press(id, "cancel");
    await done;
  });
});

describe("without the window", () => {
  it("downloading automatically asks no preview and takes the recommended quality", async () => {
    settings({ videoAuto: true, videoQuality: 720 });
    const f = fakeApp();
    const done = grabVideo(f.app, "edge", tab);
    await f.answer("media_check", ok(media));
    expect(await done).toEqual({ ok: true, label: "Downloading 720p" });
    expect(f.types()).toEqual(["media_check", "media_add"]);
    expect(f.sent("media_add")).toMatchObject({ preset: "p720", start: true });
    expect(opened).toEqual([]);
  });

  it("the popup's choice adds the card's own address at once, with no lookup first", async () => {
    const f = fakeApp();
    const card = { url: PAGE, preset: "audioMp3", title: "Preview title", thumbnail: "https://i/p.jpg" };
    expect(await grabVideo(f.app, "edge", { url: "https://www.youtube.com/embed/abc", title: "t" }, undefined, [], card)).toEqual({ ok: true, label: "Downloading MP3" });
    expect(f.types()).toEqual(["media_add"]);
    expect(f.sent("media_add")).toMatchObject({ url: PAGE, title: "Preview title", thumbnail: "https://i/p.jpg", live: false, preset: "audioMp3", start: true });
    expect(opened).toEqual([]);
  });
});

describe("the popup's card", () => {
  it("is offered for one video's page, with the usual qualities", async () => {
    settings({ videoQuality: 2160 });
    const f = fakeApp();
    const card = pageVideo(f.app, "edge", tab);
    await f.answer("media_preview", ok(preview));
    expect(await card).toMatchObject({ url: PAGE, title: "Preview title", thumbnail: "https://i/p.jpg", pick: "p2160" });
    expect((await card)!.qualities.map((q) => q.preset)).toContain("p2160");
  });

  it("has no title of its own when the site gave none", async () => {
    const f = fakeApp();
    const card = pageVideo(f.app, "edge", tab);
    await f.answer("media_preview", ok({ class: "video", title: null }));
    expect((await card)!.title).toBeNull();
  });

  it("is not offered by an older app, for other pages or for the browser's own", async () => {
    for (const reply of [no("E_UNKNOWN_TYPE"), ok({ class: "videoSite" }), ok({ class: "other" })]) {
      const f = fakeApp();
      const card = pageVideo(f.app, "edge", tab);
      await f.answer("media_preview", reply);
      expect(await card).toBeNull();
    }
  });

  it("asks nothing about other pages or private windows: opening the popup must not fetch them", async () => {
    const f = fakeApp();
    for (const url of ["chrome://extensions/", "https://mybank.example/transfer?confirm=1", "https://www.youtube.com/", "https://www.youtube.com/playlist?list=PL1"]) {
      expect(await pageVideo(f.app, "edge", { url })).toBeNull();
    }
    expect(await pageVideo(f.app, "edge", { ...tab, incognito: true })).toBeNull();
    expect(f.calls).toEqual([]);
  });
});
