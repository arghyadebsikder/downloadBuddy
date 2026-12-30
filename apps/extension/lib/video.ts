import { browser } from "wxt/browser";
import { contextFor } from "./capture";
import { turnOffAsking } from "./ask";
import { canShowDialog, openDialog } from "./dialog";
import { pickQuality, pickVideoUrl, qualityName, type Quality } from "./pick";
import type { App } from "./protocol";
import { getSettings, saveSettings } from "./settings";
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
  if (n) await browser.action?.setBadgeBackgroundColor?.({ tabId, color: "#16a34a" })?.catch(() => {});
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
 * "Download this video" from a page. Sites yt-dlp knows go by their page link (on a feed, the link
 * of the post around the video). Then either a window offers the qualities (like IDM), or, with
 * "download videos automatically", the recommended resolution (else the closest one) starts at once.
 */
export async function grabVideo(native: App, browserId: string, tab: Tab, streamUrl?: string, hrefs: string[] = []): Promise<Grabbed> {
  const pageUrl = tab.url ?? "";
  const found = !streamUrl && tab.id != null ? bestStream(await sniffedFor(tab.id)) : undefined;
  // A stream the page loaded, picked by hand: the app's dialog handles those.
  if (streamUrl) return inAppDialog(native, browserId, tab, streamUrl);

  const s = await getSettings();
  const url = pickVideoUrl(pageUrl, hrefs);
  const ctx = await contextFor(url, { referrer: url === pageUrl ? undefined : pageUrl, fileName: tab.title?.slice(0, 150), incognito: tab.incognito, browserId });
  const useWindow = s.askBeforeDownload && !s.videoAuto && canShowDialog();
  const h = useWindow ? openDialog({ kind: "video", url, state: "checking", recommended: s.videoQuality }) : null;

  const check = await native.request("media_check", ctx, 30_000);
  const info = check.ok && check.payload?.kind === "media" ? check.payload : null;
  if (!info) {
    // A playlist, a stream, a page that needs a sign-in...: the app explains and offers what fits.
    h?.finish({ action: "cancel" });
    return inAppDialog(native, browserId, tab, url, found);
  }
  const qualities: Quality[] = info.qualities?.length ? info.qualities : [{ preset: "best", height: info.heights?.[0] ?? null, size: null }];
  const pick = pickQuality(qualities, s.videoQuality);
  const add = async (preset: string, start: boolean) => {
    const r = await native.request("media_add", { ...ctx, title: info.title, thumbnail: info.thumbnail, live: info.live, preset, start }, 15_000);
    return r.ok;
  };
  const labelOf = (preset: string) => {
    const q = qualities.find((x) => x.preset === preset);
    return q ? qualityName(q).replace(/^Best quality \((\d+p)\)$/, "$1") : "";
  };

  if (!h) {
    const ok = await add(pick, true);
    return { ok, label: ok ? `Downloading ${labelOf(pick)}`.trim() : undefined };
  }
  h.set({ state: "ready", video: { title: info.title, thumbnail: info.thumbnail, live: !!info.live, qualities, pick } });
  const d = await h.decision;
  if (d.action === "cancel") return { ok: true };
  if (d.action === "app") return inAppDialog(native, browserId, tab, url, found);
  if (d.action !== "start" && d.action !== "later") return { ok: false };
  const preset = d.preset ?? pick;
  const ok = await add(preset, d.action === "start");
  if (ok && d.autoNext) await turnOffAsking(native);
  return { ok, label: ok ? (d.action === "start" ? `Downloading ${labelOf(preset)}`.trim() : "Added") : undefined };
}
