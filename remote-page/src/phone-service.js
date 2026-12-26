// The phone's Service: the list of the service's items. A row opens its item where it stands: its slides come under it, each one tap
// from the screens, and the item open before closes. Show puts an item's first slide up without opening it first. The slide on screen
// is lit, the one Next goes to says "Next", and the list goes along so that both stay in sight.

const phLinesHere = () => document.body.classList.contains('pn') && document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches;
const phLitDeck = () => state.on && state.live ? state.live.deck : null;

const phShowAct = d => d.kind === 'song' || d.kind === 'passage' || (d.slides && d.seq.length) ? `phShowItem:${d.key}` : (d.kind === 'media' && d.media) || d.mp ? `phShowMedia:${d.key}` : '';
// A picture, a film or a media playlist of the service is on the screens: its own picture is up, or one of the playlist's, or the
// announcements run under its name ("List (picture)", as the app names what runs)
const phMediaUp = d => { if (!d) return false; const on = state.mediaOn, ann = layerOn('announcements') ? annName() : '';
  if (d.kind === 'media' && d.media) return on === d.media.id;
  const pl = typeof REMOTE === 'object' && REMOTE.on ? ((REMOTE.parts.media || {}).media_playlist || {}).id : state.mediaPl && state.mediaPl.id;      /* the app names the media playlist that plays */
  return !!d.mp && (pl === d.mp.id || (!!on && (d.mp.items || []).includes(on)) || (!!ann && (ann === d.mp.name || ann.startsWith(d.mp.name + ' (')))); };
