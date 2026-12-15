// End-to-end check of the Firefox build against the real desktop app.
//   sh scripts/build-release.sh   (repo root)   and   pnpm build:firefox   (here)
//   node e2e/firefox.mjs
// Drives the installed Firefox through Marionette (its built-in remote control), installs the
// extension temporarily, and clicks real download links.
import { chromium } from "playwright-core";
import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { Run, SERVER, here, sleep, workspace } from "./common.mjs";

const ws = workspace("firefox", 9224);
const run = new Run(ws);
const { check, sha, fileSha, until, appPids, kill } = run;
const extDir = path.join(here, "..", ".output", "firefox-mv3");
const FIREFOX = process.env.FIREFOX_PATH ?? "C:\\Program Files\\Mozilla Firefox\\firefox.exe";
const PORT = 2829;

/** Minimal Marionette client: `<length>:<json>` frames, commands are [0, id, name, params]. */
function marionette() {
  return new Promise((resolve, reject) => {
    const s = net.connect(PORT, "127.0.0.1");
    let buf = Buffer.alloc(0);
    let id = 0;
    const waiting = new Map();
    s.on("error", reject);
    s.on("data", (d) => {
      buf = Buffer.concat([buf, d]);
      for (;;) {
        const colon = buf.indexOf(":");
        if (colon < 0) return;
        const n = +buf.subarray(0, colon).toString();
        if (buf.length < colon + 1 + n) return;
        const msg = JSON.parse(buf.subarray(colon + 1, colon + 1 + n).toString("utf8"));
        buf = buf.subarray(colon + 1 + n);
        if (Array.isArray(msg) && msg[0] === 1) {
          const w = waiting.get(msg[1]);
          waiting.delete(msg[1]);
          msg[2] ? w.reject(new Error(`${msg[2].error}: ${msg[2].message}`)) : w.resolve(msg[3]);
        } else if (!Array.isArray(msg)) {
          resolve({
            send: (name, params = {}) => new Promise((res, rej) => {
              const body = JSON.stringify([0, ++id, name, params]);
              waiting.set(id, { resolve: res, reject: rej });
              s.write(`${Buffer.byteLength(body)}:${body}`);
            }),
            close: () => s.destroy(),
          });
        }
      }
    });
  });
}

