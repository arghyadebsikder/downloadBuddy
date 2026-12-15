import { browser } from "wxt/browser";
import { contextFor } from "./capture";
import type { Native } from "./native";

const ONE = "buddy-one";
const ALL = "buddy-all";

/** Runs inside the page: every http(s) link, with its text. */
function collectLinks() {
  const out: { url: string; text: string }[] = [];
  const seen = new Set<string>();
  for (const a of Array.from(document.querySelectorAll<HTMLAnchorElement>("a[href]"))) {
    if (!/^https?:/i.test(a.href) || seen.has(a.href)) continue;
    seen.add(a.href);
    out.push({ url: a.href, text: (a.textContent || a.title || "").trim().slice(0, 200) });
  }
  for (const m of Array.from(document.querySelectorAll<HTMLMediaElement>("video[src],audio[src],video source[src],audio source[src]"))) {
    const u = m.src;
    if (/^https?:/i.test(u) && !seen.has(u)) {
      seen.add(u);
      out.push({ url: u, text: "media" });
    }
  }
  return out;
}

export function setupMenus(native: Native, browserId: string) {
  browser.runtime.onInstalled.addListener(() => {
    browser.contextMenus.removeAll(() => {
      browser.contextMenus.create({ id: ONE, title: "Download with Buddy", contexts: ["link", "image", "video", "audio"] });
      browser.contextMenus.create({ id: ALL, title: "Download all links with Buddy", contexts: ["page"] });
    });
  });

  browser.contextMenus.onClicked.addListener(async (info, tab) => {
    const incognito = !!tab?.incognito;
    const referrer = info.pageUrl ?? tab?.url;
    if (info.menuItemId === ONE) {
      const url = info.linkUrl || info.srcUrl;
      if (!url) return;
      const ctx = await contextFor(url, { referrer, incognito, browserId });
      await native.request("add", ctx, 15_000); // the app may need to start first
    } else if (info.menuItemId === ALL && tab?.id != null) {
      try {
        const [res] = await browser.scripting.executeScript({ target: { tabId: tab.id }, func: collectLinks });
        const links = ((res?.result ?? []) as { url: string; text: string }[]).slice(0, 5000);
        const base = await contextFor(tab.url ?? "", { referrer, incognito, browserId });
        await native.request("add_batch", { links, referrer: tab.url, cookies: base.cookies, userAgent: navigator.userAgent, browser: browserId }, 15_000);
      } catch {
        /* the page can't be scripted (browser pages, extension stores) */
      }
    }
  });
}
