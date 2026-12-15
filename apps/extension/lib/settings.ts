import { browser } from "wxt/browser";
import { DEFAULT_SETTINGS, type Settings } from "./protocol";

const KEY = "settings";
let cache: Settings | null = null;

/** The last settings seen, available without waiting (null until the first load finishes). */
export const cachedSettings = () => cache;

/** Keep the in-memory copy current. */
export function watchSettings() {
  void getSettings();
  browser.storage.onChanged.addListener((changes) => {
    if (changes[KEY]) cache = { ...DEFAULT_SETTINGS, ...(changes[KEY].newValue as Partial<Settings>) };
  });
}

export async function getSettings(): Promise<Settings> {
  const r = await browser.storage.local.get(KEY);
  return (cache = { ...DEFAULT_SETTINGS, ...(r[KEY] as Partial<Settings> | undefined) });
}

export async function saveSettings(patch: Partial<Settings>): Promise<Settings> {
  const next = { ...(await getSettings()), ...patch };
  await browser.storage.local.set({ [KEY]: next });
  return next;
}

/** First run: take the app's suggested capture defaults. After that the user's choices stay. */
export async function adoptDefaults(d: Partial<Settings>) {
  const r = await browser.storage.local.get(KEY);
  if (!r[KEY]) await browser.storage.local.set({ [KEY]: { ...DEFAULT_SETTINGS, ...d } });
}
