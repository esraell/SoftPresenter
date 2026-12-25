'use strict';
// The Bible view with the app behind it, at a computer's width: the prototype's own page (bible.js) drawn from what the app
// says. Finding, the passage open, its mark and Show are the phone's (phBR and what follows it in main.js): one state and one
// decider for both widths. Here are only the page around it, the chapter the passage is read in, the history and Add.
//
// Nothing here is sent to the computer's own Bible page: it asks with bible text, bible search and bible history, which leave
// that page as it is, and never with bible REFERENCE alone, rows, options, view, books or language, which set it. How this page
// is laid out (books or history, keys or lists, page or slides) is this page's alone.
// A click on a verse puts it on the screens. Where the app's own Show a slide with is A Double-Click (parts.app), the first click only
// rings it, whatever is on the screens, and the next click on the same verse puts it up, soon or late. Enter puts up the verse ringed (phBRing),
// and Space and a clicker too while nothing is on the screens. There is no Show key here, and nothing else puts a verse up.

// chapter: what the passage is read in, as bible text gave it. hist: the history as last read, or null; histFor: what was on
// screen then. drawn: the passage last brought into view.
// clicked: the verse the last plain click rang, for the click that puts it up; gone once anything else is looked up or it is up.
// listed: the verses as they are drawn. relisted: when other verses were last drawn (refs), which moves what stands under a pointer: a press
// begun within BR_RELISTED of it picks and never shows. A verse that goes up, or is ringed, leaves the verses as they are.
// asked: the verse of the chapter last picked, while it is looked up, for an Enter pressed before the answer.
// showed: the last click that put one up, so that the second click of a double-click there does nothing.
const brNow = { clicked: null, asked: null, showed: null, was: null, chapter: null, hist: null, histWhy: '', histFor: null, adding: false, drawn: null, up: null, turned: 0, scrolled: 0 };

/* ───────── what the app's replies say ───────── */
// "John 3:16-18", "1. Samuel 3,1-5" → the book, the chapter and its verses; null for a passage over two chapters
const brPlace = name => { const m = /^(.+) (\d+)([:,])(\d+)(?:-(\d+))?$/.exec(String(name || '').trim()); return m ? { book: m[1], chapter: +m[2], sep: m[3], from: +m[4], to: +(m[5] || m[4]) } : null; };
const brVerseName = group => String(group || '').replace(/\s*\([^()]*\)$/, '');      // without the translation's name, which Slide Options can put after it
// A slide's words without its references: those of the passage's last slide may name the whole passage, and so differ from the chapter's
const brWords = words => String(words || '').split(' / ').filter(line => !phBIsRef(line));
const brSame = (a, b) => a.group === b.group && brWords(a.words).join(' / ') === brWords(b.words).join(' / ');
const brHolds = (whole, part) => { const w = whole && brPlace(whole.passage), p = brPlace(part.passage);      // in the same language and numbering too: Псалом 22 is Psalm 23
  return !!w && !!p && w.book === p.book && w.chapter === p.chapter && part.slides.every(sl => whole.slides.some(x => brSame(x, sl))); };
