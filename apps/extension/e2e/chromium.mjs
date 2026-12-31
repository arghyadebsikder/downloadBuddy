// End-to-end check of the Chromium build of the extension against the real desktop app.
//   sh scripts/build-release.sh      (repo root)
//   pnpm build                       (here)
//   node e2e/chromium.mjs
// Starts the test server and the release app with throw-away folders, loads the unpacked extension
// into Playwright's Chromium, and clicks real download links.
import { chromium } from "playwright-core";
import fs from "node:fs";
import path from "node:path";
import { Run, SERVER, here, sleep, workspace } from "./common.mjs";

const ws = workspace("chromium", 9223);
const run = new Run(ws);
const { check, sha, fileSha, until, appPids, kill } = run;
const extDir = path.join(here, "..", ".output", "chrome-mv3");
const EXT_ID = JSON.parse(fs.readFileSync(path.join(here, "..", "dev-key.json"), "utf8")).id;

// Any Playwright Chromium on this machine will do (CHROMIUM_PATH overrides).
function chromiumPath() {
  if (process.env.CHROMIUM_PATH) return process.env.CHROMIUM_PATH;
  const base = path.join(process.env.LOCALAPPDATA ?? "", "ms-playwright");
  const dirs = fs.readdirSync(base).filter((d) => /^chromium-\d+$/.test(d) && fs.existsSync(path.join(base, d, "chrome-win64", "chrome.exe")));
  return path.join(base, dirs.sort().pop(), "chrome-win64", "chrome.exe");
}

