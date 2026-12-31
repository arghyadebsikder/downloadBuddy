import { browser } from "wxt/browser";
import { contextFor } from "./capture";
import { turnOffAsking } from "./ask";
import { canShowDialog, openDialog } from "./dialog";
import { closestPreset, mayBeVideoPage, pickQuality, pickVideoUrl, recommendedPreset, shortName, usualQualities, type Quality } from "./pick";
import type { App, DialogData, DialogDecision, PageVideo, Reply } from "./protocol";
import { getSettings } from "./settings";
import { addSniffed, bestStream, classify, type Sniffed } from "./sniff";

const key = (tabId: number) => `sniff:${tabId}`;

// storage.session may be missing on mobile browsers: then the lists last as long as the worker.
const memory = new Map<string, Sniffed[]>();
const forget = async (tabId: number) => (browser.storage.session ? browser.storage.session.remove(key(tabId)) : void memory.delete(key(tabId)));

export async function sniffedFor(tabId: number): Promise<Sniffed[]> {
  if (!browser.storage.session) return memory.get(key(tabId)) ?? [];
  const r = await browser.storage.session.get(key(tabId));
  return (r[key(tabId)] as Sniffed[] | undefined) ?? [];
}

async function badge(tabId: number, n: number) {
  await browser.action?.setBadgeText?.({ tabId, text: n ? String(n) : "" })?.catch(() => {});
  // Ink, so a page's stream count is told apart from the blue count of running downloads.
  if (n) await browser.action?.setBadgeBackgroundColor?.({ tabId, color: "#0b1b3a" })?.catch(() => {});
}

/** Remembers the streams each tab loads and shows how many on the toolbar button. */
export function watchStreams() {
  browser.webRequest.onResponseStarted.addListener(
    (d) => {
      if (d.tabId < 0) return;
      const ct = d.responseHeaders?.find((h) => h.name.toLowerCase() === "content-type")?.value;
      const kind = classify(d.url, ct);
      if (!kind) return;
      void (async () => {
        const list = await sniffedFor(d.tabId);
        const next = addSniffed(list, { url: d.url, kind, at: Date.now() });
        if (next !== list) {
          if (browser.storage.session) await browser.storage.session.set({ [key(d.tabId)]: next });
          else memory.set(key(d.tabId), next);
          await badge(d.tabId, next.length);
        }
      })();
    },
    { urls: ["<all_urls>"] },
    ["responseHeaders"],
  );
  // A new page starts a new list.
  browser.tabs.onUpdated.addListener((tabId, change) => {
    if (change.url) void forget(tabId).then(() => badge(tabId, 0));
  });
  browser.tabs.onRemoved.addListener((tabId) => void forget(tabId));
}

export interface Grabbed {
  ok: boolean;
  /** What the page button shows, like "Downloading 1080p". */
  label?: string;
}

type Tab = { id?: number; url?: string; title?: string; incognito?: boolean };

/** The app's own video dialog (it says what is wrong when the page can't be downloaded). */
async function inAppDialog(native: App, browserId: string, tab: Tab, url: string, found?: Sniffed): Promise<Grabbed> {
  const pageUrl = tab.url ?? "";
  const base = { referrer: pageUrl, fileName: tab.title?.slice(0, 150), incognito: tab.incognito, browserId };
  let target = url;
  if (found) {
    const check = await native.request("media_check", await contextFor(pageUrl, base), 30_000);
    const kind = check.ok ? check.payload?.kind : "unsupported";
    if (kind !== "media" && kind !== "playlist") target = found.url;
  }
  const r = await native.request("media_grab", await contextFor(target, { ...base, referrer: target === pageUrl ? undefined : pageUrl }), 15_000);
  return { ok: r.ok };
}

/**
 * The popup's card: what the tab's address is, asked quickly (the app never runs yt-dlp for this).
 * Null unless it is one video's own page, and with an app too old to say. Not asked in private
 * windows: nothing was pressed yet, and the cookies at hand are the normal window's.
 */
export async function pageVideo(native: App, browserId: string, tab: Tab): Promise<PageVideo | null> {
  const url = tab.url ?? "";
  if (tab.incognito || !mayBeVideoPage(url)) return null;
  const r = await native.request("media_preview", await contextFor(url, { incognito: tab.incognito, browserId }), PREVIEW_MS);
  if (!r.ok || r.payload?.class !== "video") return null;
  const want = (await getSettings()).videoQuality;
  return { url, title: r.payload.title || null, thumbnail: r.payload.thumbnail, qualities: usualQualities(want), pick: recommendedPreset(want) };
}

/** The app gives a preview 5 seconds at most; this is only the line's own limit. */
const PREVIEW_MS = 8_000;

/** What the site itself says about a video: enough to add it. */
interface Quick {
  title?: string | null;
  thumbnail?: string | null;
}

/** The popup card's choice: that video, at that quality. */
export interface CardChoice extends Quick {
  url: string;
  preset: string;
}

/**
 * "Download this video" from a page. Sites yt-dlp knows go by their page link (on a feed, the link
 * of the post around the video). Then either a window offers the qualities (like IDM), or, with
 * "download videos automatically", the recommended resolution (else the closest one) starts at once.
 * The popup's `card` needs no window: it is added at once.
 */
