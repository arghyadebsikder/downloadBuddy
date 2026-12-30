// End-to-end check of torrents in the real desktop app: opened from the command line like a
// double-clicked .torrent file, files picked in the window, downloaded from a local seeder.
//   sh scripts/build-release.sh && cargo build --release -p buddy-core --example seed
//   node e2e/torrent.mjs
import { chromium } from "playwright-core";
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { Run, exe, root, sleep, workspace } from "./common.mjs";

const ws = workspace("torrent", 9225);
const run = new Run(ws);
const { check, fileSha, until } = run;

async function main() {
  const src = path.join(ws.work, "seed", "holiday");
  fs.mkdirSync(src, { recursive: true });
  const bytes = (n, k) => Buffer.from({ length: n }, (_, i) => (i * 31 + k) & 255);
  fs.writeFileSync(path.join(src, "photos.bin"), bytes(3_000_000, 1));
  fs.writeFileSync(path.join(src, "video.bin"), bytes(2_000_000, 2));

  // a tracker that knows one peer: our seeder
  let seedPort = 0;
  const tracker = http.createServer((q, r) => {
    const peer = Buffer.from([127, 0, 0, 1, seedPort >> 8, seedPort & 255]);
    r.end(Buffer.concat([Buffer.from("d8:intervali5e5:peers6:"), peer, Buffer.from("e")]));
  });
  await new Promise((r) => tracker.listen(8096, "127.0.0.1", r));

  const torrent = path.join(ws.work, "holiday.torrent");
  const seeder = spawn(path.join(root, "target", "release", "examples", "seed.exe"), [src, "http://127.0.0.1:8096/announce", torrent], { stdio: ["ignore", "pipe", "inherit"] });
  run.pids.push(seeder.pid);
  seeder.stdout.on("data", (d) => (seedPort ||= +d.toString().trim()));
  await until(() => seedPort > 0, 20000, "seeder");

  fs.writeFileSync(path.join(ws.data, "settings.json"), JSON.stringify({ downloadDir: ws.dl, closeToTray: false, torrentDht: false, torrentRatio: 0, settingsVersion: 3, askBeforeDownload: false, showFinishedWindow: false }));
  await run.startApp();
  const cdp = await until(() => chromium.connectOverCDP("http://127.0.0.1:9225").catch(() => null), 20000, "window");
  const app = await until(() => cdp.contexts()[0]?.pages()[0], 10000, "page");
  await app.evaluate(() => localStorage.removeItem("lastDir")); // left by earlier runs
  await app.waitForSelector('input[aria-label="Download link"]');

  // a second launch with the file is how Windows opens a double-clicked .torrent
  const second = spawn(exe("download-buddy"), [torrent], { env: ws.env, stdio: "ignore" });
  run.pids.push(second.pid);
  await app.waitForSelector('.dialog:has-text("Download torrent")', { timeout: 20000 });
  await app.waitForSelector("text=2 of 2 files", { timeout: 30000 });
  check(true, "opening a .torrent file shows its files in the running app");
  await app.getByLabel("video.bin").uncheck();
  await app.locator("#t-dir").fill(ws.dl); // the window remembers the last folder across runs
  await app.getByText("Start torrent").click();

  const out = path.join(ws.dl, "holiday", "photos.bin");
  await app.waitForSelector('.row[data-state="completed"]', { timeout: 60000 });
  check(fileSha(out) === fileSha(path.join(src, "photos.bin")), "the picked file downloaded from the seeder (SHA-256 matches)");
  const other = path.join(ws.dl, "holiday", "video.bin");
  check(!fs.existsSync(other) || fs.statSync(other).size < 2_000_000, "the unticked file was not downloaded");

  // the scheduler tab saves a rule
  await app.click('button[aria-label^="Settings"]');
  await app.getByRole("tab", { name: "Scheduler" }).click();
  await app.getByText("Add a time rule").click();
  await app.getByRole("button", { name: "Save" }).click();
  await sleep(500);
  const saved = JSON.parse(fs.readFileSync(path.join(ws.data, "settings.json"), "utf8"));
  check(saved.schedules?.length === 1 && saved.schedules[0].start === "01:00", "a time rule is saved in the settings");
  tracker.close();
  await cdp.close();
}

try { await main(); } catch (e) { run.failures++; console.log("FAIL  " + (e.stack ?? e)); } finally { run.finish(); }