// The service's item that went up last and is still on the screens. A film shown after a song leaves the song's slide up, so what is
// lit does not say it: the page notes each item as it comes up (a slide's item when another item's slide comes, a picture, film or
// media playlist when it starts), from this page or the computer, and keeps it in state.pnLast.
function phUpDeck() {
  const list = decks(), here = k => !!k && list.some(d => d.key === k), lit = here(phLitDeck()) ? phLitDeck() : null;
  const meds = list.filter(phMediaUp).map(d => d.key), seen = state.pnSeen || { meds: [] }, come = meds.find(k => !seen.meds.includes(k));      /* a film still up under a later song is not new */
  if (lit && lit !== seen.lit) state.pnLast = lit;
  if (come) state.pnLast = come;
  state.pnSeen = { lit, meds };
  return here(state.pnLast) ? state.pnLast : null;
}
// Show on a picture, film or media playlist of the service: it goes up, and counts as the item shown last
A.phShowMedia = ([key]) => { const d = deckByKey(key); if (!d) return; state.pnLast = key; return d.kind === 'media' && d.media ? A.media([d.media.id]) : d.mp ? A.playMp([d.mp.id]) : undefined; };
// "Then": the item due after the one on screen, named in the card with a Show key of its own, when a song is over and the next is due:
// while an item's last slide is up, and after the screens were cleared. It is the item after the one last shown from the service (a verse
// called out in between does not change it); none at the service's end. Next stays what it is: it never starts the next item by itself.
function phThen() {
  if (!phLinesHere() || state.src.type !== 'pl') return null;
  const list = decks(), cur = phUpDeck(), lit = phLitDeck(), i = cur ? list.findIndex(d => d.key === cur) : -1; if (i < 0) return null;
  if (cur === lit) { const d = list[i]; if (!d.slides) return null;      /* a song or passage: not before its end */
    if (typeof REMOTE === 'object' && REMOTE.on) { const nx = (REMOTE.parts.live || {}).next; if (!nx || nx.kind !== 'end') return null; }      /* the app says where an item ends: a chorus sung after the last verse is its end, not the last slide in the list */
    else { let last = d.seq.length - 1; while (last > 0 && (d.slides[d.seq[last]] || {}).enabled === false) last--; if (state.live.q < last) return null; } }
  else if (state.on && !phMediaUp(list[i]) && !list.some(d => d.key === lit)) return null;      /* something from elsewhere is up, a verse called out: nothing is offered over it */
  /* else a picture, film or media playlist, which has no end the page knows of: the item after it is offered while it is up, and after it has gone */
  for (let n = i + 1; n < list.length; n++) { const a = phShowAct(list[n]), d = list[n]; if (a) return { a, title: d.title || (d.media && d.media.name) || (d.mp && d.mp.name) || '' }; }
  return null;
}
// Show on a row: the item's first slide, the picture or video, or the media playlist. Not on the item that is on screen: there it
// would throw a song back to its first verse in the middle of singing; its first slide is one tap away, under it.
function phShowKey(d) {
  if (!phLinesHere() || phLitDeck() === d.key || phMediaUp(d)) return '';      /* the phone view only: the wide page has its own keys. What is on has no Show: a film would start anew; to do that, open its row or Media */
  const a = phShowAct(d);
  return a ? html`<button class="pn-show" data-a="${a}">Show</button>` : '';
}
// The open item's slides, in the order they are sung
function phLines(d) {
  if (!phLinesHere() || (d.key !== state.openItem && d.key !== phLitDeck()) || state.pnShut === d.key || !d.slides || !d.seq.length) return '';      // the open item, and the one on screen when Next has lined up another
  return html`<div class="pn-lines">${d.seq.map((s, q) => { const sl = d.slides[s]; if (!sl || sl.enabled === false) return '';
    const live = !!state.on && !!state.live && state.live.deck === d.key && (state.live.q >= 0 ? state.live.q === q : state.live.s === s), name = [sl.group, sl.label].filter(Boolean).join(' · ') || `Slide ${q + 1}`;
    return html`<button class="pn-line ${live ? 'live' : ''}" style="--g:${sl.bible || sl.vox ? 'var(--c-bible)' : groupColour(sl.group)}" data-a="goAt:${d.key},${q}"><span class="pn-lg"><i class="dot"></i><span class="rm-content">${name}</span><i class="pn-ltag">Next</i></span><span class="pn-lw rm-content">${slideWords(sl)}</span></button>`; })}</div>`;
}
// The app is asked by the item, as its slides may not have been read here yet; it becomes the open item, so Next goes on in it.
A.phShowItem = ([key], el) => {
  const d = deckByKey(key); if (!d) return;
  if (!(typeof REMOTE === 'object' && REMOTE.on)) { state.pnShut = null; return d.slides && d.seq.length ? phStay(key, () => A.goAt([key, 0])) : undefined; }
  const aim = aimOf(key); if (!aim) return refuse('That can’t be put on screen from here yet.');
  const was = [state.openItem, REMOTE.lined]; state.cue = null; state.pnShut = null; phStay(key, () => { state.openItem = key; remoteOpen('opened'); render(); });
  return remoteSend(['go', aim[0], aim[1], 1, ...aim.slice(2)]).then(r => { if (!r.ok && state.openItem === key) { [state.openItem, REMOTE.lined] = was; remoteOpen(''); render(); } return r; });
};
// An item that opens closes the one above it: the row that was tapped stays under the finger
const phSvcBox = () => { for (let e = $('left'); e && e !== document.body; e = e.parentElement) if (e.scrollHeight > e.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(e).overflowY)) return e; return null; };
const phRowOf = key => { const b = document.querySelector(`#left .item > .rowbtn[data-a="openItem:${key}"]`); return b && b.parentElement; };
function phStay(key, f) {
  const top = () => { const r = phRowOf(key); return r ? r.getBoundingClientRect().top : null; }, was = phLinesHere() ? top() : null; f();
  const now = was == null ? null : top(), box = now == null ? null : phSvcBox(); if (box && Math.abs(now - was) > 1) { svcMoved = Date.now(); box.scrollTop += now - was; }
}
// What is in sight stays where it is on the glass when the list changes above it, a song put in at the computer: a finger may be on its way
// to it. Where not all of it stands together any more, most of it stays, and a press that comes at once shows nothing (`early`, in main.js).
const svcRows = box => { const b = box.getBoundingClientRect(); return [...box.querySelectorAll('#left .item > .rowbtn, #left .pn-line')].map(e => [e.dataset.a, e.getBoundingClientRect()]).filter(([, r]) => r.height && r.bottom > b.top && r.top < b.bottom).map(([a, r]) => [a, r.top]); };
const svcRowsOf = () => phLinesHere() && state.phTab === 'playlist' && state.src.type === 'pl' ? `${state.src.id} ${state.filter}` : '';
function phRowsStand() { const of = svcRowsOf(), box = of && phSvcBox(); return box ? { of, box, rows: svcRows(box) } : null; }
function phRowsStay(p) {
  if (!p || p.of !== svcRowsOf() || !p.box.isConnected) return;
  const now = new Map([...document.querySelectorAll('#left .item > .rowbtn, #left .pn-line')].map(e => [e.dataset.a, e])), by = p.rows.map(([a, top]) => now.has(a) ? now.get(a).getBoundingClientRect().top - top : null), there = by.filter(d => d !== null).sort((a, b) => a - b), most = there[there.length >> 1] || 0;
  const was = p.box.scrollTop; if (Math.abs(most) > .1) { svcMoved = Date.now(); p.box.scrollTop += most; }
  const went = p.box.scrollTop - was; if (by.some(d => d === null || Math.abs(d - went) > 2.5)) slidePress.moved = Date.now();
}
{ const left0 = VIEWS.show.left; VIEWS.show.left = () => { const stood = phRowsStand(); left0(); phRowsStay(stood); }; }
// A tap on the open item's name closes it, so the next item is not a whole song's scroll away; another tap opens it again. It stays the open item: Next still goes on in it.
{ const open0 = A.openItem; A.openItem = (args, el, ev) => { if (!(phLinesHere() && state.phTab === 'playlist')) return open0(args, el, ev);
    if (el && el.closest && el.closest('#left') && (args[0] === state.openItem || args[0] === phLitDeck()) && (state.pnShut === args[0] || !!phRowOf(args[0]).querySelector('.pn-lines')) && !(ev && (ev.metaKey || ev.ctrlKey || ev.shiftKey))) { state.pnShut = state.pnShut === args[0] ? null : args[0]; return phStay(args[0], render); }
    state.pnShut = null; return phStay(args[0], () => open0(args, el, ev)); }; }


