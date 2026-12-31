import { browser } from "wxt/browser";
import { contextFor } from "./capture";
import type { App } from "./protocol";
import { isMagnet } from "./rules";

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

/** Runs inside the page: a short message (no notifications permission needed). */
function notice(text: string) {
  const d = document.createElement("div");
  d.textContent = text;
  d.style.cssText = "all:initial;position:fixed;z-index:2147483647;left:50%;bottom:24px;transform:translateX(-50%);box-sizing:border-box;width:max-content;max-width:90vw;font:14px/1.4 'Segoe UI',system-ui,sans-serif;color:#fff;background:#0b1b3a;border:1px solid #20304f;padding:12px 16px;border-radius:12px;box-shadow:0 4px 16px rgba(0,0,0,.3)";
  document.documentElement.append(d);
  setTimeout(() => d.remove(), 5000);
}

export function setupMenus(native: App, browserId: string) {
  if (!browser.contextMenus) return; // mobile browsers have none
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
      const r = await native.request("add", ctx, 15_000); // the app may need to start first
      if (!r.ok && isMagnet(url) && tab?.id != null) {
        const text = "Download Buddy couldn't take this magnet link. Check that the app is running and up to date.";
        await browser.scripting.executeScript({ target: { tabId: tab.id }, func: notice, args: [text] }).catch(() => {});
      }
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
