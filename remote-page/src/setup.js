// The first-run setup and the song catalog it brings (the owner, 23 November: "i want it to look nice and very simple";
// "make sure all the importatn things are in the onbaording so when theyre done its ready for them to use").
// Five steps: Languages (with the welcome), Songs, Bibles, Screens, Ready. Each can be skipped; every answer is the same one
// Settings makes, and the setup can be opened again from the SoftPresenter menu. Approved by the owner on 23 November.
'use strict';

/* ───────── the song catalog (Worship Leader App) ─────────
   Songs downloaded from it are kept apart from the church's own: found in the find box and the chooser, marked with where they
   came from, and joining the library when one goes into a playlist or is edited. Untouched songs update quietly; anything the
   church changed stays changed. */
const CAT_LANGS = Object.keys(CATALOG.langs);
I.catalog = svg('M3.500 2h7v8.500h-7zM1.800 3.800v8h6.500M5.500 4.500h3M5.500 6.500h3', 1.2);      // a stack of pages: a collection to look in (the name says whose)
const catState = () => state.cat || (state.cat = { have: {}, dl: {}, fail: {}, offline: false });      // nothing downloaded in the sample until the owner approves the design; ?demo=cat… turns it on
const catSample = () => { catState().have = { ru: { at: Date.now() - 3 * 864e5 }, en: { at: Date.now() - 3 * 864e5 } }; };      // the sample church keeps Russian and English
const catHave = () => catState().have;
const catOn = () => CATALOG.songs.length > 0 && CAT_LANGS.some(l => catHave()[l]);
const catCount = () => CAT_LANGS.filter(l => catHave()[l]).reduce((n, l) => n + CATALOG.langs[l].songs, 0);
const fmtN = n => n.toLocaleString('en-GB');
const langName = l => CATALOG.langs[l] ? CATALOG.langs[l].name : l;
const CAT_CACHE = {};
// A catalog song as a song to look at (not in the library): its own words only.
function catSong(key) {
  if (CAT_CACHE[key]) return CAT_CACHE[key];
  const c = CATALOG.songs.find(x => x.key === key); if (!c) return null;
  const s = song(c.title, c.groups.map(([, g, w]) => [g, [w, '']]));
  s.id = 'wla-' + key; s.cat = { key, no: c.no || null, lang: c.lang };
  return (CAT_CACHE[key] = s);
}
const catSongs = () => CATALOG.songs.filter(c => catHave()[c.lang]).map(c => catSong(c.key));
const catOf = s => s && (s.cat || s.from) ? CATALOG.songs.find(c => c.key === (s.cat || s.from).key) : null;
// The other language comes along group by group, where both versions have the group (Verse 1 with Verse 1); a group with no
// partner shows one language. Returns the slides' second lines, and the groups left with one language.
function catLineUp(c, lang) {
  const other = c.links && CATALOG.songs.find(x => x.key === c.links[lang]); if (!other) return null;
  const theirs = Object.fromEntries(other.groups.map(([code, , w]) => [code, w]));
  return { lines: c.groups.map(([code]) => theirs[code] || ''), alone: c.groups.filter(([code]) => !theirs[code]).map(([, g]) => g), other };
}
// Into the library: a copy of its own, in a library named after the catalog, with the second language if the church shows one.
function catJoin(key) {
  const had = DOC.songs.find(s => s.from && s.from.key === key); if (had) return had;
  const c = CATALOG.songs.find(x => x.key === key), langs = DOC.settings.langs || [], below = langs.find(l => l !== c.lang);
  const up = below && DOC.settings.catLinked !== false ? catLineUp(c, below) : null;
  const s = song(c.title, c.groups.map(([, g, w], n) => [g, [w, up ? up.lines[n] : '']]));
  s.from = { key, no: c.no || null, lang: c.lang, added: Date.now(), changed: false, newer: false, alone: up && up.alone.length ? { lang: below, groups: up.alone } : null, with: up ? below : null };
  DOC.songs.push(s);
  let lib = DOC.libraries.find(l => l.catalog); if (!lib) { lib = { id: newId('lib'), name: CATALOG.name, songs: [], catalog: true }; DOC.libraries.push(lib); }
  lib.songs.push(s.id);
  return s;
}
// A song the church edits stops updating from the catalog (it is never overwritten); the Edit page calls this through mutate.
const catTouched = s => { if (s && s.from && !s.from.changed) s.from.changed = true; };

