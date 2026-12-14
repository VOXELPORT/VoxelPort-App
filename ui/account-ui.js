'use strict';

// The Account screen: the VoxelPort account, managed in the app instead of on the website. Who is signed in (with their
// Discord picture), the plan, this PC, the linked PCs, custom addresses and payments. Every call goes through
// window.vp.accountApi, which the app only lets through for these account routes; the session never reaches this page.
(() => {
  const $ = (id) => document.getElementById(id);
  const tr = (s, v) => (window.t ? window.t(s, v) : s);
  const RANKS = { free: 'Free', supporter: '★ Supporter', supporter_plus: '★ Supporter+' };
  let discord = null;
  let me = null;
  let plans = [];
  let busy = false;

  function el(tag, props, ...kids) {
    const node = document.createElement(tag);
    Object.assign(node, props || {});
    for (const kid of kids) if (kid != null) node.append(kid);
    return node;
  }
  const button = (label, onclick, className) => el('button', { type: 'button', className: className || 'ghost small', textContent: label, onclick });
  const date = (ms) => new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
  function ago(ms) {
    if (!ms) return tr('Not used since it was linked');
    const mins = Math.round((Date.now() - ms) / 60000);
    if (mins < 5) return tr('Active now');
    if (mins < 60) return tr('Last used {n} minutes ago', { n: mins });
    const hours = Math.round(mins / 60);
    if (hours < 36) return tr('Last used {n} hours ago', { n: hours });
    return tr('Last used {date}', { date: date(ms) });
  }
  function showError(text) {
    const box = $('acctError');
    box.textContent = text || '';
    box.classList.toggle('hidden', !text);
  }

  async function api(method, path, body) {
    let r;
    try { r = await window.vp.accountApi(method, path, body); } catch { r = { ok: false, error: tr("VoxelPort's account service can't be reached right now.") }; }
    if (!r.ok && r.status === 401) { showError(tr('Please sign in with Discord again.')); }
    return r;
  }

  async function load() {
    showError('');
    const [account, catalog] = await Promise.all([api('GET', '/api/me'), api('GET', '/api/plans')]);
    if (catalog.ok) plans = catalog.data.plans || [];
    if (!account.ok) { me = null; render(); if (account.status !== 401) showError(account.error); return; }
    me = account.data;
    render();
  }

  // ─── Drawing ──────────────────────────────────────────────────────────────────────────────────────
  function renderHero() {
    const name = (discord && discord.discordName) || (me && me.user && (me.user.discordName || me.user.displayName)) || tr('Your account');
    const avatar = (me && me.discord && me.discord.avatar) || (discord && discord.avatar) || null;
    window.paintAvatar($('acctAvatar'), avatar, name);
    $('acctName').textContent = name;
    const rank = discord && discord.rank;
    const badge = $('acctBadge');
    const planName = me && me.plan ? (plans.find((p) => p.id === me.plan.id) || {}).name : discord && discord.planName;
    badge.textContent = rank && rank !== 'free' ? RANKS[rank] : planName ? String(planName).replace('VoxelPort ', '') : tr('Free');
    badge.classList.toggle('free', !rank || rank === 'free');
    const handle = me && me.discord && me.discord.handle;
    $('acctSub').textContent = [handle ? '@' + handle : null, tr('Signed in with Discord')].filter(Boolean).join(' · ');
  }

  function renderPlan() {
    const current = me && me.plan ? me.plan.id : 'free';
    const sub = me && me.subscription;
    $('acctRenew').textContent = sub ? (sub.cancelAtPeriodEnd ? tr('Ends {date}', { date: date(sub.periodEnd) }) : tr('Renews {date}', { date: date(sub.periodEnd) })) : '';
    const shown = plans.filter((p) => ['free', 'supporter', 'plus'].includes(p.id)); // the only three tiers
    $('acctPlans').replaceChildren(...shown.map((p) => el('div', { className: 'acct-plan' + (p.id === current ? ' current' : '') },
      el('b', { textContent: String(p.name).replace('VoxelPort ', '') }),
      el('span', { textContent: p.priceInr ? tr('₹{n} a month', { n: p.priceInr }) : tr('Free') }),
      el('span', { textContent: p.id === current ? tr('Your plan') : p.tagline || '' }))));
    const buyable = plans.filter((p) => p.purchasable && p.id !== current);
    const actions = [];
    if (sub && !sub.cancelAtPeriodEnd) actions.push(button(tr('Cancel at period end'), () => act('POST', '/api/subscription/cancel', null, tr('Cancel your plan at the end of this period?')), 'ghost'));
    if (sub && sub.cancelAtPeriodEnd) actions.push(button(tr('Keep my plan'), () => act('POST', '/api/subscription/resume'), 'ghost'));
    for (const p of buyable) actions.push(button(tr('Get {plan}', { plan: String(p.name).replace('VoxelPort ', '') }), () => requestPayment(p), 'primary'));
    actions.push(button(tr('Support VoxelPort'), () => { const l = $('supportLink'); if (l) l.click(); }, 'ghost'));
    $('acctPlanActions').replaceChildren(...actions);
    $('acctPlanNote').textContent = buyable.length ? '' : tr('Paid plans are paused right now. You can still support VoxelPort with a tip.');
  }

  function renderThisPc() {
    const box = $('acctThisPc');
    const id = discord && discord.thisId;
    $('acctThisId').textContent = id ? id.slice(0, 4) + '…' + id.slice(-4) : '…';
    const linkError = discord && discord.linkError;
    const linked = me && me.thisDevice && (me.servers || []).some((s) => s.vpId.startsWith(me.thisDevice));
    box.className = linkError ? 'acct-bad' : 'acct-ok';
    if (linkError) box.textContent = tr("This PC isn't linked to your account: {reason}", { reason: linkError });
    else if (linked) box.textContent = discord && discord.rank && discord.rank !== 'free'
      ? tr('Linked to your account. Your {rank} rank is on every relay.', { rank: RANKS[discord.rank].replace('★ ', '') })
      : tr('Linked to your account.');
    else box.textContent = tr('Checking…');
  }

  function renderPcs() {
    const list = (me && me.servers) || [];
    $('acctPcCount').textContent = list.length ? String(list.length) : '';
    if (!list.length) { $('acctPcs').replaceChildren(el('p', { className: 'hint', textContent: tr('No PCs linked yet.') })); return; }
    const here = me.thisDevice;
    $('acctPcs').replaceChildren(...list.map((s) => {
      const isHere = here && s.vpId.startsWith(here);
      const title = s.label || (isHere ? tr('This PC') : tr('PC {id}', { id: s.vpId.slice(0, 6) }));
      return el('div', { className: 'acct-row' },
        el('span', { className: 'what' }, el('b', { textContent: isHere && s.label ? title + ' · ' + tr('this PC') : title }), el('span', { textContent: ago(s.lastSeenAt) })),
        isHere ? null : button(tr('Unlink'), () => act('DELETE', '/api/servers/' + encodeURIComponent(s.vpId), null, tr('Unlink this PC? It stops getting your plan on the relays.'))));
    }));
  }

  function renderAddresses() {
    const list = (me && me.addresses) || [];
    const limit = me && me.plan && me.plan.entitlements ? me.plan.entitlements.extraAddresses : 0;
    $('acctAddrCount').textContent = limit ? tr('{n} of {max}', { n: list.length, max: limit }) : '';
    $('acctAddrs').replaceChildren(...(list.length ? list.map((a) => el('div', { className: 'acct-row' },
      el('span', { className: 'what' }, el('b', { className: 'acct-mono', textContent: a.name }), el('span', { textContent: a.active ? tr('Reserved for you') : tr('Not active on your current plan') })),
      button(tr('Release'), () => act('DELETE', '/api/addresses/' + encodeURIComponent(a.name), null, tr('Release {name}? Someone else can take it.', { name: a.name }))))) : [el('p', { className: 'hint', textContent: tr('Claim a custom address from a server’s Settings. Supporters keep it as long as their rank lasts.') })]));
    $('acctAddrNote').textContent = list.length ? '' : tr('friends remember names better than numbers :)');
  }

  function renderPayments() {
    const list = ((me && me.payments) || []).filter((p) => p.status !== 'failed');
    $('acctPaymentsCard').hidden = !list.length;
    $('acctPayments').replaceChildren(...list.map((p) => el('div', { className: 'acct-row' },
      el('span', { className: 'what' }, el('b', { textContent: tr('₹{n} · {plan}', { n: p.amountInr, plan: p.planId || '' }) }), el('span', { textContent: date(p.at) + ' · ' + p.status + (p.reference ? ' · ' + p.reference : '') })),
      p.status === 'pending' ? button(tr('Cancel'), () => act('DELETE', '/api/payments/' + encodeURIComponent(p.id))) : null)));
  }

  function render() {
    renderHero();
    const signedIn = !!(discord && discord.discordName);
    $('acctSignOutBtn').textContent = signedIn ? tr('Sign out') : tr('Continue with Discord');
    if (!me) return;
    renderPlan(); renderThisPc(); renderPcs(); renderAddresses(); renderPayments();
  }

  // ─── Actions ──────────────────────────────────────────────────────────────────────────────────────
  async function act(method, path, body, confirmText) {
    if (busy) return;
    if (confirmText && !window.confirm(confirmText)) return;
    busy = true;
    const r = await api(method, path, body || {});
    busy = false;
    if (!r.ok) { showError(r.error); return; }
    await load();
    if (window.vp.discordRecheck) window.vp.discordRecheck().catch(() => {});
  }
  async function requestPayment(plan) {
    const r = await api('POST', '/api/payments/request', { planId: plan.id });
    if (!r.ok) { showError(r.error); return; }
    await load();
    const upi = me && me.upi;
    if (upi && upi.id) showError(tr('Pay ₹{n} by UPI to {upi} with the note {ref}. Your plan starts once the payment is confirmed.', { n: plan.priceInr, upi: upi.id, ref: r.data.reference || '' }));
  }

  $('acctRefreshBtn').addEventListener('click', () => { load(); if (window.vp.discordRecheck) window.vp.discordRecheck().catch(() => {}); });
  $('acctSignOutBtn').addEventListener('click', async () => {
    if (discord && discord.discordName) {
      if (!window.confirm(tr('Sign out of VoxelPort on this PC?'))) return;
      await window.vp.discordSignOut();
      me = null;
      render();
    } else {
      await window.vp.discordSignIn();
      load();
    }
  });
  $('acctCopyIdBtn').addEventListener('click', async () => {
    await window.vp.copySupporterID();
    const b = $('acctCopyIdBtn');
    b.textContent = tr('Copied!');
    setTimeout(() => { b.textContent = tr('Copy ID'); }, 1500);
  });

  // The address backup controls live in App settings for people who look there; the Account screen shows the same ones.
  const backupGroup = $('setBackupGroup');
  if (backupGroup) {
    backupGroup.classList.add('acct-backup');
    $('acctThisPc').parentElement.append(backupGroup);
  }

  window.openAccount = () => { window.showScreen('screen-account'); render(); load(); };
  window.vp.on('discord:state', (next) => { discord = next; render(); });
  window.vp.discordState().then((s) => { discord = s; render(); }).catch(() => {});
})();
