// Builds the macOS app (one universal build for Apple silicon and Intel), signs its update bundle, and writes what a release
// needs into release-out-mac/:
//   VoxelPort-macOS.dmg                          the disk image under a stable name (for the website's download link)
//   VoxelPort_<version>_universal.dmg            the same bytes under the versioned name
//   VoxelPort_<version>_universal.app.tar.gz     the update bundle latest.json points at (the app replaces itself with it)
//   latest.json                                  the update manifest: the Windows entry of this version's release, plus macOS
//   SHA256SUMS-mac.txt                           checksums of the files above
//
//   node tools/build-release-mac.mjs [--key-dir <folder>] [--repo <owner/name>] [--merge <latest.json>] [--no-update-signing]
//
// Run on a Mac with Xcode's command line tools, Rust (with the aarch64-apple-darwin and x86_64-apple-darwin targets) and Node.
// The app is not signed with an Apple Developer ID (ad-hoc only), so the first launch needs right-click > Open; see docs/MACOS.md.
//
// The update signing key is the macOS one, separate from the Windows key (default ~/.voxelport-update-signing-mac: update.key,
// update.key.password, update.key.pub; its public half is UPDATE_PUBLIC_KEY_MACOS in updatesetup.rs). latest.json is merged, never replaced: the Windows entry comes from --merge, or else
// from the latest.json already attached to the GitHub release v<version>. Nothing is uploaded or published.
import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

if (process.platform !== 'darwin') throw new Error('Run this on a Mac.');
const repo = path.join(import.meta.dirname, '..');
const arg = (name, fallback) => { const i = process.argv.indexOf(name); return i >= 0 ? process.argv[i + 1] : fallback; };
const flag = (name) => process.argv.includes(name);
const keyDir = arg('--key-dir', path.join(os.homedir(), '.voxelport-update-signing-mac'));
const github = arg('--repo', 'VOXELPORT/VoxelPort-App');
const signUpdates = !flag('--no-update-signing');
const keyFile = path.join(keyDir, 'update.key');
const passwordFile = path.join(keyDir, 'update.key.password');

const conf = JSON.parse(fs.readFileSync(path.join(repo, 'src-tauri', 'tauri.conf.json'), 'utf8'));
const version = conf.version;
const cargo = fs.readFileSync(path.join(repo, 'src-tauri', 'Cargo.toml'), 'utf8').match(/^version = "([^"]+)"/m)?.[1];
if (cargo !== version) throw new Error(`The version in Cargo.toml (${cargo}) and tauri.conf.json (${version}) differ.`);

const env = { ...process.env };
if (signUpdates) {
  if (!fs.existsSync(keyFile) || !fs.existsSync(passwordFile)) {
    throw new Error(`No update signing key in ${keyDir}. Restore it from the backup (it is the macOS key, not the Windows one),\nor pass --no-update-signing to build a Mac app that cannot update itself.`);
  }
  const source = fs.readFileSync(path.join(repo, 'src-tauri', 'src', 'updatesetup.rs'), 'utf8');
  const pub = source.match(/pub const UPDATE_PUBLIC_KEY_MACOS: &str = "([^"]*)";/)?.[1];
  if (!pub || pub !== fs.readFileSync(`${keyFile}.pub`, 'utf8').trim()) throw new Error('UPDATE_PUBLIC_KEY_MACOS in src-tauri/src/updatesetup.rs is not the public half of the key in the key folder: updates signed now would be refused by the app.');
  // The bundler's updater step reads only TAURI_SIGNING_PRIVATE_KEY (the key itself), not the _PATH variable, and
  // `tauri signer sign` refuses both at once, so pass the key itself only.
  delete env.TAURI_SIGNING_PRIVATE_KEY_PATH;
  env.TAURI_SIGNING_PRIVATE_KEY = fs.readFileSync(keyFile, 'utf8').trim();
  env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD = fs.readFileSync(passwordFile, 'utf8').trim();
}

