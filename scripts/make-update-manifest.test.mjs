// node --test scripts/make-update-manifest.test.mjs
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { manifest } from "./make-update-manifest.mjs";

// The names Tauri gives the files, after spaces became dots.
const RELEASE = [
  "Download.Buddy_1.0.1_x64-setup.exe", "Download.Buddy_1.0.1_arm64-setup.exe",
  "Download.Buddy_x64.app.tar.gz", "Download.Buddy_aarch64.app.tar.gz",
  "Download.Buddy_1.0.1_amd64.AppImage", "Download.Buddy_1.0.1_aarch64.AppImage",
  "Download.Buddy_1.0.1_amd64.deb", "Download.Buddy_1.0.1_arm64.deb",
  "Download.Buddy-1.0.1-1.x86_64.rpm", "Download.Buddy-1.0.1-1.aarch64.rpm",
];

function folder(signed, names = RELEASE) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "buddy-manifest-"));
  for (const f of [...names, "Download.Buddy_1.0.1_x64.dmg", "download-buddy-1.0.1-chrome.zip"]) fs.writeFileSync(path.join(dir, f), "x");
  for (const f of signed) fs.writeFileSync(path.join(dir, `${f}.sig`), `signature of ${f}\n`);
  return dir;
}

test("every package gets its link and signature", () => {
  const out = manifest(folder(RELEASE), "1.0.1", "owner/repo", "v1.0.1");
  assert.equal(out.version, "1.0.1");
  assert.equal(Object.keys(out.platforms).length, 10);
  assert.deepEqual(out.platforms["linux-x86_64-deb"], {
    url: "https://github.com/owner/repo/releases/download/v1.0.1/Download.Buddy_1.0.1_amd64.deb",
    signature: "signature of Download.Buddy_1.0.1_amd64.deb",
  });
  assert.match(out.platforms["darwin-aarch64"].url, /Download\.Buddy_aarch64\.app\.tar\.gz$/);
  assert.match(out.platforms["linux-aarch64"].url, /_aarch64\.AppImage$/);
});

test("a tagged release must be complete and signed", () => {
  assert.throws(() => manifest(folder([]), "1.0.1", "o/r", "v1.0.1"), /Nothing is signed/);
  assert.throws(() => manifest(folder(RELEASE.slice(1)), "1.0.1", "o/r", "v1.0.1"), /windows-x86_64: .* has no signature/);
  assert.throws(() => manifest(folder(RELEASE.slice(1), RELEASE.slice(1)), "1.0.1", "o/r", "v1.0.1"), /found 0/);
});

test("a branch build without a key writes nothing", () => {
  assert.equal(manifest(folder([]), "1.0.1", "o/r", ""), null);
});