// Where Next goes, as far as the page knows: the item, and the name of its slide. The app says it of itself (the live part's `next`); on the sample, nextPeek() does.
function phNextAt() {
  const remote = typeof REMOTE === 'object' && REMOTE.on, all = decks(), lit = phLitDeck() ? all.find(x => x.key === phLitDeck()) : null;
  if (remote && REMOTE.lined) return { key: state.openItem, group: '', q: 0 };
  const L = remote ? REMOTE.parts.live || {} : null, nx = remote ? (L.next && L.next.kind === 'slide' ? L.next : null) : nextPeek();
  if (!nx || nx.end || !nx.title) return null;
  if (lit && lit.title === nx.title) { const n = remote ? +L.next_slide : 0, said = n > 0 ? lit.seq.indexOf(n - 1) : -1;      /* the app names the slide that is next: after a verse it may be the chorus again, not the line below */
    if (said >= 0) return { key: lit.key, group: nx.group || '', q: said };
    const q = state.live.q >= 0 ? state.live.q + 1 : -1; return { key: lit.key, group: nx.group || '', q: q >= 0 && q < lit.seq.length ? q : q >= lit.seq.length ? 0 : -1 }; }
  const from = lit ? all.indexOf(lit) : -1, d = all.slice(from + 1).find(x => x.title === nx.title) || all.find(x => x.title === nx.title);
  return d ? { key: d.key, group: nx.group || '', q: 0 } : null;
}
// The row, and the slide under it, that Next goes to say so before Next is pressed
function phSvcMarks() {
  const nx = phNextAt(), key = nx ? 'openItem:' + nx.key : '', line = nx && nx.q >= 0 ? `goAt:${nx.key},${nx.q}` : '';
  for (const row of document.querySelectorAll('#left .item')) { const b = row.querySelector('.rowbtn'), tag = row.querySelector('.pn-tag'); if (!b || !tag) continue;
    const is = !!key && b.dataset.a === key, sig = is ? 'n' + nx.group : ''; if (tag.dataset.sig !== sig) { tag.dataset.sig = sig; row.classList.toggle('pn-nx', is);
      put(tag, is ? html`<span>Next</span>${nx.group ? html` · <span class="rm-content">${nx.group}</span>` : ''}` : ''); }
    for (const l of row.querySelectorAll('.pn-line')) l.classList.toggle('pn-nxl', !!line && l.dataset.a === line); }
}

