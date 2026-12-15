'use strict';

// Java server Players screen: online players, admins (ops), banned players, and kick / ban / unban / op / deop.
// Every player name and backend message is untrusted text and is rendered strictly via textContent (never innerHTML).

(function () {
  const NAME_RE = /^[A-Za-z0-9_]{3,16}$/;

  const plSubtitle = $('plSubtitle');
  const plRefreshBtn = $('plRefreshBtn');
  const plStatus = $('plStatus');
  const plConfirmBox = $('plConfirmBox');
  const plConfirmText = $('plConfirmText');
  const plConfirmOk = $('plConfirmOk');
  const plConfirmCancel = $('plConfirmCancel');

  const plOnlineCount = $('plOnlineCount');
  const plStoppedNote = $('plStoppedNote');
  const plPartialNote = $('plPartialNote');
  const plOnlineList = $('plOnlineList');
  const plOnlineEmpty = $('plOnlineEmpty');

  const plOpsList = $('plOpsList');
  const plOpsEmpty = $('plOpsEmpty');
  const plOpInput = $('plOpInput');
  const plOpBtn = $('plOpBtn');

  const plBannedList = $('plBannedList');
  const plBannedEmpty = $('plBannedEmpty');
  const plBanInput = $('plBanInput');
  const plBanBtn = $('plBanBtn');

  let profileId = null;
  let profile = null;
  let state = null; // { running, online, count, partial, banned, ops }
  let busy = false;
  let loadToken = 0;
  let pendingConfirm = null; // { action, name, run }
  let followUpTimer = null;

  function isActive() {
    const el = $('screen-players');
    return Boolean(el && el.classList.contains('active'));
  }

  function showStatus(text, isError) {
    plStatus.textContent = text || '';
    plStatus.style.color = isError ? 'var(--red)' : '';
  }

  function clearConfirm() {
    pendingConfirm = null;
    plConfirmBox.classList.add('hidden');
    plConfirmText.textContent = '';
    plConfirmOk.classList.remove('danger');
  }

  function askConfirm({ message, confirmLabel, danger, onConfirm }) {
    pendingConfirm = { onConfirm };
    plConfirmText.textContent = message;
    plConfirmOk.textContent = confirmLabel;
    plConfirmOk.classList.toggle('danger', Boolean(danger));
    plConfirmBox.classList.remove('hidden');
    plConfirmBox.scrollIntoView({ block: 'nearest' });
    plConfirmCancel.focus();
  }

  function lowerSet(list) {
    const s = new Set();
    if (Array.isArray(list)) {
      for (const n of list) s.add(String(n).toLowerCase());
    }
    return s;
  }

  function makeRow(name, { badge, actions }) {
    const row = document.createElement('div');
    row.className = 'bk-item';

    const main = document.createElement('div');
    main.className = 'bk-item-main';
    const nameRow = document.createElement('div');
    nameRow.className = 'pl-row-name';
    const strong = document.createElement('strong');
    strong.className = 'player-name';
    strong.textContent = name;
    nameRow.appendChild(strong);
    if (badge) {
      const pill = document.createElement('span');
      pill.className = 'pill ' + (badge.cls || '');
      pill.textContent = badge.text;
      nameRow.appendChild(pill);
    }
    main.appendChild(nameRow);

    const actBox = document.createElement('div');
    actBox.className = 'bk-item-actions';
    for (const def of actions) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = def.cls || 'ghost small';
      btn.textContent = def.label;
      btn.disabled = Boolean(busy || def.disabled);
      if (def.title) btn.title = def.title;
      btn.addEventListener('click', def.onClick);
      actBox.appendChild(btn);
    }

    row.append(main, actBox);
    return row;
  }

  function render() {
    const running = Boolean(state && state.running);
    const online = Array.isArray(state && state.online) ? state.online : [];
    const ops = Array.isArray(state && state.ops) ? state.ops : [];
    const banned = Array.isArray(state && state.banned) ? state.banned : [];
    const opNames = lowerSet(ops);

    plRefreshBtn.disabled = busy;
    plStoppedNote.classList.toggle('hidden', running);
    plPartialNote.classList.toggle('hidden', !(running && state && state.partial));

    if (!running) {
      plOnlineCount.textContent = t('Stopped');
    } else {
      const count = typeof state.count === 'number' ? state.count : online.length;
      plOnlineCount.textContent = count === 1 ? t('1 online') : t('{n} online', { n: count });
    }

    // Online players
    plOnlineList.replaceChildren();
    for (const name of online) {
      const isOp = opNames.has(String(name).toLowerCase());
      const actions = [
        {
          label: t('Kick'),
          disabled: !running,
          onClick: () => requestAction('kick', name),
        },
        isOp
          ? {
              label: t('Remove admin'),
              onClick: () => runAction('deop', name),
            }
          : {
              label: t('Make admin'),
              disabled: !running,
              onClick: () => requestAction('op', name),
            },
        {
          label: t('Ban'),
          cls: 'ghost small danger',
          disabled: !running,
          onClick: () => requestAction('ban', name),
        },
      ];
      plOnlineList.appendChild(makeRow(name, {
        badge: isOp ? { text: t('Admin'), cls: 'pl-tag-op' } : null,
        actions,
      }));
    }
    plOnlineEmpty.classList.toggle('hidden', online.length > 0 || !running);

    // Admins (Ops)
    plOpsList.replaceChildren();
    for (const name of ops) {
      plOpsList.appendChild(makeRow(name, {
        badge: { text: t('Admin'), cls: 'pl-tag-op' },
        actions: [
          {
            label: t('Remove admin'),
            onClick: () => runAction('deop', name),
          },
        ],
      }));
    }
    plOpsEmpty.classList.toggle('hidden', ops.length > 0);
    plOpInput.disabled = busy || !running;
    plOpBtn.disabled = busy || !running;
    plOpBtn.title = running ? '' : t('Start the server to add an admin.');

    // Banned players
    plBannedList.replaceChildren();
    for (const name of banned) {
      plBannedList.appendChild(makeRow(name, {
        badge: { text: t('Banned'), cls: 'pl-tag-ban' },
        actions: [
          {
            label: t('Unban'),
            onClick: () => runAction('unban', name),
          },
        ],
      }));
    }
    plBannedEmpty.classList.toggle('hidden', banned.length > 0);
    plBanInput.disabled = busy || !running;
    plBanBtn.disabled = busy || !running;
    plBanBtn.title = running ? '' : t('Start the server to ban a player.');
  }

  async function refresh({ quiet = false } = {}) {
    if (!profileId || !window.vp.players || !window.vp.players.list) return;
    const token = ++loadToken;
    const forId = profileId;
    let res;
    try {
      res = await window.vp.players.list(forId);
    } catch (err) {
      res = { ok: false, error: String(err && err.message ? err.message : err) };
    }
    if (token !== loadToken || forId !== profileId) return;
    if (!res || !res.ok) {
      if (!quiet) showStatus(t((res && res.error) || 'Could not load players.'), true);
      return;
    }
    state = res;
    render();
  }

  function validateName(raw) {
    const name = String(raw || '').trim();
    if (!NAME_RE.test(name)) {
      showStatus(t('Enter a valid Minecraft username (3–16 letters, numbers or underscore).'), true);
      return null;
    }
    return name;
  }

  function requestAction(action, rawName) {
    const name = validateName(rawName);
    if (!name) return;
    if (action === 'kick') {
      askConfirm({
        message: t('Kick {name}? They will be disconnected from the server.', { name }),
        confirmLabel: t('Confirm kick'),
        danger: false,
        onConfirm: () => runAction('kick', name),
      });
      return;
    }
    if (action === 'ban') {
      askConfirm({
        message: t('Ban {name}? They will not be able to join again until you unban them.', { name }),
        confirmLabel: t('Confirm ban'),
        danger: true,
        onConfirm: () => runAction('ban', name),
      });
      return;
    }
    if (action === 'op') {
      askConfirm({
        message: t('Make {name} an admin? Admins can run every command, including stopping the server.', { name }),
        confirmLabel: t('Make admin'),
        danger: false,
        onConfirm: () => runAction('op', name),
      });
      return;
    }
    runAction(action, name);
  }

  function successMessage(action, name, sent) {
    if (action === 'kick') return t('Sent kick for {name}.', { name });
    if (action === 'ban') return t('Sent ban for {name}.', { name });
    if (action === 'unban') return sent ? t('Sent unban for {name}.', { name }) : t('Unbanned {name}.', { name });
    if (action === 'op') return t('Made {name} an admin.', { name });
    if (action === 'deop') return sent ? t('Removed admin from {name}.', { name }) : t('Removed {name} from admins.', { name });
    return t('Done.');
  }

  async function runAction(action, rawName) {
    if (busy || !profileId) return;
    const name = validateName(rawName);
    if (!name) return;
    const fn = window.vp.players && window.vp.players[action];
    if (typeof fn !== 'function') return;

    clearConfirm();
    const forId = profileId;
    busy = true;
    showStatus('');
    render();
    let res;
    try {
      res = await fn(forId, name);
    } catch (err) {
      res = { ok: false, error: String(err && err.message ? err.message : err) };
    }
    busy = false;
    if (forId !== profileId) return;
    if (!res || !res.ok) {
      showStatus(t((res && res.error) || 'Action failed.'), true);
      render();
      return;
    }
    if (action === 'op') plOpInput.value = '';
    if (action === 'ban') plBanInput.value = '';
    showStatus(successMessage(action, name, Boolean(res.sent)));
    await refresh({ quiet: true });
    if (res.sent) {
      clearTimeout(followUpTimer);
      followUpTimer = setTimeout(() => {
        if (forId === profileId && isActive()) refresh({ quiet: true });
      }, 900);
    }
  }

  plConfirmOk.addEventListener('click', () => {
    const fn = pendingConfirm && pendingConfirm.onConfirm;
    clearConfirm();
    if (fn) fn();
  });
  plConfirmCancel.addEventListener('click', clearConfirm);
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && pendingConfirm && isActive()) clearConfirm();
  });

  plRefreshBtn.addEventListener('click', () => {
    showStatus('');
    refresh({ quiet: false });
  });
  plOpBtn.addEventListener('click', () => requestAction('op', plOpInput.value));
  plOpInput.addEventListener('keydown', (e) => { if (e.key === 'Enter') plOpBtn.click(); });
  plBanBtn.addEventListener('click', () => requestAction('ban', plBanInput.value));
  plBanInput.addEventListener('keydown', (e) => { if (e.key === 'Enter') plBanBtn.click(); });

  window.openPlayersScreen = async function openPlayersScreen(id) {
    profileId = id;
    profile = await window.vp.server.get(id);
    if (!profile || window.VPBedrockServer.isProfile(profile)) {
      showScreen('screen-console');
      return;
    }
    clearConfirm();
    clearTimeout(followUpTimer);
    state = null;
    plSubtitle.textContent = profile.name || '';
    plOpInput.value = '';
    plBanInput.value = '';
    showStatus('');
    showScreen('screen-players');
    await refresh({ quiet: false });
  };

  $('playersBackBtn').addEventListener('click', () => {
    clearConfirm();
    showScreen('screen-console');
  });
  $('srvPlayersBtn').addEventListener('click', () => {
    if (window.managingProfileId) window.openPlayersScreen(window.managingProfileId);
  });

  window.onAppState.push(() => { if (isActive()) refresh({ quiet: true }); });
  window.vp.on('server:playerNames', () => { if (isActive()) refresh({ quiet: true }); });
  window.vp.on('server:players', () => { if (isActive()) refresh({ quiet: true }); });
  window.vp.on('server:status', () => { if (isActive()) refresh({ quiet: true }); });
})();
