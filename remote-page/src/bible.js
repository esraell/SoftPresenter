// Bible: look a passage up, read the chapter, tap a verse to show it. Up to four translations on a slide.
'use strict';

VIEWS.bible = { left: renderBibleLeft, centre: renderBibleCentre };
const B = () => state.bible;
const hasText = (book, ch) => !!(BIBLE_DATA.text.kjv[book] && BIBLE_DATA.text.kjv[book][ch]);
const bookByName = n => BOOKS.find(b => b.name === n);
// What language the operator reads the Bible page in: book names, the reference field, the page's verse text, the find list's
// Bible rows. Auto: the language typed, else the last one typed, else the computer's; only languages with a Bible in use.
// It never changes the slides on screen; those follow the translations line.
const LANG_NAMES = { en: 'English', de: 'Deutsch', ru: 'Русский', uk: 'Українська' }, LANG_CODES = { en: 'EN', de: 'DE', ru: 'RU', uk: 'UK' };
const bibleLang = id => (BIBLE_DATA.bibles[id] || {}).lang;
const langsInUse = () => [...new Set(B().rows.filter(x => BIBLE_DATA.text[x.bible]).map(x => bibleLang(x.bible)))];
const bibleIn = lang => (B().rows.find(x => BIBLE_DATA.text[x.bible] && bibleLang(x.bible) === lang) || {}).bible;
const langOfText = t => /[іїєґ]/i.test(t) ? 'uk' : /[а-яё]/i.test(t) ? 'ru' : /[a-z]/i.test(t) ? 'en' : null;
function noteTyped(t) { const l = langOfText(t || ''); if (l) B().typedLang = l; }
function readLang(hint) {
  const use = langsInUse(), set = DOC.settings.bibleLang || 'auto';
  if (set !== 'auto' && use.includes(set)) return set;
  return [langOfText(hint || ''), B().typedLang, (navigator.language || 'en').slice(0, 2)].find(l => l && use.includes(l)) || use[0] || 'en';
}
const bookNameIn = (name, lang) => lang === 'ru' ? BOOK_NAMES_RU[name] || name : name;
const chapterTitle = (r, lang) => `${bookNameIn(r.book, lang)} ${lang === 'ru' && r.book === 'Psalm' ? r.chapter - 1 : r.chapter}`;
M.bibleLang = () => { const use = langsInUse(), set = DOC.settings.bibleLang || 'auto';
  return [{ head: 'Read the Bible page in' }, { t: `Auto · ${LANG_NAMES[readLang()]}`, on: set === 'auto', f: () => A.bibleLangSet(['auto']) },
    ...['en', 'ru', 'uk'].map(l => ({ t: LANG_NAMES[l] + (use.includes(l) ? '' : ' · no Bible in use'), on: set === l, dim: !use.includes(l), f: () => use.includes(l) && A.bibleLangSet([l]) })), { sep: true }, { t: 'The slides on screen keep the translations line', dim: true, f: () => {} }]; };
A.bibleLangSet = ([l]) => { DOC.settings.bibleLang = l; render(); };
A.bibleBooks = ([v]) => { DOC.settings.bibleBooks = v; renderBibleLeft(); };
const allBibles = () => [...Object.entries(BIBLE_DATA.bibles).map(([id, b]) => ({ id, ...b, text: true })), ...B().installed.map(n => ({ id: 'dl-' + n, name: n, short: n.split(' ').map(w => w[0]).join('').slice(0, 4).toUpperCase(), text: false }))];

// "jn 3 16", "John 3:16-18", "Psalm 23", "Пс 22:1-3", "Ів 3:16"
function parseRef(text) {
  const m = /^\s*((?:[1-3]\s*)?\p{L}{2,})\.?\s*(\d+)?(?:\s*[:.,\s]\s*(\d+)(?:\s*[-–]\s*(\d+))?)?\s*$/u.exec(text || '');
  if (!m) return null;
  const typed = m[1].toLowerCase().replace(/\s+/g, ' ');
  let name = BOOK_ALIASES[typed], shift = 0;
  if (name && name.endsWith('*')) { name = name.slice(0, -1); shift = 1; }       // a Russian Psalm number is one less
  if (!name) { const b = BOOKS.find(x => x.name.toLowerCase().startsWith(typed)) || BOOKS.find(x => x.code.toLowerCase() === typed); if (!b) return null; name = b.name; }
  const book = bookByName(name), chapter = m[2] ? +m[2] + shift : (Object.keys(BIBLE_DATA.text.kjv[name] || {})[0] | 0) || 1;
  if (!hasText(name, chapter)) return { missing: true, book: name, chapter };
  const vs = chapterVerses(name, chapter), from = m[3] ? +m[3] : vs[0], to = m[4] ? +m[4] : (m[3] ? from : vs[vs.length - 1]);
  if (!vs.includes(from)) return { missing: true, book: name, chapter };
  return { book: name, chapter, from, to: Math.min(to, vs[vs.length - 1]), code: book.code };
}
const bookHints = text => { const m = /^\s*((?:[1-3]\s*)?\p{L}+)\s*$/u.exec(text || ''); if (!m) return []; const t = m[1].toLowerCase(); return BOOKS.filter(b => b.name.toLowerCase().startsWith(t)).slice(0, 6); };

function lookUp(ref, quiet) {
  const b = B(), same = b.ref.book === ref.book && b.ref.chapter === ref.chapter;
  // the verse on screen stays there, and Space keeps reading on through its chapter, while the new one is looked at
  if (!same && state.live && state.live.deck === 'bible') { state.heldBible = { ...bibleDeck(), key: 'bible-held', ref: { ...b.ref } }; state.live = { ...state.live, deck: 'bible-held' }; }
  b.ref = { book: ref.book, chapter: ref.chapter, from: ref.from, to: ref.to };
  if (!quiet) {      // the passage's first verse is cued, nothing goes on screen, and the keys come back to the window
    const d = bibleDeck(), at = b.opts.per === 'verse' ? Math.max(0, d.slides.findIndex(sl => sl.v === ref.from)) : 0;
    state.mode = 'bible'; setCue('bible', at); if (document.activeElement && document.activeElement !== document.body) document.activeElement.blur();
    render(); const el = document.querySelector('.cued') || document.querySelector('.inrange'); if (el) el.scrollIntoView({ block: 'center' });
  }
}
function noteHistory() {
  const d = bibleDeck(), sl = d.slides[state.live.s], r = B().ref, per = B().opts.per === 'verse';
  const ref = per ? { ...r, from: sl.v, to: sl.v } : { ...r }, title = refTitle(ref);
  B().history = [{ ref, title, at: Date.now() }, ...B().history.filter(h => h.title !== title)].slice(0, 100);
}

