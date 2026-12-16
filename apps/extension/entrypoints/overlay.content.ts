import { browser } from "wxt/browser";
import { collectHrefs } from "@/lib/hrefs";
import { intentLink, MOBILE } from "@/lib/protocol";

/** A "Download" button that appears on a playing video when the mouse is over it. */
export default defineContentScript({
  matches: ["<all_urls>"],
  allFrames: true,
  runAt: "document_idle",
  main() {
    let enabled = true;
    void browser.storage.local.get("settings").then((r) => (enabled = (r.settings as { showOverlay?: boolean } | undefined)?.showOverlay !== false));
    browser.storage.onChanged.addListener((c) => {
      if (c.settings) enabled = (c.settings.newValue as { showOverlay?: boolean } | undefined)?.showOverlay !== false;
    });

    const host = document.createElement("div");
    host.style.cssText = "all:initial;position:fixed;z-index:2147483647;display:none";
    const root = host.attachShadow({ mode: "open" });
    const pill = document.createElement("button");
    pill.textContent = "⬇ Download";
    pill.style.cssText = "all:initial;font:600 13px system-ui,sans-serif;color:#fff;background:#2563eb;padding:6px 12px;border-radius:999px;cursor:pointer;box-shadow:0 2px 8px rgba(0,0,0,.4)";
    root.append(pill);
    let hideTimer = 0;
    let fallback = ""; // mobile: the app couldn't be reached, so the next tap opens it
    let current: HTMLVideoElement | null = null;
    const show = (v: HTMLVideoElement) => {
      current = v;
      const r = v.getBoundingClientRect();
      host.style.left = `${Math.max(4, Math.min(innerWidth - 120, r.right - 120))}px`;
      host.style.top = `${Math.max(4, r.top + 8)}px`;
      host.style.display = "block";
      clearTimeout(hideTimer);
      hideTimer = window.setTimeout(() => (host.style.display = "none"), 2500);
    };
    pill.addEventListener("mouseenter", () => clearTimeout(hideTimer));
    pill.addEventListener("mouseleave", () => (hideTimer = window.setTimeout(() => (host.style.display = "none"), 800)));
    pill.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      if (fallback) {
        location.href = fallback;
        fallback = "";
        pill.textContent = "⬇ Download";
        return;
      }
      pill.textContent = "Sending…";
      // The links around the video tell the app which video it is when the page is a feed.
      const hrefs = window === window.top ? collectHrefs(current) : [];
      void browser.runtime.sendMessage({ type: "grab", pageUrl: location.href, title: document.title, hrefs }).then((r: { ok?: boolean; label?: string } | boolean) => {
        const ok = typeof r === "object" ? !!r?.ok : !!r;
        if (MOBILE && !ok) {
          fallback = intentLink(location.href);
          pill.textContent = "Open in app";
          return;
        }
        pill.textContent = ok ? `✓ ${(typeof r === "object" && r?.label) || "Sent"}` : "Couldn't send";
        setTimeout(() => ((pill.textContent = "⬇ Download"), (host.style.display = "none")), 2200);
      });
    });

    const videoAt = (x: number, y: number) => document.elementsFromPoint(x, y).find((el): el is HTMLVideoElement => el instanceof HTMLVideoElement);
    const reveal = (v: HTMLVideoElement) => {
      const r = v.getBoundingClientRect();
      if (r.width < 200 || r.height < 120) return;
      if (!host.isConnected) document.documentElement.append(host);
      show(v);
    };
    if (MOBILE) {
      // Touch screens have no mouse to move over the video.
      document.addEventListener("play", (e) => enabled && e.target instanceof HTMLVideoElement && reveal(e.target), true);
      document.addEventListener(
        "touchstart",
        (e) => {
          const v = enabled && videoAt(e.touches[0].clientX, e.touches[0].clientY);
          if (v) reveal(v);
        },
        { passive: true },
      );
    }

    let last = 0;
    document.addEventListener(
      "mousemove",
      (e) => {
        if (!enabled || Date.now() - last < 150) return;
        last = Date.now();
        const v = videoAt(e.clientX, e.clientY);
        if (v) reveal(v);
      },
      { passive: true },
    );
  },
});
