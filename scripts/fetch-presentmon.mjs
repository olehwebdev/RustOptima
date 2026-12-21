// Downloads the pinned Intel PresentMon console app (MIT licence, see
// third_party/PresentMon-LICENSE.txt) into src-tauri/binaries, where Tauri
// bundles it as a sidecar. The file is checked against a pinned SHA-256.
// Runs on Windows only; other platforms don't bundle it.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const VERSION = "2.6.1";
const SHA256 = "809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a";
const URL = `https://github.com/GameTechDev/PresentMon/releases/download/v${VERSION}/PresentMon-${VERSION}-x64.exe`;

if (process.platform !== "win32" && !process.argv.includes("--force")) {
  console.log("fetch-presentmon: not Windows, skipping");
  process.exit(0);
}

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const target = join(root, "src-tauri", "binaries", "presentmon-x86_64-pc-windows-msvc.exe");
const sha = (buf) => createHash("sha256").update(buf).digest("hex");

if (existsSync(target) && sha(readFileSync(target)) === SHA256) {
  console.log(`fetch-presentmon: PresentMon ${VERSION} already present`);
  process.exit(0);
}

console.log(`fetch-presentmon: downloading PresentMon ${VERSION}`);
const res = await fetch(URL);
if (!res.ok) throw new Error(`download failed: HTTP ${res.status}`);
const buf = Buffer.from(await res.arrayBuffer());
const got = sha(buf);
if (got !== SHA256) throw new Error(`checksum mismatch: expected ${SHA256}, got ${got}`);
mkdirSync(dirname(target), { recursive: true });
writeFileSync(target, buf);
console.log(`fetch-presentmon: saved ${target}`);