// The catalog in the chooser and the left column: songs to find, never mixed into the church's own.
function catLeft(hit) {
  const list = catSongs().filter(s => hit(s.title) || s.slides.some(sl => hit(allWords(sl))) || (s.cat.no && hit(String(s.cat.no))));
  const rows = list.length ? list.map(s => html`<div class="item"><button class="rowbtn ${state.openCat === s.id ? 'on' : ''}" data-a="openCat:${s.id}" data-m="catSong:${s.cat.key}" draggable="true" data-drag="song:${s.id}" title="Drag it onto a playlist or library in the chooser"><span class="ico">${I.catalog}</span><span class="t">${s.title}</span><span class="meta mono">${s.cat.lang.toUpperCase()}</span></button></div>`)
    : html`<div class="sh-none">No songs match</div>`;
  return { rows: [html`<p class="cat-note">Free songs to find. One joins your library when you add it, put it in a playlist or edit it.</p>`, rows],
    add: html`<button class="btn sh-add" data-a="catSettings">Languages and updates…</button>` };
}
M.catSong = ([key]) => [{ t: 'Add to Library', f: () => A.catAdd([key]) }, { head: 'Add to Playlist' }, ...DOC.playlists.map(p => ({ t: p.name, f: () => catToPlaylist(key, p.id) }))];
function catToPlaylist(key, pid) { let s; const p = byId(DOC.playlists, pid); mutate(() => { s = catJoin(key); p.items.push({ id: newId('it'), kind: 'song', song: s.id }); }); toast(`Added ${s.title} to ${p.name}${s.from.with ? `, with its ${CATALOG.langs[s.from.with].en} version below` : ''}.`); }
// A catalog song's slides: to look at, put on screen, or take into the library; changing one starts with the library.
const slideMenu0 = M.slide;
M.slide = ([key, s]) => !String(key).startsWith('cat-') ? slideMenu0([key, s]) : [{ t: 'Add Song to Library', f: () => A.catAdd([key.slice(8)]) }, { t: 'Edit (it joins your library)', f: () => A.editSlide([key, s]) }];
A.openCat = ([id]) => { state.openCat = id; deckCache = null; render(); };
A.catSettings = () => { state.mode = 'settings'; state.setTab = 'integrations'; render(); };
// The title bar of a catalog song: where it is from, in words, and the way into the library.
function catBar(d) {
  const s = d.song, c = catOf(s); if (!c) return '';
  const others = Object.keys(c.links || {}).filter(l => catHave()[l]);
  return html`<div class="cat-bar"><span class="cat-src">${I.catalog} From ${CATALOG.name}</span>${others.length ? html`<span class="sub">Also in ${others.map(langName).join(', ')}</span>` : ''}${c.chords ? html`<span class="sub" title="Chords are kept with the song; slides never show them">Has chords</span>` : ''}<span class="sp"></span><button class="btn sm" data-a="menu:catSong,${c.key}">${I.plus} Add to… ▾</button></div>`;
}
A.catAdd = ([key]) => { let s; mutate(() => { s = catJoin(key); }); toast(`“${s.title}” is in your library now${s.from.with ? `, with its ${CATALOG.langs[s.from.with].en} version below` : ''}`); };
// A library song that came from the catalog: a quiet line under its title bar, only when there is something to say.
function catLine(s) {
  if (!s || !s.from) return '';
  const bits = [];
  if (s.from.alone) bits.push(`${s.from.alone.groups.join(', ')} ${s.from.alone.groups.length === 1 ? 'shows' : 'show'} ${CATALOG.langs[s.from.lang].en} only: the ${CATALOG.langs[s.from.alone.lang].en} version has no ${s.from.alone.groups.length === 1 ? 'such group' : 'such groups'}`);
  if (s.from.changed && s.from.newer) bits.push(`A newer version is in ${CATALOG.name}; yours is kept`);
  return bits.length ? html`<div class="cat-line">${I.catalog}<span>${bits.join(' · ')}</span>${s.from.changed && s.from.newer ? html`<button class="btn sm" data-a="songInfo:${s.id}">Look at it</button>` : ''}</div>` : '';
}
// In a song's details: where it came from, with the site, and what updating does to it.
function catInfo(s) {
  if (!s || !s.from) return '';
  const when = new Date(s.from.added).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' });
  return html`<div class="cat-info"><div class="cat-src">${I.catalog} From ${CATALOG.name}</div>
    <p class="cat-p">Added ${when}${s.from.no ? html` · <span title="The catalog’s own number for it">№ ${s.from.no}</span>` : ''}${s.from.with ? ` · with its ${CATALOG.langs[s.from.with].en} version` : ''}</p>
    <p class="cat-p">${s.from.changed ? `Changed here, so it is never updated from ${CATALOG.name}.` : `Kept up to date from ${CATALOG.name} until it is changed here.`}</p>
    ${s.from.changed && s.from.newer ? html`<div class="cat-newer"><span>A newer version is in ${CATALOG.name}. Yours stays as it is unless you choose it.</span><button class="btn sm" data-a="catNewer:${s.id}">Use the Newer Version</button></div>` : ''}
    <button class="btn sm" data-a="catSite" title="Opens ${CATALOG.site} in your browser">${CATALOG.site} ↗</button></div>`;
}
A.catSite = () => toast(`${CATALOG.site} opens in your browser`);      // the app opens it; this page stays on its own address
A.catNewer = ([id]) => { closeSheet(); mutate(() => { const s = songById(id); s.from.newer = false; s.from.changed = false; }); toast('The newer version is in; Undo brings yours back'); };

// Find: the church's own songs first, then the downloaded songbooks' as their own group, then Bible verses (as built,
// 24 November, ab23fcd). Ranked: the title is the words, starts with them, has them, then the first line has them (then
// any other line); the church's languages first within each rank. A song already in the library is left out. As many as
// the church's songs leave room for among six, always at least two. A bare number finds the catalog's number for a song.
function catFind(want, room = 4) {
  if (!catOn() || want.length < 2) return [];
  const num = /^\d+$/.test(want) ? +want : null, church = DOC.settings.langs || [], found = [];
  for (const c of CATALOG.songs) {
    if (!catHave()[c.lang] || DOC.songs.some(s => s.from && s.from.key === c.key)) continue;
    const s = catSong(c.key), title = s.title.toLowerCase(), first = slideWords(s.slides[0]).split('\n')[0];
    const k = num != null ? -1 : s.slides.findIndex(sl => [s.title, sl.group, allWords(sl)].join('\n').toLowerCase().includes(want));
    const rank = num != null ? (c.no === num ? 0 : -1) : title === want ? 0 : title.startsWith(want) ? 1 : title.includes(want) ? 2 : first.toLowerCase().includes(want) ? 3 : k >= 0 ? 4 : -1;
    if (rank < 0) continue;
    const at = church.indexOf(c.lang);
    found.push({ c, s, k, first, rank, lang: at < 0 ? church.length : at });
  }
  found.sort((a, b) => a.rank - b.rank || a.lang - b.lang);
  const out = found.slice(0, room).map(({ c, s, k, first }) => html`<button class="fd-row cat" data-a="findCat:${s.id},${Math.max(0, k)}" draggable="true" data-drag="find:cat,${c.key}" title="From ${CATALOG.name}. Drag it into the playlist, or open it"><i class="fd-ico">${I.note}</i><b>${s.title}</b><span class="mono">${num != null ? `№ ${c.no} · ` : 'Song · '}${CATALOG.langs[c.lang].name}</span><em>${first}</em></button>`);
  return out.length ? [html`<div class="fd-sect cap">From ${CATALOG.name}</div>`, ...out] : [];
}
A.findCat = ([id]) => { $('find').value = ''; $('found').hidden = true; $('find').blur(); state.mode = 'show'; state.src = { type: 'cat', id: 'wla' }; state.openCat = id; state.srcMenu = false; deckCache = null; render(); };

/* ───────── the setup ───────── */
const SU_STEPS = ['Welcome', 'Languages', 'Songs', 'Bibles', 'Screens', 'Ready'];      // the welcome isn't numbered; Reports is a line of Ready (the owner, 26 November)
// Every Bible the setup offers, as the Bibles sheet lists them: those built in, then those to download, each with its language
const suBibles = () => [...Object.entries(BIBLE_DATA.bibles).map(([id, b]) => ({ id, name: b.name, lang: b.lang, built: true })),
  ...BIBLES_TO_DOWNLOAD.flatMap(([lang, list]) => list.map(n => ({ id: 'dl-' + n, name: n, lang: BIBLE_LANG_CODE[lang] || lang, built: false })))];