/* ───────── left: books, chapters and verses as keys; or the history ───────── */
function renderBibleLeft() {
  const b = B(), r = b.ref, book = bookByName(r.book);
  const tabs = html`<div class="bi-side">${seg([['books', 'Books'], ['history', 'History']], b.side, 'bibleSide')}<button class="btn sm" data-a="bibleLists" title="Put the lists away">Hide</button></div>`;
  if (b.side === 'history') {
    put('left', tabs, html`<div class="sect">${b.history.length ? b.history.map((h, n) => html`<button class="rowbtn" data-a="bibleHist:${n}"><span class="t">${h.title}</span><span class="meta mono">${new Date(h.at).toLocaleTimeString('en-GB').slice(0, 5)}</span></button>`) : html`<div class="sh-none">Passages that were on screen are listed here, newest first.</div>`}
      ${b.history.length ? html`<button class="btn sh-add" data-a="bibleHistClear" style="margin-top:10px">Clear history</button>` : ''}</div>`);
    return;
  }
  const lang = readLang(), ru = lang === 'ru', lists = DOC.settings.bibleBooks === 'lists';
  const pick = html`<span class="sp"></span>${seg(state.bibleNew ? [['keypad', 'Keys'], ['lists', 'Lists']] : [['keypad', I.grid], ['lists', I.list]], lists ? 'lists' : 'keypad', 'bibleBooks')}`;
  if (lists) {       // the app's scrolling lists (bible_page.rs `lists`): book, chapter and verse side by side, each scrolling on its own
    const row = (cls, a, text, on, has = true, title = '') => html`<button class="bkl-row ${cls} ${on ? 'on' : ''} ${has ? 'has' : ''}" data-a="${a}" ${{ title: title || null }}>${String(text)}</button>`;
    const bl = BOOKS.map((x, n) => { const name = ru ? RU_FULL[n] : x.name; return [n === 0 ? html`<span class="bkl-h">Old Testament</span>` : n === 39 ? html`<span class="bkl-h new">New Testament</span>` : '', row('', `bibleBook:${x.code}`, name, x.name === r.book, !!BIBLE_DATA.text.kjv[x.name], name)]; });
    const cl = Array.from({ length: book.chapters }, (_, n) => n + 1).map(c => row('num', `bibleChapter:${c}`, ru && r.book === 'Psalm' ? c - 1 || c : c, c === r.chapter, true, 'Open this chapter.'));
    const vl = chapterVerses(r.book, r.chapter).map(v => row('num', `bibleVerse:${v}`, v, v >= r.from && v <= r.to, true, 'Click to pick. Double-click to put it on screen. Shift-click another for a passage.'));
    put('left', tabs, html`<div class="sect bkl"><div class="sect-h"><span class="cap">Book</span>${pick}</div>
      <div class="bkl-lists"><div class="bkl-col bkl-books">${bl}</div><div class="bkl-nums"><span class="bkl-h">Ch</span><div class="bkl-col">${cl}</div></div><div class="bkl-nums"><span class="bkl-h">Verse</span><div class="bkl-col">${vl}</div></div></div></div>`);
    for (const col of document.querySelectorAll('.bkl-col')) { const on = col.querySelector('.on'); if (on) col.scrollTop = Math.round((on.offsetTop - col.clientHeight / 2 + on.offsetHeight / 2) / 29) * 29; }      // each list opens on its chosen row, a whole row at its top
    return;
  }
  const books = BOOKS.map((x, n) => html`${n === 39 ? html`<i class="gap"></i>` : ''}<button class="bk ${BIBLE_DATA.text.kjv[x.name] ? 'has' : ''} ${x.name === r.book ? 'on' : ''}" data-a="bibleBook:${x.code}" title="${ru ? RU_FULL[n] : x.name}">${ru ? RU_SHORT[n] : x.code[0] + x.code.slice(1).toLowerCase()}</button>`);
  const chapters = Array.from({ length: book.chapters }, (_, n) => n + 1).map(c => html`<button class="bk ${hasText(r.book, c) ? 'has' : ''} ${c === r.chapter ? 'on' : ''}" data-a="bibleChapter:${c}">${ru && r.book === 'Psalm' ? c - 1 || c : c}</button>`);      // numbered in the language read, like the title and the lists, so the lit key and the title agree
  const verses = chapterVerses(r.book, r.chapter).map(v => html`<button class="bk has ${v >= r.from && v <= r.to ? 'on' : ''}" data-a="bibleVerse:${v}">${v}</button>`);
  put('left', tabs, html`<div class="sect"><div class="sect-h"><span class="cap">Book</span>${pick}</div><div class="bookgrid">${books}</div></div>
    <div class="sect"><div class="sect-h"><span class="cap">${bookNameIn(r.book, lang)} · chapter</span></div><div class="chgrid">${chapters}</div></div>
    <div class="sect" style="padding-bottom:14px"><div class="sect-h"><span class="cap" title="Click a verse; Shift-click another to take the passage between them">Verse <span class="bi-tip">· ⇧ for a passage</span></span></div><div class="chgrid">${verses}</div></div>`);
}
A.bibleSide = ([s]) => { B().side = s; renderBibleLeft(); };
A.bibleLists = () => { B().lists = !B().lists; render(); };
A.bibleBook = ([code]) => { const b = BOOKS.find(x => x.code === code), r = parseRef(b.name); return r && !r.missing ? lookUp(r) : refuse(`This sample only has ${BIBLE_SAMPLE}`); };
A.bibleChapter = ([c]) => { const r = parseRef(`${B().ref.book} ${c}`); return r && !r.missing ? lookUp(r) : refuse(`This sample only has ${BIBLE_SAMPLE}`); };
A.bibleVerse = ([v], el, ev) => { const r = B().ref; v = +v; lookUp(ev && ev.shiftKey ? { ...r, from: Math.min(r.from, v), to: Math.max(r.from, v) } : { ...r, from: v, to: v });
  if (ev && ev.detail === 2 && !ev.shiftKey && state.cue && state.cue.deck === 'bible') A.go(['bible', String(state.cue.s)]); };      // the second click of a double-click puts the verse on screen, as in the app
A.bibleHist = ([n]) => lookUp(B().history[+n].ref);
A.bibleHistClear = () => { B().history = []; renderBibleLeft(); };

/* ───────── middle ───────── */
function renderBibleCentre() {
  const b = B(), r = b.ref, rows = b.rows;
  $('media').hidden = false; $('foot').hidden = true; if (state.bibleNew) renderMediaStrip();
  $('slides').className = 'reader';
  const short = id => id === 'none' ? 'None' : (allBibles().find(x => x.id === id) || { short: '?' }).short;
  const table = b.fold ? html`<div class="bi-tr"><span class="cap">Translations</span>${rows.map(x => html`<span class="pill" title="Verse in ${x.verse}, reference in ${x.ref}">${short(x.bible)}</span>`)}<button class="btn sm" data-a="bibleFold">Change</button></div>`
    : html`<div class="bi-rows">${rows.map((x, n) => html`<div class="bi-row"><select class="sel" data-c="bibleRow:${n},bible" aria-label="Bible">${options([...allBibles().map(q => [q.id, q.name + (q.text ? '' : ' (no sample text)')]), ['none', 'None']], x.bible)}</select>
        <span class="cap">Verse in</span><select class="sel" data-c="bibleRow:${n},verse">${options([['verse1', 'Verse 1 box'], ['verse2', 'Verse 2 box']], x.verse)}</select>
        <span class="cap">Reference in</span><select class="sel" data-c="bibleRow:${n},ref">${options([['ref1', 'Reference 1 box'], ['ref2', 'Reference 2 box'], ['none', 'Nowhere']], x.ref)}</select>
        <button class="iconbtn" data-a="bibleRowDel:${n}" title="Take this translation off" ${{ disabled: rows.length === 1 }}>${I.x}</button></div>`)}
      <div class="bi-rowf">${rows.length < 4 ? html`<button class="btn sm" data-a="bibleRowAdd">${I.plus} Another translation</button>` : html`<span class="sub">Four is the most</span>`}<button class="btn sm" data-a="biblesSheet">Manage Bibles…</button><span class="sp"></span><button class="btn sm primary" data-a="bibleFold">Done</button></div></div>`;
  const pl = state.src.type === 'pl' ? playlist() : DOC.playlists[0];
  if (state.bibleNew && b.optsOpen && boInPlace()) { put('slides', bibleNewHead(pl), boPage()); fitAll($('boBody')); if (b.optsOpen === 'layout') blWire($('boBody')); return; }
  if (state.bibleNew) { put('slides', bibleNewHead(pl), html`<div id="bBody"></div>`); return renderBibleBody(); }
  put('slides', html`<div class="reader-h bi-head"><div class="bi-look"><input class="field" id="bRef" data-i="bref" placeholder="John 3:16-18 · Пс 22 · or words to search" value="${refTitle(r, bibleIn(readLang()))}" autocomplete="off" spellcheck="false"><div class="bi-hint" id="bHint" hidden></div></div>
      ${b.lists ? '' : html`<button class="btn" data-a="bibleLists" title="Bring the book, chapter and verse lists back">Books</button>`}<button class="btn sq" data-a="bibleGrow:-1" title="A verse longer at the start">‹</button><button class="btn sq" data-a="bibleGrow:1" title="A verse longer at the end">›</button>
      <span class="sp"></span><span class="bi-add"><button class="btn" data-a="bibleAdd:${pl.id}" title="Add ${refTitle(r)} to “${pl.name}”">${I.plus} Add</button><button class="btn sq" data-a="menu:bibleAdd" title="Add it to another playlist" aria-label="Another playlist">▾</button></span><i class="bi-div"></i>${seg([['page', 'Page'], ['slides', 'Slides']], b.view, 'bibleView')}<button class="btn bi-lang" data-a="menu:bibleLang" title="The language you read this page in: book names, the reference and the verse text. The slides on screen don’t change."><b>Аа</b>${keepWidthOf(DOC.settings.bibleLang && DOC.settings.bibleLang !== 'auto' ? LANG_CODES[readLang()] : 'Auto', ['Auto', ...Object.values(LANG_CODES)])}</button><button class="btn" data-a="bibleOptions">Options</button>
</div>
    ${table}<div id="bBody"></div>`);
  renderBibleBody();
}
function renderBibleBody(search) { drawBibleBody(search); const b = $('bBody'); if (b) fitAll(b);
  // the page and the slides open on the passage: on first sight, and when Page and Slides are switched (it opened at the chapter's top)
  const r = B().ref, key = `${B().view}|${r.book}|${r.chapter}|${r.from}|${state.mode}`; if (b && !search && state.bibleAt !== key) { state.bibleAt = key; requestAnimationFrame(() => { const el = b.querySelector('.cued') || b.querySelector('.inrange'); if (el) el.scrollIntoView({ block: 'center' }); }); } }
