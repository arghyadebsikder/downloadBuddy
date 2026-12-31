// Writes latest.json, which installed apps read to find a newer version and check its signature.
//   node scripts/make-update-manifest.mjs <folder> <version> <owner/repo> [tag]
// The folder holds the release files and their .sig files. With a tag every system must be there;
// without one (a branch build) nothing is written when nothing was signed.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** The updater asks for "<system>-<chip>-<package>" first and then "<system>-<chip>". */
export const PACKAGES = {
  "windows-x86_64": /_x64-setup\.exe$/,
  "windows-aarch64": /_arm64-setup\.exe$/,
  "darwin-x86_64": /_x64\.app\.tar\.gz$/,
  "darwin-aarch64": /_aarch64\.app\.tar\.gz$/,
  "linux-x86_64": /_amd64\.AppImage$/,
  "linux-aarch64": /_aarch64\.AppImage$/,
  "linux-x86_64-deb": /_amd64\.deb$/,
  "linux-aarch64-deb": /_arm64\.deb$/,
  "linux-x86_64-rpm": /\.x86_64\.rpm$/,
  "linux-aarch64-rpm": /\.aarch64\.rpm$/,
};

export function manifest(folder, version, repo, tag) {
  const files = fs.readdirSync(folder);
  if (!files.some((f) => f.endsWith(".sig"))) {
    if (tag) throw new Error("Nothing is signed: there are no .sig files. See scripts/setup-update-key.ps1.");
    return null;
  }
  const platforms = {};
  for (const [key, pattern] of Object.entries(PACKAGES)) {
    const found = files.filter((f) => pattern.test(f));
    if (found.length !== 1) throw new Error(`${key}: expected one file like ${pattern}, found ${found.length}`);
    const sig = path.join(folder, `${found[0]}.sig`);
    if (!fs.existsSync(sig)) throw new Error(`${key}: ${found[0]} has no signature`);
    platforms[key] = {
      url: `https://github.com/${repo}/releases/download/${tag || `v${version}`}/${encodeURIComponent(found[0])}`,
      signature: fs.readFileSync(sig, "utf8").trim(),
    };
  }
  return { version, pub_date: new Date().toISOString(), platforms };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [folder, version, repo, tag] = process.argv.slice(2);
  const out = manifest(folder, version, repo, tag);
  if (out) {
    fs.writeFileSync(path.join(folder, "latest.json"), JSON.stringify(out, null, 2) + "\n");
    console.log(`latest.json: ${version} for ${Object.keys(out.platforms).length} packages`);
  } else {
    console.log("Nothing signed: no latest.json.");
  }
}