const suBible = id => suBibles().find(b => b.id === id) || null;
const suPick = l => (suBibles().find(b => b.lang === l) || {}).id || null;      // a language's first: built in before downloaded
const BIBLE_LANG_NAME = Object.fromEntries(Object.entries(BIBLE_LANG_CODE).map(([n, c]) => [c, n]));
const suLangName = l => CATALOG.langs[l] ? CATALOG.langs[l].name : BIBLE_LANG_NAME[l] || l;
const SU_DISPLAYS = [['HP 27f', '1920 × 1080'], ['3DTV', '3840 × 2160'], ['Stage TV', '1920 × 1080']];      // the sample's displays; the main one (with the menu bar) is never offered

function suNew(at = 0) {
  const sys = (navigator.languages || ['en']).map(l => l.slice(0, 2)), had = DOC.settings.langs && DOC.settings.langs.length ? [...DOC.settings.langs] : null;
  const langs = had || (CAT_LANGS.filter(l => sys.includes(l)).length ? CAT_LANGS.filter(l => sys.includes(l)) : ['en']);
  state.su = { step: at, again: !!DOC.settings.setupDone, langs, songs: Object.fromEntries(langs.map(l => [l, !catHave()[l]])), skipped: {},
    top: suPick(langs[0]), below: langs[1] ? suPick(langs[1]) : null, aud: 'HP 27f', stage: 'Stage TV', find: { phase: 'idle', rows: [], picked: {} }, bOthers: false };
  // Coming from SoftProjector? Unanswered on a first run; run again, it shows things as they stand (Yes while the keys are
  // SoftProjector's), and only a changed answer changes the keys and the end of a song's mark, at the end of the setup
  state.su.spWas = keyStyle() === 'softprojector'; state.su.sp = DOC.settings.setupDone ? state.su.spWas : null;      // the answer is weighed against things as they stand
}
A.setup = ([step]) => { suNew(+(step || 0)); suOpen(); };
A.suFrom = ([v]) => { state.su.sp = v === 'yes'; suOpen(); };
// What the keys and the end mark will be once the setup is done: the answer if it was changed, else as they are
const spWill = u => u.sp != null && u.sp !== u.spWas ? { style: u.sp ? 'softprojector' : 'softpresenter', mark: u.sp } : { style: keyStyle(), mark: !!DOC.settings.endMark };
// What Continue does on each step, and its words
function suNext() { const u = state.su, n = u.step;
  const ticked = n === 2 ? CAT_LANGS.filter(l => u.songs[l] && !catHave()[l] && !catState().offline && CATALOG.langs[l].songs) : [];
  const found = n === 2 ? u.find.rows.filter(r => u.find.picked[r.id] && !r.why && fsNew(r)) : [];
  const dlBible = n === 3 ? [u.top, u.below].map(suBible).filter(b => b && !b.built) : [];
  return { ticked, found, dlBible, words: n === 0 ? (u.again ? 'Continue' : 'Get Started') : n === SU_STEPS.length - 1 ? 'Start Using SoftPresenter' : 'Continue' }; }
// On a first start the setup fills the window, in the brand's dark with its beam: the first thing anyone sees. Opened again from
// Settings it is the usual sheet over the window, so it never covers a service in progress.
function suOpen() {
  const u = state.su, n = u.step, last = n === SU_STEPS.length - 1, nx = suNext();
  u.seen = Math.max(u.seen || 0, n); const same = !!(state.sheet && state.sheet.key === 'su:' + n);
  openSheet({ key: 'su:' + n, title: u.again ? 'Set up SoftPresenter' : '', wide: true, cls: `su ${u.again ? '' : 'su-first'} ${n === 0 ? 'su-welcome' : ''}`, body: html`${n ? suBar(n) : ''}${suBody(n)}`,
    note: html`<span id="suProgress" class="su-prog">${suProgress()}</span>`,
    buttons: [n === 0 ? { t: u.again ? 'Close' : 'Skip Setup', f: () => { if (!u.again) toast('The setup is in Settings whenever you want it: Set up SoftPresenter…'); } } : { t: 'Back', keep: true, f: () => suGo(n - 1) },
      ...(n > 0 && !last ? [{ t: 'Skip', keep: true, f: () => { u.skipped[n] = true; suGo(n + 1); } }] : last ? [{ t: 'Show a Test Slide', keep: true, f: suTest }] : []),
      { t: nx.words, primary: true, keep: !last, f: () => { if (last) return suFinish(); if (n === 1 && !u.langs.length) { refuse('Choose at least one language'); return false; } delete u.skipped[n];
        if (n === 1) suLangsDone(); if (n === 2) { nx.ticked.forEach(catDownload); if (nx.found.length) suBringIn(nx.found); } if (n === 3) nx.dlBible.forEach(b => toast(`${b.name} is downloading`)); suGo(n + 1); } }] });
  if (!same && document.activeElement && $('sheet').contains(document.activeElement)) document.activeElement.blur();      // a new step: a question to read first, not a field to type in
}
const suGo = n => { state.su.step = Math.max(0, Math.min(SU_STEPS.length - 1, n)); const u = state.su;
  if (u.step === 3 && [u.top, u.below].some(id => id && !u.langs.map(suPick).includes(id))) u.bOthers = true;      // a choice from More Bibles is on view
  suOpen(); const b = $('sheet').querySelector('.ui-sb'); if (b) b.scrollTop = 0; };
// The steps along the top, numbered from Languages: the one now in ink, those done with a tick, those skipped with a dash
const suBar = n => html`<div class="su-bar">${SU_STEPS.slice(1).map((t, k) => { const i = k + 1; return html`<button class="su-dot ${i === n ? 'on' : i < n ? (state.su.skipped[i] ? 'skip' : 'done') : ''}" data-a="suStep:${i}" ${{ disabled: i > (state.su.seen || 0) }}><i>${i < n && !state.su.skipped[i] ? I.check : i}</i><span>${t}</span></button>`; })}</div>`;
A.suStep = ([i]) => { if (state.su.step === 1 && +i > 1) { if (!state.su.langs.length) return refuse('Choose at least one language'); suLangsDone(); } suGo(+i); };      // only to steps already reached
const suHead = (t, line) => html`<h2 class="su-t">${t}</h2>${line ? html`<p class="su-line">${line}</p>` : ''}`;

