// Core: state, helpers, actions, menus and sheets, undo, drawing slides from objects and themes, and the show itself.
'use strict';

/* ───────── helpers ───────── */
const $ = id => document.getElementById(id);
const BR = html`<br>`;
const lines = s => html`${String(s == null ? '' : s).split('\n').map((l, n) => n ? [BR, l] : l)}`;
const two = n => String(n).padStart(2, '0');
const fmt = t => {
  const s = Math.abs(t);
  return (t < 0 ? '-' : '') + [Math.floor(s / 3600), Math.floor(s / 60) % 60, Math.floor(s % 60)].map(two).join(':');
};
const mmss = t => `${Math.floor(t / 60)}:${two(Math.floor(t % 60))}`;
const svg = (d, w = 1.4, s = 13) => html`<svg width="${s}" height="${s}" viewBox="0 0 13 13" fill="none" stroke="currentColor" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"><path d="${d}"/></svg>`;
// A label that swaps between two wordings keeps the width of the longer one, so nothing beside it moves when it changes.
const sw = (on, a, b) => html`<span class="ui-sw" data-w="${on ? b : a}">${on ? a : b}</span>`;
const I = {
  // what the editor adds (26 November): each kind drawn, so the row of them reads at a glance
  addText: svg('M3 3h7M6.500 3v7.500'), addShape: svg('M1.800 6.300h5v5h-5zM11.300 4.200a2.500 2.500 0 1 1-5 0 2.500 2.500 0 0 1 5 0z', 1.2),
  addPic: svg('M1.500 2.500h10v8h-10zM1.500 9l3-3 2.500 2.500L8.500 7l3 3M8.800 4.800h.01', 1.2), addWeb: svg('M6.500 1.500a5 5 0 1 0 0 10 5 5 0 0 0 0-10zM1.500 6.500h10M6.500 1.500c-1.700 1.600-1.700 8.400 0 10M6.500 1.500c1.700 1.600 1.700 8.400 0 10', 1.1),
  addNdi: svg('M6.500 6.500h.01M4.400 4.400a3 3 0 0 0 0 4.200M8.600 4.400a3 3 0 0 1 0 4.200M2.700 2.700a5.400 5.400 0 0 0 0 7.600M10.300 2.700a5.400 5.400 0 0 1 0 7.600', 1.2),
  addPhone: svg('M4 1.300h5v10.400H4zM6 9.900h1', 1.2), addLinked: svg('M6.500 1.500a5 5 0 1 0 0 10 5 5 0 0 0 0-10zM6.500 3.800v2.800l1.900 1.100', 1.2),
  addBox: svg('M1.800 2.800h9.400v7.400H1.800zM3.800 5.300h5.400M3.800 7.600h3.600', 1.2),
  undo: svg('M4.800 3L2.300 5.500 4.800 8M2.300 5.500h5.700a2.500 2.500 0 0 1 0 5H6.200', 1.4), redo: svg('M8.200 3l2.500 2.500L8.200 8M10.700 5.500H5a2.500 2.500 0 0 0 0 5h1.800', 1.4),
  note: svg('M5 10.300a1.700 1.700 0 1 1-1.700-1.700A1.700 1.700 0 0 1 5 10.300zM5 10.300V3.200l6-1.400v7.300M11 9a1.700 1.700 0 1 1-1.700-1.700A1.700 1.700 0 0 1 11 9z', 1.3),
  theme: svg('M6.500 2a4.500 4.500 0 1 0 0 9 4.500 4.500 0 0 0 0-9zM6.500 2v9M6.500 4.500h3.800M6.500 6.500h4.500M6.500 8.500h3.800', 1.2), template: svg('M2 3h9v7.500H2zM2 5.500h9M5.200 5.500v5', 1.2), layers: svg('M2 8.700l4.500 2 4.500-2M2 6l4.500 2 4.500-2-4.500-2z', 1.2), monitor: svg('M2 2.800h9v6H2zM4.800 11h3.400M6.500 8.800V11', 1.2),
  playlist: svg('M2 3.5h.01M2 6.5h.01M2 9.5h.01M4.800 3.500h6.200M4.800 6.500h6.200M4.800 9.500h6.200', 1.6), library: svg('M2.800 2.500v7.500M5.500 2.500v7.500M8 3.200l2.300 6.800M1.500 11h10', 1.5),
  list: svg('M2 3.5h9M2 6.5h9M2 9.5h9'), pen: svg('M2 11l.6-2.6L9 2l2 2-6.4 6.4z', 1.3), chev: svg('M3 5l3.5 3.5L10 5', 1.6), more: svg('M3 6.5h.01M6.5 6.5h.01M10 6.5h.01', 2.4),
  plus: svg('M6.5 2.5v8M2.5 6.5h8', 1.6), x: svg('M3 3l7 7M10 3l-7 7', 1.6), check: svg('M2.5 7l2.8 2.8L10.500 3.500', 1.8), back: svg('M8 2.5L4.5 6.500 8 10.500', 1.8),
  play: html`<svg width="12" height="12" viewBox="0 0 12 12" fill="currentColor"><path d="M3 1.5v9l7.5-4.5z"/></svg>`,
  pause: html`<svg width="12" height="12" viewBox="0 0 12 12" fill="currentColor"><rect x="2.5" y="2" width="2.5" height="8"/><rect x="7" y="2" width="2.5" height="8"/></svg>`,
  reset: svg('M2.5 6.5A4 4 0 1 0 6.5 2.5M8 1L6.5 2.5 8 4'), prev: svg('M8 2.5L4.5 6.5 8 10.500', 1.8), next: svg('M5 2.5l3.500 4-3.500 4', 1.8), fwd: svg('M10.5 6.5A4 4 0 1 1 6.5 2.5M5 1l1.5 1.5L5 4'),      // forward 10 seconds: a circle turning clockwise, open at the upper right, its head at the top pointing right; reset turns the other way (as built, 24 November)
  info: svg('M6.5 6v3.500M6.500 3.700h.01M6.500 1.500a5 5 0 1 0 0 10 5 5 0 0 0 0-10z'), words: svg('M2 3h9M2 6h9M2 9h5.500'), arr: svg('M2 4h6.500M2 9h6.500M9 2.500L11 4 9 5.500M9 7.500L11 9l-2 1.500'), notes: svg('M3 2h7v9H3zM5 4.500h3M5 6.500h3M5 8.500h2'),
  grid: svg('M2 2h3.700v3.700H2zM7.300 2H11v3.700H7.300zM2 7.300h3.700V11H2zM7.300 7.300H11V11H7.300z', 1.2), easy: svg('M2 3.500h9M2 6.500h9M2 9.500h9'), table: svg('M2 2.500h9v8H2zM2 5.500h9M5.500 2.500v8', 1.2),
  left: svg('M2 3h9M2 6.5h5.5M2 10h7.500'), center: svg('M2 3h9M3.800 6.500h5.400M2.800 10h7.400'), right: svg('M2 3h9M5.500 6.500H11M3.500 10H11'),
  top: svg('M2 2h9M6.500 11V5M4 7.500L6.500 5 9 7.500'), middle: svg('M2 6.500h9M6.500 1.500v3M6.500 11.500v-3'), bottom: svg('M2 11h9M6.500 2v6M4 5.500L6.500 8 9 5.500'),
  song: svg('M2 3h9v7.500H2zM4 5.500h5M4 7.800h3', 1.2), book: svg('M6.500 3.500C5 2.500 3.200 2.500 1.500 3v7.500c1.700-.500 3.500-.500 5 .500 1.500-1 3.300-1 5-.500V3c-1.700-.500-3.500-.500-5 .500zM6.500 3.500V11', 1.2),
  film: svg('M2 2.500h9v8H2zM4.200 2.500v8M8.800 2.500v8M2 6.500h2.200M8.800 6.500H11', 1.2), loop: svg('M3 5a3.500 3.500 0 0 1 6.500-1M10 8a3.500 3.500 0 0 1-6.500 1M9.500 2v2H7.500M3.500 11V9h2'), slot: svg('M2.500 2.500h8v8h-8z', 1.2),
  sound: svg('M2 5v3h2l3 2.500v-8L4 5zM9 4.500a3 3 0 0 1 0 4'), mute: svg('M2 5v3h2l3 2.500v-8L4 5zM9 5l2.500 3M11.500 5L9 8'),
  eye: svg('M1.500 6.500s2-3.500 5-3.500 5 3.500 5 3.500-2 3.500-5 3.500-5-3.500-5-3.500zM6.500 5a1.500 1.500 0 1 0 0 3 1.500 1.500 0 0 0 0-3z', 1.2), lock: svg('M3.500 6h6v5h-6zM4.800 6V4.300a1.700 1.700 0 0 1 3.400 0V6', 1.2),
};

let toastTimer;
/* ───────── notices: one system (the owner, 22 November: "we need to fix how any notice shows up") ─────────
   Where: one line in the top bar's middle, between the find box and the clock, so it never covers the previews, the slides
   or the media strip, and nothing moves when it comes or goes. One at a time; a newer one takes the place of the older.
   What earns one: trouble (amber dot), a refusal that says why nothing happened, and things that happen out of sight (added
   to another playlist, copied, a file read or written, the app's answers). Never a confirmation of what the operator just
   did and can see (undone, opened, removed: Undo is the way back).
   How long: information 4 s; trouble 8 s; one that needs an answer (a song changed outside) stays until answered. Every
   notice has an × that is always there; clicking an action answers it. */
// The owner chose this on 22 November ("i like that idea better it saves on real estate and has all messages in one place"):
// a status button in the top bar's middle, and the list it opens. Trouble and questions are counted in amber; what happens
// out of sight goes in the list with a quiet dot; a refusal is a brief cue at the place of action, never an entry.
const NOTES = []; let noteSeq = 0;      // the list, newest first
function toast(text, o = {}) { NOTES.unshift({ id: ++noteSeq, kind: o.kind || 'info', text, time: new Date(), seen: false, action: o.action || null }); if (NOTES.length > 40) NOTES.length = 40; renderNote(); }
const trouble = (text, o = {}) => toast(text, { ...o, kind: 'trouble' });
// Saved sign-ins macOS kept from the app (a Mac only; drawn for dev.37, not approved). The owner, 15 December: "One notice,
// send to design". After an update macOS asks once for each saved sign-in whether SoftPresenter may read it; a Cancel there is
// a Deny. One amber notice names every one that was kept back, with one key. It is one entry that is rewritten in place: when
// some come back it names the ones left, and when none are left it goes, with nothing said. Two whole sentences, one for a
// single name and one for several, so each translates as one string; the names are brands and are never translated.
const KEYCHAIN_HOW = 'Nothing is lost. Press Try Again, and when macOS asks, choose Always Allow and type this Mac’s password.';
const keychainWords = names => names.length === 1 ? `macOS kept SoftPresenter from reading the saved sign-in for ${names[0]}. ${KEYCHAIN_HOW}`
  : `macOS kept SoftPresenter from reading these saved sign-ins: ${names.join(', ')}. ${KEYCHAIN_HOW} It asks once for each.`;
function keychainNote(names) { const i = NOTES.findIndex(n => n.key === 'keychain'); state.keychain = names;
  if (!names.length) { if (i >= 0) NOTES.splice(i, 1); }
  else if (i >= 0) NOTES[i].text = keychainWords(names);
  else NOTES.unshift({ id: ++noteSeq, key: 'keychain', kind: 'warn', text: keychainWords(names), time: new Date(), seen: false, action: ['Try Again', 'keychainRetry'] });
  renderNote(); }
// A refusal (why nothing happened): a brief cue under what was clicked, or under the preview's readout when it was a key
let lastAct = { rect: null, at: 0 };
function refuse(text) {
  const near = Date.now() - lastAct.at < 600 && lastAct.rect, foot = document.querySelector('#pgFoot .txtline') || document.querySelector('#pgFoot');
  const r = near || (foot && foot.getBoundingClientRect()); let h = $('hint');
  if (!h) { h = document.createElement('div'); h.id = 'hint'; h.className = 'hint'; h.setAttribute('role', 'status'); document.body.appendChild(h); }
  h.textContent = text; h.classList.add('on');
  const w = Math.min(360, innerWidth - 20); h.style.maxWidth = w + 'px';
  if (r) { h.style.left = Math.max(10, Math.min(r.left, innerWidth - w - 10)) + 'px'; h.style.top = Math.min(r.bottom + 6, innerHeight - 50) + 'px'; }
  clearTimeout(h._t); h._t = setTimeout(() => h.classList.remove('on'), 2400);
}
// questions waiting for an answer: kept in place until answered (today, a song changed outside SoftPresenter)
const openAsks = () => { if (typeof REMOTE !== 'undefined' && REMOTE.on) return remoteAsks(); const s = state.changedOutside && songById(state.changedOutside);
  // a device that wants to show its screen (Ask me each time): nothing of its picture is taken before Allow
  const m = state.mirrorAsk ? [{ kind: 'ask', text: `${state.mirrorAsk} wants to show its screen.`, actions: [['Allow', 'mirror:allow'], ['Don’t Allow', 'mirror:deny']] }] : [];
  return [...m, ...(s ? [{ kind: 'ask', html: html`<b>${s.title}</b> was changed outside SoftPresenter. Read it again from its file, or keep SoftPresenter’s version and write it over the file?`, actions: [['Reload', 'outside:reload'], ['Keep mine', 'outside:keep']] }] : [])]; };
