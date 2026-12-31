import { saveSettings } from "./settings";
import type { App } from "./protocol";

/**
 * "Don't ask again" in a download window. The switch lives in Download Buddy's Settings (the browser
 * follows it), so the app is told as well: the person can turn the windows back on there.
 */
export async function turnOffAsking(native: App) {
  await saveSettings({ askBeforeDownload: false });
  void native.request("set_pref", { askBeforeDownload: false }, 4000);
}