function suBody(n) {
  const u = state.su;
  // Welcome: the mark, the name, one line; the app's own language first so the rest is read in it; a pre-release says so
  if (n === 0) return html`<div class="su-hero"><span class="su-mark" aria-hidden="true"></span>
      <h1 class="su-h1">${u.again ? 'Set up SoftPresenter' : 'Welcome to SoftPresenter'}</h1>
      <p class="su-lead">${u.again ? 'Your answers are filled in. Change what you like; nothing else changes.' : 'A minute to get ready for Sunday: your languages, your songs, your Bibles and the screens. Everything can be changed later, in Settings.'}</p>
      <div class="su-ui"><span class="cap">Language of SoftPresenter</span>${uiLangMenu()}</div>
      <div class="su-ui su-from"><span class="cap">Coming from SoftProjector?</span><div class="seg su-yn" role="radiogroup" aria-label="Coming from SoftProjector?">${[['yes', 'Yes', true], ['no', 'No', false]].map(([v, n, b]) => html`<button class="${u.sp === b ? 'on' : ''}" role="radio" aria-checked="${u.sp === b ? 'true' : 'false'}" data-a="suFrom:${v}">${n}</button>`)}</div></div>
      <p class="su-small su-from-line">${APPLE ? 'Yes selects the Like SoftProjector key layout (Esc clears the slide), a double-click to show a slide, and * * * under a song’s last slide.' : 'Yes selects the Like SoftProjector key layout (Esc clears the slide, F5 shows, F2 adds to the playlist), a double-click to show a slide, and * * * under a song’s last slide.'} All can be changed in Settings › Keys and Settings › Slides.</p>
      ${isPrerelease() ? html`<div class="su-pre"><b>This is a pre-release (${APP_VERSION})</b><span>Things may still change: the core of how SoftPresenter works and looks will stay, and bugs will be fixed in the versions that come next. Check for updates (Settings › About) tells you when one is out.</span></div>` : ''}</div>`;
  // Languages: which the church shows, and in what order, beside a slide that shows it
  if (n === 1) {
    const card = l => { const on = u.langs.includes(l), L = CATALOG.langs[l];
      return html`<button class="su-lang ${on ? 'on' : ''}" data-a="suLang:${l}" aria-pressed="${on ? 'true' : 'false'}"><i class="su-tick">${on ? I.check : ''}</i><b>${L.name}</b><span>${[L.en !== L.name ? L.en : '', L.songs ? `${fmtN(L.songs)} free songs` : ''].filter(Boolean).join(' · ')}</span></button>`; };
    const sel = (which, now) => html`<select class="sel" data-c="suOrder:${which}">${options(u.langs.map(l => [l, langName(l)]), now)}</select>`, k = u.langs.length;
    return html`${suHead('Which languages does your church show?', 'Songs and Bible passages can show two, one above the other.')}
      <div class="su-split"><div class="su-langs">${CAT_LANGS.map(card)}</div>
        <figure class="su-prev"><div class="su-prev-pic">${suPreview()}</div>
          <div class="su-order"><span class="cap">On top</span>${k ? sel(0, u.langs[0]) : html`<select class="sel" disabled><option>—</option></select>`}<span class="cap">Below</span>${k > 1 ? sel(1, u.langs[1]) : html`<select class="sel" disabled><option>${k ? 'None (one language)' : '—'}</option></select>`}</div>
          <figcaption class="su-small">${!k ? 'Choose at least one.' : k === 1 ? 'One language on screen. Choose a second for songs and passages in two.' : k > 2 ? `${langName(u.langs[2])} songs and Bibles are there too, for when you want them.` : 'How a song will look.'}</figcaption></figure></div>`;
  }
  // Songs: what is already on this computer, found and listed to choose from (SoftProjector songbooks as libraries), then free songbooks
  if (n === 2) {
    const f = u.find, st = catState(), shown = u.langs.concat(CAT_LANGS.filter(l => !u.langs.includes(l)));
    const picked = f.rows.filter(r => f.picked[r.id] && !r.why && fsNew(r)), total = picked.reduce((k, r) => k + fsNew(r), 0);
    const places = html`<span class="st-hachips">${FIND_PLACES.map(p => html`<span class="pill">${p}</span>`)}</span>`;
    const mine = f.phase === 'idle' ? html`<div class="su-findh"><span class="su-small">It looks in</span>${places}</div>
        <div class="su-acts"><button class="btn" data-a="say:A file picker opens: text, ChordPro, Word and other song files">Choose Song Files…</button><button class="btn" data-a="suFind">Look on This Computer</button></div>
        ${isMac() ? html`<p class="su-small">macOS may ask whether SoftPresenter can look in each folder. Choose OK; it only reads songs.</p>` : ''}`
      : f.phase === 'searching' ? html`<div class="st-fprog"><span>Looking in ${f.where}… ${f.rows.length ? `${f.rows.length} found` : ''}</span><button class="btn sm" data-a="suFindStop">Stop</button></div>${f.rows.map(r => fsRow(r, f, { first: !u.again, act: 'suFindPick' }))}`
      : f.phase === 'none' ? html`<p class="su-small">No song libraries or song files were found in ${FIND_PLACES.join(', ')}.</p><div class="su-acts"><button class="btn" data-a="say:A file picker opens">Choose Song Files…</button></div>`
      : html`${f.rows.map(r => fsRow(r, f, { first: !u.again, act: 'suFindPick' }))}<p class="su-small">${total ? `${fmtN(total)} ${total === 1 ? 'song comes' : 'songs come'} in with Continue, each library under its own name.` : 'Tick what to bring in.'} ${u.again ? 'Songs already in your library stay out.' : ''}</p>`;
    const row = l => { const L = CATALOG.langs[l], have = catHave()[l], dl = st.dl[l];
      if (!L.songs) return html`<div class="su-row off"><span class="su-chk"></span><b>${L.name}</b><span class="sub">No songs in this language yet</span></div>`;
      if (have) return html`<div class="su-row"><i class="su-have">${I.check}</i><b>${L.name}</b><span class="su-n mono">${fmtN(L.songs)} songs</span><span class="sub">On this computer</span></div>`;
      return html`<label class="su-row ${st.offline ? 'off' : ''}"><input type="checkbox" data-c="suSongs:${l}" ${{ checked: !!u.songs[l] && !st.offline, disabled: st.offline }}><b>${L.name}</b><span class="su-n mono">${fmtN(L.songs)} songs</span><span class="sub">${dl ? `Downloading · ${dl.pct}%` : `${L.mb} to download`}${u.langs.includes(l) ? ' · Recommended' : ''}</span></label>`; };
    return html`${suHead('Bring your songs in', 'What you already have, and free songbooks to start with. Nothing comes in until you choose.')}
      <div class="su-songs"><div class="su-card ${f.rows.length ? 'su-found' : ''}"><div class="su-ch"><b>Already on this computer</b><span class="su-small">Song libraries, EasyWorship and SoftProjector songs, and song files</span></div>${mine}</div>
      <div class="su-card"><div class="su-ch"><b>Free songbooks</b><span class="su-small">From ${CATALOG.name}, kept on this computer apart from your own songs</span><button class="btn sm su-site" data-a="catSite">${CATALOG.site.replace(/^https?:\/\//, '')} ↗</button></div>
        ${st.offline ? html`<div class="su-warn"><i class="nk warn"></i><span>Not connected to the internet. The songs can be downloaded later, here or in Settings › Integrations.</span><button class="btn sm" data-a="suRetry">Try Again</button></div>` : ''}
        <div class="su-rows">${shown.map(row)}</div>
        </div></div>`;
  }
  // Bibles: every one there is. Shown: the recommended one in each of the church's languages and whatever is chosen; the rest
  // under More Bibles, by language, the church's languages first. Two languages: On top / Below. One: a plain choice of one.
  if (n === 3) {
    const all = suBibles(), two = u.langs.length > 1, rec = u.langs.map(suPick).filter(Boolean);
    const shown = rec.map(suBible).filter(Boolean), more = all.filter(b => !shown.some(x => x.id === b.id));
    const order = [...u.langs, ...new Set(all.map(b => b.lang))].filter((l, k, a) => a.indexOf(l) === k), groups = order.map(l => [l, more.filter(b => b.lang === l)]).filter(([, g]) => g.length);
    const tx = b => html`<span class="tx"><b>${b.name}</b><span>${suLangName(b.lang)} · ${b.built ? 'On this computer' : 'Downloads with Continue'}${rec.includes(b.id) ? html` · <em class="su-rec">Recommended</em>` : ''}</span></span>`;
    const row = b => two ? html`<div class="su-brow ${u.top === b.id || u.below === b.id ? 'on' : ''}">${tx(b)}<span class="seg su-bseg"><button class="${u.top === b.id ? 'on' : ''}" data-a="suBibleSet:top,${b.id}">On top</button><button class="${u.below === b.id ? 'on' : ''}" data-a="suBibleSet:below,${b.id}">Below</button></span></div>`
      : html`<label class="su-brow one ${u.top === b.id ? 'on' : ''}"><input type="radio" name="suBible" data-c="suBibleOne:${b.id}" ${{ checked: u.top === b.id }}>${tx(b)}</label>`;
    return html`${suHead(two ? 'Your Bibles' : 'Your Bible', two ? 'Passages show two translations, one above the other. Choose which goes on top and which below.' : 'Choose the translation passages show.')}
      <div class="su-split su-bsplit"><div class="su-blist">${shown.map(row)}
        <details class="su-bmore" ${{ open: !!u.bOthers }}><summary data-a="suBOthers">More Bibles <span class="su-n">${more.length}</span></summary>${groups.map(([l, g]) => html`<span class="cap">${suLangName(l)}</span>${g.map(row)}`)}</details>
        <p class="su-small">Each one to download is public domain or free to share; its terms are shown before it is installed.</p></div>
        <div>${suBiblePreview()}</div></div>`;
  }
  if (n === 4) {
    const card = (which, name, size, now) => html`<button class="su-scr ${now === name ? 'on' : ''}" data-a="suScreen:${which},${name}"><i class="su-scr-pic">${name.startsWith('In a window') ? '▭' : name.startsWith('No') || name === 'Not now' ? '—' : ''}</i><b>${name}</b><span>${size}</span></button>`;
    // Only one display (as built, 24 November): it is where the operator works, so the audience never covers it. The screen
    // waits in a window and goes to a TV or projector the moment one is plugged in; NDI is offered when it is installed.
    if (u.one) { const ndi = ndiState() !== 'none';
      return html`${suHead('Screens', `Only one display is connected (${u.one}). This is where you work, so the audience screen never covers it: the congregation sees it on a TV or projector.${ndi ? ' It can also be sent over NDI, to a stream or a video switcher.' : ''}`)}
        <h3 class="su-q">The congregation sees</h3>
        <div class="su-scrs">${card('aud', 'In a window for now', 'On a TV or projector as soon as one is plugged in', u.aud)}${ndi ? card('aud', 'Send over NDI', 'For a stream or a video switcher', u.aud) : ''}${card('aud', 'Not now', 'Choose in Settings later', u.aud)}</div>`; }
    return html`${suHead('Screens', 'Where the slides go. A screen goes there at once, so you can check.')}
      <h3 class="su-q">The congregation sees</h3>
      <div class="su-scrs">${SU_DISPLAYS.filter(([d]) => d !== u.stage || d === u.aud).map(([d, sz]) => card('aud', d, sz, u.aud))}${card('aud', 'In a window', 'Move it to a screen later', u.aud)}${card('aud', 'Not now', 'Choose in Settings later', u.aud)}</div>
      <h3 class="su-q">The band sees <span class="su-w">a stage screen, if you have one</span></h3>
      <div class="su-scrs">${SU_DISPLAYS.filter(([d]) => d !== u.aud).map(([d, sz]) => card('stage', d, sz, u.stage))}${card('stage', 'No stage screen', '', u.stage)}</div>
      ${/* NDI in the setup (the owner, 28 November: "the install ndi we can probably thow into the onboarding too"), a proposal: one
           key beside Identify Screens, at the foot of the step where the slides' destinations are chosen, opening the same Install
           NDI window. No step of its own: most churches never need NDI, and a newcomer can't judge a step about it. One row, so
           the step still fits a 1100 × 700 window. */''}
      <div class="su-id"><button class="btn" data-a="identify">Identify Screens</button>${ndiState() === 'none' ? html`<button class="btn" data-a="ndiIn:open" title="NDI sends the slides over your network, to a live stream or another computer. It’s free.">Install NDI…</button>` : html`<span class="su-ndi-ok"><i class="led lit"></i>NDI ${ndiUp().v} is installed</span>`}
        <span class="su-small">Identify shows each screen’s name on it. ${ndiState() === 'none' ? 'NDI sends the slides over your network, for a live stream; it can be added later too.' : 'A screen can be sent over your network: choose NDI for it in Settings › Screens.'}</span></div>`;
  }
  // Ready: what is set, with a way back to each; what was skipped or still needs doing says so. Anonymous reports are its last
  // line (the owner, 26 November: "fold into last step"; the app had them as a step of their own, 25 November): on unless turned
  // off, with its switch where the others have Change; where the computer's region is the EU, the EEA or the UK they start off
  // and the line invites turning them on. What is never sent is said on the line itself; the next report, whole, and the
  // privacy page are in the fold under the list.
  const st = catState(), dl = Object.keys(st.dl), fail = Object.keys(st.fail), kept = CAT_LANGS.filter(l => catHave()[l]);
  const item = (i, label, text, warn = false, act = null, none = false) => html`<div class="su-done ${warn ? 'warn' : ''}"><i class="su-di">${warn ? html`<i class="nk warn"></i>` : none ? '–' : I.check}</i><span class="cap">${label}</span><span class="su-dt">${text}</span>${act || html`<button class="btn sm" data-a="suStep:${i}">Change</button>`}</div>`;
  const brought = u.brought ? `${fmtN(u.brought.songs)} songs from this computer, in ${u.brought.libs} ${u.brought.libs === 1 ? 'library' : 'libraries'}` : '';
  const songsText = fail.length ? html`<span>${fail.map(l => `${CATALOG.langs[l].en} songs didn’t download: ${st.fail[l]}`).join('; ')}.</span>`
    : kept.length || dl.length ? html`<span>${fmtN(kept.concat(dl).reduce((n, l) => n + CATALOG.langs[l].songs, 0))} songs from ${CATALOG.name}${dl.length ? html` · <b class="su-pct">${Math.round(dl.reduce((n, l) => n + st.dl[l].pct, 0) / dl.length)}%</b>` : ''}</span>` : 'None yet. Your own songs, or the catalog’s, can come in at any time.';
  const prev = suPreview(), r = reportsSet();
  const repKey = html`<button class="btn sm ${r.on ? 'onkey' : ''}" data-a="reportsOn" aria-label="Send anonymous reports">${sw(r.on, 'On', 'Off')}</button>`;
  return html`${suHead('Ready for Sunday', 'Here is what is set. Everything can be changed in Settings at any time.')}
    <div class="su-ready"><div class="su-list">
      ${item(1, 'Languages', u.langs.length > 1 ? `${langName(u.langs[0])} on top, ${langName(u.langs[1])} below` : langName(u.langs[0] || 'en'))}
      ${item(2, 'Songs', brought ? html`<span>${brought}${kept.length || dl.length ? ' · ' : ''}</span>${kept.length || dl.length ? songsText : ''}` : songsText, fail.length > 0, fail.length ? html`<button class="btn sm" data-a="suRetry">Try Again</button>` : null, !fail.length && !kept.length && !dl.length && !brought)}
      ${item(3, 'Bibles', (b => b.length > 1 ? `${b[0]} on top, ${b[1]} below` : b[0] || 'None yet')([u.top, u.below].map(suBible).filter(Boolean).map(b => b.name)) + (u.skipped[3] ? ' (the recommended)' : ''))}
      ${u.skipped[4] || u.aud === 'Not now' ? item(4, 'Screens', 'No screen chosen yet: slides won’t show anywhere until one is.', true, html`<button class="btn sm" data-a="suStep:4">Choose</button>`)
        : item(4, 'Screens', `The congregation: ${u.aud}${u.stage && !u.stage.startsWith('No') ? ` · the band: ${u.stage}` : ''}`)}
      ${item(0, 'Keys', `${spWill(u).style === 'softprojector' ? 'SoftProjector’s keys' : 'Standard keys'}${spWill(u).mark ? ' · * * * at a song’s end' : ''}`)}
      ${item(0, 'Reports', r.startsOff ? 'Off until turned on; they help us fix problems. Never your songs, Bible text, file names or anything about you.' : 'Anonymous: speeds and crashes. Never your songs, Bible text, file names or anything about you.', false, repKey, !r.on)}
    </div><figure class="su-prev"><div class="su-prev-pic">${prev}</div><figcaption class="su-small">How songs will look. Change the look in Edit › Themes.</figcaption></figure></div>
    ${suFolds()}
    ${u.again ? '' : html`<p class="su-tips"><b>Click a slide</b> to put it on screen, <b>Space</b> for the next, <b>Esc</b> to ${spWill(u).style === 'softprojector' ? 'clear the slide' : 'clear'}. Later, in Settings: <b>Phone remote</b>, to run the slides from a phone. Click <b>?</b> at the top right for Quick Help.</p>`}`;      // the first-timer's tips; run again from Settings, the sheet leaves them out
}
// Ready's two folds side by side, one line, and the open one's words across the whole width under them: what the computer will
// ask (none on Linux), and what the reports send. One open at a time; a fold's key keeps its size open or closed.
const suFolds = () => { const f = state.su.fold, ks = [suAsksTitle() && ['asks', suAsksTitle()], ['reports', 'What the reports send']].filter(Boolean);
  return html`<div class="su-folds">${ks.map(([k, t]) => html`<button class="su-fsum ${f === k ? 'open' : ''}" data-a="suFold:${k}" aria-expanded="${f === k ? 'true' : 'false'}">${t}</button>`)}</div>
    ${f === 'asks' && suAsksTitle() ? suAsks() : f === 'reports' ? suReports() : ''}`; };