// what the slot shows
function renderNote() {
  const el = $('note'); if (!el) return;
    const asks = openAsks(), unseen = NOTES.filter(n => !n.seen), bad = asks.length + unseen.filter(n => n.kind === 'trouble').length, info = unseen.length - unseen.filter(n => n.kind === 'trouble').length;
    el.className = 'note nb';
    // In the dashboard look it is a key that says what it is, NOTICES, with a lamp, and it sits with the other keys at the right
    // of the bar (the owner, 9 December: "hard to understand what that button is at first glance and its just in an awkwared
    // stop"). The lamp is dark with nothing new, white with something new, orange with a number when something needs you.
    if (state.tabLook) { const home = document.querySelector('.top-right'); if (home && el.parentNode !== home) home.insertBefore(el, $('outAudience'));
      // The lamp's colour says what kind is waiting, the most pressing first: red, something went wrong; amber, a warning or a
      // question that needs an answer; blue, an update is ready; white, something new to read. Dark: nothing new.
      const has = k => unseen.some(n => n.kind === k), lvl = has('trouble') ? 'err' : asks.length || has('warn') ? 'warn' : has('update') ? 'upd' : unseen.length ? 'new' : '';
      const n = asks.length + unseen.filter(x => x.kind === 'trouble' || x.kind === 'warn').length, say = { err: 'Something went wrong: click to see', warn: asks.length ? 'A question is waiting: click to answer it' : 'A warning: click to see', upd: 'An update is ready', new: 'New notices', '': 'Notices' }[lvl];
      put(el, html`<button class="nbtn nkey ${lvl} ${state.notesOpen ? 'open' : ''}" data-a="notesOpen" aria-label="Notices${lvl ? ': ' + say : ''}" title="${say}"><i class="led"></i><span>Notices</span><b class="mono">${n ? (asks.length && n === asks.length ? '?' : n) : ''}</b></button>`); }      // the number's room is always kept, so the key never changes width
    else
    put(el, html`<button class="nbtn ${bad ? 'warn' : info ? 'new' : ''} ${state.notesOpen ? 'open' : ''}" data-a="notesOpen" aria-label="Notices${bad ? `: ${bad} need${bad === 1 ? 's' : ''} you` : info ? ': new' : ''}" title="${asks.length ? 'A question is waiting: click to answer it' : bad ? 'Something went wrong: click to see' : info ? 'New notices' : 'Notices'}">${svg('M3 4.500h7M3 7h7M3 9.500h4.500', 1.3)}${bad ? html`<b>${asks.length && !unseen.some(n => n.kind === 'trouble') ? '?' : bad}</b>` : info ? html`<i class="nd"></i>` : ''}</button>`);
    renderNotesPanel();
}
// The list: a panel under the button, newest first, every notice's full text, its time and its buttons; questions first.
// Opening it marks everything seen; Clear All empties it (a question stays until answered).
function renderNotesPanel() {      // times in the computer's 12- or 24-hour way, no AM/PM, like the clock
  let p = $('notesPanel'); if (!state.notesOpen) { if (p) p.remove(); return; }
  if (!p) { p = document.createElement('div'); p.id = 'notesPanel'; p.className = 'notes'; p.setAttribute('role', 'dialog'); p.setAttribute('aria-label', 'Notices'); document.body.appendChild(p); }
  const b = document.querySelector('.nbtn'), r = b && b.getBoundingClientRect(), w = 380; p.style.left = r ? Math.max(10, Math.min(r.left + r.width / 2 - w / 2, innerWidth - w - 10)) + 'px' : '50%'; p.style.top = r ? r.bottom + 8 + 'px' : '60px';
  const asks = openAsks(), hm = d => d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }).replace(/\s?[AaPp]\.?[Mm]\.?$/, ''), mark = k => html`<i class="nk ${k}">${k === 'ask' ? '?' : ''}</i>`;
  const row = n => html`<div class="nrow ${n.kind} ${n.seen ? 'seen' : ''}">${mark(n.kind)}<div class="nt"><p>${n.html || n.text}</p>${(n.actions || (n.action ? [n.action] : [])).length ? html`<div class="nacts">${(n.actions || [n.action]).map(([t, a], k) => html`<button class="btn sm ${k === 0 && n.kind === 'ask' ? 'primary' : ''}" data-a="${a}">${t}</button>`)}</div>` : ''}</div>${n.time ? html`<span class="ntime mono">${hm(n.time)}</span>` : ''}</div>`;
  put(p, html`<div class="nhead"><b>Notices</b><span class="sp"></span><button class="btn sm" data-a="notesClear" ${{ disabled: !NOTES.length }}>Clear All</button></div>
    <div class="nlist">${asks.map(row)}${NOTES.length ? NOTES.map(row) : asks.length ? '' : html`<p class="nnone">Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.</p>`}</div>`);
}
document.addEventListener('mousedown', e => { if (state.notesOpen && !e.target.closest('#notesPanel, .nbtn')) A.notesOpen(); });      // a click elsewhere closes it

/* ───────── state: what this browser is looking at, and what the screens hold ───────── */
const state = {
  mode: 'show',                               // show | bible | edit | themes | settings
  src: { type: 'pl', id: DOC.playlists[0].id }, srcMenu: false, filter: '',
  openItem: null, openSong: DOC.songs[1].id, picked: { deck: null, set: [] }, itemPick: [], itemAnchor: null, itemCursor: null, heldDeck: null, songPick: [], mediaPick: [], arrOpen: {},
  live: null,                                 // { deck, q, s }: where the show is
  on: null,                                   // what the screens hold: { slide, songId, kind, title, group, n, total }
  mediaOn: null, mediaPl: null, video: { playing: true, pos: 0, loop: true, mute: true },
  build: 0, cue: null, propsOn: [], message: null, messageLeft: 0, ann: null, vox: null, advanceLeft: 0,
  audio: { pl: null, track: 0, pos: 0, playing: false, volume: 80, through: true, shuffle: false, crossfade: 3 },
  audience: true, stage: true, monitor: 'Audience', tab: 'Timers', stageMsg: '', test: 'off', identify: false,
  bible: { ref: { book: 'John', chapter: 3, from: 16, to: 18 }, rows: [{ bible: 'syn', verse: 'verse1', ref: 'ref1' }, { bible: 'kjv', verse: 'verse2', ref: 'ref2' }],
    opts: { per: 'verse', numbers: false, name: false, refAt: 'every', theme: null }, view: 'page', lists: true, fold: true, side: 'books', history: [], installed: [], hint: [] },
  edit: { target: null, k: 0 }, sels: [], itab: 'Text', reflow: false, liveEdit: false, zoom: 'Fit', gridOn: false,
  themeSel: { theme: DOC.mainTheme, tpl: null },
  section: 'Screens', menu: null, sheet: null, clip: null, changedOutside: null,
};
state.openItem = DOC.playlists[0].items[3].id;

/* ───────── lookups ───────── */
const byId = (list, id) => list.find(x => x.id === id);
const songById = id => byId(DOC.songs, id);
const mediaById = id => byId(DOC.media, id);
const playlist = () => byId(DOC.playlists, state.src.id);
const groupColour = name => { const g = DOC.groups.find(x => x.name === name) || DOC.groups.find(x => name.toLowerCase().startsWith(x.name.toLowerCase().split(' ')[0])); return g ? g.color : '#808080'; };
const slideWords = (s, role) => !s ? '' : (s.objects.find(o => o.role === (role || 'main')) || s.objects.find(o => o.kind === 'text' && !o.linked) || { text: '' }).text || '';
// How small a slide's words must be written to fit its box when they stand in for its picture: by the lines they will take
const wordsFit = w => { const n = String(w).split('\n').reduce((n, l) => n + Math.max(1, Math.ceil(l.length / 26)), 0); return n > 9 ? 'sl-w3' : n > 5 ? 'sl-w2' : ''; };
const allWords = s => s.objects.filter(o => o.kind === 'text').map(o => o.text).join('\n');

/* ───────── actions: every control names one, so there is one click handler ───────── */
const A = {}, C = {}, M = {};
function act(str, el, ev) {
  const n = str.indexOf(':'), name = n < 0 ? str : str.slice(0, n), args = n < 0 ? [] : str.slice(n + 1).split(',');
  if (!A[name]) return console.warn('No action called', name);
  return A[name](args, el, ev);
}

// Whether this page runs the app (remote.js), or shows the sample
const onApp = () => typeof REMOTE === 'object' && REMOTE.on;
// Whether a thing's own menu (its ⋯) holds anything: on a page that runs the app only what the app takes from it (remoteLines)
const hasMenu = kind => !onApp() || remoteHasMenu(kind);
// A menu: [{ t: label, f: what it does, on: ticked, sub: [...], sep: true, dim: true, app: who may on a page that runs the app }]
// (app: 'show', it runs the show; 'change', it changes what is kept; 'box', one a phone in a room may make at a Room box alone; 'password', one it may not make: see
// remoteLines. A line without it is done at the computer, and isn't offered there.)
function openMenu(items, x, y) { if (!items.some(Boolean)) return; state.menu = { stack: [items.filter(Boolean)], x, y }; renderMenu(); }
function closeMenu() { if (state.menu) { state.menu = null; renderMenu(); } }
function renderMenu() {
  const m = state.menu, el = $('menu');
  if (!m) { el.hidden = true; el.replaceChildren(); return; }
  const items = m.stack[m.stack.length - 1];
  el.hidden = false;
  put(el, m.stack.length > 1 ? html`<button class="ui-mi back" data-a="menuBack">${I.back} Back</button>` : '',
    items.map((it, n) => it.sep ? html`<i class="ui-sep"></i>` : it.head ? html`<span class="ui-mh">${it.head}</span>`
      : html`<button class="ui-mi ${it.dim ? 'dim' : ''}" data-a="menuPick:${n}"><span class="ck">${it.on ? I.check : ''}</span><span class="t">${it.t}</span>${it.sub ? html`<span class="go">${I.next}</span>` : it.k ? html`<kbd>${keyText(it.k)}</kbd>` : ''}</button>`));
  const w = 232, h = el.offsetHeight;
  el.style.left = Math.max(8, Math.min(m.x, innerWidth - w - 8)) + 'px';
  el.style.top = Math.max(8, Math.min(m.y, innerHeight - h - 8)) + 'px';
  const first = el.querySelector('.ui-mi:not(.dim):not(.back)'); if (first) first.focus({ preventScroll: true });      // so the arrows and Enter work in it at once
}
A.menuBack = () => { state.menu.stack.pop(); renderMenu(); };
A.menuPick = ([n]) => {
  const it = state.menu.stack[state.menu.stack.length - 1][+n];
  if (it.dim) return;
  if (it.sub) { state.menu.stack.push(it.sub.filter(Boolean)); return renderMenu(); }
  closeMenu(); if (it.f) it.f();
};
A.menu = ([kind, ...args], el) => { const r = el.getBoundingClientRect(); openMenu(M[kind](args), r.left, r.bottom + 4); };

// What a sheet asks for can be kept: said by whoever opens it ({ app: true }), since on a page that runs the app most of what could
// be asked for is done at the computer, and a form that can't be kept is not opened there (remote.js).
const APP_KEEPS = { app: true };
// A sheet: a small window over the page. { title, body, buttons: [{ t, f, primary }], wide }
// sh.key: a sheet drawn again under the same key is the same sheet changed, so it keeps its scroll and focus
function openSheet(sh) { const again = !!(sh.key && state.sheet && state.sheet.key === sh.key); state.sheet = sh; renderSheet(again); if (again) return; const first = $('sheet').querySelector('input, textarea, select'); if (first) first.focus(); }
function closeSheet() { const was = state.sheet; state.sheet = null; state.capture = null; renderSheet(); if (was && was.shut) was.shut(); }      // shut: what a sheet does however it is left
function renderSheet(keep = false) {
  const s = state.sheet, el = $('sheet'), sb = keep && el.querySelector('.ui-sb'), at = sb ? sb.scrollTop : 0;
  const had = keep && el.contains(document.activeElement) ? document.activeElement : null, hk = had && (had.getAttribute('data-a') || had.getAttribute('data-c'));
  if (!s) { el.hidden = true; el.replaceChildren(); return; }
  el.hidden = false;
  setTimeout(() => fitAll(el), 0);
  put(el, html`<div class="ui-sheet ${s.wide ? 'wide' : ''} ${s.cls || ''}"><div class="ui-sh"><b>${s.title}</b><button class="iconbtn" data-a="sheetClose" aria-label="Close">${I.x}</button></div>
    <div class="ui-sb">${s.body}</div><div class="ui-sf">${s.note ? html`<span class="sub">${s.note}</span>` : html`<span></span>`}
      ${(s.buttons || [{ t: 'Done' }]).map((b, n) => html`<button class="btn ${b.primary ? 'primary' : ''}" data-a="sheetBtn:${n}" ${{ disabled: !!b.off, title: b.off && b.why ? b.why : null }}>${b.t}</button>`)}</div></div>`);      // off: greyed, with why as its hover
  if (at) el.querySelector('.ui-sb').scrollTop = at;
  if (hk) { const g = el.querySelector(`[data-a="${CSS.escape(hk)}"], [data-c="${CSS.escape(hk)}"]`); if (g) g.focus({ preventScroll: true }); }
}
A.sheetClose = () => closeSheet();
A.sheetBtn = ([n]) => { const b = (state.sheet.buttons || [{ t: 'Done' }])[+n]; if (b.f && b.f() === false) return; if (!b.keep) closeSheet(); };
// (done: what is done with the answer; false keeps the sheet open, with what was typed)
function ask(title, label, value, done, more = {}) {
  openSheet({ title, body: html`<label class="ui-f"><span class="cap">${label}</span><input class="field" id="askVal" value="${value}" ${{ placeholder: more.placeholder || null }}></label>${more.extra || ''}`,
    note: more.note, buttons: [{ t: 'Cancel' }, { t: more.ok || 'OK', primary: true, f: () => { const v = $('askVal').value.trim(); if (!v && !more.allowEmpty) return false; return done(v); } }] });
}
// Undo covers it, so it goes at once: no question and no notice. (Only what can't be undone asks, with confirmDo.)
const undoable = (_q, _w, _b, done) => done();
function confirmDo(title, text, ok, done) { openSheet({ title, body: html`<p class="ui-p">${text}</p>`, buttons: [{ t: 'Cancel' }, { t: ok, primary: true, f: done }] }); }
const field = (label, inner) => html`<label class="ui-f"><span class="cap">${label}</span>${inner}</label>`;
const options = (list, now) => html`${list.map(x => { const [v, t] = Array.isArray(x) ? x : [x, x]; return html`<option value="${v}" ${{ selected: String(v) === String(now) }}>${t}</option>`; })}`;
// more: { value: attributes for that one button }, such as a reason it is greyed
const seg = (list, now, action, more = {}) => html`<div class="seg">${list.map(x => { const [v, t] = Array.isArray(x) ? x : [x, x]; return html`<button class="${String(v) === String(now) ? 'on' : ''}" data-a="${action}:${v}" ${more[v] || null}>${t}</button>`; })}</div>`;