export async function grabVideo(native: App, browserId: string, tab: Tab, streamUrl?: string, hrefs: string[] = [], card?: CardChoice): Promise<Grabbed> {
  const pageUrl = tab.url ?? "";
  const found = !streamUrl && tab.id != null ? bestStream(await sniffedFor(tab.id)) : undefined;
  // A stream the page loaded, picked by hand: the app's dialog handles those.
  if (streamUrl) return inAppDialog(native, browserId, tab, streamUrl);

  const s = await getSettings();
  const url = card?.url ?? pickVideoUrl(pageUrl, hrefs);
  const ctx = await contextFor(url, { referrer: url === pageUrl ? undefined : pageUrl, fileName: tab.title?.slice(0, 150), incognito: tab.incognito, browserId });

  const add = async (video: Quick & { live: boolean }, preset: string, start: boolean, list: Quality[]): Promise<Grabbed> => {
    const r = await native.request("media_add", { ...ctx, title: video.title, thumbnail: video.thumbnail, live: video.live, preset, start }, 15_000);
    const got = list.find((q) => q.preset === preset);
    return { ok: r.ok, label: r.ok ? (start ? `Downloading ${got ? shortName(got) : ""}`.trim() : "Added") : undefined };
  };
  // Added on the quick answer alone, so Download never waits: the download finds out the rest by
  // itself (the closest quality, a title if there was none, and whether it is live).
  const addNow = (quick: Quick, preset: string, start: boolean) => add({ ...quick, live: false }, preset, start, usualQualities(s.videoQuality));
  if (card) return addNow(card, card.preset, true);

  const useWindow = s.askBeforeDownload && !s.videoAuto && canShowDialog();
  const h = useWindow ? openDialog({ kind: "video", url, state: "checking", recommended: s.videoQuality }) : null;

  // The full answer: every quality with its size. yt-dlp takes a few seconds over it.
  const checking = native.request("media_check", ctx, 30_000);
  const mediaIn = (r: Reply) => (r.ok && r.payload?.kind === "media" ? r.payload : null);
  const qualitiesOf = (info: any): Quality[] => (info.qualities?.length ? info.qualities : [{ preset: "best", height: info.heights?.[0] ?? null, size: null }]);

  let info: any = null;
  let decision: DialogDecision | undefined;
  if (h) {
    let answered = false;
    // Both set once the usual choices are on screen.
    let quick: Quick | undefined;
    let offered: DialogData["video"];
    // Asked at the same time: in under a second it says whether this is one video, and then the usual
    // choices are offered at once. An older app doesn't know the question, and the window waits as before.
    void native.request("media_preview", ctx, PREVIEW_MS).then((r) => {
      if (answered || !r.ok || r.payload?.class !== "video") return;
      quick = { title: r.payload.title || null, thumbnail: r.payload.thumbnail || undefined };
      const title = quick.title || (url === pageUrl && tab.title) || "Video";
      offered = { title, uploader: r.payload.uploader, thumbnail: quick.thumbnail, live: false, qualities: usualQualities(s.videoQuality), pick: recommendedPreset(s.videoQuality), pending: true };
      h.set({ state: "ready", video: offered });
    });
    void checking.then((r) => {
      answered = true;
      info = mediaIn(r);
      if (info) {
        const qualities = qualitiesOf(info);
        // The picture already on screen stays, so it doesn't jump.
        const video = { title: info.title, uploader: info.uploader, thumbnail: offered?.thumbnail ?? info.thumbnail, live: !!info.live, qualities, pick: pickQuality(qualities, s.videoQuality) };
        h.set({ state: "ready", video });
      } else if (!r.ok && offered) {
        // The lookup failed with the choices already up: say why there. Download still works.
        h.set({ video: { ...offered, pending: false, failed: r.error?.message || "The sizes couldn't be looked up." } });
      } else {
        // Not a single video (a playlist, a sign-in...): the window closes and the app explains.
        // This does nothing if the person has already pressed a button.
        h.finish({ action: "app" });
      }
    });
    decision = await h.decision;
    if (decision.action === "cancel") return { ok: true };
    if (decision.action === "app") return inAppDialog(native, browserId, tab, url, found);
    if (decision.action !== "start" && decision.action !== "later") return { ok: false };
    // Pressed before the full answer came, or after it failed.
    if (!info && quick) {
      const r = await addNow(quick, decision.preset || recommendedPreset(s.videoQuality), decision.action === "start");
      if (r.ok && decision.autoNext) await turnOffAsking(native);
      return r;
    }
  } else info = mediaIn(await checking);

  // A playlist, a stream, a page that needs a sign-in...: the app explains and offers what fits.
  if (!info) return inAppDialog(native, browserId, tab, url, found);
  const qualities = qualitiesOf(info);
  const wanted = decision?.preset;
  const preset = !wanted ? pickQuality(qualities, s.videoQuality) : info.qualities?.length ? closestPreset(qualities, wanted) : wanted;
  const r = await add({ title: info.title, thumbnail: info.thumbnail, live: info.live }, preset, decision?.action !== "later", qualities);
  if (r.ok && decision?.autoNext) await turnOffAsking(native);
  return r;
}
