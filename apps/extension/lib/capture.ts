import { browser } from "wxt/browser";
import { cookieHeader, fileNameOf, isWebUrl, shouldCapture, type CookieLike } from "./rules";
import type { App, RequestContext } from "./protocol";
import { cachedSettings, getSettings, saveSettings } from "./settings";
import { canShowDialog, openDialog } from "./dialog";
import { turnOffAsking } from "./ask";
import { hideBrowserUi, showBrowserUi } from "./ui";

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
    cookies: isWebUrl(url) ? await cookiesFor(url) : undefined,
    userAgent: navigator.userAgent,
    incognito: !!o.incognito,
    browser: o.browserId,
  };
}

type Outcome = "taken" | "cancelled" | "browser";

const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/**
 * The IDM-style window: show what is about to be downloaded, wait for Start / Later / Cancel, then
 * hand it to the app. Skips the window when the app can't take the file anyway (the browser keeps it).
 */
async function throughDialog(native: App, ctx: RequestContext, askAgain: boolean): Promise<Outcome> {
  const send = (extra: Partial<RequestContext> & Record<string, unknown>) => native.request("capture", { ...ctx, ...extra }, 20_000);
  const probe = native.request("probe", ctx, 10_000);
  // A quick answer decides before any window flashes up.
  const first = await Promise.race([probe, sleep(700).then(() => null)]);
  if (first && !first.ok) return "browser";
  if (first?.ok && first.payload?.torrent) return (await send({})).payload?.accepted ? "taken" : "browser"; // the app asks which files

  const h = openDialog({
    kind: "file",
    url: ctx.url,
    state: first ? "ready" : "checking",
    file: first?.ok ? first.payload : undefined,
    recommended: 0,
  });
  if (!first) {
    void probe.then((r) => {
      if (!r.ok) h.finish({ action: "browser" });
      else if (r.payload?.torrent) h.finish({ action: "start" });
      else h.set({ state: "ready", file: r.payload });
    });
  }
  // "Change…" next to the folder: the app shows the system's folder picker, then the file is checked there.
  let dir: string | undefined;
  let current: string | undefined = first?.ok ? first.payload?.folder : undefined;
  void probe.then((r) => { if (r.ok && !dir) current = r.payload?.folder; });
  h.onPick(async () => {
    const start = dir ?? current;
    const r = await native.request("pick_folder", { start }, 10 * 60_000);
    const folder = r.ok ? (r.payload?.folder as string | null) : null;
    if (!folder) return;
    dir = folder;
    h.set({ state: "checking" });
    const p = await native.request("probe", { ...ctx, dir }, 10_000);
    if (p.ok) h.set({ state: "ready", file: p.payload });
    else h.set({ state: "error", message: p.error?.message });
  });
  const d = await h.decision;
  if (d.action === "cancel") return "cancelled";
  if (d.action !== "start" && d.action !== "later") return "browser";
  const name = d.fileName?.trim() || (first?.ok ? first.payload?.fileName : undefined) || ctx.fileName;
  const r = await send({ fileName: name, confirmed: true, start: d.action === "start", dir: d.dir ?? dir, replaceExisting: d.replace || undefined });
  if (d.autoNext && askAgain) await turnOffAsking(native);
  return r.ok && r.payload?.accepted ? "taken" : "browser";
}

/**
 * downloads.onCreated → rules → pause → (window) → hand to the app → cancel on accept, resume on
 * anything else. Whatever goes wrong, the browser finishes the download itself.
 */
export function watchDownloads(native: App, browserId: string) {
  // Mobile browsers may lack parts of the downloads API.
  if (!browser.downloads?.onCreated || !browser.downloads.cancel) return;
  // Pause first so the browser doesn't race ahead while we ask. Firefox can't resume a download
  // that was paused before it started, so there we let it run and cancel it if the app accepts.
  const pausing = !import.meta.env.FIREFOX && typeof browser.downloads.pause === "function";
  browser.downloads.onCreated.addListener(async (item) => {
    if (passthrough.has(item.id)) return;
    let hidden = false;
    try {
      // Decide without waiting on storage when we can: a fast download can finish within milliseconds.
      const s = cachedSettings() ?? (await getSettings());
      const finalUrl = item.finalUrl || item.url;
      const candidate = { url: item.url, finalUrl, filename: item.filename, mime: item.mime, fileSize: item.fileSize, incognito: item.incognito, byExtension: !!item.byExtensionId };
      if (!shouldCapture(candidate, s)) return;
      if (["not-installed", "version-mismatch", "not-paired"].includes(native.connection)) return;
      // The browser's own download bubble and animation would only confuse: hide them while we decide.
      hidden = true;
      void hideBrowserUi();
      const paused = pausing ? browser.downloads.pause(item.id).catch(() => {}) : Promise.resolve();
      const ctx = await contextFor(finalUrl, { referrer: item.referrer, fileName: fileNameOf(item.filename), mime: item.mime, size: item.fileSize, incognito: item.incognito, browserId });
      await paused;
      let outcome: Outcome;
      if (s.askBeforeDownload && canShowDialog()) {
        outcome = await throughDialog(native, ctx, true);
      } else {
        const r = await native.request("capture", ctx, CAPTURE_TIMEOUT_MS);
        outcome = r.ok && r.payload?.accepted ? "taken" : "browser";
      }
      if (outcome !== "browser") {
        await browser.downloads.cancel(item.id).catch(() => {});
        // A very fast download may already be finished: remove the browser's copy, the app has its own.
        const [now] = (await browser.downloads.search?.({ id: item.id })?.catch(() => [])) ?? [];
        if (now?.state === "complete" && now.exists) await browser.downloads.removeFile?.(item.id)?.catch(() => {});
        await browser.downloads.erase?.({ id: item.id })?.catch(() => {});
      } else {
        passthrough.add(item.id);
        if (pausing) await browser.downloads.resume(item.id).catch(() => {});
        setTimeout(() => passthrough.delete(item.id), 30_000);
      }
    } catch {
      passthrough.add(item.id);
      if (pausing) await browser.downloads.resume(item.id).catch(() => {});
    } finally {
      // Give the erase a moment, so the bubble doesn't flash up for a download that is already gone.
      if (hidden) void sleep(1500).then(showBrowserUi);
    }
  });
}