A.suFold = ([k]) => { state.su.fold = state.su.fold === k ? null : k; suOpen();
  const f = state.su.fold && $('sheet').querySelector('.su-folds'); if (f) f.scrollIntoView({ block: 'start' }); };      // an opened fold is brought into view
// What the reports send: the next one, whole, with Copy, and the privacy page (in Settings › About too)
const suReports = () => html`<div class="su-asks su-repf"><p class="su-small">Anonymous reports: the kind of computer, speeds and crashes. The next report, as it stands now: this is all of it, nothing else is sent with it. Change it later in Settings › About.</p>
    <div class="st-coderow"><pre class="mono">${reportsSample()}</pre><button class="btn sm" data-a="reportsCopy">${keepWidth(state.reportsCopied ? 1 : 0, ['Copy', 'Copied'])}</button></div>
    <p class="su-small"><button class="btn sm" data-a="say:The privacy page opens in the browser">Read the privacy page</button></p></div>`;
// What the computer will ask, and why (the app's setup.asks.*): said once at the end, where it can be read calmly; Linux asks nothing
const suAsksTitle = () => APPLE ? 'What macOS will ask' : WINDOWS ? 'What Windows will ask' : '';
const suAsks = () => APPLE ? html`<div class="su-asks"><p class="su-small">macOS asks before an app does some things. When these come up, choose Allow or OK:</p>
    <ul><li><b>Local Network</b><span>When a screen is sent over NDI (to a stream or a video switcher). Without it, NDI can’t be seen on the network.</span></li>
      <li><b>Files in your Documents folder</b><span>When SoftPresenter looks for songs or opens songs, pictures and videos kept there.</span></li>
      <li><b>Controlling the app that opens a presentation</b><span>The first time you bring a presentation in as pictures, SoftPresenter asks an app on this Mac that can open it to draw its slides.</span></li></ul>
    <p class="su-small">SoftPresenter never asks for your password. If you chose Don’t Allow by mistake, change it in System Settings › Privacy &amp; Security.</p></div>`
  : WINDOWS ? html`<div class="su-asks"><p class="su-small">Windows asks once, before other computers and phones can reach SoftPresenter. When it comes up, choose Allow:</p>
    <ul><li><b>Windows Defender Firewall</b><span>The first time a screen is sent over NDI, or Remote Control is switched on. Choose Allow for private networks.</span></li></ul>
    <p class="su-small">If you chose Cancel by mistake, allow SoftPresenter in the Windows firewall’s settings.</p></div>` : '';