async function main() {
  await run.startServer();
  await run.registerThenStop("firefox.json");

  fs.writeFileSync(path.join(ws.profile, "user.js"), [
    `user_pref("marionette.port", ${PORT});`,
    `user_pref("browser.download.folderList", 2);`,
    `user_pref("browser.download.dir", ${JSON.stringify(ws["browser-dl"])});`,
    `user_pref("browser.download.useDownloadDir", true);`,
    `user_pref("browser.helperApps.neverAsk.saveToDisk", "application/zip,application/octet-stream");`,
    `user_pref("browser.shell.checkDefaultBrowser", false);`,
    `user_pref("extensions.webextensions.uuids", ${JSON.stringify(JSON.stringify({ "extension@downloadbuddy.app": "6b1f3c50-2d4e-4a7b-9c11-0a1b2c3d4e5f" }))});`,
  ].join("\n"));
  const ff = spawn(FIREFOX, ["-marionette", "-headless", "-no-remote", "-profile", ws.profile, "about:blank"], { env: ws.env, stdio: "ignore" });
  run.pids.push(ff.pid);
  const m = await until(() => marionette().catch(() => null), 40000, "marionette");
  await m.send("WebDriver:NewSession", { capabilities: {} });
  if (!process.env.NO_EXT) await m.send("Addon:Install", { path: extDir, temporary: true });
  check(true, "extension installed in Firefox (temporary add-on)");
  const nav = (url) => m.send("WebDriver:Navigate", { url });
  const click = (id, href) => m.send("WebDriver:ExecuteScript", { script: "const a=document.createElement('a');a.id=arguments[0];a.href=arguments[1];a.textContent=arguments[0];document.body.append(a);a.click();", args: [id, href] });
  // Firefox makes an empty file with the final name first and writes to *.part: wait for the real size.
  const doneInBrowserDir = (name, size) => () => {
    const p = path.join(ws["browser-dl"], name);
    return fs.existsSync(p) && fs.statSync(p).size === size && !fs.readdirSync(ws["browser-dl"]).some((f) => f.endsWith(".part"));
  };
  const inBrowserDir = (name) => fs.existsSync(path.join(ws["browser-dl"], name));
  await nav(`${SERVER}/page`);

  // the app is not running: Firefox keeps the download
  await click("fb", `${SERVER}/file/3000000?seed=21&throttle=3m&disposition=fallback.zip`);
  await until(doneInBrowserDir("fallback.zip", 3000000), 40000, "fallback.zip in Firefox's folder").catch((e) => {
    console.log("  Firefox folder:", fs.readdirSync(ws["browser-dl"]), "profile has downloads.json:", fs.existsSync(path.join(ws.profile, "downloads.json")));
    throw e;
  });
  check(fileSha(path.join(ws["browser-dl"], "fallback.zip")) === sha(3000000, 21), "app stopped: Firefox downloaded the file itself, intact");

  // start the app; the extension finds it by itself
  await run.startApp();
  const cdp = await until(() => chromium.connectOverCDP("http://127.0.0.1:9224").catch(() => null), 30000, "app webview");
  const app = await until(() => cdp.contexts()[0]?.pages()[0], 15000, "app page");
  await app.waitForSelector(".row, button[aria-label^=\"Settings\"]");
  const ready = async () => {
    await app.click('button[aria-label^="Settings"]');
    await app.getByRole("tab", { name: "Browser" }).click();
    await app.waitForSelector(".browsers .brow");
    const t = await app.locator(".brow", { hasText: "Firefox" }).innerText();
    await app.keyboard.press("Escape");
    await app.waitForSelector(".dialog", { state: "detached" });
    return /Ready/.test(t);
  };
  await until(ready, 45000, "Firefox Ready in Settings > Browser");
  check(true, "app started: Settings > Browser shows Firefox as Ready");

  await click("big", `${SERVER}/file/50000000?seed=31&throttle=20m&disposition=big.bin`);
  await until(() => fs.existsSync(path.join(ws.dl, "big.bin")) && !fs.existsSync(path.join(ws.dl, "big.bin.buddypart")), 60000, "big.bin finished");
  check(fileSha(path.join(ws.dl, "big.bin")) === sha(50000000, 31), "50 MB link: finished in the app's folder, SHA-256 matches");
  await sleep(1000);
  check(!fs.readdirSync(ws["browser-dl"]).some((f) => f.startsWith("big")), "50 MB link: nothing left in Firefox's own download folder");
  const src = await app.locator(".row", { hasText: "big.bin" }).first().locator('[title^="Captured from"]').getAttribute("title");
  check(/Captured from Firefox/.test(src ?? ""), `app row shows its source (${src})`);

  await m.send("WebDriver:AddCookie", { cookie: { name: "session", value: "ok", path: "/", domain: "127.0.0.1" } });
  await click("sec", `${SERVER}/secret/4000000?seed=41&disposition=private.zip`);
  await until(() => fs.existsSync(path.join(ws.dl, "private.zip")), 30000, "private.zip");
  check(fileSha(path.join(ws.dl, "private.zip")) === sha(4000000, 41), "login-protected link: downloaded with Firefox's cookies, SHA-256 matches");

  // the app quits: Firefox downloads normally again
  await cdp.close();
  kill(appPids().filter((p) => run.pids.includes(p)).pop());
  await sleep(1500);
  await click("again", `${SERVER}/file/2500000?seed=71&disposition=again.zip`);
  await until(doneInBrowserDir("again.zip", 2500000), 40000, "again.zip in Firefox's folder");
  check(fileSha(path.join(ws["browser-dl"], "again.zip")) === sha(2500000, 71), "app quit: Firefox downloads normally again");

  await run.checkHostLaunchesApp("extension@downloadbuddy.app");
  await m.send("Marionette:Quit").catch(() => {});
}

try {
  await main();
} catch (e) {
  run.failures++;
  console.log("FAIL  " + (e.stack ?? e));
} finally {
  run.finish();
}
