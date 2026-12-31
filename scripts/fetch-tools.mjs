// Downloads the helper programs that are packed inside the installers, each checked against the
// SHA-256 its publisher puts next to it.
//   node scripts/fetch-tools.mjs            yt-dlp, FFmpeg and Deno for this computer
//   node scripts/fetch-tools.mjs android    a current yt-dlp for the APK
// Files already there are kept for a day, so rebuilding doesn't download them again.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const win = process.platform === "win32";
const mac = process.platform === "darwin";
const arm = process.arch === "arm64";
const gh = "https://github.com";
const ytdlp = `${gh}/yt-dlp/yt-dlp/releases/latest/download`;

async function get(url) {
  const res = await fetch(url, { headers: { "user-agent": "DownloadBuddy-build" } });
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return res;
}

function fresh(file) {
  return fs.existsSync(file) && Date.now() - fs.statSync(file).mtimeMs < 86_400_000;
}

/** The hash for `name` in a checksum list: "<hash>  <name>", PowerShell's layout, or a lone hash. */
function hashFor(list, name) {
  for (const line of list.split(/\r?\n/)) {
    const [hash, file] = line.trim().split(/\s+/);
    if (/^[0-9a-f]{64}$/i.test(hash ?? "") && file?.replace(/^\*/, "") === name) return hash.toLowerCase();
  }
  const ps = /^Hash\s*:\s*([0-9a-f]{64})\s*$/im.exec(list);
  if (ps) return ps[1].toLowerCase();
  if (/^[0-9a-f]{64}(\s+\S+)?$/i.test(list.trim())) return list.trim().slice(0, 64).toLowerCase();
  throw new Error(`no checksum for ${name}`);
}

async function download(url, sumsUrl, name, to) {
  const want = hashFor(await (await get(sumsUrl)).text(), name);
  const data = Buffer.from(await (await get(url)).arrayBuffer());
  if (createHash("sha256").update(data).digest("hex") !== want) throw new Error(`${name}: checksum mismatch`);
  fs.writeFileSync(to, data);
}

/** Takes the one program out of an archive. */
function extract(archive, exe, dest) {
  const tmp = fs.mkdtempSync(`${archive}-`);
  if (archive.endsWith(".zip") && process.platform === "linux") execFileSync("unzip", ["-q", archive, "-d", tmp]);
  // Windows' own tar reads zips; Git's doesn't.
  else execFileSync(win ? `${process.env.SystemRoot}\\System32\\tar.exe` : "tar", ["-xf", archive, "-C", tmp]);
  const found = fs.readdirSync(tmp, { recursive: true }).find((f) => path.basename(String(f)) === exe);
  if (!found) throw new Error(`${exe} is not in ${archive}`);
  fs.copyFileSync(path.join(tmp, String(found)), dest);
  fs.rmSync(tmp, { recursive: true, force: true });
  fs.rmSync(archive);
}

async function tool(dir, exe, url, sumsUrl, name) {
  const dest = path.join(dir, exe);
  if (fresh(dest)) return;
  console.log(`downloading ${exe}`);
  const file = path.join(dir, name);
  const archive = /\.(zip|tar\.xz)$/.test(name);
  await download(url, sumsUrl, name, archive ? file : dest);
  if (archive) extract(file, exe, dest);
  fs.chmodSync(dest, 0o755);
  fs.utimesSync(dest, new Date(), new Date());
}

async function desktop() {
  const dir = path.join(root, "apps/desktop/src-tauri/binaries/tools");
  fs.mkdirSync(dir, { recursive: true });
  const ext = win ? ".exe" : "";

  const yt = win ? (arm ? "yt-dlp_arm64.exe" : "yt-dlp.exe") : mac ? "yt-dlp_macos" : arm ? "yt-dlp_linux_aarch64" : "yt-dlp_linux";
  await tool(dir, `yt-dlp${ext}`, `${ytdlp}/${yt}`, `${ytdlp}/SHA2-256SUMS`, yt);

  const triple = `${arm ? "aarch64" : "x86_64"}-${win ? "pc-windows-msvc" : mac ? "apple-darwin" : "unknown-linux-gnu"}`;
  const deno = `${gh}/denoland/deno/releases/latest/download/deno-${triple}.zip`;
  await tool(dir, `deno${ext}`, deno, `${deno}.sha256sum`, `deno-${triple}.zip`);

  if (mac) {
    // This address redirects to the newest build; its checksum sits next to the file it lands on.
    const { url } = await get(`https://ffmpeg.martin-riedl.de/redirect/latest/macos/${arm ? "arm64" : "amd64"}/release/ffmpeg.zip`);
    await tool(dir, "ffmpeg", url, `${url}.sha256`, "ffmpeg.zip");
  } else {
    const builds = `${gh}/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest`;
    const name = win ? `ffmpeg-master-latest-win${arm ? "arm" : ""}64-gpl.zip` : `ffmpeg-master-latest-linux${arm ? "arm" : ""}64-gpl.tar.xz`;
    await tool(dir, `ffmpeg${ext}`, `${builds}/${name}`, `${builds}/checksums.sha256`, name);
  }

  fs.writeFileSync(
    path.join(dir, "NOTICE.txt"),
    [
      "These programs are included unchanged and run as separate programs.",
      "yt-dlp (Unlicense): https://github.com/yt-dlp/yt-dlp",
      "Deno (MIT): https://github.com/denoland/deno",
      `FFmpeg (GPL v3): source at https://ffmpeg.org and the build's scripts at ${mac ? "https://ffmpeg.martin-riedl.de" : "https://github.com/FFmpeg-Builds/FFmpeg-Builds"}`,
      "",
    ].join("\n"),
  );
}

async function android() {
  // Replaces the older copy that comes with youtubedl-android, so video works on first start.
  const dir = path.join(root, "apps/android/app/src/main/res/raw");
  fs.mkdirSync(dir, { recursive: true });
  const dest = path.join(dir, "ytdlp");
  if (!fresh(dest)) await download(`${ytdlp}/yt-dlp`, `${ytdlp}/SHA2-256SUMS`, "yt-dlp", dest);
}

await (process.argv[2] === "android" ? android() : desktop());
console.log("helper programs ready");
