import { browser } from "wxt/browser";
import { DEFAULT_SETTINGS, type Settings } from "@/lib/protocol";
import { isMagnet, takesMagnets } from "@/lib/rules";

/** A click on a magnet link goes to the app; if the app can't take it, the browser opens it as usual. */
export default defineContentScript({
  // On Android the magnet link itself opens the app in front; through the bridge it could only notify.
  exclude: ["mobile"],
  matches: ["<all_urls>"],
  allFrames: true,
  runAt: "document_start",
  main() {
    let settings: Settings | null = null; // until loaded, links are left alone
    const use = (s: unknown) => (settings = { ...DEFAULT_SETTINGS, ...(s as Partial<Settings> | undefined) });
    void browser.storage.local.get("settings").then((r) => use(r.settings));
    browser.storage.onChanged.addListener((c) => {
      if (c.settings) use(c.settings.newValue);
    });

    // On window, so it runs after the page's own handlers: if the page deals with the click, stay out.
    window.addEventListener("click", (e) => {
      if (!e.isTrusted || e.defaultPrevented || e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
      const a = e.composedPath().find((n): n is HTMLAnchorElement | HTMLAreaElement => n instanceof HTMLAnchorElement || n instanceof HTMLAreaElement);
      const url = a?.href ?? "";
      // runtime.id is gone once the extension was reloaded or removed.
      if (!isMagnet(url) || !browser.runtime?.id || !settings || !takesMagnets(location.hostname, settings, browser.extension.inIncognitoContext)) return;
      e.preventDefault();
      const usual = () => (location.href = url);
      browser.runtime.sendMessage({ type: "magnet", url }).then((ok) => ok || usual(), usual);
    });
  },
});
