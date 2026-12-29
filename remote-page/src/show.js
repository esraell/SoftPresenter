// Show: the library and playlists on the left, the slides in the middle, the media bin under them.
'use strict';

VIEWS.show = { left: renderShowLeft, centre: renderShowCentre };

/* ───────── left: where the songs come from, then what is in it ───────── */
const srcName = () => state.src.type === 'pl' ? playlist().name : state.src.type === 'vox' ? 'VoxLive' : state.src.type === 'cat' ? CATALOG.name : state.src.id === 'all' ? 'All Songs' : byId(DOC.libraries, state.src.id).name;
const librarySongs = () => state.src.id === 'all' ? DOC.songs.filter(s => !s.notInLibrary) : byId(DOC.libraries, state.src.id).songs.map(songById).filter(Boolean);
const voxReady = () => DOC.voxlive.connected && DOC.voxlive.screens.length > 0;

const canMake = () => !onApp() || atBox();      // a new presentation: at a Room box a page may make one, elsewhere it is done at the computer and the key isn't there
function renderShowLeft() {
  if (typeof phPageDraw === 'function' && phPageDraw()) return;      // the phone: one item open, on its own page
  if (waits(renderShowLeft)) return;
  const f = state.filter.trim().toLowerCase(), hit = t => !f || t.toLowerCase().includes(f);
  const dots = (kind, id) => !hasMenu(kind) ? '' : html`<button class="iconbtn sh-dots" data-a="menu:${kind},${id}" aria-label="More">${I.more}</button>`;
  const itemMore = key => hasMenu('item') ? html`<span class="sh-rowmore" data-a="menu:item,${key}" title="More">${I.more}</span>` : '';
  const plural = (n, w) => `${n} ${w}${n === 1 ? '' : 's'}`;
  // One row of the chooser: a mark for what kind of thing it is, its name, what is in it, and a tick on the one that is open
  const src = (type, id, name, sub, menu = '') => { const on = state.src.type === type && state.src.id === id;
    return html`<div class="sh-src ${type} ${on ? 'on' : ''}"><button class="rowbtn" data-a="src:${type},${id}"><span class="sh-mark">${type === 'pl' ? I.playlist : type === 'cat' ? I.catalog : I.library}</span><span class="t ${type === 'lib' && id === 'all' ? 'sh-allnm' : ''}">${name}</span>${sub && html`<span class="meta mono" title="${sub}">${sub.split(' ')[0]}</span>`}${on ? html`<span class="sh-open">${I.check}</span>` : ''}</button>${menu}</div>`; };
  const panel = html`<div class="sh-panel ${state.srcMenu ? '' : 'closed'}">
    <div class="sect-h"><span class="cap">Playlists</span><span class="sh-what">a service, in order</span><button class="iconbtn" data-a="newPlaylist" title="New playlist">${I.plus}<span class="ph-word">New</span></button></div>
    ${DOC.playlists.map(p => src('pl', p.id, p.name, plural(Number.isInteger(p.count) ? p.count : p.items.filter(i => i.kind !== 'header').length, 'item'), dots('pl', p.id)))}
    <div class="sect-h sh-second"><span class="cap">Song libraries</span><span class="sh-what">every song you keep</span>${onApp() ? '' : html`<button class="iconbtn" data-a="newLibrary" title="New library">${I.plus}<span class="ph-word">New</span></button>`}</div>
    ${src('lib', 'all', 'All Songs', plural(Number.isInteger(DOC.songCount) ? DOC.songCount : DOC.songs.length, 'song'))}
    ${DOC.libraries.map(l => src('lib', l.id, l.name, l.count === null ? '' : plural(Number.isInteger(l.count) ? l.count : l.songs.length, 'song'), dots('lib', l.id)))}
    ${catOn() ? html`<div class="sect-h sh-second"><span class="cap">Song catalog</span><span class="sh-what">free songs to find</span></div>${src('cat', 'wla', CATALOG.name, `${fmtN(catCount())} songs`)}` : ''}
    ${state.getOld || onApp() ? '' : html`<div class="sect-h sh-second"><span class="cap">Add songs</span></div>
    <div class="sh-get">${[['importFolder', 'Import Folder…', 'Folders become libraries', html`<path d="M1.75 12V4.4c0-.6.5-1.1 1.100-1.100h2.900l1.500 1.600h5.900c.6 0 1.100.5 1.100 1.100V12c0 .6-.5 1.100-1.100 1.100H2.850c-.6 0-1.100-.5-1.100-1.100z"/><path d="M8 7.200v3.600M6.300 9.200 8 10.900l1.700-1.700"/>`],
      ['freeSongbooks', 'Free Songbooks…', 'Shared by churches', html`<path d="M4.200 2.250h7.600c.6 0 1.100.5 1.100 1.100v9.300c0 .6-.5 1.100-1.100 1.100H4.600c-.8 0-1.500-.7-1.500-1.500V3.350c0-.6.5-1.100 1.100-1.100zM5.700 2.250v11.500"/><path d="M9.300 5.700v3.800M7.700 8l1.600 1.600L10.900 8"/>`]].map(([a, t, sub, d]) =>
      html`<button class="sh-getb" data-a="${a}"><span class="sh-mark"><svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">${d}</svg></span><span class="sh-nm"><span class="t">${t}</span><span class="meta">${sub}</span></span></button>`)}</div>`}</div>`;
  let rows = '', add = '';
  if (state.src.type === 'pl') {
    let n = 0; const ic = { passage: I.book, media: I.film, mediaPlaylist: I.loop, placeholder: I.slot };
    /* The list's kind pictures, drawn again (approved 10 December; the owner, 9 December: "i like the original better, but
       on original i would update the icons beside the thing like the vidoe icon and loop icon and so on") */
    if (state.listLook === 'i') { const g = b => html`<svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">${b}</svg>`, fr = html`<rect x="1.75" y="3.25" width="12.5" height="9.5" rx="2.2"/>`;
      Object.assign(ic, { media: g(html`${fr}<path d="M6.7 5.9v4.2l3.5-2.1z" fill="currentColor" stroke-width="1"/>`), picture: g(html`${fr}<circle cx="5.3" cy="6.4" r="1"/><path d="M2.3 11.4l3.2-2.8 2.1 1.8 2.5-2.7 3.5 3.5"/>`),
        mediaPlaylist: g(html`<path d="M2.6 7.4V6.5A2.5 2.5 0 0 1 5.1 4h7.3M10.6 2.2 12.5 4l-1.9 1.8M13.4 8.6v.9a2.5 2.5 0 0 1-2.5 2.5H3.6M5.4 13.8 3.5 12l1.9-1.8"/>`),
        passage: g(html`<path d="M8 4.4C6.6 3.4 4.4 3.1 2 3.5v8.3c2.4-.4 4.6-.1 6 .9 1.400-1 3.600-1.300 6-.9V3.500c-2.400-.4-4.600-.1-6 .9zM8 4.400v8.300"/>`),
        placeholder: g(html`<rect x="2.5" y="2.5" width="11" height="11" rx="2.4" stroke-dasharray="2.1 2.3"/><path d="M8 5.900v4.200M5.900 8h4.200"/>`) }); }
    rows = decks().map(d => {
      const pk = itemSel(), multi = pk.length > 1, rowCls = multi ? (pk.includes(d.key) ? (state.openItem === d.key ? 'on' : 'pickd') : state.openItem === d.key ? 'opn' : '') : state.openItem === d.key ? 'on' : '';
      if (d.kind === 'header') return hit(d.title) ? html`<button class="sh-hrow cap ${multi && pk.includes(d.key) ? 'pickd' : ''}" data-a="openItem:${d.key}" data-m="item:${d.key}" draggable="true" data-drag="item:${d.key}"><span class="hn">${d.title}</span>${itemMore(d.key)}</button>` : '';
      n++; if (!hit(d.title)) return '';
      const live = state.live && state.live.deck === d.key && !!state.on, ver = d.item && d.item.version && byId(DOC.versions, d.item.version);
      return html`<div class="item ${live ? 'live' : ''} ${state.dropped === d.key ? 'dropped' : ''} ${d.kind === 'missing' || (d.kind === 'media' && !d.media) ? 'gone' : ''}"><button class="rowbtn ${rowCls}" data-a="openItem:${d.key}" data-m="item:${d.key}" draggable="true" data-drag="item:${d.key}">
        <span class="num mono">${two(n)}${ver ? html`<i class="sh-vbadge ${verLive(d) ? 'on' : ''}" title="Shows with the ${ver.name} version">${I.theme}</i>` : ''}</span><span class="t"><span class="tt">${d.title}</span>${d.slot ? html`<i class="sh-slot">${d.slot}</i>` : ''}${d.kind === 'missing' ? html` <i class="sh-slot">missing</i>` : ''}</span>
        ${ic[d.kind] ? html`<span class="ico" title="${{ passage: 'A Bible passage', media: d.media && !d.media.video ? 'A picture' : 'A video', mediaPlaylist: 'A media playlist, played in turn', placeholder: 'An empty place' }[d.kind]}">${d.kind === 'media' && d.media && !d.media.video && ic.picture || ic[d.kind]}</span>` : ''}${itemMore(d.key)}${phRowEnd(d)}</button></div>`;
    });
    add = hasMenu('addItem') ? html`<button class="btn sh-add" data-a="menu:addItem">${I.plus} Add to playlist</button>` : '';
  } else if (state.src.type === 'lib') {
    const order = state.songOrder || 'listed', listed = librarySongs().filter(s => hit(s.title) || s.slides.some(sl => hit(allWords(sl))));
    if (order === 'az') listed.sort((a, b) => a.title.localeCompare(b.title, undefined, { numeric: true, sensitivity: 'base' })); const count = s => s.loaded === false ? 0 : s.slides.length; if (order === 'slides') listed.sort((a, b) => count(b) - count(a));
    const inLib = id => (DOC.libraries.find(l => l.songs.includes(id)) || {}).name;
    rows = listed.length ? listed.map(s =>
      html`<div class="item ${state.live && state.live.deck === 'lib-' + s.id && state.on ? 'live' : ''}"><button class="rowbtn ${state.openSong === s.id ? 'on' : ''} ${state.songPick.includes(s.id) ? 'pickd' : ''}" data-a="openSong:${s.id}" data-m="song:${s.id}" draggable="true" data-drag="song:${s.id}"><span class="ico">${I.song}</span><span class="t"><span class="tt">${s.title}</span>${state.changedOutside === s.id ? html`<i class="sh-slot sh-chg">changed</i>` : ''}${state.src.id === 'all' && inLib(s.id) ? html`<i class="sh-slot">${inLib(s.id)}</i>` : ''}</span><span class="meta mono">${count(s) || ''}</span>${hasMenu('song') ? html`<span class="sh-rowmore" data-a="menu:song,${s.id}" title="More">${I.more}</span>` : ''}${phRowEnd(null)}</button></div>`)
      : html`<div class="sh-none">${f ? 'No songs match' : 'No songs here yet. Make one, import some, or drag songs onto this library’s name.'}</div>`;
    add = html`<div class="sh-order"><span class="cap">Order</span>${seg([['listed', 'As listed'], ['az', 'A–Z'], ['slides', 'Longest']], order, 'songOrder')}</div>${canMake() ? html`<button class="btn sh-add" data-a="newSong" title="New Song or New Slides: from words, blank slides or files">${I.plus} New</button>` : ''}`;
  } else if (state.src.type === 'cat') ({ rows, add } = catLeft(hit));
  else rows = html`<div class="sh-none">The church’s VoxLive screens, one slide each. Click one to put its live captions on the screens.</div>`;
  put('left', html`<div class="sect items"><div class="sect-h"><span class="cap">${state.src.type === 'pl' ? 'Playlist' : state.src.type === 'vox' ? 'Integration' : state.src.type === 'cat' ? 'Song catalog' : 'Library'}</span>${hasMenu('importMenu') ? html`<button class="iconbtn" data-a="menu:importMenu" title="Import songs or slides">${svg('M6.500 2v6.500M4 6l2.500 2.500L9 6M2.500 10.500h8')}</button>` : ''}</div>
    <button class="plbtn ${state.srcMenu ? 'open' : ''}" data-a="srcMenu" title="Choose a library or playlist (${keyText('⌘P')})"><i class="sh-kind ${state.src.type === 'pl' ? 'pl' : state.src.type === 'cat' ? 'cat' : 'lib'}">${state.src.type === 'pl' ? I.playlist : state.src.type === 'cat' ? I.catalog : I.library}</i><span>${srcName()}</span><span class="chev">${I.chev}</span>${phLinesHere() ? html`<i class="pn-key pn-chg" data-say>Change</i>` : ''}</button>${panel}${rows}</div>
    <div class="sh-foot">${add}<input class="search" placeholder="Filter" data-i="filter" value="${state.filter}"></div>`);
  fitTitles(document.getElementById('left'));
}
// A list row's title takes up to two lines, broken where the chosen row's heavier weight (600) breaks them, so a row keeps its
// height whether it is chosen or not. A title still too long ends in … on its second line and shows whole in the row's tooltip.
// A tag after the title (missing, changed, a library's name) never shortens it: it follows the last line where there is room,
// takes a line of its own under a one-line title, and otherwise is left to the tooltip. The app lays its rows out the same way.
const titleRuler = document.createElement('canvas').getContext('2d');
function twoLines(text, room) {
  const fits = s => titleRuler.measureText(s).width <= room;
  if (fits(text)) return { lines: [text], cut: false };
  let first = '';
  for (const w of text.split(' ')) { const more = first ? `${first} ${w}` : w; if (fits(more)) first = more; else break; }
  if (!first) { let n = 1; while (n < text.length && fits(text.slice(0, n + 1))) n++; first = text.slice(0, n); }      // one word longer than the line: cut by letters
  const rest = text.slice(first.length).trimStart();
  if (fits(rest)) return { lines: [first, rest], cut: false };
  let n = rest.length; while (n > 0 && !fits(`${rest.slice(0, n).trimEnd()}…`)) n--;
  return { lines: [first, `${rest.slice(0, n).trimEnd()}…`], cut: true };
}
const titleTags = new WeakMap();      // a title's tags, kept so that it can be laid out again when its room changes
// Every title is put as drawn first, then all are measured, and then all are fitted: measured between two changes, each row would have the
// browser lay the whole list out again, and All Songs with thousands of songs stood still for minutes.
function fitTitles(root) {
  const rows = [...root.querySelectorAll('.rowbtn .tt')].map(tt => {
    const t = tt.parentElement, row = t.closest('.rowbtn');
    if (!tt.dataset.full) { tt.dataset.full = tt.textContent.replace(/\s+/g, ' ').trim(); titleTags.set(tt, [...t.querySelectorAll(':scope > .sh-slot')]); }
    const full = tt.dataset.full, tags = titleTags.get(tt);
    tt.textContent = full; t.append(...tags); t.classList.remove('two'); row.removeAttribute('title');
    return { tt, t, row, full, tags };
  });
  for (const r of rows) {
    r.room = r.t.clientWidth; if (r.room <= 0 || !r.full) continue;
    const cs = getComputedStyle(r.tt); r.font = `600 ${cs.fontSize} ${cs.fontFamily}`;
    r.tail = r.tags.reduce((w, g) => w + g.getBoundingClientRect().width + parseFloat(getComputedStyle(g).marginLeft || 0), 0);
  }
  let font = '';      // the ruler measures too: Safari brings every style up to date for each word it is asked about after a change
  for (const r of rows) {
    if (!r.font) continue;
    if (font !== r.font) titleRuler.font = font = r.font;
    Object.assign(r, twoLines(r.full, r.room)); r.lastFits = titleRuler.measureText(r.lines[r.lines.length - 1]).width + r.tail <= r.room;
  }
  for (const { tt, t, row, full, tags, lines, cut, lastFits } of rows) {
    if (!lines) continue;
    const line = text => { const ln = document.createElement('span'); ln.className = 'ln'; ln.textContent = text; return ln; };
    tt.replaceChildren(...lines.map(line));
    let left = [];
    if (tags.length && lastFits) tt.lastChild.append(...tags);
    else if (tags.length && lines.length === 1) { const own = line(''); own.classList.add('tags'); own.append(...tags); tt.append(own); }
    else if (tags.length) { left = tags.map(g => g.textContent); tags.forEach(g => g.remove()); }
    t.classList.toggle('two', tt.children.length > 1);
    if (cut || left.length) row.title = [full, ...left].join(' · ');
  }
}
// The room changes with the window (a tablet turned round, a window made narrower): the titles are fitted again, at most once a
// frame. Only their lines are redrawn, so a field being typed in keeps its place.
let refitting = 0;
addEventListener('resize', () => { if (!refitting) refitting = requestAnimationFrame(() => { refitting = 0; if (state.mode === 'show') { fitTitles(document.getElementById('left')); sizeTail(); } }); });
A.srcMenu = () => { state.srcMenu = !state.srcMenu; renderShowLeft(); };
/* The chooser's last part (drawn 13 December; the owner: "at the very bottom there are two buttons "import folder" "free
   songboooks", we need to make those buttons look good"). The app has them as two bare keys under the libraries: the one
   way in the window to File › Import Folder… and File › Free Songbooks… on Windows and Linux. Here they are their own part,
   "Add songs", as two keys in the chooser's own shape: a mark, the name, and a line saying what comes of it. */