// A book by its name, in the page's language first (Левит is Russian and Ukrainian alike): its place in BOOKS, and the language
const BR_PSALM = { en: ['Psalms'], de: ['Psalm'], es: ['Salmo'], ru: ['Псалом'], uk: ['Псалми'] };      // the Psalms, named also as one or as several
const brNames = lang => BOOK_WORDS[lang] ? BOOK_WORDS[lang].names : BOOKS.map(b => b.name);
const brKeyOf = (n, lang) => BOOK_WORDS[lang] ? BOOK_WORDS[lang].keys[n] : BOOKS[n].code[0] + BOOKS[n].code.slice(1).toLowerCase();
function brBook(name) {
  for (const lang of new Set([UI.lang, 'en', 'ru', 'uk', 'de', 'es'])) { const at = brNames(lang).indexOf(name), n = at >= 0 ? at : (BR_PSALM[lang] || []).includes(name) ? 18 : -1; if (n >= 0) return { n, lang }; }
  return null;
}
// The verses listed: the chapter's when the passage is in it, else the passage's own. A verse long enough for several slides
// is one row. They are numbered as the passage's name is, in the numbering of the language typed, when the chapter's name counts
// as many verses as there are; else as the first translation numbers them, and then a verse is asked for by the slides' own name.
function brRows() {
  const f = phBR().found; return f ? brRowsOf(brHolds(brNow.chapter, f) ? brNow.chapter : f, f) : [];
}
function brRowsOf(from, f) {
  const rows = [];
  for (const sl of from.slides) { const last = rows[rows.length - 1]; if (last && last.group === sl.group) last.slides.push(sl); else rows.push({ group: sl.group, slides: [sl] }); }
  const p = brPlace(from.passage), counted = p && p.to - p.from + 1 === rows.length;
  rows.forEach((row, k) => { row.label = counted ? String(p.from + k) : phBVerseOf(row.group); row.place = counted ? p : null; row.on = f.slides.some(sl => sl.group === row.group); });
  return rows;
}
// The reference that names the rows from one to another, for the app to read
function brRef(a, b) {
  const p = a.place, to = a === b ? '' : '-' + (/(\d+)$/.exec(b.label) || ['', b.label])[1];
  return p ? `${p.book} ${p.chapter}${p.sep}${a.label}${to}` : brVerseName(a.group).replace(/-\d+$/, a === b ? '$&' : '') + to;
}

/* ───────── the chapter round the passage ───────── */
// Read once for each passage looked up, after it, in the one place look-ups have on the wire (phBSend). Not read when the chapter
// open has the passage in it already, word for word: a translation or an option changed at the computer makes it be read again.
function brRead() {
  const m = phBR(), f = m.found; if (!f || f.inChapter || m.wire || m.want) return;
  const p = brPlace(f.passage), ref = p && `${p.book} ${p.chapter}`; f.inChapter = true;
  if (!p || brHolds(brNow.chapter, f)) return;
  if (f.ref === ref) { brNow.chapter = f; return; }      // the chapter is what was asked for
  m.wire = true;
  remoteSend(['bible', 'text', ref], true).then(r => { m.wire = false; const d = r.ok && r.data;
    if (d && Array.isArray(d.slides)) brNow.chapter = { ref, passage: d.passage || ref, slides: d.slides };
    if (m.want) return phBSend(m);      // another passage was asked for meanwhile: its turn
    brDraw(); });
}

/* ───────── drawing ───────── */
{ const V = VIEWS.bible, left = V.left, centre = V.centre;
  VIEWS.bible = { left: () => REMOTE.on ? brLeft() : left(), centre: () => REMOTE.on ? brCentre() : centre() }; }
