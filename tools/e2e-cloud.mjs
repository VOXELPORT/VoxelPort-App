// End to end through the real Tauri window: cloud backups in Google Drive, against tools/fake-gdrive.mjs. Connecting (PKCE and
// state checked), the sign-in kept only encrypted and remembered across a restart, uploads after each backup (one piece failing
// and resumed), keeping only the newest in the cloud, restoring from the cloud (asked first), a tampered download refused,
// bringing a world over from another server, deleting, and disconnecting (access revoked).
//   node tools/e2e-cloud.mjs <debug-exe> <data-dir> <test-root> <stand-in-java-dir>
// Development builds only (uses debug-only env switches). Ends only the processes it starts, by PID.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { startFakeMc } from './fake-mc.mjs';
import { startFakeDrive } from './fake-gdrive.mjs';
import { sleep, reporter, kill, launch, connect } from './e2e-lib.mjs';

const [exe, dataDir, testRoot, javaDir] = process.argv.slice(2);
const ACCOUNTS = 8799, MC = 8797, DRIVE = 8796;
const { check, done } = reporter();
if (!dataDir.includes('in.voxelport.app.dev') || !testRoot.includes('vp-tauri-test')) throw new Error('refusing to touch folders that are not the dev ones');

for (const f of ['device-token.json', 'discord-gate.json', 'app-session.json', 'google-drive.json']) fs.rmSync(path.join(dataDir, f), { force: true });
fs.rmSync(testRoot, { recursive: true, force: true });
fs.mkdirSync(testRoot, { recursive: true });
const profilesFile = path.join(dataDir, 'server-profiles.json');
const originalProfiles = fs.existsSync(profilesFile) ? fs.readFileSync(profilesFile, 'utf8') : null;
fs.writeFileSync(profilesFile, JSON.stringify({ version: 2, servers: [] }));

const accounts = spawn('node', [path.join(import.meta.dirname, 'fake-accounts.mjs'), String(ACCOUNTS)], { stdio: 'ignore', windowsHide: true });
const mc = await startFakeMc(MC);
const drive = startFakeDrive(DRIVE);
await sleep(600);

async function session(fn) {
  const app = launch(exe, { env: { PATH: `${javaDir};${process.env.PATH}`, VOXELPORT_ACCOUNTS_URL: `http://127.0.0.1:${ACCOUNTS}`, VOXELPORT_NO_BROWSER: '1', VOXELPORT_MC_API: mc.base, VOXELPORT_TEST_RESTORE: 'yes', VOXELPORT_GDRIVE_API: drive.base } });
  const page = await connect();
  try { await page.ev('vp.discordSignIn()'); await fn(page); } finally { page.close(); kill(app); await sleep(1200); }
}
const J = JSON.stringify;
const sha = (f) => crypto.createHash('sha256').update(fs.readFileSync(f)).digest('hex');
const dir = path.join(testRoot, 'cloud');
const dir2 = path.join(testRoot, 'other');
const region = (d) => path.join(d, 'world', 'region', 'r.0.0.mca');
const driveFile = path.join(dataDir, 'google-drive.json');
let id, id2, regionSha;
const backupsDir = (p) => path.join(dataDir, 'backups', p);
const listing = (p) => fs.existsSync(backupsDir(p)) ? fs.readdirSync(backupsDir(p)).sort() : [];
const cloudFiles = () => drive.state.files.filter((f) => f.props.vpKind === 'backup');

async function until(page, what, test, ms = 20000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    last = await page.ev(what);
    if (test(last)) return last;
    await sleep(300);
  }
  return last;
}

function makeWorld(d) {
  fs.mkdirSync(path.join(d, 'world', 'region'), { recursive: true });
  fs.writeFileSync(path.join(d, 'world', 'level.dat'), crypto.randomBytes(1500));
  fs.writeFileSync(region(d), crypto.randomBytes(300_000));
}

