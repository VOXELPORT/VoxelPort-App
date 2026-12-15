'use strict';

// The "Copy invite message" text: what a host pastes into WhatsApp or Discord so friends know exactly how to
// join, including how Bedrock players do it, and where the free hosting came from.
// A plain function with no page access, so it can be tested (and the Android app uses the same wording).
(function (root) {
  const SITE = 'https://voxelport.in';

  const WORDS = {
    en: {
      title: (name) => (name ? `🎮 Join my Minecraft server: ${name}` : '🎮 Join my Minecraft server!'),
      java: (version) => (version ? `Minecraft Java ${version}` : 'Minecraft Java'),
      address: 'Address',
      orPlain: 'or',
      bedrock: '📱 Bedrock (phone / console / Windows 10):',
      bedrockServer: 'Server',
      bedrockPort: 'Port',
      how: 'How to join: Minecraft → Multiplayer → Add Server → paste the address.',
      bedrockHow: 'How to join: Minecraft Bedrock → Play → Servers → Add Server → type the server and the port.',
      footer: `No mods needed. Free server, hosted with VoxelPort: ${SITE}`,
    },
    hinglish: {
      title: (name) => (name ? `🎮 Mere Minecraft server mein aao: ${name}` : '🎮 Mere Minecraft server mein aao!'),
      java: (version) => (version ? `Minecraft Java ${version}` : 'Minecraft Java'),
      address: 'Address',
      orPlain: 'ya',
      bedrock: '📱 Bedrock (phone / console / Windows 10):',
      bedrockServer: 'Server',
      bedrockPort: 'Port',
      how: 'Kaise judo: Minecraft → Multiplayer → Add Server → address paste karo.',
      bedrockHow: 'Kaise judo: Minecraft Bedrock → Play → Servers → Add Server → server aur port daalo.',
      footer: `Koi mod nahi chahiye. Free server, VoxelPort se bana hai: ${SITE}`,
    },
  };

  /** One line of plain text: no line breaks or control characters, and not absurdly long. */
  function oneLine(text, max) {
    // eslint-disable-next-line no-control-regex
    return String(text == null ? '' : text).replace(/[\x00-\x1f\x7f]/g, ' ').replace(/\s+/g, ' ').trim().slice(0, max);
  }

  /**
   * @param {object} o
   * @param {'en'|'hinglish'} o.lang
   * @param {string} [o.name]         the server's name
   * @param {string} [o.version]      Minecraft version ("unknown" is left out)
   * @param {string} o.address        what to type in Minecraft (custom address or host:port)
   * @param {string} [o.plainAddress] host:port, shown as the fallback when `address` is a custom name
   * @param {{host: string, port: number|string}|null} [o.bedrock]
   */
  function buildInviteMessage({ lang = 'en', name, version, address, plainAddress, bedrock = null, bedrockOnly = false }) {
    const w = WORDS[lang] || WORDS.en;
    if (bedrockOnly) {
      // A Bedrock Dedicated Server has no Java address: only the Bedrock server and port.
      const only = [w.title(oneLine(name, 60)), '', w.bedrock];
      if (bedrock && bedrock.host && bedrock.port) only.push(`${w.bedrockServer}: ${oneLine(bedrock.host, 120)}   ${w.bedrockPort}: ${oneLine(bedrock.port, 6)}`);
      only.push('', w.bedrockHow, w.footer);
      return only.join('\n');
    }
    const ver = oneLine(version, 20);
    const lines = [w.title(oneLine(name, 60)), ''];
    lines.push(w.java(ver && ver !== 'unknown' ? ver : ''));
    lines.push(`${w.address}: ${oneLine(address, 120)}`);
    const plain = oneLine(plainAddress, 120);
    if (plain && plain !== oneLine(address, 120)) lines.push(`(${w.orPlain}: ${plain})`);
    if (bedrock && bedrock.host && bedrock.port) {
      lines.push('', w.bedrock, `${w.bedrockServer}: ${oneLine(bedrock.host, 120)}   ${w.bedrockPort}: ${oneLine(bedrock.port, 6)}`);
    }
    lines.push('', w.how, w.footer);
    return lines.join('\n');
  }

  // ─── Self-contained ISO/IEC 18004 QR encoder (Byte mode, ECC level M, versions 1–10) ───────────
  // Zero dependencies, no network, pure JS. Supports up to 213 UTF-8 bytes, plenty for server addresses.
  const GF_EXP = new Uint8Array(512);
  const GF_LOG = new Uint8Array(256);
  (() => {
    let x = 1;
    for (let i = 0; i < 255; i++) {
      GF_EXP[i] = x;
      GF_LOG[x] = i;
      x <<= 1;
      if (x & 0x100) x ^= 0x11d;
    }
    for (let i = 255; i < 512; i++) GF_EXP[i] = GF_EXP[i - 255];
  })();

  function gfMul(a, b) {
    return a === 0 || b === 0 ? 0 : GF_EXP[GF_LOG[a] + GF_LOG[b]];
  }

  function rsGenerator(degree) {
    let poly = [1];
    for (let i = 0; i < degree; i++) {
      const next = new Array(poly.length + 1).fill(0);
      const factor = GF_EXP[i];
      for (let j = 0; j < poly.length; j++) {
        next[j] ^= poly[j];
        next[j + 1] ^= gfMul(poly[j], factor);
      }
      poly = next;
    }
    return poly;
  }

  function rsRemainder(data, ecLen) {
    const gen = rsGenerator(ecLen);
    const rem = new Uint8Array(ecLen);
    for (let i = 0; i < data.length; i++) {
      const factor = data[i] ^ rem[0];
      rem.copyWithin(0, 1);
      rem[ecLen - 1] = 0;
      if (factor !== 0) {
        for (let j = 0; j < ecLen; j++) rem[j] ^= gfMul(gen[j + 1], factor);
      }
    }
    return rem;
  }

  // [version, dataCodewords, ecPerBlock, [[blockCount, dataPerBlock], ...], alignmentCenters]
  const QR_VERSIONS_M = [
    [1, 16, 10, [[1, 16]], []],
    [2, 28, 16, [[1, 28]], [6, 18]],
    [3, 44, 26, [[1, 44]], [6, 22]],
    [4, 64, 18, [[2, 32]], [6, 26]],
    [5, 86, 24, [[2, 43]], [6, 30]],
    [6, 108, 16, [[4, 27]], [6, 34]],
    [7, 124, 18, [[4, 31]], [6, 22, 38]],
    [8, 154, 22, [[2, 38], [2, 39]], [6, 24, 42]],
    [9, 182, 22, [[3, 36], [2, 37]], [6, 26, 46]],
    [10, 216, 26, [[4, 43], [1, 44]], [6, 28, 50]],
  ];

  function toUtf8Bytes(str) {
    if (typeof TextEncoder !== 'undefined') return Array.from(new TextEncoder().encode(str));
    const out = [];
    for (let i = 0; i < str.length; i++) {
      let cp = str.charCodeAt(i);
      if (cp >= 0xd800 && cp <= 0xdbff && i + 1 < str.length) {
        const lo = str.charCodeAt(++i);
        cp = 0x10000 + ((cp - 0xd800) << 10) + (lo - 0xdc00);
      }
      if (cp < 0x80) out.push(cp);
      else if (cp < 0x800) out.push(0xc0 | (cp >> 6), 0x80 | (cp & 0x3f));
      else if (cp < 0x10000) out.push(0xe0 | (cp >> 12), 0x80 | ((cp >> 6) & 0x3f), 0x80 | (cp & 0x3f));
      else out.push(0xf0 | (cp >> 18), 0x80 | ((cp >> 12) & 0x3f), 0x80 | ((cp >> 6) & 0x3f), 0x80 | (cp & 0x3f));
    }
    return out;
  }

  function bchFormat(ecBits, mask) {
    const data = ((ecBits & 3) << 3) | (mask & 7);
    let rem = data << 10;
    for (let i = 14; i >= 10; i--) {
      if (rem & (1 << i)) rem ^= 0x537 << (i - 10);
    }
    return ((data << 10) | rem) ^ 0x5412;
  }

  function bchVersion(ver) {
    let rem = ver << 12;
    for (let i = 17; i >= 12; i--) {
      if (rem & (1 << i)) rem ^= 0x1f25 << (i - 12);
    }
    return (ver << 12) | rem;
  }

  function maskBit(mask, r, c) {
    switch (mask) {
      case 0: return ((r + c) & 1) === 0;
      case 1: return (r & 1) === 0;
      case 2: return c % 3 === 0;
      case 3: return (r + c) % 3 === 0;
      case 4: return ((Math.floor(r / 2) + Math.floor(c / 3)) & 1) === 0;
      case 5: return ((r * c) % 2) + ((r * c) % 3) === 0;
      case 6: return ((((r * c) % 2) + ((r * c) % 3)) & 1) === 0;
      case 7: return ((((r + c) % 2) + ((r * c) % 3)) & 1) === 0;
      default: return false;
    }
  }

  function penaltyScore(grid, size) {
    let score = 0;
    // Rule 1: 5+ consecutive modules of same color in rows and columns
    for (let r = 0; r < size; r++) {
      let runR = 1;
      let runC = 1;
      for (let i = 1; i < size; i++) {
        if (grid[r * size + i] === grid[r * size + i - 1]) runR++;
        else { if (runR >= 5) score += 3 + (runR - 5); runR = 1; }
        if (grid[i * size + r] === grid[(i - 1) * size + r]) runC++;
        else { if (runC >= 5) score += 3 + (runC - 5); runC = 1; }
      }
      if (runR >= 5) score += 3 + (runR - 5);
      if (runC >= 5) score += 3 + (runC - 5);
    }
    // Rule 2: 2x2 blocks of same color
    for (let r = 0; r < size - 1; r++) {
      for (let c = 0; c < size - 1; c++) {
        const v = grid[r * size + c];
        if (v === grid[r * size + c + 1] && v === grid[(r + 1) * size + c] && v === grid[(r + 1) * size + c + 1]) score += 3;
      }
    }
    // Rule 3: finder-like 1:1:3:1:1 patterns with 4 light modules on either side
    const isPattern = (arr, start) => {
      let p1 = true;
      let p2 = true;
      const pat1 = [1, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0];
      const pat2 = [0, 0, 0, 0, 1, 0, 1, 1, 1, 0, 1];
      for (let k = 0; k < 11; k++) {
        if (arr[start + k] !== pat1[k]) p1 = false;
        if (arr[start + k] !== pat2[k]) p2 = false;
      }
      return p1 || p2;
    };
    const line = new Uint8Array(size);
    for (let r = 0; r < size; r++) {
      for (let c = 0; c < size; c++) line[c] = grid[r * size + c];
      for (let c = 0; c <= size - 11; c++) if (isPattern(line, c)) score += 40;
      for (let c = 0; c < size; c++) line[c] = grid[c * size + r];
      for (let c = 0; c <= size - 11; c++) if (isPattern(line, c)) score += 40;
    }
    // Rule 4: dark/light balance
    let dark = 0;
    for (let i = 0; i < grid.length; i++) if (grid[i]) dark++;
    const pct = (dark * 100) / grid.length;
    const k = Math.floor(Math.abs(pct - 50) / 5);
    score += k * 10;
    return score;
  }

  /**
   * Encodes UTF-8 text into a QR code module matrix (ECC level M, versions 1–10).
   * @returns {{ version: number, size: number, modules: Uint8Array }}
   */
  function encodeQR(text) {
    const bytes = toUtf8Bytes(String(text || ''));
    let spec = null;
    for (const v of QR_VERSIONS_M) {
      const countBits = v[0] <= 9 ? 8 : 16;
      const capBits = v[1] * 8;
      if (4 + countBits + bytes.length * 8 <= capBits) { spec = v; break; }
    }
    if (!spec) throw new Error('QR payload too long');

    const [version, dataCodewords, ecPerBlock, blockGroups, alignCenters] = spec;
    const countBits = version <= 9 ? 8 : 16;
    const bits = [];
    const pushBits = (val, len) => { for (let i = len - 1; i >= 0; i--) bits.push((val >> i) & 1); };
    pushBits(0b0100, 4); // Byte mode
    pushBits(bytes.length, countBits);
    for (const b of bytes) pushBits(b, 8);

    const capBits = dataCodewords * 8;
    const term = Math.min(4, capBits - bits.length);
    for (let i = 0; i < term; i++) bits.push(0);
    while (bits.length % 8 !== 0) bits.push(0);

    const dataBytes = [];
    for (let i = 0; i < bits.length; i += 8) {
      let byte = 0;
      for (let j = 0; j < 8; j++) byte = (byte << 1) | bits[i + j];
      dataBytes.push(byte);
    }
    for (let pad = 0; dataBytes.length < dataCodewords; pad++) dataBytes.push(pad % 2 === 0 ? 0xec : 0x11);

    // Split into RS blocks and compute EC codewords
    const blocks = [];
    let offset = 0;
    for (const [count, len] of blockGroups) {
      for (let i = 0; i < count; i++) {
        const d = dataBytes.slice(offset, offset + len);
        offset += len;
        blocks.push({ data: d, ec: rsRemainder(d, ecPerBlock) });
      }
    }

    // Interleave data codewords, then EC codewords
    const codewords = [];
    const maxData = Math.max(...blocks.map((b) => b.data.length));
    for (let i = 0; i < maxData; i++) {
      for (const b of blocks) if (i < b.data.length) codewords.push(b.data[i]);
    }
    for (let i = 0; i < ecPerBlock; i++) {
      for (const b of blocks) codewords.push(b.ec[i]);
    }

    const size = version * 4 + 17;
    const base = new Uint8Array(size * size);
    const fn = new Uint8Array(size * size);
    const setFn = (r, c, dark) => {
      if (r < 0 || c < 0 || r >= size || c >= size) return;
      fn[r * size + c] = 1;
      base[r * size + c] = dark ? 1 : 0;
    };

    // Finder patterns + separators
    const drawFinder = (r0, c0) => {
      for (let dr = -1; dr <= 7; dr++) {
        for (let dc = -1; dc <= 7; dc++) {
          const inBox = dr >= 0 && dr <= 6 && dc >= 0 && dc <= 6;
          const dark = inBox && (dr === 0 || dr === 6 || dc === 0 || dc === 6 || (dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4));
          setFn(r0 + dr, c0 + dc, dark);
        }
      }
    };
    drawFinder(0, 0);
    drawFinder(0, size - 7);
    drawFinder(size - 7, 0);

    // Alignment patterns
    for (const r of alignCenters) {
      for (const c of alignCenters) {
        if ((r <= 8 && c <= 8) || (r <= 8 && c >= size - 9) || (r >= size - 9 && c <= 8)) continue;
        for (let dr = -2; dr <= 2; dr++) {
          for (let dc = -2; dc <= 2; dc++) {
            const dark = Math.max(Math.abs(dr), Math.abs(dc)) !== 1;
            setFn(r + dr, c + dc, dark);
          }
        }
      }
    }

    // Timing patterns
    for (let i = 8; i < size - 8; i++) {
      if (!fn[6 * size + i]) setFn(6, i, i % 2 === 0);
      if (!fn[i * size + 6]) setFn(i, 6, i % 2 === 0);
    }

    // Reserve format info + place dark module at (size - 8, 8)
    for (let i = 0; i <= 8; i++) {
      if (!fn[8 * size + i]) setFn(8, i, false);
      if (!fn[i * size + 8]) setFn(i, 8, false);
    }
    for (let i = 0; i < 8; i++) {
      setFn(8, size - 1 - i, false);
      if (i < 7) setFn(size - 1 - i, 8, false);
    }
    setFn(size - 8, 8, true);

    // Version info (versions 7–10)
    if (version >= 7) {
      const vBits = bchVersion(version);
      for (let i = 0; i < 18; i++) {
        const dark = ((vBits >> i) & 1) === 1;
        const a = Math.floor(i / 3);
        const b = size - 11 + (i % 3);
        setFn(a, b, dark);
        setFn(b, a, dark);
      }
    }

    // Place data bits in zig-zag columns
    let bitIdx = 0;
    const totalBits = codewords.length * 8;
    let upward = true;
    for (let right = size - 1; right >= 1; right -= 2) {
      if (right === 6) right = 5;
      for (let step = 0; step < size; step++) {
        const r = upward ? size - 1 - step : step;
        for (let dx = 0; dx < 2; dx++) {
          const c = right - dx;
          if (fn[r * size + c]) continue;
          let dark = 0;
          if (bitIdx < totalBits) {
            dark = (codewords[bitIdx >> 3] >> (7 - (bitIdx & 7))) & 1;
            bitIdx++;
          }
          base[r * size + c] = dark;
        }
      }
      upward = !upward;
    }

    const writeFormat = (grid, mask) => {
      const fmt = bchFormat(0b00, mask); // 0b00 = ECC level M
      const bit = (i) => (fmt >> i) & 1;
      for (let i = 0; i <= 5; i++) grid[8 * size + i] = bit(14 - i);
      grid[8 * size + 7] = bit(8);
      grid[8 * size + 8] = bit(7);
      grid[7 * size + 8] = bit(6);
      for (let i = 0; i <= 5; i++) grid[(5 - i) * size + 8] = bit(5 - i);
      for (let i = 0; i < 7; i++) grid[(size - 1 - i) * size + 8] = bit(14 - i);
      for (let i = 0; i < 8; i++) grid[8 * size + (size - 8 + i)] = bit(7 - i);
    };

    let bestGrid = null;
    let bestScore = Infinity;
    for (let mask = 0; mask < 8; mask++) {
      const g = new Uint8Array(base);
      for (let r = 0; r < size; r++) {
        for (let c = 0; c < size; c++) {
          if (!fn[r * size + c] && maskBit(mask, r, c)) g[r * size + c] ^= 1;
        }
      }
      writeFormat(g, mask);
      const s = penaltyScore(g, size);
      if (s < bestScore) { bestScore = s; bestGrid = g; }
    }

    return { version, size, modules: bestGrid };
  }

  /**
   * Builds a crisp, CSP-safe SVG DOM element (no innerHTML) with a 4-module white quiet zone.
   */
  function renderQrSvg(text, { label = '', sizePx = 148 } = {}) {
    const qr = encodeQR(text);
    const margin = 4;
    const total = qr.size + margin * 2;
    const NS = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(NS, 'svg');
    svg.setAttribute('viewBox', `0 0 ${total} ${total}`);
    svg.setAttribute('width', String(sizePx));
    svg.setAttribute('height', String(sizePx));
    svg.setAttribute('role', 'img');
    svg.setAttribute('aria-label', label || String(text));
    svg.setAttribute('shape-rendering', 'crispEdges');
    svg.classList.add('qr-svg');

    if (label) {
      const titleEl = document.createElementNS(NS, 'title');
      titleEl.textContent = label;
      svg.appendChild(titleEl);
    }

    const bg = document.createElementNS(NS, 'rect');
    bg.setAttribute('width', String(total));
    bg.setAttribute('height', String(total));
    bg.setAttribute('fill', '#ffffff');
    svg.appendChild(bg);

    const parts = [];
    for (let r = 0; r < qr.size; r++) {
      let c = 0;
      while (c < qr.size) {
        if (!qr.modules[r * qr.size + c]) { c++; continue; }
        const start = c;
        while (c < qr.size && qr.modules[r * qr.size + c]) c++;
        parts.push(`M${start + margin} ${r + margin}h${c - start}v1h-${c - start}z`);
      }
    }
    const path = document.createElementNS(NS, 'path');
    path.setAttribute('d', parts.join(''));
    path.setAttribute('fill', '#111111');
    svg.appendChild(path);
    return svg;
  }

  /**
   * Builds the QR card entries from invite data: Java, Bedrock, or both when crossplay is active.
   */
  function buildQrEntries(data) {
    if (!data || data.notPublic) return [];
    const entries = [];
    const javaAddr = oneLine(data.address, 120);
    if (!data.bedrockOnly && javaAddr) {
      entries.push({
        kind: 'java',
        payload: javaAddr,
        display: javaAddr,
        copyValue: javaAddr,
      });
    }
    if (data.bedrock && data.bedrock.host && data.bedrock.port) {
      const host = oneLine(data.bedrock.host, 120);
      const port = oneLine(data.bedrock.port, 6);
      const srvName = oneLine(data.name, 40).replace(/[|?&=#]/g, ' ').trim() || 'VoxelPort Server';
      if (host && port) {
        entries.push({
          kind: 'bedrock',
          payload: `minecraft://?addExternalServer=${encodeURIComponent(srvName)}|${host}:${port}`,
          host,
          port,
          display: `${host}:${port}`,
          copyValue: `${host}:${port}`,
        });
      }
    }
    return entries;
  }

  /**
   * Renders Java and/or Bedrock QR code cards into `panel` using textContent only (no innerHTML).
   * Returns the number of QR cards rendered.
   */
  function renderQrPanel(panel, data, tr) {
    const say = typeof tr === 'function' ? tr : (s) => s;
    panel.replaceChildren();
    const entries = buildQrEntries(data);
    for (const entry of entries) {
      const card = document.createElement('div');
      card.className = 'qr-card';
      card.dataset.kind = entry.kind;

      const head = document.createElement('div');
      head.className = 'qr-head';
      const pill = document.createElement('span');
      pill.className = 'pill';
      pill.textContent = entry.kind === 'bedrock' ? say('Bedrock') : say('Java');
      head.appendChild(pill);

      const frame = document.createElement('div');
      frame.className = 'qr-frame';
      const qrLabel = entry.kind === 'bedrock'
        ? say('QR code for Bedrock server {host} port {port}', { host: entry.host, port: entry.port })
        : say('QR code for Java server {address}', { address: entry.display });
      try {
        frame.appendChild(renderQrSvg(entry.payload, { label: qrLabel, sizePx: 148 }));
      } catch {
        const err = document.createElement('span');
        err.className = 'hint';
        err.textContent = say('Address too long for QR code.');
        frame.appendChild(err);
      }

      const addr = document.createElement('code');
      addr.className = 'qr-addr';
      addr.textContent = entry.kind === 'bedrock'
        ? `${entry.host} · ${say('Port')} ${entry.port}`
        : entry.display;

      const copyBtn = document.createElement('button');
      copyBtn.type = 'button';
      copyBtn.className = 'ghost small qr-copy';
      const copyText = say('Copy address');
      copyBtn.textContent = copyText;
      copyBtn.setAttribute('aria-label', entry.kind === 'bedrock'
        ? say('Copy Bedrock address {address}', { address: entry.copyValue })
        : say('Copy Java address {address}', { address: entry.copyValue }));
      copyBtn.addEventListener('click', async () => {
        try {
          await navigator.clipboard.writeText(entry.copyValue);
          copyBtn.textContent = say('Copied');
          copyBtn.classList.add('copied');
          setTimeout(() => { copyBtn.textContent = copyText; copyBtn.classList.remove('copied'); }, 1400);
        } catch { /* clipboard unavailable */ }
      });

      card.append(head, frame, addr);
      if (entry.kind === 'bedrock') {
        const note = document.createElement('span');
        note.className = 'hint qr-note';
        note.textContent = say('Scan on phone to add in Minecraft Bedrock.');
        card.appendChild(note);
      }
      card.appendChild(copyBtn);
      panel.appendChild(card);
    }
    return entries.length;
  }

  const api = { buildInviteMessage, encodeQR, renderQrSvg, buildQrEntries, renderQrPanel };
  root.VPInvite = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof window !== 'undefined' ? window : globalThis);