function drawBibleBody(search) {
  const b = B(), r = b.ref, d = bibleDeck(), lang = readLang(), avail = b.rows.filter(x => x.bible !== 'none' && BIBLE_DATA.text[x.bible]).sort((x, y) => (bibleLang(y.bible) === lang) - (bibleLang(x.bible) === lang)), first = avail[0], second = avail[1];      // the language read first
  const body = $('bBody'); if (!body) return;
  if (search) {
    const want = search.toLowerCase(), hits = [];
    const seen = new Set();       // every translation on the slide is searched
    for (const row of b.rows.filter(x => BIBLE_DATA.text[x.bible])) { const src = BIBLE_DATA.text[row.bible];
      for (const book in src) for (const ch in src[book]) for (const v in src[book][ch]) { const key = `${book} ${ch}:${v}`; if (hits.length < 30 && !seen.has(key) && src[book][ch][v].toLowerCase().includes(want)) { seen.add(key); hits.push({ book, ch: +ch, v: +v, text: src[book][ch][v] }); } } }
    put(body, html`<h1 class="bi-title">“${search}”<span class="pill">${hits.length} verse${hits.length === 1 ? '' : 's'}</span></h1>`, hits.length ? hits.map(h => html`<div class="bi-hit"><button class="verse" data-a="bibleOpen:${h.book},${h.ch},${h.v},${h.v}"><span class="v">${h.book} ${h.ch}:${h.v}</span><span class="t">${h.text}</span></button><button class="btn sm" data-a="bibleOpen:${h.book},${h.ch},1,999">Whole chapter</button></div>`) : html`<div class="note">No verse in the sample has those words.</div>`);
    return;
  }
  if (!first) { put(body, html`<div class="note">Choose a Bible that has text in this sample.</div>`); return; }
  const per = b.opts.per === 'verse', vs = chapterVerses(r.book, r.chapter);
  const pl = state.src.type === 'pl' ? playlist() : DOC.playlists[0];
  const title = html`<h1 class="bi-title">${per ? chapterTitle(r, lang) : refTitle(r, first.bible)}${state.bibleNew ? bnBibs() : html`<span class="pill">${BIBLE_DATA.bibles[first.bible].short}${second ? ' + ' + BIBLE_DATA.bibles[second.bible].short : ''}</span>`}</h1>`;
  const note = html`<div class="note">Click a verse to put it on screen; Space and the arrows move on through the chapter. This sample holds ${BIBLE_SAMPLE}.</div>`;
  requestAnimationFrame(() => { const h = document.querySelector('.bn-top') || document.querySelector('.bi-head'); if (h) body.style.setProperty('--bi-top', h.offsetHeight + 'px'); });      // the title stays put under the top bar
  if (b.view === 'slides') { put(body, title, html`<div class="grid">${d.slides.map((s, k) => html`<button class="slide ${isLive('bible', k) ? 'live' : ''} ${isCued('bible', k, k) ? 'cued' : ''} ${per && s.v >= r.from && s.v <= r.to ? 'inrange' : ''}" style="--g:var(--c-bible)" data-a="go:bible,${k}">${thumb(s, d.ctx)}<div class="strip"><span class="n">${two(k + 1)}</span><i class="dot"></i><span class="lbl">${s.group}</span></div></button>`)}</div>`, note); return; }
  // where the other Bible numbers this chapter differently (the Psalms, Russian against English), its line starts with its own reference
  const oNum = second && r.book === 'Psalm' && (bibleLang(second.bible) === 'ru') !== (bibleLang(first.bible) === 'ru');
  put(body, title, vs.map((v, k) => { const k2 = per ? k : 0, inr = v >= r.from && v <= r.to;
    return html`<button class="verse ${isLive('bible', k2) && (per || inr) ? 'live' : ''} ${(per ? isCued('bible', k, k) : inr && isCued('bible', 0, 0)) ? 'cued' : ''} ${inr ? 'inrange' : ''}" data-a="${per ? `go:bible,${k}` : inr ? 'go:bible,0' : state.bibleNew ? `bnShow:${v}` : `bibleVerse:${v}`}"><span class="v">${v}</span><span class="t">${bibleText(first.bible, r.book, r.chapter, v)}${second ? html`<i>${oNum ? html`<span class="v-oref">${refTitle({ book: r.book, chapter: r.chapter, from: v, to: v }, second.bible)}</span>` : ''}${bibleText(second.bible, r.book, r.chapter, v)}</i>` : ''}</span></button>`; }), note);
}
A.bibleOpen = ([book, ch, from, to]) => { const vs = chapterVerses(book, +ch); lookUp({ book, chapter: +ch, from: +from, to: Math.min(+to, vs[vs.length - 1]) }); };
A.bibleFold = () => { B().fold = !B().fold; render(); };
A.bibleView = ([v]) => { B().view = v; B().optsOpen = null; render(); };
A.bibleGrow = ([d]) => { const r = B().ref, vs = chapterVerses(r.book, r.chapter); if (+d < 0 && r.from > vs[0]) r.from--; if (+d > 0 && r.to < vs[vs.length - 1]) r.to++; render(); };
C.bibleRow = (v, [n, prop]) => { B().rows[+n][prop] = v; render(); };
A.bibleRowAdd = () => { const used = B().rows.map(r => r.bible), next = ['web', 'bsb', 'kjv', 'syn'].find(x => !used.includes(x)) || 'none'; B().rows.push({ bible: next, verse: 'verse2', ref: 'none' }); render(); };
A.bibleRowDel = ([n]) => { B().rows.splice(+n, 1); render(); };
const samePassage = (a, b) => a.book === b.book && a.chapter === b.chapter && a.from === b.from && a.to === b.to;
A.bibleAdd = ([plId]) => { const p = byId(DOC.playlists, plId), r = { ...B().ref };
  if (p.items.some(it => it.kind === 'passage' && samePassage(it.passage, r))) return refuse(`${refTitle(r)} is already in ${p.name}`);
  mutate(() => { p.items.push({ id: newId('it'), kind: 'passage', passage: r }); }); toast(`${refTitle(r)} added to ${p.name}`); };      // out of sight from the Bible page, so it says so
M.bibleAdd = () => { const front = state.src.type === 'pl' ? playlist() : DOC.playlists[0];
  return [...DOC.playlists.filter(p => p !== front).map(p => ({ t: `Add to “${p.name}”`, f: () => A.bibleAdd([p.id]) })), { sep: true },
    { t: 'New Playlist…', f: () => { const p = { id: newId('pl'), name: 'New Playlist', items: [{ id: newId('it'), kind: 'passage', passage: { ...B().ref } }] }; mutate(() => { DOC.playlists.push(p); state.src = { type: 'pl', id: p.id }; state.mode = 'show'; });
      renameAt('.plbtn > span', p.name, v => mutate(() => { p.name = v; }), 'Name the playlist'); } }]; };      // in front, in the Service view, its name ready to type

