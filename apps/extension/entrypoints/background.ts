import { browser } from "wxt/browser";
import { Bridge } from "@/lib/bridge";
import { contextFor, watchDownloads } from "@/lib/capture";
import { setupMenus } from "@/lib/menus";
import { Native } from "@/lib/native";
import { MOBILE, type App, type PopupState } from "@/lib/protocol";
import { isMagnet } from "@/lib/rules";
import { grabVideo, pageVideo, sniffedFor, watchStreams } from "@/lib/video";
import { decide, dialogData, pickFolder, watchDialogs } from "@/lib/dialog";
import { collectHrefs } from "@/lib/hrefs";
import { resetBrowserUi } from "@/lib/ui";
import { adoptDefaults, getSettings, saveSettings, watchSettings } from "@/lib/settings";

/** "chrome" | "edge" | "firefox" | "brave" | "opera" as the app wants it. */
function detectBrowser(): string {
  if (import.meta.env.FIREFOX) return "firefox";
  if (/EdgA?\//.test(navigator.userAgent)) return "edge"; // EdgA is Edge on Android
  if (/OPR\//.test(navigator.userAgent)) return "opera";
  if ((navigator as any).brave) return "brave";
  return "chrome";
}

/** The window before each download is one switch, kept in the app's Settings: the browser follows it. */
async function followApp(d?: { askBeforeDownload?: boolean }) {
  if (typeof d?.askBeforeDownload !== "boolean") return;
  // "Download videos at once" was a second switch in older versions: the one switch rules now.
  await saveSettings(d.askBeforeDownload ? { askBeforeDownload: true, videoAuto: false } : { askBeforeDownload: false });
}

export default defineBackground(() => {
  const browserId = detectBrowser();
  const version = browser.runtime.getManifest().version;
  const native: App = MOBILE ? new Bridge(browserId, version) : new Native(browserId, version);

  const badge = () => {
    // The Android bridge is only asked while the popup is open, so its count would go stale here.
    const n = MOBILE ? 0 : native.status.active.length;
    const on = native.connection === "connected";
    void browser.action?.setBadgeText?.({ text: on ? (n ? String(n) : "") : "off" });
    void browser.action?.setBadgeBackgroundColor?.({ color: on ? "#1557ff" : "#50628a" });
  };
  native.onChange = badge;
  native.onPush = async (kind, payload) => {
    if (kind === "hello") {
      await adoptDefaults(payload?.defaults ?? {});
      await followApp(payload?.defaults);
    } else if (kind === "settings_changed") {
      await saveSettings(payload ?? {}); // the app's Settings screen wins
      await followApp(payload);
    }
  };

  void resetBrowserUi(); // a worker that was stopped while Chrome's download bubble was hidden
  watchSettings();
  watchDialogs();
  watchDownloads(native, browserId);
  watchStreams();
  setupMenus(native, browserId);
  native.start();
  badge();

  browser.runtime.onMessage.addListener((msg: any, _sender, respond) => {
    void (async () => {
      if (msg?.type === "getState") {
        await native.poll?.();
        const state: PopupState = { connection: native.connection, settings: await getSettings(), status: native.status, appVersion: native.appVersion, browser: browserId };
        respond(state);
      } else if (msg?.type === "getVideos") {
        const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
        const streams = tab?.id != null ? await sniffedFor(tab.id) : [];
        respond({ pageUrl: tab?.url ?? "", title: tab?.title ?? "", streams: streams.map(({ url, kind }) => ({ url, kind })) });
      } else if (msg?.type === "getPreview") {
        const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
        respond(tab ? await pageVideo(native, browserId, tab) : null);
      } else if (msg?.type === "grab" || msg?.type === "grabStream") {
        // From the page's overlay button (sender.tab) or the popup (the active tab).
        const tab = _sender.tab ?? (await browser.tabs.query({ active: true, currentWindow: true }))[0];
        if (!tab) return respond({ ok: false });
        // The popup's video card: the quality was picked there, for the address the card showed.
        const text = (x: unknown) => (typeof x === "string" ? x : undefined);
        const card = text(msg.preset) && text(msg.url) ? { url: msg.url as string, preset: msg.preset as string, title: text(msg.title), thumbnail: text(msg.thumbnail) } : undefined;
        // The links around the video say which video is meant when the page is a feed.
        let hrefs: string[] = Array.isArray(msg.hrefs) ? msg.hrefs.filter((h: unknown) => typeof h === "string").slice(0, 400) : [];
        if (!hrefs.length && !card && msg.type === "grab" && !_sender.tab && tab.id != null) {
          hrefs = ((await browser.scripting.executeScript({ target: { tabId: tab.id }, func: collectHrefs }).catch(() => []))[0]?.result as string[] | undefined) ?? [];
        }
        respond(await grabVideo(native, browserId, { id: tab.id, url: tab.url, title: tab.title, incognito: tab.incognito }, msg.type === "grabStream" ? msg.url : undefined, hrefs, card));
      } else if (msg?.type === "dialogGet") {
        respond(dialogData(String(msg.id)));
      } else if (msg?.type === "dialogPick") {
        await pickFolder(String(msg.id));
        respond(true);
      } else if (msg?.type === "dialogDecide") {
        decide(String(msg.id), msg.decision);
        respond(true);
      } else if (msg?.type === "ping") {
        respond(true); // the open window keeps the worker awake while the person decides
      } else if (msg?.type === "magnet" && isMagnet(String(msg.url))) {
        // A clicked magnet link: false makes the page open it the usual way.
        if (["not-installed", "version-mismatch", "not-paired"].includes(native.connection)) return respond(false);
        const ctx = await contextFor(msg.url, { referrer: _sender.url, incognito: _sender.tab?.incognito, browserId });
        // Short, so the click still counts as the user's if the page has to open the link itself.
        respond((await native.request("add", ctx, 4000)).ok);
      } else if (msg?.type === "pair") {
        respond(native.pair ? await native.pair(String(msg.code)) : "Pairing is only used on Android.");
      } else if (msg?.type === "openApp") {
        respond((await native.request("open_app", {}, 12_000)).ok);
      } else if (msg?.type === "retry") {
        respond((await native.hello()).ok);
      } else if (msg?.type === "save") {
        respond(await saveSettings(msg.patch));
      } else {
        respond(null);
      }
    })();
    return true;
  });
});