const cli = path.join(repo, 'node_modules', '@tauri-apps', 'cli', 'tauri.js');
const target = 'universal-apple-darwin';
// The release config's Windows-only bits are ignored here; --bundles replaces its "nsis" target.
// The build checks its own update signature against the config pubkey (empty in tauri.conf.json, since the app sets its key in
// updatesetup.rs, which overrides this at runtime), so give it the macOS public key for the build.
const extra = JSON.stringify({ bundle: { createUpdaterArtifacts: signUpdates }, ...(signUpdates && { plugins: { updater: { pubkey: fs.readFileSync(`${keyFile}.pub`, "utf8").trim() } } }) });
console.log(`Building VoxelPort ${version} for macOS (universal) …`);
execFileSync(process.execPath, [cli, 'build', '--target', target, '--config', 'src-tauri/tauri.release.conf.json', '--config', extra, '--bundles', 'app,dmg'], { cwd: repo, env, stdio: 'inherit' });

const bundle = path.join(repo, 'target', target, 'release', 'bundle');
const dmgName = `VoxelPort_${version}_universal.dmg`;
const dmg = path.join(bundle, 'dmg', dmgName);
if (!fs.existsSync(dmg)) throw new Error(`Expected ${dmg}`);

const out = path.join(repo, 'release-out-mac');
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });
fs.copyFileSync(dmg, path.join(out, dmgName));
fs.copyFileSync(dmg, path.join(out, 'VoxelPort-macOS.dmg'));
const files = ['VoxelPort-macOS.dmg', dmgName];

if (signUpdates) {
  const tarName = `VoxelPort_${version}_universal.app.tar.gz`;
  const built = path.join(bundle, 'macos', 'VoxelPort.app.tar.gz');
  if (!fs.existsSync(built)) throw new Error(`Expected ${built}`);
  fs.copyFileSync(built, path.join(out, tarName));
  files.push(tarName);
  // The build's own signature is not bound to a version, and the app refuses one that is not: sign again with the version.
  execFileSync(process.execPath, [cli, 'signer', 'sign', '--app-version', version, path.join(out, tarName)], { cwd: repo, env, stdio: ['ignore', 'pipe', 'inherit'] });
  const signature = fs.readFileSync(path.join(out, `${tarName}.sig`), 'utf8').trim();
  fs.rmSync(path.join(out, `${tarName}.sig`));

  // Start from the Windows release's manifest so its entry is kept.
  let manifest = null;
  const mergeFrom = arg('--merge');
  if (mergeFrom) {
    manifest = JSON.parse(fs.readFileSync(mergeFrom, 'utf8'));
  } else {
    const url = `https://github.com/${github}/releases/download/v${version}/latest.json`;
    const res = await fetch(url).catch(() => null);
    if (res?.ok) manifest = await res.json();
    else console.warn(`\n!! No latest.json at ${url}: writing one with macOS only. Merge in the Windows entry before uploading it (or pass --merge).`);
  }
  if (manifest && manifest.version !== version) throw new Error(`The manifest to merge is for ${manifest.version}, not ${version}.`);
  manifest ??= { version, notes: `VoxelPort ${version}`, pub_date: new Date().toISOString(), platforms: {} };
  const entry = { signature, url: `https://github.com/${github}/releases/download/v${version}/${tarName}` };
  manifest.platforms = { ...manifest.platforms, 'darwin-aarch64': entry, 'darwin-x86_64': entry };
  fs.writeFileSync(path.join(out, 'latest.json'), JSON.stringify(manifest, null, 2));
} else {
  console.warn('\n!! Built without update signing: this Mac app cannot update itself, and no latest.json was written.');
}

const sha = (f) => crypto.createHash('sha256').update(fs.readFileSync(path.join(out, f))).digest('hex');
fs.writeFileSync(path.join(out, 'SHA256SUMS-mac.txt'), files.map((f) => `${sha(f)}  ${f}\n`).join(''));

console.log(`\nDone. Files in ${out}:`);
for (const f of fs.readdirSync(out)) console.log(`  ${f}  (${(fs.statSync(path.join(out, f)).size / 1024).toFixed(0)} KB)`);
console.log(`\nNothing was uploaded. Attach these to the GitHub release v${version}, replacing its latest.json with this merged one.`);
