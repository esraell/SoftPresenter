// The phone's Service: the list of the service's items, and each item on a page of its own. A name opens its page and shows nothing;
// there each slide, or the picture or film, goes on the screens with one tap. The slide on screen is lit, and the page goes along with
// the screens so that it and the one after it stay in sight. Both are drawn in the same column (#left), so a tap is minded alike in both.

function phLinesHere() { return document.body.classList.contains('pn') && document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches; }      // (functions, not constants: the first drawing comes before this file has run)
function phLitDeck() { return state.on && state.live ? state.live.deck : null; }

// What an item can put on the screens: its slides, or itself. A header, a placeholder or one that has gone: nothing.
function phShowAct(d) { return !d ? '' : d.kind === 'song' || d.kind === 'passage' || (d.slides && d.seq.length) ? 'slides' : (d.kind === 'media' && d.media) || d.mp ? 'media' : ''; }
// A picture, a film or a media playlist of the service is on the screens: its own picture is up, or one of the playlist's, or the
// announcements run under its name ("List (picture)", as the app names what runs)
function phMediaUp(d) { if (!d) return false; const on = state.mediaOn, ann = layerOn('announcements') ? annName() : '';
  if (d.kind === 'media' && d.media) return on === d.media.id;
  const pl = typeof REMOTE === 'object' && REMOTE.on ? ((REMOTE.parts.media || {}).media_playlist || {}).id : state.mediaPl && state.mediaPl.id;      /* the app names the media playlist that plays */
  return !!d.mp && (pl === d.mp.id || (!!on && (d.mp.items || []).includes(on)) || (!!ann && (ann === d.mp.name || ann.startsWith(d.mp.name + ' (')))); }
