// A pixel-art Christmas night drawn on a <canvas>: snowy block terrain, cabins with warm windows, a lit tree you can tap,
// a campfire with a creeper in a Santa hat beside it, a snowman, gifts, northern lights, falling snow and Santa flying past. All drawn here, no images. Decorative only.
// The same file is used by the website's home page and by the app's server list (VoxelPort-App/ui/xmas-scene.js).
(function (root) {
  'use strict';

  const BULBS = [['#ff5d55', '#ffd166', '#5fd38a', '#5bc0ff'], ['#ffd166', '#fff3c4'], ['#ff5d55', '#ffffff'], ['#b48cff', '#5bc0ff', '#7ff0d0']];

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
    let W = 0; let H = 0; let floor = []; let windows = []; let lanterns = []; let attics = []; let candles = []; let chimneys = []; let eaves = []; let treeLights = [];
    let tree = null; let fire = null; let creeper = null; let stars = []; let flakes = []; let sparks = []; let santa = null; let nextSanta = 75; let shooting = null;
    let target = opts.lit === undefined ? Infinity : opts.lit; let shown = 0; let t = 0; let palette = 0; let online = false;
    let onScreen = true; let raf = 0; let last = 0; let dead = false;

    const box = (c, color, x, y, w, h) => { c.fillStyle = color; c.fillRect(Math.round(x), Math.round(y), Math.round(w), Math.round(h)); };
    const disc = (c, color, cx, cy, r) => { for (let y = -r; y <= r; y++) { const w = Math.round(Math.sqrt(r * r - y * y + r * 0.6)); box(c, color, cx - w, cy + y, w * 2 + 1, 1); } };
    const groundAt = (x) => floor[Math.max(0, Math.min(floor.length - 1, Math.floor(x / 6)))];
    const flatten = (x, width) => { const y = groundAt(x + width / 2); for (let i = Math.floor(x / 6); i <= Math.floor((x + width) / 6); i++) if (i >= 0 && i < floor.length) floor[i] = y; return y; };

    // ─── Scenery that never moves, drawn once ────────────────────────────────────────────────────────────────────────
    function sky() {
      const stops = [[13, 21, 48], [27, 42, 82], [60, 78, 126]];
      for (let y = 0; y < H; y += 3) {
        const p = Math.min(1, y / (H * 0.9)) * 2;
        const i = Math.min(1, Math.floor(p));
        const mix = stops[i].map((v, k) => Math.round(v + (stops[i + 1][k] - v) * (p - i)));
        box(b, `rgb(${mix})`, 0, y, W, 3);
      }
      const mx = Math.round(W * (opts.moonAt || 0.88)); const my = Math.round(W >= 250 ? Math.max(14, H * 0.17) : 24); // on a phone it stays above the headline
      disc(b, 'rgba(244,241,216,.07)', mx, my, 17);
      disc(b, 'rgba(244,241,216,.1)', mx, my, 13);
      disc(b, '#f4f1d8', mx, my, 9);
      for (const [dx, dy, r] of [[-3, -2, 2], [3, 3, 1], [2, -4, 1], [-2, 4, 1]]) disc(b, '#d9d5b6', mx + dx, my + dy, r);
    }

    function ridge(base, amp, step, color, cap, rand) { // peaks with straight slopes, in steps; snow on each summit
      const peaks = [];
      for (let x = -30; x < W + 60; x += 38 + Math.floor(rand() * 52)) peaks.push({ x, y: base - amp * (0.45 + rand() * 0.55) });
      for (let x = 0; x < W; x += step) {
        let y = base; let summit = null;
        for (const p of peaks) { const at = p.y + Math.abs(x + step / 2 - p.x) * 0.6; if (at < y) { y = at; summit = p.y; } }
        y = Math.round(y / 2) * 2;
        box(b, color, x, y, step, H - y);
        const snowEnd = summit === null ? 0 : summit + 8 + ((x / step) % 2) * 3;
        if (cap && snowEnd > y) { box(b, cap, x, y, step, snowEnd - y); box(b, '#b7c6e8', x, y, step, 1); }
      }
    }

    function pine(x, base, height, dark) {
      const green = dark ? '#16334a' : '#1d5a43';
      const edge = dark ? '#3f5f86' : '#e8f1fb';
      box(b, dark ? '#101f33' : '#5a3b26', x - 1, base - 3, 2, 3);
      for (let y = 0; y < height; y++) {
        const half = 1 + Math.floor(((y % Math.ceil(height / 3)) + y * 0.45) * 0.55);
        const at = base - 3 - height + y;
        box(b, green, x - half, at, half * 2, 1);
        if ((y + 1) % Math.ceil(height / 3) === 0) { box(b, edge, x - half, at, 2, 1); box(b, edge, x + half - 2, at, 2, 1); }
      }
      box(b, edge, x - 1, base - 3 - height, 2, 1);
    }

    function cabin(x, roofColor) {
      const w = 28; const y = flatten(x - 2, w + 4) - 15; const snow = '#f2f7fd'; const shade = '#b9cde6';
      box(b, '#8a5a36', x, y, w, 15);
      for (let i = 2; i < 15; i += 4) box(b, '#6f4528', x, y + i, w, 1);
      box(b, '#5b3822', x, y, 2, 15); box(b, '#5b3822', x + w - 2, y, 2, 15);
      chimneys.push({ x: x + w - 9, y: y - 15 });
      box(b, '#8c3b33', x + w - 9, y - 13, 4, 8); box(b, snow, x + w - 10, y - 15, 6, 2);
      for (let i = 0; i < 6; i++) { // the roof, in steps, with snow lying on it
        const inset = i * 3 - 3; const top = y - 2 - i * 2;
        if (w - inset * 2 < 4) break;
        box(b, roofColor, x + inset, top, w - inset * 2, 2);
        box(b, snow, x + inset, top - 1, 4, 2); box(b, snow, x + w - inset - 4, top - 1, 4, 2);
      }
      box(b, snow, x + 11, y - 13, 6, 3); box(b, shade, x + 11, y - 10, 6, 1);
      box(b, '#3b2415', x + 11, y - 8, 6, 5); box(b, '#22314f', x + 12, y - 7, 4, 3);
      attics.push({ x: x + 12, y: y - 7 });
      for (let i = -1; i < w; i += 4) eaves.push({ x: x + i + 1, y });
      box(b, '#4a2c1a', x + 11, y + 6, 6, 9); box(b, '#f2c14e', x + 15, y + 10, 1, 1);
      disc(b, '#2f7d4f', x + 14, y + 8, 2); box(b, '#d2413a', x + 14, y + 10, 1, 1); box(b, '#4a2c1a', x + 14, y + 8, 1, 1);
      for (const wx of [x + 3, x + w - 9]) {
        box(b, '#3b2415', wx - 1, y + 4, 8, 8); box(b, '#22314f', wx, y + 5, 6, 6); box(b, snow, wx - 1, y + 12, 8, 1);
        windows.push({ x: wx, y: y + 5 });
      }
    }

    function bigTree(cx) {
      const tiers = H < 96 ? 3 : 4; // a short picture gets a shorter tree, so that its star stays in view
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
      for (const [dx, dy, color] of [[-9, -20, '#d2413a'], [7, -28, '#f2c14e'], [-4, -37, '#5bc0ff'], [11, -13, '#d2413a'], [-13, -11, '#f2c14e'], [2, -15, '#eef6ff']]) box(b, color, cx + dx, base + dy, 2, 2);
      tree = { x: cx, top: base - 7 - height, base };
      gift(cx - 19, base, 7, '#d2413a', '#f2c14e'); gift(cx - 11, base, 5, '#5bc0ff', '#eef6ff'); gift(cx + 9, base, 6, '#f2c14e', '#d2413a'); gift(cx + 16, base, 4, '#5fd38a', '#d2413a');
    }

    function gift(x, base, size, paper, ribbon) {
      box(b, paper, x, base - size, size, size);
      box(b, ribbon, x + Math.floor(size / 2), base - size, 1, size); box(b, ribbon, x, base - size + 1, size, 1);
      box(b, ribbon, x + Math.floor(size / 2) - 2, base - size - 2, 2, 2); box(b, ribbon, x + Math.floor(size / 2) + 1, base - size - 2, 2, 2);
    }

    function campfire(cx) {
      const base = flatten(cx - 10, 20);
      for (const [dx, w] of [[-9, 4], [-3, 4], [3, 4], [7, 3]]) { box(b, '#5c6478', cx + dx, base - 2, w, 3); box(b, '#8b93a8', cx + dx, base - 2, w, 1); } // a ring of stones
      box(b, '#5a3b26', cx - 8, base - 5, 16, 3); box(b, '#6f4528', cx - 4, base - 7, 8, 3); // crossed logs
      fire = { x: cx, y: base - 5 };
    }

    function creeperAt(cx) { // in a Santa hat
      const base = flatten(cx - 7, 14); const G = '#4fae6e'; const G2 = '#3e8f52'; const F = '#10221a';
      box(b, G2, cx - 6, base - 4, 4, 4); box(b, G2, cx + 2, base - 4, 4, 4); box(b, '#2f6e3f', cx - 1, base - 3, 3, 3); // legs
      box(b, G, cx - 4, base - 16, 8, 12); box(b, G2, cx + 1, base - 16, 3, 12);
      const hy = base - 26;
      box(b, G, cx - 5, hy, 10, 10); box(b, G2, cx + 2, hy, 3, 10);
      box(b, F, cx - 4, hy + 3, 2, 2); box(b, F, cx + 2, hy + 3, 2, 2); // eyes
      box(b, F, cx - 1, hy + 5, 2, 3); box(b, F, cx - 3, hy + 6, 2, 2); box(b, F, cx + 1, hy + 6, 2, 2); // mouth
      box(b, '#f2f7fd', cx - 5, hy - 1, 10, 2);
      box(b, '#d2413a', cx - 4, hy - 3, 8, 2); box(b, '#d2413a', cx - 2, hy - 5, 6, 2); box(b, '#d2413a', cx + 1, hy - 7, 4, 2); // the hat leans right
      disc(b, '#f2f7fd', cx + 4, hy - 9, 2);
      creeper = { x: cx, head: hy };
    }

    function snowman(cx) {
      const base = flatten(cx - 8, 16);
      disc(b, '#f2f7fd', cx, base - 5, 6); disc(b, '#f2f7fd', cx, base - 13, 4); disc(b, '#f2f7fd', cx, base - 19, 3);
      box(b, '#c3d6ee', cx + 3, base - 7, 2, 5);
      box(b, '#d2413a', cx - 4, base - 17, 9, 2); box(b, '#d2413a', cx + 2, base - 16, 2, 5);
      box(b, '#1a1d29', cx - 4, base - 23, 9, 2); box(b, '#1a1d29', cx - 2, base - 27, 5, 4); box(b, '#d2413a', cx - 2, base - 24, 5, 1);
      box(b, '#1a1d29', cx - 2, base - 20, 1, 1); box(b, '#1a1d29', cx + 1, base - 20, 1, 1); box(b, '#ff9430', cx, base - 19, 4, 1);
      box(b, '#1a1d29', cx, base - 13, 1, 1); box(b, '#1a1d29', cx, base - 10, 1, 1);
      box(b, '#5a3b26', cx - 10, base - 14, 6, 1); box(b, '#5a3b26', cx + 5, base - 14, 6, 1); box(b, '#5a3b26', cx - 10, base - 16, 1, 2); box(b, '#5a3b26', cx + 10, base - 16, 1, 2);
    }

    function lamp(x) {
      const base = groundAt(x);
      box(b, '#2b2f3d', x, base - 17, 2, 17); box(b, '#2b2f3d', x - 2, base - 24, 6, 7); box(b, '#eef6ff', x - 2, base - 26, 6, 2); box(b, '#22314f', x - 1, base - 23, 4, 5);
      lanterns.push({ x: x - 1, y: base - 23 });
    }

    function candle(x) { // a small lantern standing in the snow
      const base = groundAt(x);
      box(b, '#2b2f3d', x, base - 6, 5, 6); box(b, '#eef6ff', x, base - 7, 5, 1); box(b, '#22314f', x + 1, base - 5, 3, 3);
      candles.push({ x: x + 1, y: base - 5 });
    }

    function terrain() {
      for (let i = 0; i < floor.length; i++) {
        const x = i * 6; const y = floor[i];
        box(b, '#5b3f2e', x, y, 6, H - y);
        for (let by = y + 6, n = 0; by < H; by += 6, n++) {
          box(b, (i + n) % 2 ? '#4d3527' : '#664735', x, by, 6, 6);
          box(b, '#3f2b20', x, by, 6, 1);
        }
        box(b, '#f2f7fd', x, y, 6, 5); box(b, '#c3d6ee', x, y + 4, 6, 1);
        if ((i * 7) % 5 < 2) box(b, '#f2f7fd', x + 1, y + 5, 2, 2);
      }
    }

    function build() {
      const rand = seeded(20261225);
      windows = []; lanterns = []; attics = []; candles = []; chimneys = []; eaves = []; treeLights = []; tree = null; fire = creeper = null;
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
      for (let i = 0; i < (W * H) / 650; i++) {
        const star = { x: Math.floor(rand() * W), y: Math.floor(rand() * H * 0.6), p: rand() * 6.28 };
        if (i % 4) box(b, rand() > 0.8 ? '#fff6d0' : '#8fa4cf', star.x, star.y, 1, 1); else stars.push(star);
      }
      ridge(low - Math.min(30, H * 0.13), Math.min(52, H * 0.26), 4, '#1b2750', '#6c80b4', rand);
      ridge(low - Math.min(10, H * 0.04), 20, 4, '#131d3e', null, rand);
      for (let x = 6; x < W; x += 9 + Math.floor(rand() * 14)) pine(x, low - 8 + Math.floor(rand() * 8), 8 + Math.floor(rand() * 9), true);

      // Where things stand, as parts of the width. A narrow picture (a phone) gets fewer of them.
      const at = (f) => Math.round(W * f);
      const places = wide
        ? { cabins: [[0.37, '#7d2f35'], [0.77, '#2f5d8a'], [0.9, '#7d2f35']], tree: 0.62, man: 0.715, lamps: [0.04, 0.2, 0.3, 0.48, 0.545, 0.855, 0.985], candles: [0.057, 0.225, 0.276, 0.322, 0.455, 0.527, 0.685, 0.752, 0.868, 0.962], pines: [0.01, 0.075, 0.245, 0.34, 0.515, 0.965] }
        : { cabins: [[0.03, '#7d2f35'], [0.8, '#2f5d8a']], tree: 0.47, man: 0.69, lamps: [0.23, 0.77], candles: [0.15, 0.33, 0.6, 0.73], pines: [0.29, 0.96] };
      const cabins = places.cabins.map(([f, color]) => [Math.min(W - 30, at(f)), color]);
      // The campfire and the creeper stand just left of the tree. The first house, and any lamp, lantern or pine that
      // would be in their way, makes room.
      const treeX = at(places.tree);
      const creeperX = treeX - (wide ? 31 : 27); const fireX = treeX - (wide ? 57 : 46);
      if (wide) cabins[0][0] = Math.min(cabins[0][0], treeX - 98);
      const clear = (x) => x < fireX - 20 || x > creeperX + 8;
      cabins.forEach(([x]) => flatten(x - 2, 32));
      flatten(treeX - 20, 40);
      flatten(fireX - 10, 20);
      flatten(creeperX - 7, 14);
      flatten(at(places.man) - 8, 16);
      terrain();
      if (wide && at(0.11) + 44 < cabins[0][0]) { const pond = at(0.11); const py = flatten(pond, 40); box(b, '#8fc3e8', pond, py, 40, 4); box(b, '#cfe8fa', pond + 4, py + 1, 12, 1); box(b, '#cfe8fa', pond + 24, py + 2, 8, 1); }
      for (const f of places.pines) if (clear(at(f))) pine(at(f), groundAt(at(f)) + 2, 14 + Math.floor(rand() * 10), false);
      for (const [x, color] of cabins) cabin(x, color);
      bigTree(treeX);
      campfire(fireX);
      creeperAt(creeperX);
      snowman(at(places.man));
      for (const f of places.lamps) if (clear(at(f))) lamp(at(f));
      for (const f of places.candles) if (clear(at(f))) candle(at(f));
      candle(fireX - 15); if (wide) candle(fireX + 13); // lanterns keep the fire company

      flakes = [];
      const count = Math.max(40, Math.min(220, Math.round((W * H) / 420)));
      for (let i = 0; i < count; i++) flakes.push({ x: rand() * W, y: rand() * H, v: 0.12 + rand() * 0.45, p: rand() * 6.28, s: rand() > 0.92 ? 2 : 1 });
    }

    // ─── What moves ──────────────────────────────────────────────────────────────────────────────────────────────────
    const slots = () => windows.length + lanterns.length + attics.length + candles.length;

    function northernLights() { // two slow curtains: bright along their lower edge, fading upwards
      for (const [rgb, base, speed, strength] of [['90,235,165', 0.2, 0.011, 1], ['120,160,255', 0.3, -0.007, 0.65]]) {
        for (let x = 0; x < W; x += 2) {
          const foot = H * base + Math.sin(x * 0.024 + t * speed) * 9 + Math.sin(x * 0.07 - t * speed * 2) * 3;
          const tall = 18 + Math.sin(x * 0.11 + t * speed * 3) * 7 + Math.sin(x * 0.031 + t * speed) * 8;
          const glow = Math.max(0, 0.09 + 0.08 * Math.sin(x * 0.045 - t * speed * 2.4)) * strength;
          for (let k = 0; k < 4; k++) box(ctx, `rgba(${rgb},${(glow * (1 - k * 0.27)).toFixed(3)})`, x, foot - (tall / 4) * (k + 1), 2, tall / 4 + 1);
          box(ctx, `rgba(${rgb},${(glow * 1.3).toFixed(3)})`, x, foot, 2, 1);
        }
      }
    }

    function sleigh(x, y) {
      const runs = Math.floor(t / 3) % 2;
      for (let i = 0; i < 3; i++) { // three reindeer, then the sleigh behind them
        const rx = x + 22 + i * 13; const ry = y + (Math.floor(t / 5 + i) % 2);
        box(ctx, '#8a5a36', rx, ry + 2, 8, 4); box(ctx, '#8a5a36', rx + 7, ry - 1, 3, 4); box(ctx, '#d9b48a', rx + 9, ry + 1, 1, 1);
        box(ctx, '#d9b48a', rx + 7, ry - 3, 1, 2); box(ctx, '#d9b48a', rx + 9, ry - 4, 1, 3); box(ctx, '#d9b48a', rx + 8, ry - 2, 1, 1);
        box(ctx, '#5b3822', rx + (runs ? 0 : 1), ry + 6, 1, 3); box(ctx, '#5b3822', rx + (runs ? 6 : 7), ry + 6, 1, 3); box(ctx, '#f2c14e', rx + 5, ry + 2, 2, 1);
      }
      box(ctx, '#c9a15a', x + 14, y + 4, 9, 1);
      box(ctx, '#b3302f', x, y + 2, 14, 6); box(ctx, '#d2413a', x, y + 2, 14, 2); box(ctx, '#f2c14e', x - 2, y + 9, 18, 1); box(ctx, '#f2c14e', x + 15, y + 7, 1, 2); box(ctx, '#f2c14e', x - 2, y + 1, 2, 2);
      box(ctx, '#7a5230', x + 1, y - 3, 5, 5); box(ctx, '#d2413a', x + 7, y - 3, 5, 5); box(ctx, '#f5cfae', x + 8, y - 6, 3, 3); box(ctx, '#ffffff', x + 8, y - 4, 4, 2); box(ctx, '#d2413a', x + 8, y - 8, 3, 2); box(ctx, '#ffffff', x + 7, y - 8, 1, 2);
    }

    function flames() {
      const flick = Math.sin(t * 0.23) * 1.2 + Math.sin(t * 0.53 + 1) * 0.8;
      disc(ctx, `rgba(255,160,70,${(0.09 + 0.03 * Math.sin(t * 0.41)).toFixed(3)})`, fire.x, fire.y + 2, 13 + Math.round(flick));
      for (const [x, h] of [[fire.x - 3, 5 + flick], [fire.x, 8 + flick * 1.3], [fire.x + 3, 5 - flick * 0.5]]) {
        const tall = Math.max(3, Math.round(h));
        box(ctx, '#ff7a2f', x - 1, fire.y - tall, 3, tall + 2);
        box(ctx, '#ffb347', x, fire.y - tall + 1, 1, tall);
        box(ctx, '#fff3c4', x, fire.y - tall + 2, 1, Math.max(1, tall - 2));
      }
    }

    function step() {
      if (fire && t % (online ? 2 : 4) === 0) sparks.push({ x: fire.x - 2 + Math.random() * 5, y: fire.y - 8, vx: (Math.random() - 0.5) * 0.25, vy: -0.25 - Math.random() * 0.2, life: 24, color: Math.random() > 0.5 ? '#ffb347' : '#ff7a2f' }); // embers
      if (shown < Math.min(target, slots()) && t > 20 && t % 3 === 0) shown++;
      if (shown > Math.min(target, slots())) shown = Math.min(target, slots());
      for (const f of flakes) { f.y += f.v * f.s; f.x += Math.sin(t * 0.03 + f.p) * 0.18 + 0.05; if (f.y > H) { f.y = -2; f.x = (f.x + 37) % W; } if (f.x > W) f.x -= W; }
      if (!santa && --nextSanta <= 0) santa = { x: -64 };
      if (santa) {
        santa.x += 1.25;
        santa.y = H * 0.2 + Math.sin(santa.x * 0.035) * 7 - (santa.x / W) * H * 0.06;
        if (t % 2 === 0) sparks.push({ x: santa.x - 3, y: santa.y + 7 + Math.random() * 4, vx: -0.2, vy: 0.12, life: 34, color: Math.random() > 0.5 ? '#ffd166' : '#eef6ff' });
        if (santa.x > W + 10) { santa = null; nextSanta = 620; }
      }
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
      ctx.save(); // the northern lights belong behind the land: only paint them over the upper sky
      ctx.beginPath(); ctx.rect(0, 0, W, H * 0.42); ctx.clip();
      northernLights();
      ctx.restore();
      for (const s of stars) if (Math.sin(t * 0.07 + s.p) > 0.2) box(ctx, '#ffffff', s.x, s.y, 1, 1);
      if (shooting) for (let i = 0; i < 7; i++) box(ctx, `rgba(255,255,255,${1 - i / 7})`, shooting.x - i * 3, shooting.y - i * 1.2, 2, 1);
      if (santa) sleigh(Math.round(santa.x), Math.round(santa.y));

      // Windows light first, then the lamps, attics and candles: `shown` of them are on.
      const shapes = [[windows, 6, 6], [lanterns, 4, 5], [attics, 4, 3], [candles, 3, 3]];
      let i = 0;
      for (const [list, wide, tall] of shapes) for (const w of list) {
        if (i >= shown) break;
        const flicker = Math.sin(t * 0.11 + i * 2.1) > 0.82 ? '#ffd98f' : '#ffc56b';
        i++;
        box(ctx, 'rgba(255,190,95,.16)', w.x - 3, w.y - 3, wide + 6, tall + 6);
        box(ctx, flicker, w.x, w.y, wide, tall);
        if (list === windows) { box(ctx, '#b8742e', w.x + 3, w.y, 1, 6); box(ctx, '#b8742e', w.x, w.y + 2, 6, 1); box(ctx, 'rgba(255,200,120,.3)', w.x - 1, groundAt(w.x), 8, 3); }
        if (list === lanterns || list === candles) box(ctx, 'rgba(255,200,120,.35)', w.x - 3, groundAt(w.x), wide + 6, 2);
      }
      const colours = BULBS[palette];
      const beat = Math.floor(t / 14);
      eaves.forEach((e, i) => box(ctx, (i + beat) % 3 ? colours[i % colours.length] : '#6b5a3a', e.x, e.y + 1, 2, 2));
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
      for (const c of chimneys) for (let i = 0; i < 3; i++) {
        const age = (t * 0.35 + i * 12) % 36;
        disc(ctx, `rgba(214,226,246,${(0.34 - age / 120).toFixed(3)})`, Math.round(c.x + 2 + age * 0.3 + Math.sin(age * 0.3) * 2), Math.round(c.y - age * 0.7), 1 + Math.floor(age / 12));
      }
      if (fire) flames();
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
    const onCreeper = (p) => creeper && Math.abs(p.x - creeper.x) < 11 && p.y > creeper.head - 12 && p.y < creeper.head + 26;
    const click = (e) => {
      const p = point(e);
      if (onTree(p)) { palette = (palette + 1) % BULBS.length; burst(tree.x, tree.top + 22, 26); }
      else if (onCreeper(p)) burst(creeper.x, creeper.head + 4, 18, ['#f2f7fd', '#ffffff', '#c3d6ee']); // a puff of snow; the hat stays
      else if (p.y < H * 0.6) { if (!santa) santa = { x: -64 }; shooting = { x: p.x, y: p.y, life: 26 }; }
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
