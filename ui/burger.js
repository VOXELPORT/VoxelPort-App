'use strict';

// A hidden extra: the faint burger in the footer opens a 3×3 sliding puzzle of one.
(function () {
  const art = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 240"><rect width="240" height="240" fill="#f6e7c4"/>'
    + '<g stroke="#15120f" stroke-width="5" stroke-linejoin="round">'
    + '<path d="M28 98C28 46 70 24 120 24s92 22 92 74z" fill="#e59a3c"/>'
    + '<path d="M22 100h196l-8 18-22-8-22 12-24-10-22 12-24-12-22 12-24-10-22 6z" fill="#5fae3b"/>'
    + '<rect x="30" y="118" width="180" height="22" rx="8" fill="#c8262b"/>'
    + '<path d="M26 140h188l-30 8-14 22-16-22z" fill="#f6cb2f"/>'
    + '<rect x="24" y="152" width="192" height="30" rx="15" fill="#6b3a1f"/>'
    + '<path d="M30 184h180c0 22-16 32-36 32H66c-20 0-36-10-36-32z" fill="#e59a3c"/></g>'
    + '<g fill="#fff4d6"><ellipse cx="80" cy="56" rx="7" ry="4"/><ellipse cx="124" cy="44" rx="7" ry="4"/><ellipse cx="164" cy="60" rx="7" ry="4"/><ellipse cx="108" cy="72" rx="7" ry="4"/></g></svg>';
  const image = `url("data:image/svg+xml,${encodeURIComponent(art)}")`;
  const say = (text, vars) => (window.t ? window.t(text, vars) : text.replace(/\{(\w+)\}/g, (w, k) => vars?.[k] ?? w));
  const GAP = 8;
  let cells, moves, dialog, grid, note;

  const neighbours = (i) => [i % 3 > 0 && i - 1, i % 3 < 2 && i + 1, i > 2 && i - 3, i < 6 && i + 3].filter((n) => n !== false);
  const solved = () => cells.every((tile, i) => tile === i);
  const swap = (a, b) => { [cells[a], cells[b]] = [cells[b], cells[a]]; };

  // Shuffled by sliding, so it can always be solved.
  function shuffle() {
    cells = [0, 1, 2, 3, 4, 5, 6, 7, GAP];
    moves = 0;
    let gap = GAP, last = -1;
    for (let i = 0; i < 60 || solved(); i++) {
      const options = neighbours(gap).filter((n) => n !== last);
      const next = options[Math.floor(Math.random() * options.length)];
      swap(gap, next); last = gap; gap = next;
    }
    draw();
  }

  function draw() {
    const done = solved();
    grid.classList.toggle('solved', done);
    grid.replaceChildren(...cells.map((tile, i) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.dataset.tile = tile;
      b.setAttribute('aria-label', say('Puzzle piece {n}', { n: tile + 1 }));
      b.style.backgroundImage = image;
      b.style.backgroundPosition = `${-(tile % 3) * 80}px ${-Math.floor(tile / 3) * 80}px`;
      if (tile === GAP) b.classList.add('gap');
      b.addEventListener('click', () => {
        const gap = cells.indexOf(GAP);
        if (solved() || !neighbours(gap).includes(i)) return;
        swap(gap, i); moves++; draw();
      });
      return b;
    }));
    note.textContent = done ? say('Order ready! You built the burger in {n} moves.', { n: moves }) : say('Slide the pieces to build the burger. Moves: {n}', { n: moves });
  }

  function open() {
    if (!dialog) {
      const make = (tag, className, text) => { const e = document.createElement(tag); e.className = className; if (text) e.textContent = text; return e; };
      dialog = make('dialog', 'burger-dialog');
      grid = make('div', 'burger-grid');
      note = make('p', 'hint');
      note.setAttribute('role', 'status');
      const again = make('button', 'ghost small', say('Shuffle'));
      const close = make('button', 'ghost small', say('Close'));
      again.type = close.type = 'button';
      again.addEventListener('click', shuffle);
      close.addEventListener('click', () => dialog.close());
      dialog.append(make('h3', '', say('🍔 Secret burger')), grid, note, again, ' ', close);
      document.body.append(dialog);
    }
    shuffle();
    dialog.showModal();
  }

  document.getElementById('burgerBtn').addEventListener('click', open);
})();
