import { browser } from "wxt/browser";
import { collectHrefs } from "@/lib/hrefs";
import { intentLink, MOBILE } from "@/lib/protocol";

/** A line icon in the button's text colour, built node by node (the page's HTML rules don't apply). */
function icon(d: string): SVGSVGElement {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  const path = document.createElementNS(ns, "path");
  for (const [k, v] of Object.entries({ viewBox: "0 0 24 24", width: "16", height: "16", fill: "none", stroke: "currentColor", "stroke-width": "2.4", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" })) svg.setAttribute(k, v);
  path.setAttribute("d", d);
  svg.append(path);
  return svg;
}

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
    pill.type = "button";
    // Set on the element, so neither the page's styles nor its content security policy get in the way.
    // The system's font: loading ours here would add it to someone else's page.
    pill.style.cssText = `all:initial;display:inline-flex;align-items:center;gap:8px;box-sizing:border-box;min-height:${MOBILE ? 44 : 36}px;padding:0 14px;border-radius:10px;font:600 13px/1.4 'Segoe UI',system-ui,sans-serif;color:#fff;background:#1557ff;white-space:nowrap;cursor:pointer;box-shadow:0 2px 10px rgba(0,0,0,.45)`;
    const ring = document.createElement("style");
    ring.textContent = "button:focus-visible{outline:2px solid #fff!important;outline-offset:-4px!important}";
    const label = (text: string, path: string | null = "M12 4v11M7 10.5l5 5 5-5M5 20h14") => pill.replaceChildren(...(path ? [icon(path)] : []), document.createTextNode(text));
    label("Download");
    root.append(ring, pill);
    let hideTimer = 0;
    let fallback = ""; // mobile: the app couldn't be reached, so the next tap opens it
    let current: HTMLVideoElement | null = null;
    const show = (v: HTMLVideoElement) => {
      current = v;
      const r = v.getBoundingClientRect();
      // Held by its right edge, so a longer label grows into the picture, not off the screen.
      host.style.right = `${Math.max(4, Math.min(document.documentElement.clientWidth - 130, document.documentElement.clientWidth - r.right + 8))}px`;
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
        label("Download");
        return;
      }
      label("Sending…", null);
      // The links around the video tell the app which video it is when the page is a feed.
      const hrefs = window === window.top ? collectHrefs(current) : [];
      void browser.runtime.sendMessage({ type: "grab", pageUrl: location.href, title: document.title, hrefs }).then((r: { ok?: boolean; label?: string } | boolean) => {
        const ok = typeof r === "object" ? !!r?.ok : !!r;
        if (MOBILE && !ok) {
          fallback = intentLink(location.href);
          label("Open in app", null);
          return;
        }
        if (ok) label((typeof r === "object" && r?.label) || "Sent", "M5 12.5l4.5 4.5L19 7.5");
        else label("Couldn't send", null);
        setTimeout(() => (label("Download"), (host.style.display = "none")), 2200);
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