// The field follows what is typed a moment after typing stops; nothing goes on screen until a verse is clicked.
let brefTimer;
function typedRef(text) {
  { const pg = document.querySelector('#slides .bo-page');      // typing leaves Slide Options at once, the field and what was typed kept (the owner, 11 December: "so if they need to lockin realquick they can")
    if (pg) { B().optsOpen = null; state.bibleAt = null; const d = document.createElement('div'); d.id = 'bBody'; pg.replaceWith(d); const k = document.querySelector('.bn-moreb'); if (k) { k.classList.remove('onkey'); k.setAttribute('aria-pressed', 'false'); } renderBibleBody(); } }
  clearTimeout(brefTimer); noteTyped(text);
  const hint = $('bHint'), hints = bookHints(text), ref = parseRef(text);
  B().hint = hints;
  hint.hidden = !hints.length || (hints.length === 1 && hints[0].name.toLowerCase() === text.trim().toLowerCase());
  put(hint, hints.map((h, n) => html`<button data-a="bibleHint:${n}">${h.name}${BIBLE_DATA.text.kjv[h.name] ? '' : html` <i>not in this sample</i>`}</button>`));
  brefTimer = setTimeout(() => {
    if (ref && !ref.missing) { lookUp(ref, true); renderBibleLeft(); renderBibleBody(); }
    else if (ref && ref.missing) { const b = $('bBody'); if (b) put(b, html`<div class="note">This sample only has ${BIBLE_SAMPLE}.</div>`); }
    else if (text.trim().length >= 3 && !hints.length) renderBibleBody(text.trim());
  }, 250);
}
A.bibleHint = ([n]) => { const h = B().hint[+n], f = $('bRef'); f.value = h.name + ' '; f.focus(); typedRef(f.value); };

/* ───────── the Bible view, simpler (a proposal for the owner, 26 November: ?demo=biblenew) ─────────
   Everything that decides how a passage shows is in one strip under the reference, always on view, beside the slide as it
   will show: no Options window, no Change. The Bibles are an ordered list, the first on top; Swap trades the first two.
   A choice that can't apply is greyed and says why. One click on a verse always shows it. */
const BN_PLACE = ['On top', 'Below', 'Third', 'Fourth'];
const bnBox = n => ({ verse: n ? 'verse2' : 'verse1', ref: n ? 'ref2' : 'ref1' });
/* Slide Options as one window (the owner, 11 December: "maybe make it a popup? or something easier to navigate and quickly
   do what you need"). It was a menu with three more menus inside it. Now every choice is a key in plain sight, one click
   each, and the slides beside them change as a key is pressed. Nothing to confirm: Done only closes it. */
const BO_REF = [['every', 'Each verse', 'Each slide names its own verses: John 3:16, then John 3:17'], ['passage-every', 'Whole passage', 'Each slide names the whole passage: John 3:16-18'], ['last', 'Last slide', 'Only the last slide names the passage'], ['none', 'None', 'No reference on the slides']];
function boBody(page) { if (B().opts.per !== 'verse') A.boSet(['per', 'verse']);      // a slide is one verse here: the whole passage on one slide is no longer offered (the owner, 11 December)
  const b = B(), o = b.opts, r = b.ref, per = o.per === 'verse', none = o.refAt === 'none', sl = passageSlides(r), ctx = { kind: 'bible', theme: o.theme }, use = langsInUse(), set = DOC.settings.bibleLang || 'auto';
  const key = (on, act, t, hint, off) => html`<button class="bo-key ${on ? 'on' : ''}" data-a="${act}" aria-pressed="${!!on}" ${{ disabled: !!off, title: hint || null }}><i class="lamp"></i><b>${t}</b></button>`;
  // Two kinds of control, drawn apart (the owner, 11 December: a choice and an on/off key "look identical with slightly different
  // functions"). One of several: a joined strip, the chosen part raised, as Page | Slides is. On or off: a key of its own with a lamp.
  const strip = (list, now, act, label) => html`<div class="seg np-seg bo-seg" role="radiogroup" aria-label="${label}">${list.map(([v, t, h, off]) => html`<button class="${now === v ? 'on' : ''}" role="radio" aria-checked="${now === v}" data-a="${act}${v}" ${{ disabled: !!off, title: h || null }}>${t}</button>`)}</div>`;
  return html`<div class="bo-grid"><div class="bo-rows">
      <span class="cap">Reference</span>${strip(BO_REF, o.refAt, 'boSet:refAt,', 'Reference')}
      <span class="cap">Also show</span><div class="bo-keys two">${key(!!o.numbers, 'boFlip:numbers', 'Verse numbers', 'Put each verse’s number before its words')}${key(!!o.name && !none, 'boFlip:name', 'Bible’s name', none ? 'It follows the reference, which isn’t shown' : 'Put the Bible’s short name after the reference: John 3:16 KJV', none)}</div>
      <span class="cap">Theme</span><div class="bo-line"><select class="sel" data-c="boTheme" aria-label="Theme">${options(DOC.themes.map(t => [t.id, t.id === DOC.mainTheme ? `${t.name} (the main theme)` : t.name]), bnTheme().id)}</select><button class="bo-key plain" data-a="bnBoxes:back" title="Which of the theme’s layouts draws the slides, and which Bible goes in each box"><b>Layout…</b></button></div>
      <i class="bo-rule"></i><i class="bo-rule"></i>
      <span class="cap">Read the page in</span>${strip([['auto', 'Auto', `Follows what you type and the Bibles in use: ${LANG_NAMES[readLang()]} now`], ...['en', 'ru', 'uk'].map(l => [l, LANG_CODES[l], use.includes(l) ? LANG_NAMES[l] : `${LANG_NAMES[l]}: no Bible in use`, !use.includes(l)])], set, 'boLang:', 'Read the page in')}
    </div>
    ${page ? html`<div class="bo-all"><span class="cap">${refTitle(r)} · ${sl.length} ${sl.length === 1 ? 'slide' : 'slides'}, as they will show</span><div class="bo-slides">${sl.map(x => thumb(x, ctx))}</div></div>`
      : html`<div class="bo-prev"><span class="cap">${sl.length > 1 ? 'First slide' : 'The slide'}</span>${thumb(sl[0], ctx)}${sl.length > 1 ? html`<span class="cap">Last of ${sl.length}</span>${thumb(sl[sl.length - 1], ctx)}` : ''}<span class="bo-ref">${refTitle(r)}</span></div>`}</div>`; }
const boAgain = () => { bnAgain(); if (state.sheet && $('boBody')) { put('boBody', boBody()); fitAll($('boBody')); } };
/* In place of the popup (the owner, 11 December: "would it be better insted of the popup it would take over the slide/passages
   screen and use that to display and do the editing?"; a popup blocks the verses just the same). Slide Options and Theme and
   Layout draw where the page and the slides are, under the same top line, with every slide of the passage beside the keys.
   ?opts=popup keeps the windows, to compare. */
const boInPlace = () => !!state.bibleNew && !state.boPopup;
A.boClose = () => { B().optsOpen = null; state.bibleAt = null; render(); };
function boPage() { const lay = B().optsOpen === 'layout';
  return html`<div class="bo-page ${lay ? 'bo-lay' : ''}"><div class="bo-ph"><b>${lay ? 'Theme and Layout' : 'Slide Options'}</b><span class="sp"></span>${lay ? html`<button class="bo-key plain" data-a="bnEditTheme" title="Change the boxes themselves: their place, size, font and colour"><b>Edit This Layout…</b></button><button class="bo-key plain bo-done" data-a="bnOptions:open"><b>Back</b></button>`
      : html`<button class="bo-key plain bo-done" data-a="boClose" title="Back to the passage"><b>Done</b></button>`}</div>
    <div id="boBody">${lay ? blBody() : boBody(true)}</div></div>`; }