/* ───────── undo: every change to what is saved goes through mutate ───────── */
let undoStack = [], redoStack = [];
function restore(json) {      // timers and props that are counting keep counting: only what was edited goes back
  const d = JSON.parse(json), running = new Map([...DOC.timers, ...DOC.props].map(x => [x.id, x]));
  for (const k of Object.keys(DOC)) delete DOC[k]; Object.assign(DOC, d);
  for (const t of DOC.timers) { const was = running.get(t.id); if (was) { t.left = was.left; t.run = was.run; } }
  for (const p of DOC.props) { const was = running.get(p.id); if (was && was.left != null) p.left = was.left; }
}
function mutate(fn) {
  undoStack.push(JSON.stringify(DOC)); if (undoStack.length > 80) undoStack.shift(); redoStack = [];
  fn();
  if (state.mode === 'edit' && state.edit.target && state.edit.target.type === 'slide' && typeof catTouched === 'function') catTouched(songById(state.edit.target.songId));      // a song from the catalog, changed here, is never updated from it
  afterChange();
}
// After a change or an undo, anything this page was pointing at may be gone: point it somewhere that exists.
function fixState() {
  deckCache = null;
  if (state.monScreen && !byId(DOC.screens, state.monScreen)) state.monScreen = null;
  if (state.cue && !deckByKey(state.cue.deck)) { state.cue = null; if (onApp()) enterFrom = Date.now() + 1000; }
  if (state.live && state.live.deck === 'bible-held' && !state.heldBible) state.live = null;
  if (!DOC.settings.sound) DOC.settings.sound = { main: 'default', music: { to: 'main', pair: 0 }, video: { to: 'main', pair: 0, level: 100 }, stream: { music: false, video: true } };
  if (state.src.type === 'pl' && !byId(DOC.playlists, state.src.id)) state.src = { type: 'pl', id: DOC.playlists[0].id };
  if (state.src.type === 'lib' && state.src.id !== 'all' && !byId(DOC.libraries, state.src.id)) state.src = { type: 'lib', id: 'all' };
  if (state.src.type === 'cat' && !catOn()) state.src = { type: 'lib', id: 'all' };
  if (state.src.type === 'vox') state.src = { type: 'pl', id: DOC.playlists[0].id };
  if (!songById(state.openSong) && !(onApp() && state.src.type === 'lib' && songBase(state.openSong))) state.openSong = (DOC.songs[0] || {}).id;      // the app's song open in a library, deleted there: none is open, never another in its place for Enter to put up
  if (state.mediaView && !byId(DOC.mediaPlaylists, state.mediaView)) state.mediaView = null;
  if (state.mediaOn && !mediaById(state.mediaOn)) state.mediaOn = null;
  state.songPick = state.songPick.filter(songById); state.mediaPick = state.mediaPick.filter(mediaById);
  if (state.message && !byId(DOC.messages, state.message)) state.message = null;
  state.propsOn = state.propsOn.filter(id => byId(DOC.props, id));
  if (state.ann && !state.ann.remote && !(state.ann.song ? songById(state.ann.song) : annMedia())) state.ann = null;
  const t = state.edit.target;
  if (t && t.type === 'slide' && !songById(t.songId)) state.edit.target = DOC.songs[0] ? { type: 'slide', songId: DOC.songs[0].id, k: 0 } : null;
  if (t && t.type === 'prop' && !byId(DOC.props, t.id)) state.edit.target = { type: 'prop', id: (DOC.props[0] || {}).id };
  if (t && t.type === 'layout' && !byId(DOC.stageLayouts, t.id)) state.edit.target = { type: 'layout', id: DOC.stageLayouts[0].id };
  if (!byId(DOC.themes, state.themeSel.theme)) state.themeSel = { theme: DOC.mainTheme, tpl: null };
}
function afterChange() {   // the screens are left alone unless Live Edit is on
  fixState();
  if (state.live && state.layers_slide) {
    const d = deckByKey(state.live.deck);
    if (!d || !d.slides) { state.live = null; }
    else { state.live.q = Math.min(state.live.q, d.seq.length - 1); if (state.liveEdit) putUp(); }
  }
  render();
}
A.notesOpen = () => { state.notesOpen = !state.notesOpen; renderNote(); if (!state.notesOpen) { NOTES.forEach(n => { n.seen = true; }); renderNote(); } };      // seen once looked at, when the list closes
A.notesClear = () => { NOTES.length = 0; renderNote(); };
A.undo = () => { const u = undoStack.pop(); if (!u) return refuse('Nothing to undo'); redoStack.push(JSON.stringify(DOC)); restore(u); state.sels = []; afterChange();  };
A.redo = () => { const u = redoStack.pop(); if (!u) return refuse('Nothing to redo'); undoStack.push(JSON.stringify(DOC)); restore(u); state.sels = []; afterChange();  };

/* ───────── themes: a slide's box takes its place and look from the template unless it sets its own ───────── */
const themeFor = (song, themeId) => byId(DOC.themes, themeId || (song && song.theme) || DOC.mainTheme) || DOC.themes[0];
function templateFor(slide, song, kind, themeId, version) {
  const th = themeFor(song, themeId), fits = t => t.for === kind || t.for === 'both';
  const inVer = version && th.templates.filter(t => t.version === version && fits(t));      // a version wins over a slide's own template: changing the look is its point
  if (!(inVer && inVer.length) && slide.template) { const t = byId(th.templates, slide.template); if (t && !t.version) return t; }
  const fit = inVer && inVer.length ? inVer : th.templates.filter(t => !t.version && fits(t));
  if (kind === 'songs') { const two = slide.objects.some(o => o.role === 'translation' && o.text); return fit.find(t => t.objects.some(o => o.role === 'translation') === two) || fit[0] || th.templates[0]; }
  return fit[0] || th.templates[0];
}
const full = o => ({ ...o, frame: o.frame || { x: 460, y: 440, w: 1000, h: 200 }, style: o.kind === 'text' ? { ...DEF_STYLE, ...(o.style || {}) } : undefined });
function resolved(slide, ctx) {
  if (ctx.raw) return { bg: ctx.bg || '#000000', objects: slide.objects.map(full) };
  const th = themeFor(ctx.song, ctx.theme), tpl = templateFor(slide, ctx.song, ctx.kind || 'songs', ctx.theme, ctx.version);
  const boxes = tpl.objects.filter(o => o.role);
  // A template's shapes, pictures and videos go behind the words, except those it names in inFront (the app's in_front, dev.25):
  // those are drawn over the words, in their order
  const front = new Set(tpl.inFront || []), lay = o => ({ ...full(o), fromTheme: true });
  return { bg: th.bg, picture: th.picture,
    objects: [...tpl.objects.filter(o => !o.role && !front.has(o.id)).map(lay),
      ...slide.objects.filter(o => !(tpl.version && o.role && !boxes.some(x => x.role === o.role))).map(o => { const b = o.role && boxes.find(x => x.role === o.role);      // in a version, words with no box of theirs (the translation, say) are left off
        return { ...o, frame: o.frame || (b && b.frame) || { x: 120, y: 340, w: 1680, h: 400 }, style: o.kind === 'text' ? { ...DEF_STYLE, ...(b ? b.style : {}), ...(o.style || {}) } : undefined }; }),
      ...tpl.objects.filter(o => !o.role && front.has(o.id)).map(lay)] };
}

const CLIP = { triangle: 'polygon(50% 0,100% 100%,0 100%)', rhombus: 'polygon(50% 0,100% 50%,50% 100%,0 50%)', hexagon: 'polygon(25% 0,75% 0,100% 50%,75% 100%,25% 100%,0 50%)',
  star: 'polygon(50% 0,61% 35%,98% 35%,68% 57%,79% 91%,50% 70%,21% 91%,32% 57%,2% 35%,39% 35%)', arrow: 'polygon(0 30%,62% 30%,62% 0,100% 50%,62% 100%,62% 70%,0 70%)' };
const fillCSS = o => !o.gradient ? (o.fill || 'transparent') : o.gradient.kind === 'radial' ? `radial-gradient(circle, ${o.fill || '#000'}, ${o.gradient.to})` : `linear-gradient(${o.gradient.angle}deg, ${o.fill || '#000'}, ${o.gradient.to})`;

function linkedValue(o, ctx) {
  const now = new Date(), tm = DOC.timers.find(t => t.name === o.timer) || DOC.timers[0];
  switch (o.linked) {
    case 'clock': return now.toLocaleTimeString('en-GB').slice(0, 5);
    case 'date': return now.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' });
    case 'timer': return tm ? fmt(tm.left) : '';      // the time only, never the timer's name, as the app draws it
    case 'title': return ctx.title || (ctx.song ? ctx.song.title : 'Song title');
    case 'group': return ctx.slide ? ctx.slide.group || '' : '';
    case 'label': return ctx.slide ? ctx.slide.label || '' : '';
    case 'notes': return ctx.notes != null ? ctx.notes : ctx.slide ? ctx.slide.notes || '' : '';
    case 'next': return ctx.nextWords != null ? ctx.nextWords : 'The next slide’s words';
    case 'current': return ctx.currentWords != null ? ctx.currentWords : 'The words on screen';
    case 'stagemsg': return state.stageMsg;
    case 'copyright': return copyrightLine(ctx.song);
  }
  return '';
}
function copyrightLine(song) {
  if (!song) return '';
  const i = song.info || {}, parts = [];
  if (i.author) parts.push(i.author); if (i.year || i.publisher) parts.push(`© ${[i.year, i.publisher].filter(Boolean).join(' ')}`);
  if (i.ccli) parts.push(`CCLI Song # ${i.ccli}`); if (DOC.settings.ccliLicence) parts.push(`CCLI Licence # ${DOC.settings.ccliLicence}`);
  if (song.from && DOC.settings.catCredit && typeof CATALOG !== 'undefined') parts.push(`Songs: ${CATALOG.name}`);      // only if the church chooses it (Settings › Integrations)
  return parts.join(' · ');
}

// The app makes text that doesn't fit its box smaller until it does (and, if asked, bigger until it fills it).
// Here the real letters are measured after they are drawn.
function fitAll(root) {
  for (const el of root.querySelectorAll('.ob.text[data-fit]')) {
    const inner = el.firstElementChild; if (!el.clientHeight || inner.isContentEditable) continue;
    const [base, mode] = el.dataset.fit.split(','); let size = +base;
    const over = () => inner.scrollHeight > el.clientHeight + 1 || inner.scrollWidth > el.clientWidth + 1;
    el.style.fontSize = size + 'cqw';
    if (mode.includes('down')) for (let n = 0; n < 40 && over(); n++) { size *= .93; el.style.fontSize = size + 'cqw'; }
    if (mode.includes('up') && !over()) { for (let n = 0; n < 16 && !over(); n++) { size *= 1.07; el.style.fontSize = size + 'cqw'; } size /= 1.07; el.style.fontSize = size + 'cqw'; }
  }
  for (const m of root.querySelectorAll('.lv-end')) placeEndMark(m);
}
// The end of a song's mark, "*    *    *": under the lowest of the slide's own words, centred on their box, at 80% of the size of
// the largest words (an asterisk is a small mark; less is lost at the back of a room), in their colour and shadow, half a line
// of the largest words below them. It is a layer of its own beside the words,
// never inside their box, so the words keep their size and place. Where there is no room for it under the words (above the
// slide's bottom, or the copyright line when that shows), it isn't drawn: the words matter more.
// The end mark's look belongs to the theme (the owner, 27 November: "would be nice to be able to edit it, bigger, smaller"):
// which mark (SoftProjector's seven), its size against the words, its colour (the words' unless chosen), and its place.
const END_MARKS = ['*', '-', '°', '•', '●', '▪', '■'];
const endMarkOf = th => ({ mark: '*', size: 80, color: '', at: 'under', ...((th && th.endMark) || {}) });
const endMarkText = em => [em.mark, em.mark, em.mark].join('    ');
function placeEndMark(m) {
  const sl = m.parentElement, R = sl.getBoundingClientRect(); if (!R.height) return;
  const words = [...sl.querySelectorAll('.ob.text:not(.fromtheme)')].filter(o => o.firstElementChild && o.firstElementChild.textContent.trim());
  if (!words.length) { m.style.visibility = 'hidden'; return; }
  const bottom = o => o.firstElementChild.getBoundingClientRect().bottom, size = o => parseFloat(getComputedStyle(o).fontSize);
  const low = words.reduce((a, o) => bottom(o) > bottom(a) ? o : a), big = words.reduce((a, o) => size(o) > size(a) ? o : a), look = getComputedStyle(big.firstElementChild);
  const fs = size(big), box = low.getBoundingClientRect();
  const k = (+m.dataset.size || 80) / 100;
  m.style.fontSize = big.style.fontSize && big.style.fontSize.endsWith('cqw') ? parseFloat(big.style.fontSize) * k + 'cqw' : fs * k + 'px';
  m.style.color = m.dataset.color || look.color; m.style.textShadow = look.textShadow; m.style.fontFamily = look.fontFamily;
  const cp = sl.parentElement && sl.parentElement.querySelector('.lv-copy'), mh = m.getBoundingClientRect().height;
  const limit = (cp ? cp.getBoundingClientRect().top - R.top : R.height * .97) - mh, top = bottom(low) - R.top + fs * .5;
  if (top > limit) { m.style.visibility = 'hidden'; return; }
  const at = m.dataset.at === 'bottom' ? limit : top;      // at the bottom of the screen: as low as it may go (over the copyright line when that shows)
  m.style.top = at / R.height * 100 + '%'; m.style.left = (box.left + box.width / 2 - R.left) / R.width * 100 + '%'; m.style.visibility = 'visible';
}
// The clicks a slide's builds take: each object that comes on with a click (a paragraph at a time if asked), then each that goes off.
function buildSteps(slide) {
  const out = [];
  for (const o of slide.objects) { const b = o.build; if (b && b.in && b.in !== 'None' && /click/i.test(b.when || '')) { const units = b.byPara && o.kind === 'text' ? Math.max(1, (o.text || '').split('\n').length) : 1; for (let u = 0; u < units; u++) out.push({ id: o.id, phase: 'in' }); } }
  for (const o of slide.objects) if (o.build && o.build.out && o.build.out !== 'None') out.push({ id: o.id, phase: 'out' });
  return out;
}
// How many steps Next goes through on a slide: the app's own count, which knows what a presentation's file says; the sample's are counted here
const stepCount = slide => !slide ? 0 : Number.isInteger(slide.steps) ? slide.steps : buildSteps(slide).length;
const stepsWord = n => n === 1 ? '1 step' : `${n} steps`;
const stepSays = () => { const of = state.on && !state.vox ? stepCount(state.on.slide) : 0; return of ? { at: Math.min(state.build, of), of } : null; };
/* ───────── words styled inside a box (the owner, 23 November) ───────── */
// A box's words are plain text (o.text); o.spans says where some of them differ from the box: { from, to, ...look }, offsets
// being this page's own string positions (the app's unit is turned into these where its data comes in). A span's look overrides
// the box's style, which overrides the theme. Alignment, spacing, bullets and the rest stay the box's.
const WORD_LOOK = ['font', 'size', 'bold', 'italic', 'underline', 'strike', 'color'];
// The words cut where any span starts or ends (and at extra cuts), each piece with the look its spans give it.
function runsOf(text, spans, cuts = []) {
  const at = new Set([0, text.length]), len = text.length;
  for (const n of [...cuts, ...(spans || []).flatMap(sp => [sp.from, sp.to])]) if (n > 0 && n < len) at.add(n);
  const edges = [...at].sort((a, b) => a - b), out = [];
  for (let k = 0; k + 1 < edges.length; k++) {
    const from = edges[k], to = edges[k + 1], look = {};
    for (const sp of spans || []) if (sp.from <= from && sp.to >= to) for (const p of WORD_LOOK) if (sp[p] !== undefined) look[p] = sp[p];
    out.push({ from, to, look: Object.fromEntries(WORD_LOOK.filter(p => p in look).map(p => [p, look[p]])) });
  }
  return out;
}
const sameLook = (a, b) => WORD_LOOK.every(p => a[p] === b[p]);
// Spans kept tidy: no overlaps, neighbours with the same look joined, and nothing that only repeats the box (a word set back to
// the box's look follows the box again).
function tidySpans(text, spans, box) {
  const out = [];
  for (const r of runsOf(text, spans)) {
    const look = {}; for (const p of WORD_LOOK) if (r.look[p] !== undefined && !(box && box[p] === r.look[p])) look[p] = r.look[p];
    if (!Object.keys(look).length) continue;
    const last = out[out.length - 1];
    if (last && last.to === r.from && sameLook(last, look)) last.to = r.to; else out.push({ from: r.from, to: r.to, ...look });
  }
  return out;
}
// Words retyped elsewhere (the words editor): spans over the unchanged start and end keep their words; the changed middle takes a
// span's look only from one that covered all of it.
function remapSpans(was, now, spans) {
  if (!spans || !spans.length || was === now) return spans;
  let pre = 0; while (pre < was.length && pre < now.length && was[pre] === now[pre]) pre++;
  let suf = 0; while (suf < was.length - pre && suf < now.length - pre && was[was.length - 1 - suf] === now[now.length - 1 - suf]) suf++;
  const d = now.length - was.length, oldEnd = was.length - suf;
  const start = x => x >= oldEnd ? x + d : x <= pre ? x : now.length - suf, end = x => x <= pre ? x : x >= oldEnd ? x + d : pre;      // words put in where a span starts or ends stay outside it
  return tidySpans(now, spans.map(sp => ({ ...sp, from: start(sp.from), to: end(sp.to) })).filter(sp => sp.to > sp.from));
}
// New words for a box (the words editor): its spans follow the words that stayed.
function setWords(o, text) { const sp = remapSpans(o.text || '', text, o.spans); o.text = text; if (sp && sp.length) o.spans = sp; else delete o.spans; }
const decoCSS = l => [l.underline && 'underline', l.strike && 'line-through'].filter(Boolean).join(' ') || 'none';
// One piece's look, against its box: the size as a share of the box's, so fitting the box to its words shrinks every piece alike.
const runCSS = (look, s) => { const l = { ...s, ...look };
  return `font-family:${FONTS[l.font] || FONTS[DEF_FONT]};font-size:${+(l.size / s.size).toFixed(4)}em;font-weight:${l.bold ? 700 : 400};font-style:${l.italic ? 'italic' : 'normal'};text-decoration:${decoCSS(l)};color:${l.color};`; };
