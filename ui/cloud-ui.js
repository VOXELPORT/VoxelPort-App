'use strict';

// Cloud backups in the person's own Google Drive: the part of the Backups screen under "Cloud backups", and the Google Drive
// card on the Account screen. The work happens in the main process (cloudbackup.rs); this only shows it.

(function () {
  const group = $('cloudGroup');
  const connectBtn = $('cloudConnectBtn');
  const cancelConnectBtn = $('cloudCancelConnectBtn');
  const who = $('cloudWho');
  const disconnectBtn = $('cloudDisconnectBtn');
  const on = $('cloudOn');
  const enabled = $('cloudEnabled');
  const keep = $('cloudKeep');
  const from = $('cloudFrom');
  const uploadBtn = $('cloudUploadBtn');
  const stopBtn = $('cloudStopBtn');
  const progress = $('cloudProgress');
  const fill = $('cloudFill');
  const status = $('cloudStatus');
  const list = $('cloudList');
  const acctCard = $('acctDriveCard');
  const acctWho = $('acctDriveWho');
  const acctBtn = $('acctDriveBtn');

  const KEEPS = [1, 2, 3, 5, 10];
  let profileId = null;
  let info = null;
  let drive = null; // { available, connected, email, signingIn, busy }
  let fromFolder = ''; // '' = this server's own folder
  let connecting = false;

  const clean = (err) => String(err && err.message ? err.message : err || '').replace(/^Error invoking remote method '[^']+': (Error: )?/, '');

  function showStatus(text, isError) {
    status.textContent = text || '';
    status.style.color = isError ? 'var(--red)' : '';
  }

  function formatSize(bytes) {
    if (bytes >= 1024 ** 3) return t('{n} GB', { n: (bytes / 1024 ** 3).toFixed(1) });
    return t('{n} MB', { n: Math.max(1, Math.round(bytes / 1024 ** 2)) });
  }

  function whoText() {
    if (!drive || !drive.connected) return '';
    const base = drive.email ? t('Connected as {email}', { email: drive.email }) : t('Google Drive is connected');
    return drive.remembered === false ? `${base} ${t('(only until VoxelPort closes: this PC cannot store the sign-in safely)')}` : base;
  }

  function renderAccount() {
    if (!acctCard) return;
    acctCard.classList.toggle('hidden', !drive || !drive.available);
    if (!drive) return;
    acctWho.textContent = drive.connected ? whoText() : t('Not connected');
    acctBtn.textContent = (connecting || drive.signingIn) ? t('Open sign-in again') : drive.connected ? t('Disconnect') : t('Connect');
  }

  function render() {
    renderAccount();
    const available = !!(drive && drive.available);
    group.classList.toggle('hidden', !available || !profileId);
    if (!available) return;
    const connected = !!drive.connected;
    const signingIn = connecting || !!drive.signingIn;
    connectBtn.classList.toggle('hidden', connected);
    // While a sign-in is open the button opens Google's page again (it may be in a browser window behind this one).
    connectBtn.textContent = signingIn ? t('Open the Google sign-in again') : t('Connect Google Drive');
    cancelConnectBtn.classList.toggle('hidden', !signingIn);
    who.textContent = whoText();
    disconnectBtn.classList.toggle('hidden', !connected);
    on.classList.toggle('hidden', !connected || !info);
    if (!connected || !info) return;

    const moving = info.active || (drive && drive.busy);
    enabled.checked = !!info.settings.enabled;
    keep.innerHTML = '';
    const keeps = KEEPS.includes(info.settings.keep) ? KEEPS : [...KEEPS, info.settings.keep].sort((a, b) => a - b);
    for (const n of keeps) {
      const o = document.createElement('option');
      o.value = String(n);
      o.textContent = String(n);
      keep.appendChild(o);
    }
    keep.value = String(info.settings.keep);

    from.innerHTML = '';
    const own = document.createElement('option');
    own.value = '';
    own.textContent = t('This server');
    from.appendChild(own);
    for (const s of info.servers || []) {
      const o = document.createElement('option');
      o.value = s.folderId;
      o.textContent = t('{name} (another server or PC)', { name: s.name });
      from.appendChild(o);
    }
    if (fromFolder && !(info.servers || []).some((s) => s.folderId === fromFolder)) fromFolder = '';
    from.value = fromFolder;
    from.closest('.field').classList.toggle('hidden', !(info.servers || []).length);

    uploadBtn.disabled = !!moving;
    stopBtn.classList.toggle('hidden', !moving);
    progress.classList.toggle('hidden', !moving);
    if (!moving) fill.style.width = '0%';

    list.innerHTML = '';
    if (info.error) {
      showStatus(t(info.error), true);
    } else if (info.lastError && !moving) {
      showStatus(t('The last upload failed: {why}', { why: t(info.lastError) }), true);
    }
    if (!info.backups.length) {
      const empty = document.createElement('div');
      empty.className = 'bk-empty';
      empty.textContent = fromFolder ? t('That server has no backups in your Drive.') : info.settings.enabled ? t('No cloud backups yet. The next backup is uploaded automatically, or press "Upload newest now".') : t('No cloud backups yet. Turn on "Copy backups to Google Drive".');
      list.appendChild(empty);
      return;
    }
    for (const b of info.backups) {
      const item = document.createElement('div');
      item.className = 'bk-item';
      const main = document.createElement('div');
      main.className = 'bk-item-main';
      const when = document.createElement('div');
      when.className = 'bk-when';
      when.textContent = new Date(b.createdAt).toLocaleString();
      const meta = document.createElement('div');
      meta.className = 'bk-meta';
      const pill = document.createElement('span');
      pill.className = 'pill';
      pill.textContent = t('Google Drive');
      const size = document.createElement('span');
      size.textContent = formatSize(b.size);
      meta.append(pill, size);
      main.append(when, meta);

      const actions = document.createElement('div');
      actions.className = 'bk-item-actions';
      const restore = document.createElement('button');
      restore.type = 'button';
      restore.className = 'ghost small';
      restore.textContent = t('Restore');
      restore.disabled = !!moving || info.running;
      restore.addEventListener('click', () => restoreBackup(b.id));
      actions.append(restore);
      if (!fromFolder) {
        const del = document.createElement('button');
        del.type = 'button';
        del.className = 'ghost small';
        del.textContent = t('Delete');
        del.disabled = !!moving;
        del.addEventListener('click', () => deleteBackup(b.id));
        actions.append(del);
      }
      item.append(main, actions);
      list.appendChild(item);
    }
  }

  async function refreshDrive() {
    try { drive = await window.vp.cloud.state(); } catch { drive = null; }
    render();
  }

  async function refresh() {
    await refreshDrive();
    if (!profileId || !drive || !drive.available) return;
    try { info = await window.vp.cloud.info(profileId, fromFolder || undefined); } catch (err) { info = null; showStatus(clean(err), true); }
    if (info && info.drive) drive = Object.assign({}, drive, info.drive);
    render();
  }

  async function connect() {
    if (connecting || (drive && drive.signingIn)) {
      // Already waiting for Google: this brings the sign-in page back.
      await window.vp.cloud.connect();
      showStatus(t('The Google sign-in page was opened again in your browser. Finish signing in there.'));
      return;
    }
    showStatus(t('A Google sign-in page opened in your browser. Finish signing in there, then come back.'));
    connecting = true;
    render();
    let res;
    try { res = await window.vp.cloud.connect(); } catch (err) { res = { ok: false, error: clean(err) }; }
    connecting = false;
    if (!res || !res.ok) {
      if (res && res.code === 'busy') showStatus(t(res.error));
      else if (res && (res.code === 'cancelled' || res.code === 'denied')) showStatus(t(res.error || ''));
      else showStatus(t((res && res.error) || 'Google Drive was not connected.'), true);
    } else if (profileId) {
      showStatus(t('Google Drive is connected. Turn on "Copy backups to Google Drive" to start.'));
    }
    await refresh();
  }

  async function disconnect() {
    if (!window.confirm(t('Disconnect Google Drive? Uploads stop and VoxelPort forgets the sign-in on this PC. Your backups stay in your Drive.'))) return;
    await window.vp.cloud.disconnect();
    info = null;
    showStatus('');
    await refresh();
  }

  connectBtn.addEventListener('click', connect);
  cancelConnectBtn.addEventListener('click', () => window.vp.cloud.cancelConnect());
  disconnectBtn.addEventListener('click', disconnect);
  if (acctBtn) {
    acctBtn.addEventListener('click', () => {
      if (drive && drive.connected) disconnect();
      else connect();
    });
  }

  async function saveSettings(changes) {
    showStatus('');
    const res = await window.vp.cloud.setSettings(profileId, changes);
    if (!res || !res.ok) showStatus(t((res && res.error) || 'Could not save that.'), true);
    else if (changes.enabled) showStatus(t('Cloud backups are on. The newest backup is being uploaded.'));
    await refresh();
  }
  enabled.addEventListener('change', () => saveSettings({ enabled: enabled.checked }));
  keep.addEventListener('change', () => saveSettings({ keep: Number(keep.value) }));
  from.addEventListener('change', () => { fromFolder = from.value; showStatus(''); refresh(); });

  uploadBtn.addEventListener('click', async () => {
    showStatus('');
    const res = await window.vp.cloud.uploadNow(profileId);
    if (!res || !res.ok) showStatus(t((res && res.error) || 'The upload could not start.'), true);
    await refresh();
  });
  stopBtn.addEventListener('click', () => window.vp.cloud.cancel());

  async function restoreBackup(fileId) {
    showStatus('');
    const res = await window.vp.cloud.restore(profileId, fileId, fromFolder || undefined);
    if (res && res.cancelled) showStatus(t('The backup was downloaded and kept in "Your backups". Nothing was restored.'));
    else if (!res || !res.ok) showStatus(t((res && res.error) || 'The restore failed.'), true);
    else showStatus(t('Restored from Google Drive. You can start the server now. The world from before is saved as a "Before a restore" backup, in case you want it back.'));
    await refresh();
    if (typeof window.openBackupsScreen === 'function' && $('screen-backups').classList.contains('active')) window.openBackupsScreen(profileId);
  }

  async function deleteBackup(fileId) {
    if (!window.confirm(t('Delete this backup from your Google Drive? It cannot be undone.'))) return;
    const res = await window.vp.cloud.remove(profileId, fileId);
    if (!res || !res.ok) showStatus(t((res && res.error) || 'Could not delete it.'), true);
    await refresh();
  }

  // The Backups screen opens for one server: follow it.
  const openBackups = window.openBackupsScreen;
  window.openBackupsScreen = async function (id) {
    if (id !== profileId) { fromFolder = ''; showStatus(''); }
    profileId = id;
    info = null;
    await openBackups(id);
    refresh();
  };

  window.vp.on('cloud:state', (s) => {
    if (!s) return;
    const wasBusy = drive && drive.busy;
    drive = s;
    render();
    if (wasBusy && !s.busy && $('screen-backups').classList.contains('active')) refresh();
  });

  window.vp.on('cloud:progress', (p) => {
    if (!p || p.profileId !== profileId) return;
    if (p.phase === 'uploading' || p.phase === 'downloading') {
      progress.classList.remove('hidden');
      stopBtn.classList.remove('hidden');
      const pct = p.total ? Math.round((p.done / p.total) * 100) : 0;
      fill.style.width = `${pct}%`;
      showStatus(p.phase === 'uploading' ? t('Uploading to Google Drive… {pct}%', { pct }) : t('Downloading from Google Drive… {pct}%', { pct }));
      return;
    }
    if (p.phase === 'uploaded') showStatus(t('Uploaded to Google Drive.'));
    else if (p.phase === 'downloaded') showStatus(t('Downloaded. Checking it before the restore…'));
    else if (p.phase === 'cancelled') showStatus(t('Stopped.'));
    else if (p.phase === 'failed') showStatus(t(p.error || 'The cloud backup failed.'), true);
    if (p.phase !== 'downloaded') refresh();
  });

  // The Account screen card follows the connection too.
  refreshDrive();
  window.onAppState.push(() => { if ($('screen-backups').classList.contains('active')) refresh(); else refreshDrive(); });
})();
