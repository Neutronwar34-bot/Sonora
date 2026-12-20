// Publishes a built version as a GitHub release, the one the in-app updater
// reads (src-tauri/src/commands/update.rs):
//   - Sonora_<v>_x64-setup.exe and its .sig (Tauri's updater, PC)
//   - Sonora-<v>.apk (Android)
//   - latest.json: version, notes, the Windows signature and URL, and the
//     APK's URL and SHA-256
// Usage: node scripts/release-github.mjs <folder with the files> [notes file]
// Needs the GitHub CLI signed in (`gh auth login`) with access to the repo.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const REPO = "Neutronwar34-bot/Sonora";
const [dir, notesFile] = process.argv.slice(2);
if (!dir) {
  console.error("usage: node scripts/release-github.mjs <folder> [notes.md]");
  process.exit(1);
}
const version = JSON.parse(readFileSync(new URL("../package.json", import.meta.url))).version;
const tag = `v${version}`;
const exe = join(dir, `Sonora_${version}_x64-setup.exe`);
const sig = `${exe}.sig`;
const apk = join(dir, `Sonora-${version}.apk`);
for (const f of [exe, sig]) {
  if (!existsSync(f)) {
    console.error(`missing ${f}`);
    process.exit(1);
  }
}
const notes = notesFile ? readFileSync(notesFile, "utf8") : `Sonora ${version}`;
const download = (name) => `https://github.com/${REPO}/releases/download/${tag}/${name}`;

const latest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": {
      signature: readFileSync(sig, "utf8").trim(),
      url: download(`Sonora_${version}_x64-setup.exe`),
    },
  },
};
if (existsSync(apk)) {
  latest.android = {
    url: download(`Sonora-${version}.apk`),
    sha256: createHash("sha256").update(readFileSync(apk)).digest("hex"),
  };
}
const latestPath = join(dir, "latest.json");
writeFileSync(latestPath, `${JSON.stringify(latest, null, 2)}\n`);

const assets = [exe, sig, latestPath, ...(existsSync(apk) ? [apk] : [])];
execFileSync(
  "gh",
  [
    "release",
    "create",
    tag,
    ...assets,
    "--repo",
    REPO,
    "--title",
    `Sonora ${version}`,
    "--notes",
    notes,
  ],
  { stdio: "inherit" },
);
console.log(`published ${tag} with ${assets.length} files`);
