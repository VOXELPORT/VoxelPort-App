'use strict';

// The Plugins & mods screen: what is installed, a search of Modrinth, and Install / Remove. The work happens in the main
// process (addons.js); this only shows it. Everything from Modrinth goes in as text, never as HTML, and there are no
// pictures from the internet (the page may only load its own files).

(function () {
  const adTitle = $('adTitle');
  const adSubtitle = $('adSubtitle');
  const adIntro = $('adIntro');
  const adQuery = $('adQuery');
  const adSearchBtn = $('adSearchBtn');
  const adAnyVersion = $('adAnyVersion');
  const adFolderBtn = $('adFolderBtn');
  const adProgressLine = $('adProgress');
  const adStatus = $('adStatus');
  const adInstalled = $('adInstalled');
  const adRunningNote = $('adRunningNote');
  const adUpdateBadge = $('adUpdateBadge');
  const adCheckUpdatesBtn = $('adCheckUpdatesBtn');
  const adUpdateAllBtn = $('adUpdateAllBtn');
  const adUpdateRunningNote = $('adUpdateRunningNote');
  const adUpdateProgress = $('adUpdateProgress');
  const adUpdateStatus = $('adUpdateStatus');
  const adResults = $('adResults');
  const adMoreBtn = $('adMoreBtn');

  let profileId = null;
  let info = null;
  let updates = []; // [{ id, name, installed, latest, changelog_url? }]
  let checkingUpdates = false;
  let hits = [];
  let more = false;
  let offset = 0;
  let busy = false; // an install, removal or update is running
  let searchToken = 0; // a slow answer to an old search must not replace a newer one
  let updateCheckToken = 0;

  const W = () => window.VPAddons.words(info ? info.type : 'paper', t);

  function showStatus(text, isError) {
    adStatus.textContent = text || '';
    adStatus.style.color = isError ? 'var(--red)' : '';
  }

  function showUpdateStatus(text, isError) {
    if (!adUpdateStatus) return;
    adUpdateStatus.textContent = text || '';
    adUpdateStatus.style.color = isError ? 'var(--red)' : '';
  }

  function setUpdateProgress(text) {
    if (!adUpdateProgress) return;
    adUpdateProgress.textContent = text || '';
    adUpdateProgress.classList.toggle('hidden', !text);
  }

  function updatesById() {
    const map = new Map();
    for (const u of updates) if (u && u.id) map.set(u.id, u);
    return map;
  }

  function installedIds() { return new Set(info ? info.installed.map((a) => a.id) : []); }

  // The first letter shows at once; the real icon replaces it when the main process has fetched it (it fetches
  // for us because this page may not load anything from the internet). No icon, or a failure: the letter stays.
  function avatar(title, icon) {
    const a = document.createElement('div');
    a.className = 'ad-avatar';
    a.textContent = (String(title).trim()[0] || '?').toUpperCase();
    if (icon && window.vp.addons.icon) {
      window.vp.addons.icon(icon).then((src) => {
        if (typeof src !== 'string' || !src.startsWith('data:image/')) return;
        const img = document.createElement('img');
        img.alt = '';
        img.src = src;
        a.textContent = '';
        a.appendChild(img);
      }).catch(() => {});
    }
    return a;
  }

  function row(title, descText, metaText, actionEl, icon, badgeText) {
    const item = document.createElement('div');
    item.className = 'ad-item';
    const main = document.createElement('div');
    main.className = 'ad-main';
    const nameRow = document.createElement('div');
    nameRow.className = 'ad-name-row';
    const name = document.createElement('div');
    name.className = 'ad-name';
    name.textContent = title;
    nameRow.appendChild(name);
    if (badgeText) {
      const badge = document.createElement('span');
      badge.className = 'pill ad-item-badge';
      badge.textContent = badgeText;
      nameRow.appendChild(badge);
    }
    main.appendChild(nameRow);
    if (descText) {
      const d = document.createElement('div');
      d.className = 'ad-desc';
      d.textContent = descText;
      main.appendChild(d);
    }
    if (metaText) {
      const m = document.createElement('div');
      m.className = 'bk-meta';
      m.textContent = metaText;
      main.appendChild(m);
    }
    item.append(avatar(title, icon), main, actionEl);
    return item;
  }

  function renderUpdateControls() {
    const count = updates.length;
    const running = Boolean(info && info.running);
    if (adUpdateBadge) {
      const badgeText = window.VPAddons.updatesBadge(count, t);
      adUpdateBadge.textContent = badgeText;
      adUpdateBadge.classList.toggle('hidden', !badgeText);
    }
    if (adCheckUpdatesBtn) {
      const hasInstalled = Boolean(info && info.installed && info.installed.length);
      adCheckUpdatesBtn.classList.toggle('hidden', !hasInstalled);
      adCheckUpdatesBtn.disabled = busy || checkingUpdates;
      adCheckUpdatesBtn.textContent = checkingUpdates ? t('Checking…') : t('Check for updates');
    }
    if (adUpdateAllBtn) {
      adUpdateAllBtn.classList.toggle('hidden', count === 0);
      adUpdateAllBtn.disabled = busy || checkingUpdates || running;
      adUpdateAllBtn.textContent = count > 1 ? t('Update all ({n})', { n: count }) : t('Update all');
      adUpdateAllBtn.title = running ? t('Stop the server before updating.') : '';
    }
    if (adUpdateRunningNote) {
      adUpdateRunningNote.classList.toggle('hidden', !(running && count > 0));
    }
  }

  function renderInstalled() {
    adInstalled.replaceChildren();
    renderUpdateControls();
    const others = (info && info.others) || [];
    if (!info || (!info.installed.length && !others.length)) {
      const empty = document.createElement('div');
      empty.className = 'bk-empty';
      empty.textContent = t('Nothing installed from here yet.');
      adInstalled.appendChild(empty);
      return;
    }
    const byId = updatesById();
    const running = Boolean(info && info.running);
    for (const a of info.installed) {
      const upd = byId.get(a.id);
      const actions = document.createElement('div');
      actions.className = 'ad-item-actions';
      if (upd) {
        const upBtn = document.createElement('button');
        upBtn.type = 'button';
        upBtn.className = 'primary small';
        upBtn.textContent = t('Update');
        upBtn.disabled = busy || checkingUpdates || running;
        upBtn.title = running ? t('Stop the server before updating.') : '';
        upBtn.addEventListener('click', () => updateOne(upd));
        actions.appendChild(upBtn);
      }
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'ghost small';
      btn.textContent = t('Remove');
      btn.disabled = busy || running;
      btn.title = running ? t('Stop the server before removing.') : '';
      btn.addEventListener('click', () => removeOne(a));
      actions.appendChild(btn);
      const badge = upd ? t('Update: {range}', { range: window.VPAddons.updateVersionLabel(upd, t) }) : '';
      adInstalled.appendChild(row(a.title, '', a.file, actions, a.icon, badge));
    }
    for (const o of others) {
      const tag = document.createElement('span');
      tag.className = 'bk-meta';
      tag.textContent = o.bedrock ? t('Managed by Bedrock support') : t('Added by hand');
      adInstalled.appendChild(row(o.title, '', o.version ? o.version + ' · ' + o.file : o.file, tag));
    }
  }

  function renderResults() {
    adResults.replaceChildren();
    if (!hits.length) {
      const empty = document.createElement('div');
      empty.className = 'bk-empty';
      empty.textContent = t('Nothing found. Try other words, or tick the box above to include ones not marked for this version.');
      adResults.appendChild(empty);
    }
    const have = installedIds();
    for (const h of hits) {
      const btn = document.createElement('button');
      btn.type = 'button';
      const isIn = have.has(h.id);
      btn.className = isIn ? 'ghost small' : 'primary small';
      btn.textContent = isIn ? t('Installed') : t('Install');
      btn.disabled = busy || isIn;
      btn.addEventListener('click', () => installOne(h));
      adResults.appendChild(row(h.title, h.desc, window.VPAddons.hitMeta(h, t), btn, h.icon));
    }
    adMoreBtn.classList.toggle('hidden', !more || !hits.length);
  }

  function render() {
    const w = W();
    adTitle.textContent = w.title;
    adIntro.textContent = w.intro;
    adQuery.placeholder = w.search;
    adFolderBtn.textContent = w.folder;
    adSubtitle.textContent = info
      ? t('From Modrinth · {type} {version}', { type: ({ fabric: 'Fabric', forge: 'Forge', neoforge: 'NeoForge' })[info.type] || 'Paper', version: info.version })
      : '';
    adRunningNote.classList.toggle('hidden', !(info && info.running));
    renderInstalled();
    renderResults();
  }

  async function refreshInfo() {
    try { info = await window.vp.addons.get(profileId); } catch { return; }
    render();
  }

  async function search(more_) {
    const token = ++searchToken;
    if (!more_) { offset = 0; hits = []; }
    adSearchBtn.disabled = true;
    adMoreBtn.disabled = true;
    showStatus(t('Looking on Modrinth…'));
    let res;
    try { res = await window.vp.addons.search(profileId, adQuery.value, adAnyVersion.checked, offset); } catch (err) { res = { ok: false, error: String(err && err.message ? err.message : err) }; }
    if (token !== searchToken) return;
    adSearchBtn.disabled = false;
    adMoreBtn.disabled = false;
    if (!res || !res.ok) {
      showStatus(t("Couldn't reach Modrinth: {detail}", { detail: t((res && res.error) || 'unknown error') }), true);
      render();
      return;
    }
    showStatus('');
    hits = hits.concat(res.hits);
    more = Boolean(res.more);
    offset += res.hits.length;
    renderResults();
  }

  function setBusy(on) {
    busy = on;
    adProgressLine.classList.toggle('hidden', !on);
    if (!on) adProgressLine.textContent = '';
    render();
  }

  async function installOne(hit) {
    if (busy) return;
    setBusy(true);
    showStatus('');
    let res;
    try { res = await window.vp.addons.install(profileId, hit.id, hit.title, hit.icon); } catch (err) { res = { ok: false, error: String(err && err.message ? err.message : err) }; }
    await refreshInfo();
    setBusy(false);
    if (res && res.code === 'exists') showStatus(t('A file named {file} is already in {folder}. Remove it first, or keep using it.', { file: String(res.file || ''), folder: info ? info.folder : '' }), true);
    else if (!res || !res.ok) showStatus(t((res && res.error) || "Couldn't install that."), true);
    else showStatus(window.VPAddons.installedLine(res.installed, res.restartNeeded, t));
  }

  async function removeOne(addon) {
    if (busy) return;
    if (!window.confirm(t('Remove {title}? Its file is deleted from the server.', { title: addon.title }))) return;
    setBusy(true);
    showStatus('');
    let res;
    try { res = await window.vp.addons.remove(profileId, addon.id); } catch (err) { res = { ok: false, error: String(err && err.message ? err.message : err) }; }
    await refreshInfo();
    setBusy(false);
    if (!res || !res.ok) showStatus(t((res && res.error) || "Couldn't remove that."), true);
    else {
      updates = updates.filter((u) => u.id !== addon.id);
      renderInstalled();
      showStatus(t('Removed.'));
    }
  }

  async function checkUpdates({ quiet = false } = {}) {
    if (!profileId || !window.vp.addons.checkUpdates) return;
    if (!info || !info.installed || !info.installed.length) {
      updates = [];
      renderInstalled();
      if (!quiet) showUpdateStatus(t('No managed add-ons installed yet.'));
      return;
    }
    const token = ++updateCheckToken;
    const forId = profileId;
    checkingUpdates = true;
    if (!quiet) showUpdateStatus(t('Checking Modrinth for updates…'));
    renderUpdateControls();
    let res;
    try {
      res = await window.vp.addons.checkUpdates(forId);
    } catch (err) {
      res = { ok: false, error: String(err && err.message ? err.message : err) };
    }
    if (token !== updateCheckToken || forId !== profileId) return;
    checkingUpdates = false;
    if (!res || !res.ok) {
      if (!quiet) showUpdateStatus(t("Couldn't check for updates: {detail}", { detail: t((res && res.error) || 'unknown error') }), true);
      renderInstalled();
      return;
    }
    updates = Array.isArray(res.updates) ? res.updates : [];
    renderInstalled();
    if (!quiet) {
      showUpdateStatus(updates.length
        ? window.VPAddons.updatesBadge(updates.length, t)
        : t('Everything is up to date.'));
    }
  }

  async function updateOne(upd) {
    if (busy || !upd || !profileId) return;
    if (info && info.running) {
      showUpdateStatus(t('Stop the server before updating.'), true);
      return;
    }
    const forId = profileId;
    setBusy(true);
    showUpdateStatus('');
    setUpdateProgress(t('Backing up and updating {name} ({installed} → {latest})…', {
      name: upd.name || upd.id,
      installed: upd.installed || '?',
      latest: upd.latest || '?',
    }));
    let res;
    try {
      res = await window.vp.addons.update(forId, upd.id);
    } catch (err) {
      res = { ok: false, error: String(err && err.message ? err.message : err) };
    }
    setUpdateProgress('');
    if (forId !== profileId) { setBusy(false); return; }
    await refreshInfo();
    setBusy(false);
    if (!res || !res.ok) {
      showUpdateStatus(t("Couldn't update {name}: {detail}", { name: upd.name || upd.id, detail: t((res && res.error) || 'unknown error') }), true);
      return;
    }
    const u = res.updated || upd;
    const backup = res.backup ? t(' Backup saved as {backup}.', { backup: String(res.backup) }) : '';
    showUpdateStatus(t('Updated {name} to {latest}.', { name: u.name || upd.name || upd.id, latest: u.latest || upd.latest || '' }) + backup);
    await checkUpdates({ quiet: true });
  }

  async function updateAll() {
    if (busy || !updates.length || !profileId) return;
    if (info && info.running) {
      showUpdateStatus(t('Stop the server before updating.'), true);
      return;
    }
    const forId = profileId;
    const queue = updates.slice();
    setBusy(true);
    showUpdateStatus('');
    const succeeded = [];
    const failed = [];
    for (let i = 0; i < queue.length; i++) {
      if (forId !== profileId) break;
      const u = queue[i];
      setUpdateProgress(t('Updating {i} of {total}: {name} ({installed} → {latest})…', {
        i: i + 1,
        total: queue.length,
        name: u.name || u.id,
        installed: u.installed || '?',
        latest: u.latest || '?',
      }));
      let res;
      try {
        res = await window.vp.addons.update(forId, u.id);
      } catch (err) {
        res = { ok: false, error: String(err && err.message ? err.message : err) };
      }
      if (res && res.ok) succeeded.push((res.updated && res.updated.name) || u.name || u.id);
      else failed.push(`${u.name || u.id}: ${t((res && res.error) || 'unknown error')}`);
    }
    setUpdateProgress('');
    if (forId !== profileId) { setBusy(false); return; }
    await refreshInfo();
    setBusy(false);
    if (failed.length && succeeded.length) {
      showUpdateStatus(t('Updated {done}, failed {failed}: {errors}', { done: succeeded.length, failed: failed.length, errors: failed.join('; ') }), true);
    } else if (failed.length) {
      showUpdateStatus(t('Update failed: {errors}', { errors: failed.join('; ') }), true);
    } else {
      showUpdateStatus(succeeded.length === 1
        ? t('Updated {name}.', { name: succeeded[0] })
        : t('Updated {n} add-ons.', { n: succeeded.length }));
    }
    await checkUpdates({ quiet: true });
  }

  window.openAddonsScreen = async function openAddonsScreen(id) {
    profileId = id;
    info = null;
    updates = [];
    checkingUpdates = false;
    updateCheckToken++;
    hits = [];
    more = false;
    offset = 0;
    adQuery.value = '';
    showStatus('');
    showUpdateStatus('');
    setUpdateProgress('');
    showScreen('screen-addons');
    await refreshInfo();
    if (info && info.supported) {
      search(false);
      checkUpdates({ quiet: true });
    }
  };

  $('addonsBackBtn').addEventListener('click', () => showScreen('screen-console'));
  adFolderBtn.addEventListener('click', () => { if (profileId) window.vp.addons.openFolder(profileId); });
  if (adCheckUpdatesBtn) adCheckUpdatesBtn.addEventListener('click', () => checkUpdates({ quiet: false }));
  if (adUpdateAllBtn) adUpdateAllBtn.addEventListener('click', () => updateAll());
  adSearchBtn.addEventListener('click', () => search(false));
  adMoreBtn.addEventListener('click', () => search(true));
  adQuery.addEventListener('keydown', (e) => { if (e.key === 'Enter') search(false); });
  adAnyVersion.addEventListener('change', () => search(false));

  window.vp.on('addons:progress', (p) => {
    const line = window.VPAddons.progressLine(p, t);
    if (adUpdateProgress && !adUpdateProgress.classList.contains('hidden')) {
      if (line) adUpdateProgress.textContent = line;
    } else {
      adProgressLine.textContent = line;
    }
  });
  window.onAppState.push(() => { if ($('screen-addons').classList.contains('active')) refreshInfo(); });
})();
