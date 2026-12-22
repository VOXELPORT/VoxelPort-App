// VoxelPort's second Christmas look, "the village fire": a flickering block campfire with rising embers, a creeper in a
// Santa hat, a lit tree, lanterns in the snow, a big moon and shooting stars. No aurora, no Santa flight — that was
// the first look. All drawn here, no images. Same API as xmas-scene.js (the website keeps using that one):
// root.VPXmasScene(canvas, opts) → { setLit, setOnline, slots, destroy }. Loaded after xmas-scene.js, it takes its place.
(function (root) {
  'use strict';

  const BULBS = [['#5fd38a', '#5bc0ff', '#ffd166', '#e879f0'], ['#fff3c4', '#5fd38a'], ['#ff7a2f', '#fff3c4'], ['#e879f0', '#5bc0ff', '#7ff0d0']];

  function seeded(seed) {
    let s = seed;
    return () => (s = (s * 48271) % 2147483647) / 2147483647;
  }

  function create(canvas, options) {
    const opts = options || {};
    const ctx = canvas.getContext('2d');
    const back = document.createElement('canvas');
    const b = back.getContext('2d');
    const still = root.matchMedia && root.matchMedia('(prefers-reduced-motion: reduce)').matches;
    let W = 0; let H = 0; let floor = []; let lanterns = []; let candles = []; let treeLights = [];
    let tree = null; let creeper = null; let fire = null; let stars = []; let flakes = []; let sparks = []; let shooting = null;
    let target = opts.lit === undefined ? Infinity : opts.lit; let shown = 0; let t = 0; let palette = 0; let online = false;
    let onScreen = true; let raf = 0; let last = 0; let dead = false;

    const box = (c, color, x, y, w, h) => { c.fillStyle = color; c.fillRect(Math.round(x), Math.round(y), Math.round(w), Math.round(h)); };
    const disc = (c, color, cx, cy, r) => { for (let y = -r; y <= r; y++) { const w = Math.round(Math.sqrt(r * r - y * y + r * 0.6)); box(c, color, cx - w, cy + y, w * 2 + 1, 1); } };
    const groundAt = (x) => floor[Math.max(0, Math.min(floor.length - 1, Math.floor(x / 6)))];
    const flatten = (x, width) => { const y = groundAt(x + width / 2); for (let i = Math.floor(x / 6); i <= Math.floor((x + width) / 6); i++) if (i >= 0 && i < floor.length) floor[i] = y; return y; };

  // ─── Scenery that never moves, drawn once ────────────────────────────────────────────────────────────────────────
    function sky() {
      const stops = [[10, 26, 42], [20, 44, 66], [46, 76, 94]];
      for (let y = 0; y < H; y += 3) {
        const p = Math.min(1, y / (H * 0.9)) * 2;
        const i = Math.min(1, Math.floor(p));
        const mix = stops[i].map((v, k) => Math.round(v + (stops[i + 1][k] - v) * (p - i)));
        box(b, `rgb(${mix})`, 0, y, W, 3);
      }
      const mx = Math.round(W * (opts.moonAt || 0.84)); const my = Math.round(W >= 250 ? Math.max(14, H * 0.15) : 22);
      disc(b, 'rgba(244,241,216,.06)', mx, my, 22);
      disc(b, 'rgba(244,241,216,.09)', mx, my, 16);
      disc(b, '#f4f1d8', mx, my, 11);
      for (const [dx, dy, r] of [[-4, -3, 3], [4, 4, 2], [3, -5, 2], [-5, 5, 2], [0, 1, 2]]) disc(b, '#d9d5b6', mx + dx, my + dy, r);
    }

    function ridge(base, amp, step, color, cap, rand) {
      const peaks = [];
      for (let x = -30; x < W + 60; x += 34 + Math.floor(rand() * 48)) peaks.push({ x, y: base - amp * (0.45 + rand() * 0.55) });
      for (let x = 0; x < W; x += step) {
        let y = base; let summit = null;
        for (const p of peaks) { const at = p.y + Math.abs(x + step / 2 - p.x) * 0.6; if (at < y) { y = at; summit = p.y; } }
        y = Math.round(y / 2) * 2;
        box(b, color, x, y, step, H - y);
        const snowEnd = summit === null ? 0 : summit + 8 + ((x / step) % 2) * 3;
        if (cap && snowEnd > y) { box(b, cap, x, y, step, snowEnd - y); box(b, '#a8d8d0', x, y, step, 1); }
      }
    }

    function pine(x, base, height, dark) {
      const green = dark ? '#0f2f45' : '#175844';
      const edge = dark ? '#3f6f86' : '#d8f4ee';
      box(b, dark ? '#0a2136' : '#5a3b26', x - 1, base - 3, 2, 3);
      for (let y = 0; y < height; y++) {
        const half = 1 + Math.floor(((y % Math.ceil(height / 3)) + y * 0.45) * 0.55);
        const at = base - 3 - height + y;
        box(b, green, x - half, at, half * 2, 1);
        if ((y + 1) % Math.ceil(height / 3) === 0) { box(b, edge, x - half, at, 2, 1); box(b, edge, x + half - 2, at, 2, 1); }
      }
      box(b, edge, x - 1, base - 3 - height, 2, 1);
    }

    function campfire(cx) {
      const base = flatten(cx - 10, 20);
      for (const [dx, w] of [[-9, 4], [-3, 4], [3, 4], [7, 3]]) { // a ring of stones
        box(b, '#5c6478', cx + dx, base - 2, w, 3); box(b, '#8b93a8', cx + dx, base - 2, w, 1);
      }
      box(b, '#5a3b26', cx - 8, base - 5, 16, 3); box(b, '#6f4528', cx - 4, base - 7, 8, 3); // crossed logs
      fire = { x: cx, y: base - 5 };
    }

    function bigTree(cx) {
      const tiers = H < 96 ? 3 : 4;
      const base = flatten(cx - 20, 40); const height = tiers * 10 + 8;
      box(b, '#5a3b26', cx - 3, base - 11, 6, 11);
      for (let tier = 0; tier < tiers; tier++) {
        const top = base - 7 - height + tier * 10; const wide = 7 + tier * 4;
        for (let y = 0; y < 15; y++) {
          const half = 1 + Math.round((y / 14) * wide);
          box(b, '#1f6b49', cx - half, top + y, half * 2, 1);
          box(b, '#175239', cx + Math.round(half * 0.35), top + y, half - Math.round(half * 0.35), 1);
          if (y > 2 && y % 3 === 0 && half > 4) for (let k = -half + 3; k < half - 2; k += 7) treeLights.push({ x: cx + k + (y % 2), y: top + y });
        }
        for (let k = -wide; k <= wide; k += 5) box(b, '#eef6ff', cx + k - 1, top + 14 + (Math.abs(k) % 2), 3, 1);
      }
      for (const [dx, dy, color] of [[-9, -20, '#ff5d55'], [7, -28, '#ffd166'], [-4, -37, '#5bc0ff'], [11, -13, '#e879f0'], [-13, -11, '#5fd38a'], [2, -15, '#eef6ff']]) box(b, color, cx + dx, base + dy, 2, 2);
      tree = { x: cx, top: base - 7 - height, base };
      gift(cx - 19, base, 7, '#d2413a', '#f2c14e'); gift(cx - 11, base, 5, '#5bc0ff', '#eef6ff'); gift(cx + 9, base, 6, '#f2c14e', '#d2413a');
    }

    function creeperAt(cx) {
      const base = flatten(cx - 7, 14); const G = '#4fae6e'; const G2 = '#3e8f52'; const G3 = '#2f6e3f'; const F = '#10221a';
      box(b, G2, cx - 6, base - 4, 4, 4); box(b, G2, cx + 2, base - 4, 4, 4); box(b, G3, cx - 1, base - 3, 3, 3); // legs
      box(b, G, cx - 4, base - 16, 8, 12); box(b, G2, cx + 1, base - 16, 3, 12); // body
      const hy = base - 26;
      box(b, G, cx - 5, hy, 10, 10); box(b, G2, cx + 2, hy, 3, 10); // head
      box(b, F, cx - 4, hy + 3, 2, 2); box(b, F, cx + 2, hy + 3, 2, 2); // eyes
      box(b, F, cx - 1, hy + 5, 2, 3); box(b, F, cx - 3, hy + 6, 2, 2); box(b, F, cx + 1, hy + 6, 2, 2); // mouth
      box(b, '#f2f7fd', cx - 5, hy - 1, 10, 2); // white brim over the head
      box(b, '#d2413a', cx - 4, hy - 3, 8, 2); box(b, '#d2413a', cx - 2, hy - 5, 6, 2); box(b, '#d2413a', cx + 1, hy - 7, 4, 2); // the hat leans right
      disc(b, '#f2f7fd', cx + 4, hy - 9, 2); // pom-pom
      creeper = { x: cx, head: hy };
      gift(cx - 13, base, 6, '#5bc0ff', '#eef6ff'); gift(cx + 10, base, 5, '#d2413a', '#ffd166');
    }

    function snowman(cx) {
      const base = flatten(cx - 8, 16);
      disc(b, '#f2f7fd', cx, base - 5, 6); disc(b, '#f2f7fd', cx, base - 13, 4); disc(b, '#f2f7fd', cx, base - 19, 3);
      box(b, '#c3d6ee', cx + 3, base - 7, 2, 5);
      box(b, '#d2413a', cx - 4, base - 17, 9, 2); box(b, '#d2413a', cx + 2, base - 16, 2, 5);
      box(b, '#1a1d29', cx - 4, base - 23, 9, 2); box(b, '#1a1d29', cx - 2, base - 27, 5, 4); box(b, '#d2413a', cx - 2, base - 24, 5, 1);
      box(b, '#1a1d29', cx - 2, base - 20, 1, 1); box(b, '#1a1d29', cx + 1, base - 20, 1, 1); box(b, '#ff9430', cx, base - 19, 4, 1);
      box(b, '#5a3b26', cx - 10, base - 14, 6, 1); box(b, '#5a3b26', cx + 5, base - 14, 6, 1); box(b, '#5a3b26', cx - 10, base - 16, 1, 2); box(b, '#5a3b26', cx + 10, base - 16, 1, 2);
    }

    function lamp(x) {
      const base = groundAt(x);
      box(b, '#2b2f3d', x, base - 17, 2, 17); box(b, '#2b2f3d', x - 2, base - 24, 6, 7); box(b, '#eef6ff', x - 2, base - 26, 6, 2); box(b, '#22314f', x - 1, base - 23, 4, 5);
      lanterns.push({ x: x - 1, y: base - 23 });
    }

    function candle(x) {
      const base = groundAt(x);
      box(b, '#2b2f3d', x, base - 6, 5, 6); box(b, '#eef6ff', x, base - 7, 5, 1); box(b, '#22314f', x + 1, base - 5, 3, 3);
      candles.push({ x: x + 1, y: base - 5 });
    }

    function gift(x, base, size, paper, ribbon) {
      box(b, paper, x, base - size, size, size);
      box(b, ribbon, x + Math.floor(size / 2), base - size, 1, size); box(b, ribbon, x, base - size + 1, size, 1);
      box(b, ribbon, x + Math.floor(size / 2) - 2, base - size - 2, 2, 2); box(b, ribbon, x + Math.floor(size / 2) + 1, base - size - 2, 2, 2);
    }

    function terrain() {
      for (let i = 0; i < floor.length; i++) {
        const x = i * 6; const y = floor[i];
        box(b, '#4a3a4f', x, y, 6, H - y); // the ground reads a little plum against the teal night
        for (let by = y + 6, n = 0; by < H; by += 6, n++) {
          box(b, (i + n) % 2 ? '#3e2f42' : '#55435a', x, by, 6, 6);
          box(b, '#332639', x, by, 6, 1);
        }
        box(b, '#f2f7fd', x, y, 6, 5); box(b, '#bfe0e8', x, y + 4, 6, 1);
        if ((i * 7) % 5 < 2) box(b, '#f2f7fd', x + 1, y + 5, 2, 2);
      }
    }

    function build() {
      const rand = seeded(251225);
      lanterns = []; candles = []; treeLights = []; tree = creeper = fire = null;
      const wide = W >= 250;
      const low = H - (opts.ground || 16);
      floor = [];
      let y = low;
      for (let i = 0; i <= Math.ceil(W / 6); i++) {
        if (i % 3 === 0) y = low - Math.round(rand() * 2) * 4 - (i * 6 > W * 0.55 && wide ? 4 : 0);
        floor.push(y);
      }
      sky();
      stars = [];
      for (let i = 0; i < (W * H) / 520; i++) {
        const star = { x: Math.floor(rand() * W), y: Math.floor(rand() * H * 0.6), p: rand() * 6.28 };
        if (i % 3) box(b, rand() > 0.8 ? '#fff6d0' : '#a8cfe8', star.x, star.y, 1, 1); else stars.push(star);
      }
      ridge(low - Math.min(30, H * 0.13), Math.min(48, H * 0.24), 4, '#123049', '#5f86a8', rand);
      ridge(low - Math.min(10, H * 0.04), 18, 4, '#0c1f33', null, rand);
      for (let x = 6; x < W; x += 10 + Math.floor(rand() * 14)) pine(x, low - 8 + Math.floor(rand() * 8), 8 + Math.floor(rand() * 9), true);

      const at = (f) => Math.round(W * f);
      const places = wide
        ? { fire: 0.4, man: 0.83, tree: 0.65, creeper: 0.545, pines: [0.02, 0.09, 0.23, 0.3, 0.48, 0.95], lamps: [0.16, 0.92], rings: [0.4] }
        : { fire: 0.3, man: 0.84, tree: 0.62, creeper: 0.5, pines: [0.04, 0.2, 0.78, 0.97], lamps: [0.1, 0.9], rings: [0.3] };
      campfire(at(places.fire));
      flatten(at(places.tree) - 20, 40);
      flatten(at(places.creeper) - 7, 14);
      flatten(at(places.man) - 8, 16);
      terrain();
      for (const f of places.pines) pine(at(f), groundAt(at(f)) + 2, 14 + Math.floor(rand() * 10), false);
      for (const f of places.rings) { candle(at(f) - 15); candle(at(f) + 15); } // lanterns ring the fire
      for (const f of places.lamps) lamp(at(f));
      bigTree(at(places.tree));
      creeperAt(at(places.creeper));
      snowman(at(places.man));

      flakes = [];
      const count = Math.max(40, Math.min(220, Math.round((W * H) / 420)));
      for (let i = 0; i < count; i++) flakes.push({ x: rand() * W, y: rand() * H, v: 0.12 + rand() * 0.45, p: rand() * 6.28, s: rand() > 0.92 ? 2 : 1 });
    }

  // ─── What moves ──────────────────────────────────────────────────────────────────────────────────────────────────
    const slots = () => lanterns.length + candles.length;

    function flames() {
      const flick = Math.sin(t * 0.23) * 1.2 + Math.sin(t * 0.53 + 1) * 0.8;
      disc(ctx, `rgba(255,160,70,${(0.09 + 0.03 * Math.sin(t * 0.41)).toFixed(3)})`, fire.x, fire.y + 2, 13 + Math.round(flick));
      for (const [fx, h] of [[fire.x - 3, 5 + flick], [fire.x, 8 + flick * 1.3], [fire.x + 3, 5 - flick * 0.5]]) {
        const hh = Math.max(3, Math.round(h));
        box(ctx, '#ff7a2f', fx - 1, fire.y - hh, 3, hh + 2);
        box(ctx, '#ffb347', fx, fire.y - hh + 1, 1, hh);
        box(ctx, '#fff3c4', fx, fire.y - hh + 2, 1, Math.max(1, hh - 2));
      }
      if ((online ? t % 2 : t % 4) === 0) sparks.push({ x: fire.x - 2 + Math.random() * 5, y: fire.y - 8, vx: (Math.random() - 0.5) * 0.25, vy: -0.25 - Math.random() * 0.2, life: 24, color: Math.random() > 0.5 ? '#ffb347' : '#ff7a2f' });
    }

    function step() {
      if (shown < Math.min(target, slots()) && t > 20 && t % 3 === 0) shown++;
      if (shown > Math.min(target, slots())) shown = Math.min(target, slots());
      for (const f of flakes) { f.y += f.v * f.s; f.x += Math.sin(t * 0.03 + f.p) * 0.18 + 0.05; if (f.y > H) { f.y = -2; f.x = (f.x + 37) % W; } if (f.x > W) f.x -= W; }
      if (online && tree && t % 45 === 0) burst(tree.x, tree.top - 3, 8);
      if (shooting) { shooting.x += 4; shooting.y += 1.6; if (--shooting.life <= 0) shooting = null; }
      for (const s of sparks) { s.x += s.vx; s.y += s.vy; s.life--; }
      sparks = sparks.filter((s) => s.life > 0);
    }

    function burst(x, y, n, colors) {
      const cols = colors || BULBS[palette];
      for (let i = 0; i < n; i++) { const a = (i / n) * 6.28; const v = 0.35 + Math.random() * 0.6; sparks.push({ x, y, vx: Math.cos(a) * v, vy: Math.sin(a) * v, life: 16 + Math.random() * 16, color: cols[i % cols.length] }); }
    }

    function draw() {
      ctx.drawImage(back, 0, 0);
      for (const s of stars) if (Math.sin(t * 0.07 + s.p) > 0.2) box(ctx, '#ffffff', s.x, s.y, 1, 1);
      if (shooting) for (let i = 0; i < 7; i++) box(ctx, `rgba(255,255,255,${1 - i / 7})`, shooting.x - i * 3, shooting.y - i * 1.2, 2, 1);
      if (fire) flames();

      // The ring of lanterns and candles lights up one by one.
      const shapes = [[lanterns, 4, 5], [candles, 3, 3]];
      let i = 0;
      for (const [list, wide, tall] of shapes) for (const w of list) {
        if (i >= shown) break;
        const flicker = Math.sin(t * 0.11 + i * 2.1) > 0.82 ? '#ffd98f' : '#ffc56b';
        i++;
        box(ctx, 'rgba(255,190,95,.16)', w.x - 3, w.y - 3, wide + 6, tall + 6);
        box(ctx, flicker, w.x, w.y, wide, tall);
        if (list === candles) box(ctx, 'rgba(255,200,120,.35)', w.x - 3, groundAt(w.x), wide + 6, 2);
      }
      const colours = BULBS[palette];
      const beat = Math.floor(t / 14);
      treeLights.forEach((l, i) => {
        const on = (i * 7 + beat) % 4 !== 0;
        const colour = colours[(i + (online ? beat : 0)) % colours.length];
        if (on) box(ctx, `${colour}44`, l.x - 1, l.y - 1, 4, 4);
        box(ctx, on ? colour : '#0f3a29', l.x, l.y, 2, 2);
      });
      if (tree) {
        const glow = online || Math.sin(t * 0.08) > 0 ? 'rgba(255,214,102,.28)' : 'rgba(255,214,102,.14)';
        disc(ctx, glow, tree.x, tree.top - 3, 7);
        box(ctx, '#ffd166', tree.x - 1, tree.top - 8, 2, 11); box(ctx, '#ffd166', tree.x - 5, tree.top - 4, 10, 2); box(ctx, '#ffd166', tree.x - 3, tree.top - 6, 6, 6); box(ctx, '#fff3c4', tree.x - 1, tree.top - 4, 2, 2);
      }
      for (const s of sparks) box(ctx, s.color, s.x, s.y, s.life > 14 ? 2 : 1, s.life > 14 ? 2 : 1);
      for (const f of flakes) box(ctx, f.s === 2 ? '#ffffff' : 'rgba(233,242,255,.75)', f.x, f.y, f.s, f.s);
    }

  // ─── Size, clock and taps ────────────────────────────────────────────────────────────────────────────────────────
    function resize() {
      const cssW = canvas.clientWidth; const cssH = canvas.clientHeight;
      if (!cssW || !cssH) return;
      const scale = Math.max(2, Math.min(5, Math.round(cssH / (opts.rows || 190)), Math.floor(cssW / 190) || 2));
      const w = Math.ceil(cssW / scale); const h = Math.ceil(cssH / scale);
      if (w === W && h === H) return;
      W = w; H = h;
      canvas.width = back.width = W; canvas.height = back.height = H;
      build();
      if (still) { shown = Math.min(target, slots()); t = 30; }
      draw();
    }

    function frame(now) {
      if (dead) return;
      raf = root.requestAnimationFrame(frame);
      if (!onScreen || !W || now - last < 32) return;
      last = now; t++; step(); draw();
    }

    const point = (e) => { const r = canvas.getBoundingClientRect(); return { x: ((e.clientX - r.left) / r.width) * W, y: ((e.clientY - r.top) / r.height) * H }; };
    const onTree = (p) => tree && Math.abs(p.x - tree.x) < 22 && p.y > tree.top - 10 && p.y < tree.base;
    const onCreeper = (p) => creeper && Math.abs(p.x - creeper.x) < 13 && p.y > creeper.head - 12 && p.y < creeper.head + 26;
    const click = (e) => {
      const p = point(e);
      if (onTree(p)) { palette = (palette + 1) % BULBS.length; burst(tree.x, tree.top + 22, 26); }
      else if (onCreeper(p)) burst(creeper.x, creeper.head + 4, 18, ['#f2f7fd', '#ffffff', '#c3d6ee']); // a small puff; the hat stays
      else if (p.y < H * 0.5) shooting = { x: p.x, y: p.y, life: 26 };
      if (still) draw();
    };
    const move = (e) => { const p = point(e); canvas.style.cursor = onTree(p) || onCreeper(p) ? 'pointer' : 'default'; };
    canvas.addEventListener('click', click);
    canvas.addEventListener('mousemove', move);
    const sizes = new root.ResizeObserver(resize);
    sizes.observe(canvas);
    const sight = root.IntersectionObserver ? new root.IntersectionObserver((entries) => { onScreen = entries[0].isIntersecting; }) : null;
    if (sight) sight.observe(canvas);
    resize();
    if (!still) raf = root.requestAnimationFrame(frame);

    return {
      setLit(n) { target = n; if (still) { shown = Math.min(n, slots()); draw(); } },
      setOnline(value) { online = !!value; if (online && tree) burst(tree.x, tree.top - 3, 14); if (still) draw(); },
      get slots() { return slots(); },
      destroy() { dead = true; root.cancelAnimationFrame(raf); sizes.disconnect(); if (sight) sight.disconnect(); canvas.removeEventListener('click', click); canvas.removeEventListener('mousemove', move); },
    };
  }

  root.VPXmasScene = create;
})(typeof window !== 'undefined' ? window : globalThis);