A.importFolder = () => { state.srcMenu = false; renderShowLeft(); toast('The computer asks for a folder; each folder in it becomes a library'); };
A.freeSongbooks = () => { state.srcMenu = false; state.mode = 'settings'; state.setTab = 'integrations'; state.integ = 'wla'; render(); };
A.songOrder = ([o]) => { state.songOrder = o; renderShowLeft(); };
A.emptyAdd = ([what]) => { const it = M.addItem().find(x => x.t.startsWith({ song: 'A song', passage: 'A Bible', header: 'A header' }[what])); if (it) it.f(); };
A.src = ([type, id]) => {
  state.phFrom = null; state.src = { type, id }; state.srcMenu = false; state.filter = ''; state.picked = { deck: null, set: [] };
  deckCache = null;
  if (type === 'pl') state.openItem = (decks().find(d => d.slides && d.slides.length) || {}).key || null;
  if (type === 'lib' && !librarySongs().some(s => s.id === state.openSong)) state.openSong = (librarySongs()[0] || {}).id || null;
  if (type === 'cat') { deckCache = null; state.openCat = (catSongs().find(s => s.id === state.openCat) || catSongs()[0] || {}).id || null; }
  render(); 
};
// Picking items the Finder way (as the app has it, 21 November): a click picks one and is the anchor; Shift-click takes the
// range from the anchor, in place of what was picked; ⌘-click adds or takes away one and moves the anchor. Shift-↑/↓ and ⌘A too.
const itemIds = () => playlist().items.map(i => i.id);
const itemSel = () => { if (state.src.type !== 'pl') return []; const ids = itemIds(), p = (state.itemPick || []).filter(id => ids.includes(id)); return p.length ? p : state.openItem && ids.includes(state.openItem) ? [state.openItem] : []; };
const itemRange = (a, b) => { const ids = itemIds(), i = ids.indexOf(a), j = ids.indexOf(b); return i < 0 || j < 0 ? [b] : ids.slice(Math.min(i, j), Math.max(i, j) + 1); };
A.openItem = ([id, how], _el, ev) => {      // opening an item only brings it into view; nothing changes on the screens
  if (ev && (ev.metaKey || ev.ctrlKey)) { const p = itemSel(); state.itemPick = p.includes(id) ? p.filter(x => x !== id) : [...p, id]; state.itemAnchor = id; return renderShowLeft(); }
  if (ev && ev.shiftKey) { state.itemPick = itemRange(state.itemAnchor || state.openItem || id, id); state.itemCursor = id; return renderShowLeft(); }
  state.itemPick = [id]; state.itemAnchor = state.itemCursor = id; state.mediaPick = [];
  state.openItem = id; chosen(); state.picked = { deck: null, set: [] }; if (how === 'key') cueFirst(id); document.body.classList.remove('nav-open'); if (state.phTab === 'playlist' && !phLinesHere()) phGo('slides'); render();      // the phone opens it on a page of its own (phone-service.js)
  scrollToDeck(id); const el = $('deck-' + id); if (el) { el.classList.add('opened'); setTimeout(() => el.classList.remove('opened'), 1400); }
};
A.openSong = ([id], el, ev) => {
  if (ev && (ev.metaKey || ev.ctrlKey)) { state.songPick.includes(id) ? state.songPick.splice(state.songPick.indexOf(id), 1) : state.songPick.push(id); return renderShowLeft(); }
  if (ev && ev.shiftKey) { const list = librarySongs().map(s => s.id), a = list.indexOf(state.openSong), b = list.indexOf(id); state.songPick = list.slice(Math.min(a, b), Math.max(a, b) + 1); return renderShowLeft(); }
  state.songPick = []; state.openSong = id; chosen(); state.picked = { deck: null, set: [] }; deckCache = null; if (el === 'key') cueFirst('lib-' + id); if (state.phTab === 'playlist' && !phLinesHere()) phGo('slides'); render();      // on the phone a library's song opens its slides, as a service's item does
};
A.newLibrary = () => ask('New library', 'Name', '', v => mutate(() => { const l = { id: newId('lib'), name: v, songs: [] }; DOC.libraries.push(l); state.src = { type: 'lib', id: l.id }; state.srcMenu = false; }), { placeholder: 'Christmas' });
/* ───────── what is done to the playlists ───────── */
// Each change to a playlist is one of these, wherever it comes from: a menu, a drag, a key or the phone's page. Here they change the
// sample; on a page that runs the app remote.js sends the app its command in place of each.
const CHANGED_SINCE = 'That changed since this page last showed it. Look again, then try.';      // the app's own sentence for it
// Two playlists can have one name (a rename at the computer allows it): then it takes the place in the list to say which is meant.
const sameName = (a, b) => String(a).trim().toLowerCase() === String(b).trim().toLowerCase(), hasTwin = p => DOC.playlists.some(x => x !== p && sameName(x.name, p.name));
const itemOf = it => ({ id: newId('it'), ...it });
const afterOpen = (p = playlist()) => { const items = p.items, at = items.findIndex(i => i.id === state.openItem); return at < 0 ? items.length : at + 1; };      // right after the open item, else at the end
function playlistNew(name) { mutate(() => { const p = { id: newId('pl'), name, items: [] }; DOC.playlists.push(p); state.src = { type: 'pl', id: p.id }; state.srcMenu = false; state.openItem = null; }); }
function playlistNewWith(name, songs) { mutate(() => { DOC.playlists.push({ id: newId('pl'), name, items: songs.map(song => itemOf({ kind: 'song', song })) }); }); toast(`Added ${songs.length > 1 ? songs.length + ' songs' : songById(songs[0]).title} to ${name}.`); }
function playlistRename(id, name) { mutate(() => { byId(DOC.playlists, id).name = name; }); }
function playlistDelete(id) { mutate(() => { const p = byId(DOC.playlists, id), k = DOC.playlists.indexOf(p); DOC.playlists.splice(k, 1); if (state.src.type === 'pl' && state.src.id === id) state.src = { type: 'pl', id: (DOC.playlists[k - 1] || DOC.playlists[k] || DOC.playlists[0]).id }; }); }      // the one in front: the one before it opens, or the next if it was first
function songsInto(id, songs) { const p = byId(DOC.playlists, id); mutate(() => { songs.forEach(song => p.items.push(itemOf({ kind: 'song', song }))); }); toast(songs.length > 1 ? `Added ${songs.length} songs to ${p.name}.` : `Added ${songById(songs[0]).title} to ${p.name}.`); }
// Into a playlist (the one listed), at a place (0 the first; right after its open item, unless told)
function addItem(it, into = playlist().id, at = into === state.src.id ? afterOpen() : Infinity) { mutate(() => { const x = itemOf(it); byId(DOC.playlists, into).items.splice(at, 0, x); dropFlash(x.id); }); }
// The items together, in their order, so that the first of them ends up at `to`
function moveItems(ids, to) { mutate(() => { const L = playlist().items, moving = L.filter(i => ids.includes(i.id)), rest = L.filter(i => !ids.includes(i.id)); rest.splice(to, 0, ...moving); L.splice(0, L.length, ...rest); }); }
function fillItem(id, { song, media }) { mutate(() => { const it = itemById(id); if (media) { it.kind = 'media'; it.media = media; delete it.song; } else it.song = song; }); dropFlash(id); }
const newName = more => ({ placeholder: 'Sunday Morning', ...more, ...APP_KEEPS });
A.newPlaylist = () => ask('New playlist', 'Name', '', v => playlistNew(v), newName());
M.lib = ([id]) => { const l = byId(DOC.libraries, id); return [
  { t: 'Rename', f: () => renameAt(state.src.type === 'lib' && state.src.id === l.id ? '.plbtn > span' : `[data-a="src:lib,${l.id}"] .t`, l.name, v => mutate(() => { l.name = v; }), 'Rename library') },
  { sep: true }, { t: 'Delete Library', f: () => undoable(`Delete “${l.name}”?`, 'The songs stay in All Songs.', 'Delete', () => mutate(() => { DOC.libraries.splice(DOC.libraries.indexOf(l), 1); if (state.src.id === id) state.src = { type: 'lib', id: 'all' }; })) }]; };
M.pl = ([id]) => { const p = byId(DOC.playlists, id); return [
  { t: 'Rename', app: 'change', f: () => renameAt(state.src.type === 'pl' && state.src.id === p.id ? '.plbtn > span' : `[data-a="src:pl,${p.id}"] .t`, p.name, v => playlistRename(id, v), 'Rename playlist', 'Name', APP_KEEPS) },
  { t: 'Duplicate', f: () => mutate(() => { const c = clone(p); c.id = newId('pl'); c.name += ' copy'; c.items.forEach(i => { i.id = newId('it'); }); DOC.playlists.push(c); }) },
  { t: 'Export…', f: () => exportSheet(p.name, p.items.filter(i => i.song).map(i => i.song)) },
  { sep: true }, { t: 'Delete Playlist', app: 'password', dim: DOC.playlists.length === 1, f: () => playlistDelete(id) }]; };

/* ───────── playlist items ───────── */
const itemById = id => byId(playlist().items, id);
// An item set to show with a version: a pill with the version's name on its row, lit (on screen) while it is the one up
const verLive = d => !!(d.item && d.item.version && state.version && state.version.id === d.item.version && state.version.from === d.key && state.on);
const verPill = d => d.item && d.item.version && byId(DOC.versions, d.item.version) ? html`<i class="sh-ver ${verLive(d) ? 'on' : ''}" title="Shows with the ${versionName(d.item.version)} version">${versionName(d.item.version)}</i>` : '';
// The easy way to set it: a version button among the song's (or passage's) title-bar tools, lit when one is set; one click
// opens the choice. Shown only when a theme has a version.
// A screen that is touched, not clicked (a phone or a tablet; 22 December, the review of the phone view): its keys say Tap.
const touchSay = (click, tap) => matchMedia('(hover: none)').matches ? tap : click;
const verTool = d => !DOC.versions.length || !d.item ? '' : html`<button class="iconbtn ${d.item.version ? 'vset' : ''} ${verLive(d) ? 'vlive' : ''}" data-a="menu:itemVersion,${d.key}" title="${d.item.version ? `Shows with the ${versionName(d.item.version)} version${d.item.versionKeep ? ', kept after it' : ''}. Click to change` : 'Show this with a theme version, such as ' + DOC.versions[0].name}" aria-label="Theme version">${I.theme}</button>`;
const pickable = () => onApp() ? DOC.songs.filter(s => s.appId && !s.notInLibrary) : DOC.songs;
const pickRows = () => { const f = state.sheet.filter.trim().toLowerCase(), list = pickable().filter(s => !f || s.title.toLowerCase().includes(f)), here = state.src.type === 'pl' ? playlist().items : [];
  return list.length ? list.map(s => html`<button class="rowbtn" data-a="pickSongRow:${s.id}"><span class="ico">${I.song}</span><span class="t"><span class="tt">${s.title}</span></span><span class="meta mono">${here.some(x => x.song && (x.song === s.id || (s.appId && (songById(x.song) || {}).appId === s.appId))) ? html`<span>In this playlist</span>${onApp() ? '' : ' · '}` : ''}${onApp() ? '' : `${s.slides.length} slides`}</span></button>`) : html`<div class="sh-none">No songs match</div>`; };
function pickSong(title, done) {
  openSheet({ title, filter: '', done, body: html`<input class="search" placeholder="Filter" data-i="pickFilter"><div class="ui-list" id="pickList"></div>`, buttons: [{ t: 'Cancel' }] });
  put('pickList', pickRows());
}
A.pickSongRow = ([id]) => { const done = state.sheet.done; closeSheet(); done(id); };
M.addItem = () => { const into = playlist().id; return [
  { t: 'A song…', app: 'change', f: () => pickSong('Add a song', id => addItem({ kind: 'song', song: id }, into), APP_KEEPS) },
  /* not on the phone: it leads to the Bible page, which the phone does not have yet */
  document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches ? null : { t: 'A Bible passage…', f: () => { state.mode = 'bible'; render(); refuse('Look a passage up, then Add to playlist'); } },
  { t: 'A header…', app: 'change', f: () => ask('New header', 'Name', '', v => addItem({ kind: 'header', name: v }, into), { placeholder: 'Worship', ...APP_KEEPS }) },
  { t: 'A placeholder…', app: 'change', f: () => ask('New placeholder', 'What it keeps a place for', '', v => addItem({ kind: 'placeholder', name: v, song: null }, into), { placeholder: 'Sermon slides', ...APP_KEEPS }) },
  { t: 'A picture or video', sub: DOC.media.map(m => ({ t: m.name + (playlist().items.some(x => x.media === m.id) ? ' · in this playlist' : ''), app: 'change', f: () => addItem({ kind: 'media', media: m.id }, into) })) },
  { t: 'A media playlist', sub: DOC.mediaPlaylists.map(m => ({ t: m.name + (playlist().items.some(x => x.mp === m.id) ? ' · in this playlist' : ''), app: 'change', f: () => addItem({ kind: 'mediaPlaylist', mp: m.id }, into) })) }] };
M.item = ([id]) => {
  const items = playlist().items, it = itemById(id), n = items.indexOf(it), s = it.song && songById(it.song);
  const pk = itemSel().includes(id) ? itemSel() : [id], sorted = items.filter(x => pk.includes(x.id));      // with several picked, the menu acts on all of them
  const first = items.indexOf(sorted[0]), apart = items.indexOf(sorted[sorted.length - 1]) - first >= sorted.length;      // picked with others between them
  const move = by => { if (!apart) { const L = playlist().items, at = L.findIndex(i => i.id === sorted[0].id), to = at + by;      // counted when it is pressed: the app's changes come in while the menu is open
      if (at < 0 || !sorted.every((x, k) => (L[at + k] || {}).id === x.id) || to < 0 || to + sorted.length > L.length) return refuse(CHANGED_SINCE); return moveItems(pk, to); }
    mutate(() => { const L = playlist().items, order = by < 0 ? sorted : [...sorted].reverse();      // each by one, and the ones between stay between
      for (const x of order) { const i = L.indexOf(x), j = i + by; if (j < 0 || j >= L.length || pk.includes(L[j].id)) continue; L.splice(i, 1); L.splice(j, 0, x); } }); };
  const edgeUp = first === 0, edgeDown = items.indexOf(sorted[sorted.length - 1]) === items.length - 1, moves = apart ? '' : 'change';      // the app moves several to one place, together
  return [
    s && { t: 'Add Slide', f: () => mutate(() => { const last = s.slides[s.slides.length - 1]; s.slides.push(slide(last ? last.group : 'Verse 1', 'New slide', '')); }) },
    s && !s.passage && { t: 'Song', sub: M.song([s.id, playlist().id, id]) },
    (it.kind === 'header' || it.kind === 'placeholder') && { t: 'Rename', f: () => renameAt(it.kind === 'header' ? `#left .sh-hrow[data-drag="item:${id}"] .hn` : `#left [data-drag="item:${id}"] .t`, it.name, v => mutate(() => { it.name = v; }), 'Rename') },
    it.kind === 'placeholder' && { t: 'Fill with Song…', app: 'change', f: () => A.fillSlot([id]) },
    it.kind === 'passage' && { t: 'Open on the Bible Page', f: () => { lookUp({ ...it.passage }); state.mode = 'bible'; render(); } },
    it.kind === 'placeholder' && it.song && { t: 'Empty It', f: () => mutate(() => { it.song = null; }) },
    // the owner: "clicking the three buttons and have a 'version' section in the dropdown": the versions right in the menu, one click
    ...(DOC.versions.length > 0 && (it.kind === 'song' || it.kind === 'passage' || (it.kind === 'placeholder' && it.song)) ? [{ head: 'Version' }, ...M.itemVersion([id]).slice(1, -1).filter(i => !i.sep), { sep: true }] : []),
    { t: pk.length > 1 ? `Move ${pk.length} Up` : 'Move Up', dim: edgeUp, app: moves, f: () => !edgeUp && move(-1) }, { t: pk.length > 1 ? `Move ${pk.length} Down` : 'Move Down', dim: edgeDown, app: moves, f: () => !edgeDown && move(1) },
    { sep: true }, (() => { const all = itemSel().includes(id) ? itemSel() : [id]; return { t: all.length > 1 ? `Remove ${all.length} Items from Playlist` : 'Remove from Playlist', app: 'change', f: () => removeItems(all) }; })(),
    s && { t: 'Delete Song from Library…', f: () => { const live = state.live && state.on && decks().some(d => d.key === state.live.deck && d.song === s);
      confirmDo(`Delete “${s.title}”?`, `${live ? 'It’s on the screens now; it comes off. ' : ''}It leaves every library; playlists keep its place and show it as missing. This can’t be undone.`, 'Delete', () => mutate(() => { DOC.songs.splice(DOC.songs.indexOf(s), 1); DOC.libraries.forEach(l => { l.songs = l.songs.filter(x => x !== s.id); }); if (live) clear('slide'); })); } }];
};
// Delete in a playlist (and the menu's Remove): the picked items go at once, never a song itself; what is on screen stays on
// screen; ⌘Z puts them back where they were, still picked. In a library Delete still asks.
function removeItems(ids) { const p = playlist(), gone = p.items.filter(i => ids.includes(i.id)); if (!gone.length) return;
  if (state.live && ids.includes(state.live.deck)) state.heldDeck = deckByKey(state.live.deck);      // it stays on screen, and Space and the arrows go on through it
  mutate(() => { p.items = p.items.filter(i => !ids.includes(i.id)); if (ids.includes(state.openItem)) state.openItem = null; }); state.itemPick = gone.map(i => i.id);
   }
A.fillSlot = ([id]) => pickSong('Choose a song', sid => { if (playlist().items.some(x => x.song === sid && x.id !== id)) return refuse(`${songById(sid).title} is already in ${playlist().name}.`); fillItem(id, { song: sid }); }, APP_KEEPS);

/* ───────── songs ───────── */
function parseSongText(text) {
  const drafts = []; let group = 'Verse 1', cur = null, inTr = false;
  for (const raw of text.replace(/\r/g, '').split('\n')) {
    const line = raw.trimEnd(), head = /^\[(.+)\]$/.exec(line.trim());
    if (head) { group = head[1].trim(); cur = null; continue; }
    if (!line.trim()) { cur = null; continue; }
    if (!cur) { cur = { group, pri: [], tr: [] }; drafts.push(cur); inTr = false; }
    if (line.trim() === '--') { inTr = true; continue; }
    (inTr ? cur.tr : cur.pri).push(line);
  }
  return drafts;
}
function slidesFromDrafts(drafts, old) {   // rebuilt slides keep their looks, labels and notes
  return drafts.map((d, n) => {
    const s = old && old[n] ? clone(old[n]) : old && old.length ? { ...clone(old[old.length - 1]), label: '', notes: '', hotkey: '', actions: [] } : slide(d.group, '', '');
    s.id = newId('s'); s.objects.forEach(o => { o.id = newId('o'); }); s.group = d.group;
    let main = s.objects.find(o => o.role === 'main'); if (!main) { main = words('main', ''); s.objects.unshift(main); }
    setWords(main, d.pri.join('\n'));
    const tr = s.objects.find(o => o.role === 'translation');
    if (d.tr.length) { if (tr) setWords(tr, d.tr.join('\n')); else s.objects.push(words('translation', d.tr.join('\n'))); } else if (tr) s.objects.splice(s.objects.indexOf(tr), 1);
    return s;
  });
}
function songText(s) {
  let out = '', last = null;
  s.slides.forEach((sl, k) => { if (k > 0) out += '\n'; if (sl.group !== last) out += `[${sl.group}]\n`; last = sl.group; const tr = slideWords(sl, 'translation'); out += slideWords(sl) + '\n' + (sl.objects.some(o => o.role === 'translation') && tr ? `--\n${tr}\n` : ''); });
  return out;
}
/* New Song and New Slides, as the app's window (home/new_sheet.rs on int/dev35), in the dashboard's look. The owner, 11 December: "the app
   updated the command n feature, it nolonger imports as song its now multiple, and were now going form the perspective of
   presentation becuse song is not alwyas needed to be made". The app's parts, words and behaviour:
   - 600 pt wide. Name, filled with a name nothing has ("New Song", "New Song 2"; "New Slides" for the other two) and selected. The title says the same.
   - "Start with": three cards of one size, the one chosen ringed. Song / Blank slides / Files.
   - Under them a part of one fixed height (284 pt), so the window never changes size:
     Song: the words (seven rows), the line about the format, Theme; Author and CCLI song number only once there are words.
     Blank slides: Theme, Template (a switch while there are four or fewer, a menu otherwise; none with one template), a line.
     Files: Theme, two cards that each open the file window, a line. The name is then the file's unless one is typed; no Create.
   - Theme: Blank, a line, Main Theme (where it starts), then the themes.
   - Cancel and Create (96 pt), Create idle with no name. Enter in the name creates; Escape cancels. Command-N opens it.
   The look: the dark module, headings' type for the title and labels, dark wells, the cards as keys with a lamp, Create in orange. */