// John 3:16 in the translations chosen, as passages will show (one still to download shows once it is in).
function suBiblePreview() {
  const u = state.su, chosen = [u.top, u.below].filter(Boolean), ids = chosen.filter(id => BIBLE_DATA.bibles[id] && bibleText(id, 'John', 3, 16)), one = ids.length === 1;
  if (!ids.length) return chosen.length ? html`<figure class="su-prev su-bprev"><div class="su-prev-pic su-prev-wait"><span>${(suBible(chosen[0]) || {}).name}</span><span>John 3:16 shows here once it is downloaded</span></div></figure>` : '';
  const objs = ids.flatMap((id, n) => [{ id: 'suv' + n, kind: 'text', name: 'Verse', role: n ? 'verse2' : 'verse1', text: bibleText(id, 'John', 3, 16), opacity: 1, ...(one ? { frame: { x: 160, y: 200, w: 1600, h: 560 }, style: { size: 92, align: 'center', valign: 'middle' } } : {}) },
    { id: 'sur' + n, kind: 'text', name: 'Reference', role: n ? 'ref2' : 'ref1', text: refTitle({ book: 'John', chapter: 3, from: 16, to: 16 }, id), opacity: 1, ...(one ? { frame: { x: 160, y: 800, w: 1600, h: 100 }, style: { size: 52, align: 'center' } } : {}) }]);
  const later = chosen.filter(id => !ids.includes(id)).map(id => (suBible(id) || {}).name).filter(Boolean);
  return html`<figure class="su-prev su-bprev"><div class="su-prev-pic">${thumb({ id: 'su-bible', group: '', label: '', objects: objs, bible: true }, { kind: 'bible' })}</div><figcaption class="su-small">John 3:16, as passages will show${later.length ? ` (${later.join(', ')} once downloaded)` : ''}.</figcaption></figure>`;
}
const isMac = () => APPLE;      // ?keys=pc and ?os= show the other systems
const suAgo = t => { const d = Math.round((Date.now() - t) / 864e5); return d <= 0 ? 'today' : d === 1 ? 'yesterday' : `${d} days ago`; };
// A slide in the chosen languages, from the sample catalog song.
function suPreview() {
  const u = state.su, c = CATALOG.songs.find(x => x.key === ({ ru: 'ru1', en: 'en1', uk: 'uk1', es: 'es1' }[u.langs[0] || 'en'] || 'en1')), up = u.langs[1] ? catLineUp(c, u.langs[1]) : null;
  return thumb(slide(c.groups[1][1], c.groups[1][2], up ? up.lines[1] : ''), { kind: 'songs' });
}
const suProgress = () => { const st = catState(), dl = Object.keys(st.dl); if (!dl.length) return '';
  return html`<i class="su-dl">↓</i>${dl.map(l => `${CATALOG.langs[l].en} songs ${st.dl[l].pct}%`).join(' · ')}`; };