// The picture, film or media playlist of the page goes up
A.phShowMedia = ([key]) => { const d = deckByKey(key); if (!d) return; return d.kind === 'media' && d.media ? A.media([d.media.id]) : d.mp ? A.playMp([d.mp.id]) : undefined; };
function phItemUp(d) { return (!!state.on && phLitDeck() === d.key) || phMediaUp(d); }
// A row of the list ends in an arrow, as it opens; and says so while it is on the screens
function phRowEnd(d) { return phLinesHere() ? html`<span class="pn-re">${d && phItemUp(d) ? html`<em>On screen</em>` : ''}${!d || phShowAct(d) ? I.next : d.kind === 'placeholder' ? html`<small>An empty place</small>` : ''}</span>` : ''; }      /* an empty place is filled at the computer: it opens nothing, and says why */
// The open item's slides, in the order they are sung
function phLines(d) {
  if (!d.slides || !d.seq.length) return html`<p class="ph-empty">${d.song && d.song.loaded === false ? 'Looking…' : 'Nothing found'}</p>`;
  return html`<div class="pn-lines">${d.seq.map((s, q) => { const sl = d.slides[s]; if (!sl || sl.enabled === false) return '';
    const live = !!state.on && !!state.live && state.live.deck === d.key && (state.live.q >= 0 ? state.live.q === q : state.live.s === s), name = [sl.group, sl.label].filter(Boolean).join(' · ') || `Slide ${q + 1}`;
    return html`<button class="pn-line ${live ? 'live' : ''}" style="--g:${sl.bible || sl.vox ? 'var(--c-bible)' : groupColour(sl.group)}" data-a="goAt:${d.key},${q}"><span class="pn-lg"><i class="dot"></i><span class="rm-content">${name}</span>${phSteps(sl, live)}</span><span class="pn-lw rm-content">${slideWords(sl)}</span></button>`; })}</div>`;
}
// The steps Next goes through on a slide: how many, and on the one that is up where it is
function phSteps(sl, live) { const up = live ? stepSays() : null, n = stepCount(sl); return up ? html`<em class="pn-st">${`${up.at} of ${up.of}`}</em>` : n ? html`<em class="pn-st">${stepsWord(n)}</em>` : ''; }
// The item open on its page: { key } an item of the list, { song } one that was found and is in no list here
function phPageOf() { const p = phLinesHere() && state.mode === 'show' && state.phTab === 'playlist' && !state.phEdit ? state.pnPage : null; return p && (p.song ? byId(DOC.songs, p.song) : deckByKey(p.key)) ? p : null; }
const phPageTop = () => { const box = $('left'); svcMoved = Date.now(); box.scrollTop = 0; };
function phPageOpen(p) { if (!state.pnPage) state.pnListTop = $('left').scrollTop; state.pnPage = p; svcSeen = ''; }
// Back to the list, where it stood
A.pnBack = () => { state.pnPage = null; phSong.id = null; render(); const to = state.pnListTop || 0; svcMoved = Date.now(); $('left').scrollTop = to; };
// One picture, large: a tap shows it. What is on already is no key: a film would start anew.
function phTile(d) {
  const m = d.media || (d.mp && mediaById((d.mp.items || [])[0])), up = phMediaUp(d), pic = html`<span class="pn-im" style="background:${m ? m.bg : '#151515'}">${m && m.poster ? html`<img src="${m.poster}" alt="" draggable="false">` : m && m.video ? I.film : ''}</span><span class="pn-tn"><span class="rm-content">${d.title || (m && m.name)}</span>${up ? html`<em>On screen</em>` : ''}</span>`;
  return up ? html`<div class="pn-tile live">${pic}</div>` : html`<button class="pn-tile" data-a="phShowMedia:${d.key}">${pic}</button>`;
}
// What comes after it in the service: its name, under the last slide. It opens, as every name does.
function phAfter(d) {
  if (state.src.type !== 'pl') return ''; const all = decks(), n = all.slice(all.findIndex(x => x.key === d.key) + 1).find(x => phShowAct(x)); if (!n) return '';
  return html`<div class="pn-after"><div class="cap ph-cap">${d.kind === 'song' ? 'After this song' : 'After this'}</div><div class="item"><button class="rowbtn" data-a="openItem:${n.key}"><span class="t"><span class="tt">${n.title}</span></span>${phRowEnd(n)}</button></div></div>`;
}
// Show All stands over the slides of what is on screen, away from Next, while its slide has steps left
function phAllLeft(so, d) { const s = stepSays(), up = so ? !!state.on && state.on.title === so.title : !!d && phLitDeck() === d.key; return up && !!s && s.at < s.of; }
function phPageDraw() {
  const p = phPageOf(); document.body.classList.toggle('pn-open', !!p); if (!p) return false;
  const d = p.song ? null : deckByKey(p.key), so = p.song && byId(DOC.songs, p.song), of = p.song || p.key, same = $('left').firstElementChild && $('left').firstElementChild.dataset.of === of, at = $('left').scrollTop;
  put('left', html`<div class="pn-page" data-of="${of}"><div class="pn-ph"><button class="pn-back" data-a="pnBack">${I.prev}<span>Service</span></button><b class="rm-content">${so ? so.title : d.title || (d.media && d.media.name) || ''}</b>${phAllLeft(so, d) ? html`<button class="pn-back pn-all" data-a="showAll">Show All</button>` : ''}</div>
    ${so ? phSongLines(so) : phShowAct(d) === 'media' ? html`${phTile(d)}${phMediaUp(d) ? html`<div class="pn-film" data-film></div>` : ''}` : phLines(d)}${d ? phAfter(d) : ''}</div>`);
  if (same) $('left').scrollTop = at; else phPageTop();
  phFilmDraw(); return true;
}
const phSvcBox = () => { for (let e = $('left'); e && e !== document.body; e = e.parentElement) if (e.scrollHeight > e.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(e).overflowY)) return e; return null; };
// What is in sight stays where it is on the glass when the list changes above it, a song put in at the computer: a finger may be on its way
// to it. Where not all of it stands together any more, most of it stays, and a press that comes at once shows nothing (`early`, in main.js).
const svcRows = box => { const b = box.getBoundingClientRect(); return [...box.querySelectorAll('#left .item > .rowbtn, #left .pn-line')].map(e => [e.dataset.a, e.getBoundingClientRect()]).filter(([, r]) => r.height && r.bottom > b.top && r.top < b.bottom).map(([a, r]) => [a, r.top]); };
const svcRowsOf = () => phLinesHere() && state.phTab === 'playlist' && state.src.type === 'pl' ? `${state.src.id} ${state.filter} ${JSON.stringify(state.pnPage || '')}` : '';
// Only on the page they were drawn on: another item's page ends with the name of what follows, a key the list has too
const svcDrawn = () => { const e = $('left').firstElementChild, p = phPageOf(); return ((e && e.dataset.of) || '') === (p ? p.song || p.key : ''); };
function phRowsStand() { const of = svcDrawn() && svcRowsOf(), box = of && phSvcBox(); return box ? { of, box, rows: svcRows(box) } : null; }
function phRowsStay(p) {
  if (!p || p.of !== svcRowsOf() || !p.box.isConnected) return;
  const now = new Map([...document.querySelectorAll('#left .item > .rowbtn, #left .pn-line')].map(e => [e.dataset.a, e])), by = p.rows.map(([a, top]) => now.has(a) ? now.get(a).getBoundingClientRect().top - top : null), there = by.filter(d => d !== null).sort((a, b) => a - b), most = there[there.length >> 1] || 0;
  const was = p.box.scrollTop; if (Math.abs(most) > .1) { svcMoved = Date.now(); p.box.scrollTop += most; }
  const went = p.box.scrollTop - was; if (by.some(d => d === null || Math.abs(d - went) > 2.5)) slidePress.moved = Date.now();
}
{ const left0 = VIEWS.show.left; VIEWS.show.left = () => { const stood = phRowsStand(); left0(); phRowsStay(stood); }; }
// A name opens its page. With nothing on the screens, or something else, that lines it up for Next, as it always has.
for (const [act, of] of [['openItem', id => id], ['openSong', id => 'lib-' + id]]) { const open0 = A[act]; A[act] = (args, el, ev) => {
    if (!(phLinesHere() && state.phTab === 'playlist') || (ev && (ev.metaKey || ev.ctrlKey || ev.shiftKey))) return open0(args, el, ev);
    if (act === 'openItem' && !phShowAct(deckByKey(args[0]))) return;      /* a header, or a placeholder, which is filled at the computer */
    phPageOpen({ key: of(args[0]) }); return open0(args, el, ev); }; }