const NP_STARTS = [['words', 'Song', 'Type or paste the words. They are split into slides and parts', 'Start from words you type or paste.'],
  ['blank', 'Blank slides', 'An empty slide to lay out yourself', 'Start with one empty slide.'],
  ['files', 'Files', 'Pictures, a PDF or a presentation file: each one becomes a slide', 'Start from pictures, a PDF or a presentation file.']];
// On a page connected to the app the sheet has the app's themes, and what the app can be asked for from there: no Blank theme, no
// template to pick (the theme's first one is taken) and no files (they are chosen at the computer).
const npTemplates = theme => { if (theme === 'blank' || onApp()) return [];      // the Blank theme has no templates to pick: an empty slide is an empty slide
  const th = themeFor(null, theme || null); return (th ? th.templates : []).filter(t => t.for !== 'bible' && !t.version); };
const npThemeRow = n => html`<label class="cap" for="npTheme${n}">Theme</label><select class="sel np-theme" id="npTheme${n}" title="The theme its slides are drawn with.">${onApp() ? '' : html`<option value="blank">Blank</option><hr>`}<option value="" selected>Main Theme</option>${(onApp() ? REMOTE.themes : DOC.themes).map(t => html`<option value="${t.id}">${t.name}</option>`)}</select>`;
const npTemplateRow = () => { const p = state.newP, tp = npTemplates(p.theme), now = tp.some(t => t.id === p.template) ? p.template : tp[0] && tp[0].id;
  return tp.length < 2 ? '' : html`<span class="cap">Template</span>${tp.length <= 4 ? html`<div class="seg np-seg">${tp.map(t => html`<button class="${t.id === now ? 'on' : ''}" data-a="npTemplate:${t.id}" title="The template the first slide is drawn with.">${t.name}</button>`)}</div>` : html`<select class="sel" id="npTpl">${tp.map(t => html`<option value="${t.id}" ${{ selected: t.id === now }}>${t.name}</option>`)}</select>`}`; };
A.npTemplate = ([id]) => { state.newP.template = id; put('npTplRow', npTemplateRow()); };
const npMakes = k => k === 'words' ? 'New Song' : 'New Slides';
A.npStart = ([k]) => { const p = state.newP, name = $('npName'), was = p.names[npMakes(p.start)]; p.start = k;
  document.querySelector('#sheet .ui-sh b').textContent = npMakes(k); if (name.value === was) name.value = p.names[npMakes(k)];      // the title says what it makes, and a name still as offered goes with it
  if (!p.themeSet) { p.theme = k === 'blank' && !onApp() ? 'blank' : ''; for (const o of document.querySelectorAll('#sheet .np-theme')) o.value = p.theme; put('npTplRow', npTemplateRow()); }      // until a theme is picked by hand: Blank for blank slides, Main Theme for words and files
  for (const c of document.querySelectorAll('#sheet .np-card')) { const on = c.dataset.a === `npStart:${k}`; c.classList.toggle('on', on); c.setAttribute('aria-pressed', on); }
  for (const e of document.querySelectorAll('#sheet [data-np]')) e.hidden = !e.dataset.np.split(' ').includes(k);
  const create = $('npCreate'); if (create) { create.hidden = k === 'files'; create.disabled = !$('npName').value.trim(); } if (k !== 'files') $('npName').focus(); };
A.npFiles = ([kind]) => { const p = state.newP, name = $('npFile').value.trim(); state.newFiles = { name: name || null, theme: p.theme || null }; closeSheet(); if (kind === 'pictures') A.importDo(['pictures']); else A.importPres(); };
A.newSong = () => { const taken = n => DOC.songs.some(x => x.title === n), free = name => { let title = UI.say(name); for (let n = 2; taken(title); n++) title = `${UI.say(name)} ${n}`; return title; };
  const p = state.newP = { start: 'words', theme: '', template: null, names: { 'New Song': free('New Song'), 'New Slides': free('New Slides') } }, title = p.names['New Song'];
  const make = () => {
    const title = $('npName').value.trim(); if (!title || p.start === 'files') return false;
    return newSongMake({ title, start: p.start, theme: p.theme, template: p.template, words: p.start === 'words' ? $('npWords').value : '', author: $('npAuthor').value.trim(), ccli: $('npCcli').value.trim() });
  };
  openSheet({ title: 'New Song', cls: 'dk-sheet np-sheet',
    body: html`<div class="np-rows"><label class="cap" for="npName">Name</label><span class="np-names"><input class="field" id="npName" data-np="words blank" value="${title}" title="Its name in the library.">${onApp() ? '' : html`<input class="field" id="npFile" data-np="files" hidden placeholder="The file’s name, unless you type one here" title="A name for the presentation made from the files; without one it takes the file’s name.">`}</span></div>
      <span class="cap np-sw">Start with</span>
      <div class="np-cards ${onApp() ? 'two' : ''}">${NP_STARTS.filter(([k]) => k !== 'files' || !onApp()).map(([k, t, line, hint]) => html`<button class="np-card ${k === 'words' ? 'on' : ''}" data-a="npStart:${k}" aria-pressed="${k === 'words'}" title="${hint}"><b><i class="lamp"></i>${t}</b><span>${line}</span></button>`)}</div>
      <div class="np-under">
        <div data-np="words"><textarea class="ui-ta" id="npWords" rows="7" title="The song’s words, if you have them: a blank line starts a new slide." placeholder="[Verse 1]&#10;The first slide's lines&#10;&#10;The next slide&#10;&#10;[Chorus]&#10;…"></textarea>
          <p class="np-note">A line in square brackets starts a group; a blank line starts a new slide; -- before a line starts its translation.</p>
          <div class="np-rows">${npThemeRow('W')}<label class="cap" for="npAuthor" data-nw hidden>Author</label><input class="field" id="npAuthor" data-nw hidden title="Who wrote the song, for its copyright line."><label class="cap" for="npCcli" data-nw hidden>CCLI song number</label><input class="field" id="npCcli" data-nw hidden inputmode="numeric" title="The song’s number in the CCLI catalogue, for its copyright line."></div></div>
        <div data-np="blank" hidden><div class="np-rows">${npThemeRow('B')}</div><div class="np-rows" id="npTplRow">${npTemplateRow()}</div>
          <p class="np-note">It starts with one slide. Add more, and what goes on them, in the Edit view.</p></div>
        ${onApp() ? '' : html`<div data-np="files" hidden><div class="np-rows">${npThemeRow('F')}</div>
          <div class="np-cards two"><button class="np-card" data-a="npFiles:pictures" title="Choose pictures: together they become one presentation."><b>Pictures as slides</b><span>Pictures chosen together become one presentation, a slide each, in the order their names number them</span></button>
            <button class="np-card" data-a="npFiles:presentation" title="Choose a presentation file or a PDF to make slides from."><b>A presentation</b><span>A .pptx, .ppsx, .key, .odp, .ppt or .pps file, or a PDF</span></button></div>
          <p class="np-note">Either opens a window to choose the files in. A name typed above is used when one presentation is made.</p></div>`}
      </div>`,
    buttons: [{ t: 'Cancel' }, { t: 'Create', primary: true, f: make }] });
  const sh = $('sheet'), t = $('npName'), create = [...sh.querySelectorAll('.ui-sf .btn')].pop(); create.id = 'npCreate'; create.title = 'Make it and open its slides.'; t.select();
  t.addEventListener('input', () => { create.disabled = !t.value.trim(); });
  t.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.isComposing && t.value.trim()) { e.preventDefault(); create.click(); } });
  $('npWords').addEventListener('input', () => { const has = !!$('npWords').value.trim(); for (const e of sh.querySelectorAll('[data-nw]')) e.hidden = !has; });
  for (const th of sh.querySelectorAll('.np-theme')) th.addEventListener('change', () => { p.theme = th.value; p.themeSet = true; for (const o of sh.querySelectorAll('.np-theme')) o.value = th.value; put('npTplRow', npTemplateRow()); });      // one theme, whichever start shows it
  for (const f of sh.querySelectorAll('input, select, textarea')) f.addEventListener('keydown', e => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeSheet(); } }); };      // Escape cancels from inside a field too, as in the app
/* What Create makes, from the sheet's answers; false keeps the sheet open. On a page connected to the app it is the app that makes it (remote.js). */
function newSongMake({ title, start, theme: picked, template, words, author, ccli }) {
    const drafts = parseSongText(words), blank = picked === 'blank', theme = blank ? (DOC.themes.find(t => t.builtIn) || {}).id || null : picked || null;
    const tp = npTemplates(picked), tpl = tp.some(t => t.id === template) ? template : tp[0] ? tp[0].id : null;
    mutate(() => { const s = song(title, []); s.theme = theme; if (blank) s.blankTheme = true;
      if (start === 'blank') { s.slides = [slide('', '', '', { template: tpl, objects: [] })]; s.plain = true; }      // not a song: no words, no parts
      else { s.slides = drafts.length ? slidesFromDrafts(drafts) : [slide('Verse 1', '', '')]; if (words.trim()) { s.info.author = author; s.info.ccli = ccli; } }
      DOC.songs.push(s);
      if (state.src.type === 'lib' && state.src.id !== 'all') byId(DOC.libraries, state.src.id).songs.push(s.id);
      if (state.src.type === 'pl') { const items = playlist().items, at = state.openItem ? items.indexOf(byId(items, state.openItem)) : -1, it = { id: newId('it'), kind: 'song', song: s.id }; items.splice(at < 0 ? items.length : at + 1, 0, it); state.openItem = it.id; } else state.openSong = s.id; });      // into the playlist listed, right after its open item
}
A.songInfo = ([id]) => { const s = songById(id), i = s.info; openSheet({ title: `${s.title} · details`,
  body: html`${catInfo(s)}${[['artist', 'Artist'], ['author', 'Author'], ['publisher', 'Publisher'], ['year', 'Year'], ['ccli', 'CCLI Song #']].map(([k, l]) => field(l, html`<input class="field" id="si-${k}" value="${i[k] == null ? '' : i[k]}">`))}<p class="ui-p sub" style="margin-top:10px">${copyrightLine(s) || 'The copyright line is built from these'}</p>`,
  buttons: [{ t: 'Cancel' }, { t: 'Save', primary: true, f: () => mutate(() => { for (const k of Object.keys(i)) i[k] = $('si-' + k).value.trim(); }) }] }); };
A.songNotes = ([id]) => { const s = songById(id); openSheet({ title: `${s.title} · operator notes`, body: html`<textarea class="ui-ta" id="snText" placeholder="Notes for whoever runs the slides">${s.notes || ''}</textarea>`,
  buttons: [{ t: 'Cancel' }, { t: 'Save', primary: true, f: () => mutate(() => { s.notes = $('snText').value; }) }] }); };
A.songWords = ([id]) => { const d = decks().find(x => x.song && x.song.id === id); enterEdit(d ? d.key : null, 0, id); state.reflow = true; render(); };
A.songArr = ([id]) => { state.arrOpen[id] = !state.arrOpen[id]; render(); };
const usualTrans = () => { const t = DOC.settings.transition; return t.kind === 'Cut' ? 'Usual (Cut)' : `Usual (${t.kind}, ${t.time} s)`; };
const transitionSub = (now, set) => [{ t: usualTrans(), on: !now, f: () => set(null) }, ...TRANSITIONS.map(k => ({ t: k, on: now && now.kind === k, f: () => set({ kind: k, time: k === 'Cut' ? 0 : .7, dir: 'Left' }) }))];
// The song's own theme and transition, and whether it goes round: lines of its menu
function songLook(s) { return [
  { t: 'Theme', sub: [{ t: 'The songs theme', on: !s.theme, f: () => mutate(() => { s.theme = null; }) }, ...DOC.themes.map(t => ({ t: t.name, on: s.theme === t.id, f: () => mutate(() => { s.theme = t.id; }) }))] },
  { t: 'Transition', sub: transitionSub(s.transition, v => mutate(() => { s.transition = v; })) },
  { t: 'Loop to First Slide', on: s.loop, f: () => mutate(() => { s.loop = !s.loop; }) }]; }
// From a playlist's item, the song's menu leaves that playlist out of Add to Playlist (the owner: "there shouldnt be an option
// to add it to the playlist its already in"); from a library, every playlist is offered.
M.song = ([id, inPl, itemId]) => { const s = songById(id), pk = itemId && itemSel().includes(itemId) ? itemSel().map(x => (itemById(x) || {}).song).filter(Boolean) : [id]; return [
  DOC.playlists.every(p => p.id === inPl) ? { t: 'Add to New Playlist…', app: 'change', f: () => ask('New playlist', 'Name', '', v => playlistNewWith(v, pk), newName({ placeholder: 'Sunday Evening' })) } :
  { t: 'Add to Playlist', sub: [...DOC.playlists.filter(p => p.id !== inPl).map(p => ({ t: p.name + (hasTwin(p) ? ` · ${DOC.playlists.indexOf(p) + 1}` : '') + (p.items.some(x => x.song === id) ? ' · in it already' : ''), app: 'change', f: () => songsInto(p.id, pk) })), { sep: true },
    { t: 'New Playlist…', app: 'change', f: () => ask('New playlist', 'Name', '', v => playlistNewWith(v, [id]), newName({ placeholder: 'Sunday Evening' })) }] },
  { t: 'Libraries', sub: DOC.libraries.map(l => ({ t: l.name, on: l.songs.includes(id), f: () => mutate(() => { l.songs.includes(id) ? l.songs.splice(l.songs.indexOf(id), 1) : l.songs.push(id); }) })) },
  { sep: true },
  { t: 'Rename', f: () => { const d = decks().find(x => x.song && x.song.id === s.id && x.key === state.openItem) || decks().find(x => x.song && x.song.id === s.id);      // on its title bar, else its row in the list
    renameAt((d && document.querySelector(`[id="deck-${d.key}"] > b`)) || document.querySelector(`[data-a="openSong:${s.id}"] .t`), s.title, v => mutate(() => { s.title = v; }), 'Rename song', 'Title'); } },
  { t: 'Duplicate', f: () => mutate(() => { const c = clone(s); c.id = newId('song'); c.title += ' copy'; c.slides.forEach(sl => { sl.id = newId('s'); sl.objects.forEach(o => { o.id = newId('o'); }); });      // beside the original: in the song list, its libraries and this playlist
    DOC.songs.splice(DOC.songs.indexOf(s) + 1, 0, c); DOC.libraries.forEach(l => { const k = l.songs.indexOf(s.id); if (k >= 0) l.songs.splice(k + 1, 0, c.id); });
    if (itemId) { const L = playlist().items, k = L.findIndex(x => x.id === itemId); if (k >= 0) L.splice(k + 1, 0, { id: newId('it'), kind: 'song', song: c.id }); } }) },
  { t: 'Details…', f: () => A.songInfo([id]) }, { t: 'Words…', f: () => A.songWords([id]) },
  ...songLook(s),
  { t: 'Play on Announcements Layer', app: 'show', dim: s.loaded !== false && !s.slides.length, f: () => playAnnSong(id) },
  { sep: true }, { t: 'Export…', f: () => exportSheet(s.title, [id]) },
  !inPl && { t: 'Delete…', f: () => confirmDo(`Delete “${s.title}”?`, 'It leaves every library. Playlists keep its place and show it as missing. This can’t be undone.', 'Delete', () => mutate(() => { DOC.songs.splice(DOC.songs.indexOf(s), 1); DOC.libraries.forEach(l => { l.songs = l.songs.filter(x => x !== id); }); if (state.openSong === id) state.openSong = (DOC.songs[0] || {}).id; })) }]; };

/* arrangements: the groups in the order they are sung */
const arrOf = s => s.arrangement && byId(s.arrangements, s.arrangement);
M.arrPick = ([id]) => { const s = songById(id), a = arrOf(s); return [
  { t: 'As written', on: !a, f: () => mutate(() => { s.arrangement = null; }) },
  ...s.arrangements.map(x => ({ t: x.name, on: a === x, f: () => mutate(() => { s.arrangement = x.id; }) })), { sep: true },
  { t: 'New Arrangement…', f: () => ask('New arrangement', 'Name', '', v => mutate(() => { const x = { id: newId('arr'), name: v, groups: [...new Set(s.slides.map(sl => sl.group))] }; s.arrangements.push(x); s.arrangement = x.id; }), { placeholder: 'As sung' }) },
  a && { t: 'Rename', f: () => renameAt(`.sh-arr[data-arr="${s.id}"] .sh-arrname`, a.name, v => mutate(() => { a.name = v; }), 'Rename arrangement') },
  a && { t: 'Delete', f: () => mutate(() => { s.arrangements.splice(s.arrangements.indexOf(a), 1); s.arrangement = null; }) }]; };