function brCentre() { $('media').hidden = false; $('foot').hidden = true; renderMediaStrip(); $('slides').className = 'reader'; brDraw(); }
function brDraw() {
  if (state.mode !== 'bible' || !REMOTE.on) return;
  const m = phBR();
  if (!$('brBody')) {
    put('slides', html`<div class="bn-top"><div class="reader-h bi-head bn-head br-head"><div class="bi-look"><input class="field" id="bRef" placeholder="John 3:16 · Пс 22 · or words" autocomplete="off" spellcheck="false" enterkeyhint="search" aria-label="A book, chapter and verse"></div><span id="brKeys" class="br-keys"></span></div><div id="brHead"></div><div id="brSays"></div></div><div id="brBody"></div>`);
    brNow.drawn = brNow.refs = null; brNow.up = brNow.was = phBUp(); $('bRef').value = m.typed || (m.found ? m.found.passage : ''); $('bRef').addEventListener('input', () => { phBSet($('bRef').value); brDraw(); }); }
  phBMind(m); brRead(); brSpent(m);
  const f = m.found, looking = !!m.want, ready = phBReady(), pl = frontPl(), nx = phBNext(), other = !!f && phBTyped() !== f.passage;
  phBPart('brKeys', [looking && phBTyped() === m.want.ref, looking, B().lists, B().view, ready, pl && pl.id], () => html`<button class="btn" data-a="phBLook" ${{ disabled: looking && phBTyped() === m.want.ref }}>${looking ? 'Looking…' : 'Look Up'}</button>
      ${B().lists ? '' : html`<button class="btn" data-a="bibleLists">Books</button>`}${seg([['page', 'Page'], ['slides', 'Slides']], B().view, 'bibleView')}
      <button class="btn bn-addb" data-a="brAdd" data-m="brAdd" title="Right-click for another playlist" ${{ disabled: !ready }}>${I.plus} <span>Add to Playlist</span></button>`);
  brHead(m, f, other);
  phBPart('brSays', [m.why, nx], () => [m.why ? html`<p class="br-say" role="status">${m.why}</p>` : '', nx ? html`<p class="br-say br-next">${phBNextSays(nx)}</p>` : '']);
  brBody(m, f); brLeft();
}
// The words that put a passage up here, by the app's Show a slide with
const brOneClick = () => (REMOTE.parts.app || {}).slide_click === 'one';
const phBHeld = () => state.mode !== 'bible' ? PH_B_HELD : brOneClick() ? 'Look up a passage, then click a verse to put it on screen.' : 'Look up a passage, then click a verse twice to put it on screen.';
const brOn = row => { const up = phBUp(); return !!up && row.slides.some(sl => brSame({ group: '', words: up }, { group: '', words: sl.words })); };
// The verse ringed has come on screen, from here or anywhere: its ring is spent, so that Space goes on from it
function brSpent(m) { const up = phBUp(), rose = !!up && up !== brNow.was; brNow.was = up; if (rose && m.picked) { const row = brRows().find(r => r.on); if (row && brOn(row)) m.picked = false; } }
// Enter puts up the verse ringed. One picked here and still looked up goes up when it is answered, as by the second click (brShow): its words
// are there to read already. A reference typed isn't: Enter before its answer puts nothing up.
const brAwaits = () => { const w = phBR().want; return w && brNow.asked === w.ref && !w.again && !w.show ? brRows().findIndex(r => brRef(r, r) === w.ref) : -1; };
const brAwaited = () => { const n = brAwaits(); return n < 0 ? null : document.querySelector(`#brBody [data-a="brVerse:${n}"]`); };
function brEnter(e) {
  if ((e && e.repeat) || phBR().sent) return; if (phBRing()) return A.phBShow();
  const n = brAwaits(); if (n >= 0) { const row = brRows()[n]; brShow(row, brRef(row, row), Date.now()); }
}
// What is open
function brHead(m, f, other) {
  const again = f && (other || m.hits) ? html`<button class="btn" data-a="phBAgain">Open Again</button>` : '', n = m.hits ? m.hits.verses.length : 0;
  phBPart('brHead', m.hits ? ['hits', m.hits.words, n, !!f] : f ? [f.passage, f.bibles, other] : [], () => m.hits
    ? html`<h1 class="bi-title"><span class="rm-content">“${m.hits.words}”</span><span class="pill">${`${n} ${n === 1 ? 'verse' : 'verses'}`}</span><span class="sp"></span>${again}</h1>`
    : f ? html`<h1 class="bi-title"><span class="rm-content">${f.passage}</span><span class="pill rm-content">${f.bibles.map(b => String(b).toUpperCase()).join(' + ')}</span><span class="sp"></span>${again}</h1>` : '');
}
function brBody(m, f) {
  const held = pointerHeld && pointerEl && $('brBody').contains(pointerEl), up = phBUp(), rose = !!up && up !== brNow.up; if (!held || m.hits) brNow.up = up;
  if (m.hits || !f) brNow.refs = null;      // something else stands here: the verses that come after it are new under a pointer, the same ones too
  if (m.hits) { const mixed = m.hits.verses.some(v => v.bible !== m.hits.verses[0].bible);
    return phBPart('brBody', ['hits', m.hits], () => { brNow.drawn = null; return html`${m.hits.verses.map((v, k) => html`<div class="bi-hit"><button class="verse" data-a="phBHit:${k}"><span class="v">${v.verse}${mixed ? html` ${v.bible}` : ''}</span><span class="t">${v.words}</span></button></div>`)}`; }); }
  // The verse under a finger is never drawn anew between its press and its click, or the click would be lost: drawn when it is let go
  if (held) { renderWaiting = true; return; }
  if (!f) return phBPart('brBody', ['none', brOneClick()], () => html`<p class="br-say">Type a book, a chapter and a verse in any of the app’s languages, such as John 3:16 or Johannes 3,16. The verses come in the translations chosen at the computer.</p>
    <p class="br-say">${brOneClick() ? 'Click a verse to put it on screen. Space and the arrows go on through the chapter.' : 'Click a verse to pick it; click it again to put it on screen. Space and the arrows go on through the chapter.'} <span>Enter puts up the verse with the ring; Space does too while nothing is on screen.</span></p>`);
  const rows = brRows(), ring = phBRing() ? rows.findIndex(r => r.on) : -1, live = sl => !!up && brSame({ group: '', words: up }, { group: '', words: sl.words }), slides = B().view === 'slides';
  const refs = `${slides}|${rows.map(r => brRef(r, r)).join('|')}`; if (refs !== brNow.refs) { brNow.refs = refs; brNow.relisted = Date.now(); }
  brNow.listed = rows; phBPart('brBody', [f.passage, rows, up, slides, ring], () => html`${slides ? html`<div class="grid">${rows.flatMap((row, at) => row.slides.map(sl => html`<button class="slide ${live(sl) ? 'live' : ''} ${row.on ? 'inrange' : ''} ${at === ring ? 'cued' : ''}" data-a="brVerse:${at}">${thumb(wordsSlideFrom({ words: sl.words, group: sl.group }), { kind: 'songs' })}<div class="strip"><span class="n">${row.label}</span><i class="dot"></i><span class="lbl rm-content">${sl.group}</span></div></button>`))}</div>`
      : rows.map((row, at) => { const lines = row.slides.map(sl => brWords(sl.words)), many = Math.max(...lines.map(l => l.length));
        return html`<button class="verse ${row.slides.some(live) ? 'live' : ''} ${row.on ? 'inrange' : ''} ${at === ring ? 'cued' : ''}" data-a="brVerse:${at}" aria-pressed="${row.on}"><span class="v">${row.label}</span><span class="t">${Array.from({ length: many }, (_, n) => { const says = lines.map(l => l[n] || '').filter(Boolean).join(' '); return n ? html`<i>${says}</i>` : says; })}</span></button>`; })}`);
  if (slides) fitAll($('brBody'));
  if (rose) requestAnimationFrame(() => requestAnimationFrame(brClear));      // after the passage below is brought into view
  // The passage is brought into view when it is another, or the chapter has come round it; a verse picked in the chapter on view stays where it was clicked
  const at = `${f.passage}|${slides}|${rows.length}`, was = brNow.drawn; if (at === was) return; brNow.drawn = at;
  const near = was && was.endsWith(`|${slides}|${rows.length}`); requestAnimationFrame(() => { const el = $('brBody') && $('brBody').querySelector('.inrange'); if (el) brScrolls(() => el.scrollIntoView({ block: near ? 'nearest' : 'center' })); });
}
// A verse that has just gone up is brought into view: down from under what stays at the top, or up clear of the fade at the foot, just so
// far and no further, and never so far up that its first line goes under the top. The page isn't moved while the operator scrolls it: a scroll that comes with a wheel or a finger, or
// runs on from one. Those the page makes itself, or the browser as something above grows, aren't theirs. (The phone's list of verses is watched too, for brPress.)
for (const how of ['wheel', 'touchmove', 'scroll']) document.addEventListener(how, e => { if (!(e.target instanceof Element) || !e.target.closest('#slides, #phBible')) return;
  const now = Date.now(); if (how !== 'scroll') brNow.turned = now; else if (now - Math.max(brNow.turned, brNow.scrolled) < 200) brNow.scrolled = now; }, { capture: true, passive: true });
