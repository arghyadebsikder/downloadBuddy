import { browser } from "wxt/browser";

/**
 * Chrome shows its own download bubble and animation for every download it starts. While Download
 * Buddy decides (and shows its own window), that is hidden; it comes back when nothing is pending.
 * Needs the "downloads.ui" permission (Chrome and Edge); other browsers simply ignore this.
 */
let hiding = 0;
const setUi = (enabled: boolean) => {
  const f = (browser.downloads as unknown as { setUiOptions?: (o: { enabled: boolean }) => Promise<void> } | undefined)?.setUiOptions;
  return f ? f.call(browser.downloads, { enabled }).catch(() => {}) : Promise.resolve();
};

export function hideBrowserUi() {
  hiding++;
  return hiding === 1 ? setUi(false) : Promise.resolve();
}

export function showBrowserUi() {
  hiding = Math.max(0, hiding - 1);
  return hiding === 0 ? setUi(true) : Promise.resolve();
}

/** A worker that was stopped while the interface was hidden must not leave it hidden. */
export const resetBrowserUi = () => setUi(true);
