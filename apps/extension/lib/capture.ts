import { browser } from "wxt/browser";
import { cookieHeader, fileNameOf, shouldCapture, type CookieLike } from "./rules";
import type { Native } from "./native";
import type { RequestContext } from "./protocol";
import { cachedSettings, getSettings } from "./settings";

const CAPTURE_TIMEOUT_MS = 5000;
/** Downloads the browser must finish itself (rejected or failed): never ask twice. */
const passthrough = new Set<number>();

export async function cookiesFor(url: string, storeId?: string): Promise<string> {
  try {
    const q: any = { url };
    if (storeId) q.storeId = storeId;
    return cookieHeader((await browser.cookies.getAll(q)) as CookieLike[]);
  } catch {
    return "";
  }
}

export async function contextFor(
  url: string,
  o: { referrer?: string; fileName?: string; mime?: string; size?: number; incognito?: boolean; browserId: string },
): Promise<RequestContext> {
  return {
    url,
    referrer: o.referrer || undefined,
    fileName: o.fileName,
    mime: o.mime || undefined,
    size: o.size && o.size > 0 ? o.size : undefined,
    cookies: await cookiesFor(url),
    userAgent: navigator.userAgent,
    incognito: !!o.incognito,
    browser: o.browserId,
  };
}

/**
 * downloads.onCreated → rules → pause → ask the app → cancel on accept, resume on anything else.
 * Whatever goes wrong, the browser finishes the download itself.
 */
export function watchDownloads(native: Native, browserId: string) {
  browser.downloads.onCreated.addListener(async (item) => {
    if (passthrough.has(item.id)) return;
    try {
      // Decide without waiting on storage when we can: a fast download can finish within milliseconds.
      const s = cachedSettings() ?? (await getSettings());
      const finalUrl = item.finalUrl || item.url;
      const candidate = { url: item.url, finalUrl, filename: item.filename, mime: item.mime, fileSize: item.fileSize, incognito: item.incognito, byExtension: !!item.byExtensionId };
      if (!shouldCapture(candidate, s)) return;
      if (native.connection === "not-installed" || native.connection === "version-mismatch") return;
      // Pause first so the browser doesn't race ahead while we ask. Firefox can't resume a download
      // that was paused before it started, so there we let it run and cancel it if the app accepts.
      const pausing = !import.meta.env.FIREFOX;
      const paused = pausing ? browser.downloads.pause(item.id).catch(() => {}) : Promise.resolve();
      const ctx = await contextFor(finalUrl, { referrer: item.referrer, fileName: fileNameOf(item.filename), mime: item.mime, size: item.fileSize, incognito: item.incognito, browserId });
      await paused;
      const r = await native.request("capture", ctx, CAPTURE_TIMEOUT_MS);
      if (r.ok && r.payload?.accepted) {
        await browser.downloads.cancel(item.id).catch(() => {});
        // A very fast download may already be finished: remove the browser's copy, the app has its own.
        const [now] = await browser.downloads.search({ id: item.id }).catch(() => []);
        if (now?.state === "complete" && now.exists) await browser.downloads.removeFile(item.id).catch(() => {});
        await browser.downloads.erase({ id: item.id }).catch(() => {});
      } else {
        passthrough.add(item.id);
        if (pausing) await browser.downloads.resume(item.id).catch(() => {});
        setTimeout(() => passthrough.delete(item.id), 30_000);
      }
    } catch {
      passthrough.add(item.id);
      if (!import.meta.env.FIREFOX) await browser.downloads.resume(item.id).catch(() => {});
    }
  });
}