// A scroll the page makes itself brings other verses under a pointer, as drawing others does (relisted), when it really moves them
const brScrolls = f => { const box = $('slides'), was = box.scrollTop; f(); if (Math.abs(box.scrollTop - was) > 1) brNow.relisted = Date.now(); };
function brClear() {
  const box = $('slides'), top = box && box.querySelector('.bn-top'), el = box && box.querySelector('#brBody .live'); if (!el || !top || pointerHeld || Date.now() - brNow.scrolled < 400) return;
  const r = el.getBoundingClientRect(), head = r.top - top.getBoundingClientRect().bottom - 8, foot = r.bottom - box.getBoundingClientRect().bottom + 44;
  if (head < 0 || foot > 0) brScrolls(() => { box.scrollTop += head < 0 ? head : Math.min(head, foot); });
}
// Left: the books, the passage's chapters and verses, as keys or as lists; or the passages that were on screen
function brLeft() {
  const f = phBR().found, side = B().side, lists = DOC.settings.bibleBooks === 'lists', p = f && brPlace(f.passage), at = p && brBook(p.book), lang = at ? at.lang : UI.lang, rows = p ? brRows() : [], box = $('left');
  if (side === 'history') brHistory();
  const sig = JSON.stringify([side, lists, lang, at, p && p.chapter, rows.map(r => [r.label, r.on]), side === 'history' && [brNow.hist, brNow.histWhy]]);
  if ($('brSide') && box.brSaid === sig) return;
  const kept = $('brSide') ? box.scrollTop : 0; box.brSaid = sig;
  const tabs = html`<div class="bi-side" id="brSide">${seg([['books', 'Books'], ['history', 'History']], side, 'brSide')}<button class="btn sm" data-a="bibleLists">Hide</button></div>`;
  if (side === 'history') { put('left', tabs, html`<div class="sect">${brNow.histWhy ? html`<div class="sh-none">${brNow.histWhy}</div>` : !brNow.hist ? '' : brNow.hist.length ? brNow.hist.map((h, n) => html`<button class="rowbtn" data-a="brHist:${n}"><span class="t rm-content">${h.passage}</span><span class="meta mono rm-content">${brWhen(h.at)}</span></button>`) : html`<div class="sh-none">Passages that were on screen are listed here, newest first.</div>`}</div>`); box.scrollTop = kept; return; }
  const pick = html`<span class="sp"></span>${seg([['keypad', 'Keys'], ['lists', 'Lists']], lists ? 'lists' : 'keypad', 'brBooks')}`, names = brNames(lang), nums = at ? Array.from({ length: BOOKS[at.n].chapters }, (_, n) => n + 1) : [];
  if (lists) {
    const row = (cls, a, text, on) => html`<button class="bkl-row has ${cls} ${on ? 'on' : ''}" data-a="${a}">${String(text)}</button>`;
    put('left', tabs, html`<div class="sect bkl"><div class="sect-h"><span class="cap">Book</span>${pick}</div>
      <div class="bkl-lists"><div class="bkl-col bkl-books">${names.map((name, n) => [n === 0 ? html`<span class="bkl-h">Old Testament</span>` : n === 39 ? html`<span class="bkl-h new">New Testament</span>` : '', row('rm-content', `brBook:${lang},${n}`, name, at && n === at.n)])}</div>
        <div class="bkl-nums"><span class="bkl-h">Ch</span><div class="bkl-col">${nums.map(c => row('num', `brChapter:${c}`, c, c === p.chapter))}</div></div>
        <div class="bkl-nums"><span class="bkl-h">Verse</span><div class="bkl-col">${rows.map((r, k) => row('num', `brPick:${k}`, r.label, r.on))}</div></div></div></div>`);
    for (const col of box.querySelectorAll('.bkl-col')) { const on = col.querySelector('.on'); if (on) col.scrollTop = Math.max(0, on.offsetTop - col.clientHeight / 2 + on.offsetHeight / 2); }
    return; }
  put('left', tabs, html`<div class="sect"><div class="sect-h"><span class="cap">Book</span>${pick}</div><div class="bookgrid">${BOOKS.map((b, n) => html`${n === 39 ? html`<i class="gap"></i>` : ''}<button class="bk has rm-content ${at && n === at.n ? 'on' : ''}" data-a="brBook:${lang},${n}" title="${names[n]}" aria-label="${names[n]}">${brKeyOf(n, lang)}</button>`)}</div></div>
    ${at ? html`<div class="sect"><div class="sect-h"><span class="cap"><span class="rm-content">${names[at.n]}</span> · <span>chapter</span></span></div><div class="chgrid">${nums.map(c => html`<button class="bk has ${c === p.chapter ? 'on' : ''}" data-a="brChapter:${c}">${c}</button>`)}</div></div>` : ''}
    ${rows.length ? html`<div class="sect br-verses"><div class="sect-h"><span class="cap"><span>Verse</span> <span class="bi-tip">· ⇧ for a passage</span></span></div><div class="chgrid">${rows.map((r, k) => html`<button class="bk has ${r.on ? 'on' : ''}" data-a="brPick:${k}">${r.label}</button>`)}</div></div>` : ''}`);
  box.scrollTop = kept;
}

