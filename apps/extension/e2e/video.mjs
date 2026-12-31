// End-to-end check of video downloads from a browser: streams the page loads are listed and
// downloaded, the overlay button works, DRM is refused and missing tools are explained.
//   node e2e/video.mjs      (after build-release.sh and `pnpm build`)
import { chromium } from "playwright-core";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { Run, SERVER, here, root, sleep, workspace } from "./common.mjs";

const ws = workspace("video", 9224);
const run = new Run(ws);
const { check, sha, fileSha, until } = run;
const extDir = path.join(here, "..", ".output", "chrome-mv3");
const EXT_ID = JSON.parse(fs.readFileSync(path.join(here, "..", "dev-key.json"), "utf8")).id;

function chromiumPath() {
  if (process.env.CHROMIUM_PATH) return process.env.CHROMIUM_PATH;
  const base = path.join(process.env.LOCALAPPDATA ?? "", "ms-playwright");
  const dirs = fs.readdirSync(base).filter((d) => /^chromium-\d+$/.test(d) && fs.existsSync(path.join(base, d, "chrome-win64", "chrome.exe")));
  return path.join(base, dirs.sort().pop(), "chrome-win64", "chrome.exe");
}

async function main() {
  await run.startServer();
  await run.registerThenStop("chromium.json");
  await run.startApp();
  const ctx = await chromium.launchPersistentContext(ws.profile, {
    executablePath: chromiumPath(), headless: true, env: ws.env, acceptDownloads: true,
    args: [`--disable-extensions-except=${extDir}`, `--load-extension=${extDir}`],
  });
  const sw = ctx.serviceWorkers()[0] ?? (await ctx.waitForEvent("serviceworker", { timeout: 20000 }));
  const ui = await ctx.newPage();
  await until(async () => { await ui.goto(`chrome-extension://${EXT_ID}/options.html`); await ui.waitForSelector('[data-testid="conn"]'); return (await ui.getAttribute('[data-testid="conn"]', "data-state")) === "connected"; }, 30000, "connected");
  check(true, "extension connected to the app");
  const cdp = await chromium.connectOverCDP("http://127.0.0.1:9224");
  const app = cdp.contexts()[0].pages()[0];
  await app.evaluate(() => localStorage.removeItem("lastDir")); // left by earlier runs

  // a page with a video that loads an HLS stream
  const page = await ctx.newPage();
  await page.goto(`${SERVER}/page`);
  await page.evaluate((s) => {
    document.title = "My Clip";
    const v = document.createElement("video");
    v.width = 640; v.height = 360; v.style.cssText = "display:block;margin:40px"; v.controls = true;
    document.body.append(v);
    fetch(`${s}/hls/vod/master.m3u8`);
  }, SERVER);
  await page.bringToFront();
  const tabId = await until(() => sw.evaluate(async () => (await chrome.tabs.query({ url: "http://127.0.0.1/*" }))[0]?.id), 10000, "tab id");
  const badge = await until(async () => (await sw.evaluate((id) => chrome.action.getBadgeText({ tabId: id }), tabId)) === "1" && "1", 10000, "badge").catch(() => "");
  check(badge === "1", `toolbar badge counts the stream the page loaded (${badge || "none"})`);
  const vids = await ui.evaluate(() => chrome.runtime.sendMessage({ type: "getVideos" }));
  check(vids.streams.length === 1 && vids.streams[0].kind === "hls" && vids.streams[0].url.endsWith("/hls/vod/master.m3u8"), "popup lists the HLS stream");

  // the overlay button on the video
  const box = await page.locator("video").boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.move(box.x + box.width / 2 + 5, box.y + box.height / 2 + 5);
  const pill = page.locator("button", { hasText: "Download" });
  await pill.waitFor({ state: "visible", timeout: 10000 });
  check(true, "overlay: a Download button appears over the video");
  await pill.click();
  await app.waitForSelector('.dialog:has-text("Download stream")', { timeout: 40000 });
  check(true, "overlay click: the app opened the stream dialog (page isn't a known site, so the stream was used)");
  await app.waitForSelector("text=360p");
  check((await app.locator('input[name="q"]').count()) === 3, "the dialog offers Best, 720p and 360p");
  await app.getByLabel("360p").check();
  await app.locator(".dialog button.primary").click();
  const out = path.join(ws.dl, "My Clip.ts");
  await until(() => fs.existsSync(out), 40000, "My Clip.ts");
  await sleep(300);
  check(fileSha(out) === sha(720000, 360), "stream saved as one file, content matches the 360p segments (SHA-256)");
  check(!fs.existsSync(path.join(ws.dl, "My Clip.ts.buddyparts")), "work folder cleaned up");

  // popup "Download" for a listed stream; DRM is refused with a lock
  await page.evaluate((s) => fetch(`${s}/hls/drm/master.m3u8`), SERVER);
  await until(async () => (await ui.evaluate(() => chrome.runtime.sendMessage({ type: "getVideos" }))).streams.length === 2, 10000, "second stream");
  await ui.evaluate(() => chrome.runtime.sendMessage({ type: "grabStream", url: new URL("/hls/drm/master.m3u8", "http://127.0.0.1:8098").href }));
  await app.waitForSelector('[data-testid="protected"]', { timeout: 30000 });
  check(true, "DRM stream: the app shows the lock and offers no download");
  await app.keyboard.press("Escape");

  // a page yt-dlp would handle, but the tools are not installed
  await run.hostRequest([`chrome-extension://${EXT_ID}/`], [{ v: 1, id: "1", type: "media_grab", payload: { url: `${SERVER}/page`, userAgent: "E2E", incognito: false, browser: "chrome" } }], { ...ws.env });
  await app.waitForSelector('.dialog:has-text("One-time setup")', { timeout: 30000 });
  await app.locator(".trow").first().waitFor({ timeout: 30000 }).catch(() => {});
  check((await app.locator(".trow").count()) === 3, "page link without yt-dlp: the one-time setup lists the three helper tools");
  await app.keyboard.press("Escape");

  // with the real helper tools (BUDDY_TOOLS_DIR) and local media made with FFmpeg (work/media)
  if (process.env.BUDDY_TOOLS_DIR) {
    fs.cpSync(process.env.BUDDY_TOOLS_DIR, path.join(ws.data, "tools"), { recursive: true });
    const media = path.join(root, "work", "media");
    const srv = http.createServer((q, r) => {
      const f = path.join(media, path.normalize(decodeURIComponent(q.url.split("?")[0])));
      if (!f.startsWith(media) || !fs.existsSync(f)) return r.writeHead(404).end();
      r.writeHead(200, { "content-type": f.endsWith(".html") ? "text/html" : "video/mp4", "content-length": fs.statSync(f).size });
      if (q.method === "HEAD") return r.end();
      fs.createReadStream(f).pipe(r);
    });
    await new Promise((r) => srv.listen(8097, "127.0.0.1", r));
    await run.hostRequest([`chrome-extension://${EXT_ID}/`], [{ v: 1, id: "2", type: "media_grab", payload: { url: "http://127.0.0.1:8097/page.html", userAgent: "E2E", incognito: false, browser: "chrome" } }], { ...ws.env });
    await app.waitForSelector("text=Test clip page", { timeout: 60000 });
    check(true, "real yt-dlp: the dialog shows the page's video");
    await app.locator(".dialog button.primary").click();
    const got = () => fs.readdirSync(ws.dl, { recursive: true }).find((f) => /Test clip page.*\.mp4$/.test(f));
    await until(got, 60000, "media file");
    await sleep(500);
    check(fileSha(path.join(ws.dl, got())) === fileSha(path.join(media, "full.mp4")), "real yt-dlp: the video was saved, identical to the original (SHA-256)");
    srv.close();
  }

  // the overlay can be switched off in the extension's options
  await ui.goto(`chrome-extension://${EXT_ID}/options.html`);
  await ui.getByLabel("Show a Download button on videos").uncheck();
  await sleep(500);
  await page.bringToFront();
  await page.mouse.move(box.x + 20, box.y + 20);
  await page.mouse.move(box.x + 40, box.y + 40);
  await sleep(800);
  check(!(await pill.isVisible()), "overlay switched off in Options: no button on the video");
  await ctx.close();
  await cdp.close();
}

try { await main(); } catch (e) { run.failures++; console.log("FAIL  " + (e.stack ?? e)); } finally { run.finish(); }