A.bnOptions = ([open] = []) => { if (boInPlace()) { const b = B(); b.optsOpen = b.optsOpen === 'options' && !open ? null : 'options'; state.bibleAt = null; return render(); }
  openSheet({ key: 'bo', title: 'Slide Options', wide: true, cls: 'dk-sheet bo-sheet', body: html`<div id="boBody">${boBody()}</div>`,
  buttons: [{ t: 'Done', primary: true }] }); };
A.boSet = ([k, v]) => { B().opts[k] = v; boAgain(); };
A.boFlip = ([k]) => { B().opts[k] = !B().opts[k]; boAgain(); };
A.boLang = ([l]) => { DOC.settings.bibleLang = l; render(); if (state.sheet && $('boBody')) put('boBody', boBody()); };
C.boTheme = v => { const o = B().opts; o.theme = v === DOC.mainTheme ? null : v; o.tpl = null; bnPlace(); boAgain(); };
function bibleNewHead(pl) {
  // Two calm lines (the owner, 26 November: no "how it shows", "its honestly a mess up there"). The first is for finding and
  // adding: the reference, a verse more at either end, Page or Slides, Add. The second is how it shows, with no box round it
  // and no captions: the Bibles in their order, one verse or the passage, the reference, verse numbers; the rest is in ⋯.
  const b = B(), r = b.ref, o = b.opts, rows = b.rows, per = o.per === 'verse';
  const refNames = per ? [['every', 'every slide'], ['passage-every', 'whole, each slide'], ['last', 'whole, at the end'], ['none', 'off']] : [['every', 'shown'], ['none', 'off']];
  const refNow = (refNames.find(c => c[0] === o.refAt) || refNames[0])[1];
  const bib = id => allBibles().find(q => q.id === id) || { short: 'None', name: 'None' };
  return html`<div class="bn-top"><div class="reader-h bi-head bn-head"><div class="bi-look"><input class="field" id="bRef" data-i="bref" placeholder="John 3:16-18 · Пс 22 · or words to search" value="${refTitle(r, bibleIn(readLang()))}" autocomplete="off" spellcheck="false"><div class="bi-hint" id="bHint" hidden></div></div>
      ${b.lists ? '' : html`<button class="btn" data-a="bibleLists" title="Bring the book, chapter and verse lists back">Books</button>`}
      ${seg([['page', 'Page'], ['slides', 'Slides']], b.view, 'bibleView')}<span class="sp"></span>
      <button class="btn bn-moreb ${b.optsOpen ? 'onkey' : ''}" data-a="bnOptions" aria-pressed="${!!b.optsOpen}" title="What each slide shows, the reference, verse numbers, the theme and layout, the page’s language, get Bibles">Slide Options</button>
      <button class="btn bn-addb" data-a="bibleAdd:${pl.id}" data-m="bibleAdd" title="Add ${refTitle(r)} to “${pl.name}”, to show again as it looks now. Right-click for another playlist">${I.plus} Add to Playlist</button></div></div>`;
}
// The Bibles on the slides, beside the passage's title (where the page already named them): the first is on top. A click on
// one chooses another or takes it off; ⇄ trades the two; + shows one more.
function bnBibs() { const rows = B().rows, bib = id => allBibles().find(q => q.id === id) || { short: 'None', name: 'None' };
  return html`<span class="bn-bibs">${rows.map((x, n) => html`${n === 1 ? html`<button class="bn-swap" data-a="bnSwap" title="Swap: ${bib(rows[1].bible).short} goes on top" aria-label="Swap the two Bibles">⇄ Swap</button>` : ''}<button class="bn-pick" data-a="menu:bnBible,${n}" title="${BN_PLACE[n]}: ${bib(x.bible).name}. Click to choose another, or take it off" aria-label="The Bible ${BN_PLACE[n].toLowerCase()}"><b>${bib(x.bible).short}</b><i class="chev">▾</i></button>`)}${rows.length < 4 ? html`<button class="bn-swap bn-addbib" data-a="menu:bnAdd" aria-haspopup="menu" title="Show another Bible beside ${rows.length > 1 ? 'these' : 'this one'}, or get more Bibles for this computer" aria-label="Add a Bible">${I.plus} Add Bible</button>` : html`<button class="bn-swap bn-addbib" data-a="biblesSheet" title="Download more Bibles for this computer">Get Bibles…</button>`}</span>`; }
// The reference's menu: where it goes, and whether the Bible's name follows it
M.bnRef = () => { const o = B().opts, per = o.per === 'verse', none = o.refAt === 'none';
  return [{ head: 'The reference' }, ...(per ? [['every', 'On every slide'], ['passage-every', 'The whole passage’s, on every slide'], ['last', 'The whole passage’s, on the last slide'], ['none', 'Not shown']] : [['every', 'Shown'], ['none', 'Not shown']])
      .map(([v, t]) => ({ t, on: o.refAt === v || (!per && v === 'every' && !none), f: () => { o.refAt = v; bnAgain(); } })), { sep: true },
    { t: `With the Bible’s name${none ? ' (the reference isn’t shown)' : ''}`, on: !!o.name && !none, dim: none, f: () => { if (!none) { o.name = !o.name; bnAgain(); } } }]; };
// Everything set once and left alone is in one menu at the end of the line (the owner: the reference, verse numbers, the
// template and its boxes "should be hidden away"): on the slides first, then the template, then the page and the Bibles.
M.bnMore = () => { const o = B().opts;
  return [{ head: 'On the slides' }, { t: 'Each Slide Shows', sub: [['verse', 'One Verse'], ['passage', 'The Whole Passage']].map(([v, t]) => ({ t, on: o.per === v, f: () => A.bnPer([v]) })) }, { t: 'Reference', sub: M.bnRef().filter(x => x && !x.head) }, { t: 'Verse Numbers', on: !!o.numbers, f: () => A.bnToggle(['numbers']) },
    { t: 'Theme and Layout…', f: () => A.bnBoxes() }, { sep: true }, { head: 'This page' }, { t: 'Read It In', sub: M.bibleLang().filter(x => x && x.t) }, { t: 'Get Bibles…', f: () => A.biblesSheet() }]; };
const bnAgain = () => { if (state.live && state.live.deck === 'bible') { state.live = null; state.on = null; } render(); };      // a look changed: what was on screen was the old look
A.bnToggle = ([k]) => { B().opts[k] = !B().opts[k]; bnAgain(); };
A.bnPer = ([v]) => { B().opts.per = v; if (v === 'passage' && !['every', 'none'].includes(B().opts.refAt)) B().opts.refAt = 'every'; bnAgain(); };
C.bnOpt = (v, [k]) => { B().opts[k] = v; bnAgain(); };
// A Bible's menu: every Bible on this computer by its full name; one in use elsewhere trades places with this one
M.bnBible = ([n]) => { const rows = B().rows, me = rows[+n];
  return [{ head: `The Bible ${BN_PLACE[+n].toLowerCase()}` }, ...allBibles().map(q => { const at = rows.findIndex(y => y.bible === q.id);
    return { t: `${q.short} · ${q.name}${at >= 0 && at !== +n ? ` (now ${BN_PLACE[at].toLowerCase()}: they swap)` : ''}`, on: q.id === me.bible, f: () => { if (at >= 0 && at !== +n) rows[at].bible = me.bible; me.bible = q.id; bnAgain(); } }; }),
    { sep: true }, rows.length > 1 && { t: `Take ${(allBibles().find(q => q.id === me.bible) || {}).short || 'It'} Off`, f: () => { rows.splice(+n, 1); bnAgain(); } }, { t: 'Get More Bibles…', f: () => A.biblesSheet() }]; };
A.bnSwap = () => { const r = B().rows; [r[0].bible, r[1].bible] = [r[1].bible, r[0].bible]; bnAgain(); };
/* Add Bible answers both things "add a Bible" can mean (the owner, 11 December: "how would people know that pressing on slide
   options you can add bibles?"): the Bibles on this computer not shown yet, one click to show one, and under them the way to
   get more. Getting Bibles is no longer inside Slide Options. */