// The list goes along with the screens: the lit slide and the one after it are brought into sight. Never under a finger: while one is down
// nothing moves; after a scroll by hand the list is left alone for SVC_LEFT, after a tap as long as the list of slides is
// (followRest: twice the time between the last two, the next may be on its way), and Next or Previous bring it back at once. A Show or a
// slide pressed just after the page has moved the list puts nothing up: the finger was on its way to what stood there (`early`, in main.js).
const SVC_LEFT = 5000;
let svcTouch = 0, svcBegan = 0, svcGap = Infinity, svcScroll = 0, svcMoved = 0, svcDown = 0, svcStep = 0, svcSeen = '', svcLater = 0;
document.addEventListener('touchstart', e => { svcDown = (e.touches || []).length; svcTouch = Date.now(); svcGap = svcTouch - svcBegan; svcBegan = svcTouch; }, { capture: true, passive: true });
for (const how of ['touchend', 'touchcancel']) document.addEventListener(how, e => { svcDown = (e.touches || []).length; svcTouch = Date.now(); }, { capture: true, passive: true });
document.addEventListener('scroll', e => { if (e.target === phSvcBox() && Date.now() - svcMoved > 250) svcScroll = Date.now(); }, { capture: true, passive: true });
{ const step0 = A.step; A.step = (...a) => { svcStep = Date.now(); return step0(...a); }; }
function phSvcFollow(late) {
  if (!phLinesHere() || state.phTab !== 'playlist') return;
  const lit = document.querySelector('#left .pn-line.live') || document.querySelector('#left .item.live > .rowbtn'), sig = lit ? lit.dataset.a : '';
  if (!late && sig === svcSeen) return; svcSeen = sig; clearTimeout(svcLater); if (!lit) return;
  const stepped = Date.now() - svcStep < 2000, wait = svcDown ? FOLLOW_LEAST : stepped ? 0 : Math.max(svcScroll + SVC_LEFT, svcTouch + followRest(svcGap)) - Date.now();
  if (wait > 0) { svcLater = setTimeout(() => phSvcFollow(true), wait + 30); return; }
  const box = phSvcBox(); if (!box) return;
  const b = box.getBoundingClientRect(), bottom = Math.min(b.bottom, ((($('phNow') || $('mobilebar')).getBoundingClientRect().top) || b.bottom)) - 8,      /* the card's top: sideways the bar itself is as high as the page */
     row = lit.closest('.item'), head = row ? row.querySelector('.rowbtn').offsetHeight + 8 : 0;
  const next = document.querySelector('#left .pn-line.pn-nxl') || lit, l = lit.getBoundingClientRect(), n = next.getBoundingClientRect();
  let by = 0; if (l.top < b.top + head) by = l.top - b.top - head; else if (n.bottom > bottom && n.top > l.top) by = Math.min(n.bottom - bottom, l.top - b.top - head); else if (l.bottom > bottom) by = Math.min(l.bottom - bottom, l.top - b.top - head);
  const was = box.scrollTop; if (Math.abs(by) > 1) { svcMoved = Date.now(); box.scrollTop += by; }
  // The list stops at a row's edge: a row cut by the top goes out of sight whole (or comes in whole, where the lit line would go with it)
  if (Math.abs(by) > 1) for (const e of box.querySelectorAll('.rowbtn, .pn-line')) { const r = e.getBoundingClientRect(); if (!r.height || r.bottom <= b.top + 1) continue; if (r.top >= b.top - 1) break;
    const need = Math.max(lit.getBoundingClientRect().bottom, next.getBoundingClientRect().bottom), into = b.top - r.top, down = r.bottom - b.top + 6, room = lit.getBoundingClientRect().top - b.top;
    box.scrollTop += need + into <= bottom || e === lit || room < down ? -into : down; break; }      /* in whole while the lit line and the next still fit under it */
  if (Math.abs(box.scrollTop - was) > 1) slidePress.moved = Date.now();
}

addEventListener('resize', () => setTimeout(() => phSvcFollow(true), 350));      /* a phone turned: what is on screen comes back into sight */

