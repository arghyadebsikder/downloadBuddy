// A real update of the installed app on Windows: install one version, offer it the next, press
// "Update and restart" and check what comes back. It installs and uninstalls Download Buddy and
// uses its normal data folder, so run it only on a throw-away machine (the "update" job in CI).
//   node e2e/update.mjs <folder with old-setup.exe, new-setup.exe and new-setup.exe.sig>
// Both installers are built with a throw-away key that looks at http://127.0.0.1:8765/latest.json.
import { chromium } from "playwright-core";
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { Run, SERVER, root, sleep } from "./common.mjs";

if (!process.env.CI) throw new Error("This installs Download Buddy over your own: it only runs in CI.");

const files = path.resolve(process.argv[2]);
const run = new Run({});
const { check, sha, fileSha, until, appPids, kill } = run;
const installDir = path.join(process.env.LOCALAPPDATA, "Download Buddy");
const app = path.join(installDir, "download-buddy.exe");
const data = path.join(process.env.APPDATA, "DownloadBuddy");
const downloads = path.join(root, "work", "update-downloads");
const [OLD, NEW] = ["1.0.0", "1.0.1"];

// What the release page would say. The test changes it as it goes.
let announced = "";
const announce = (version) => {
  const signature = fs.readFileSync(path.join(files, "new-setup.exe.sig"), "utf8").trim();
  announced = JSON.stringify({ version, platforms: { "windows-x86_64": { url: "http://127.0.0.1:8765/new-setup.exe", signature } } });
};
const releases = http.createServer((req, res) => {
  if (req.url === "/latest.json") return res.end(announced);
  if (req.url === "/new-setup.exe") {
    const file = path.join(files, "new-setup.exe");
    res.setHeader("content-length", fs.statSync(file).size);
    return fs.createReadStream(file).pipe(res);
  }
  res.statusCode = 404;
  res.end();
});

let browser;
/** The app's window, through WebView2's debugging port. */
async function windowOfApp() {
  return until(async () => {
    try {
      browser = await chromium.connectOverCDP("http://127.0.0.1:9223");
      for (const page of browser.contexts()[0].pages()) {
        if (await page.locator(".app").count()) return page;
      }
      await browser.close();
    } catch {}
    await sleep(500);
    return null;
  }, 90000, "the app's window");
}
const invoke = (page, command, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [command, args]);

async function main() {
  fs.mkdirSync(downloads, { recursive: true });
  fs.mkdirSync(data, { recursive: true });
  fs.writeFileSync(path.join(data, "settings.json"), JSON.stringify({ settingsVersion: 3, downloadDir: downloads, categoryFolders: false, askBeforeDownload: false, showFinishedWindow: false, startWithSystem: false, checkUpdates: true }));
  await run.startServer();
  await new Promise((r) => releases.listen(8765, "127.0.0.1", r));

  execFileSync(path.join(files, "old-setup.exe"), ["/S"]);
  check(fs.existsSync(app), `version ${OLD} installed`);

  // A newer number with another file's signature must never be installed.
  announce("1.0.2");
  spawn(app, [], { stdio: "ignore", detached: true }).unref();
  let page = await windowOfApp();
  check((await invoke(page, "plugin:app|version")) === OLD, `version ${OLD} is running`);
  await page.getByText("Download Buddy 1.0.2 is ready").waitFor({ timeout: 30000 });
  check(true, "the app found the new version by itself");
  await page.getByText("Update and restart").click();
  await page.getByText("Couldn't update").waitFor({ timeout: 120000 });
  console.log(`      ${await page.locator(".update-bar").innerText()}`);
  check((await invoke(page, "plugin:app|version")) === OLD && appPids().length === 1, "a signature for another version is refused, and the app carries on");

  // The real one, with a download in progress.
  announce(NEW);
  await page.reload();
  await page.getByText(`Download Buddy ${NEW} is ready`).waitFor({ timeout: 30000 });
  const size = 60_000_000;
  const id = await invoke(page, "add_download", { req: { url: `${SERVER}/file/${size}?seed=7&throttle=2m&disposition=long.bin`, start: true } });
  const find = async (p) => (await invoke(p, "list_downloads")).find((d) => d.id === id);
  await until(async () => (await find(page))?.downloaded > 5_000_000, 60000, "the download to get going");
  const before = appPids();
  await page.getByText("Update and restart").click();

  await until(() => before.every((p) => !appPids().includes(p)), 240000, "the old app to close");
  check(true, "the old app closed for the installer");
  await browser.close().catch(() => {});
  await until(() => appPids().length > 0, 240000, "the new app to start");
  check(true, "the installer started the app again");

  page = await windowOfApp();
  const version = await invoke(page, "plugin:app|version");
  check(version === NEW, `version ${NEW} is running (got ${version})`);
  check(await invoke(page, "plugin:window|is_visible", { label: "main" }), "its window is showing");
  const resumed = await find(page);
  check(resumed && resumed.downloaded > 4_000_000, `the download carried on from where it was (${resumed?.state}, ${resumed?.downloaded} bytes)`);
  await until(async () => (await find(page))?.state === "completed", 120000, "the download to finish");
  check(fileSha(path.join(downloads, "long.bin")) === sha(size, 7), "and finished intact");
  check(!fs.existsSync(path.join(data, ".show-after-update")), "nothing is left over from the update");
}

main()
  .catch((e) => check(false, e.message.split("\n")[0]))
  .finally(async () => {
    await browser?.close().catch(() => {});
    releases.close();
    appPids().forEach(kill);
    try {
      execFileSync(path.join(installDir, "uninstall.exe"), ["/S"]);
    } catch {}
    run.finish();
  });