// The words of a box drawn piece by piece. Each piece carries its look (data-look) so that what is typed can be read back with
// its styling; a bullet or number is drawn but not typed (data-pre). hl: the words picked while the inspector is being used.
function styledWords(text, o, s, paras, hl) {
  const out = [], pre = n => s.bullets === 'none' || !text ? '' : html`<span data-pre="" contenteditable="false">${s.bullets === 'numbers' ? `${n + 1}. ` : '• '}</span>`;
  let line = 0; out.push(pre(0));
  for (const r of runsOf(text, o.spans, hl ? [hl.from, hl.to] : [])) {
    const parts = text.slice(r.from, r.to).split('\n'), on = hl && r.from >= hl.from && r.to <= hl.to;
    for (let i = 0; i < parts.length; i++) {
      if (i) { line++; if (paras && line >= paras) return out; out.push(BR, pre(line)); }
      if (parts[i]) out.push(html`<span class="${on ? 'tsel' : ''}" data-look="${JSON.stringify(r.look)}" style="${runCSS(r.look, s)}">${parts[i]}</span>`);
    }
  }
  return out;
}
function objHTML(o, ctx, ed) {
  if (o.hidden && !ed) return '';
  const f = o.frame, picked = ed && state.sels.includes(o.id), solo = picked && state.sels.length === 1;
  const cls = `ob ${o.kind}${picked ? ' picked' : ''}${o.hidden ? ' ghost' : ''}${o.locked ? ' locked' : ''}${o.fromTheme ? ' fromtheme' : ''}`;
  const flip = (o.flipH || o.flipV || o.rotation) ? `transform:rotate(${o.rotation || 0}deg) scale(${o.flipH ? -1 : 1},${o.flipV ? -1 : 1});` : '';
  const place = `left:${f.x / 19.2}%;top:${f.y / 10.8}%;width:${f.w / 19.2}%;height:${f.h / 10.8}%;opacity:${o.opacity == null ? 1 : o.opacity};${flip}`;
  const handles = solo && !o.locked ? ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'].map(h => html`<i class="hd h-${h}" data-hd="${h}"></i>`) : '';
  const at = { 'data-ob': ed && !o.fromTheme ? o.id : null };
  const badge = ed && o.build && (o.build.in !== 'None' || o.build.out !== 'None') ? html`<i class="ed-badge">BUILD</i>` : '';
  const border = o.stroke && o.stroke.w ? `border:${o.stroke.w / 19.2}cqw solid ${o.stroke.color};` : '';
  const shadow = o.shadow ? 'filter:drop-shadow(0 .4cqw .8cqw rgba(0,0,0,.6));' : '';
  let bd = {}, paras = 0;
  if (ctx.play && o.build) {      // builds are played where the show is drawn
    const b = o.build, kind = (b.in || 'None').toLowerCase().replace(/ /g, '-'), from = (b.from || 'Left').toLowerCase(), steps = ctx.play.steps;
    const mine = steps.map((x, i) => x.id === o.id ? i : -1).filter(i => i >= 0), ins = mine.filter(i => steps[i].phase === 'in'), gone = mine.find(i => steps[i].phase === 'out');
    if (gone != null && gone < ctx.play.done) return '';
    if (ins.length) { const shown = ins.filter(i => i < ctx.play.done).length; if (!shown) return ''; if (b.byPara && o.kind === 'text') paras = shown; bd = { 'data-bdstep': ins[shown - 1], 'data-bdk': `${kind},${from}` }; }
    else if (b.in && b.in !== 'None') bd = { 'data-bd': `${kind},${from},${b.delay || 0}` };
  }
  if (o.kind === 'text') {
    const s = o.style, hl = ed && state.tsel && state.tsel.id === o.id && typeof wordsPicked === 'function' ? wordsPicked() : null;
    let text = o.linked ? linkedValue(o, ctx) : o.text || '';
    const pieces = !o.linked && ((o.spans && o.spans.length) || hl || (ed && s.bullets !== 'none'));      // words styled in the box, or being styled
    if (!pieces) {
      if (paras) text = text.split('\n').slice(0, paras).join('\n');
      if (s.bullets !== 'none' && text) text = text.split('\n').map((l, n) => (s.bullets === 'numbers' ? `${n + 1}. ` : '• ') + l).join('\n');
    }
    const look = `font-family:${FONTS[s.font] || FONTS[DEF_FONT]};font-size:${s.size / 19.2}cqw;font-weight:${s.bold ? 700 : 400};font-style:${s.italic ? 'italic' : 'normal'};text-decoration:${pieces ? 'none' : decoCSS(s)};`
      + `color:${s.color};text-align:${s.align};justify-content:${{ top: 'flex-start', middle: 'center', bottom: 'flex-end' }[s.valign]};letter-spacing:${s.spacing / 19.2}cqw;line-height:${s.lineHeight};`
      + `text-transform:${{ none: 'none', upper: 'uppercase', lower: 'lowercase', title: 'capitalize' }[s.caps]};`
      + (s.shadow ? `text-shadow:${(Math.cos(s.shadowAngle * Math.PI / 180) * s.shadowOffset / 19.2).toFixed(3)}cqw ${(-Math.sin(s.shadowAngle * Math.PI / 180) * s.shadowOffset / 19.2).toFixed(3)}cqw ${s.shadowBlur / 19.2}cqw rgba(0,0,0,${s.shadowOpacity});` : '') + (['T', 'R', 'B', 'L'].some(k => s['margin' + k] ?? s.margin) ? `padding:${['T', 'R', 'B', 'L'].map(k => (s['margin' + k] ?? s.margin ?? 0) / 19.2 + 'cqw').join(' ')};` : '') + (s.stroke ? `-webkit-text-stroke:${2 * s.strokeWidth / 19.2}cqw ${s.strokeColor || '#000'};paint-order:stroke fill;` : '')      // the app strokes twice the outline's width under the fill, so the outline shows its width outside the letters
      + ((o.fill || o.gradient) ? `background:${fillCSS(o)};` : '') + border;
    const words = pieces ? styledWords(text, o, s, paras, hl) : lines(text);
    const inner = s.bg ? html`<span class="tx-bg" style="background:${s.bg}">${words}</span>` : words;
    const fit = { 'data-fit': s.scroll === 'none' && /up|down/i.test(s.scaling) ? `${s.size / 19.2},${s.scaling.toLowerCase()}` : null };
    return html`<div class="${cls}${o.linked ? ' linked' : ''}${s.scroll !== 'none' ? ' ticker sc-' + s.scroll : ''}" ${at} ${bd} ${fit} style="${place}${look}"><div class="tx-in" ${{ 'data-tx': ed && !o.linked ? o.id : null }}>${inner}</div>${badge}${handles}</div>`;
  }
  let look;
  if (o.kind === 'image' || o.kind === 'video') { const m = mediaById(o.media); look = `background:${m ? m.bg : '#222'};`; }
  else if (o.kind === 'screen') { const scr = o.source === 'main' ? null : byId(DOC.screens, o.source);      // a live picture of an audience screen, on a stage layout
    return html`<div class="${cls} ob-screen" ${at} ${bd} style="${place}${shadow}"><div class="ob-scr">${screenHTML(scr)}</div><span class="ob-tag">⧉ ${scr ? scr.name : 'Audience screens'}</span>${badge}${handles}</div>`; }
  else if (o.kind === 'web') look = 'background:repeating-linear-gradient(45deg, rgba(255,255,255,.07) 0 6%, transparent 6% 12%), rgba(30,32,36,.62);border:.15cqw dashed rgba(255,255,255,.4);';      // solid: what is behind it in the layers is covered, as on the screens
  else if (o.kind === 'mirror') { const dev = mirrorSet().on && state.mirrorDevice;      // a device shows only where a box is, while its slide is live; it never puts itself on a screen
    if (!dev && !ed) return '';
    return html`<div class="${cls} ob-ndi ob-mirror ${dev ? '' : 'empty'}" ${at} ${bd} style="${place}${shadow}"><span class="ob-tag">📱 ${dev ? state.mirrorDevice : 'AirPlay'}</span>${badge}${handles}</div>`; }
  else if (o.kind === 'ndi') { const src = ndiSource(o.source), here = !!o.source && ndiHere(o.source);      // a picture coming in over NDI, as a web page comes in
    if (!here && !ed) return '';      // on the screens (after the app holds the last picture two seconds) and in the lists, a source that isn't sending isn't there
    const state_ = !o.source ? 'empty' : here ? '' : 'gone';      // no source chosen yet: a plain dashed box, as an empty web page's; one not sending: amber
    return html`<div class="${cls} ob-ndi ${state_}" ${at} ${bd} style="${place}${shadow}"><span class="ob-tag">NDI · ${!o.source ? 'choose a source' : src ? src.name : o.source}${!o.source || here ? '' : ndiState() === 'none' ? ' · NDI isn’t installed' : ' · not sending'}</span>${badge}${handles}</div>`; }
  else look = `background:${fillCSS(o)};${CLIP[o.shape] ? `clip-path:${CLIP[o.shape]};` : `border-radius:${o.shape === 'ellipse' ? '50%' : o.shape === 'rounded' ? '3cqw' : '0'};${border}`}`;
  const mark = o.kind === 'web' ? html`<span class="ob-tag">🌐 ${o.url || ''}</span>` : o.kind === 'video' ? html`<span class="ob-tag">▶ VIDEO</span>` : '';
  return html`<div class="${cls}" ${at} ${bd} style="${place}${look}${shadow}">${mark}${badge}${handles}</div>`;
}
// The pictures the app can't draw as they are (remote.js), by their addresses: a slide that changes has another.
const pictureCant = new Set();
const slideNumber = (slide, ctx) => { const all = ctx.song && ctx.song.slides, at = all ? all.findIndex(x => x === slide || (x.id && x.id === slide.id)) : -1; return at >= 0 ? at + 1 : state.on && state.on.slide === slide ? state.on.n : null; };
// One slide as HTML: the theme's colour, the slide's own media, then its objects.
function slideHTML(slide, ctx = {}, ed = false) {
  if (slide.pending && !ed) return html`<div class="bg" style="background:#111"></div><div class="sl-words">${slide.label || 'A page'}…</div>`;      // a PDF's page still being drawn
  if (slide.img && !ed) { const words = slideWords(slide), cant = pictureCant.has(slide.img);      // the app's own picture of it (Remote Control); the words show until it is there, and where it can't be drawn: a slide without any shows its number then
    return html`<div class="bg" style="background:#000"></div><div class="sl-words ${wordsFit(words)} ${cant ? 'sl-cant' : ''}" ${{ 'data-n': words.trim() ? null : slideNumber(slide, ctx) }}>${words}</div>${cant ? '' : html`<img class="sl-img" src="${slide.img}" alt="" draggable="false">`}`; }
  const r = resolved(slide, ctx), m = slide.media && !ctx.noMedia ? mediaById(slide.media) : null;
  return html`${ctx.noBg ? '' : html`<div class="bg" style="background:${r.picture ? (mediaById(r.picture) || {}).bg || r.bg : r.bg}"></div>`}${m ? html`<div class="bg" style="background:${m.bg}"></div>` : ''}${r.objects.map(o => objHTML(o, { ...ctx, slide }, ed))}`;
}
const thumb = (slide, ctx) => html`<div class="thumb">${slide ? slideHTML(slide, ctx) : ''}</div>`;

