import { browser } from "wxt/browser";
import { contextFor } from "./capture";
import type { App } from "./protocol";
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

/**
 * "Download this video" from a page. Sites yt-dlp knows go by their page link; for other pages the
 * stream the page loaded is used.
 */
export async function grabVideo(native: App, browserId: string, tab: { id?: number; url?: string; title?: string; incognito?: boolean }, streamUrl?: string) {
  const pageUrl = tab.url ?? "";
  const base = { referrer: pageUrl, fileName: tab.title?.slice(0, 150), incognito: tab.incognito, browserId };
  let url = streamUrl ?? pageUrl;
  if (!streamUrl && tab.id != null) {
    const found = bestStream(await sniffedFor(tab.id));
    if (found) {
      const check = await native.request("media_check", await contextFor(pageUrl, base), 30_000);
      const kind = check.ok ? check.payload?.kind : "unsupported";
      if (kind !== "media" && kind !== "playlist") url = found.url;
    }
  }
  return native.request("media_grab", await contextFor(url, { ...base, referrer: url === pageUrl ? undefined : pageUrl }), 15_000);
}