M.arrAdd = ([id]) => { const s = songById(id); return [...new Set(s.slides.map(sl => sl.group))].map(g => ({ t: g, f: () => mutate(() => { arrOf(s).groups.push(g); }) })); };
// A group sung several times running is one piece marked ×2, ×3…; underneath it is simply the group listed that many times.
const arrRuns = groups => groups.reduce((r, g, i) => { const last = r[r.length - 1]; if (last && last.g === g) last.count++; else r.push({ g, start: i, count: 1 }); return r; }, []);
function arrMove(groups, from, to, after) {       // the piece that starts at `from` goes just before, or just after, the piece that starts at `to`
  const runs = arrRuns(groups), a = runs.findIndex(r => r.start === from), target = runs.find(r => r.start === to); if (a < 0 || !target || runs[a] === target) return;
  const piece = runs.splice(a, 1)[0]; runs.splice(runs.indexOf(target) + (after ? 1 : 0), 0, piece); groups.splice(0, groups.length, ...runs.flatMap(r => Array(r.count).fill(r.g)));
}
M.arrChip = ([id, n]) => { const s = songById(id), g = arrOf(s).groups, runs = arrRuns(g), at = runs.findIndex(r => r.start === +n), run = runs[at]; if (!run) return [];
  const times = c => mutate(() => { g.splice(run.start, run.count, ...Array(c).fill(run.g)); });
  return [{ head: 'How many times' }, { t: 'Once', on: run.count === 1, f: () => times(1) }, ...[2, 3, 4].map(c => ({ t: '×' + c, on: run.count === c, f: () => times(c) })),
    { t: run.count > 4 ? `×${run.count} · change…` : 'More…', on: run.count > 4, f: () => ask('How many times', 'Times', String(Math.max(5, run.count)), v => { const c = Math.round(+v); if (c >= 1 && c <= 20) times(c); else refuse('A number from 1 to 20'); }) }, { sep: true },
    { t: 'Move Left', dim: at === 0, f: () => mutate(() => arrMove(g, run.start, runs[at - 1].start, false)) }, { t: 'Move Right', dim: at === runs.length - 1, f: () => mutate(() => arrMove(g, run.start, runs[at + 1].start, true)) },
    { t: 'Remove', dim: runs.length === 1, f: () => mutate(() => { g.splice(run.start, run.count); }) }]; };
A.arrGo = ([key, n]) => { const d = deckByKey(key), a = arrOf(d.song); let q = 0; for (let i = 0; i < +n; i++) q += d.song.slides.filter(sl => sl.enabled && sl.group === a.groups[i]).length; if (q < d.seq.length) go(key, q); };

/* ───────── slides: picking, the menu, and what it does ───────── */
function pickSlide(key, s, run) {
  const p = state.picked.deck === key ? state.picked : { deck: key, set: [], anchor: s };
  if (run && p.anchor != null) { const [a, b] = [Math.min(p.anchor, s), Math.max(p.anchor, s)]; p.set = []; for (let i = a; i <= b; i++) p.set.push(i); }
  else { p.set.includes(s) ? p.set.splice(p.set.indexOf(s), 1) : p.set.push(s); p.anchor = s; }
  const sl = deckByKey(key).slides || []; p.read = p.set.map(i => sl[i]); chosen(); state.picked = p; render();
}
const targets = (key, s) => state.picked.deck === key && state.picked.set.includes(s) ? [...state.picked.set].sort((a, b) => a - b) : [s];
A.goAt = ([key, q]) => { state.picked = { deck: null, set: [] }; state.cue = null; go(key, +q); };
A.go = ([key, s], el, ev) => { if (ev && (ev.metaKey || ev.ctrlKey || ev.shiftKey)) return pickSlide(key, +s, ev.shiftKey); state.picked = { deck: null, set: [] }; state.cue = null; go(key, null, +s); };      // a click puts that slide on and drops the cue
A.editSlide = ([key, s]) => { if (!key.startsWith('cat-')) return enterEdit(key, +s);      // a catalog song edited joins the library first
  let j; mutate(() => { j = catJoin(key.slice(8)); }); toast(`“${j.title}” is in your library now, to change as you like`); enterEdit(null, +s, j.id); };
function slideOp(key, s, what) {
  const d = deckByKey(key), song = d.song, idx = targets(key, s), sl = song.slides;
  if (what === 'copy' || what === 'cut') { state.clip = { type: 'slides', slides: idx.map(i => clone(sl[i])) }; if (what === 'copy') return toast(`${idx.length} slide${idx.length > 1 ? 's' : ''} copied`); }
  if (what === 'style') { const m = sl[s].objects.find(o => o.role === 'main'); state.clip = { type: 'style', style: clone((m && m.style) || {}), frame: m && m.frame ? clone(m.frame) : null }; return toast('Text style copied'); }
  mutate(() => {
    const fresh = x => { const c = clone(x); c.id = newId('s'); c.objects.forEach(o => { o.id = newId('o'); }); return c; };
    if (what === 'cut' || what === 'delete') [...idx].reverse().forEach(i => sl.splice(i, 1));
    if (what === 'paste' && state.clip && state.clip.type === 'slides') sl.splice(idx[idx.length - 1] + 1, 0, ...state.clip.slides.map(fresh));
    if (what === 'pastestyle' && state.clip && state.clip.type === 'style') idx.forEach(i => { const m = sl[i].objects.find(o => o.role === 'main'); if (m) { m.style = clone(state.clip.style); if (state.clip.frame) m.frame = clone(state.clip.frame); } });
    if (what === 'duplicate') sl.splice(idx[idx.length - 1] + 1, 0, ...idx.map(i => fresh(sl[i])));
    if (what === 'up' && idx[0] > 0) { const x = sl.splice(idx[0] - 1, 1)[0]; sl.splice(idx[idx.length - 1], 0, x); }
    if (what === 'down' && idx[idx.length - 1] < sl.length - 1) { const x = sl.splice(idx[idx.length - 1] + 1, 1)[0]; sl.splice(idx[0], 0, x); }
    if (!sl.length) sl.push(slide('Verse 1', '', ''));
    state.picked = { deck: null, set: [] };
  });
}
const setSlides = (key, s, fn) => mutate(() => targets(key, s).forEach(i => fn(deckByKey(key).song.slides[i])));
M.slide = ([key, s]) => {
  s = +s; const d = deckByKey(key), sl = d.slides[s];
  if (!d.song) return [{ t: 'Show', app: 'show', f: () => go(key, null, s) }, d.kind === 'passage' && { t: 'Open on the Bible Page', f: () => { const it = d.item; if (it) state.bible.ref = { ...it.passage }; state.mode = 'bible'; render(); } }];
  const n = targets(key, s).length, th = themeFor(d.song);
  const stepChoices = [...['all', 'slide', 'media', 'props', 'messages', 'audio'].map(w => ({ do: 'clear', what: w })), ...DOC.messages.map(m => ({ do: 'message', what: 'show', name: m.name })), { do: 'message', what: 'hide' },
    ...DOC.props.flatMap(p => [{ do: 'prop', what: 'show', name: p.name }, { do: 'prop', what: 'hide', name: p.name }]), ...DOC.timers.flatMap(t => ['start', 'stop', 'reset'].map(w => ({ do: 'timer', what: w, name: t.name }))),
    { do: 'audience', on: true }, { do: 'audience', on: false }, ...DOC.media.map(m => ({ do: 'media', id: m.id }))];
  return [
    { t: 'Edit', f: () => enterEdit(key, s) }, { sep: true },
    { t: 'Cut', k: '⌘X', f: () => slideOp(key, s, 'cut') }, { t: 'Copy', k: '⌘C', f: () => slideOp(key, s, 'copy') },
    { t: 'Paste', k: '⌘V', dim: !state.clip || state.clip.type !== 'slides', f: () => slideOp(key, s, 'paste') },
    { t: 'Duplicate', f: () => slideOp(key, s, 'duplicate') }, { t: n > 1 ? `Delete ${n} Slides` : 'Delete', f: () => undoable(n > 1 ? `Delete ${n} slides?` : 'Delete this slide?', 'Undo brings them back.', 'Delete', () => slideOp(key, s, 'delete')) },
    { t: 'Move Up', dim: s === 0, f: () => slideOp(key, s, 'up') }, { t: 'Move Down', dim: s === d.slides.length - 1, f: () => slideOp(key, s, 'down') }, { sep: true },
    { t: 'Group', sub: DOC.groups.map(g => ({ t: g.name, on: sl.group === g.name, f: () => setSlides(key, s, x => { x.group = g.name; }) })) },
    { t: 'Label', sub: [{ t: 'None', on: !sl.label, f: () => setSlides(key, s, x => { x.label = ''; }) }, ...LABELS.map(l => ({ t: l, on: sl.label === l, f: () => setSlides(key, s, x => { x.label = l; }) })),
      { t: 'Another…', f: () => ask('Label', 'Label', sl.label, v => setSlides(key, s, x => { x.label = v; }), { allowEmpty: true }) }] },
    { t: 'Transition', sub: transitionSub(sl.transition, v => setSlides(key, s, x => { x.transition = v; })) },
    { t: sl.hotkey ? `Hot Key: ${sl.hotkey}` : 'Hot Key…', f: () => ask('Hot key', 'A letter or digit that puts this slide on screen', sl.hotkey, v => mutate(() => { sl.hotkey = v.slice(0, 1).toUpperCase(); }), { allowEmpty: true }) },
    { t: 'Go to Next', sub: [0, 3, 5, 8, 15, 30].map(t => ({ t: t ? `After ${t} seconds` : 'None', on: (sl.advance || 0) === t, f: () => setSlides(key, s, x => { x.advance = t; }) })) },
    { t: 'Template', sub: [{ t: 'Usual (the theme picks)', on: !sl.template, f: () => setSlides(key, s, x => { x.template = null; }) }, ...th.templates.filter(t => t.for !== 'bible').map(t => ({ t: t.name, on: sl.template === t.id, f: () => setSlides(key, s, x => { x.template = t.id; }) }))] },
    { t: 'Media', sub: [{ t: 'None', on: !sl.media, f: () => setSlides(key, s, x => { x.media = null; }) }, ...DOC.media.map(m => ({ t: m.name, on: sl.media === m.id, f: () => setSlides(key, s, x => { x.media = m.id; }) }))] },
    { t: `Actions${sl.actions.length ? ` (${sl.actions.length})` : ''}`, sub: [...sl.actions.map((a, i) => ({ t: `Remove: ${stepText(a)}`, f: () => mutate(() => { sl.actions.splice(i, 1); }) })), sl.actions.length && { sep: true },
      { t: 'Add an Action', sub: stepMenu(c => { closeSheet(); mutate(() => { sl.actions.push(clone(c)); }); }) }] },
    { t: sl.enabled ? 'Disable' : 'Enable', f: () => setSlides(key, s, x => { x.enabled = !sl.enabled; }) }, sl.check && { t: 'Mark as Checked', f: () => setSlides(key, s, x => { delete x.check; }) }, { sep: true },
    { t: 'Copy Style', f: () => slideOp(key, s, 'style') }, { t: 'Paste Style', dim: !state.clip || state.clip.type !== 'style', f: () => state.clip && state.clip.type === 'style' && slideOp(key, s, 'pastestyle') }];
};

/* ───────── middle ───────── */
// A slide reached with Tab keeps the keyboard when the slides are drawn anew: the slide, by its id as the marks go, never its place. Its tile
// gone, the keyboard would be on nothing, and Enter would show the open item's first slide.
let drawnDecks = new Map();
const TILE = '#slides [data-a^="go:"], #slides [data-a^="goAt:"]';
document.addEventListener('pointerdown', () => { tabbed = false; tileOn = null; }, true);
document.addEventListener('keydown', e => { if (e.key === 'Tab') { tabbed = true; tileOn = null; } else if (e.key === 'Enter' && e.repeat && e.target.matches && e.target.matches(TILE)) e.preventDefault(); }, true);      // held, Enter shows it once
const tileRead = a => { const [how, rest] = a.split(':'), [key, n] = (rest || '').split(','), d = drawnDecks.get(key), s = d ? (how === 'goAt' ? d.seq[n] : +n) : -1;      // the slide a tile was drawn from
  return d && d.slides[s] ? { a, deck: key, s, read: d.slides[s], same: d.same } : null; };
const tileDeck = t => deckByKey(t.deck) || (t.same && decks().find(x => x.song && x.song.same === t.same));      // same: a library's song has another key once the library changes
function tileNow(t) { const d = tileDeck(t), s = d && d.slides ? slideNow(d, t.read, t.s) : -1, [how, rest] = t.a.split(':'), n = +rest.split(',')[1];      // and where that slide stands by now
  return s < 0 ? null : { ...t, a: d.key === t.deck && (how === 'goAt' ? d.seq[n] : n) === s ? t.a : `go:${d.key},${s}`, deck: d.key, s, read: d.slides[s] }; }