/* ───────── its keys ───────── */
A.brSide = ([side]) => { B().side = side; brNow.histFor = null; brLeft(); };      // opening the history reads it again
A.brBooks = ([as]) => { DOC.settings.bibleBooks = as; brLeft(); };
A.brBook = ([lang, n]) => phBAsk(`${brNames(lang)[+n]} 1`);
A.brChapter = ([c]) => { const p = phBR().found && brPlace(phBR().found.passage); if (p) phBAsk(`${p.book} ${c}`); };
// A verse is looked up, for the mark Show sends; with Shift, the passage from the one open to it
A.brPick = ([n], el, ev) => { const rows = brRows(), k = +n; if (!rows[k]) return;
  const at = rows.findIndex(r => r.on), shift = !!(ev && ev.shiftKey) && at >= 0, ref = brRef(rows[shift ? Math.min(at, k) : k], rows[shift ? Math.max(at, k) : k]); phBAsk(ref); brNow.asked = ref; };
// What a press was, for a click that changes the screens: begun on the verse, not dragged, not held longer than the app takes for a
// click, no menu open over the page (the click closes that), and not the one that brought the window to the front.
// A finger or a pen wobbles more than a mouse, so it has more room (still, touch: pixels).
// A finger put down on a list that still runs on from a swipe stops it, and one that scrolls it even a little is reading: neither shows a verse (stops, run: ms).
const brPress = { on: null, at: 0, x: 0, y: 0, still: 6, moved: false, away: false, stops: false, front: -1e6 }, BR_CLICK = { within: 500, held: 800, still: 6, touch: 16, front: 300, run: 150 }, brFar = e => Math.hypot(e.clientX - brPress.x, e.clientY - brPress.y) > brPress.still;
window.addEventListener('blur', () => { brPress.away = true; }); window.addEventListener('focus', () => { brPress.away = false; brPress.front = Date.now(); });
document.addEventListener('pointerdown', e => { const now = Date.now(), bare = !brPress.away && now - brPress.front >= BR_CLICK.front && e.button === 0 && !state.menu && !state.sheet && !state.notesOpen && $('found').hidden, finger = e.pointerType === 'touch' || e.pointerType === 'pen';
  Object.assign(brPress, { on: bare && e.target.closest ? e.target.closest('#brBody [data-a], #phBMid [data-a^="phBTap:"]') : null, at: now, x: e.clientX, y: e.clientY, still: finger ? BR_CLICK.touch : BR_CLICK.still, moved: false, stops: finger && now - brNow.scrolled < BR_CLICK.run }); }, true);