// Another list chosen, or the place's own key: the list itself
{ const src0 = A.src; A.src = (...a) => { state.pnPage = null; return src0(...a); }; }
{ const tab0 = A.phTab; A.phTab = (a, el, ev) => { if (a[0] === 'playlist' && state.pnPage && state.phTab === 'playlist' && phLinesHere() && !document.body.classList.contains('ph-set')) return A.pnBack(); const r = tab0(a, el, ev); if (phLinesHere() && a[0] === 'playlist') renderShowLeft(); return r; }; }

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
// The slide Next goes to, on the page open: nothing marks it (the Next key says it); it is kept in sight with the one on screen
function phSvcMarks() {
  const nx = phNextAt(), line = nx && nx.q >= 0 ? `goAt:${nx.key},${nx.q}` : '';
  for (const l of document.querySelectorAll('#left .pn-line')) l.classList.toggle('pn-nxl', !!line && l.dataset.a === line);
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
  // The page of the item on screen goes on with the show to the next one; a page opened of something else stays
  { const up = state.on ? phLitDeck() : null, was = state.pnUp; if (up) state.pnUp = up; if (up && was && up !== was && state.pnPage && state.pnPage.key === was && decks().some(d => d.key === up)) { state.pnPage = { key: up }; return render(); } }
  const lit = document.querySelector('#left .pn-line.live') || document.querySelector('#left .item.live > .rowbtn'), sig = lit ? lit.dataset.a : '';
  if (!late && sig === svcSeen) return; svcSeen = sig; clearTimeout(svcLater); if (!lit) return;
  const stepped = Date.now() - svcStep < 2000, wait = svcDown ? FOLLOW_LEAST : stepped ? 0 : Math.max(svcScroll + SVC_LEFT, svcTouch + followRest(svcGap)) - Date.now();
  if (wait > 0) { svcLater = setTimeout(() => phSvcFollow(true), wait + 30); return; }
  const box = phSvcBox(); if (!box) return;
  const b = box.getBoundingClientRect(), bottom = Math.min(b.bottom, $('mobilebar').getBoundingClientRect().top || b.bottom) - 8,      /* sideways the bar is as high as the page: then the list's own end */
     bar = document.querySelector('#left .pn-ph'), head = bar ? bar.offsetHeight + 4 : 0;      /* the page's name stands still over its slides */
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

// A song found with the Find box opens on its page: one of the service in front as that item, any other by itself, and the Service still
// lists what it listed.
const phSong = { id: null, slides: null, failed: false };
const phSongLine = sl => [sl.group, sl.label].filter(Boolean).join(' · ');
function phSongLines(so) {
  const up = typeof REMOTE === 'object' && REMOTE.on ? ((REMOTE.parts.live || {}).live || {}) : {}, lit = n => !!state.on && up.song === so.title && +up.slide === n + 1;
  return phSong.id === so.id && phSong.slides ? html`<div class="pn-lines">${phSong.slides.map((sl, n) => html`<button class="pn-line ${lit(n) ? 'live' : ''}" style="--g:${groupColour(sl.group)}" data-a="phSongShow:${n + 1}"><span class="pn-lg"><i class="dot"></i><span class="rm-content">${phSongLine(sl) || `Slide ${n + 1}`}</span>${phSteps(sl, lit(n))}</span><span class="pn-lw rm-content">${slideWords(sl)}</span></button>`)}</div>`
    : html`<p class="ph-empty">${phSong.failed ? 'Nothing found' : 'Looking…'}</p>`;
}
function phSongOpen(id) {
  const so = byId(DOC.songs, id); if (!so) return; const app = typeof REMOTE === 'object' && REMOTE.on; Object.assign(phSong, { id, slides: so.loaded || !app ? so.slides : null, failed: false, sig: '' });
  if (state.phTab !== 'playlist') phGo('playlist'); phPageOpen({ song: id }); render();
  if (!phSong.slides) remoteSend(['slides', so.appId || so.num], true).then(r => { if (phSong.id !== id) return; if (r.ok && Array.isArray(r.data)) phSong.slides = r.data.map(x => wordsSlideFrom(x)); else phSong.failed = true; render(); });
}
A.phSongShow = ([n]) => { const so = byId(DOC.songs, phSong.id); if (!so || !(typeof REMOTE === 'object' && REMOTE.on)) return;
  remoteOpen('shown'); return remoteSend(['go', so.appId || so.num, +n]).then(r => { if (!r.ok) remoteOpen(''); return r; }); };
// its lit slide follows the screens
function phSongFollow() { const p = phPageOf(); if (!p || !p.song || !phSong.slides) return; const L = typeof REMOTE === 'object' && REMOTE.on ? (REMOTE.parts.live || {}).live : null, sig = JSON.stringify([!!state.on, L && L.song, L && L.slide, state.build]); if (phSong.sig !== sig) { phSong.sig = sig; renderShowLeft(); } }
{ const find0 = A.findSong; A.findSong = (args, el, ev) => { if (!phLinesHere()) return find0(args, el, ev);
    const id = args[0], f = $('find'); f.value = ''; $('found').hidden = true; f.blur(); renderFind();
    const d = state.src.type === 'pl' ? decks().find(x => x.song && x.song.id === id) : null; if (!d) return phSongOpen(id);
    if (state.phTab !== 'playlist') phGo('playlist'); A.openItem([d.key]); }; }
// A song the app found in the whole library: the same
{ const lib0 = A.findLib; A.findLib = args => { if (!phLinesHere()) return lib0(args);
    const id = args[0], x = ((REMOTE.find || {}).songs || []).find(s => s.id === id); if (!x) return;
    const here = state.src.type === 'pl' && DOC.songs.find(s => s.notInLibrary && s.appId === id); if (here) return A.findSong([here.id, args[1]]);
    REMOTE.found = { songs: [x] }; remotePlaylists(); fixState();
    const f = $('find'); f.value = ''; $('found').hidden = true; f.blur(); renderFind(); phSongOpen(libKey(id)); }; }

/* What the search found hangs under its field and ends above the keyboard, or above the bar at the foot when there is no keyboard. Where a
   keyboard leaves too little under the strip at the top (a small phone, or one held sideways), the strip gives its room while someone types;
   the Bible's own field does the same. A keyboard makes the page's visible part smaller, not the page: only visualViewport knows of it. */
function phFoundRoom() {
  const find = $('find'), ref = $('phBRef'), body = document.body, inRef = !!ref && document.activeElement === ref;
  if (!phLinesHere() || !(inRef || document.activeElement === find || !$('found').hidden)) return body.classList.remove('pn-tight');
  const seen = window.visualViewport, end = Math.min(seen ? seen.offsetTop + seen.height : innerHeight, innerHeight - (parseFloat(getComputedStyle(document.querySelector('.main')).paddingBottom) || 0)) - 8;
  const under = e => e.getBoundingClientRect().bottom + 6, room = () => end - under(find);
  body.classList.remove('pn-tight'); if (inRef ? under(ref) > end : room() < 140) body.classList.add('pn-tight');      // three rows of what was found
  body.style.setProperty('--found-top', under(find) + 'px'); body.style.setProperty('--found-h', Math.max(52, Math.floor(room())) + 'px');
}
{ let due = 0; const later = () => { if (!due) due = requestAnimationFrame(() => { due = 0; phFoundRoom(); phBackRoom(); }); };
  for (const e of ['focusin', 'focusout']) document.addEventListener(e, later); addEventListener('resize', later);
  if (window.visualViewport) for (const e of ['resize', 'scroll']) visualViewport.addEventListener(e, later); }