/* ───────── Bible text and passages ───────── */
const bibleText = (bible, book, ch, v) => ((BIBLE_DATA.text[bible] || {})[book] || {})[ch] ? BIBLE_DATA.text[bible][book][ch][v] || '' : '';
const chapterVerses = (book, ch) => Object.keys((BIBLE_DATA.text.kjv[book] || {})[ch] || {}).map(Number);
function refTitle(p, bible) {
  const ru = bible && BIBLE_DATA.bibles[bible] && BIBLE_DATA.bibles[bible].lang === 'ru';
  const name = ru ? BOOK_NAMES_RU[p.book] || p.book : p.book, ch = ru && p.book === 'Psalm' ? p.chapter - 1 : p.chapter;
  return `${name} ${ch}:${p.from}${p.to && p.to !== p.from ? '-' + p.to : ''}`;
}
function passageSlides(p) {
  const b = state.bible, rows = b.rows.filter(r => r.bible !== 'none'), o = b.opts;
  if (!rows.length) return [];
  const vs = chapterVerses(p.book, p.chapter).filter(v => v >= p.from && v <= (p.to || p.from));
  const one = rows.length === 1;
  const make = (key, group, verses, refFor) => ({ id: `b-${p.book}-${p.chapter}-${key}`, group, label: '', notes: '', enabled: true, actions: [], media: null, advance: 0, bible: true, v: verses[0], template: o.tpl || null,
    objects: rows.flatMap((r, n) => {
      const name = o.name ? ` · ${BIBLE_DATA.bibles[r.bible].short}` : '';
      const text = verses.map(v => (o.numbers || verses.length > 1 ? v + ' ' : '') + bibleText(r.bible, p.book, p.chapter, v)).join(' ');
      const small = verses.length > 2 ? { size: 30 } : null;
      const t = { id: `${key}-${r.verse}`, kind: 'text', name: `Verse ${n + 1}`, role: r.verse, text, opacity: 1, ...(one ? { frame: { x: 130, y: 130, w: 1660, h: 660 }, style: { size: verses.length > 2 ? 38 : 60 } } : small ? { style: small } : {}) };
      const ref = refFor ? { id: `${key}-${r.ref}`, kind: 'text', name: `Reference ${n + 1}`, role: r.ref, text: refTitle(refFor, r.bible) + name, opacity: 1, ...(one ? { frame: { x: 130, y: 820, w: 1660, h: 100 }, style: { size: 46 } } : {}) } : null;
      return ref && r.ref !== 'none' ? [t, ref] : [t];
    }) });
  if (o.per === 'passage') return vs.length ? [make(`${p.from}-${p.to}`, refTitle(p), vs, o.refAt === 'none' ? null : p)] : [];
  return vs.map((v, n) => make(String(v), `${p.book} ${p.chapter}:${v}`, [v],
    o.refAt === 'every' ? { ...p, from: v, to: v } : o.refAt === 'passage-every' ? p : o.refAt === 'last' ? (n === vs.length - 1 ? p : null) : null));
}

/* ───────── decks: what the middle column lists, each a song, a passage or one tile ───────── */
function seqOf(song) {
  const on = song.slides.map((s, i) => s.enabled ? i : -1).filter(i => i >= 0);
  const a = song.arrangement && byId(song.arrangements, song.arrangement);
  return a ? a.groups.flatMap(g => on.filter(i => song.slides[i].group === g)) : on;
}
const songDeck = (s, key, item) => ({ key, kind: 'song', title: s.title, song: s, slides: s.slides, seq: seqOf(s), ctx: { song: s, kind: 'songs', version: item && item.version }, item });      // an item's tiles are drawn in the version it shows with
function itemDeck(it) {
  if (it.kind === 'song' || (it.kind === 'placeholder' && it.song)) { const s = songById(it.song); return s ? { ...songDeck(s, it.id, it), slot: it.kind === 'placeholder' ? it.name : null } : { key: it.id, kind: 'missing', title: it.title || 'A song that can’t be found', item: it }; }
  if (it.kind === 'passage') { const sl = passageSlides(it.passage); return { key: it.id, kind: 'passage', title: refTitle(it.passage), slides: sl, seq: sl.map((_, i) => i), ctx: { kind: 'bible', theme: state.bible.opts.theme, version: it.version }, item: it }; }
  if (it.kind === 'header') return { key: it.id, kind: 'header', title: it.name, item: it };
  if (it.kind === 'app') { const sl = wordsSlide(it.name, it.name); sl.id = 'app-' + it.id; return { key: it.id, kind: 'passage', app: true, title: it.name, slides: [sl], seq: [0], ctx: { raw: true, bg: '#000000' }, item: it }; }      // something only the real app can open, such as a saved Bible passage
  if (it.kind === 'media') { const m = mediaById(it.media); return { key: it.id, kind: 'media', title: m ? mediaLabel(m) : 'A picture or video that has gone', media: m, item: it }; }
  if (it.kind === 'mediaPlaylist') { const mp = byId(DOC.mediaPlaylists, it.mp); return { key: it.id, kind: 'mediaPlaylist', title: mp ? mp.name : 'A media playlist that has gone', mp, item: it }; }
  return { key: it.id, kind: 'placeholder', title: it.name, item: it };
}
function voxDeck() {
  const slides = DOC.voxlive.screens.map(v => ({ id: 'vox-' + v.id, group: v.name, label: `${v.lang} · ${v.mode}`, notes: '', enabled: true, actions: [], media: null, vox: v.id,
    objects: [{ id: 'voxt-' + v.id, kind: 'text', name: 'Test pattern', text: `VoxLive\n${v.name}`, frame: { x: 160, y: 300, w: 1600, h: 480 }, style: { size: 90, color: '#7ad7ff', shadow: false }, opacity: 1 }] }));
  return { key: 'vox', kind: 'vox', title: 'VoxLive', slides, seq: slides.map((_, i) => i), ctx: { raw: true, bg: '#04121c' } };
}
function bibleDeck() {
  const r = state.bible.ref, per = state.bible.opts.per === 'verse', vs = chapterVerses(r.book, r.chapter);
  const sl = passageSlides(per ? { ...r, from: vs[0], to: vs[vs.length - 1] } : r);
  return { key: 'bible', kind: 'passage', title: `${r.book} ${r.chapter}`, slides: sl, seq: sl.map((_, i) => i), ctx: { kind: 'bible', theme: state.bible.opts.theme } };
}
let deckCache = null;
function decks() {
  if (deckCache) return deckCache;
  if (state.src.type === 'lib') { const s = songById(state.openSong); return deckCache = s ? [songDeck(s, 'lib-' + s.id)] : []; }
  if (state.src.type === 'vox') return deckCache = [voxDeck()];
  if (state.src.type === 'cat') { const s = catSongs().find(x => x.id === state.openCat) || catSongs()[0]; if (s) state.openCat = s.id; return deckCache = s ? [songDeck(s, 'cat-' + s.id)] : []; }      // a catalog song, to look at
  return deckCache = playlist().items.map(itemDeck);
}
const deckByKey = key => key === 'bible' ? bibleDeck() : key === 'bible-held' ? state.heldBible : key === 'vox' ? voxDeck() : decks().find(d => d.key === key) || (state.heldDeck && state.heldDeck.key === key ? state.heldDeck : undefined);      // heldDeck: the song on screen after its item left the playlist
const liveSlideIndex = () => { const d = state.live && deckByKey(state.live.deck); return d && d.seq ? (state.live.q >= 0 ? d.seq[state.live.q] : state.live.s) : -1; };
const isLive = (key, s) => !!state.live && !!state.on && state.live.deck === key && liveSlideIndex() === s;

/* ───────── the show ───────── */
Object.defineProperty(state, 'layers_slide', { get: () => !!state.on });
const layerOn = k => ({ slide: !!state.on, media: !!state.mediaOn, props: state.propsOn.length > 0, messages: !!state.message, audio: state.audio.playing, announcements: !!state.ann })[k];
/* The backdrop (approved 13 December; the owner: "a photo that alwyas stays up even when media or clearall is hit, so that
   image is basicly the same as the "black" on the screen, its unphased by anything"). One picture under every layer, where
   black is. It is not a layer: nothing clears it, no lamp lights for it, and "anything on screen" stays false with only it
   up. It shows on an audience screen that shows media and is not see-through or a key (a keyed screen sends words over a
   camera; a picture under them would cover it). ?backdrop=old draws the page without it. */
const backdrop = () => state.bdOld ? null : DOC.backdrop || null;
const bdShows = scr => !scr || (scr.kind === 'Audience' && !scr.keyOf && scr.bgMode !== 'clear' && (!scr.layers || scr.layers.includes('media')));
const bdIs = m => !!backdrop() && !!m && backdrop().id === m.id;
const bdStyle = b => b.poster ? `background:#000 url('${b.poster}') center/${b.fit === 'fit' ? 'contain' : 'cover'} no-repeat` : `background:${b.bg}`;
const anythingOn = () => ['slide', 'media', 'props', 'messages', 'audio', 'announcements'].some(layerOn);
const videoOn = () => { const m = state.mediaOn && mediaById(state.mediaOn); return m && m.video ? m : null; };
// The announcements layer plays a song's slides in turn, or a picture or video from the media strip (as built, 24 November).
// Clicking what plays there (or last played there) again plays it there again, never as media.
const annMedia = () => state.ann && state.ann.media ? mediaById(state.ann.media) : null;
const annName = () => { if (state.ann && state.ann.remote) return state.ann.name || 'Announcements'; const a = state.ann, s = a && a.song && songById(a.song), m = annMedia(); return s ? s.title : m ? mediaLabel(m) : ''; };
function playAnnSong(id) { const s = songById(id); if (!s || !s.slides.length) return; state.ann = { song: id, q: 0, left: s.slides[0].advance || 8 }; state.annOffSlides = false; render(); }
function playAnnMedia(id) { const m = mediaById(id); if (!m) return; state.ann = { media: id }; state.annLast = id; state.annOffSlides = false;
  state.annVideo = { pos: 0, playing: !!m.video, loop: !!m.loop, mute: false }; render(); }
// The one video row under the preview acts on the media video, or else on a video announcement
const rowVideo = () => { const m = videoOn(); if (m) return { m, v: state.video, key: 'video' }; const a = annMedia(); return a && a.video && state.annVideo ? { m: a, v: state.annVideo, key: 'annVideo' } : null; };
const lenText = t => t >= 3600 ? `${Math.floor(t / 3600)}:${two(Math.floor(t / 60) % 60)}:${two(Math.floor(t % 60))}` : mmss(t);      // a video's length on its tile
const transitionFor = (slide, song) => (slide && slide.transition) || (song && song.transition) || DOC.settings.transition;

function putUp() {
  const d = deckByKey(state.live.deck); if (!d || !d.slides) return;
  const s = liveSlideIndex(), slide = d.slides[s]; if (!slide) return;
  state.on = { slide: clone(slide), songId: d.song ? d.song.id : null, kind: d.ctx.kind, raw: d.ctx.raw, bg: d.ctx.bg, theme: d.ctx.theme, title: d.title, group: slide.group, n: state.live.q >= 0 ? state.live.q + 1 : s + 1, total: d.seq.length,
    tr: transitionFor(slide, d.song), stamp: Date.now() };
  state.lastOff = null;      // something new is up: Show Again has nothing to bring back
}
const screenIsStale = () => { if (!state.live || !state.on) return false; const d = deckByKey(state.live.deck), sl = d && d.slides && d.slides[liveSlideIndex()]; return !!sl && JSON.stringify(sl) !== JSON.stringify(state.on.slide); };