document.addEventListener('pointermove', e => { if (brPress.on && brFar(e)) brPress.moved = true; }, true);
const brPlain = (el, ev) => { const p = brPress, on = p.on; p.on = null;      // one press, one click
  return !!ev && !!on && on === el && !p.moved && !p.stops && !(p.still === BR_CLICK.touch && brNow.scrolled > p.at) && !brFar(ev) && Date.now() - p.at <= BR_CLICK.held && !(ev.shiftKey || ev.metaKey || ev.ctrlKey || ev.altKey) && (window.getSelection() || { isCollapsed: true }).isCollapsed; };
// A plain click on a verse. One click: it goes up. A double-click (or not told which): the first click rings it, and the next on the same
// verse puts it up, for as long as nothing else has been looked up (two_clicks_do, in key_table.rs); a verse ringed as it was found hasn't
// been clicked yet. The verse on the screens is no exception: shown again, it changes nothing, or comes back from under announcements. The second
// click of a double-click never lands on what the first one did: where that put a verse up, it does nothing.
A.brVerse = ([n], el, ev) => {
  const rows = brRows(), row = rows[+n], at = Date.now(), m = phBR(), before = brNow.clicked, showed = brNow.showed, plain = brPlain(el, ev); brNow.clicked = brNow.showed = null; if (!row) return;
  // What was read under the pointer, not what has come in its place: another passage's answer, or its chapter, isn't drawn while a verse is pressed (brBody)
  const read = (brNow.listed || [])[+n]; if (!read || brRef(read, read) !== brRef(row, row) || brReads(read.slides) !== brReads(row.slides)) return;
  if (!plain || (brPress.at >= brNow.relisted && brPress.at - brNow.relisted < BR_RELISTED)) return A.brPick([n], el, ev);      // or a list drawn just before the press: the finger was on its way to what stood there
  if (showed && at - showed.at <= BR_CLICK.within && Math.hypot(ev.clientX - showed.x, ev.clientY - showed.y) <= brPress.still) return;
  const ref = brRef(row, row), again = before === ref && (m.want ? m.want.ref === ref : phBRing() && m.found.ref === ref);
  if (brOneClick() || again) { brNow.showed = { at, x: ev.clientX, y: ev.clientY }; return brShow(row, ref, at); }
  phBAsk(ref); brNow.clicked = brNow.asked = ref;
};
// The verse clicked goes up by the mark of its own look-up, and only when that brings the words that were clicked. Read otherwise by
// now, it is shown here to be read, and has its ring a moment later.
const BR_RELISTED = 500;
const BR_CHANGED = 'The Bible page at the computer has changed, so nothing was put on screen. Check the passage, then show it again.';
// The app may have cut a long verse into slides since (it measures a chapter while it is first read): its words are the same when each
// line, a translation's, reads on from slide to slide as the whole one does, in the same order. Spaces aren't counted: a cut takes one.
const brReads = slides => { const said = slides.map(sl => brWords(sl.words)); return said.length && said.every(l => l.length === said[0].length) ? said[0].map((_, n) => said.map(l => l[n]).join('').replace(/\s+/g, '')).join(' / ') : null; };
const brAsRead = (f, row) => { const now = brReads(f.slides); return now !== null && now === brReads(row.slides) && f.slides.every(sl => sl.group === row.group); };
function brShow(row, ref, at) {
  const m = phBR(); if (phBReady() && m.found.ref === ref && brAsRead(m.found, row)) return phBPut(null, at);
  const settle = phBHold();      // a Next pressed from here on waits
  phBAsk(ref, '', false, found => { const here = found && state.mode === 'bible' && phBTyped() === m.found.passage;
    if (here && brAsRead(m.found, row)) return phBPut(settle, at);
    settle({ ok: false }); if (here) { phBNew(m, BR_CHANGED); phBRedraw(); } });
}
// What is typed: a book's name alone opens its first chapter, a name with a number is a reference, and anything else is words to find
function brLook(text) {
  const named = ['en', 'ru', 'uk', 'de', 'es'].some(lang => [...brNames(lang), ...BR_PSALM[lang]].some(name => name.toLowerCase() === text.toLowerCase()));
  phBAsk(named ? `${text} 1` : text, '', !named && !FIND_REF.exec(text));
}
A.phBHit = ([n]) => { const h = phBR().hits, v = h && h.verses[+n]; if (v) phBAsk(v.verse); };
// The history: read when it is opened, and again when another passage goes on screen while it is open
function brHistory() {
  const on = (REMOTE.parts.live || {}).live, now = on && on.kind === 'passage' ? `${on.song}|${on.slide}` : ''; if (brNow.histFor === now || REMOTE.status !== 'on') return; brNow.histFor = now;
  remoteSend(['bible', 'history'], true).then(r => { const list = r.ok && Array.isArray(r.data) ? r.data.filter(h => h && typeof h.passage === 'string') : null;
    brNow.histWhy = list ? '' : r.text || 'SoftPresenter said no.'; if (list) brNow.hist = list; if (state.mode === 'bible') brLeft(); });
}
A.brHist = ([n]) => { const h = (brNow.hist || [])[+n]; if (h) phBAsk(h.passage); };
// When it was on screen, by the computer's clock ("2026-11-19T10:42:05"): the time today, the day before that
const brWhen = at => { const m = /^(\d{4})-(\d\d)-(\d\d)T(\d\d:\d\d)/.exec(String(at)), d = new Date(serverNow()); if (!m) return '';
  return +m[1] === d.getFullYear() && +m[2] === d.getMonth() + 1 && +m[3] === d.getDate() ? m[4] : new Date(+m[1], m[2] - 1, +m[3]).toLocaleDateString(UI.lang, { day: 'numeric', month: 'short' }); };