try {
  await session(async (page) => {
    await page.ev("(window.__cp = [], vp.on('cloud:progress', (p) => window.__cp.push(p.phase)), true)");
    const inst = await page.ev(`vp.server.install({ name: 'Cloud Test', type: 'paper', version: '1.21.4', port: 25572, minRamMb: 1024, maxRamMb: 2048, serverDir: ${J(dir)} })`);
    id = inst.profile?.id;
    check('a server is installed through the app', inst.ok === true, J(inst));
    makeWorld(dir);
    regionSha = sha(region(dir));
    const b1 = await page.ev(`vp.backups.create(${J(id)})`);
    check('a local backup is made', b1.ok === true, J(b1));

    let st = await page.ev('vp.cloud.state()');
    check('cloud backups are available in this build and not connected yet', st.available === true && st.connected === false, J(st));
    const early = await page.ev(`vp.cloud.setSettings(${J(id)}, { enabled: true })`);
    check('turning them on before connecting is refused', early.ok === false && early.code === 'not-connected', J(early));

    const c = await page.ev('vp.cloud.connect()');
    st = await page.ev('vp.cloud.state()');
    check('connecting signs in with PKCE and shows the account', c.ok === true && c.email === 'player@example.com' && st.connected === true && st.remembered === true, J({ c, st }));
    const saved = fs.readFileSync(driveFile, 'utf8');
    check('the Google sign-in is stored only encrypted', !saved.includes('rt-e2e-secret') && !saved.includes('at-0') && JSON.parse(saved).enc, saved.slice(0, 80));

    const on = await page.ev(`vp.cloud.setSettings(${J(id)}, { enabled: true, keep: 2 })`);
    check('cloud backups are switched on for the server', on.ok === true && on.settings.enabled === true && on.settings.keep === 2, J(on));
    let info = await until(page, `vp.cloud.info(${J(id)})`, (i) => i.backups?.length === 1);
    check('turning them on uploads the newest backup straight away', info.backups?.length === 1 && info.backups[0].name === b1.backup.name, J(info));
    const root = drive.state.files.find((f) => f.props.vpKind === 'root');
    const folder = drive.state.files.find((f) => f.props.vpKind === 'server');
    check('it goes into "VoxelPort Backups/<server name>" in the Drive', root?.name === 'VoxelPort Backups' && folder?.name === 'Cloud Test' && folder.parents[0] === root.id && folder.props.vpProfile === id, J({ root, folder }));
    check('the uploaded file is byte for byte the backup, with its SHA-256 recorded', cloudFiles()[0].props.vpSha256 === sha(path.join(backupsDir(id), b1.backup.name)) && cloudFiles()[0].props.vpSha256 === crypto.createHash('sha256').update(cloudFiles()[0].data).digest('hex'));

    // A new backup uploads by itself; one upload piece fails and is resumed.
    drive.state.failPuts = 1;
    await sleep(1100);
    const b2 = await page.ev(`vp.backups.create(${J(id)})`);
    info = await until(page, `vp.cloud.info(${J(id)})`, (i) => i.backups?.length === 2);
    check('each new backup is uploaded in the background, even after a failed piece', info.backups?.length === 2 && info.backups[0].name === b2.backup.name && drive.state.failPuts === 0, J(info));
    await sleep(1100);
    const b3 = await page.ev(`vp.backups.create(${J(id)})`);
    info = await until(page, `vp.cloud.info(${J(id)})`, (i) => i.backups?.[0]?.name === b3.backup.name && i.backups.length === 2);
    check('only the newest (keep = 2) stay in the cloud', info.backups?.length === 2 && info.backups[0].name === b3.backup.name && info.backups[1].name === b2.backup.name && cloudFiles().length === 2, J(info));
    check('upload progress reached "uploaded"', (await page.ev('window.__cp.join(",")')).includes('uploaded'));
  });

  await session(async (page) => {
    const st = await page.ev('vp.cloud.state()');
    check('after a restart the app is still connected', st.connected === true && st.email === 'player@example.com', J(st));

    // Restore from the cloud with no local backups left (a new PC, or a wiped disk).
    for (const n of listing(id)) fs.rmSync(path.join(backupsDir(id), n));
    fs.writeFileSync(region(dir), 'wrecked by a creeper');
    const info = await page.ev(`vp.cloud.info(${J(id)})`);
    const newest = info.backups[0];
    const r = await page.ev(`vp.cloud.restore(${J(id)}, ${J(newest.id)})`);
    check('a cloud backup is downloaded, checked and restored', r.ok === true && sha(region(dir)) === regionSha && listing(id).includes(newest.name), J(r));
    check('no partial download is left', listing(id).every((n) => !n.endsWith('.download')), J(listing(id)));

    // A download that does not match what was uploaded is never used.
    drive.state.corrupt = true;
    const older = info.backups[1];
    const bad = await page.ev(`vp.cloud.restore(${J(id)}, ${J(older.id)})`);
    check('a tampered download is refused and nothing is kept', bad.ok === false && bad.code === 'bad-data' && !listing(id).includes(older.name) && listing(id).every((n) => !n.endsWith('.download')), J(bad));
    drive.state.corrupt = false;
    const junk = await page.ev(`vp.cloud.restore(${J(id)}, '../../evil')`);
    check('an id that is not one of this server\'s cloud backups is refused', junk.ok === false && junk.code === 'not-found', J(junk));

    // Bring the world over to another server (as on another PC).
    const inst = await page.ev(`vp.server.install({ name: 'Other PC', type: 'paper', version: '1.21.4', port: 25573, minRamMb: 1024, maxRamMb: 2048, serverDir: ${J(dir2)} })`);
    id2 = inst.profile?.id;
    makeWorld(dir2);
    const other = await page.ev(`vp.cloud.info(${J(id2)})`);
    const fromFolder = other.servers?.find((s) => s.profileId === id)?.folderId;
    check('another server sees the first server\'s cloud folder', !!fromFolder && other.backups.length === 0, J(other));
    const listed = await page.ev(`vp.cloud.info(${J(id2)}, ${J(fromFolder)})`);
    const moved = await page.ev(`vp.cloud.restore(${J(id2)}, ${J(listed.backups[0].id)}, ${J(fromFolder)})`);
    check('a world is brought over from another server\'s cloud backups', moved.ok === true && sha(region(dir2)) === regionSha, J(moved));
    const cross = await page.ev(`vp.cloud.remove(${J(id2)}, ${J(listed.backups[0].id)})`);
    check('another server\'s cloud backups cannot be deleted from here', cross.ok === false && cloudFiles().length === 2, J(cross));

    const del = await page.ev(`vp.cloud.remove(${J(id)}, ${J(older.id)})`);
    check('a cloud backup can be deleted', del.ok === true && cloudFiles().length === 1, J(del));

    const off = await page.ev('vp.cloud.disconnect()');
    const after = await page.ev('vp.cloud.state()');
    check('disconnecting forgets the sign-in here and revokes it at Google', off.ok === true && after.connected === false && !fs.existsSync(driveFile) && drive.state.revoked === 'rt-e2e-secret', J({ after, revoked: drive.state.revoked }));
    check('the backups stay in the Drive', cloudFiles().length === 1);
    const up = await page.ev(`vp.cloud.uploadNow(${J(id)})`);
    check('nothing is uploaded once disconnected', up.ok === false && up.code === 'not-connected', J(up));
  });
} finally {
  kill(accounts); mc.close(); drive.close();
  if (originalProfiles !== null) fs.writeFileSync(profilesFile, originalProfiles); else fs.rmSync(profilesFile, { force: true });
  fs.rmSync(testRoot, { recursive: true, force: true });
  fs.rmSync(driveFile, { force: true });
  for (const p of [id, id2]) if (p) fs.rmSync(backupsDir(p), { recursive: true, force: true });
}
process.exit(done());