// A song found with the Find box. One that is in the service in front opens there, where it stands. Any other opens in a sheet of
// the same look: Show for its first slide, and each slide one tap from the screens. Nothing changes what the Service lists.
const phSong = { id: null, slides: null, failed: false };
const phSongLine = sl => [sl.group, sl.label].filter(Boolean).join(' · ');
function phSongSheet() {
  const so = byId(DOC.songs, phSong.id); if (!so) return;
  const up = typeof REMOTE === 'object' && REMOTE.on ? ((REMOTE.parts.live || {}).live || {}) : {}, lit = n => !!state.on && up.song === so.title && +up.slide === n + 1;
  openSheet({ key: 'pnSong', cls: 'pn-song', title: html`<span class="rm-content">${so.title}</span>`, shut: () => { phSong.id = null; },
    body: phSong.slides ? html`<button class="pn-key pn-go pn-songshow" data-a="phSongShow:1">Show</button><div class="pn-lines">${phSong.slides.map((sl, n) => html`<button class="pn-line ${lit(n) ? 'live' : ''}" style="--g:${groupColour(sl.group)}" data-a="phSongShow:${n + 1}"><span class="pn-lg"><i class="dot"></i><span class="rm-content">${phSongLine(sl) || `Slide ${n + 1}`}</span></span><span class="pn-lw rm-content">${slideWords(sl)}</span></button>`)}</div>`
      : html`<p class="ui-p">${phSong.failed ? 'Nothing found' : 'Looking…'}</p>` });
}
function phSongOpen(id) {
  const so = byId(DOC.songs, id); if (!so) return; Object.assign(phSong, { id, slides: so.loaded || !(typeof REMOTE === 'object' && REMOTE.on) ? so.slides : null, failed: false, sig: '' }); phSongSheet();
  if (!phSong.slides) remoteSend(['slides', so.appId || so.num], true).then(r => { if (phSong.id !== id) return; if (r.ok && Array.isArray(r.data)) phSong.slides = r.data.map(x => wordsSlideFrom(x)); else phSong.failed = true; phSongSheet(); });
}
A.phSongShow = ([n]) => { const so = byId(DOC.songs, phSong.id); if (!so) return;
  if (!(typeof REMOTE === 'object' && REMOTE.on)) { closeSheet(); return; }
  remoteOpen('shown'); return remoteSend(['go', so.appId || so.num, +n]).then(r => { if (!r.ok) remoteOpen(''); return r; }); };
// the sheet's lit slide follows the screens
function phSongFollow() { if (!state.sheet || state.sheet.key !== 'pnSong' || !phSong.slides) return; const L = typeof REMOTE === 'object' && REMOTE.on ? (REMOTE.parts.live || {}).live : null, sig = JSON.stringify([!!state.on, L && L.song, L && L.slide]); if (phSong.sig !== sig) { phSong.sig = sig; phSongSheet(); } }
{ const find0 = A.findSong; A.findSong = (args, el, ev) => { if (!phLinesHere()) return find0(args, el, ev);
    const id = args[0], f = $('find'); f.value = ''; $('found').hidden = true; f.blur(); renderFind();
    const d = state.src.type === 'pl' ? decks().find(x => x.song && x.song.id === id) : null;
    if (!d) return phSongOpen(id);
    if (state.phTab !== 'playlist') phGo('playlist'); state.pnShut = null; if (state.openItem !== d.key) A.openItem([d.key]); else render();
    requestAnimationFrame(() => { const row = phRowOf(d.key), box = phSvcBox(); if (row && box) { svcMoved = Date.now(); box.scrollTop += row.getBoundingClientRect().top - box.getBoundingClientRect().top - 8; } }); }; }
// A song the app found in the whole library: the same, and what the Service lists stays what it was
{ const lib0 = A.findLib; A.findLib = args => { if (!phLinesHere()) return lib0(args);
    const id = args[0], x = ((REMOTE.find || {}).songs || []).find(s => s.id === id); if (!x) return;
    const here = state.src.type === 'pl' && DOC.songs.find(s => s.notInLibrary && s.appId === id); if (here) return A.findSong([here.id, args[1]]);
    REMOTE.found = { songs: [x] }; remotePlaylists(); fixState();
    const f = $('find'); f.value = ''; $('found').hidden = true; f.blur(); renderFind(); phSongOpen(libKey(id)); }; }