M.bnAdd = () => { const rows = B().rows, used = rows.map(r => r.bible), free = allBibles().filter(q => !used.includes(q.id));
  return [{ head: 'Show another Bible' }, ...(free.length ? free.map(q => ({ t: `${q.short} · ${q.name}`, f: () => A.bnAdd([q.id]) })) : [{ t: 'Every Bible on this computer is shown', dim: true, f: () => {} }]),
    { sep: true }, { head: 'More Bibles' }, { t: 'Get More Bibles…', f: () => A.biblesSheet() }]; };
A.bnAdd = ([id]) => { const rows = B().rows; if (rows.length >= 4 || rows.some(r => r.bible === id)) return;
  rows.push({ bible: id, ...bnBox(rows.length) }); bnAgain(); };      // a Bible added shows at once: it has its boxes
// One click on a verse always shows it: in a whole passage, a verse outside it becomes the passage
A.bnShow = ([v]) => { const r = B().ref; lookUp({ ...r, from: +v, to: +v }); go('bible', 0); };
// Theme and Layout (the owner, 26 November: "a popup with the themes, the theme selected for it and linking bible verse and
// passage to objects in the theme and template they selected … simple yet effective"). Three things, left to right, each
// narrowing the next: the theme, its layouts for Bible slides, and the layout drawn with its boxes, each box saying what goes
// in it. Choosing for a box what another box has trades them. A change shows at once; there is nothing to save.
const bnTheme = () => byId(DOC.themes, B().opts.theme) || byId(DOC.themes, DOC.mainTheme);
const bnTpls = th => th.templates.filter(t => !t.version && (t.for === 'bible' || t.for === 'both'));
const bnTpl = () => { const th = bnTheme(), ts = bnTpls(th); return byId(th.templates, B().opts.tpl) || ts[0] || th.templates[0]; };
// Any theme fits (the owner, 26 November): every text box of the layout can take a verse or a reference, whatever it is called;
// the picture is the layout as it is (its colour, its shapes) with the boxes numbered, so small, many or overlapping boxes
// stay readable; the choosing is done in a list beside it, one line per box. A theme with no layout made for Bible slides
// offers its other layouts.
const bnKey = o => o.role || o.id;
const bnBoxesOf = t => t.objects.filter(o => o.kind === 'text').map(o => ({ ...o, role: bnKey(o) }));
const bnArea = o => { const f = o.frame || { w: 1000, h: 200 }; return f.w * f.h; };
const bnParts = () => B().rows.flatMap((r, n) => [{ n, part: 'verse', t: `${(allBibles().find(q => q.id === r.bible) || {}).short} verse` }, { n, part: 'ref', t: `${(allBibles().find(q => q.id === r.bible) || {}).short} reference` }]);
// Each Bible's verse and reference take the layout's boxes: a box named for it if there is one, else verses take the largest
// boxes left and references the smallest
function bnPlace() { const boxes = bnBoxesOf(bnTpl()), free = new Set(boxes.map(o => o.role)), named = k => /^(verse|ref)/.test(String(k));
  B().rows.forEach(r => { for (const part of ['verse', 'ref']) {      // one Bible whole before the next: its verse, then its reference
    const mine = [...free].filter(k => String(k).startsWith(part)), any = [...free].filter(k => !named(k)).map(k => boxes.find(o => o.role === k)).sort((x, y) => (part === 'verse' ? -1 : 1) * (bnArea(x) - bnArea(y))).map(o => o.role);
    const pick = free.has(r[part]) && (String(r[part]).startsWith(part) || !named(r[part])) ? r[part] : mine[0] || any[0] || 'none'; r[part] = pick; free.delete(pick); } }); }
A.bnBoxes = ([back] = []) => { if (back === 'back') state.blBack = true; else if (!state.sheet || state.sheet.key !== 'bnboxes') state.blBack = false;
  const th = bnTheme(), own = bnTpls(th), others = th.templates.filter(t => !t.version && !own.includes(t)), tpl = byId(th.templates, B().opts.tpl) || own[0] || th.templates[0], boxes = bnBoxesOf(tpl), parts = bnParts(), rows = B().rows;
  const at = role => parts.find(p => rows[p.n][p.part] === role), left = parts.filter(p => !boxes.some(x => x.role === rows[p.n][p.part]));
  const pos = x => { const f = x.frame || { x: 0, y: 0, w: 1920, h: 1080 }; return `left:${f.x / 19.2}%;top:${f.y / 10.8}%;width:${f.w / 19.2}%;height:${f.h / 10.8}%`; };
  const mini = t => html`<span class="bl-mini" style="background:${th.bg || '#000'}">${t.objects.map(x => html`<i class="${x.kind === 'text' ? 'tx' : 'sh'}" style="${pos(x)}"></i>`)}</span>`;
  const tplKey = t => html`<button class="bl-item bl-tpl ${t === tpl ? 'on' : ''}" role="radio" aria-checked="${t === tpl ? 'true' : 'false'}" data-a="bnTpl:${t.id}">${mini(t)}<b>${t.name}</b></button>`;
  const bodyOf = () => html`<div class="bl-grid">
    <div class="bl-col bl-pick"><span class="cap">Theme</span><div class="bl-list" role="radiogroup" aria-label="Theme">${DOC.themes.map(t => html`<button class="bl-item ${t === th ? 'on' : ''}" role="radio" aria-checked="${t === th ? 'true' : 'false'}" data-a="bnTheme:${t.id}"><b>${t.name}</b>${t.id === DOC.mainTheme ? html`<span class="ed-tag">Main</span>` : ''}</button>`)}</div>
      <span class="cap bl-c2">Layout</span><div class="bl-list" role="radiogroup" aria-label="Layout">${own.map(tplKey)}${own.length ? '' : html`<p class="bl-none">${th.name} has no layout made for the Bible. Any of its layouts can be used:</p>`}
        ${others.length ? html`${own.length ? html`<span class="bl-sub">Its other layouts</span>` : ''}${others.map(tplKey)}` : ''}</div></div>
    <div class="bl-col"><span class="cap">What goes in each box</span>
      <div class="bl-canvas" style="background:${th.bg || '#000'}">${tpl.objects.map(x => x.kind !== 'text' ? html`<i class="bl-shape" style="${pos(x)};background:${x.fill || '#333'};opacity:${x.opacity == null ? 1 : x.opacity}"></i>` : '')}
        ${boxes.map((x, i) => { const now = at(x.role); return html`<span class="bl-box ${now ? 'has' : ''}" style="${pos(x)}" data-box="${i}"><i class="bl-n">${i + 1}</i><span class="bl-in">${now ? now.t : ''}</span></span>`; })}</div>
      <div class="bl-rows">${boxes.length ? boxes.map((x, i) => { const now = at(x.role); return html`<label class="bl-row" data-box="${i}"><i class="bl-n">${i + 1}</i><b>${x.name}</b><select class="sel" data-c="bnBox:${x.role}" aria-label="What goes in ${x.name}">${options([...parts.map(p => [`${p.n},${p.part}`, p.t]), ['', 'Nothing']], now ? `${now.n},${now.part}` : '')}</select></label>`; }) : html`<p class="bl-none">This layout has no box for words. Choose another, or add one in Edit › Themes.</p>`}</div>
      <p class="bl-say ${left.length ? 'warn' : ''}">${left.length ? `Not on the slide: ${left.map(p => p.t).join(', ')}. This layout has ${boxes.length} ${boxes.length === 1 ? 'box' : 'boxes'} for words.` : boxes.length ? 'Everything has a box.' : ''}</p></div></div>`;
  if (back === 'body') return bodyOf();
  if (boInPlace() && state.mode === 'bible') { B().optsOpen = 'layout'; return render(); }
  openSheet({ key: 'bnboxes', title: 'Theme and Layout', wide: true, cls: 'bl dk-sheet bl2', body: bodyOf(),
    buttons: [{ t: 'Edit This Layout…', f: () => { A.bnEditTheme(); return false; } }, state.blBack ? { t: 'Back', primary: true, f: () => { A.bnOptions(); return false; } } : { t: 'Done', primary: true }] });
  blWire($('sheet')); };
