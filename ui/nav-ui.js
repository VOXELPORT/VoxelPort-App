'use strict';

// The app's frame: the sidebar (which screen group is open, and who is signed in) and the tabs along the top of every
// screen that belongs to one server. The screens themselves are unchanged: the tabs press the same buttons the server
// screen always had (Settings, Backups, Friends only, Plugins, Files), so each screen still loads its own data.
(() => {
  const $ = (id) => document.getElementById(id);
  const tr = (s, v) => (window.t ? window.t(s, v) : s);

  // ─── Sidebar ──────────────────────────────────────────────────────────────────────────────────────
  const GROUP = {
    'screen-account': 'account', 'screen-support': 'support', 'screen-app-settings': 'settings',
  };
  const navButtons = [...document.querySelectorAll('.side-nav [data-nav]')];
  function markNav(id) {
    const group = GROUP[id] || 'servers';
    for (const b of navButtons) {
      if (b.dataset.nav === group) b.setAttribute('aria-current', 'page');
      else b.removeAttribute('aria-current');
    }
  }
  const press = (id) => { const el = $(id); if (el) el.click(); };
  const go = {
    servers: () => window.showScreen('screen-library'),
    account: () => window.openAccount && window.openAccount(),
    support: () => press('supportLink'),
    settings: () => press('appSettingsLink'),
  };
  for (const b of navButtons) b.addEventListener('click', () => go[b.dataset.nav]());
  $('sideMe').addEventListener('click', () => go.account());

  // ─── Server tabs ──────────────────────────────────────────────────────────────────────────────────
  const SERVER_SCREENS = ['screen-console', 'screen-players', 'screen-settings', 'screen-backups', 'screen-friends', 'screen-addons', 'screen-files'];
  const TABS = [
    { screen: 'screen-console', label: 'Console', open: () => window.showScreen('screen-console') },
    { screen: 'screen-players', label: 'Players', button: 'srvPlayersBtn' },
    { screen: 'screen-settings', label: 'Settings', button: 'srvSettingsBtn' },
    { screen: 'screen-backups', label: 'Backups', button: 'srvBackupsBtn' },
    { screen: 'screen-friends', label: 'Friends', button: 'srvFriendsBtn' },
    { screen: 'screen-addons', button: 'srvAddonsBtn' }, // "Plugins" or "Mods": the label follows the server's button
    { screen: 'screen-files', label: 'Files', button: 'srvFilesBtn' },
  ];
  function renderTabs(active) {
    const section = $(active);
    if (!section) return;
    let bar = section.querySelector(':scope > .server-tabs');
    if (!bar) {
      bar = document.createElement('div');
      bar.className = 'server-tabs';
      section.prepend(bar);
      section.classList.add('has-tabs');
    }
    const crumb = document.createElement('div');
    crumb.className = 'server-tabs-crumb';
    const back = document.createElement('button');
    back.type = 'button';
    back.textContent = tr('Servers');
    back.addEventListener('click', () => window.showScreen('screen-library'));
    crumb.append(back, ' / ', ($('mgName') && $('mgName').textContent) || '');
    const name = document.createElement('div');
    name.className = 'server-tabs-name';
    name.textContent = ($('mgName') && $('mgName').textContent) || '';
    const list = document.createElement('div');
    list.setAttribute('role', 'tablist');
    list.setAttribute('aria-label', tr('Server sections'));
    for (const tab of TABS) {
      const source = tab.button && $(tab.button);
      if (tab.button && (!source || source.classList.contains('hidden'))) continue;
      const b = document.createElement('button');
      b.type = 'button';
      b.setAttribute('role', 'tab');
      b.setAttribute('aria-selected', String(tab.screen === active));
      b.textContent = tab.label ? tr(tab.label) : source.textContent;
      b.addEventListener('click', () => { if (tab.screen !== active) (tab.open || (() => source.click()))(); });
      list.append(b);
    }
    bar.replaceChildren(crumb, name, list);
  }

  // Every screen change goes through showScreen: mark the sidebar and draw the server tabs.
  const show = window.showScreen;
  window.showScreen = function showScreenFramed(id) {
    const previous = document.querySelector('.screen.active');
    const previousTab = previous?.querySelector('.server-tabs [aria-selected="true"]')?.getBoundingClientRect();
    show(id);
    markNav(id);
    if (!SERVER_SCREENS.includes(id)) return;
    renderTabs(id);
    if (!previousTab || previous.id === id || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const selected = $(id).querySelector('.server-tabs [aria-selected="true"]');
    if (!selected) return;
    const next = selected.getBoundingClientRect();
    const start = next.width && Math.abs(previousTab.top - next.top) < 2
      ? `translateX(${previousTab.left - next.left}px) scaleX(${previousTab.width / next.width})`
      : 'scaleX(0)';
    selected.animate([{ transform: start }, { transform: 'none' }], {
      pseudoElement: '::after', duration: 220, easing: 'ease-out',
    });
  };
  markNav((document.querySelector('.screen.active') || {}).id);
  // The server's name and its Plugins/Mods button are filled in just after the screen opens: draw the tabs again then.
  const redraw = () => { const active = document.querySelector('.screen.active'); if (active && SERVER_SCREENS.includes(active.id)) renderTabs(active.id); };
  const watch = new MutationObserver(redraw);
  if ($('mgName')) watch.observe($('mgName'), { childList: true, characterData: true, subtree: true });
  if ($('srvAddonsBtn')) watch.observe($('srvAddonsBtn'), { attributes: true, attributeFilter: ['class'], childList: true, characterData: true, subtree: true });
  if ($('srvPlayersBtn')) watch.observe($('srvPlayersBtn'), { attributes: true, attributeFilter: ['class'] });

  // ─── Who is signed in ─────────────────────────────────────────────────────────────────────────────
  const RANKS = { free: 'Free', supporter: '★ Supporter', supporter_plus: '★ Supporter+' };
  /** Draws a Discord picture into an .avatar element: the picture when there is one, else the name's first letter. */
  window.paintAvatar = function paintAvatar(el, url, name) {
    el.replaceChildren();
    if (url && /^https:\/\/cdn\.discordapp\.com\/avatars\//.test(url)) {
      const img = document.createElement('img');
      img.alt = '';
      img.referrerPolicy = 'no-referrer';
      img.src = url;
      img.addEventListener('error', () => { el.replaceChildren(document.createTextNode(((name || '?').trim()[0] || '?').toUpperCase())); });
      el.append(img);
    } else {
      el.textContent = ((name || '?').trim()[0] || '?').toUpperCase();
    }
  };
  function renderMe(s) {
    const signedIn = !!(s && s.discordName);
    window.paintAvatar($('sideAvatar'), signedIn ? s.avatar : null, signedIn ? s.discordName : '?');
    $('sideName').textContent = signedIn ? s.discordName : tr('Not signed in');
    const rank = signedIn && s.rank && s.rank !== 'free' ? RANKS[s.rank] || s.rank : '';
    const plan = signedIn && s.planName && s.planName !== 'Free' ? s.planName : '';
    const line = $('sideRank');
    line.textContent = signedIn ? (rank || plan || tr('Free')) : tr('Sign in with Discord');
    line.classList.toggle('ranked', !!rank);
  }
  window.vp.on('discord:state', renderMe);
  window.vp.discordState().then(renderMe).catch(() => {});
})();