A.suLang = ([l]) => { const u = state.su; u.langs = u.langs.includes(l) ? u.langs.filter(x => x !== l) : [...u.langs, l]; if (!(l in u.songs)) u.songs[l] = !catHave()[l]; suOpen(); };
C.suOrder = (v, [which]) => { const u = state.su, i = +which, j = u.langs.indexOf(v); if (j < 0 || j === i) return; [u.langs[i], u.langs[j]] = [u.langs[j], u.langs[i]]; suOpen(); };
function suLangsDone() {      // the languages choose the Bibles recommended: the first in each language, top and below
  const u = state.su;
  if (!u.top || (suBible(u.top) || {}).lang !== u.langs[0]) u.top = suPick(u.langs[0]);
  if (u.langs[1] && (!u.below || (suBible(u.below) || {}).lang !== u.langs[1])) u.below = suPick(u.langs[1]);
  if (!u.langs[1]) u.below = null;
}
C.suSongs = (v, [l]) => { state.su.songs[l] = v; suOpen(); };
C.suLinked = v => { DOC.settings.catLinked = v; };
A.suLook = () => { state.su.looked = true; suOpen(); };
A.suRemove = ([l]) => catRemove(l, suOpen);
// Taking a language's songs off asks first: Undo can't download them again.
function catRemove(l, then) { const L = CATALOG.langs[l];
  openSheet({ title: `Remove the ${L.en} songs?`, body: html`<p class="ui-p">${fmtN(L.songs)} songs from ${CATALOG.name} come off this computer and out of find. They can be downloaded again. Songs already in your library stay.</p>`,
    buttons: [{ t: 'Cancel', f: () => { then(); return false; } }, { t: 'Remove', primary: true, f: () => { delete catHave()[l]; toast(`${L.en} songs from ${CATALOG.name} are off this computer`); then(); return false; } }] }); }