function tileBefore() {      // on nothing: it waits for its song to be read again, or was on nothing before
  const el = document.activeElement; if (!el || el === document.body) return;
  tileOn = tabbed && el.matches(TILE) ? tileRead(el.dataset.a) : null;
}
function keepTile(ds) {
  drawnDecks = new Map(ds.filter(d => d.slides).map(d => [d.key, { seq: d.seq, slides: [...d.slides], same: d.song && d.song.same }]));
  const t = tileOn; if (!t) return;
  const d = tileDeck(t); if (d && beingRead(d.key) && !d.slides.length) return;
  tileOn = tileNow(t); if (!tileOn) { enterFrom = Date.now() + 1000; return; }
  const el = document.querySelector(`#slides [data-a="${tileOn.a}"]`); if (el && !state.sheet && !state.menu) el.focus({ preventScroll: true });
}
// What is in sight stays where it is on the glass when something above it is put in, taken out, or comes to have its slides: a finger is on its way to it. By the slide, as the
// keyboard's place goes; with none, by an item's start. Where they no longer stand together, the middle one's way is gone, so that most of them stay. An item at the top of what is
// in sight that comes to have its slides stays at the top (scrolled there, its start can be a pixel above the edge). One whose slides are gone while they are read again is waited for: until then its place is the one to go back to.
let heldPlace = null;
function placeBefore() {
  const box = $('slides'), b = box.getBoundingClientRect(), src = `${state.mode} ${state.src.type} ${state.src.id}`; if (!b.height) return null;
  if (heldPlace && heldPlace.src === src && Math.abs(heldPlace.at - box.scrollTop) < 1) return heldPlace;
  const seen = []; let above = null;
  for (const el of box.querySelectorAll(`.sh-at, ${TILE}`)) { const r = el.getBoundingClientRect(), mark = el.matches('.sh-at'); if (r.top >= b.bottom) continue; const p = { id: mark && el.id, tile: mark ? null : tileRead(el.dataset.a), top: r.top - b.top }; if (mark) p.bare = !(drawnDecks.get(el.id.slice(3)) || { slides: [] }).slides.length;
    if (r.bottom >= b.top - (mark ? 2 : 0)) seen.push(p); else if (mark) above = p; }
  return { src, seen, above };
}
function placeAfter(p) {
  heldPlace = null; if (!p || p.src !== `${state.mode} ${state.src.type} ${state.src.id}`) return;
  const box = $('slides'), top = box.getBoundingClientRect().top; let waits = false;
  const moved = x => { const now = x.tile && tileNow(x.tile), el = x.id ? $(x.id) : now && (now.deck === x.tile.deck || state.src.type === 'lib') && box.querySelector(`[data-a="${now.a}"]`); return el ? el.getBoundingClientRect().top - top - x.top : null; };
  const tiles = [], marks = [], first = p.seen[0], came = first && first.bare && ((deckByKey(first.id.slice(3)) || {}).slides || []).length > 0;
  for (const x of p.seen) { const d = moved(x); if (d !== null) (x.id ? marks : tiles).push(d); else if (x.tile && beingRead(x.tile.deck)) waits = true; }
  const by = came ? moved(first) : tiles.length ? tiles.sort((a, b) => a - b)[tiles.length >> 1] : marks.length ? marks[0] : p.above && moved(p.above);
  if (by && Math.abs(by) > .1) box.scrollTop += by;
  if (waits) heldPlace = Object.assign(p, { at: box.scrollTop });
}
function slideTile(d, sl, s, at) {      // `at`, when the song has an arrangement: where this tile stands in the order sung
  const q = at ? at.q : -1, again = !!(at && at.again), num = two((q >= 0 ? q : s) + 1);
  const first = at ? at.prev !== sl.group : s === 0 || d.slides[s - 1].group !== sl.group, name = [sl.group, sl.label].filter(Boolean).join(' · ');
  const picked = state.picked.deck === d.key && state.picked.set.includes(s);
  const steps = stepCount(sl), up = (q >= 0 ? !!state.live && !!state.on && state.live.deck === d.key && state.live.q === q : isLive(d.key, s)) ? stepSays() : null;
  const badges = [up ? html`<i class="sh-b steps up">${`${up.at} of ${up.of}`}</i>` : steps ? html`<i class="sh-b steps">${stepsWord(steps)}</i>` : '', sl.check ? html`<i class="sh-b chk" title="${sl.check}. Its menu has Mark as Checked">Check</i>` : '', sl.hotkey ? html`<i class="sh-b key">${sl.hotkey}</i>` : '', sl.advance ? html`<i class="sh-b">${sl.advance}s</i>` : '', sl.actions && sl.actions.length ? html`<i class="sh-b">${sl.actions.length} act</i>` : '', sl.transition ? html`<i class="sh-b">${sl.transition.kind}</i>` : ''];
  const colour = sl.bible || sl.vox ? 'var(--c-bible)' : groupColour(sl.group), cued = isCued(d.key, q, s), cls = `${(q >= 0 ? !!state.live && !!state.on && state.live.deck === d.key && state.live.q === q : isLive(d.key, s)) ? 'live' : ''} ${cued ? 'cued' : ''} ${again ? 'again' : ''} ${at && at.out ? 'out' : ''} ${picked ? 'pickd' : ''} ${sl.enabled === false ? 'off' : ''} ${first || !d.song ? '' : 'cont'} ${state.flash === sl.id ? 'sl-new' : ''}`;
  const drag = d.song && !again && !d.key.startsWith('cat-'), a = { 'data-a': again ? `goAt:${d.key},${q}` : `go:${d.key},${s}`, 'data-m': `slide:${d.key},${s}`, draggable: drag ? 'true' : null, 'data-drag': drag ? `slide:${d.key},${s}` : null }, v = DOC.settings.view;
  const id = slideId(d, sl), ref = id ? { 'data-ref': `${d.song.same || d.key} ${id}` } : {};      // its own small keys are this slide's, whatever its number by the time of the click
  if (v === 'easy') return html`<button class="sh-easy ${cls}" style="--g:${colour}" ${a}><span class="n mono">${num}</span><i class="dot"></i><span class="w">${slideWords(sl).replace(/\n/g, ' / ')}</span><span class="g">${name}</span>${hasMenu('slide') ? html`<span class="edit" data-a="menu:slide,${d.key},${s}" ${ref} title="More">${I.more}</span>` : ''}</button>`;
  if (v === 'table') return html`<button class="sh-trow ${cls}" style="--g:${colour}" ${a}><span class="n mono">${num}</span><span class="g"><i class="dot"></i>${name}</span><span class="w">${slideWords(sl).replace(/\n/g, ' / ')}</span><span class="nt">${sl.notes || ''}</span></button>`;
  return html`<button class="slide ${cls}" style="--g:${colour}" ${a}>${thumb(sl, d.ctx)}<span class="ph-words">${slideWords(sl)}</span>
    <div class="strip"><span class="n">${num}</span><i class="dot"></i><span class="lbl">${name}</span>${again ? html`<i class="sh-b" title="The same slide, sung again">again</i>` : ''}${badges}${d.song ? html`<span class="edit" data-a="editSlide:${d.key},${s}" ${ref} title="Edit this slide">${I.pen}</span>` : ''}${hasMenu('slide') ? html`<span class="edit" data-a="menu:slide,${d.key},${s}" ${ref} title="More">${I.more}</span>` : ''}</div></button>`;
}
function deckHTML(d) {
  const open = { id: `deck-${d.key}`, 'data-open': d.key === state.openItem ? 1 : 0 }, m = d.item ? { 'data-m': `item:${d.key}` } : null, at = html`<i class="sh-at" id="at-${d.key}"></i>`;
  if (d.kind === 'header') return html`${at}<div class="sh-head cap" ${open} ${m}>${d.title}</div>`;
  if (d.kind === 'missing') return html`${at}<div class="grp-h gone" ${open} ${m}><b>${d.title}</b><span class="pill">Missing</span><span class="sp"></span></div>`;
  if (d.kind === 'media') return html`${at}<div class="grp-h" ${open} ${m}><b>${d.title}</b><span class="pill">${d.media && d.media.video ? 'Video' : 'Picture'}</span><span class="sp"></span></div>
    <div class="grid"><button class="slide ${d.media && state.mediaOn === d.media.id ? 'live' : ''} ${d.media ? '' : 'off'}" ${d.media ? { 'data-a': `media:${d.media.id}` } : null}><div class="thumb"><div class="bg" style="background:${d.media ? d.media.bg : '#111'}"></div>${d.media && d.media.poster ? html`<img class="sl-img" src="${d.media.poster}" alt="" draggable="false">` : ''}${d.media && d.media.video ? html`<span class="vlen">${lenText(d.media.length || 0)}</span>` : ''}</div><div class="strip"><span class="lbl say">${touchSay('Click to show it', 'Tap to show it')}</span></div></button></div>`;
  if (d.kind === 'mediaPlaylist') return html`${at}<div class="grp-h" ${open} ${m}><b>${d.title}</b><span class="pill">Media playlist</span><span class="sp"></span></div>
    <div class="grid"><button class="slide ${d.mp && state.mediaPl && state.mediaPl.id === d.mp.id ? 'live' : ''}" ${d.mp ? { 'data-a': `playMp:${d.mp.id}` } : null}><div class="thumb sh-stack">${d.mp ? d.mp.items.slice(0, 3).map((id, n) => html`<div class="bg" style="background:${(mediaById(id) || {}).bg};inset:${n * 7}% ${(2 - n) * 7}% ${(2 - n) * 7}% ${n * 7}%"></div>`) : ''}</div><div class="strip"><span class="lbl say">${d.mp ? d.mp.announce && d.mp.items.length ? 'Plays on Announcements · over the slides' : `${d.mp.items.length} items · ${touchSay('click to play them round', 'tap to play them round')}` : 'Gone'}</span></div></button></div>`;
  if (d.kind === 'placeholder') return html`${at}<div class="grp-h" ${open} ${m}><b>${d.title}</b><span class="pill">Placeholder</span><span class="sp"></span></div>
    <div class="grid"><button class="sh-slottile" data-a="fillSlot:${d.key}"><span>${I.plus} Choose a song…</span></button></div>`;
  const s = d.song, a = s && arrOf(s), showArr = s && (a || state.arrOpen[s.id]);
  let chips = '';
  if (showArr) {
    let q = 0; const liveQ = state.live && state.live.deck === d.key && state.on ? state.live.q : -1;
    chips = html`<div class="sh-arr" data-arr="${s.id}"><button class="pill sh-arrname" data-a="menu:arrPick,${s.id}">${keepWidthOf(a ? a.name : 'As written', ['As written', ...s.arrangements.map(x => x.name)], 'capped')} ▾</button>${!a ? html`<span class="sub">Pick or make an arrangement to sing the groups in another order</span>` : [arrRuns(a.groups).map(({ g, start: n, count }) => {
      const len = s.slides.filter(sl => sl.enabled && sl.group === g).length, on = liveQ >= q && liveQ < q + len * count, pass = on && len ? Math.floor((liveQ - q) / len) + 1 : 0; q += len * count;
      return html`<button class="sh-chip ${on ? 'on' : ''}" style="--g:${groupColour(g)}" data-a="arrGo:${d.key},${n}" data-m="arrChip:${s.id},${n}" draggable="true" data-drag="arr:${s.id},${n}" title="Click to go there · drag to move · the arrow sets how many times"><i class="dot"></i>${g}${count > 1 ? html`<b class="sh-x mono">${on ? `${pass}/${count}` : '×' + count}</b>` : ''}<span class="sh-chipmore" data-a="menu:arrChip,${s.id},${n}" title="Times, move or remove">${I.chev}</span></button>`; }), html`<button class="iconbtn" data-a="menu:arrAdd,${s.id}" title="Add a group">${I.plus}</button>`]}</div>`;
  }
  const catHere = d.key.startsWith('cat-');      // a catalog song: to look at and add, not to change
  const tools = catHere ? '' : (!s ? (d.app ? html`<span class="pill">Opens in the app</span>` : d.kind === 'passage' ? html`<span class="pill">Bible</span>${onApp() ? '' : verTool(d)}` : d.kind === 'vox' ? html`<span class="pill">Live captions</span>` : '')
    : html`${d.slot ? html`<span class="pill">${d.slot}</span>` : ''}${s.loop ? html`<span class="pill">Loops</span>` : ''}<span class="sh-tools">${onApp() ? '' : html`<button class="iconbtn" data-a="songInfo:${s.id}" title="Details">${I.info}</button><button class="iconbtn" data-a="songWords:${s.id}" title="Edit Words">${I.words}</button><button class="iconbtn ${showArr ? 'lit' : ''}" data-a="songArr:${s.id}" title="Arrangement">${I.arr}</button>${verTool(d)}<button class="iconbtn ${s.notes ? 'lit' : ''}" data-a="songNotes:${s.id}" title="Notes">${I.notes}</button>`}${hasMenu(d.item ? 'item' : 'song') ? html`<button class="iconbtn" data-a="${d.item ? `menu:item,${d.key}` : `menu:song,${s.id}`}" title="More">${I.more}</button>` : ''}</span>`);
  const v = DOC.settings.view, wrap = body => html`<div class="${v === 'grid' ? 'grid' : v === 'easy' ? 'sh-list' : 'sh-tbl'}">${v === 'table' ? html`<div class="sh-thead"><span></span><span>Group</span><span>Words</span><span>Notes</span></div>` : ''}${body}</div>`;
  let body;
  if (a) {       // with an arrangement the slides stand in the order they are sung: a group sung again is shown again, and what is left out waits underneath
    const out = d.slides.map((_, i) => i).filter(i => !d.seq.includes(i));
    body = [wrap(d.seq.map((i, q) => slideTile(d, d.slides[i], i, { q, again: d.seq.indexOf(i) !== q, prev: q ? d.slides[d.seq[q - 1]].group : null }))),
      out.length ? [html`<div class="sh-outh cap">Not in this arrangement · still there to click</div>`, wrap(out.map((i, n) => slideTile(d, d.slides[i], i, { q: -1, out: true, prev: n ? d.slides[out[n - 1]].group : null })))] : ''];
  } else body = wrap(d.slides.map((sl, i) => slideTile(d, sl, i)));
  const askHere = s && state.changedOutside === s.id ? html`<div class="sh-ask"><i class="nk ask">?</i><span>This song was changed outside SoftPresenter. Read it again from its file, or keep SoftPresenter’s version?</span><button class="btn sm primary" data-a="outside:reload">Reload</button><button class="btn sm" data-a="outside:keep">Keep mine</button></div>` : '';
  return html`${at}<div class="grp-h" ${open} ${m}><b>${d.title}</b>${tools}<span class="sp"></span></div>${catHere ? catBar(d) : catLine(s)}${askHere}${chips}${body}`;
}
/* The media section's heading in the dashboard look (?media=1, a proposal, 9 December). Left: which media the strip shows, as
   a chooser key, and beside it ⋯ for managing media playlists (new, rename, follow a folder, delete), so choosing and managing
   are apart. Right: how media goes on screen, as the same row of keys the slides have (Cut, Dissolve, Fade) with the time
   beside it; then Add and Hide, as words. */
const urKeys = () => html`<button class="iconbtn ui-ur" data-a="undo" aria-label="Undo" ${undoStack.length ? { title: `Undo (${keyText('⌘Z')})` } : { disabled: true, title: 'Nothing to undo' }}>${I.undo}</button><button class="iconbtn ui-ur" data-a="redo" aria-label="Redo" ${redoStack.length ? { title: `Redo (${keyText('⇧⌘Z')})` } : { disabled: true, title: 'Nothing to redo' }}>${I.redo}</button>`;
/* ?media=3 (the owner, 9 December: "i would simplify it even more, i dont like how theres two rows of stuff"): one row. The
   slides' own row is gone; its keys sit at the right of the media heading (without the theme-version key: the owner, 11
   December, "whats the point of having theme in the media bin?", "lets remove it"). Left: the chooser (which also holds playing the
   playlist and its housekeeping, under a heading) and Hide, so the row is the same seven keys whatever is chosen. Add is the last tile of the strip. */
const mediaHead3 = mv => html`<div class="media-h mh mh3">
  <button class="mh-key mh-pick" data-a="menu:mediaSrc" title="${mv && mv.follow ? `Follows the folder ${mv.follow}. ` : ''}Choose which media the strip shows" aria-haspopup="menu"><span class="${mv ? 'rm-content' : ''}">${keepWidthOf(mv ? mv.name : 'All Media', ['All Media', ...DOC.mediaPlaylists.map(p => p.name)], 'capped')}</span>${I.chev}</button>
  <button class="mh-key sh-mhide" data-a="mediaHide" title="${mediaHid() ? 'Show the media strip' : 'Hide the media strip'}">${keepWidthOf(mediaHid() ? 'Show Media' : 'Hide', ['Show Media', 'Hide'])}</button>
  <span class="sp"></span>${urKeys()}
  <button class="mh-key mh-pick" data-a="menu:transAll" aria-haspopup="menu" title="How slides and media go on screen"><span>Transitions</span>${I.chev}</button>
  <button class="mh-key mh-pick" data-a="menu:slideView" aria-haspopup="menu" title="How the slides are drawn here"><span>View</span>${I.chev}</button></div>`;
const mediaHead = (mv, mt) => state.mediaLook === 3 ? mediaHead3(mv) : html`<div class="media-h mh"><span class="cap">Media</span>
  <button class="mh-key mh-pick" data-a="menu:mediaSrc" title="Choose which media the strip shows" aria-haspopup="menu"><span class="${mv ? 'rm-content' : ''}">${keepWidthOf(mv ? mv.name : 'All Media', ['All Media', ...DOC.mediaPlaylists.map(p => p.name)], 'capped')}</span>${I.chev}</button><button class="iconbtn mh-more" data-a="menu:mediaMng" aria-label="Media playlists: new, rename, delete" title="Media playlists: new, rename, delete">${I.more}</button>
  ${mv ? html`<button class="mh-key" data-a="playMp:${mv.id}">${I.play} Play</button>${mv.follow ? html`<span class="pill">Follows ${mv.follow}</span>` : ''}` : ''}<span class="sp"></span>
${state.mediaLook >= 2 ? '' : html`  <div class="seg mh-seg" role="group" aria-label="How media goes on screen" title="How media goes on screen">${['Cut', 'Dissolve', 'Fade'].map(k => html`<button class="${mt.kind === k ? 'on' : ''}" data-a="mediaKind:${k}">${k}</button>`)}</div><button class="mh-key mh-time" data-a="menu:mediaTime" aria-haspopup="menu" title="How long it takes" ${{ disabled: mt.kind === 'Cut' }}><span>${keepWidthOf(`${mt.kind === 'Cut' ? MEDIA_TIMES[1] : mt.time} s`, MEDIA_TIMES.map(t => `${t} s`))}</span>${I.chev}</button>`}
  <button class="mh-key" data-a="addMedia" title="Add pictures or videos">${I.plus} Add</button><button class="mh-key sh-mhide" data-a="mediaHide" title="${mediaHid() ? 'Show the media strip' : 'Hide the media strip'}">${keepWidthOf(mediaHid() ? 'Show Media' : 'Hide', ['Show Media', 'Hide'])}</button></div>`;
/* ?media=2 (the owner, 9 December: "the cut desolve and other buttons faders sliders in that row just adds a lot of things to
   subcontiously track"): what is set once leaves the rows. One key, Transitions, holds how slides and how media go on screen and
   what Next does at a song's end; one key, View, holds how the slides are drawn and how large. Neither key's words change. */
M.transAll = () => { const st = DOC.settings, tr = st.transition, mt = DOC.mediaTransition, other = tr.kind !== 'Cut' && tr.kind !== 'Dissolve'; return [
  { head: 'Slides go on with' }, { t: 'Cut', on: tr.kind === 'Cut', f: () => A.trans(['Cut']) }, { t: 'Dissolve', on: tr.kind === 'Dissolve', f: () => A.trans(['Dissolve']) }, { t: other ? `${tr.kind}, and Others…` : 'Another…', on: other, f: () => A.transSheet() },
  { head: 'Media goes on with' }, ...[['Cut', 0], ['Dissolve', .4], ['Dissolve', 1], ['Fade', 1]].map(([kind, time]) => ({ t: kind === 'Cut' ? 'Cut' : `${kind}, ${time} s`, on: mt.kind === kind && mt.time === time, f: () => mutate(() => { DOC.mediaTransition = { kind, time }; }) })),
  { head: 'At the end of a song, Next' }, { t: 'Goes On to the Next Song', on: st.continuous, app: 'show', f: () => { if (!st.continuous) A.continuous(); } }, { t: 'Stays on the Last Slide', on: !st.continuous, app: 'show', f: () => { if (st.continuous) A.continuous(); } }]; };
M.slideView = () => { const st = DOC.settings, size = n => () => { st.size = n; render(); }; return [
  { head: 'Show the slides as' }, ...[['grid', 'Pictures'], ['easy', 'Words Only'], ['table', 'A Table']].map(([k, t]) => ({ t, on: st.view === k, f: () => A.view([k]) })),
  { head: 'Size' }, ...[['Small', 150], ['Medium', 210], ['Large', 280]].map(([t, n]) => ({ t, on: Math.abs(st.size - n) < 30, f: size(n) }))]; };
const MEDIA_TIMES = [.2, .4, .5, 1, 2];
A.mediaKind = ([kind]) => mutate(() => { const t = DOC.mediaTransition; DOC.mediaTransition = { kind, time: kind === 'Cut' ? 0 : t.time || .4 }; });
M.mediaTime = () => MEDIA_TIMES.map(time => ({ t: `${time} s`, on: DOC.mediaTransition.time === time, f: () => mutate(() => { DOC.mediaTransition = { kind: DOC.mediaTransition.kind, time }; }) }));
M.mediaMng = () => { const mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView), all = M.mediaSrc(), pick = p => all.find(x => x && x.t && x.t.startsWith(p)); return [
  pick('New Media Playlist'), { head: mv ? `“${mv.name}”` : 'Choose a media playlist to change it' },
  mv ? { t: 'Rename', f: () => renameAt('[data-a="menu:mediaSrc"] span', mv.name, v => mutate(() => { mv.name = v; }), 'Rename') } : { t: 'Rename', dim: true, f: () => {} },
  mv ? pick('Follow a Folder') || pick('Stop Following') : { t: 'Follow a Folder…', dim: true, f: () => {} },
  mv ? pick('Delete') : { t: 'Delete', dim: true, f: () => {} }, pick('Add the Sample') && { sep: true }, pick('Add the Sample')]; };
