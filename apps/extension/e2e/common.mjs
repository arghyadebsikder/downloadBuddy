// Shared pieces of the browser end-to-end checks: throw-away folders, the test server, the release
// app, and a minimal native-messaging client. Everything here only touches folders under work/.
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const here = path.dirname(fileURLToPath(import.meta.url));
export const root = path.resolve(here, "../../..");
export const exe = (n) => path.join(root, "target", "release", process.platform === "win32" ? `${n}.exe` : n);
export const SERVER = "http://127.0.0.1:8098";
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Fresh folders under work/e2e-<name>; returns paths and the environment browsers/hosts must share. */
export function workspace(name, cdpPort) {
  const work = path.join(root, "work", `e2e-${name}`);
  const dirs = Object.fromEntries(["data", "dl", "profile", "browser-dl"].map((d) => [d, path.join(work, d)]));
  fs.rmSync(work, { recursive: true, force: true });
  Object.values(dirs).forEach((d) => fs.mkdirSync(d, { recursive: true }));
  fs.writeFileSync(path.join(dirs.data, "settings.json"), JSON.stringify({ downloadDir: dirs.dl, closeToTray: false, categoryFolders: false, startWithSystem: false, settingsVersion: 3, askBeforeDownload: false, showFinishedWindow: false }));
  const env = { ...process.env, BUDDY_DATA_DIR: dirs.data, BUDDY_REGISTER_ALL: "1", BUDDY_NO_LAUNCH: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${cdpPort}` };
  return { ...dirs, work, env };
}

export class Run {
  pids = [];
  failures = 0;
  constructor(ws) {
    this.ws = ws;
  }
  check = (ok, what) => {
    console.log(`${ok ? "PASS" : "FAIL"}  ${what}`);
    if (!ok) this.failures++;
  };
  sha = (size, seed) => execFileSync(exe("test-server"), ["sha256", String(size), String(seed)]).toString().trim();
  fileSha = (p) => createHash("sha256").update(fs.readFileSync(p)).digest("hex");
  appPids = () => execFileSync("tasklist", ["/FI", "IMAGENAME eq download-buddy.exe", "/FO", "CSV", "/NH"]).toString().split("\n").filter((l) => l.includes("download-buddy")).map((l) => +l.split(",")[1].replace(/"/g, ""));
  kill = (pid) => { try { execFileSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" }); } catch {} };

  async until(fn, ms, what) {
    const end = Date.now() + ms;
    for (;;) {
      const v = await fn();
      if (v) return v;
      if (Date.now() > end) throw new Error(`timed out: ${what}`);
      await sleep(250);
    }
  }

  async startServer() {
    const srv = spawn(exe("test-server"), ["8098"], { stdio: "ignore" });
    this.pids.push(srv.pid);
    await this.until(() => new Promise((r) => { const s = net.connect(8098, "127.0.0.1", () => { s.destroy(); r(true); }); s.on("error", () => r(false)); }), 10000, "test server");
  }

  startApp() {
    const before = new Set(this.appPids());
    const p = spawn(exe("download-buddy"), ["--background"], { env: this.ws.env, stdio: "ignore", detached: true });
    p.unref();
    this.pids.push(p.pid);
    return this.until(() => fs.existsSync(path.join(this.ws.data, "ipc.json")) && this.appPids().find((x) => !before.has(x)), 20000, "app start").then((pid) => { this.pids.push(pid); return pid; });
  }

  /** The first run of the app registers the native host with the browsers; then it quits. */
  async registerThenStop(manifest) {
    const first = await this.startApp();
    await this.until(() => fs.existsSync(path.join(this.ws.data, "native-messaging", manifest)), 15000, "host manifest");
    this.check(true, "app first run wrote the native messaging manifest");
    this.kill(first);
    await this.until(() => !this.appPids().includes(first), 10000, "app exit");
  }

  /** Talks to buddy-host exactly like a browser does. */
  hostRequest(args, msgs, env2) {
    return new Promise((resolve, reject) => {
      const h = spawn(exe("buddy-host"), args, { env: env2 });
      const got = [];
      let buf = Buffer.alloc(0);
      h.stdout.on("data", (d) => {
        buf = Buffer.concat([buf, d]);
        while (buf.length >= 4 && buf.length >= 4 + buf.readUInt32LE(0)) {
          got.push(JSON.parse(buf.subarray(4, 4 + buf.readUInt32LE(0))));
          buf = buf.subarray(4 + buf.readUInt32LE(0));
        }
      });
      for (const m of msgs) {
        const j = Buffer.from(JSON.stringify(m));
        const len = Buffer.alloc(4);
        len.writeUInt32LE(j.length);
        h.stdin.write(Buffer.concat([len, j]));
      }
      const t = setTimeout(() => { h.kill(); reject(new Error("host did not answer")); }, 25000);
      const poll = setInterval(() => {
        if (got.filter((g) => g.re).length >= msgs.length) { clearInterval(poll); clearTimeout(t); h.kill(); resolve(got); }
      }, 100);
    });
  }

  /** The host starts the app by itself when asked (open_app). */
  async checkHostLaunchesApp(origin) {
    const before = this.appPids().length;
    const env = { ...this.ws.env, BUDDY_APP: exe("download-buddy") };
    delete env.BUDDY_NO_LAUNCH;
    const replies = await this.hostRequest([origin], [{ v: 1, id: "a", type: "open_app", payload: {} }, { v: 1, id: "b", type: "get_status", payload: {} }], env);
    const open = replies.find((r) => r.re === "a");
    const stat = replies.find((r) => r.re === "b");
    this.check(open?.ok === true && stat?.ok === true && Array.isArray(stat.payload.active), "buddy-host started the app on open_app and relayed get_status");
    this.appPids().filter((p) => !this.pids.includes(p)).forEach((p) => this.pids.push(p));
    this.check(this.appPids().length > before, "the app is running again after open_app");
  }

  /** Stops everything this run started and removes the browser registrations it made. */
  finish() {
    for (const p of [...this.pids].reverse()) this.kill(p);
    for (const k of ["Google\\Chrome", "Microsoft\\Edge", "BraveSoftware\\Brave-Browser", "Chromium", "Mozilla"]) {
      try { execFileSync("reg", ["delete", `HKCU\\Software\\${k}\\NativeMessagingHosts\\com.downloadbuddy.host`, "/f"], { stdio: "ignore" }); } catch {}
    }
    console.log(this.failures ? `\n${this.failures} check(s) failed` : "\nall checks passed");
    process.exit(this.failures ? 1 : 0);
  }
}