const blBody = () => A.bnBoxes(['body']);
// pointing at a line lights its box, and the other way about
function blWire(sh) { if (sh) sh.querySelectorAll('[data-box]').forEach(e => { const on = v => sh.querySelectorAll(`[data-box="${e.dataset.box}"]`).forEach(x => x.classList.toggle('hot', v)); e.addEventListener('pointerenter', () => on(true)); e.addEventListener('pointerleave', () => on(false)); e.addEventListener('focusin', () => on(true)); e.addEventListener('focusout', () => on(false)); }); }
A.bnTheme = ([id]) => { const o = B().opts; o.theme = id === DOC.mainTheme ? null : id; o.tpl = null; bnPlace(); bnAgain(); A.bnBoxes(); };
A.bnTpl = ([id]) => { B().opts.tpl = id; bnPlace(); bnAgain(); A.bnBoxes(); };
A.bnEditTheme = () => { if (state.sheet) closeSheet(); toast(`${bnTheme().name} › ${bnTpl().name} opens in Edit › Themes`); };
// A box takes a Bible's verse or reference; what the box had goes where that came from (or off the slide)
C.bnBox = (v, [role]) => { const rows = B().rows, was = bnParts().find(p => rows[p.n][p.part] === role);
  if (v) { const [n, part] = v.split(','), old = rows[+n][part]; rows[+n][part] = role; if (was && !(was.n === +n && was.part === part)) rows[was.n][was.part] = bnBoxesOf(bnTpl()).some(x => x.role === old) ? old : 'none'; }
  else if (was) rows[was.n][was.part] = 'none';
  bnAgain(); A.bnBoxes(); };

/* ───────── Bibles, as two panes (proposal, 26 November: the owner, "make the get bibles list better") ─────────
   Languages on the left, yours first, each with how many Bibles it has; that language's Bibles on the right in short rows:
   its short name, its name, its terms, and one key that is Install, a bar while it downloads, then a tick with Remove.
   What is on this computer is the first entry. Typing in the search looks through every language at once. */