function renderShowCentre() {
  const st = DOC.settings, tr = st.transition, mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView);
  $('media').hidden = false; $('foot').hidden = state.mediaLook === 3;
  $('slides').className = 'slides';
  document.documentElement.style.setProperty('--tile', st.size + 'px');
  const ds = decks(), place = placeBefore(); tileBefore();
  put('slides', ds.length ? [ds.map(deckHTML), html`<i class="sh-tail" aria-hidden="true" style="height:${tailRoom}px"></i>`] : state.src.type === 'pl'
    ? html`<div class="sh-empty"><b>${playlist().name} is empty</b><span>A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come.</span>
        ${!hasMenu('addItem') ? '' : html`<div><button class="btn primary" data-a="emptyAdd:song">${I.plus} Add a song</button>${onApp() ? '' : html`<button class="btn" data-a="emptyAdd:passage">Add a Bible passage</button>`}<button class="btn" data-a="emptyAdd:header">Add a header</button>${onApp() ? '' : html`<button class="btn" data-a="importSheet">Import…</button>`}</div>`}</div>`
    : html`<div class="sh-empty"><b>No song is open</b><span>${librarySongs().length ? 'Pick a song on the left to see its slides.' : 'This library has no songs yet.'}</span><div>${canMake() ? html`<button class="btn primary" data-a="newSong">${I.plus} New song</button>` : ''}${onApp() ? '' : html`<button class="btn" data-a="importSheet">Import…</button>`}</div></div>`);
  keepTile(ds); sizeTail(); placeAfter(place);
  if (state.mediaLook === 3) put('foot', '');
  else if (state.mediaLook === 2) put('foot', html`<button class="mh-key mh-pick" data-a="menu:transAll" aria-haspopup="menu" title="How slides and media go on screen"><span>Transitions</span>${I.chev}</button>
    ${DOC.versions.length ? html`<button class="btn sh-vbtn ${state.version ? 'lit' : ''}" data-a="menu:version" title="Theme version: ${state.version ? `the ${versionName(state.version.id)} version is on` : 'the usual look'}" aria-label="Theme version">${I.theme}<i class="chev">▾</i></button>` : ''}<span class="sp"></span>
    <button class="iconbtn ui-ur" data-a="undo" aria-label="Undo" ${undoStack.length ? { title: `Undo (${keyText('⌘Z')})` } : { disabled: true, title: 'Nothing to undo' }}>${I.undo}</button><button class="iconbtn ui-ur" data-a="redo" aria-label="Redo" ${redoStack.length ? { title: `Redo (${keyText('⇧⌘Z')})` } : { disabled: true, title: 'Nothing to redo' }}>${I.redo}</button>
    <button class="mh-key mh-pick" data-a="menu:slideView" aria-haspopup="menu" title="How the slides are drawn here"><span>View</span>${I.chev}</button>`);
  else put('foot', html`<div class="seg"><button class="${tr.kind === 'Cut' ? 'on' : ''}" data-a="trans:Cut">Cut</button><button class="${tr.kind === 'Dissolve' ? 'on' : ''}" data-a="trans:Dissolve">Dissolve</button>
      <button class="${tr.kind !== 'Cut' && tr.kind !== 'Dissolve' ? 'on' : ''}" data-a="transSheet" title="Every other transition">${keepWidthOf(tr.kind !== 'Cut' && tr.kind !== 'Dissolve' ? tr.kind : 'Advanced', ['Advanced', ...TRANSITIONS.filter(k => k !== 'Cut' && k !== 'Dissolve')], 'sh-trk')} ▾</button></div>
    <i class="sh-div"></i><button class="btn ${st.continuous ? 'onkey' : ''}" data-a="continuous" title="Next at the end of a song goes on to the next song">Continuous</button>
    ${DOC.versions.length ? html`<button class="btn sh-vbtn ${state.version ? 'lit' : ''}" data-a="menu:version" title="Theme version: ${state.version ? `the ${versionName(state.version.id)} version is on` : 'the usual look'}. Choose a version, such as ${DOC.versions[0].name}, for every screen whose theme has it" aria-label="Theme version">${I.theme}<i class="chev">▾</i></button>` : ''}
    <i class="sh-div sh-urdiv"></i><button class="iconbtn ui-ur" data-a="undo" aria-label="Undo" ${undoStack.length ? { title: `Undo (${keyText('⌘Z')})` } : { disabled: true, title: 'Nothing to undo' }}>${I.undo}</button><button class="iconbtn ui-ur" data-a="redo" aria-label="Redo" ${redoStack.length ? { title: `Redo (${keyText('⇧⌘Z')})` } : { disabled: true, title: 'Nothing to redo' }}>${I.redo}</button><span class="sp"></span>
    <div class="seg">${[['grid', I.grid, 'Grid'], ['easy', I.easy, 'Words only'], ['table', I.table, 'Table']].map(([k, ic, t]) => html`<button class="${st.view === k ? 'on' : ''}" data-a="view:${k}" title="${t}">${ic}</button>`)}</div>
    <input type="range" min="130" max="340" value="${st.size}" data-i="size" aria-label="Slide size">`);
  renderMediaStrip();
}
// The media strip under the slides, and under the Bible page (which draws it too, so its Hide and Show work there).
// The two Add tiles after the last item: Add Media opens the file picker at once, Add Video Input the window that chooses one. A
// phone on the real page has them too (the owner, 16 December: "shouldnt i be able to add media and add ndi inputs to display via phone?").
const binAddTiles = () => [html`<button class="clip sh-addtile" data-a="addMedia" title="Add pictures or videos from this computer" aria-label="Add pictures or videos"><div class="pic"><svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true"><path d="M9 3v12M3 9h12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg></div><div class="nm">${state.ndiMedia ? 'Add Media' : 'Add'}</div></button>`,
      state.ndiMedia ? html`<button class="clip sh-addtile" data-a="addInput" aria-haspopup="menu" title="Add a live video input: a camera or computer sending over NDI, or an iPhone, iPad or Mac screen" aria-label="Add a video input"><div class="pic"><svg width="22" height="18" viewBox="0 0 22 18" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="4" width="12" height="10" rx="2.2"/><path d="M14 8.1l5-2.700v7.200l-5-2.700"/></svg></div><div class="nm">Add Video Input</div></button>` : ''];
function renderMediaStrip() {
  const st = DOC.settings, tr = st.transition, mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView), ds = decks(), ups = remoteUploadTiles();      /* files being sent from this device (the real page) */
  const list = (mv ? mv.items.map(mediaById).filter(Boolean) : DOC.media).filter(m => !m.deck), mt = DOC.mediaTransition;
  put('media', html`${mediaRowsOn() && !mediaHid() ? html`<div class="media-grip" data-grip="media" title="Drag to give the media more rows, or fewer" aria-label="Drag to give the media more rows, or fewer"></div>` : ''}${state.mediaLook ? mediaHead(mv, mt) : html`<div class="media-h"><span class="cap">Media</span><kbd class="kh">${keyText('⇧⌘M')} then 1–9</kbd><button class="pill" data-a="menu:mediaSrc">${keepWidthOf(mv ? mv.name : 'All Media', ['All Media', ...DOC.mediaPlaylists.map(p => p.name)], 'capped')} ▾</button>
      ${mv ? html`<button class="btn sm" data-a="playMp:${mv.id}">${I.play} Play this playlist</button>${mv.follow ? html`<span class="pill">Follows ${mv.follow}</span>` : ''}` : ''}
      <span class="sp"></span><button class="pill" data-a="menu:mediaTr">${keepWidthOf(mt.kind === 'Cut' ? 'Cut' : `${mt.kind} ${mt.time}s`, M.mediaTr().map(x => x.t))} ▾</button><button class="iconbtn" data-a="addMedia" title="Add pictures or videos">${I.plus}</button><button class="iconbtn sh-mhide ${mediaHid() ? 'up' : ''}" data-a="mediaHide" title="${mediaHid() ? 'Show the media strip' : 'Hide the media strip'}" aria-label="${mediaHid() ? 'Show the media strip' : 'Hide the media strip'}">${I.chev}</button></div>`}
    ${mv && mv.announce && !mediaHid() ? html`<p class="mh-ann">${list.some(m => m.input) ? 'Clicks here play on Announcements; video inputs go behind the words' : 'Clicks here play on the Announcements layer'}</p>` : ''}<div class="bin ${mediaRowsOn() ? 'rows' : ''}" ${{ hidden: !!mediaHid(), style: mediaRowsOn() ? `--rows:${mediaRows()}` : null }}>${brokenFile('bin') ? brokenCard('The media bin couldn’t be read', 'Its file', 'Until SoftPresenter starts again, pictures and videos can’t be added to it, removed or changed.') : list.length || ups.length ? list.map(m => { const mi = inputOf(m); return html`<button class="clip ${state.mediaOn === m.id ? 'on' : ''} ${state.mediaPick.includes(m.id) ? 'pickd' : ''} ${mi && (onApp() ? mi.off || mi.wait || mi.gone || mi.up === 'waiting' || mi.up === 'none' : !mi.live) ? 'ndi-off' : ''}" ${mi ? { title: mi.kind === 'airplay' ? (mi.live ? `AirPlay: ${mi.device}` : mi.off ? 'AirPlay is switched off' : mi.how) : onApp() && inputSays(mi) ? inputSays(mi) : mi.live || (onApp() && !mi.gone) ? `${mi.plug}: ${mi.from || mi.name}` : mi.gone ? `${mi.name}: ${mi.gone}. It shows as soon as it is back` : `${mi.from} has no signal now. It shows as soon as it has one` } : m.refused ? { title: m.refused } : null} data-a="media:${m.id}" data-m="media:${m.id}" draggable="true" data-drag="media:${m.id}">
      <div class="pic ${mi && mi.live && !onApp() ? 'ndi-mov ndi-mov' + mi.look % 3 : ''}" style="background:${m.bg}">${mi && mi.live && !onApp() ? html`<i class="ndi-fig"></i>` : ''}${m.poster ? html`<img class="sl-img" src="${m.poster}" alt="" draggable="false">` : ''}${bdIs(m) ? html`<span class="vlen bd-tag" title="The screens show this picture where they would be black">Backdrop</span>` : ''}${m.video ? state.mediaLook ? html`<span class="vlen mh-v" title="A video${(m.end || (m.loop ? 'loop' : '')) === 'loop' ? ' that plays again from its start' : ''}"><svg width="7" height="8" viewBox="0 0 7 8"><path d="M0 0v8l7-4z" fill="currentColor"/></svg>${m.length ? lenText(m.length) : typeof phLinesHere === 'function' && phLinesHere() ? html`<span>Video</span>` : ''}${(m.end || (m.loop ? 'loop' : '')) === 'loop' ? I.loop : ''}</span>`      /* the phone view: a film whose length the app has not told says so in a word */ : html`<span class="vlen">${m.length ? lenText(m.length) : ''}</span>` : ''}${(m.starts || []).length + (m.ends || []).length ? html`<span class="sh-clipacts" aria-label="Does things when it starts or ends">${(m.starts || []).length + (m.ends || []).length}</span>` : ''}${mi && mi.wait ? html`<span class="ap-how">${mi.how}</span>` : ''}${mi ? html`<span class="vlen ndi-b">${mi.live ? html`<i></i>${mi.kind === 'airplay' ? html`<span class="rm-content">${mi.device}</span>` : mi.plug}${m.mute ? ' · muted' : ''}` : mi.kind === 'airplay' ? (mi.off ? 'AirPlay is off' : 'Waiting for a device') : onApp() && mi.up ? (mi.up === 'waiting' ? 'Waiting for a picture' : 'No picture') : onApp() && !mi.gone ? mi.plug : mi.gone ? (mi.kind === 'card' ? 'Not connected' : ndiState() === 'none' ? 'NDI not installed' : 'Not sending') : 'No signal'}</span>` : ''}<span class="sh-clipmore" data-a="menu:media,${m.id}" title="More">${I.more}</span></div><div class="nm" title="${m.name}">${mediaLabel(m)}</div></button>`; }).concat(ups, !mv || state.mediaLook === 3 ? binAddTiles() : [])
           /* the Add tile, as the app has it: after the last item of All Media, a picture's size; drawn quietly here, a thin plus in an empty frame with Add where a name goes */ : typeof phApp === 'function' && phApp() ? (mv && state.mediaLook !== 3 ? html`<p class="ph-empty">This media playlist is empty</p>` : binAddTiles())      /* a phone on the real page: the two Add tiles, as the desktop page draws them */
      : html`<button class="sh-binempty" data-a="addMedia">${I.plus} ${mv ? 'This media playlist is empty. Add pictures or videos' : 'Add pictures or videos to show behind the words'}</button>${!mv && samplesMissing().length ? html`<button class="sh-binempty sh-binsample" data-a="sampleBackgrounds">Or use the sample backgrounds</button>` : ''}`}</div>`);
}
A.trans = ([kind]) => mutate(() => { DOC.settings.transition = { kind, time: kind === 'Cut' ? 0 : .5, dir: 'Left' }; });
A.transSheet = () => { const t = DOC.settings.transition; openSheet({ title: 'Transition for all slides',
  body: html`${field('Kind', html`<select class="sel" id="trKind">${options(TRANSITIONS, t.kind)}</select>`)}${field('Time', html`<input type="range" id="trTime" min="0" max="5" step="0.1" value="${t.time}" style="width:100%">`)}${field('Direction', html`<select class="sel" id="trDir">${options(['Left', 'Right', 'Up', 'Down'], t.dir)}</select>`)}`,
  note: 'A song and a slide can each have their own, from their menus', buttons: [{ t: 'Cancel' }, { t: 'Use it', primary: true, f: () => mutate(() => { DOC.settings.transition = { kind: $('trKind').value, time: +$('trTime').value, dir: $('trDir').value }; }) }] }); };
A.continuous = () => mutate(() => { DOC.settings.continuous = !DOC.settings.continuous; });
A.view = ([v]) => { DOC.settings.view = v; render(); };

/* ───────── media bin ───────── */
A.media = ([id], el, ev) => { if (ev && (ev.metaKey || ev.ctrlKey || ev.shiftKey)) { state.mediaPick.includes(id) ? state.mediaPick.splice(state.mediaPick.indexOf(id), 1) : state.mediaPick.push(id); return render(); } state.mediaPick = [];
  if (tapAnnounces(id)) return;      // in a media playlist that always plays there: from this one on
  if (onApp()) return showMedia(id);      // what a tap does with one that plays on the announcements layer is the app's to say
  if (state.ann && state.ann.media === id && !state.annOffSlides) return;      // already showing over the slides: nothing changes
  if (state.annLast === id) return playAnnMedia(id);      // what played on the announcements layer plays there again, every time
  showMedia(id); };
A.playMp = ([id]) => playMediaPlaylist(id);
/* Video inputs in the media strip (approved 11 December; built 10 and 11 December). The owner: "we need to make the ui better to be
   albe to add ndi sources and the selecting of it needs to be better than it is rightnow"; "its not only ndi but also input
   video via decklink and other input cards". In the app, Add NDI Source makes an empty item whose source is chosen afterwards
   in the tile's menu. Here an input is any live picture coming in: over the network (NDI), or through a capture card or USB
   device on this computer. Adding and choosing are one step, in one window, and a media item made from one has `input`: its id. */
const CARD_INPUTS = [      /* the sample's capture inputs; the app lists what its cards report */
  { id: 'card:decklink-duo2:1', kind: 'card', name: 'DeckLink 1', from: 'Duo 2 · Input 1', plug: 'SDI', fmt: '1080p59.94', live: true },
  { id: 'card:decklink-duo2:2', kind: 'card', name: 'DeckLink 2', from: 'Duo 2 · Input 2', plug: 'SDI', fmt: '', live: false },
  { id: 'card:usb:1', kind: 'card', name: 'USB Capture', from: 'USB Capture HDMI', plug: 'USB', fmt: '1080p60', live: true }];
const NDI_BG = ['linear-gradient(160deg,#2b3a4a,#11161c 70%)', 'linear-gradient(200deg,#4a3a2b,#1c1611 70%)', 'linear-gradient(140deg,#2b4a3c,#111c17 70%)', 'linear-gradient(170deg,#3d2b4a,#16111c 70%)', 'linear-gradient(150deg,#4a2b33,#1c1114 70%)', 'linear-gradient(190deg,#2b424a,#11181c 70%)'];
const ndiFound = () => ndiState() === 'found' && !state.ndiEmpty ? NDI_SOURCES.filter(n => !n.own && !(state.ndiLost || []).includes(n.id)) : [];
const cardInputs = () => state.noCards ? [] : CARD_INPUTS;
/* AirPlay (the owner, 23 December: an iPhone, iPad or Mac screen is a video input like the others): one input for whoever shows a
   screen, with a picture while somebody does. off and wait say why it has none; how says what to do on the phone. */
const airplayInput = () => { const real = typeof REMOTE !== 'undefined' && REMOTE.on, a = real ? state.airplay : { id: 'airplay', on: mirrorSet().on, how: `On the iPhone: Control Center, Screen Mirroring, ${mirrorSet().name}`, device: state.mirrorDevice }; if (!a) return [];
  return [{ id: a.id, kind: 'airplay', name: 'AirPlay', from: 'iPhone, iPad or Mac screen', plug: 'AirPlay', fmt: '', live: !!(a.on && a.device), off: !a.on, wait: !!a.on && !a.device, how: a.how, device: a.device || '' }]; };
/* every input there is now, in one shape: { id, kind: 'ndi' | 'card' | 'airplay', name, from, plug, fmt, live, look } */
const videoInputs = () => [...ndiFound().map(n => ({ id: n.id, kind: 'ndi', name: n.name, from: n.host, plug: 'NDI', fmt: onApp() ? '' : ['1080p59.94', '1080p29.97', '720p60'][NDI_SOURCES.indexOf(n) % 3], live: !onApp() }))      /* the app sends names only: no format, and nothing of whether it has a picture */, ...cardInputs(), ...airplayInput()].map(x => ({ ...x, look: inputLook(x.id) }));
const inputLook = id => { const n = [...NDI_SOURCES.map(x => x.id), ...CARD_INPUTS.map(x => x.id)].indexOf(id); return Math.max(0, n) % NDI_BG.length; };
/* a media item's input as it is now; an NDI one that left the network, or a card pulled out, is still named, with gone: why */
/* On a page that runs the app: what the app says of the picture of the input on the media layer (parts.media.input), `up`: 'waiting', 'showing' or
   'none'; '' for every other tile, and with an app that doesn't send it. Nothing is said of a picture that the app hasn't said. */
const inputUp = m => (onApp() && state.mediaOn === m.id && state.inputNow && state.inputNow.id === m.id && ['waiting', 'showing', 'none'].includes(state.inputNow.state) ? state.inputNow.state : '');
const inputSays = x => x.up === 'waiting' ? `Waiting for a picture from ${x.name}` : x.up === 'none' ? `No picture from ${x.name}` : '';
const inputOf = m => { const x = inputFound(m); if (!x || !onApp()) return x; const up = inputUp(m), gone = up === 'showing' || (x.kind === 'ndi' && !up && ndiState() === 'looking') ? '' : x.gone;      /* still looking: not found yet is not gone */
  return { ...x, gone, up, live: x.kind === 'airplay' ? x.live : up === 'showing' }; };
const inputFound = m => { if (!m || !m.input) return null; const x = videoInputs().find(v => v.id === m.input); if (x) return x;
  if (onApp() && m.inputKind !== 'network') return { id: m.input, kind: 'card', name: m.inputName || m.name, from: '', plug: m.inputKind === 'airplay' ? 'AirPlay' : 'Video input', fmt: '', live: false, look: 0, gone: '' };      /* a camera or capture card at the computer: its name and kind, as the app lists none of them */
  const nd = !m.input.startsWith('card:'), was = nd ? ndiSource(m.input) : CARD_INPUTS.find(c => c.id === m.input);
  return { id: m.input, kind: nd ? 'ndi' : 'card', name: was ? was.name : m.input, from: (was && (was.host || was.from)) || '', plug: nd ? 'NDI' : was ? was.plug : '', fmt: '', live: false, look: inputLook(m.input), gone: nd ? (ndiState() === 'none' ? 'NDI isn’t installed on this computer' : 'It isn’t sending now') : 'Its card isn’t connected' }; };
const inputUsed = id => DOC.media.some(m => m.input === id);
const addInput = id => { const x = videoInputs().find(v => v.id === id); if (!x) return; const m = { id: newId('m'), name: x.name, input: id, bg: NDI_BG[x.look], scaling: 'Scale to Fill' };
  mutate(() => { DOC.media.push(m); const mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView); if (mv) mv.items.push(m.id); }); const t = document.querySelector(`.clip[data-a="media:${m.id}"]`); if (t) t.scrollIntoView({ block: 'nearest', inline: 'nearest' }); };
const setInput = (m, id) => mutate(() => { const was = inputOf(m), x = videoInputs().find(v => v.id === id); if (!x) return; if (!was || m.name === was.name) m.name = x.name; m.input = id; m.bg = NDI_BG[x.look]; });
/* Two Add tiles (the owner, 10 December: "i do like how instantly we can click on the add and it opens the search finder to
   import video, so im thinking maybe two boxes, one add media other add video input"). Add Media opens the file picker at
   once, as before. Add Video Input opens the window below; a click on an input makes its tile. */
