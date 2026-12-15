// A stand-in for Google's sign-in and the parts of the Drive API that cloud backups use. It checks PKCE and the `state`
// like Google does, keeps files in memory, and speaks the resumable-upload protocol (308 + Range).
//   import { startFakeDrive } from './fake-gdrive.mjs'   or   node tools/fake-gdrive.mjs 8796
// Development and tests only. Point a debug build at it with VOXELPORT_GDRIVE_API=http://127.0.0.1:<port>.
import http from 'node:http';
import crypto from 'node:crypto';

const SCOPE = 'https://www.googleapis.com/auth/drive.file';
const FOLDER = 'application/vnd.google-apps.folder';

export function startFakeDrive(port) {
  const s = { files: [], sessions: new Map(), next: 0, challenge: null, revoked: null, refreshes: 0, failPuts: 0, corrupt: false, pending: new Map() };
  const id = (p) => `${p}-${String(++s.next).padStart(8, '0')}`;
  const fileJson = (f) => ({ id: f.id, name: f.name, size: String(f.data.length), appProperties: f.props });

  const server = http.createServer((req, res) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      const body = Buffer.concat(chunks);
      const url = new URL(req.url, `http://127.0.0.1:${port}`);
      const send = (status, json, headers = {}) => {
        const out = json === undefined ? Buffer.alloc(0) : Buffer.isBuffer(json) ? json : Buffer.from(JSON.stringify(json));
        res.writeHead(status, { 'content-length': out.length, ...headers });
        res.end(out);
      };
      const form = () => Object.fromEntries(new URLSearchParams(body.toString()));

      // Sign-in: the "browser" is sent straight back to the app's loopback port with a code.
      if (url.pathname === '/auth') {
        const q = Object.fromEntries(url.searchParams);
        if (q.scope !== SCOPE || q.code_challenge_method !== 'S256' || !q.code_challenge || !q.state || !/^http:\/\/127\.0\.0\.1:\d+\/$/.test(q.redirect_uri)) return send(400, { error: 'bad request' });
        const code = `4/${crypto.randomBytes(12).toString('base64url')}`;
        s.pending.set(code, { challenge: q.code_challenge, redirect: q.redirect_uri });
        return send(302, undefined, { location: `${q.redirect_uri}?state=${encodeURIComponent(q.state)}&code=${encodeURIComponent(code)}&scope=${encodeURIComponent(SCOPE)}` });
      }
      if (url.pathname === '/token') {
        const f = form();
        if (f.client_id !== 'cid' || f.client_secret !== 'csecret') return send(401, { error: 'invalid_client' });
        if (f.grant_type === 'authorization_code') {
          const p = s.pending.get(f.code);
          s.pending.delete(f.code);
          if (!p || p.redirect !== f.redirect_uri || crypto.createHash('sha256').update(f.code_verifier || '').digest('base64url') !== p.challenge) return send(400, { error: 'invalid_grant' });
          return send(200, { access_token: 'at-0', expires_in: 3600, refresh_token: 'rt-e2e-secret', scope: SCOPE });
        }
        if (f.grant_type === 'refresh_token') {
          if (f.refresh_token !== 'rt-e2e-secret' || s.revoked) return send(400, { error: 'invalid_grant' });
          s.refreshes += 1;
          return send(200, { access_token: `at-${s.refreshes}`, expires_in: 3600 });
        }
        return send(400, { error: 'unsupported_grant_type' });
      }
      if (url.pathname === '/revoke') {
        s.revoked = form().token;
        return send(200, {});
      }
      const session = url.pathname.match(/^\/upload\/session\/(\w+)$/);
      if (session) {
        const sess = s.sessions.get(session[1]);
        if (req.method === 'DELETE') { s.sessions.delete(session[1]); return send(499); }
        if (!sess) return send(404);
        const range = req.headers['content-range'] || '';
        if (!range.startsWith('bytes */')) {
          if (s.failPuts > 0) { s.failPuts -= 1; return send(503); }
          const start = Number(range.slice(6).split('-')[0]);
          if (start === sess.data.length) sess.data = Buffer.concat([sess.data, body]);
        }
        if (sess.data.length === sess.total) {
          s.sessions.delete(session[1]);
          const f = { id: id('file'), name: sess.meta.name, parents: sess.meta.parents, mime: 'application/zip', props: sess.meta.appProperties || {}, data: sess.data };
          s.files.push(f);
          return send(200, fileJson(f));
        }
        return send(308, undefined, sess.data.length ? { range: `bytes=0-${sess.data.length - 1}` } : {});
      }

      if (!/^Bearer at-\d+$/.test(req.headers.authorization || '')) return send(401, { error: { message: 'Login required' } });
      if (url.pathname === '/upload/drive/v3/files' && req.method === 'POST') {
        const sid = id('s').replace('-', '');
        s.sessions.set(sid, { meta: JSON.parse(body.toString()), total: Number(req.headers['x-upload-content-length']), data: Buffer.alloc(0) });
        return send(200, undefined, { location: `http://127.0.0.1:${port}/upload/session/${sid}` });
      }
      if (url.pathname === '/drive/v3/about') return send(200, { user: { emailAddress: 'player@example.com' } });
      if (url.pathname === '/drive/v3/files' && req.method === 'GET') {
        const q = url.searchParams.get('q') || '';
        const conds = [...q.matchAll(/key='([^']+)' and value='([^']+)'/g)].map((m) => [m[1], m[2]]);
        const parent = (q.match(/'([^']+)' in parents/) || [])[1];
        const folders = q.includes(`mimeType='${FOLDER}'`);
        const files = s.files.filter((f) => conds.every(([k, v]) => f.props[k] === v) && (!parent || f.parents.includes(parent)) && (!folders || f.mime === FOLDER));
        return send(200, { files: files.map(fileJson) });
      }
      if (url.pathname === '/drive/v3/files' && req.method === 'POST') {
        const m = JSON.parse(body.toString());
        const f = { id: id('fold'), name: m.name, parents: m.parents || [], mime: m.mimeType, props: m.appProperties || {}, data: Buffer.alloc(0) };
        s.files.push(f);
        return send(200, { id: f.id });
      }
      const one = url.pathname.match(/^\/drive\/v3\/files\/([\w-]+)$/);
      if (one) {
        const i = s.files.findIndex((f) => f.id === one[1]);
        if (i < 0) return send(404, { error: { message: 'File not found' } });
        if (req.method === 'DELETE') { s.files.splice(i, 1); return send(204); }
        if (req.method === 'PATCH') { s.files[i].name = JSON.parse(body.toString()).name; return send(200, { id: s.files[i].id }); }
        if (url.searchParams.get('alt') === 'media') {
          const d = Buffer.from(s.files[i].data);
          if (s.corrupt) d[0] ^= 1;
          return send(200, d);
        }
        return send(200, fileJson(s.files[i]));
      }
      send(404, { error: { message: 'no route' } });
    });
  });
  server.listen(port, '127.0.0.1');
  return { state: s, base: `http://127.0.0.1:${port}`, close: () => server.close() };
}

if (import.meta.url === `file:///${process.argv[1].replace(/\\/g, '/')}`) {
  startFakeDrive(Number(process.argv[2] || 8796));
}
