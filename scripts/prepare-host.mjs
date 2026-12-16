// Builds buddy-host and copies it where `tauri build` expects a sidecar:
//   apps/desktop/src-tauri/binaries/buddy-host-<target-triple>[.exe]
// Used by `pnpm bundle` in apps/desktop. Installed next to the app, it is found by the registrar.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const triple = /host: (\S+)/.exec(execFileSync("rustc", ["-vV"]).toString())[1];
execFileSync("cargo", ["build", "--release", "-p", "buddy-host"], { cwd: root, stdio: "inherit" });
const ext = process.platform === "win32" ? ".exe" : "";
const dest = path.join(root, "apps/desktop/src-tauri/binaries");
fs.mkdirSync(dest, { recursive: true });
fs.copyFileSync(path.join(root, "target/release", `buddy-host${ext}`), path.join(dest, `buddy-host-${triple}${ext}`));
console.log(`buddy-host ready for bundling (${triple})`);
// The video helper programs go inside the installer too.
execFileSync(process.execPath, [path.join(root, "scripts/fetch-tools.mjs")], { stdio: "inherit" });