A.addMedia = () => pickFiles('image/*,video/*', addMediaFiles);
/* The window that chooses a video input (the owner: "can we make the ndi select for dropdown better?", "ok i like the popup",
   "can you preview the sources?", "can we polish the popup", "can we make the video input screen popup clenaer? i dont rly
   like how we break up netwrok and capture cards"). One grid of every input there is, four across, however it comes in. A
   card is its live picture (a moving stand-in in the sample; the light stream in the app; on a page that runs the app only the
   kind of input and its name, as no picture is sent, nor whether there is one) with a lamp while it has a picture, its
   name with a lamp beside it as the layer keys have (lit while it has a picture), and one line saying how it comes in and from where ("NDI · STREAM-PC", "SDI · DeckLink Duo 2, Input 1"). An input
   already in the strip has a tick on its picture. One click uses it and closes the window. NDI not being installed is one
   quiet line under the grid, with its key. With id, the same window changes that tile's input. */
/* what else the app says of an input, on a phone's row: who shows a screen by AirPlay, or that nobody does; and of the one on the media layer whether it has a picture */
const inputKnown = x => { const m = DOC.media.find(m => m.input === x.id && inputUp(m)), up = m && inputUp(m), says = x.kind === 'airplay' ? x.device || (x.off ? 'AirPlay is off' : 'Waiting for a device') : up === 'none' ? 'No picture' : up === 'waiting' ? 'Waiting for a picture' : '';
  return says ? html`<span class="ndi-known"> · <span class="${x.device ? 'rm-content' : ''}">${says}</span></span>` : ''; };
const inputSheet = id => { const m = id && mediaById(id), now = inputOf(m), st = ndiState(), all = videoInputs();
  const card = x => { const on = !!m && m.input === x.id, used = !m && inputUsed(x.id); return html`<button class="ndi-card ${on ? 'on' : ''}" data-a="inputPick:${x.id}" title="${m ? `Show ${x.name} in this tile` : `Add ${x.name} to the media strip`}${x.fmt ? ` (${x.fmt})` : ''}${used ? '. It is already in the strip' : ''}">
      <span class="ndi-pic ${x.live && !onApp() ? 'ndi-mov ndi-mov' + x.look % 3 : 'ndi-dark'}" style="background:${x.live && !onApp() ? NDI_BG[x.look] : '#0c0c0c'}">${onApp() ? html`<i class="ndi-nosig rm-content">${x.device || x.plug}</i>` : x.live ? html`<i class="ndi-fig"></i>` : x.kind === 'airplay' ? '' : html`<i class="ndi-nosig">No signal</i>`}${on || used ? html`<i class="ndi-tick" title="${on ? 'This tile shows it' : 'Already in the strip'}">${I.check}</i>` : ''}</span>
      <span class="ndi-nm">${onApp() ? '' : html`<i class="lamp ${x.live ? 'run' : ''}" title="${x.live ? 'It has a picture now' : 'No picture now'}"></i>`}<b class="rm-content" dir="auto">${x.name}</b></span><span class="ndi-sub">${x.kind === 'airplay' ? x.from : [x.plug, x.from.replace(' · ', ', ')].filter(Boolean).join(' · ')}${inputKnown(x)}</span></button>`; };
  openSheet({ key: 'inputPick', wide: true, cls: 'ndi-sheet', inputFor: id || null, title: m ? `Choose the input for “${m.name}”` : 'Add a video input',
    body: html`${now && now.gone ? html`<div class="ndi-lost"><i class="nk ask">!</i><span><b>${now.name}</b>: ${now.gone.charAt(0).toLowerCase() + now.gone.slice(1)}. The tile shows it again as soon as it is back; or choose another.</span></div>` : ''}
      ${all.length ? html`<div class="ndi-grid">${all.map(card)}</div>` : html`<div class="ndi-empty"><b>${st === 'looking' ? 'Looking for video inputs…' : 'No video inputs yet'}</b><span>${typeof REMOTE !== 'undefined' && REMOTE.on ? 'A camera or computer sending over NDI shows here as soon as it is there.' : 'A camera or computer sending over NDI, a capture card or a USB capture device shows here as soon as it is there.'}</span></div>`}
      ${st === 'none' ? html`<div class="ndi-line"><span>NDI isn’t installed, so cameras and computers on the network don’t show here.</span><button class="btn sm" data-a="ndiIn:open">Install NDI…</button></div>` : ''}`,
    note: all.length ? (st === 'looking' ? 'Still looking on the network…' : 'New inputs show here by themselves') : '', buttons: [{ t: 'Cancel' }] }); };
A.addInput = () => inputSheet(null);
A.inputPick = ([id]) => { const m = state.sheet && state.sheet.inputFor && mediaById(state.sheet.inputFor); closeSheet(); if (m) setInput(m, id); else addInput(id); };
// The media strip folds away to its heading and back (it was View › Media Bin in the Mac menu); ⇧⌘M opens it again to number what is in it
// The Bible view keeps its own word on the media strip, and starts with it put away: the page is for reading (the proposal of 11 December).
const bibleOwnStrip = () => state.mode === 'bible' && !!state.bibleNew, mediaHid = () => bibleOwnStrip() ? !state.bible.mediaShown : !!state.mediaHidden;
A.mediaHide = () => { if (bibleOwnStrip()) state.bible.mediaShown = !state.bible.mediaShown; else state.mediaHidden = !state.mediaHidden; render(); };
// Media in rows (the owner, 28 November: "it should stack in rows instead of being one big row, one big row isnt rly optimal to
// find things quickly"). Tiles keep their size and wrap; the section shows a row and a half unless changed (his: "so the media bar
// dosent take up all the space for slides"), up to three and a half, and scrolls up and down for the rest. Its top edge drags to give it more rows or fewer, a row at a time; remembered on this
// computer. ?mediarow=1 shows the one long row as it was.
const MEDIA_ROW_H = 104;      // a tile (72) with its name, and the gap under it; the section shows its rows and half of the next (the owner: "1 and a half")
const mediaRowsOn = () => state.mediaRowsOff !== true;
const mediaRows = () => Math.max(1, Math.min(3, DOC.settings.mediaRows || 1));      // one row and a half unless changed; up to three and a half
document.addEventListener('pointerdown', e => { const g = e.target.closest && e.target.closest('[data-grip="media"]'); if (!g) return; e.preventDefault(); const y0 = e.clientY, r0 = mediaRows(); g.setPointerCapture(e.pointerId); g.classList.add('on');
  const move = ev => { const r = Math.max(1, Math.min(3, r0 + Math.round((y0 - ev.clientY) / MEDIA_ROW_H))); if (r !== mediaRows()) { DOC.settings.mediaRows = r; const b = document.querySelector('.bin.rows'); if (b) b.style.setProperty('--rows', r); } };
  const up = () => { g.removeEventListener('pointermove', move); g.removeEventListener('pointerup', up); g.removeEventListener('pointercancel', up); g.classList.remove('on'); render(); };
  g.addEventListener('pointermove', move); g.addEventListener('pointerup', up); g.addEventListener('pointercancel', up); });
// The sample backgrounds that come with the app (CC0, drawn for it; design-requests/backgrounds): added to the media bin as any
// picture is, and gathered in their own media playlist so they are easy to find and to remove together. One already in the
// bin is not added twice; once all are in, the media playlist itself is how to reach them.
const SAMPLE_BACKGROUNDS = [['Still.jpg', 'still'], ['First Light.jpg', 'first-light'], ['Night Blue.jpg', 'night-blue'], ['Evening Hills.jpg', 'evening-hills'],
  ['Olive.jpg', 'olive'], ['Room Out of Focus.jpg', 'room-out-of-focus'], ['Drifting Light.mp4', 'drifting-light', 16]];
const samplesMissing = () => SAMPLE_BACKGROUNDS.filter(([name]) => !DOC.media.some(m => m.sample === name));
A.sampleBackgrounds = () => {
  const add = samplesMissing(), mp = () => DOC.mediaPlaylists.find(p => p.sample);
  if (!add.length) { if (mp()) { state.mediaView = mp().id; render(); } return; }
  mutate(() => {
    const made = add.map(([name, file, length]) => ({ id: newId('m'), name, sample: name, bg: `url("samples/${file}.jpg") center / cover`, scaling: 'Scale to Fill', ...(length ? { video: true, length, loop: true } : {}) }));
    DOC.media.push(...made);
    if (!mp()) DOC.mediaPlaylists.push({ id: newId('mp'), name: 'Sample Backgrounds', items: [], follow: null, sample: true });
    const p = mp(); p.items.push(...made.map(m => m.id)); state.mediaView = p.id;
  });
};
// A picture's or video's place in the strip: in a media playlist its list of ids, in All Media the bin itself. Moving one
// changes only the order: what is on screen stays on screen, with its ring.
const mediaOrder = () => state.mediaView ? byId(DOC.mediaPlaylists, state.mediaView).items : null;
function mediaMove(id, toId, after) { const L = mediaOrder();
  if (L) { const from = L.indexOf(id); let to = L.indexOf(toId) + (after ? 1 : 0); if (from < 0 || to < 0) return; if (from < to) to--; L.splice(to, 0, L.splice(from, 1)[0]); return; }
  const m = mediaById(id), at = mediaById(toId); if (!m || !at || m === at) return; DOC.media.splice(DOC.media.indexOf(m), 1); DOC.media.splice(DOC.media.indexOf(at) + (after ? 1 : 0), 0, m); }
const mediaShown = () => { const L = mediaOrder(); return (L ? L.map(mediaById).filter(Boolean) : DOC.media).filter(m => !m.deck).map(m => m.id); };
M.media = ([id]) => { const m = mediaById(id), d = decks().find(x => x.key === state.openItem && x.song) || decks().find(x => x.song); return [
  { t: 'Show', app: 'show', f: () => tapAnnounces(id) || showMedia(id) },
  { t: 'Play on Announcements Layer', app: 'show', f: () => playAnnMedia(id) },
  m.input && { t: 'Change Input…', f: () => inputSheet(m.id) },
  m.input && { t: 'Sound', on: !m.mute, f: () => mutate(() => { m.mute = !m.mute; }) },
  m.input && { t: 'Rename…', f: () => ask('Rename', 'Name', m.name, v => mutate(() => { m.name = v; })) },
  { t: 'Scaling', sub: ['Scale to Fill', 'Scale to Fit', 'Stretch to Fill'].map(s => ({ t: s, on: m.scaling === s, f: () => mutate(() => { m.scaling = s; }) })) },
  !m.video && !m.input && !state.bdOld && { t: bdIs(m) ? 'Stop Using as Backdrop' : 'Use as Backdrop', on: bdIs(m), f: () => bdIs(m) ? A.bdClear() : A.bdSet([m.id]) },
  m.video && { t: 'Loop', on: m.loop, f: () => mutate(() => { m.loop = !m.loop; }) },
  m.video && state.vidLook === 'c' && { t: 'At the End', sub: VID_ENDS.map(([e, name, why]) => ({ t: `${name}: ${why.toLowerCase()}`, on: (m.end || (m.loop ? 'loop' : 'stop')) === e, f: () => mutate(() => { m.end = e; m.loop = e === 'loop'; if (state.mediaOn === m.id) state.video.loop = m.loop; }) })) },
  m.video && state.vidLook === 'c' && state.mediaOn === m.id && { t: `Start Here Every Time (${mmss(state.video.pos)})`, f: () => A.vidMark(['in']) },
  m.video && state.vidLook === 'c' && state.mediaOn === m.id && { t: `End Here Every Time (${mmss(state.video.pos)})`, f: () => A.vidMark(['out']) },
  m.video && state.vidLook === 'c' && (m.in || m.out) && { t: `Play the Whole Video (now ${mmss(m.in || 0)} to ${mmss(m.out || m.length)})`, f: () => mutate(() => { m.in = 0; m.out = 0; }) },
  !(typeof REMOTE_MODE !== 'undefined' && REMOTE_MODE) && { t: `When It Starts and Ends…${(m.starts || []).length + (m.ends || []).length ? ` (${(m.starts || []).length + (m.ends || []).length})` : ''}`, f: () => mediaActsSheet(id) },
  state.src.type === 'pl' && { t: `Add to Playlist “${playlist().name}”`, app: 'change', f: (into => () => addItem({ kind: 'media', media: id }, into))(playlist().id) },
  d && { t: `Add to “${d.song.title}” as a Slide`, f: () => mutate(() => { d.song.slides.push(slide('', '', '', { media: id, label: m.name, objects: [] })); }) },
  { t: 'Media Playlists', sub: DOC.mediaPlaylists.map(p => ({ t: p.name, on: p.items.includes(id), f: () => mutate(() => { p.items.includes(id) ? p.items.splice(p.items.indexOf(id), 1) : p.items.push(id); }) })) },
  // by keyboard or menu, the same move as a drag: one place at a time, greyed at either end
  ...(L => { const i = L.indexOf(id); return [{ sep: true }, { t: mediaRowsOn() ? 'Move Earlier' : 'Move Left', dim: i <= 0, f: () => mutate(() => mediaMove(id, L[i - 1], false)) }, { t: mediaRowsOn() ? 'Move Later' : 'Move Right', dim: i < 0 || i >= L.length - 1, f: () => mutate(() => mediaMove(id, L[i + 1], true)) }]; })(mediaShown()),
  { sep: true }, state.mediaView ? (() => { const mp = byId(DOC.mediaPlaylists, state.mediaView), all = state.mediaPick.includes(id) ? state.mediaPick : [id]; return mp.follow ? { t: `Remove from “${mp.name}”`, dim: true, f: () => refuse('It follows a folder: what is in the folder is in it, by name') } : { t: all.length > 1 ? `Remove ${all.length} Items from “${mp.name}”` : `Remove from “${mp.name}”`, f: () => mutate(() => { mp.items = mp.items.filter(x => !all.includes(x)); state.mediaPick = []; }) }; })() : { t: 'Delete…', app: 'box', f: () => onApp() ? remoteDeleteMedia(m) : confirmDo(`Delete “${m.name}” from the media bin?`, 'The file stays where it is on the computer. This can’t be undone.', 'Delete', () => mutate(() => { DOC.media.splice(DOC.media.indexOf(m), 1); DOC.mediaPlaylists.forEach(p => { p.items = p.items.filter(x => x !== id); }); if (state.mediaOn === id) state.mediaOn = null; })) }]; };
// When it starts / When it ends (automation slice 1, 26 November): a picture's or video's own lists of steps, run wherever it
// plays (Media or Announcements layer) as the operator puts it live; "ends" is any way it leaves the screen. One sheet, opened
// from the tile's ⋯ menu, two lists in the macro editor's rows, each with Add an Action (the same grouped menu).
function mediaActsSheet(id) { const m = mediaById(id); m.starts = m.starts || []; m.ends = m.ends || [];
  const list = (k, cap, line) => html`<div class="sh-acts"><div class="sh-actsh"><b>${cap}</b><span class="sub">${line}</span></div>
    ${m[k].length ? m[k].map((st, n) => html`<div class="lv-step"><span class="mono sub">${n + 1}</span>${st.do === 'unknown' ? html`<span class="t lv-stept gone lv-stepnew"><span class="lv-steptx"><span>${stepText(st)}</span><span class="lv-stepwhy">${stepWhy(st)}</span></span></span>`
      : html`<button class="t lv-stept ${stepGone(st) ? 'gone' : ''}" data-a="menu:mediaActPick,${id},${k},${n}"><span class="lv-steptx"><span>${stepText(st)}</span>${stepWhy(st) ? html`<span class="lv-stepwhy">${stepWhy(st)}</span>` : ''}</span>${I.chev}</button>`}<button class="iconbtn" data-a="mediaActDel:${id},${k},${n}" aria-label="Remove this step" title="Remove">${I.x}</button></div>`)
      : html`<p class="ui-p sub">Nothing yet.</p>`}
    <button class="btn sm lv-stepadd" data-a="menu:mediaActAdd,${id},${k}">${I.plus} Add an Action</button></div>`;
  openSheet({ title: `“${mediaLabel(m)}”`, wide: true, cls: 'sh-actsheet', body: html`${list('starts', 'When it starts', 'As it goes on screen, on the Media or Announcements layer')}${list('ends', 'When it ends', 'As it leaves the screen: played to its end, cleared, or replaced')}`,
    note: 'A preview or a thumbnail never sets these off', buttons: [{ t: 'Done' }] }); }
M.mediaActAdd = ([id, k]) => [{ head: 'Add an action' }, ...stepMenu(c => { const m = mediaById(id); m[k].push(clone(c)); mutate(() => {}); mediaActsSheet(id); })];
M.mediaActPick = ([id, k, n]) => { const m = mediaById(id); return [{ head: 'Change this step to' }, ...stepMenu(c => { m[k][+n] = clone(c); mutate(() => {}); mediaActsSheet(id); }, m[k][+n])]; };
A.mediaActDel = ([id, k, n]) => { const m = mediaById(id); m[k].splice(+n, 1); mutate(() => {}); mediaActsSheet(id); };
M.mediaSrc = () => { const mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView); return [
  { t: 'All Media', on: !mv, app: 'show', f: () => { state.mediaView = null; render(); } }, ...DOC.mediaPlaylists.map(p => ({ t: p.name, on: mv === p, app: 'show', f: () => { state.mediaView = p.id; render(); } })), { sep: true },
  { t: 'New Media Playlist…', f: () => { const p = { id: newId('mp'), name: 'New Media Playlist', items: [], follow: null }; mutate(() => { DOC.mediaPlaylists.push(p); state.mediaView = p.id; }); renameAt('[data-a="menu:mediaSrc"] span', p.name, v => mutate(() => { p.name = v; }), 'Name the media playlist'); } },
  samplesMissing().length && { t: 'Add the Sample Backgrounds', f: () => A.sampleBackgrounds() },
  mv && { t: 'Play This Playlist', app: 'show', f: () => playMediaPlaylist(mv.id) },
  mv && (mv.follow ? { t: 'Stop Following the Folder', f: () => mutate(() => { mv.follow = null; }) } : { t: 'Follow a Folder…', f: () => ask('Follow a folder', 'Folder', 'Announcements export', v => mutate(() => { mv.follow = v; }), { note: 'Pictures and videos put in it join the playlist as they appear' }) }),
  mv && { t: 'Rename…', f: () => ask('Rename', 'Name', mv.name, v => mutate(() => { mv.name = v; })) },
  mv && { t: 'Delete', f: () => mutate(() => { DOC.mediaPlaylists.splice(DOC.mediaPlaylists.indexOf(mv), 1); state.mediaView = null; }) }]; };
