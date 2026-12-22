// Builds the Microsoft Store package: release-out/VoxelPort-Store-<version>.msix. It is not signed (the Store signs it), and
// nothing is uploaded: submitting it in Partner Center is a separate, deliberate step.
//
//   node tools/build-store.mjs [--key-dir <folder>] [--makeappx <path>] [--test-identity]
//
// --test-identity names the package VoxelPort.StoreTest instead, so it can be registered on this PC (Developer Mode on) with
// `Add-AppxPackage -Register target\store\AppxManifest.xml` without touching an installed Store copy.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const repo = path.join(import.meta.dirname, '..');
const arg = (name, fallback) => { const i = process.argv.indexOf(name); return i >= 0 ? process.argv[i + 1] : fallback; };
const testIdentity = process.argv.includes('--test-identity');
const keyDir = arg('--key-dir', path.join(os.homedir(), '.voxelport-update-signing'));

const version = JSON.parse(fs.readFileSync(path.join(repo, 'src-tauri', 'tauri.conf.json'), 'utf8')).version;
const cargo = fs.readFileSync(path.join(repo, 'src-tauri', 'Cargo.toml'), 'utf8').match(/^version = "([^"]+)"/m)?.[1];
if (cargo !== version) throw new Error(`The version in Cargo.toml (${cargo}) and tauri.conf.json (${version}) differ.`);
if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`The Store takes a plain x.y.z version, not ${version}.`);

function makeappx() {
  const given = arg('--makeappx');
  if (given) return given;
  const bin = path.join(process.env['ProgramFiles(x86)'] || 'C:\\Program Files (x86)', 'Windows Kits', '10', 'bin');
  const sdks = fs.existsSync(bin) ? fs.readdirSync(bin).filter((d) => d.startsWith('10.')).sort((a, b) => b.localeCompare(a, undefined, { numeric: true })) : [];
  const found = sdks.map((d) => path.join(bin, d, 'x64', 'makeappx.exe')).find((p) => fs.existsSync(p));
  if (!found) throw new Error('makeappx.exe was not found: install the Windows SDK, or pass --makeappx <path>.');
  return found;
}
const tool = makeappx(); // before the long build, so a missing SDK is said at once

// Cloud backups need the Google OAuth client baked in, exactly as in build-release.mjs. Never printed.
const env = { ...process.env };
const googleFile = path.join(keyDir, 'google-oauth-client.json');
if (!env.VOXELPORT_GOOGLE_CLIENT_ID && fs.existsSync(googleFile)) {
  const g = JSON.parse(fs.readFileSync(googleFile, 'utf8')).installed || {};
  if (g.client_id && g.client_secret) Object.assign(env, { VOXELPORT_GOOGLE_CLIENT_ID: g.client_id, VOXELPORT_GOOGLE_CLIENT_SECRET: g.client_secret });
}
if (!env.VOXELPORT_GOOGLE_CLIENT_ID) console.warn(`WARNING: no Google OAuth client (${googleFile}), so this build has no cloud backups.`);

console.log(`Building VoxelPort ${version} for the Microsoft Store …`);
const cli = path.join(repo, 'node_modules', '@tauri-apps', 'cli', 'tauri.js');
execFileSync(process.execPath, [cli, 'build', '--config', 'src-tauri/tauri.release.conf.json', '--no-bundle'], { cwd: repo, env, stdio: 'inherit' });
const exe = path.join(repo, 'target', 'release', 'voxelport-tauri.exe');
if (!fs.existsSync(exe)) throw new Error(`Expected ${exe}`);

const stage = path.join(repo, 'target', 'store');
fs.rmSync(stage, { recursive: true, force: true });
fs.mkdirSync(stage, { recursive: true });
fs.copyFileSync(exe, path.join(stage, 'VoxelPort.exe'));
fs.cpSync(path.join(repo, 'src-tauri', 'store', 'assets'), path.join(stage, 'assets'), { recursive: true });
let manifest = fs.readFileSync(path.join(repo, 'src-tauri', 'store', 'AppxManifest.xml'), 'utf8').replace('{{VERSION}}', `${version}.0`);
if (testIdentity) manifest = manifest.replace('Name="VoxelPort.Voxelport"', 'Name="VoxelPort.StoreTest"');
fs.writeFileSync(path.join(stage, 'AppxManifest.xml'), manifest);

const out = path.join(repo, 'release-out');
fs.mkdirSync(out, { recursive: true });
const pkg = path.join(out, `VoxelPort-Store-${version}${testIdentity ? '-test' : ''}.msix`);
execFileSync(tool, ['pack', '/d', stage, '/p', pkg, '/o'], { stdio: 'inherit' });
console.log(`\nStore package: ${pkg} (${(fs.statSync(pkg).size / 1024 / 1024).toFixed(1)} MB). Nothing was uploaded.`);