function go(key, q, s) {
  if (state.heldDeck && key !== state.heldDeck.key) state.heldDeck = null;
  // Theme versions: one switched on before anything is up waits for the next item; otherwise the next item ends it unless it
  // is kept; an item set to show with a version brings it, until the item after it.
  if (state.version) { if (state.version.from == null) state.version.from = key; else if (!state.version.keep && key !== state.version.from) state.version = null; }
  { const it = (deckByKey(key) || {}).item; if (it && it.version && byId(DOC.versions, it.version) && !(state.version && state.version.from === key)) state.version = { id: it.version, from: key, keep: !!it.versionKeep, item: true }; }
  if (state.ann) state.annOffSlides = true;      // the owner, 22 November: a slide going up takes the announcements off every screen that shows slides, until they are started again
  const d = deckByKey(key); if (!d || !d.slides || !d.slides.length) return;
  if (key !== 'bible-held') state.heldBible = null;      // the cue stays while what is on screen runs on; Enter takes it
  if (q == null) q = d.seq.indexOf(s);             // a slide switched off, or left out of the arrangement, can still be clicked
  state.live = { deck: key, q, s: q >= 0 ? d.seq[q] : s };
  if (state.cue && state.cue.deck === key && state.cue.q === q) state.cue = null;      // running into the cued slide uses it up
  state.vox = null; state.build = 0; putUp();
  const slide = d.slides[state.live.s];
  if (slide.vox) state.vox = slide.vox;
  if (slide.media) showMedia(slide.media, true);
  state.advanceLeft = slide.advance || 0;
  (slide.actions || []).forEach(runStep);
  if (key === 'bible') noteHistory();
  else if (key !== 'vox') state.openItem = key;
  render();
  followLive();
}
// Keep the slide that is on screen in view: clear of the title bar stuck at the top and of the fade above the shelf at the bottom.
// The readout under the preview takes the slides to the one on screen, opening its item (it was "Go to the Slide on Screen" in the Mac menu)
A.goLiveSlide = () => { const l = state.live; if (!l) return; if (state.mode !== 'show') state.mode = 'show'; if (decks().some(d => d.key === l.deck)) state.openItem = l.deck; render(); requestAnimationFrame(() => followLive('.live')); };
function followLive(sel = '.live') {
  const el = document.querySelector(`#slides ${sel}[data-a^="go"]`) || document.querySelector(`${sel}[data-a^="go"]`), how = 'auto';      // at once: an animated scroll can be cut short by the next key press and leave the slide out of view
  if (el && el.closest('#slides')) {
    const box = $('slides'), r = el.getBoundingClientRect(), b = box.getBoundingClientRect(), top = 60, phone = document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches, bottom = phone ? Math.min(r.height + 56, (b.height - r.height) / 2) : 44;      // on a phone the slide after it shows too
    if (r.top < b.top + top) box.scrollTo({ top: box.scrollTop + r.top - b.top - top, behavior: how });
    else if (r.bottom > b.bottom - bottom) box.scrollTo({ top: box.scrollTop + r.bottom - b.bottom + bottom, behavior: how });
  } else if (el) el.scrollIntoView({ block: 'nearest', behavior: how });
  const row = document.querySelector('#left .item.live'); if (row) row.scrollIntoView({ block: 'nearest', behavior: how });      // and its row in the list on the left
}
// The item that is open on the left is where the keys are aimed. When it is not the one on screen (Up, Down or a click moved it),
// Next or Previous starts it from its first slide instead of carrying on in the song that is showing.
function aimed(dir = 1) {
  if (state.mode !== 'show' || !state.live) return null;
  const all = decks(), open = all.find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem));
  if (!open || open.key === state.live.deck) return null;
  // What was last shown came from outside the playlist (a verse from the Bible page, say). While it is still on screen, Next
  // keeps stepping through it; once it is cleared, Next starts the open item (the app, c1b3afe; the owner: "if you open a
  // song in playlist, next should be the song not bible verse since they clicked on song")
  // …and at the reading's last slide, Next goes on to the open item (the app, 34e61d7): Next moves what the audience sees;
  // opening an item only lines it up. Previous at its first slide still stays.
  if (!all.some(x => x.key === state.live.deck) && state.on) { const d = deckByKey(state.live.deck);
    if (!(dir > 0 && d && d.seq && state.live.q >= d.seq.length - 1 && state.build >= stepCount(state.on.slide))) return null; }
  return (open.slides && open.seq.length) || (open.kind === 'media' && open.media) || (open.kind === 'mediaPlaylist' && open.mp) ? open : null;
}
// The cue: a slide or verse picked by the keyboard (a search, or Up and Down), ready to go on screen. It is never orange:
// nothing is on screen until Enter, Space or Right puts it there. Before then the arrows move it; afterwards they move what is live.
function setCue(key, q, s) {
  const d = deckByKey(key); if (!d || !d.slides || !d.seq.length) { state.cue = null; return; }
  if (q == null || q < 0) q = d.seq.indexOf(s); if (q < 0) q = 0; chosen(); state.cue = { deck: key, q, s: d.seq[q], read: d.slides[d.seq[q]] };
}
const cueIsLive = () => !!state.cue && !!state.live && !!state.on && state.live.deck === state.cue.deck && state.live.q === state.cue.q;
// a cue belongs to the view it was made in: a verse in Bible, a slide in Service
const cueHere = () => !!state.cue && !cueIsLive() && (state.mode === 'bible' ? state.cue.deck === 'bible' : state.mode === 'show' && state.cue.deck !== 'bible');
const isCued = (key, q, s) => !!state.cue && !cueIsLive() && state.cue.deck === key && (q >= 0 ? state.cue.q === q : state.cue.s === s);
function moveCue(dir, byStep) {
  const c = state.cue, d = c && deckByKey(c.deck); if (!d) return;
  const q = c.q + dir; if (q < 0 || q >= d.seq.length) return;      // at either end nothing moves and nothing is said (the owner: those notices are not needed)
  chosen(byStep); state.cue = { deck: c.deck, q, s: d.seq[q], read: d.slides[d.seq[q]] }; render(); followLive('.cued');
}
// The id the app finds a song's slide by, wherever it stands by now; '' for one it can't: a passage's slides are made anew, ids and all, each
// time it is read, and a song's file changed by hand can have one id twice.
const SLIDE_ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
const slideId = (d, x) => x && d.song && !d.song.passage && SLIDE_ID.test(x.id) && d.slides.filter(y => y.id === x.id).length < 2 ? x.id : '';
// Where the slide read as `r` at place `s` stands now: by its id, the nearest with it; one with no lasting id is the nearest that
// reads the same, and a passage's, split another way since, else the first of its verse. -1: gone
const slideNow = (d, r, s) => { const near = is => d.slides.reduce((a, x, i) => is(x) && (a < 0 || Math.abs(i - s) < Math.abs(a - s)) ? i : a, -1), at = near(x => x.id === r.id);
  if (at >= 0 || slideId(d, r)) return at;
  const same = near(x => x.group === r.group && slideWords(x) === slideWords(r)); return same < 0 && d.song && d.song.passage && r.group ? d.slides.findIndex(x => x.group === r.group) : same; };
// The slides cued and picked stay the same slides when their song changes at the computer. Of one that has gone the mark goes, and for a
// second Enter puts nothing up: meant for that slide, it would show the open item's first.
let enterFrom = 0, tabbed = false, tileOn = null;      // tabbed, tileOn: the slide the keyboard was moved to (keepTile, in show.js)
const STEP_KEYS = '[data-a^="step:"], [data-a^="clear:"]';
const chosen = byStep => { enterFrom = 0; tabbed = false; tileOn = null; const key = document.activeElement; if (key && key.matches(byStep ? '[data-a^="clear:"]' : STEP_KEYS)) key.blur(); };      // something is chosen for Enter in another way; byStep: by Previous itself, which keeps the keyboard if it has it, or the next Enter would put the slide up
function followMarks() {
  if (!onApp()) return;
  const c = state.cue, p = state.picked, was = p.set.length, unread = d => d && (!d.song || !d.song.loaded);
  const cd = c && deckByKey(c.deck), pd = was ? deckByKey(p.deck) : null; let gone = false;
  if (c && !unread(cd)) { const s = cd ? slideNow(cd, c.read, c.s) : -1; if (s < 0) { state.cue = null; gone = true; } else state.cue = { deck: c.deck, q: cd.seq.indexOf(s), s, read: cd.slides[s] }; }
  if (was && !unread(pd)) {
    const at = pd ? p.set.map((s, n) => slideNow(pd, p.read[n], s)) : [], set = at.filter(s => s >= 0), anchor = at[p.set.indexOf(p.anchor)];
    state.picked = set.length ? { deck: p.deck, set, anchor: anchor >= 0 ? anchor : set[0], read: set.map(s => pd.slides[s]) } : { deck: null, set: [] }; if (set.length < was) gone = true;
  }
  if (gone) enterFrom = Date.now() + 1000;
}
const enterWaits = () => { followMarks(); return Date.now() < enterFrom || (!!tileOn && beingRead(tileOn.deck) && !deckByKey(tileOn.deck).slides.length); };
const beingRead = key => { const d = deckByKey(key); return onApp() && !!d && !!d.song && !d.song.loaded; };      // a mark there waits as well
// Until the app has said it is up, and for a second after it says no, Enter waits too, and Next while nothing is on screen
function goMarked(key, q, s, read) {
  const sent = go(key, q, s, read); if (!sent || !sent.then) return;
  const mine = enterFrom = Date.now() + 6000; return sent.then(r => { if (enterFrom === mine) enterFrom = r.ok ? 0 : Date.now() + 1000; return r; });
}
function goCue() { const c = state.cue; if (beingRead(c.deck)) return; state.cue = null; goMarked(c.deck, c.q, c.s); }
// Enter with a slide picked shows that one. With several it shows none, and never the open item's first. False: none is picked here.
function goPicked() { const p = state.picked; if (state.mode !== 'show' || !p.set.length || !decks().some(d => d.key === p.deck && d.slides)) return false; if (p.set.length === 1 && !beingRead(p.deck)) goMarked(p.deck, null, p.set[0]); return true; }
// Something opened by the keyboard is cued at its first slide, unless it is the one on screen, which simply carries on.
function cueFirst(key) { const d = deckByKey(key); if (!d || !d.slides || !d.seq.length || (state.live && state.on && state.live.deck === key)) { state.cue = null; return; } setCue(key, 0); }
function step(dir) {
  // With nothing on screen, Space puts the cue on (the arrows only move it: see the key handler). With something on screen,
  // Space and the arrows keep running that, so a song can be finished; Enter takes the cue.
  if (cueHere()) { if (!state.on) return dir > 0 ? goCue() : moveCue(-1, true); }
  const aim = cueHere() ? null : aimed(dir);
  if (aim) return aim.slides ? go(aim.key, 0) : aim.kind === 'media' ? showMedia(aim.media.id) : playMediaPlaylist(aim.mp.id);
  let d = state.live && deckByKey(state.live.deck);
  if (!d || !d.slides) {
    if (state.mode === 'bible') { const bd = bibleDeck(), at = state.bible.opts.per === 'verse' ? Math.max(0, bd.slides.findIndex(sl => sl.v === state.bible.ref.from)) : 0; return go('bible', at); }
    const start = decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem) && x.slides) || decks().find(x => x.slides && x.slides.length);
    return start && go(start.key, 0);
  }
  if (state.on && !state.vox) {      // Next sets a slide's click builds going in order before it moves on; Previous takes them back
    const total = stepCount(state.on.slide);
    if (dir > 0 && state.build < total) { state.build++; return renderMonitor(); }
    if (dir < 0 && state.build > 0) { state.build--; return renderMonitor(); }
  }
  const q = (state.live.q >= 0 ? state.live.q : d.seq.findIndex(i => i > state.live.s) - (dir > 0 ? 1 : 0)) + dir;
  if (q >= 0 && q < d.seq.length) return go(d.key, q);
  if (d.song && d.song.loop && dir > 0) return go(d.key, 0);
  // At an end, Next and Previous stay put and say nothing (the owner: those notices are not needed): the last verse of a passage,
  // a song from elsewhere, a library's song, Continuous off, or either end of the playlist.
  if (d.key.startsWith('bible') || (d === state.heldDeck && !decks().some(x => x.key === d.key)) || d.key === 'vox' || state.src.type !== 'pl' || !DOC.settings.continuous) return;
  const all = decks(), at = all.findIndex(x => x.key === d.key);
  for (let n = at + dir; n >= 0 && n < all.length; n += dir) if (all[n].slides && all[n].seq.length && (all[n].kind === 'song' || all[n].kind === 'passage')) return go(all[n].key, dir > 0 ? 0 : all[n].seq.length - 1);   // on through songs and passages; over media, placeholders and headers
}
// What Next would put on, for the line under the preview's counter (the app, 34e61d7; the owner may take the line out later).
// Empty when Next would show nothing new: a click build still to come, a slide picked and waiting for Enter, a reading's
// last verse with nothing lined up.
function nextWhat() {
  if (typeof REMOTE === 'object' && REMOTE.on) return '';      // the app decides what Next does; the page doesn't guess
  if (state.mode !== 'show' && state.mode !== 'bible') return '';
  if (cueHere() && !state.on) return '';
  if (state.on && !state.vox && state.build < stepCount(state.on.slide)) return '';
  const start = x => x.slides ? `${x.title}, slide 1` : x.kind === 'media' && x.media ? x.media.name : x.mp ? x.mp.name : '';
  /* A picture or video on screen by itself (the owner, 10 December): no "Next:", since nothing is waiting behind it. Only a
     media playlist, which moves on by its own timer, names what its timer brings. */
  if (!state.on && state.mediaOn && !(!state.mediaPl && (mediaById(state.mediaOn) || {}).end === 'next')) { const mp = state.mediaPl && byId(DOC.mediaPlaylists, state.mediaPl.id), nm = mp && mp.items.length > 1 && mediaById(mp.items[(state.mediaPl.n + 1) % mp.items.length]); return nm ? mediaLabel(nm) : ''; }
  const aim = cueHere() ? null : aimed(1); if (aim) return start(aim);
  const d = state.live && deckByKey(state.live.deck);
  if (!d || !d.slides) { if (state.mode === 'bible') return ''; const s = decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem) && x.slides) || decks().find(x => x.slides && x.slides.length); return s ? start(s) : ''; }
  const q = (state.live.q >= 0 ? state.live.q : d.seq.findIndex(i => i > state.live.s) - 1) + 1, name = k => (d.slides[d.seq[k]] || {}).group || `Slide ${k + 1}`;
  if (q >= 0 && q < d.seq.length) return name(q);
  if (d.song && d.song.loop) return name(0);
  if (d.key.startsWith('bible') || d.key === 'vox' || state.src.type !== 'pl' || !decks().some(x => x.key === d.key)) return '';
  if (!DOC.settings.continuous) return 'Nothing — Continuous is off';
  const all = decks(), at = all.findIndex(x => x.key === d.key);
  for (let n = at + 1; n < all.length; n++) if (all[n].slides && all[n].seq.length && (all[n].kind === 'song' || all[n].kind === 'passage')) return start(all[n]);
  return 'Nothing — end of the playlist';
}
// What Next would put on, as a thing and not a line of words: for the phone's Next pad, which shows the slide's words. It follows
// step() line for line, so the pad never names what Next will not show. null when it is not known here (on the remote page the
// app decides what Next does, and until its status says what that is the pad says only "Next").
function nextPeek() {
  if (typeof REMOTE === 'object' && REMOTE.on) return null;
  if (state.mode !== 'show' && state.mode !== 'bible') return null;
  const at = (d, q) => { const sl = d.slides[d.seq[q]]; return sl ? { title: d.title || '', group: sl.group || sl.label || `Slide ${q + 1}`, words: slideWords(sl) } : null; };
  const start = x => x.slides ? at(x, 0) : x.kind === 'media' && x.media ? { title: '', group: bareName(x.media.name), words: '' } : x.mp ? { title: '', group: x.mp.name, words: '' } : null;
  if (cueHere() && !state.on) { const d = deckByKey(state.cue.deck); return d ? at(d, state.cue.q) : null; }
  const aim = cueHere() ? null : aimed(1); if (aim) return start(aim);
  const d = state.live && deckByKey(state.live.deck);
  if (!d || !d.slides) { if (state.mode === 'bible') return null; const st = decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem) && x.slides) || decks().find(x => x.slides && x.slides.length); return st ? at(st, 0) : { end: true }; }
  if (state.on && !state.vox && state.build < stepCount(state.on.slide)) return { build: true, title: d.title || '', group: state.on.group || '', words: '' };
  const q = (state.live.q >= 0 ? state.live.q : d.seq.findIndex(i => i > state.live.s) - 1) + 1;
  if (q >= 0 && q < d.seq.length) return at(d, q);
  if (d.song && d.song.loop) return at(d, 0);
  if (d.key.startsWith('bible') || (d === state.heldDeck && !decks().some(x => x.key === d.key)) || d.key === 'vox' || state.src.type !== 'pl' || !DOC.settings.continuous) return { end: true, item: true };
  const all = decks(), n0 = all.findIndex(x => x.key === d.key);
  for (let n = n0 + 1; n < all.length; n++) if (all[n].slides && all[n].seq.length && (all[n].kind === 'song' || all[n].kind === 'passage')) return start(all[n]);
  return { end: true };
}
function clear(layer) {
  for (const k of layer === 'all' ? ['slide', 'media', 'props', 'messages', 'audio', 'announcements'] : [layer]) {
    if (k === 'slide') { if (state.on) state.lastOff = { ...state.on, hidden: false }; state.on = null; state.vox = null; state.advanceLeft = 0; }      // Show Again can bring it back
    if (k === 'media') { mediaActsLeave(state.mediaOn, null); state.mediaOn = null; state.mediaPl = null; }
    if (k === 'props') state.propsOn = [];
    if (k === 'messages') state.message = null;
    if (layer === 'all') state.stageMsg = '';      // Clear All clears all: the message on the stage too (the owner, 9 December: "clear all should litterly clear all")
    if (k === 'audio') { state.audio.playing = false; if (typeof syncAudio === 'function') syncAudio(); }
    if (k === 'announcements') { state.ann = null; state.annOffSlides = false; }
  }
  render();
}
function showMedia(id, quiet) {
  const m = mediaById(id); if (!m) return;
  mediaActsLeave(state.mediaOn, m); if (state.mediaOn !== id) (m.starts || []).forEach(runStep);
  state.mediaOn = id; if (!quiet) state.mediaPl = null; if (m.input) state.inputAt = Date.now();
  Object.assign(state.video, { pos: 0, playing: true, loop: !!m.loop });
  if (!quiet) render();
}
// A media item's When it ends steps run when it leaves the screens that show the slides, however it leaves; skipped only when
// it is replaced directly by an item with When it ends steps of its own, so two tagged videos back to back don't flash the
// lights, and cleared or replaced by anything else they run, so the lights never stay down (spec 9ed371d, as amended)
function mediaActsLeave(was, next) { const w = was && mediaById(was); if (!w || (next && next.id === w.id) || (next && (next.ends || []).length)) return; (w.ends || []).forEach(runStep); }
// A tap in the strip while it shows a media playlist whose clicks play on the Announcements layer (its tick at the computer):
// that playlist plays there from the one tapped, as a click at the computer does. False: it goes behind the words.
function announceFrom(list, id) { playAnnMedia(id); }
const tapAnnounces = id => { const mp = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView), m = mediaById(id);
  if (!mp || !mp.announce || !m || m.input || !mp.items.includes(id)) return false; announceFrom(mp.id, id); return true; };