const BB_LANG = { en: 'English', ru: 'Русский', uk: 'Українська', de: 'Deutsch', fr: 'Français', es: 'Español', pt: 'Português', el: 'Ἑλληνική', he: 'עברית' };
const bbShort = n => n.split(/[\s(]+/).filter(w => /^[\p{L}\d]/u.test(w)).map(w => /^\d+$/.test(w) ? '' : w[0]).join('').slice(0, 4).toUpperCase();
// every Bible there is: built in, installed, or to download, each with its language
const bbAll = () => [...Object.values(BIBLE_DATA.bibles).map(b => ({ name: b.name, short: b.short, lang: BB_LANG[b.lang] || b.lang, built: true })),
  ...BIBLES_TO_DOWNLOAD.flatMap(([lang, list]) => list.map(n => ({ name: n, short: bbShort(n), lang, here: B().installed.includes(n) })))];
const bbLangs = () => { const all = bbAll(), names = [...new Set(all.map(b => b.lang))], mine = yourLanguages().map(c => BB_LANG[c]).filter(l => names.includes(l));
  return { mine, rest: names.filter(l => !mine.includes(l)).sort((a, b) => a.localeCompare(b)), count: l => all.filter(b => b.lang === l).length }; };
const bbState = () => state.bb || (state.bb = { at: null, q: '', busy: {} });
function bbRow(b) { const s = bbState(), pct = s.busy[b.name];
  return html`<div class="bb-row ${b.built || b.here ? 'here' : ''}"><span class="bb-short mono">${b.short}</span><span class="bb-name"><b>${b.name}</b><span>${b.built ? 'Comes with SoftPresenter' : 'Public domain'}</span></span>
    ${b.built ? html`<span class="bb-state">${I.check} Built in</span>` : pct != null ? html`<span class="bb-bar" role="progressbar" aria-valuenow="${pct}" aria-label="Downloading ${b.name}"><i style="width:${pct}%"></i></span>`
      : b.here ? html`<span class="bb-state">${I.check} Installed</span><button class="btn sm quiet bb-key" data-a="bbRemove:${encodeURIComponent(b.name)}">Remove</button>` : html`<button class="btn sm bb-key" data-a="bbInstall:${encodeURIComponent(b.name)}">Install</button>`}</div>`; }
function bbBody() { const s = bbState(), L = bbLangs(), all = bbAll(), q = s.q.trim().toLowerCase();
  if (s.at == null) s.at = L.mine.find(l => all.some(b => b.lang === l && !b.built && !b.here)) || 'here';
  const item = (id, label, n) => html`<button class="bb-lang ${!q && s.at === id ? 'on' : ''}" data-a="bbAt:${encodeURIComponent(id)}"><b>${label}</b><span class="mono">${n}</span></button>`;
  const here = all.filter(b => b.built || b.here), shown = q ? all.filter(b => (b.name + ' ' + b.short + ' ' + b.lang).toLowerCase().includes(q)) : s.at === 'here' ? here : all.filter(b => b.lang === s.at);
  const groups = q || s.at === 'here' ? [...new Set(shown.map(b => b.lang))].map(l => [l, shown.filter(b => b.lang === l)]) : [[null, shown]];
  return html`<div class="bb-grid"><nav class="bb-side" aria-label="Languages">${item('here', 'On this computer', here.length)}
      <span class="cap">Your languages</span>${L.mine.map(l => item(l, l, L.count(l)))}
      <span class="cap">Other languages</span>${L.rest.map(l => item(l, l, L.count(l)))}</nav>
    <div class="bb-list"><div class="bb-h"><b>${q ? `“${s.q.trim()}”` : s.at === 'here' ? 'On this computer' : s.at}</b><span class="cap">${shown.length} ${shown.length === 1 ? 'Bible' : 'Bibles'}${q ? ' in every language' : ''}</span></div>
      ${shown.length ? groups.map(([l, bs]) => html`${l ? html`<span class="cap bb-gl">${l}</span>` : ''}${bs.map(bbRow)}`) : html`<p class="ui-note">No Bible has that name. A Bible of your own installs from a file.</p>`}</div></div>`; }
const bbDraw = () => { const e = $('bbBody'); if (e) put(e, bbBody()); };
A.bbOpen = () => { const s = bbState(); s.q = '';
  openSheet({ key: 'bibles2', title: 'Bibles', wide: true, cls: 'bb', body: html`<div class="bb-top"><input class="field" placeholder="Search every language" data-i="bbFind" aria-label="Search Bibles"><button class="btn" data-a="bibleFromFile" title="Zefania, OSIS, Beblia, USFM, USX or SoftProjector’s .spb, zipped too">Install from File…</button></div><div id="bbBody">${bbBody()}</div>`,
    note: 'Every Bible here is free to share. A Bible file of your own can also be dropped on this window.', buttons: [{ t: 'Done', primary: true }] }); };
A.bbAt = ([id]) => { const s = bbState(); s.at = decodeURIComponent(id); s.q = ''; const f = document.querySelector('[data-i="bbFind"]'); if (f) f.value = ''; bbDraw(); };
A.bbInstall = ([n]) => { n = decodeURIComponent(n); const s = bbState(); s.busy[n] = 8; bbDraw();
  const t = setInterval(() => { s.busy[n] += 23; if (s.busy[n] >= 100) { clearInterval(t); delete s.busy[n]; B().installed.push(n); } bbDraw(); }, 160); };
A.bbRemove = ([n]) => { n = decodeURIComponent(n); B().installed = B().installed.filter(x => x !== n); B().rows.forEach(r => { if (r.bible === 'dl-' + n) r.bible = 'none'; }); bbDraw(); };

/* ───────── options, with a preview of the first and last slides ───────── */
A.bibleOptions = () => {
  const o = B().opts, r = B().ref, sl = passageSlides(r), ctx = { kind: 'bible', theme: o.theme };
  openSheet({ title: 'Bible slides', wide: true, body: html`<div class="bi-opts"><div>
      ${field('Each slide shows', html`<select class="sel" data-c="bibleOpt:per">${options([['verse', 'One verse'], ['passage', 'The whole passage']], o.per)}</select>`)}
      ${field('The reference goes', html`<select class="sel" data-c="bibleOpt:refAt">${options([['every', 'On every slide'], ['passage-every', 'The whole passage, on every slide'], ['last', 'The whole passage, on the last slide'], ['none', 'Nowhere']], o.refAt)}</select>`)}
      ${field('Theme', html`<select class="sel" data-c="bibleOpt:theme">${options([['', 'The main theme'], ...DOC.themes.map(t => [t.id, t.name])], o.theme || '')}</select>`)}
      <label class="ui-check"><input type="checkbox" data-c="bibleOpt:numbers" ${{ checked: !!o.numbers }}> Verse numbers</label>
      <label class="ui-check"><input type="checkbox" data-c="bibleOpt:name" ${{ checked: !!o.name }}> The translation's name</label>
      <button class="btn" data-a="biblesSheet" style="margin-top:12px">Manage Bibles…</button></div>
    <div class="bi-prev"><span class="cap">First slide</span>${thumb(sl[0], ctx)}<span class="cap">Last slide</span>${thumb(sl[sl.length - 1], ctx)}</div></div>`, buttons: [{ t: 'Done', primary: true }] });
};
C.bibleOpt = (v, [k], el) => { B().opts[k] = el.type === 'checkbox' ? el.checked : (v || (k === 'theme' ? null : v)); if (state.live && state.live.deck === 'bible') { state.live = null; state.on = null; } render(); A.bibleOptions(); };

/* ───────── the Bibles on this computer, and those that can be downloaded ───────── */
A.biblesSheet = () => {
  if (state.bibleNew) return A.bbOpen();
  const inst = B().installed;
  openSheet({ title: 'Bibles', wide: true, body: html`<input class="field" placeholder="Search" data-i="biblesFilter" style="margin-bottom:12px"><div id="biblesList">${biblesList('')}</div>`, note: 'Each is public domain or free to share; its terms are shown before it is installed. A Bible of your own installs from a file: Zefania, OSIS, Beblia, USFM, USX or SoftProjector’s .spb, zipped too.', buttons: [{ t: 'Install from File…', f: () => { A.bibleFromFile(); return false; } }, { t: 'Done', primary: true }] });
  state.sheet.inst = inst;
};
const BIBLE_LANG_CODE = { English: 'en', Deutsch: 'de', Français: 'fr', Español: 'es', Português: 'pt', Українська: 'uk', Ἑλληνική: 'el', עברית: 'he' };
// Whose languages, in order: the church's, if set; the app's own (or this computer's first); the computer's other languages
const yourLanguages = () => { const st = DOC.settings, sys = (navigator.languages || [navigator.language || 'en']).map(l => l.slice(0, 2));
  return [...new Set([...(st.langs || []), st.uiLang && st.uiLang !== 'auto' ? st.uiLang : sys[0], ...sys])]; };
function biblesList(f) {
  const hit = n => !f || n.toLowerCase().includes(f.toLowerCase()), inst = B().installed;
  return html`<span class="cap">Installed</span>${Object.values(BIBLE_DATA.bibles).filter(b => hit(b.name)).map(b => html`<div class="ui-row"><span class="t">${b.name}</span><span class="pill">Built in</span></div>`)}
    ${inst.filter(hit).map(n => html`<div class="ui-row"><span class="t">${n}</span><button class="btn sm" data-a="bibleRemove:${encodeURIComponent(n)}">Remove</button></div>`)}
    ${(() => { const group = ([lang, list]) => { const rows = list.filter(n => hit(n) && !inst.includes(n)); return rows.length ? [html`<span class="cap" style="margin-top:12px;display:block">${lang}</span>`, rows.map(n => html`<div class="ui-row"><span class="t">${n}</span><span class="sub">Public domain</span><button class="btn sm" data-a="bibleInstall:${encodeURIComponent(n)}">Install</button></div>`)] : ''; };
      // The person's languages first (the app, 304d8cf; the owner: "based on the languages that the user has selected to use, have
      // those bibles for download show up first"), in their order; the headings show only while one of theirs is listed
      const mine = yourLanguages(), code = ([lang]) => BIBLE_LANG_CODE[lang], listed = g => g[1].some(n => hit(n) && !inst.includes(n));
      const yours = mine.map(c => BIBLES_TO_DOWNLOAD.find(g => code(g) === c)).filter(g => g && listed(g)), rest = BIBLES_TO_DOWNLOAD.filter(g => !yours.includes(g));
      return yours.length ? [html`<div class="bi-yours"><b>Your languages</b></div>`, yours.map(group), rest.some(listed) ? html`<div class="bi-yours"><b>Other languages</b></div>` : '', rest.map(group)] : BIBLES_TO_DOWNLOAD.map(group); })()}`;
}
A.bibleInstall = ([n], el) => { n = decodeURIComponent(n); el.textContent = 'Downloading…'; el.disabled = true; setTimeout(() => { B().installed.push(n); if ($('biblesList')) put('biblesList', biblesList('')); toast(`${n} is installed`); }, 600); };
A.bibleRemove = ([n]) => { n = decodeURIComponent(n); B().installed = B().installed.filter(x => x !== n); B().rows.forEach(r => { if (r.bible === 'dl-' + n) r.bible = 'none'; }); put('biblesList', biblesList('')); render(); };

// A Bible from a file (as the app has it, 35b68c1): pick the file, then check its names; installing the same Bible again
// replaces the earlier copy.
A.bibleFromFile = () => { const inp = document.createElement('input'); inp.type = 'file'; inp.multiple = true; inp.accept = '.xml,.osis,.zef,.usfm,.sfm,.usx,.zip'; inp.onchange = () => bibleFiles([...inp.files].map(f => f.name)); inp.click(); };
// several files: each is read ("Reading <file>…"), then their sheets come one after another, the title saying how many wait
let bibleQueue = [];
function bibleFiles(names) { if (!names.length) return; bibleQueue = names.slice(1); toast(`Reading ${names[0]}…`); bibleFileSheet(names[0]); }
const bibleNext = () => { if (bibleQueue.length) { const n = bibleQueue.shift(); toast(`Reading ${n}…`); bibleFileSheet(n); return true; } return false; };
function bibleFileSheet(file) {
  const base = file.replace(/\.(xml|osis|zef|usfm|sfm|usx|zip)$/i, '').replace(/[_-]+/g, ' ').trim(), short = base.split(/\s+/).map(w => w[0] || '').join('').toUpperCase().slice(0, 4);
  const lang = /укр|ukr|ogienko|огієнк/i.test(base) ? 'uk' : /[а-яё]|rus|synod/i.test(base) ? 'ru' : 'en';
  openSheet({ title: `Install a Bible${bibleQueue.length ? ` · ${bibleQueue.length} more waiting` : ''}`, body: html`<p class="ui-p">From “${file}”. Check its names: the short name shows on slides and in the find list.</p>
    <label class="ui-f"><span>Name</span><input class="field" id="bfName" value="${base}"></label><label class="ui-f"><span>Short name</span><input class="field" id="bfShort" value="${short}"></label>
    <label class="ui-f"><span>Language</span><select class="sel" id="bfLang">${options([['en', 'English'], ['de', 'Deutsch'], ['ru', 'Русский'], ['uk', 'Українська'], ['other', 'Another language']], lang)}</select></label>`,
    buttons: [{ t: 'Cancel', f: () => { if (!bibleNext()) A.biblesSheet(); return false; } }, { t: 'Install', primary: true, f: () => { const n = $('bfName').value.trim(); if (!n) { refuse('A Bible needs a name'); return false; }
      const inst = B().installed, again = inst.includes(n); if (!again) inst.push(n); toast(again ? `Replaced your earlier ${n}; the earlier copy is in the Trash` : `Installed ${n}`); if (!bibleNext()) A.biblesSheet(); return false; } }] });
}
