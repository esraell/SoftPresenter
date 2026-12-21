// Dragging: slides and playlist items into a new order, songs onto a playlist or library, pictures and videos onto slides, items and placeholders.
'use strict';

let dragging = null;
const dragOf = el => { const d = el && el.closest && el.closest('[data-drag]'); if (!d) return null; const n = d.dataset.drag.indexOf(':'); return { kind: d.dataset.drag.slice(0, n), args: d.dataset.drag.slice(n + 1).split(','), el: d }; };
// Which half of the thing the pointer is over: dropping lands after it in the far half, before it in the near half.
const farHalf = (el, e, across) => { const r = el.getBoundingClientRect(); return across ? e.clientX > r.left + r.width / 2 : e.clientY > r.top + r.height / 2; };
function dropFor(el, e = {}) {      // what dropping here would do, or null
  if (!dragging || !el.closest) return null;
  const k = dragging.kind, over = dragOf(el), src = el.closest('[data-a^="src:"]'), slot = el.closest('[data-a^="fillSlot:"]'), bar = el.closest('.grp-h[id^="deck-"]');
  if (k === 'slide' && over && over.kind === 'slide' && over.args[0] === dragging.args[0] && over.el !== dragging.el) { const sg = deckByKey(over.args[0]).song;
    if (sg && arrOf(sg) && sg.slides[+over.args[1]].group !== sg.slides[+dragging.args[1]].group) return null; }      // under an arrangement the groups stand where the arrangement puts them: a slide moves only among its own group
  if (k === 'slide' && over && over.kind === 'slide' && over.args[0] === dragging.args[0] && over.el !== dragging.el) return { el: over.el, what: 'moveSlide', to: +over.args[1], after: farHalf(over.el, e, true), across: true };
  if (k === 'item' && over && over.kind === 'item' && over.el !== dragging.el) return { el: over.el, what: 'moveItem', to: over.args[0], after: farHalf(over.el, e) };
  if (k === 'find') {      // from the find list: only into the list shown (the owner, 23 November: to put it elsewhere, open that first). Into the open
    // playlist at the line or onto a placeholder; into the library listed, songs only. The chooser doesn't come up.
    const song = dragging.args[0] !== 'passage', slotRow = over && over.kind === 'item' && (byId(playlist().items, over.args[0]) || {}).kind === 'placeholder';
    if (over && over.kind === 'item' && state.src.type === 'pl') return slotRow && song ? { el: over.el, what: 'findInSlot', to: over.args[0], into: true } : { el: over.el, what: 'findToItem', to: over.args[0], after: farHalf(over.el, e) };
    if (song && state.src.type === 'lib' && state.src.id !== 'all' && el.closest('#left .items')) return { el: el.closest('#left .items'), what: 'findTo', type: 'lib', id: state.src.id, into: true };
    return null;
  }
  if (k === 'edtile' && over && over.kind === 'edtile' && over.args[0] === dragging.args[0] && over.el !== dragging.el) return { el: over.el, what: 'moveEdTile', to: over.args[1], after: farHalf(over.el, e, false) };
  // In the media strip a tile drags to a new place, in All Media as in a media playlist (the owner, 28 November: "this is big
  // and we should add ability to reorder"). An ink line shows where it lands; the other tiles stay still until the drop.
  if (k === 'media' && over && over.kind === 'media' && over.el !== dragging.el && over.el.closest('.bin')) return { el: over.el, what: 'moveMedia', to: over.args[0], after: farHalf(over.el, e, true), across: true };
  if (k === 'edslide' && over && over.kind === 'edslide' && over.el !== dragging.el) return { el: over.el, what: 'moveEdSlide', to: +over.args[0], after: farHalf(over.el, e) };
  if (k === 'arr') {       // anywhere along the arrangement is a place to drop: the nearest piece decides, and the side of it the pointer is on
    const row = el.closest('.sh-arr'); if (!row || row.dataset.arr !== dragging.args[0]) return null;
    const x = e.clientX || 0, y = e.clientY || 0, chips = [...row.querySelectorAll('[data-drag^="arr:"]')]; let best = null, bd = Infinity;
    for (const c of chips) { const r = c.getBoundingClientRect(), dist = Math.abs(y - (r.top + r.height / 2)) * 4 + Math.abs(x - (r.left + r.width / 2)); if (dist < bd) { bd = dist; best = c; } }
    if (!best) return null;
    const r = best.getBoundingClientRect(), after = x > r.left + r.width / 2, i = chips.indexOf(best), me = chips.indexOf(dragging.el);
    if (best === dragging.el || (after && i + 1 === me) || (!after && i - 1 === me)) return { el: dragging.el, what: 'stay' };      // it would land where it already is
    return { el: best, what: 'moveArr', to: +best.dataset.drag.split(',')[1], after, across: true };
  }
  if (k === 'step' && over && over.kind === 'step' && over.args[0] === dragging.args[0] && over.el !== dragging.el) return { el: over.el, what: 'moveStep', to: +over.args[1], after: farHalf(over.el, e) };
  if (k === 'track' && over && over.kind === 'track' && over.args[0] === dragging.args[0] && over.el !== dragging.el) return { el: over.el, what: 'moveTrack', to: +over.args[1], after: farHalf(over.el, e) };
  if (k === 'song' && src) { const [type, id] = src.dataset.a.slice(4).split(','); if (type === 'pl' || (type === 'lib' && id !== 'all')) return { el: src, what: 'songTo', type, id }; }
  if (k === 'media') {
    // Onto a song (the owner, 11 December: "i should be able to drag any media in media bin into a slide/song and it should add it as
    // a slide or should be able to place it anywyere in the song"). Near a slide's edge it goes in as a slide of its own, there: a
    // line shows the place, as when a slide is moved. On a slide's middle it goes behind that slide's words, as before. In the
    // room after the last slide it becomes the last slide.
    if (over && over.kind === 'slide' && deckByKey(over.args[0]).song) { const r = over.el.getBoundingClientRect(), across = over.el.classList.contains('slide'), f = across ? (e.clientX - r.left) / r.width : (e.clientY - r.top) / r.height;
      return f < .3 || f > .7 ? { el: over.el, what: 'mediaSlideAt', key: over.args[0], s: +over.args[1], after: f > .5, across } : { el: over.el, what: 'mediaOnSlide', key: over.args[0], s: +over.args[1] }; }
    { const room = !over && el.closest('#slides .grid, #slides .sh-list, #slides .sh-tbl'), tiles = room ? [...room.querySelectorAll('[data-drag^="slide:"]')] : []; let best = null, bd = Infinity;      // between two slides, or past the last: the nearest slide and the side of it the pointer is on decide
      for (const c of tiles) { const r = c.getBoundingClientRect(), dist = Math.hypot((e.clientX || 0) - (r.left + r.width / 2), ((e.clientY || 0) - (r.top + r.height / 2)) * (c.classList.contains('slide') ? 3 : 1)); if (dist < bd) { bd = dist; best = c; } }
      const bo = best && dragOf(best);
      if (bo && deckByKey(bo.args[0]).song) { const across = best.classList.contains('slide'); return { el: best, what: 'mediaSlideAt', key: bo.args[0], s: +bo.args[1], after: farHalf(best, e, across), across }; } }
    if (over && over.kind === 'item') return { el: over.el, what: 'mediaAfterItem', to: over.args[0] };
    if (slot) return { el: slot, what: 'mediaInSlot', id: slot.dataset.a.split(':')[1] };
    if (bar) { const d = deckByKey(bar.id.slice(5)); if (d && d.song) return { el: bar, what: 'mediaAsSlide', key: d.key }; }
  }
  return null;
}
const clearDropMarks = () => document.querySelectorAll('.dropping').forEach(x => x.classList.remove('dropping', 'drop-after', 'drop-across', 'drop-into'));
document.addEventListener('dragstart', e => {
  const d = dragOf(e.target); if (!d) return;
  d.x = e.clientX; d.y = e.clientY;
  dragging = d; d.el.classList.add('drag-src'); document.body.classList.add('is-dragging'); if (d.kind === 'song') document.body.classList.add('is-dragging-song'); if (d.kind === 'find') document.body.classList.add('is-dragging-find');      // the find list stays open; the chooser shows for songs from the song list only
  try { e.dataTransfer.setData('text/plain', d.el.dataset.drag); e.dataTransfer.effectAllowed = 'copyMove'; } catch (_) { /* a scripted drag has no data transfer */ }
});
document.addEventListener('dragover', e => { if (dragging) { const o = dragOf(e.target); dragging.home = !!o && o.el === dragging.el; } const t = dropFor(e.target, e); clearDropMarks(); if (!t) return; e.preventDefault(); if (t.what === 'stay') return; t.el.classList.add('dropping'); if ('after' in t) { t.el.classList.toggle('drop-after', t.after); t.el.classList.toggle('drop-across', !!t.across); } else t.el.classList.add('drop-into'); });
document.addEventListener('dragend', e => {
  const d = dragging; dragging = null; clearDropMarks(); if (d) d.el.classList.remove('drag-src'); document.body.classList.remove('is-dragging', 'is-dragging-song', 'is-dragging-find'); pointerHeld = false; flushRender();
  if (d && Math.hypot(e.clientX - d.x, e.clientY - d.y) > 10) return;      // it really was dragged, then brought back: that is a change of mind, not a click
  if (d && d.home && d.el.isConnected && d.el.dataset.a) act(d.el.dataset.a, d.el, e);      // a sloppy click: it ended on the thing it started on
});
document.addEventListener('drop', e => {
  const t = dropFor(e.target, e), d = dragging; if (!t) return; if (t.what === 'stay') return e.preventDefault();      // not a place to drop: the drag's end decides what happens
  dragging = null; clearDropMarks(); if (d) d.el.classList.remove('drag-src'); document.body.classList.remove('is-dragging', 'is-dragging-song', 'is-dragging-find'); pointerHeld = false; e.preventDefault();
  mutate(() => {
    if (t.what === 'moveSlide') {       // the picked slides move together, in their order; the slide on screen stays on screen
      const key = d.args[0], from = +d.args[1], sl = deckByKey(key).song.slides, idx = targets(key, from), moving = idx.map(i => sl[i]), before = sl[t.to];
      if (moving.includes(before)) return;
      [...idx].reverse().forEach(i => sl.splice(i, 1)); sl.splice(sl.indexOf(before) + (t.after ? 1 : 0), 0, ...moving); state.picked = { deck: null, set: [] };
    }
    if (t.what === 'moveItem') {      // the picked items move together, in their order, to the one line
      const items = playlist().items, ids = itemSel().includes(d.args[0]) ? itemSel() : [d.args[0]], moving = items.filter(i => ids.includes(i.id)), before = byId(items, t.to);
      if (moving.includes(before)) return; moving.forEach(it => items.splice(items.indexOf(it), 1)); items.splice(items.indexOf(before) + (t.after ? 1 : 0), 0, ...moving); }
    if (t.what.startsWith('find')) {      // a slide found by its words brings its whole song. The search and its results stay, for the next one, and the
      // view stays on what is open: the new item flashes where it landed and opens when clicked (the owner, 26 November)
      let [kind, ...a] = d.args; if (kind === 'cat') { const j = catJoin(a[0]); kind = 'song'; a = [j.id]; if (j.from.with) toast(`“${j.title}” is in your library now, with its ${CATALOG.langs[j.from.with].en} version below`); }      // from the catalog: it joins the library as it goes in
      const item = () => kind === 'song' ? { id: newId('it'), kind: 'song', song: a[0] } : { id: newId('it'), kind: 'passage', passage: { book: a[0], chapter: +a[1], from: +a[2], to: +a[3] } };
      const name = kind === 'song' ? songById(a[0]).title : `${a[0]} ${a[1]}:${a[2]}${a[3] !== a[2] ? '-' + a[3] : ''}`;
      if (t.what === 'findToItem') { const items = playlist().items, it = item(); items.splice(items.indexOf(byId(items, t.to)) + (t.after ? 1 : 0), 0, it); dropFlash(it.id); }
      if (t.what === 'findInSlot') { const it = byId(playlist().items, t.to); it.song = a[0]; dropFlash(it.id); }
      if (t.what === 'findTo' && t.type === 'pl') { const p = byId(DOC.playlists, t.id); p.items.push(item()); toast(`Added ${name} to ${p.name}.`); }
      if (t.what === 'findTo' && t.type === 'lib') { const l = byId(DOC.libraries, t.id); if (!l.songs.includes(a[0])) l.songs.push(a[0]); toast(`Added ${name} to ${l.name}.`); }
      renderFind(); $('find').blur(); }      // the words and results stay, but the box gives up the keyboard: Space, the arrows and a clicker run the show at once (the app, 27 November)
    if (t.what === 'moveEdTile') {      // templates (within the set shown), props, stage layouts and themes, as slides are
      const [kind, id] = d.args, th = edTarget().theme, L = { tpl: th && th.templates, prop: DOC.props, layout: DOC.stageLayouts, theme: DOC.themes }[kind];
      if (L) { const it = byId(L, id), before = byId(L, t.to); if (kind === 'theme' && before && before.builtIn && !t.after) return; if (it && before && it !== before) { L.splice(L.indexOf(it), 1); L.splice(L.indexOf(before) + (t.after ? 1 : 0), 0, it); } } }
    if (t.what === 'moveMedia') mediaMove(d.args[0], t.to, t.after);      // the order shown is the order played; what is on screen stays on screen
    if (t.what === 'moveEdSlide') { const tt = edTarget(), sl = tt.song.slides, it = sl[+d.args[0]], before = sl[t.to]; sl.splice(sl.indexOf(it), 1); sl.splice(sl.indexOf(before) + (t.after ? 1 : 0), 0, it); it.group = before.group; state.edit.target.k = sl.indexOf(it); }      // it takes the group of the slide it lands beside
    if (t.what === 'moveArr') arrMove(arrOf(songById(d.args[0])).groups, +d.args[1], t.to, t.after);
    if (t.what === 'moveStep') { const st = byId(DOC.macros, d.args[0]).steps, from = +d.args[1]; let to = t.to + (t.after ? 1 : 0); if (from < to) to--; st.splice(to, 0, st.splice(from, 1)[0]); }
    if (t.what === 'moveTrack') { const pl = byId(DOC.audio, d.args[0]), from = +d.args[1]; let to = t.to + (t.after ? 1 : 0); if (from < to) to--; trackMove(pl, from, to); }
    if (t.what === 'songTo') { const ids = (state.songPick.includes(d.args[0]) ? state.songPick : [d.args[0]]).map(id => id.startsWith('wla-') ? catJoin(id.slice(4)).id : id);      // a catalog song joins the library as it goes
      if (t.type === 'pl') { const p = byId(DOC.playlists, t.id); ids.forEach(id => p.items.push({ id: newId('it'), kind: 'song', song: id })); toast(ids.length > 1 ? `Added ${ids.length} songs to ${p.name}.` : `Added ${songById(ids[0]).title} to ${p.name}.`); }
      else { const l = byId(DOC.libraries, t.id); ids.forEach(id => { if (!l.songs.includes(id)) l.songs.push(id); }); toast(ids.length > 1 ? `Added ${ids.length} songs to ${l.name}.` : `Added ${songById(ids[0]).title} to ${l.name}.`); }
      state.songPick = []; }
    if (t.what === 'mediaOnSlide') targets(t.key, t.s).forEach(i => { deckByKey(t.key).song.slides[i].media = d.args[0]; });
    if (t.what === 'mediaSlideAt') { const m = mediaById(d.args[0]), sl = deckByKey(t.key).song.slides, by = sl[t.s], ns = slide(by.group, '', '', { media: m.id, label: mediaLabel(m), objects: [] });      // it joins the group of the slide it lands beside, so an arrangement sings it there
      sl.splice(t.s + (t.after ? 1 : 0), 0, ns); state.picked = { deck: null, set: [] }; state.flash = ns.id; setTimeout(() => { if (state.flash === ns.id) { state.flash = null; render(); } }, 1400); }
    if (t.what === 'mediaAfterItem') { const items = playlist().items; items.splice(items.indexOf(byId(items, t.to)) + 1, 0, { id: newId('it'), kind: 'media', media: d.args[0] }); }
    if (t.what === 'mediaInSlot') { const it = byId(playlist().items, t.id); it.kind = 'media'; it.media = d.args[0]; delete it.song; }
    if (t.what === 'mediaAsSlide') { const m = mediaById(d.args[0]); deckByKey(t.key).song.slides.push(slide('', '', '', { media: m.id, label: m.name, objects: [] })); }
  });
});
