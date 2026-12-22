'use strict';

// Christmas from 10 December to 6 January by this PC's date, switching itself off afterwards: a Santa hat on the logo, a string of
// lights across the window, falling snow, a drawn winter night above the server list (xmas-scene.js) and a ready-made server
// message in a server's settings (settings.js). One button in the sidebar takes the decorations off, and remembers it.
(function (root) {
  function isChristmas(date) {
    const month = date.getMonth();
    const day = date.getDate();
    return (month === 11 && day >= 10) || (month === 0 && day <= 6);
  }
  // What friends see in Minecraft's server list, for the "village fire" look: a snowman flanked by red stars around
  // "Merry Christmas" in white and green (§ starts a colour).
  const MOTD = '§4⛄ §fMerry §aChristmas §4⛄';
  const HIDE_KEY = 'vp.xmas';
  const api = { isChristmas, MOTD, get on() { return isChristmas(new Date()); } };
  root.VPSeason = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;

  const doc = root.document;
  if (!doc || !doc.body || !api.on) return;
  const say = (text, vars) => (root.t ? root.t(text, vars) : text.replace('{name}', (vars && vars.name) || ''));
  const make = (tag, className, text) => {
    const el = doc.createElement(tag);
    el.className = className;
    if (text) el.textContent = text;
    return el;
  };

  const logos = [...doc.querySelectorAll('.side-brand img, .brand-icon')].map((img) => [img, img.getAttribute('src')]);
  let added = []; // what the decorations put on the page, to take off again
  let scene = null;
  let greeting = null;
  let status = null;
  let online = false;
  let name = '';

  const greet = () => {
    if (greeting) greeting.textContent = name ? say('Merry Christmas, {name}!', { name }) : say('Merry Christmas!');
  };
  const follow = () => { // the banner's words and tree follow the server
    const state = root.appState || {};
    const now = Boolean(state.activeServerProfileId) && state.serverStatus === 'online';
    if (status) status.textContent = say(now ? 'Your server is online. Enjoy the holidays!' : 'Start a server and invite your friends for the holidays.');
    if (scene && now !== online) scene.setOnline(now);
    online = now;
  };

  function decorate() {
    doc.documentElement.classList.add('xmas');
    for (const [img] of logos) img.setAttribute('src', 'icon-christmas.svg');

    const lights = make('div', 'xmas-lights');
    lights.setAttribute('aria-hidden', 'true');
    for (let i = 0; i < 90; i++) lights.appendChild(doc.createElement('i'));
    doc.body.appendChild(lights);
    added.push(lights);

    const library = doc.getElementById('screen-library');
    if (library && root.VPXmasScene) {
      const banner = make('div', 'xmas-banner');
      const canvas = make('canvas', '');
      canvas.setAttribute('aria-hidden', 'true');
      const words = make('div', 'xmas-words');
      greeting = make('p', 'xmas-greeting');
      status = make('p', 'xmas-status');
      words.append(greeting, status);
      banner.append(canvas, words);
      library.prepend(banner);
      added.push(banner);
      scene = root.VPXmasScene(canvas, { rows: 105 });
      online = false;
      greet();
      follow();
    }

    if (root.matchMedia && root.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const sky = make('div', 'snow');
    sky.setAttribute('aria-hidden', 'true');
    for (let i = 0; i < 22; i++) {
      const flake = doc.createElement('i');
      flake.style.left = `${Math.random() * 100}vw`;
      flake.style.width = flake.style.height = `${Math.random() < 0.3 ? 5 : 3}px`;
      flake.style.animationDuration = `${9 + Math.random() * 10}s`;
      flake.style.animationDelay = `${-Math.random() * 19}s`;
      sky.appendChild(flake);
    }
    doc.body.appendChild(sky);
    added.push(sky);
  }

  function undecorate() {
    if (scene) scene.destroy();
    scene = greeting = status = null;
    for (const el of added) el.remove();
    added = [];
    doc.documentElement.classList.remove('xmas');
    for (const [img, src] of logos) img.setAttribute('src', src);
  }

  let hidden = false;
  try { hidden = root.localStorage.getItem(HIDE_KEY) === 'off'; } catch { /* storage unavailable: decorated */ }

  const toggle = make('button', 'xmas-toggle');
  toggle.type = 'button';
  const mark = make('span', '', '❄');
  mark.setAttribute('aria-hidden', 'true');
  const caption = make('span', 'words');
  toggle.append(mark, caption);
  const relabel = () => {
    const label = say(hidden ? 'Show decorations' : 'Hide decorations');
    caption.textContent = toggle.title = label;
    toggle.setAttribute('aria-label', label);
  };
  toggle.addEventListener('click', () => {
    hidden = !hidden;
    try { root.localStorage.setItem(HIDE_KEY, hidden ? 'off' : 'on'); } catch { /* not saved */ }
    if (hidden) undecorate(); else decorate();
    relabel();
  });
  const account = doc.getElementById('sideMe');
  if (account) account.before(toggle);
  relabel();
  if (!hidden) decorate();

  if (root.onAppState) root.onAppState.push(follow);
  if (root.vp) {
    const named = (state) => { if (state && state.discordName) { name = state.discordName; greet(); } };
    Promise.resolve(root.vp.discordState && root.vp.discordState()).then(named).catch(() => { /* signed out or offline */ });
    if (root.vp.on) root.vp.on('discord:state', named);
  }
})(typeof window !== 'undefined' ? window : globalThis);