function playMediaPlaylist(id) { const mp = byId(DOC.mediaPlaylists, id); if (!mp || !mp.items.length) return refuse('That playlist is empty'); state.mediaPl = { id, n: 0, left: 8 }; showMedia(mp.items[0], true); render(); }

// What a macro step or a slide's action does.
function runStep(st) {
  if (st.do === 'clear') { const keep = deckCache; clear(st.what); deckCache = keep; }
  if (st.do === 'audience') state.audience = st.on;
  if (st.do === 'timer') { const t = DOC.timers.find(x => x.name === st.name); if (t) { if (st.what === 'reset') { t.left = t.start || 0; t.run = false; } else t.run = st.what === 'start'; } }
  if (st.do === 'message') { if (st.what === 'hide') state.message = null; else { const m = DOC.messages.find(x => x.name === st.name); if (m) showMessage(m.id, true); } }
  if (st.do === 'prop') { const p = DOC.props.find(x => x.name === st.name); if (p) { state.propsOn = state.propsOn.filter(x => x !== p.id); if (st.what === 'show') state.propsOn.push(p.id); } }
  if (st.do === 'media') showMedia(st.id, true);
  if (st.do === 'ann') { const s = songById(st.id); if (s && s.slides.length) { state.ann = { song: s.id, q: 0, left: s.slides[0].advance || 8 }; state.annOffSlides = false; } }
  if (st.do === 'version') versionUse(st.id && byId(DOC.versions, st.id) ? st.id : null, st.keep, true);
  if (st.do === 'song') { const d = decks().find(x => x.song && x.song.id === st.id); if (d) { state.openItem = d.key; } }
  if (st.do === 'ha' && haSt().on && !st.held) toast(stepText(st));      // the call goes off the window's thread; the show never waits for it
  if (st.do === 'run') { const m = byId(DOC.macros, st.id); if (m && (runStep.depth || 0) < 4) { runStep.depth = (runStep.depth || 0) + 1; m.steps.forEach(runStep); runStep.depth--; } }
}
// A step whose song, picture, message, prop, timer or version has gone reads in amber and says so
const stepGone = st => ({ song: () => !songById(st.id), ann: () => !songById(st.id), media: () => !mediaById(st.id), message: () => st.what !== 'hide' && !DOC.messages.some(x => x.name === st.name),
  prop: () => !DOC.props.some(x => x.name === st.name), timer: () => !DOC.timers.some(x => x.name === st.name), version: () => !!st.id && !byId(DOC.versions || [], st.id),
  ha: () => !haSt().on || !!st.held, run: () => !byId(DOC.macros, st.id), unknown: () => true })[st.do]?.() || false;
// Why a step reads dimmed, as a visible line under it (automation, 26 November): Home Assistant not connected, a step a newer
// version wrote (kept exactly as it is, doing nothing here), or what it names has gone
const stepWhy = st => !stepGone(st) ? '' : st.do === 'ha' && st.held ? 'Came in a song pack: choose it again to use it' : st.do === 'ha' ? 'Home Assistant isn’t connected' : st.do === 'unknown' ? 'Kept as it is; it does nothing in this version' : st.do === 'run' ? 'That macro has gone' : 'What this step names has gone';
const stepText = st => ({ clear: `Clear ${st.what === 'all' ? 'everything' : 'the ' + st.what}`, audience: `Audience screens ${st.on ? 'on' : 'off'}`, timer: `${{ start: 'Start', stop: 'Stop', reset: 'Reset' }[st.what]} timer “${st.name}”`,
  message: st.what === 'hide' ? 'Hide the message' : `Show message “${st.name}”`, prop: `${st.what === 'show' ? 'Show' : 'Hide'} prop “${st.name}”`, media: `Show ${(mediaById(st.id) || { name: 'a picture' }).name}`, song: songById(st.id) ? `Go to “${songById(st.id).title}”` : 'Go to: (a song no longer in the library)', ann: songById(st.id) ? `Play “${songById(st.id).title}” on the announcements layer` : 'Play on the announcements layer: (a song no longer in the library)', version: st.id ? `Use the ${versionName(st.id) || 'gone'} version${st.keep ? ' until switched back' : ''}` : 'Back to the usual look',
  ha: st.kind === 'scene' ? `Home Assistant: scene “${st.name}”` : st.kind === 'script' ? `Home Assistant: run “${st.name}”` : st.on ? `Home Assistant: “${st.name}” on at ${st.level}%${st.fade ? `, fading ${st.fade} s` : ''}` : `Home Assistant: “${st.name}” off`,
  run: `Run macro “${(byId(DOC.macros, st.id) || { name: 'a macro that has gone' }).name}”`, unknown: 'A step from a newer version of SoftPresenter' })[st.do];