/* In the proposal the chooser only chooses (and makes a new one), and a tile's menu is sorted under three headings: putting it
   on screen, using it somewhere, and its own settings; a video's Loop becomes At the End, the same four choices as under the preview. */
{ const src = M.mediaSrc, tile = M.media;
  M.mediaSrc = () => { const all = src().filter(Boolean); if (!state.mediaLook || mediaMngAsk) return all; const cut = all.findIndex(x => x.sep), choose = [...all.slice(0, cut + 1), all.find(x => x.t && x.t.startsWith('New Media Playlist'))]; if (state.mediaLook !== 3) return choose; const mng = M.mediaMng().slice(1), play = all.find(x => x.t && x.t.startsWith('Play This Playlist')); return [...choose, ...(state.mediaView && byId(DOC.mediaPlaylists, state.mediaView) ? [mng[0], play, ...mng.slice(1)] : mng.filter(x => x && x.t && x.t.startsWith('Add the Sample')).flatMap(x => [{ sep: true }, x]))]; };
  M.mediaMng = (f => () => { mediaMngAsk = true; try { return f(); } finally { mediaMngAsk = false; } })(M.mediaMng);
  M.media = a => { const all = tile(a).filter(Boolean); if (!state.mediaLook) return all; const m = mediaById(a[0]), pick = p => all.find(x => x.t && x.t.startsWith(p)), last = all.map(x => !!x.sep).lastIndexOf(true);
    return [{ head: 'Put it on screen' }, pick('Show'), pick('Play on Announcements'), { head: 'Use it in' }, pick('Add to Playlist'), pick('Add to “'), pick('Media Playlists'),
      { head: m.video ? 'This video' : m.input ? 'This video input' : 'This picture' }, pick('Change Input'), pick('Sound'), pick('Rename'), pick('Scaling'), pick('Use as Backdrop') || pick('Stop Using as Backdrop'),
      m.video && { t: 'At the End', sub: VID_ENDS.map(([e, name, why]) => ({ t: `${name}: ${why.toLowerCase()}`, on: (m.end || (m.loop ? 'loop' : 'stop')) === e, f: () => mutate(() => { m.end = e; m.loop = e === 'loop'; if (state.mediaOn === m.id) state.video.loop = m.loop; }) })) },
      pick('When It Starts'), { sep: true }, pick('Move Earlier') || pick('Move Left'), pick('Move Later') || pick('Move Right'), ...all.slice(last)]; }; }
let mediaMngAsk = false;
M.mediaTr = () => [['Cut', 0], ['Dissolve', .4], ['Dissolve', 1], ['Fade', 1]].map(([kind, time]) => ({ t: kind === 'Cut' ? 'Cut' : `${kind} ${time}s`, on: DOC.mediaTransition.kind === kind && DOC.mediaTransition.time === time, f: () => mutate(() => { DOC.mediaTransition = { kind, time }; }) }));

/* ───────── bringing songs in and sending them out (the file part is the app's; this shows what happens) ───────── */
M.importMenu = () => [{ head: 'Import Songs' }, (APPLE ? { t: 'A Library Folder…', f: () => A.importDo(['folder']) } : { t: 'A Library Folder…', sub: [{ t: 'A Folder…', f: () => A.importDo(['folder']) }, { t: 'Files…', f: () => A.importDo(['folder']) }] })      /* Windows' and Linux's pickers choose a folder or files, not both */, { t: 'A Song Bundle…', f: () => A.importDo(['pack']) }, { t: 'Song Files…', f: () => A.importDo(['songs']) }, { t: 'Words from Text…', app: 'change', f: () => A.newSong() },
  { sep: true }, { t: 'Slides…', f: () => A.importSheet() }];
A.importSheet = () => openSheet({ title: 'Import Slides', wide: true,
  body: html`<div class="ui-cards">
    <button class="ui-card" data-a="importDo:pictures"><b>Pictures as slides</b><span>Pictures chosen together become one presentation, a slide each, in the order their names number them</span></button>
    <button class="ui-card" data-a="importPres"><b>A presentation</b><span>A .pptx, .ppsx, .key, .odp, .ppt or .pps file, or a PDF. You choose how it comes in</span></button></div>`,
  note: 'In the app you can also drop files on the window', buttons: [{ t: 'Close' }] });
// A presentation (as the app has it, c46ddff): As Slides (editable, read straight from a .pptx or one like it) or As Pictures (the exact
// look, drawn unseen by an app on this computer that can open the file). The last choice for each kind of file is ready on Enter.
const PRES_FILES = '.pptx,.ppsx,.pptm,.ppsm,.potx,.key,.odp,.ppt,.pps,.pdf';
A.importPres = () => pickFiles(PRES_FILES, files => files[0] && presChoice(files[0].name));
function presChoice(name) {
  closeSheet();
  const ext = (name.split('.').pop() || '').toLowerCase();
  if (ext === 'pdf') return presImport(name, 'pictures');      // a PDF is pictures already: no question
  const slides = ['pptx', 'ppsx', 'pptm', 'ppsm', 'potx'].includes(ext), pictures = !state.noDrawApp, kept = (DOC.settings.importAs || {})[ext], last = kept || (slides ? 'slides' : 'pictures');
  if (!slides && !pictures) return openSheet({ title: `Import “${name}”`, body: html`<p class="ui-p">No app on this computer can open .${ext} files to draw them, so “${name}” can’t come in. Saved as .pptx, it could come in as slides.</p>`, buttons: [{ t: 'OK', primary: true }] });
  const pick = slides && pictures ? last : slides ? 'slides' : 'pictures';
  const card = (how, title, line, can, why) => html`<button class="ui-card ui-choice ${pick === how ? 'on' : ''}" data-a="presAs:${how}" ${can ? null : { disabled: true, title: why }}>
    <b>${title}${pick === how && kept === how && slides && pictures ? html`<i class="ui-last cap">Last time</i>` : ''}</b><span>${can ? line : why}</span></button>`;
  state.presFile = { name, ext, pick };
  openSheet({ title: `Import “${name}”`, wide: true, body: html`<div class="ui-cards">
    ${card('slides', 'As Slides', 'Words stay words, ready to edit. Read straight from the file in a moment. Charts and tables come in as pictures', slides, `Only .pptx and .ppsx files can come in as slides`)}
    ${card('pictures', 'As Pictures', 'The exact look, each slide a picture. An app on this computer that can open the file draws it unseen, and is closed again', pictures, `No app on this computer can open .${ext} files to draw them`)}</div>`,
    note: `Enter takes the one ringed. The choice is kept for .${ext} files`, buttons: [{ t: 'Cancel' }] });
}
A.presAs = ([how]) => { const f = state.presFile; if (!f) return; DOC.settings.importAs = { ...(DOC.settings.importAs || {}), [f.ext]: how }; closeSheet(); presImport(f.name, how); };
// The sample: five slides. As Slides, two are named to check (a chart and a table that came in as pictures), one keeps its notes, one
// keeps its words' own sizes and colours (a .pptx's runs become styled words), and one hidden in the file comes in switched off.
// A PDF's deck shows at once and its pages fill in.
function presSlide(p, n) {
  const sl = slide('', `${p}\n${n === 1 ? '• Youth evening, Friday\n• Lunch after the service' : ''}`.trim(), '', { label: '', notes: n === 0 ? 'Welcome everyone; mention the visitors’ card' : '', enabled: n !== 3, check: n === 2 ? 'A chart came in as its picture' : n === 4 ? 'A table came in as its picture' : '' });
  if (n === 1) { const m = sl.objects.find(o => o.role === 'main'); m.spans = [{ from: 0, to: p.length, size: 120, color: '#8fc8ff' }, { from: m.text.indexOf('Friday'), to: m.text.indexOf('Friday') + 6, italic: true, bold: false }]; }      // a heading bigger and coloured, a day in italics
  return sl;
}
function presImport(name, how) {
  const title = name.replace(/\.[^.]+$/, ''), pages = ['Welcome', 'This week', 'Giving', 'Small groups', 'Thank you'];
  let s;
  mutate(() => {
    s = song(title, []);
    s.slides = pages.map((p, n) => how === 'slides'
      ? presSlide(p, n)
      : slide('', '', '', { label: `Page ${n + 1}`, pending: name.toLowerCase().endsWith('.pdf'), objects: [obj('image', `Page ${n + 1}`, { media: DOC.media[n % 3].id, frame: { x: 0, y: 0, w: 1920, h: 1080 } })] }));
    DOC.songs.push(s); state.src = { type: 'lib', id: 'all' }; state.openSong = s.id;
  });
  const checks = s.slides.map((x, n) => x.check ? n + 1 : 0).filter(Boolean);
  const named = checks.length > 8 ? `${checks.slice(0, 8).join(', ')} and ${checks.length - 8} more` : checks.length > 1 ? `${checks.slice(0, -1).join(', ')} and ${checks[checks.length - 1]}` : String(checks[0]);
  const reasons = [...new Set(s.slides.filter(x => x.check).map(x => x.check.toLowerCase()))].join('; ');      // each reason once
  toast(how === 'slides' ? `“${title}” came in as ${s.slides.length} slides.${checks.length ? ` Check slide${checks.length > 1 ? 's' : ''} ${named}: ${reasons}.` : ''}` : `“${title}” came in as ${s.slides.length} picture slides.`);
  if (s.slides.some(x => x.pending)) { let n = 0; const fill = () => { const sl = s.slides[n++]; if (!sl) return; delete sl.pending; render(); setTimeout(fill, 150); }; setTimeout(fill, 150); }
}
A.importDo = ([what]) => {
  closeSheet();
  if (what === 'songs') return pickFiles('.txt,.text,.cho,.chopro,.crd,.pro,text/plain', files => Promise.all(files.map(f => f.text().then(t => importSongText(f.name, t)))).then(addImportedSongs));
  if (what === 'pictures') return pickFiles('image/*', addPictureSlides);
  if (what.startsWith('sample-')) what = what.slice(7);
  mutate(() => {
    if (what === 'slides') {      // the old sample, kept for the checks: a PDF's three pages
      const s = song('Sermon slides.pdf', []); s.slides = [1, 2, 3].map(n => slide('', '', '', { label: `Page ${n}`, objects: [obj('image', `Page ${n}`, { media: DOC.media[(n - 1) % 3].id, frame: { x: 0, y: 0, w: 1920, h: 1080 } })] }));
      DOC.songs.push(s); state.src = { type: 'lib', id: 'all' }; state.openSong = s.id; return toast('3 pages came in as picture slides');
    }
    const made = song(what === 'pack' ? 'Lantern Song' : 'River Song', [['Verse 1', ['Down by the river\nWe sing', '']], ['Chorus', ['Flow on, flow on', '']], ['Verse 2', ['Up on the hill', '']]]);
    made.info.author = 'Anna Writer'; DOC.songs.push(made);
    if (what === 'folder') { DOC.libraries.push({ id: newId('lib'), name: 'Imported library', songs: [made.id] }); state.src = { type: 'lib', id: DOC.libraries[DOC.libraries.length - 1].id }; }
    else state.src = { type: 'lib', id: 'all' };
    state.openSong = made.id;
    toast(what === 'pack' ? '1 song, 1 theme and 2 pictures came in from the pack' : `1 song came in${what === 'songs' ? '' : ', in a library of its own'}`);
  });
};
function exportSheet(name, songIds) {
  openSheet({ title: `Export “${name}”`, body: html`<p class="ui-p">A song pack with ${songIds.length} song${songIds.length === 1 ? '' : 's'}, the themes they set for themselves, and their pictures and videos. Nothing from this computer's paths or user name goes in.</p>
    <label class="ui-check"><input type="checkbox" id="exVideos" checked> Include videos (about 48 MB)</label>`,
    buttons: [{ t: 'Cancel' }, { t: 'Export', primary: true, f: () => toast(`${name}.sppack was made${$('exVideos').checked ? '' : ' without its videos'}`) }] });
}

/* ───────── the backdrop (approved 13 December): set from a picture's menu, or in Settings › Screens ───────── */
const bdPictures = () => DOC.media.filter(m => !m.video && !m.input && !m.deck);
A.bdSet = ([id]) => { const m = mediaById(id), was = DOC.backdrop || {}; if (!m) return; closeSheet();
  mutate(() => { DOC.backdrop = { id: m.id, name: m.name, bg: m.bg, poster: m.poster || '', fit: was.fit || 'fill', keep: was.keep ?? true }; }); toast(`${bareName(m.name)} is the backdrop: the screens show it where they were black`); };
A.bdClear = () => { if (!DOC.backdrop) return; mutate(() => { DOC.backdrop = null; }); toast('No backdrop: the screens are black when nothing is showing'); };
A.bdFit = ([v]) => mutate(() => { DOC.backdrop.fit = v; });
A.bdKeep = () => mutate(() => { DOC.backdrop.keep = !DOC.backdrop.keep; });
A.bdFile = () => pickFiles('image/*', files => { const f = files[0], was = DOC.backdrop || {}; if (!f) return; closeSheet();
  mutate(() => { DOC.backdrop = { id: '', name: f.name, bg: '#000', poster: URL.createObjectURL(f), fit: was.fit || 'fill', keep: was.keep ?? true }; }); });
/* The window lists every picture in SoftPresenter's media (never videos or inputs), all of them to begin with. With many, two
   ways to get to one (the owner, 13 December: "dose it display all iamges in sp or bansed on playlists? and what happens hwen
   theres a lot of media?"): the media playlists as a strip over the tiles, and a box to type part of a name. The tiles
   scroll inside the window, which keeps its size. */
const bdShown = () => { const pl = state.bdPl && byId(DOC.mediaPlaylists, state.bdPl); return bdPictures().filter(m => !pl || pl.items.includes(m.id)); };
const bdTiles = () => { const list = bdShown(); return list.length ? list.map(m => html`<button class="bd-tile ${bdIs(m) ? 'on' : ''}" data-a="bdSet:${m.id}" data-n="${bareName(m.name).toLowerCase()}"><span class="pic" style="${bdStyle(m)}"></span><span class="nm">${bareName(m.name)}</span></button>`) : html`<p class="st-inote">${state.bdPl ? 'No pictures in this media playlist.' : 'No pictures in the media bin yet.'}</p>`; };
A.bdPl = ([id]) => { state.bdPl = id || ''; put('bdTiles', bdTiles()); document.querySelectorAll('.bd-pls button').forEach(x => { const on = (x.dataset.a.split(':')[1] || '') === state.bdPl; x.classList.toggle('on', on); x.setAttribute('aria-checked', on); }); bdFind(($('bdFind') || {}).value || ''); };
function bdFind(v) { const f = v.trim().toLowerCase(); let n = 0; document.querySelectorAll('#bdTiles .bd-tile').forEach(t => { const hit = !f || t.dataset.n.includes(f); t.hidden = !hit; if (hit) n++; }); const none = $('bdNone'); if (none) none.hidden = n > 0 || !document.querySelector('#bdTiles .bd-tile'); }
A.bdChoose = () => { state.bdPl = ''; const pls = DOC.mediaPlaylists.filter(p => p.items.some(id => bdPictures().some(m => m.id === id)));
  openSheet({ key: 'bd', title: 'Choose a Backdrop', wide: true, cls: 'dk-sheet bd-sheet',
  body: html`<p class="bd-lead">One picture that stays up where the screens would be black. Slides, media and props go over it; Clear All comes back to it.</p>
    <div class="bd-bar">${pls.length ? html`<div class="seg np-seg bo-seg bd-pls" role="radiogroup" aria-label="Which media">${[['', 'All Media'], ...pls.map(p => [p.id, p.name])].map(([v, t]) => html`<button class="${v === '' ? 'on' : ''}" role="radio" aria-checked="${v === ''}" data-a="bdPl:${v}">${t}</button>`)}</div>` : ''}<span class="sp"></span><input class="field bd-find" id="bdFind" data-i="bdFind" placeholder="Find a picture" aria-label="Find a picture by name"></div>
    <div class="bd-tiles" id="bdTiles">${bdTiles()}</div><p class="st-inote" id="bdNone" hidden>No picture has that in its name.</p>`,
  note: 'Pictures only', buttons: [{ t: 'From This Computer…', f: () => { A.bdFile(); return false; } }, { t: 'Cancel' }] }); };
function backdropCard() { const b = backdrop(), aud = DOC.screens.filter(s => s.kind === 'Audience' && !s.keyOf), yes = aud.filter(bdShows), no = aud.filter(s => !bdShows(s));
  const where = html`${yes.length ? `Shows on ${yes.map(s => s.name).join(', ')}.` : 'No audience screen shows it.'}${no.length ? ` Not on ${no.map(s => `${s.name} (${s.bgMode === 'clear' ? 'see-through' : 'no media layer'})`).join(', ')}.` : ''} Never on a stage screen.`;
  /* In the dashboard's own parts (the owner, 13 December: "can we make those parts like the new ui? that way were making that
     transition to new ui buttons and desing slowly"): raised keys with small capitals, a joined strip for the choice of one,
     a lamp key for the on/off, small capital captions; no On/Off word key and no flat buttons. */
  const strip = html`<div class="seg np-seg bo-seg" role="radiogroup" aria-label="Size">${[['fill', 'Fill the screen'], ['fit', 'Fit inside it']].map(([v, t]) => html`<button class="${b && b.fit === v ? 'on' : ''}" role="radio" aria-checked="${!!b && b.fit === v}" data-a="bdFit:${v}">${t}</button>`)}</div>`;
  return html`<section class="bd-card bd2"><div class="bd-h"><span class="cap">Backdrop</span><span class="bd-sub">What the audience screens show when nothing is showing</span></div>
    <div class="bd-row"><div class="bd-thumb ${b ? '' : 'none'}" style="${b ? bdStyle(b) : ''}">${b ? '' : html`<span>Black</span>`}</div>
      <div class="bd-info">${b ? html`<b class="bd-name">${bareName(b.name)}</b><span class="bd-where">${where}</span>
          <span class="bd-keys"><button class="bo-key plain" data-a="bdChoose"><b>Change…</b></button><button class="bo-key plain" data-a="bdClear"><b>Remove</b></button></span>`
        : html`<b class="bd-name">No backdrop</b><span class="bd-where">The screens are black when nothing is showing. A backdrop is one picture that stands there instead.</span>
          <span class="bd-keys"><button class="bo-key plain" data-a="bdChoose"><b>Choose a Picture…</b></button></span>`}</div></div>
    ${b ? html`<div class="bd-opts"><span class="cap">Size</span>${strip}<span class="bd-note">${b.fit === 'fit' ? 'All of it, with black at the sides.' : 'No black; the edges may be cut.'}</span>
      <span class="cap">After quitting</span><button class="bo-key ${b.keep ? 'on' : ''}" data-a="bdKeep" aria-pressed="${!!b.keep}"><i class="lamp"></i><b>Always stays up</b></button><span class="bd-note">${b.keep ? 'Still here the next time you open.' : 'Gone the next time you open.'}</span></div>` : ''}</section>`; }