A.suRetry = () => { const st = catState(); st.offline = false; const again = Object.keys(st.fail); st.fail = {}; again.forEach(catDownload); suOpen(); };
A.suBibleSet = ([which, id]) => { const u = state.su; if (which === 'below' && u.below === id) u.below = null; else { if (u[which === 'top' ? 'below' : 'top'] === id) u[which === 'top' ? 'below' : 'top'] = u[which]; u[which] = id; } suOpen(); };
A.suBOthers = () => { state.su.bOthers = !state.su.bOthers; };
C.suBibleOne = (v, [id]) => { if (v) { state.su.top = id; state.su.below = null; suOpen(); } };
// Look on This Computer: the same finder as Settings › Song files, its rows in the setup
A.suFind = () => { const f = state.su.find; Object.assign(f, { phase: 'searching', rows: [], picked: {}, where: 'Documents' }); suOpen(); const all = state.findNone ? [] : FIND_SAMPLE.map(r => ({ ...r, here: state.su.again ? r.here : 0 })), where = FIND_PLACES;
  let k = 0; const tick = () => { if (!state.su || f.phase !== 'searching') return; f.where = where[Math.min(k, where.length - 1)]; if (all[k]) { f.rows.push(all[k]); if (!all[k].why && fsNew(all[k])) f.picked[all[k].id] = true; }
    k++; if (k > Math.max(all.length, where.length)) f.phase = f.rows.length ? 'results' : 'none'; if (state.su.step === 2) suOpen(); if (f.phase === 'searching') setTimeout(tick, 380); }; setTimeout(tick, 380); };
A.suFindStop = () => { const f = state.su.find; f.phase = f.rows.length ? 'results' : 'none'; suOpen(); };
C.suFindPick = (v, [id]) => { state.su.find.picked[id] = !!v; suOpen(); };
function suBringIn(rows) { const n = rows.reduce((k, r) => k + fsNew(r), 0); state.su.brought = { songs: n, libs: rows.length }; toast(`${fmtN(n)} songs are coming in from ${rows.length} ${rows.length === 1 ? 'library' : 'libraries'}`); }
A.suScreen = ([which, name]) => { state.su[which] = name; suOpen(); };
function suTest() { const d = decks().find(x => x.song && x.seq && x.seq.length); if (d) go(d.key, 0); toast(state.su.aud === 'Not now' ? 'A test slide is up, but no screen is chosen to show it' : `A test slide is on ${state.su.aud}. Esc clears it`); }
function suFinish() {
  const u = state.su;
  mutate(() => { DOC.settings.langs = [...u.langs]; DOC.settings.setupDone = true;
    if (u.sp != null && u.sp !== u.spWas) { setKeyStyle(u.sp ? 'softprojector' : 'softpresenter'); DOC.settings.endMark = u.sp; }      // only a changed answer
    const rows = B().rows; if (!u.skipped[2]) { if (u.top && BIBLE_DATA.bibles[u.top]) rows[0].bible = u.top; if (u.below && BIBLE_DATA.bibles[u.below]) { if (rows[1]) rows[1].bible = u.below; else rows.push({ bible: u.below, verse: 'verse2', ref: 'ref2' }); } else if (!u.below) rows.splice(1); } });      // the Bible page's translations line: skipped, it stays as it was
  if (Object.keys(catState().dl).length) toast(`Downloading songs from ${CATALOG.name}. You can start; they become findable as they arrive.`);
}
// A download: carries on behind the setup, and after it, with its progress; a notice says when the songs can be found.
function catDownload(l) {
  const st = catState(); if (st.dl[l] || catHave()[l]) return;
  st.dl[l] = { pct: 0 }; const step = Math.max(4, Math.round(40 / Math.max(1, CATALOG.langs[l].songs / 3000)));
  const tick = () => { const d = st.dl[l]; if (!d) return; d.pct = Math.min(100, d.pct + step);
    if (d.pct >= 100) { delete st.dl[l]; st.have[l] = { at: Date.now() }; toast(`${fmtN(CATALOG.langs[l].songs)} ${CATALOG.langs[l].en} songs from ${CATALOG.name} can be found now`); if (state.mode === 'show' && !state.sheet) renderShowLeft(); }
    const p = $('suProgress'); if (p) put(p, suProgress()); const pct = document.querySelector('.su-pct'); if (pct && state.su) { const dl = Object.keys(st.dl); pct.textContent = dl.length ? Math.round(dl.reduce((n, x) => n + st.dl[x].pct, 0) / dl.length) + '%' : 'done'; }
    if (st.dl[l]) setTimeout(tick, 350); };
  setTimeout(tick, 350);
}

// Settings › Integrations: the catalog's languages, updates and credit. Nothing names it on the audience's screens unless chosen.
function catCard(card) {
  // The songbooks in three groups, as the app has them (24 November, 0a0212e): those on this computer, those recommended
  // (the church's languages; the app recommends the operator's language until it asks which languages the church shows),
  // then the other languages
  const st = catState(), langs = CAT_LANGS.filter(l => CATALOG.langs[l].songs), have = catHave();
  const church = DOC.settings.langs && DOC.settings.langs.length ? DOC.settings.langs : ['en'];
  const row = l => { const L = CATALOG.langs[l], got = have[l], dl = st.dl[l];
    return stLine(L.name, got ? html`<button class="btn" data-a="say:Checking ${L.en} songs for changes">Update Now</button><button class="btn" data-a="catDrop:${l}">Remove</button>` : dl ? html`<span class="sub">Downloading · ${dl.pct}%</span>` : html`<button class="btn" data-a="catGet:${l}">Download</button>`,
      got ? `${fmtN(L.songs)} songs · checked ${suAgo(got.at)}` : `${fmtN(L.songs)} songs · ${L.mb} to download · ${L.disk} on this computer`); };
  const group = (title, ls) => ls.length ? html`<div class="st-group"><span class="cap">${title}</span>${ls.map(row)}</div>` : '';
  return card(CATALOG.name, 'Free songbooks, one for each language', [
    group('On this computer', langs.filter(l => have[l])), group('Recommended', langs.filter(l => !have[l] && church.includes(l))), group('Other languages', langs.filter(l => !have[l] && !church.includes(l))),
    stLine('Second language', onoff(DOC.settings.catLinked !== false, 'catLinkedSet'), 'A song’s version in your second language comes along below it, group by group, when it has one'),
    stLine('Name it in the copyright line', onoff(!!DOC.settings.catCredit, 'catCreditSet'), `Adds “Songs: ${CATALOG.name}” where the copyright line shows, on the audience’s screens. Off unless you choose it`),
    html`<p class="lede" style="margin:10px 0 12px">Songs you haven’t changed are brought up to date about once a month, never while something is on screen. A song you changed is never overwritten: its details say when a newer version is there.</p>`],
    html`<button class="btn sm" data-a="catSite">${CATALOG.site} ↗</button>`);
}
A.catGet = ([l]) => { catDownload(l); render(); };
A.catDrop = ([l]) => catRemove(l, () => { closeSheet(); render(); });
A.catLinkedSet = () => mutate(() => { DOC.settings.catLinked = DOC.settings.catLinked === false; });
A.catCreditSet = () => mutate(() => { DOC.settings.catCredit = !DOC.settings.catCredit; });