// Into a playlist, as every change goes (remoteChange), and named as every playlist is (remoteList). The command takes no mark, so
// what the words name now is asked once more just before: if it is another passage than the one read here, that one is shown and
// nothing is added. What was added is said in the app's own words.
const BR_OTHERWISE = 'This passage reads differently now, so it wasn’t added. Check it, then add it again.';
A.brAdd = async ([id]) => {
  const m = phBR(), f = m.found, pl = id ? byId(DOC.playlists, id) : frontPl(); if (!phBReady() || brNow.adding || !pl) return;
  brNow.adding = true;
  try { const now = await remoteSend(['bible', 'text', f.ref], true);
    if (!now.ok) return refuse(now.text || 'SoftPresenter said no.');
    if (!now.data || now.data.mark !== f.mark) { if (m.found === f && phBReady()) phBAsk(f.ref, BR_OTHERWISE); return; }
    const l = remoteList(pl.id); await remoteChangeSaid(['playlist', 'passage', f.ref, ...(pl.front ? [] : ['in', l.name, ...l.rev])], [pl.front ? 'playlist' : 'playlists']);
  } finally { brNow.adding = false; }
};
M.brAdd = () => phBReady() ? DOC.playlists.map(p => ({ t: `Add to Playlist “${p.name}”`, f: () => A.brAdd([p.id]) })) : [];

/* ───────── which page the Bible opens on ───────── */
// A narrow window and a phone have the phone's Bible page, a wide one this one; a window made narrow or wide goes on in the other with the same passage and back (PH_NARROW, in main.js).
remoteWrapA('mode', (orig, [m]) => m === 'bible' && phApp() ? A.phBible() : orig([m]));
remoteWrap('render', orig => { const phone = state.mode === 'bible' && phApp(); if (phone) state.mode = 'show'; orig(); if (phone) A.phBible(); });