async function main() {
  await run.startServer();
  await run.registerThenStop("chromium.json");

  // --- the app is not running now: the extension must say so, and downloads stay with the browser
  const ctx = await chromium.launchPersistentContext(ws.profile, {
    executablePath: chromiumPath(),
    headless: true,
    env: ws.env,
    acceptDownloads: true,
    args: [`--disable-extensions-except=${extDir}`, `--load-extension=${extDir}`],
  });
  const sw = ctx.serviceWorkers()[0] ?? (await ctx.waitForEvent("serviceworker", { timeout: 20000 }));
  if (process.env.DEBUG_SW) sw.on("console", (m) => console.log("  [sw]", m.text()));
  check(sw.url().includes(EXT_ID), `extension loaded with the fixed id ${EXT_ID}`);
  // These checks drive the browser itself, so turn the download window off (it has its own unit tests).
  await sw.evaluate(() => chrome.storage.local.get("settings").then((o) => chrome.storage.local.set({ settings: { ...(o.settings ?? {}), askBeforeDownload: false } })));
  const ui = await ctx.newPage();
  const state = async () => { await ui.goto(`chrome-extension://${EXT_ID}/options.html`); await ui.waitForSelector('[data-testid="conn"]'); return ui.getAttribute('[data-testid="conn"]', "data-state"); };
  await until(async () => (await state()) === "app-not-running", 20000, "app-not-running").catch(() => {});
  const s0 = await state();
  check(s0 === "app-not-running", `app stopped: extension says app-not-running (got ${s0})`);

  const page = await ctx.newPage();
  await page.goto(`${SERVER}/page`);
  const link = (id, href) => page.evaluate(([i, h]) => { const a = document.createElement("a"); a.id = i; a.href = h; a.textContent = i; document.body.append(a); }, [id, href]);

  await link("fb", `${SERVER}/file/3000000?seed=21&throttle=3m&disposition=fallback.zip`);
  const [d0] = await Promise.all([page.waitForEvent("download", { timeout: 25000 }), page.click("#fb")]);
  check(fileSha(await d0.path()) === sha(3000000, 21), "app stopped: the browser downloaded the file itself, intact");

  // --- start the app
  await run.startApp();
  await until(async () => (await state()) === "connected", 30000, "connected");
  check(true, "app started: extension connected");
  const cdp = await chromium.connectOverCDP("http://127.0.0.1:9223");
  const app = cdp.contexts()[0].pages()[0];
  await app.evaluate(() => localStorage.removeItem("lastDir")); // left by earlier runs

  // a big file is taken over by the app; the browser's own download disappears
  await link("big", `${SERVER}/file/50000000?seed=31&throttle=20m&disposition=big.bin`);
  await page.click("#big");
  await until(() => fs.existsSync(path.join(ws.dl, "big.bin")) && !fs.existsSync(path.join(ws.dl, "big.bin.buddypart")), 60000, "big.bin finished");
  check(fileSha(path.join(ws.dl, "big.bin")) === sha(50000000, 31), "50 MB link: finished in the app's folder, SHA-256 matches");
  const left = await ui.evaluate(async () => (await chrome.downloads.search({})).filter((d) => d.url.includes("seed=31")).length);
  check(left === 0, "50 MB link: no entry left in the browser's download list");
  check((await app.locator(".row", { hasText: "fallback.zip" }).count()) === 0, "the browser-handled file did not also end up in the app");
  const src = await app.locator(".row", { hasText: "big.bin" }).first().locator('[title^="Captured from"]').getAttribute("title");
  check(/Captured from Chrome/.test(src ?? ""), `app row shows its source (${src})`);

  // login-protected link: the browser's cookies are used
  await ctx.addCookies([{ name: "session", value: "ok", url: SERVER }]);
  await link("sec", `${SERVER}/secret/4000000?seed=41&disposition=private.zip`);
  await page.click("#sec");
  await until(() => fs.existsSync(path.join(ws.dl, "private.zip")), 30000, "private.zip");
  check(fileSha(path.join(ws.dl, "private.zip")) === sha(4000000, 41), "login-protected link: downloaded with the browser's cookies, SHA-256 matches");

  // small file that is not on the list: the browser handles it
  await link("small", `${SERVER}/file/20000?seed=51&disposition=note.dat`);
  const [d1] = await Promise.all([page.waitForEvent("download", { timeout: 20000 }), page.click("#small")]);
  check(fileSha(await d1.path()) === sha(20000, 51) && !fs.existsSync(path.join(ws.dl, "note.dat")), "small unlisted file: left to the browser");

  // an HTML page is just navigation
  await link("html", `${SERVER}/page`);
  await page.click("#html");
  await sleep(500);
  check(page.url().endsWith("/page"), "HTML page link: normal navigation, not captured");

  // the pause switch in the popup
  await ui.goto(`chrome-extension://${EXT_ID}/popup.html`);
  await ui.waitForSelector("text=Catch downloads from this browser");
  await ui.click('input[role="switch"]');
  await ui.waitForSelector("text=Paused, resumes in");
  await page.goto(`${SERVER}/page`);
  await link("p", `${SERVER}/file/2000000?seed=61&disposition=paused.zip`);
  const [d2] = await Promise.all([page.waitForEvent("download", { timeout: 20000 }), page.click("#p")]);
  check(fileSha(await d2.path()) === sha(2000000, 61) && !fs.existsSync(path.join(ws.dl, "paused.zip")), "capture paused in the popup: the browser downloads it");
  await ui.click('input[role="switch"]');
  await ui.waitForSelector("text=Paused, resumes in", { state: "detached" });

  // Settings > Browser shows the extension as ready
  await app.click('button[aria-label^="Settings"]');
  await app.getByRole("tab", { name: "Browser" }).click();
  await app.waitForSelector(".brow .chip.ok");
  // Chromium identifies itself as "chrome", so that row is the one that turns Ready
  const chrome = (await app.locator(".brow", { hasText: "Google Chrome" }).innerText()).replace(/\n/g, " ");
  check(/Ready/.test(chrome), `Settings > Browser shows the connected browser as Ready (${chrome})`);
  await app.keyboard.press("Escape");

  // "Download with Buddy" (context menu) opens the Add dialog with the browser's sign-in attached
  const origin = `chrome-extension://${EXT_ID}/`;
  const ctxMsg = { userAgent: "E2E/1", incognito: false, browser: "chrome", cookies: "session=ok", referrer: `${SERVER}/page` };
  await run.hostRequest([origin], [{ v: 1, id: "1", type: "add", payload: { ...ctxMsg, url: `${SERVER}/secret/3000000?seed=91&disposition=menu.zip` } }], { ...ws.env });
  await app.waitForSelector('.dialog:has-text("Sent from Chrome")');
  await app.waitForFunction(() => /Resumable/.test(document.querySelector(".dialog")?.textContent ?? ""), null, { timeout: 15000 });
  await app.locator(".dialog button.primary").click();
  await until(() => fs.existsSync(path.join(ws.dl, "menu.zip")) && !fs.existsSync(path.join(ws.dl, "menu.zip.buddypart")), 30000, "menu.zip");
  check(fileSha(path.join(ws.dl, "menu.zip")) === sha(3000000, 91), "context-menu download: Add dialog opened with the cookies, file matches");

  // "Download all links with Buddy" opens the link picker
  const links = [1, 2, 3].map((i) => ({ url: `${SERVER}/file/150000${i}?seed=8${i}&disposition=pick${i}.zip`, text: `Report ${i}.zip` }));
  await run.hostRequest([origin], [{ v: 1, id: "2", type: "add_batch", payload: { ...ctxMsg, links } }], { ...ws.env });
  await app.waitForSelector('.dialog:has-text("Select links to download")');
  await app.fill('input[aria-label="Filter links"]', "Report 1");
  await app.getByLabel(/Select all matching/).check();
  await app.getByRole("button", { name: "Download 1 file" }).click();
  await until(() => fs.existsSync(path.join(ws.dl, "pick1.zip")) && !fs.existsSync(path.join(ws.dl, "pick1.zip.buddypart")), 30000, "pick1.zip");
  check(fileSha(path.join(ws.dl, "pick1.zip")) === sha(1500001, 81) && !fs.existsSync(path.join(ws.dl, "pick2.zip")), "download-all-links: only the ticked link was downloaded");

  // the app quits: the next link goes back to the browser
  const appPid = appPids().filter((p) => run.pids.includes(p)).pop();
  await cdp.close();
  kill(appPid);
  await until(async () => (await state()) === "app-not-running", 30000, "app-not-running after quit");
  await page.goto(`${SERVER}/page`);
  await link("again", `${SERVER}/file/2500000?seed=71&disposition=again.zip`);
  const [d3] = await Promise.all([page.waitForEvent("download", { timeout: 25000 }), page.click("#again")]);
  check(fileSha(await d3.path()) === sha(2500000, 71), "app quit: the browser downloads normally again");
  await ctx.close();

  await run.checkHostLaunchesApp(`chrome-extension://${EXT_ID}/`);
}

try {
  await main();
} catch (e) {
  run.failures++;
  console.log("FAIL  " + (e.stack ?? e));
} finally {
  run.finish();
}
