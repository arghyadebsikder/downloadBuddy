import { defineConfig } from "wxt";
import { readFileSync } from "node:fs";

// A fixed key gives the unpacked Chrome/Edge build a stable ID, which the native host manifest allows.
const devKey = JSON.parse(readFileSync(new URL("./dev-key.json", import.meta.url), "utf8")).key as string;

export default defineConfig({
  modules: ["@wxt-dev/module-react"],
  manifest: ({ browser }) => ({
    name: "Download Buddy",
    description: "Sends your browser's downloads to Download Buddy so they finish faster and resume when they fail.",
    // Android browsers have no context menus or native messaging (the mobile build talks HTTP to the app).
    // "downloads.ui" lets us hide Chrome's own download bubble while Download Buddy takes over (Chrome and Edge only).
    permissions: [
      "downloads",
      "cookies",
      "storage",
      "scripting",
      "tabs",
      "webRequest",
      ...(browser === "mobile" ? [] : ["contextMenus", "nativeMessaging"]),
      ...(browser === "firefox" || browser === "mobile" ? [] : ["downloads.ui"]),
    ],
    host_permissions: ["<all_urls>"],
    // The toolbar button. The icons themselves are in public/icon/.
    action: { default_icon: { 16: "icon/16.png", 32: "icon/32.png" } },
    ...(browser === "firefox"
      ? {
          browser_specific_settings: {
            gecko: {
              id: "extension@downloadbuddy.app",
              strict_min_version: "128.0",
              // Mozilla requires this to sign an extension. The link, its cookies and the page it
              // came from go to the desktop app on the same computer (see PRIVACY.md).
              data_collection_permissions: { required: ["authenticationInfo", "browsingActivity", "websiteContent"] },
            },
          },
        }
      : { key: devKey }),
  }),
});
