import { browser } from "wxt/browser";
import { watchDownloads } from "@/lib/capture";
import { setupMenus } from "@/lib/menus";
import { Native } from "@/lib/native";
import type { PopupState } from "@/lib/protocol";
import { adoptDefaults, getSettings, saveSettings, watchSettings } from "@/lib/settings";

/** "chrome" | "edge" | "firefox" | "brave" as the app wants it. */
function detectBrowser(): string {
  if (import.meta.env.FIREFOX) return "firefox";
  if (/Edg\//.test(navigator.userAgent)) return "edge";
  if ((navigator as any).brave) return "brave";
  return "chrome";
}

export default defineBackground(() => {
  const browserId = detectBrowser();
  const native = new Native(browserId, browser.runtime.getManifest().version);

  const badge = () => {
    const n = native.status.active.length;
    const on = native.connection === "connected";
    void browser.action.setBadgeText({ text: on ? (n ? String(n) : "") : "off" });
    void browser.action.setBadgeBackgroundColor({ color: on ? "#2563eb" : "#8a8f98" });
  };
  native.onChange = badge;
  native.onPush = async (kind, payload) => {
    if (kind === "hello") await adoptDefaults(payload?.defaults ?? {});
    else if (kind === "settings_changed") await saveSettings(payload ?? {}); // the app's Settings screen wins
  };

  watchSettings();
  watchDownloads(native, browserId);
  setupMenus(native, browserId);
  native.start();
  badge();

  browser.runtime.onMessage.addListener((msg: any, _sender, respond) => {
    void (async () => {
      if (msg?.type === "getState") {
        const state: PopupState = { connection: native.connection, settings: await getSettings(), status: native.status, appVersion: native.appVersion, browser: browserId };
        respond(state);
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