function showMessage(id, quiet) { const m = byId(DOC.messages, id); state.message = id; state.messageLeft = m.leaves || 0; if (!quiet) render(); }
// A message's words with {Clock} and {Timer: Name} filled in, in any case and with or without spaces, by the app's own rule (each_token
// in crates/sp-app/src/messages.rs; the overlays' is `filled` in remote/overlay/overlay.js). A timer's exact name wins over one that differs in
// capitals or spaces, and a name may have a brace in it. Nothing stands for a timer that isn't there. Anything else in braces stays as typed.
const LONGEST_NAME = 1000;      // in characters: no real name comes near it, and without a bound words made to be slow would be (the app's LONGEST_NAME)
const plainLetter = c => c === 'ς' ? 'σ' : c.toLowerCase(), plainName = s => [...s.trim().replace(/\s+/g, ' ')].map(plainLetter).join('');
// Where the brace stands that ends a token, when the words from `from` are the timer called `plain`; -1 if they aren't. It stops at the first letter that differs.
function nameEnd(text, from, plain) {
  let at = from, n = 0, begun = false, space = false;
  for (let left = LONGEST_NAME; left && at < text.length; left--) {
    const c = String.fromCodePoint(text.codePointAt(at));
    if (/\s/.test(c)) { space = begun; at += c.length; continue; }
    if (c === '}' && n === plain.length) return at;
    if (space && plain[n++] !== ' ') return -1;
    begun = true; space = false; const letter = plainLetter(c); if (!plain.startsWith(letter, n)) return -1;
    n += letter.length; at += c.length;
  }
  return -1;
}
function fillMessage(text, clock, value, gone = () => '') {
  if (!text.includes('{')) return text;
  const names = DOC.timers.map(t => plainName(t.name)), clockAt = /\{\s*clock\s*\}/iy, timerAt = /\{\s*timer\s*:/iy, brace = /[{}]/g;
  let out = '', at = 0;
  for (;;) {
    const open = text.indexOf('{', at); if (open < 0) return out + text.slice(at);
    out += text.slice(at, open); clockAt.lastIndex = timerAt.lastIndex = open;
    if (clockAt.test(text)) { out += clock(); at = clockAt.lastIndex; continue; }
    if (timerAt.test(text)) {
      const from = timerAt.lastIndex; let end = -1, exact = false, found = null;      // the longest name that fits, then the exact one, then the first
      names.forEach((plain, i) => { const to = nameEnd(text, from, plain); if (to < 0 || to < end) return;
        const same = DOC.timers[i].name.trim() === text.slice(from, to).trim(); if (to > end || (same && !exact)) { end = to; exact = same; found = DOC.timers[i]; } });
      if (found) { out += value(found); at = end + 1; continue; }
      brace.lastIndex = from; const next = brace.exec(text);
      if (next && next[0] === '}') { out += gone(); at = next.index + 1; continue; }      // one never closed is typed words still
    }
    out += '{'; at = open + 1;
  }
}
const messageText = m => fillMessage(m.text, () => new Date().toLocaleTimeString('en-GB').slice(0, 5), t => fmt(t.left).replace(/^00:/, ''));
const messageNoTimer = m => { let none = false; if (m) fillMessage(m.text, () => '', () => '', () => { none = true; return ''; }); return none; };      // its words name a timer that isn't there

// What a screen shows: its layers, in order, in its own theme.
function screenHTML(scr, inner) {
  if (scr && scr.keyOf && scr.kind === 'Audience' && !inner) { const f = byId(DOC.screens, scr.keyOf);      // a key: the fill's shape, white on black
    if (!f || f.kind !== 'Audience' || f.keyOf) return html`<div class="bg" style="background:#000"></div>`;
    if (f.bgMode !== 'clear') return html`<div class="bg" style="background:#fff"></div>`;
    return html`<div class="bg" style="background:#000"></div><div class="lv-keyed">${screenHTML(f, true)}</div>`; }
  const has = k => !scr || !scr.layers || scr.layers.includes(k), clear = scr && scr.bgMode === 'clear';      // see-through: no background, no media
  const theme = scr && scr.theme, on = state.on, m = !clear && state.mediaOn && mediaById(state.mediaOn);
  const h = [clear ? (inner ? '' : html`<div class="bg lv-clear"></div>`) : html`<div class="bg" style="background:${(scr && scr.colour) || '#000'}"></div>`];
  if (state.test !== 'off') return html`${h}<div class="bg lv-test ${state.test}"></div>`;
  if (backdrop() && !clear && bdShows(scr)) h.push(html`<div class="bg lv-bd" style="${bdStyle(backdrop())}"></div>`);
  if (m && has('media') && !(m.url && m.video && !scr)) h.push(html`<div class="bg" style="background:${m.bg}"></div>`);
  if (on && has('slide')) {
    const song = on.songId ? songById(on.songId) : null, ctx = { song, kind: on.kind, raw: on.raw, bg: on.bg, theme: theme || on.theme, noBg: true, noMedia: true, version: state.version && state.version.id };
    ctx.play = { steps: buildSteps(on.slide), done: state.build };
    // Hide the Words leaves the slide up without its words (its background and pictures stay); the end of a song's mark goes
    // under the words of a song's last slide as sung, when Settings › Slides asks for it (placed by placeEndMark once fitted)
    // (the app's own picture of the slide has the words in it, so with them hidden it isn't used)
    const shown = on.hidden ? { ...on.slide, img: null, objects: on.slide.objects.filter(o => o.kind !== 'text') } : on.slide;
    const end = DOC.settings.endMark && song && on.kind === 'songs' && on.n === on.total && !on.hidden && !on.slide.img;
    h.push(html`<div class="lv-slide">${state.vox ? html`<div class="lv-vox"><b>${(byId(DOC.voxlive.screens, state.vox) || {}).name || ''}</b><span>live captions appear here</span></div>` : html`${slideHTML(shown, ctx)}${end ? (em => html`<div class="lv-end" aria-hidden="true" data-size="${em.size}" data-color="${em.color}" data-at="${em.at}">${endMarkText(em)}</div>`)(endMarkOf(themeFor(song))) : ''}`}</div>`);
    const where = DOC.settings.copyrightAt, cr = song && (where === 'every' || (where === 'first' && on.n === 1) || (where === 'last' && on.n === on.total)) ? copyrightLine(song) : '';
    if (cr && !state.vox && !on.hidden) h.push(html`<div class="lv-copy">${cr}</div>`);
  }
  if (state.ann && has('announcements') && !(state.annOffSlides && has('slide'))) { const s = state.ann.song && songById(state.ann.song), am = annMedia();
    if (s) h.push(html`<div class="lv-ann">${slideHTML(s.slides[state.ann.q], { song: s, kind: 'songs', theme, noMedia: true })}</div>`);
    else if (am) h.push(html`<div class="lv-ann lv-annmedia" style="background:${am.bg}">${am.poster ? html`<img class="sl-img" src="${am.poster}" alt="">` : ''}</div>`); }
  if (has('props')) for (const id of state.propsOn) { const p = byId(DOC.props, id); if (p) h.push(slideHTML({ objects: p.objects }, { raw: true, noBg: true })); }
  if (state.message && has('messages')) { const msg = byId(DOC.messages, state.message); const words = msg ? messageText(msg) : ''; if (words.trim()) h.push(html`<div class="lv-msg ${msg.look.toLowerCase().replace(' ', '-')}">${words}</div>`); }
  const E = scr && Array.isArray(scr.edges) ? scr.edges : null;      // covered edges, in the slide's pixels (1920 wide = 100cqw)
  if (E && E.some(Number)) h.push(html`<div class="lv-edges" style="border-width:${E[1] / 19.2}cqw ${E[2] / 19.2}cqw ${E[3] / 19.2}cqw ${E[0] / 19.2}cqw;border-color:${clear ? 'transparent' : scr.colour || '#000'}"></div>`);
  if (state.identify && scr) h.push(html`<div class="lv-ident" style="--c:${scr.tint}"><b>${scr.name}</b></div>`);
  return html`${h}`;
}
// What a stage layout's boxes need to know.
function stageCtx() {
  const on = state.on, d = state.live && deckByKey(state.live.deck), nq = state.live ? state.live.q + 1 : 0;
  const next = d && d.slides && d.seq[nq] != null ? slideWords(d.slides[d.seq[nq]]) : '';
  return { raw: true, bg: '#000000', currentWords: on ? allWords(on.slide) : '', nextWords: next, notes: on ? on.slide.notes : '', title: on ? on.title : '', slide: on ? on.slide : null, song: on && on.songId ? songById(on.songId) : null };
}
const stageHTML = layoutId => { const l = byId(DOC.stageLayouts, layoutId) || DOC.stageLayouts[0]; return html`${slideHTML({ objects: l.objects }, stageCtx())}${state.stageMsg ? html`<div class="lv-msg band">${state.stageMsg}</div>` : ''}`; };

// Bring an item to the top of the slides. Its bar sticks to the top once scrolled past, so the browser thinks a stuck bar is
// already in view and won't move; a marker just before each bar, which never sticks, says where the item really starts.
// An item just dropped into the playlist flashes in its row, in the key's highlight, for 1.2 seconds, and its row is brought
// into view in the list; the slides stay on what was open.
// Room under the last item so it can sit at the top of the slides, like any other (the owner, 26 November): as tall as the
// list's window less the last item. A faint line across its top says the list ends there.
let tailRoom = 0;
function sizeTail() { const box = $('slides'), tail = box && box.querySelector('.sh-tail'); if (!tail) return; const marks = box.querySelectorAll('.sh-at'), last = marks[marks.length - 1]; if (!last) return;
  // never taken away to measure it: a list at its end would be pulled up
  const used = tail.getBoundingClientRect().top - last.getBoundingClientRect().top; tailRoom = Math.max(0, Math.floor(box.clientHeight - used - parseFloat(getComputedStyle(box).paddingBottom || 0))); tail.style.height = tailRoom + 'px'; }
function dropFlash(id) { state.dropped = id; clearTimeout(dropFlash.t); dropFlash.t = setTimeout(() => { state.dropped = null; const r = document.querySelector('#left .item.dropped'); if (r) r.classList.remove('dropped'); }, 1300);
  setTimeout(() => { const r = document.querySelector('#left .item.dropped'); if (r) r.scrollIntoView({ block: 'nearest' }); }, 0); }
function scrollToDeck(id, smooth) {
  const box = $('slides'), mark = $('at-' + id); if (!mark) return false;
  const top = mark.getBoundingClientRect().top - box.getBoundingClientRect().top + box.scrollTop;
  box.scrollTo({ top, behavior: smooth === false || state.smooth === false || top < 1 || (typeof phApp === 'function' && phApp()) ? 'auto' : 'smooth' });      // WebKit does nothing for a smooth scroll to the very top; and a phone opens the page fresh, so there is nothing to glide from
  return true;
}

/* ───────── render: each mode fills the left and the middle; the right column is always the same ───────── */
const VIEWS = {};
let drawing = false, lastMode = null, pointerHeld = false, pointerEl = null, fromField = false, renderTimer = 0;      // pointerHeld: from a press until its click is through (main.js)
// Nothing is drawn while a key is pressed or something is dragged: a key replaced under the pointer gets no click, and a thing dragged and replaced
// never ends its drag. What was to be drawn waits here for the click (main.js), the end of a press that gives none, or the drop; never longer than PRESS_HOLDS
// for a press, as the page says what is on screen, and a finger may rest on a key or its release be lost. Next, Previous and the Clear keys are never replaced, and hold nothing up.
const waiting = new Set(), PRESS_HOLDS = 1500;
let pressHolds = false;
const waits = draw => { const key = pointerHeld && pressHolds && pointerEl && pointerEl.closest && pointerEl.closest('[data-a]');
  if (!dragging && !(key && (!key.matches(STEP_KEYS) || key.matches('.vk')))) return false; waiting.add(draw); return true; };
function flushRender() { const draws = [...waiting]; waiting.clear(); for (const draw of draws) draw(); }
function render() {
  deckCache = null;
  if (waits(render)) return;
  if (fromField && pointerHeld) { waiting.add(render); clearTimeout(renderTimer); renderTimer = setTimeout(flushRender, 250); return; }      // the button under the pointer must survive until its click
  followMarks();
  drawing = true;      // a box being typed in, taken away by the redraw, loses its focus: that is not someone leaving it
  try { renderTop(); (VIEWS[state.mode] || VIEWS.show).left(); (VIEWS[state.mode] || VIEWS.show).centre(); renderRight(); } finally { drawing = false; }
  if (lastMode !== state.mode) { $('slides').scrollTop = 0; $('left').scrollTop = 0; lastMode = state.mode; }
  fitAll(document.body);
  if (state.retype) { const r = state.retype; state.retype = null; startTyping(r.id, r.from, r.to); }      // typing goes on where it was, after a style was set from the keyboard or a button
}
function renderTop() {
  $('brand').textContent = BRAND; put('navToggle', I.list);
  // the owner named the first view Service (23 November; the app e3d08de); inside it is still 'show'
  put('modes', [['show', 'Service', 'S'], ['bible', 'Bible', 'B'], ['edit', 'Edit', 'E']].map(([m, name, k]) => html`<button class="${state.mode === m || (m === 'edit' && state.mode === 'themes') ? 'on' : ''}" data-a="mode:${m}" title="${name} (${keyText('⌥' + k)})">${name}<kbd class="kh">${keyText('⌥' + k)}</kbd></button>`));
  $('gear').classList.toggle('on', state.mode === 'settings');
  document.body.classList.toggle('show-keys', !!DOC.settings.showKeys);      // key tags: a setting, not a held key
  document.body.classList.toggle('no-left', state.mode === 'bible' && !state.bible.lists);
  for (const [id, key] of [['outAudience', 'audience'], ['outStage', 'stage']]) { $(id).classList.toggle('on', state[key]); $(id).querySelector('b').textContent = state[key] ? 'ON' : 'OFF'; }
  renderNote();      // a song changed outside waits in the notice slot for an answer
}
const BRAND = 'SoftPresenter';
A.mode = ([m]) => { if (m !== state.mode) { state.cue = null; state.bibleAt = null; if (state.bible) state.bible.optsOpen = null; }
  if (m === 'settings') m = state.mode === 'settings' ? 'show' : 'settings';
  if (m === 'edit') return enterEdit();
  if (m === 'themes') { state.sels = []; state.reflow = false; }
  state.mode = m; render();
};
A.out = ([k]) => { state[k] = !state[k]; render(); };
A.outside = ([what]) => { if (state.notesOpen) NOTES.forEach(n => { n.seen = true; }); const s = songById(state.changedOutside); state.changedOutside = null; render(); toast(what === 'reload' ? `${s.title} was read again from its file` : `SoftPresenter's version of ${s.title} was written over the file`); };

// Renaming in place (as the app has it, 22 November): the name keeps exactly its look (face, weight, ink, capitals and spacing,
// on the same pixels). The only signs are a 1.5 px inner edge in faint, the selection in sel grey and the caret in the words'
// colour. Return or a click elsewhere keeps it; Escape puts it back. A long name opens scrolled to its end, and a cut-short or
// two-line name shows in full on one line while it is retyped.
function renameInPlace(el, now, done) {
  if (!el || !el.isConnected || !el.offsetParent) return false;
  const drag = el.closest('[draggable="true"]'); if (drag) drag.setAttribute('draggable', 'false');
  el.classList.add('renaming'); el.setAttribute('contenteditable', 'plaintext-only'); el.setAttribute('spellcheck', 'false'); el.textContent = now; el.focus();
  const r = document.createRange(); r.selectNodeContents(el); const sel = getSelection(); sel.removeAllRanges(); sel.addRange(r); el.scrollLeft = el.scrollWidth;
  let over = false;
  const finish = keep => { if (over) return; over = true; const v = el.textContent.replace(/\s+/g, ' ').trim();
    el.removeAttribute('contenteditable'); el.classList.remove('renaming'); if (drag) drag.setAttribute('draggable', 'true'); el.removeEventListener('keydown', key); el.removeEventListener('blur', blur);
    if (keep && v && v !== now) done(v); else { el.textContent = now; render(); } };
  const key = e => { e.stopPropagation(); if (e.key === 'Enter') { e.preventDefault(); finish(true); } else if (e.key === 'Escape') { e.preventDefault(); finish(false); } };
  const blur = () => finish(true);
  el.addEventListener('keydown', key); el.addEventListener('blur', blur);
  return true;
}
// rename where the name is shown when it is on view; otherwise a small sheet
// A key whose words can change (Copy → Copied, Add → Remove, a menu's choice) keeps the width of its longest wording, so
// clicking it never changes its size or moves what is beside it (the owner, 26 November). Every wording sits in one grid
// cell; only the current one is seen (class steady). With a cap (a class giving max-width), the longest names end in … instead.
const keepWidth = (now, all, cls = '') => { const n = Math.max(0, now); return html`<span class="steady ${cls}">${all.map((t, i) => html`<span class="${i === n ? 'now' : 'alt'}">${t}</span>`)}</span>`; };
const keepWidthOf = (now, all, cls) => { const list = all.includes(now) ? all : [...all, now]; return keepWidth(list.indexOf(now), list, cls); };
// (On a page that runs the app always the sheet: what the app sends redraws the lists while a name is typed.)
const renameAt = (el, now, done, title, label = 'Name', more) => { if (onApp() || !renameInPlace(typeof el === 'string' ? document.querySelector(el) : el, now, done)) ask(title, label, now, done, more); };

// A media file's label in the media bin and in a playlist (the owner's README pictures, 23 November): its name without the
// extension (the VIDEO badge and the kind's mark say what it is), unless another file in the bin has the same name in another
// format, when both keep their extensions to be told apart. Menus, sheets and tooltips show the whole file name. A label still
// too long for its place ends in … on one line.
const bareName = n => n.replace(/\.[A-Za-z0-9]{1,5}$/, '');
const mediaLabel = m => DOC.media.some(o => o !== m && !o.deck && bareName(o.name).toLowerCase() === bareName(m.name).toLowerCase()) ? m.name : bareName(m.name);

// Keys as the computer names them (the owner, 23 November): the Mac's symbols (⌃ ⌥ ⇧ ⌘) on a Mac, an iPad or an iPhone; words
// elsewhere, in the usual order (Ctrl+Alt+Shift+). Every key is written once with the symbols and shown through keyText, in
// hover hints, menus, the key tags and both lists of keys. Clicks keep their words on every computer ("Shift-click").
// `?keys=pc` or `?keys=mac` shows the other way, for checking; `?os=linux` (or `?os=windows`) shows that system.
const OS_ASKED = new URLSearchParams(location.search).get('os');
const APPLE = OS_ASKED === 'linux' || OS_ASKED === 'windows' ? false : (k => k === 'pc' ? false : k === 'mac' ? true : /mac|iphone|ipad|ipod/i.test((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || navigator.userAgent))(new URLSearchParams(location.search).get('keys'));
// Windows on its own (what Install… of the sp command says after: PowerShell keeps sp for itself; the firewall asks before
// NDI goes out); ?keys=pc counts as Windows. Linux is the rest: no NDI Tools there, so the app downloads NDI itself.
const WINDOWS = !APPLE && OS_ASKED !== 'linux' && (OS_ASKED === 'windows' || new URLSearchParams(location.search).get('keys') === 'pc' || /win/i.test((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || navigator.userAgent));
const LINUX = !APPLE && !WINDOWS;
// In German a keyboard's keys are Strg and Umschalt (the app's German writes them so)
const keyWords = s => { const de = typeof UI === 'object' && UI.lang === 'de'; return String(s).replace(/[⌃⌥⇧⌘]+/g, m => [(m.includes('⌃') || m.includes('⌘')) && (de ? 'Strg' : 'Ctrl'), m.includes('⌥') && 'Alt', m.includes('⇧') && (de ? 'Umschalt' : 'Shift')].filter(Boolean).join('+') + '+'); };
const keyText = s => APPLE ? String(s) : keyWords(s);

// NDI: what the finder sees ('none' when the NDI runtime isn't installed on this computer), and whether a source is sending now
const ndiState = () => state.ndi || 'found';
const ndiSource = id => NDI_SOURCES.find(n => n.id === id);
const ndiHere = id => ndiState() === 'found' && !!ndiSource(id) && !(state.ndiLost || []).includes(id);

/* ───────── theme versions: one name, every screen that has it ───────── */
const versionName = id => (byId(DOC.versions || [], id) || { name: '' }).name;
const themesWith = id => DOC.themes.filter(t => t.templates.some(tp => tp.version === id));
function versionUse(id, keep, quiet) {
  state.version = id ? { id, from: state.live && state.on ? state.live.deck : null, keep: !!keep } : null;
  if (!quiet) { render(); void (id ? `The ${versionName(id)} version is on${themesWith(id).length < DOC.themes.length ? ` where a theme has it` : ''}` : 'Back to the usual look'); }
}
A.versionUse = ([id, keep]) => versionUse(id || null, keep === 'keep');
// The manual switch (the bar under the slides) and the item's own choice share one menu shape
function versionKeep(keep) { if (state.version) { state.version.keep = keep; render(); } }
M.version = () => [{ head: 'Show the screens in' }, { t: 'The usual look', on: !state.version, app: 'show', f: () => versionUse(null) },
  ...DOC.versions.map(v => ({ t: `The ${v.name} version`, on: !!state.version && state.version.id === v.id, app: 'show', f: () => versionUse(v.id, state.version && state.version.keep) })), { sep: true },
  { t: 'Keep It Until Switched Back', on: !!state.version && state.version.keep, dim: !state.version, app: 'show', f: () => state.version && versionKeep(!state.version.keep) },
  { t: 'Make or Change Versions…', f: () => { A.mode(['edit']); A.edKind(['themes']); } }];
M.itemVersion = ([id]) => { const it = itemById(id); return [{ head: 'When this item goes on screen, show it in' }, { t: 'The usual look', on: !it.version, f: () => mutate(() => { delete it.version; delete it.versionKeep; }) },
  ...DOC.versions.map(v => ({ t: `The ${v.name} version`, on: it.version === v.id, f: () => mutate(() => { it.version = v.id; }) })), { sep: true },
  { t: 'Keep It After This Item', on: !!it.versionKeep, dim: !it.version, f: () => it.version && mutate(() => { it.versionKeep = !it.versionKeep; }) },
  { t: 'It applies in this playlist only; the song itself doesn’t change', dim: true, f: () => {} }]; };      // the item's ⋯ menu takes all but the heading and this last note
