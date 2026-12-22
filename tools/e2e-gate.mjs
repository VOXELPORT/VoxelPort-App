// End to end through the real Tauri window: the Discord gate, sign-in (PKCE against tools/fake-accounts.mjs),
// start refused then allowed, address backup, sign-out, and the session surviving a restart.
//   node tools/e2e-gate.mjs <debug-exe> <data-dir> <path-to-folder-with-stand-in-java.exe>
// Only the processes this script starts are ended, by PID. Development builds only (uses debug-only env switches).
import { spawn, execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const [exe, dataDir, javaDir] = process.argv.slice(2);
const ACCOUNTS = 8799, CDP = 9333;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let pass = 0, fail = 0;
const check = (name, ok, detail = '') => { (ok ? pass++ : fail++); console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${ok ? '' : '  ' + detail}`); };

const kill = (child) => { try { execFileSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' }); } catch {} };

const serverDir = JSON.parse(fs.readFileSync(path.join(dataDir, 'server-profiles.json'), 'utf8')).servers.find((p) => p.id === 'dev-test-1').serverDir;

// Start from a clean identity (only the files the gate creates), keep the seeded server list.
for (const f of ['device-token.json', 'discord-gate.json', 'app-session.json']) fs.rmSync(path.join(dataDir, f), { force: true });
for (const f of fs.readdirSync(dataDir)) if (f.startsWith('device-token.unreadable-')) fs.rmSync(path.join(dataDir, f), { force: true });

const accounts = spawn('node', [path.join(import.meta.dirname, 'fake-accounts.mjs'), String(ACCOUNTS)], { stdio: 'ignore', windowsHide: true });
await sleep(600);

function launch(extra = {}) {
  // The relay address is a closed local port: nothing here may reach a real relay.
  const env = { ...process.env, ...extra, PATH: `${javaDir};${process.env.PATH}`, VOXELPORT_ACCOUNTS_URL: `http://127.0.0.1:${ACCOUNTS}`, VOXELPORT_RELAY_URL: 'ws://127.0.0.1:9', VOXELPORT_NO_BROWSER: '1', WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${CDP}` };
  return spawn(exe, [], { stdio: 'ignore', env });
}
async function connect() {
  for (let i = 0; i < 100; i++) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${CDP}/json`, { signal: AbortSignal.timeout(500) })).json();
      const page = list.find((t) => t.type === 'page');
      if (page) {
        const ws = new WebSocket(page.webSocketDebuggerUrl);
        await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
        let id = 0; const waiting = new Map();
        ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); } };
        const send = (method, params = {}) => new Promise((res) => { const n = ++id; waiting.set(n, res); ws.send(JSON.stringify({ id: n, method, params })); });
        const ev = async (expr) => { const r = await send('Runtime.evaluate', { expression: `(async()=>(${expr}))()`, awaitPromise: true, returnByValue: true }); return r.result.exceptionDetails ? { __error: r.result.exceptionDetails.exception?.description || r.result.exceptionDetails.text } : r.result.result.value; };
        for (let j = 0; j < 50; j++) { if (await ev("typeof window.vp === 'object'") === true) return { ev, close: () => ws.close() }; await sleep(100); }
      }
    } catch {}
    await sleep(150);
  }
  throw new Error('window never became ready');
}
const accountsLog = async () => (await fetch(`http://127.0.0.1:${ACCOUNTS}/__log`)).json();

let app = launch();
let page = await connect();
try {
  let s = await page.ev('vp.discordState()');
  check('a fresh install starts blocked and asked to sign in', s.allowed === false && s.mustSignIn === true && s.reason === 'signed_out' && s.newInstall === true, JSON.stringify(s));

  let r = await page.ev("vp.server.start('dev-test-1')");
  check('starting a server is refused with the Discord message', r.ok === false && /Join the VoxelPort Discord/.test(r.error), JSON.stringify(r));

  const info = await page.ev('vp.info()');
  check('app info shows a masked token and a 12-character VoxelPort ID, never the raw token', /^••••••••.{4}$/.test(info.maskedToken) && /^[0-9a-f]{12}$/.test(info.supporterID) && !JSON.stringify(info).includes('vp_') && info.tokenEncryptedAtRest === true, JSON.stringify(info));

  r = await page.ev('vp.discordSignIn()');
  check('Continue with Discord completes through the loopback callback with PKCE', r.ok === true && r.member === true && r.discordName === 'E2E Player' && r.state.allowed === true, JSON.stringify(r));

  s = await page.ev('vp.discordState()');
  check('state now allowed, with name, rank, plan and invite', s.allowed && s.discordName === 'E2E Player' && s.rank === 'free' && s.planName === 'Free' && /discord\.gg\//.test(s.inviteUrl) && s.reachable, JSON.stringify(s));

  const tokenFile = fs.readFileSync(path.join(dataDir, 'device-token.json'), 'utf8');
  const sessionFile = fs.readFileSync(path.join(dataDir, 'app-session.json'), 'utf8');
  check('device token and session are encrypted on disk (no plain text)', /"enc"/.test(tokenFile) && !/vp_/.test(tokenFile) && /"enc"/.test(sessionFile) && !/fake-session/.test(sessionFile), tokenFile.slice(0, 80) + ' | ' + sessionFile.slice(0, 80));

  r = await page.ev("vp.server.start('dev-test-1')");
  check('a signed-in member can start the server', r.ok === true, JSON.stringify(r));
  await sleep(2000);
  check('the server comes online', (await page.ev('vp.server.state()')).serverStatus === 'online');
  await page.ev('vp.server.stop()');
  await sleep(2500);
  check('and stops cleanly', (await page.ev('vp.server.state()')).serverStatus === 'stopped');

  r = await page.ev("vp.identitySave('short')");
  check('a short passphrase gets the Electron message', r.ok === false && r.error === 'Use at least 12 characters.', JSON.stringify(r));
  r = await page.ev("vp.identitySave('correct horse battery staple')");
  check('the address backup saves', r.ok === true && /Backed up/.test(r.message), JSON.stringify(r));
  s = await page.ev('vp.discordState()');
  check('state shows the backup as this PC\'s own, id last 4 only', s.backup && s.backup.thisPc === true && s.backup.id.length === 4, JSON.stringify(s.backup));
  r = await page.ev("vp.identityRestore('wrong passphrase here')");
  check('a wrong passphrase does not restore', r.ok === false && /doesn't open the backup/.test(r.error), JSON.stringify(r));
  const supporterBefore = (await page.ev('vp.info()')).supporterID;
  r = await page.ev("vp.identityRestore('correct horse battery staple')");
  check('the right passphrase restores (same address here) and keeps the identity', r.ok === true && (await page.ev('vp.info()')).supporterID === supporterBefore, JSON.stringify(r));
  r = await page.ev('vp.identityDelete()');
  check('the backup can be deleted', r.ok === true && (await page.ev('vp.discordState()')).backup === null, JSON.stringify(r));

  // The session survives a restart.
  page.close(); kill(app); await sleep(1500);
  app = launch(); page = await connect(); await sleep(1500);
  s = await page.ev('vp.discordState()');
  check('after a restart the saved session still lets this member in', s.allowed === true && s.discordName === 'E2E Player', JSON.stringify(s));

  // Not in the server: blocked with the invite.
  await fetch(`http://127.0.0.1:${ACCOUNTS}/__member?v=0`);
  s = await page.ev('vp.discordRecheck()');
  check('when the Discord server no longer has the member, the gate blocks and keeps the invite', s.allowed === false && s.reason === 'not_in_server' && /discord\.gg\//.test(s.inviteUrl), JSON.stringify(s));
  r = await page.ev("vp.server.start('dev-test-1')");
  check('and starting is refused again', r.ok === false && /Join the VoxelPort Discord/.test(r.error), JSON.stringify(r));
  await fetch(`http://127.0.0.1:${ACCOUNTS}/__member?v=1`);

  s = await page.ev('vp.discordSignOut()');
  check('sign out clears the account and blocks again', s.allowed === false && s.reason === 'signed_out' && s.discordName === null && !fs.existsSync(path.join(dataDir, 'app-session.json')), JSON.stringify(s));
  r = await page.ev("vp.setLanguage('hinglish').then(() => vp.server.start('dev-test-1'))");
  check('the refusal follows the language setting', /Pehle VoxelPort Discord/.test(r.error), JSON.stringify(r));

  // The Microsoft Store copy: no sign-in until a server goes public, and no cracked play on offer.
  page.close(); kill(app); await sleep(1500);
  app = launch({ VOXELPORT_TEST_STORE_RULES: '1' }); page = await connect(); await sleep(2500);
  await page.ev("vp.setLanguage('en')");
  const asked = () => page.ev("!document.getElementById('discordGate').classList.contains('hidden')");
  const press = (label) => page.ev(`(() => { const b = [...document.querySelectorAll('#discordGate button')].find((x) => x.textContent === ${JSON.stringify(label)}); if (b) b.click(); return !!b; })()`);
  s = await page.ev('vp.discordState()');
  check('Store: signed out, yet no sign-in page at start', s.allowed === false && s.reachable === true && s.gateAtPublic === true && await asked() === false, JSON.stringify(s));
  r = await page.ev("vp.server.start('dev-test-1')");
  check('Store: a signed-out person can start their own server', r.ok === true, JSON.stringify(r));
  await sleep(2000);
  check('Store: and it comes online', (await page.ev('vp.server.state()')).serverStatus === 'online');
  check('Store: starting it did not ask for sign-in', await asked() === false);
  r = await page.ev("vp.server.makePublic('dev-test-1')");
  check('Store: making it public is refused until signed in', r.ok === false && /Join the VoxelPort Discord/.test(r.error), JSON.stringify(r));
  await sleep(600);
  check('Store: and that is when the sign-in page appears', await asked() === true);
  check('Store: with a way to close it', await press('Not now') === true && await asked() === false);
  await page.ev('vp.discordRecheck()'); await sleep(600);
  check('Store: a later status update does not bring it back', await asked() === false);
  r = await page.ev("vp.start({ localPort: 25565 })");
  await sleep(600);
  check('Store: sharing a server you run yourself asks the same way', r.ok === false && await asked() === true, JSON.stringify(r));
  await press('Not now');
  await page.ev("document.getElementById('toggleBtn').click()"); await sleep(900);
  const share = await page.ev("[document.getElementById('toggleBtn').textContent, document.getElementById('localPort').disabled]");
  check('Store: the Start hosting button asks too, and is not left connecting', await asked() === true && share[0] === 'Start hosting' && share[1] === false, JSON.stringify(share));
  r = await page.ev('vp.discordSignIn()');
  await sleep(600);
  check('Store: signing in closes the page by itself', r.ok === true && await asked() === false, JSON.stringify(r));
  r = await page.ev("vp.server.makePublic('dev-test-1')");
  check('Store: and going public is no longer refused', !/Discord/.test(r.error || ''), JSON.stringify(r));
  await page.ev('vp.stop()');
  await page.ev('vp.discordSignOut()');
  await sleep(2500);

  const ids = (await page.ev('vp.server.templates()')).map((t) => t.id);
  check('Store: the cracked template is not offered, the others are', !ids.includes('cracked') && ids.length >= 4, JSON.stringify(ids));
  check('Store: no cracked card on the new-server screen', await page.ev("!document.querySelector('[data-template=cracked]')"));
  await page.ev("window.openSettingsScreen('dev-test-1')"); await sleep(1500);
  const accountsGroup = () => page.ev("getComputedStyle(document.getElementById('setCracked').closest('.set-group')).display");
  check('Store: the cracked-players switch is not offered', await accountsGroup() === 'none', await accountsGroup());
  // A server that is already in offline mode (imported, say) still shows the switch, so it can be turned off.
  fs.writeFileSync(path.join(serverDir, 'server.properties'), 'online-mode=false\n');
  await page.ev("window.openSettingsScreen('dev-test-1')"); await sleep(1500);
  check('Store: a server already in offline mode still shows the switch', await accountsGroup() !== 'none');
  fs.rmSync(path.join(serverDir, 'server.properties'), { force: true });

  // The downloaded .exe is unchanged.
  page.close(); kill(app); await sleep(1500);
  app = launch(); page = await connect(); await sleep(2500);
  await page.ev("vp.setLanguage('en')");
  s = await page.ev('vp.discordState()');
  check('.exe: signed out still shows the sign-in page at start', s.gateAtPublic === false && await asked() === true, JSON.stringify(s));
  check('.exe: with no way to skip it', await press('Not now') === false);
  r = await page.ev("vp.server.start('dev-test-1')");
  check('.exe: starting a server still needs sign-in', r.ok === false && /Join the VoxelPort Discord/.test(r.error), JSON.stringify(r));
  check('.exe: the cracked template is still offered', (await page.ev('vp.server.templates()')).some((t) => t.id === 'cracked'));
} finally {
  page.close(); kill(app); kill(accounts);
}
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
