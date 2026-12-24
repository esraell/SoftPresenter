// The editor, the app's way: a slide is objects; pick one, then move, resize or restyle it.
// The same editor works on a song's slide, a theme's template, a prop and a stage layout.
'use strict';

VIEWS.edit = { left: renderEditLeft, centre: renderEditCentre };
VIEWS.themes = { left: renderThemesLeft, centre: renderEditCentre };

/* ───────── what is being edited ───────── */
function edTarget() {
  if (state.mode === 'themes') {
    const th = byId(DOC.themes, state.themeSel.theme) || DOC.themes[0], ver = state.themeSel.ver || null, tpl = byId(th.templates, state.themeSel.tpl) || th.templates.find(x => (x.version || null) === ver) || th.templates[0];
    return { type: 'template', theme: th, tpl, holder: tpl, ctx: { raw: true, bg: th.picture ? (mediaById(th.picture) || {}).bg || th.bg : th.bg }, title: `${th.name} · ${tpl.version ? versionName(tpl.version) + ' · ' : ''}${tpl.name}` };
  }
  const t = state.edit.target || {};
  if (t.type === 'prop') { const p = byId(DOC.props, t.id) || DOC.props[0]; if (!p) return { type: 'prop', prop: null, holder: { objects: [] }, ctx: { raw: true, bg: '#151515' }, title: 'Props' };      // none yet: the empty list, with its Add key
    return { type: 'prop', prop: p, holder: p, ctx: { raw: true, bg: '#151515' }, title: p.name }; }
  if (t.type === 'layout') { const l = byId(DOC.stageLayouts, t.id) || DOC.stageLayouts[0]; return { type: 'layout', layout: l, holder: l, ctx: stageCtx(), title: l.name }; }
  const sg = songById(t.songId) || DOC.songs[0], k = Math.max(0, Math.min(t.k || 0, sg.slides.length - 1));
  return { type: 'slide', song: sg, k, slide: sg.slides[k], holder: sg.slides[k], ctx: { song: sg, kind: 'songs' }, title: sg.title };
}
const edEff = t => resolved(t.holder, t.ctx).objects;
const edPicked = t => t.holder.objects.filter(o => state.sels.includes(o.id));
function edIsLive(t) { if (t.type !== 'slide' || !state.live || !state.on) return false; const d = deckByKey(state.live.deck); return !!d && !!d.song && d.song.id === t.song.id && liveSlideIndex() === t.k; }

function enterEdit(deckKey, s, songId) {
  let sg = songId && songById(songId), k = s || 0;
  if (!sg && deckKey) { const d = deckByKey(deckKey); if (d && d.song) sg = d.song; }
  if (!sg) { const d = decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem)); if (d && d.song) { sg = d.song; k = 0; } }
  if (!sg) { const d = state.live && deckByKey(state.live.deck); if (d && d.song) { sg = d.song; k = liveSlideIndex(); } }
  if (!sg) { const d = decks().find(x => x.song); sg = d ? d.song : DOC.songs[0]; k = 0; }
  if (!sg) return refuse('There is no song to edit yet. Make one with New song.');
  state.edit.target = { type: 'slide', songId: sg.id, k: Math.max(0, k) }; state.mode = 'edit'; state.sels = []; state.reflow = false; render();
}
function editOther(type, id) { state.edit.target = { type, id }; state.mode = 'edit'; state.sels = []; state.reflow = false; render(); }

// Setting something on an object. On a slide it becomes the object's own; the rest still comes from the theme.
function setProp(o, eff, path, v) {
  const [a, b] = path.split('.');
  if (a === 'frame') o.frame = { ...eff.frame, [b]: v };
  else if (a === 'style') o.style = { ...(o.style || {}), [b]: v };
  else if (a === 'gradient') { if (b === 'kind' && !v) delete o.gradient; else o.gradient = { kind: 'linear', to: '#000000', angle: 90, ...(o.gradient || {}), [b]: v }; }
  else if (a === 'stroke') o.stroke = { w: 0, color: '#ffffff', ...(o.stroke || {}), [b]: v };
  else if (a === 'build') o.build = { in: 'None', from: 'Left', when: 'With the slide', delay: 0, out: 'None', byPara: false, ...(o.build || {}), [b]: v };
  else o[a] = v;
}
const getProp = (e, path) => path.split('.').reduce((t, k) => t == null ? undefined : t[k], e);
// A word's look (font, size, bold, italic, underlined, struck, colour) is set on the words picked in a box when there are some, else on
// the whole box: then every word takes it (the spans give that look up). One change, one Undo step, typing not yet kept included.
// perRun: each piece from its own value (A− and A+ keep the differences between sizes).
function edApply(path, fn, perRun = false) {
  const t = edTarget(), list = edPicked(t); if (!list.length) return;
  const key = path.startsWith('style.') && WORD_LOOK.includes(path.slice(6)) ? path.slice(6) : null;
  const el = typingEl(), typed = el && list.some(o => o.id === el.dataset.tx) ? el : null, sel = typed ? typedSelection(typed) : null;
  const w = !key ? null : typed ? (sel && sel.to > sel.from ? { id: typed.dataset.tx, from: sel.from, to: sel.to } : null) : wordsPicked();
  if (typed) state.retype = { id: typed.dataset.tx, from: sel ? sel.from : null, to: sel ? sel.to : null };
  if (w) state.tsel = { id: w.id, from: w.from, to: w.to };
  mutate(() => {
    const tt = edTarget(), eff = edEff(tt);
    if (typed) foldTyped(typed, tt, eff);
    if (w) return styleWords(tt, eff, w, key, fn, perRun);
    edPicked(tt).forEach(o => { const e = eff.find(x => x.id === o.id);
      if (!key || o.kind !== 'text') return setProp(o, e, path, fn(getProp(e, path), e));
      if (perRun) { setProp(o, e, path, fn(e.style[key])); if (o.spans) o.spans = o.spans.map(sp => sp[key] !== undefined ? { ...sp, [key]: fn(sp[key]) } : sp); }
      else { setProp(o, e, path, fn(wordsSum(o.text || '', o.spans, e.style, 0, (o.text || '').length)[key], e)); if (o.spans) o.spans = o.spans.map(sp => { const c = { ...sp }; delete c[key]; return c; }); }
      if (o.spans) { o.spans = tidySpans(o.text || '', o.spans, { ...e.style, ...o.style }); if (!o.spans.length) delete o.spans; }
    });
  });
}
A.edSet = ([path, v]) => edApply(path, () => v === '' ? null : v);
A.edToggle = ([path]) => edApply(path, now => now !== true);      // some on and some off: all on
A.edBump = ([path, by]) => edApply(path, now => Math.max(8, (now || 0) + +by), true);
C.edIn = (v, [path], el) => edApply(path, () => el.type === 'number' || el.type === 'range' ? +v : v === '' ? null : v);

/* ───────── words picked inside a box ───────── */
const MIXED = Symbol('mixed');
// The look of some of a box's words, prop by prop: one value, or MIXED (and, under prop + 's', every value there).
function wordsSum(text, spans, box, from, to) {
  const runs = runsOf(text, spans, [from, to]).filter(r => r.from >= from && r.to <= to && r.to > r.from), sum = {};
  for (const p of WORD_LOOK) { const vals = new Set((runs.length ? runs : [{ look: {} }]).map(r => r.look[p] !== undefined ? r.look[p] : box[p])); sum[p] = vals.size > 1 ? MIXED : [...vals][0]; sum[p + 's'] = [...vals]; }
  return sum;
}
function styleWords(tt, eff, w, key, fn, perRun) {
  const o = byId(tt.holder.objects, w.id), e = eff.find(x => x.id === w.id); if (!o || !e) return;
  const text = o.text || '', from = Math.min(w.from, text.length), to = Math.min(w.to, text.length); if (to <= from) return;
  const runs = runsOf(text, o.spans, [from, to]), inside = r => r.from >= from && r.to <= to, now = wordsSum(text, o.spans, e.style, from, to)[key];
  o.spans = tidySpans(text, runs.map(r => { const look = { ...r.look };
    if (inside(r)) { const v = perRun ? fn(look[key] !== undefined ? look[key] : e.style[key]) : fn(now); if (v == null || (key === 'size' && !(v >= 1))) delete look[key]; else look[key] = v; }
    return { from: r.from, to: r.to, ...look }; }), e.style);
  if (!o.spans.length) delete o.spans;
}
// The words picked in the box being styled, kept while the inspector is used (a number typed, a font chosen), checked against now.
function wordsPicked() {
  const w = state.tsel; if (!w || (state.mode !== 'edit' && state.mode !== 'themes') || state.sels.length !== 1 || state.sels[0] !== w.id) return null;
  const o = byId(edTarget().holder.objects, w.id); if (!o || o.kind !== 'text' || o.linked) return null;
  const to = Math.min(w.to, (o.text || '').length); return to > w.from ? { id: w.id, from: w.from, to } : null;
}
// What the inspector shows for a text box: the picked words' look, or the whole box's; mixed where they differ.
function wordsNow(e) {
  const el = typingEl(), mine = el && el.dataset.tx === e.id, now = mine ? readTyped(el, e.style) : { text: e.text || '', spans: e.linked ? [] : e.spans || [] };
  let w = null;
  if (mine) { const r = typedSelection(el); if (r && r.to > r.from) w = r; } else { const p = wordsPicked(); if (p && p.id === e.id) w = p; }
  if (w && w.to > now.text.length) w = null;
  return { w, text: now.text, sum: wordsSum(now.text, now.spans, e.style, w ? w.from : 0, w ? w.to : now.text.length) };
}

/* ───────── typing: the box's words read back with their looks ───────── */
const typingEl = () => { const a = document.activeElement; return a && a.isContentEditable && a.dataset && a.dataset.tx ? a : null; };
// Each piece of what is in a typed box, in order: its words (a line break as \n) and the look of the piece it is in. A bullet or
// number the box draws is passed over.
function walkTyped(root, visit) {
  let text = '';
  const go = (n, look) => { for (const c of n.childNodes) {
    if (c.nodeType === 3) { const t = c.data.replace(/\u00a0/g, ' '); visit(t, c, look); text += t; continue; }
    if (c.nodeType !== 1 || c.hasAttribute('data-pre')) continue;
    if (c.tagName === 'BR') { visit('\n', c, look); text += '\n'; continue; }
    if (/^(DIV|P)$/.test(c.tagName) && text && !text.endsWith('\n')) { visit('\n', c, look); text += '\n'; }      // a line some browsers make a block of its own
    let mine = look; if (c.hasAttribute('data-look')) { try { mine = JSON.parse(c.getAttribute('data-look')); } catch (_) { /* drawn here, so it always reads */ } }
    go(c, mine);
  } };
  go(root, null);
  return text;
}
// The words and their spans as typed. What is typed takes the look of the words before it (at the very start, after it).
function readTyped(el, box) {
  let text = ''; const looks = [];
  walkTyped(el, (t, n, look) => { text += t; for (let i = 0; i < t.length; i++) looks.push(look); });
  while (text.endsWith('\n')) { text = text.slice(0, -1); looks.pop(); }
  for (let i = 1; i < looks.length; i++) if (!looks[i]) looks[i] = looks[i - 1];
  const first = looks.find(Boolean) || {}; for (let i = 0; i < looks.length && !looks[i]; i++) looks[i] = first;
  const spans = []; looks.forEach((l, i) => { const last = spans[spans.length - 1]; if (last && last.to === i && sameLook(last, l)) last.to = i + 1; else spans.push({ from: i, to: i + 1, ...l }); });
  return { text, spans: tidySpans(text, spans, box) };
}
function typedIndex(el, node, off) {
  let pos = 0, at = null; const pt = document.createRange(); pt.setStart(node, off);
  walkTyped(el, (t, n) => { if (at != null) return; if (n === node && n.nodeType === 3) { at = pos + Math.min(off, t.length); return; } if (pt.comparePoint(n, 0) >= 0) { at = pos; return; } pos += t.length; });
  return at == null ? pos : at;
}
function typedSelection(el) {
  const s = getSelection(); if (!s.rangeCount) return null; const r = s.getRangeAt(0);
  if (!el.contains(r.startContainer) || !el.contains(r.endContainer)) return null;
  const a = typedIndex(el, r.startContainer, r.startOffset), b = typedIndex(el, r.endContainer, r.endOffset);
  return { from: Math.min(a, b), to: Math.max(a, b) };
}
function typedPoint(el, index) {
  let pos = 0, at = null;
  walkTyped(el, (t, n) => { if (at) return; if (n.nodeType === 3 && index <= pos + t.length) at = [n, index - pos]; else if (n.nodeType !== 3 && index === pos) at = [n.parentNode, [...n.parentNode.childNodes].indexOf(n)]; pos += t.length; });
  return at || [el, el.childNodes.length];
}
// Typing not yet kept, kept: true if anything changed.
function foldTyped(el, tt, eff) {
  const id = el.dataset.tx, o = byId(tt.holder.objects, id), e = eff.find(x => x.id === id); if (!o || !e) return false;
  const r = readTyped(el, e.style);
  if (r.text === (o.text || '') && JSON.stringify(r.spans) === JSON.stringify(tidySpans(o.text || '', o.spans, e.style))) return false;
  o.text = r.text; if (r.spans.length) o.spans = r.spans; else delete o.spans;
  return true;
}
document.addEventListener('selectionchange', () => {      // words picked or let go while typing: the inspector says what it now changes
  const el = typingEl(); if (!el) return;
  const r = typedSelection(el), next = r && r.to > r.from ? { id: el.dataset.tx, from: r.from, to: r.to } : null, was = state.tsel;
  if (next === was || (next && was && next.id === was.id && next.from === was.from && next.to === was.to)) return;
  state.tsel = next;
  if ((state.mode === 'edit' || state.mode === 'themes') && state.itab === 'Text') renderInspector();
});
// A style key pressed while typing keeps the words picked and the typing going.
document.addEventListener('mousedown', e => { if (typingEl() && e.target.closest && e.target.closest('#tabbody button')) e.preventDefault(); }, true);

/* ───────── one editor, four kinds of thing ───────── */
const edKindNow = () => state.mode === 'themes' ? 'themes' : ({ prop: 'props', layout: 'stage' }[(state.edit.target || {}).type] || 'slides');
const edKinds = () => html`<div class="ed-kinds">${seg([['slides', 'Slides'], ['themes', 'Themes'], ['props', 'Props'], ['stage', 'Stage']], edKindNow(), 'edKind')}</div>`;
A.edKind = ([k]) => {
  if (k === 'slides') return enterEdit();
  if (k === 'themes') { state.mode = 'themes'; state.sels = []; state.reflow = false; return render(); }
  if (k === 'props') return DOC.props.length ? editOther('prop', DOC.props[0].id) : A.propNew();
  editOther('layout', DOC.stageLayouts[0].id);
};
// From a slide, straight to the template that gives it its look.
A.edThemeOf = () => { const t = edTarget(); if (t.type !== 'slide') return; const th = themeFor(t.song), tpl = templateFor(t.slide, t.song, 'songs'); state.themeSel = { theme: th.id, tpl: tpl.id }; state.mode = 'themes'; state.sels = []; render(); };

/* ───────── left ───────── */
function objectsList(t) {
  const glyph = { text: 'T', shape: '▢', image: '▣', video: '▶', web: '◎', screen: '⧉' };
  const obs = [...t.holder.objects].reverse();
  return html`<div class="ed-objs"><div class="sect"><div class="sect-h"><span class="cap">Objects · front first</span><span class="sub ed-objn">${t.holder.objects.length}</span></div></div><div class="oblist">${obs.length ? obs.map(o => html`<div class="obrow ${state.sels.includes(o.id) ? 'on' : ''}"><span class="k">${o.linked ? '⟲' : glyph[o.kind]}</span>
    <button class="nm" data-a="edPick:${o.id}">${o.name}${o.role ? html`<i class="ed-role">${o.role}</i>` : ''}</button>
    <button class="tg ${o.hidden ? 'act' : ''}" data-a="edObjToggle:hidden,${o.id}" title="Hide or show">Hide</button><button class="tg ${o.locked ? 'act' : ''}" data-a="edObjToggle:locked,${o.id}" title="Lock or unlock">Lock</button></div>`) : html`<div class="sh-none">Nothing on it yet. Use Add above the slide.</div>`}</div></div>`;
}
function renderEditLeft() {
  const t = edTarget();
  if (t.type === 'prop') { put('left', edKinds(), html`<div class="sect"><div class="sect-h"><span class="cap">Props</span></div>${edActs('edPropOp', edWhy(DOC.props, t.prop, { none: 'Add a prop first', one: '' }))}<div class="edslides">${DOC.props.length ? DOC.props.map((p, n) => edTile(p === t.prop, `edOther:prop,${p.id}`, `prop:${p.id}`, thumb({ objects: p.objects }, { raw: true, bg: '#000000' }), n + 1, p.name)) : html`<p class="th-vnone">No props yet. Add makes one.</p>`}</div></div>${t.prop ? objectsList(t) : ''}`); return; }
  if (t.type === 'layout') { put('left', edKinds(), html`<div class="sect"><div class="sect-h"><span class="cap">Stage layouts</span></div>${edActs('edLayoutOp', edWhy(DOC.stageLayouts, t.layout, { none: 'No stage layout is open', one: 'There is always one stage layout' }))}<div class="edslides">${DOC.stageLayouts.map((l, n) => edTile(l === t.layout, `edOther:layout,${l.id}`, `layout:${l.id}`, html`<div class="thumb">${stageHTML(l.id)}</div>`, n + 1, l.name))}</div></div>${objectsList(t)}`); return; }
  const songs = [...new Map((state.src.type === 'pl' ? decks().filter(d => d.song).map(d => d.song) : librarySongs()).concat([t.song]).map(s => [s.id, s])).values()], one = t.song.slides.length === 1;
  put('left', edKinds(), html`<div class="sect"><div class="sect-h"><span class="cap">Song</span></div><div class="ed-songs">${songs.map(s => html`<button class="rowbtn ${s === t.song ? 'on' : ''}" data-a="edSong:${s.id}"><span class="ico ed-ico">${I.song}</span><span class="t">${s.title}</span></button>`)}</div></div>
    <div class="sect"><div class="sect-h"><span class="cap">Slides</span></div><div class="edkeys ed-five"><button class="btn" data-a="edSlideOp:add">Add</button><button class="btn" data-a="edSlideOp:dup">Duplicate</button><button class="btn" data-a="edSlideOp:del" ${{ disabled: one, title: one ? 'A song keeps at least one slide' : null }}>Delete</button><button class="btn" data-a="edSlideOp:up" title="Move up">↑</button><button class="btn" data-a="edSlideOp:down" title="Move down">↓</button></div></div>
    <div class="edslides">${t.song.slides.map((sl, n) => html`<button draggable="true" data-drag="edslide:${n}" class="edslide ${n === t.k ? 'on' : ''} ${edIsLive({ ...t, k: n }) ? 'live' : ''} ${sl.enabled ? '' : 'off'}" style="--g:${groupColour(sl.group)}" data-a="edSlideGo:${n}" data-m="edSlide:${n}">${thumb(sl, t.ctx)}<div class="strip"><span class="n">${two(n + 1)}</span><i class="dot"></i><span class="lbl"><span class="g">${sl.group || ''}</span>${sl.label ? ' · ' + sl.label : ''}</span></div></button>`)}</div>${objectsList(t)}`);
}
A.edSong = ([id]) => enterEdit(null, 0, id);
// With no group bars in this column, a slide's group is renamed on its strip (a double click, or Rename Group on its
// right-click menu), for every slide of that group in the song.
A.edGroupRename = ([n]) => { const t = edTarget(), sl = t.song.slides[+n], old = sl.group || '';
  renameAt(`.edslide[data-drag="edslide:${n}"] .lbl .g`, old, v => mutate(() => { t.song.slides.forEach(x => { if ((x.group || '') === old) x.group = v; }); if (t.song.arrangements) t.song.arrangements.forEach(a => { a.groups = a.groups.map(g => g === old ? v : g); }); }), 'Rename group'); };
M.edSlide = ([n]) => { const t = edTarget(), go = f => () => { state.edit.target.k = +n; f(); }; return [{ t: 'Rename Group', f: () => A.edGroupRename([n]) }, { t: 'Duplicate', f: go(() => A.edSlideOp(['dup'])) },
  { t: 'Delete…', dim: t.song.slides.length === 1, f: go(() => undoable('Delete this slide?', 'Undo brings it back.', 'Delete', () => A.edSlideOp(['del']))) }, { sep: true },
  { t: 'Move Up', dim: +n === 0, f: go(() => A.edSlideOp(['up'])) }, { t: 'Move Down', dim: +n === t.song.slides.length - 1, f: go(() => A.edSlideOp(['down'])) }]; };
A.edSlideGo = ([k]) => { state.edit.target.k = +k; state.sels = []; render(); };
A.edOther = ([type, id]) => editOther(type, id);
A.edSlideOp = ([what]) => {
  const t = edTarget(), sl = t.song.slides, k = t.k;
  if (what === 'del' && edIsLive(t)) return refuse('This slide is on screen. Clear it or move on first.');
  if (what === 'del' && sl.length === 1) return refuse('A song keeps at least one slide.');
  mutate(() => {
    const tt = edTarget(), list = tt.song.slides; state.sels = [];
    if (what === 'add' || what === 'dup') { const c = clone(list[k]); c.id = newId('s'); c.objects.forEach(o => { o.id = newId('o'); if (what === 'add' && o.kind === 'text' && !o.linked) { o.text = o.role === 'main' ? 'New slide' : ''; delete o.spans; } });
      if (what === 'add') { c.objects = c.objects.filter(o => o.role !== 'translation'); c.label = ''; c.notes = ''; c.hotkey = ''; c.actions = []; }
      list.splice(k + 1, 0, c); state.edit.target.k = k + 1; }
    if (what === 'del') { list.splice(k, 1); state.edit.target.k = Math.min(k, list.length - 1); }
    if (what === 'up' && k > 0) { list.splice(k - 1, 0, list.splice(k, 1)[0]); state.edit.target.k = k - 1; }
    if (what === 'down' && k < list.length - 1) { list.splice(k + 1, 0, list.splice(k, 1)[0]); state.edit.target.k = k + 1; }
  });
};
A.layoutNew = () => ask('New stage layout', 'Name', '', v => { mutate(() => { DOC.stageLayouts.push({ id: newId('lay'), name: v, objects: [link('Words', 'current', { x: 60, y: 60, w: 1800, h: 700 }, { size: 100, shadow: false })] }); }); editOther('layout', DOC.stageLayouts[DOC.stageLayouts.length - 1].id); });
M.layout = ([id]) => { const l = byId(DOC.stageLayouts, id); return [{ t: 'Rename…', f: () => ask('Rename layout', 'Name', l.name, v => mutate(() => { l.name = v; })) },
  { t: 'Duplicate', f: () => mutate(() => { const c = clone(l); c.id = newId('lay'); c.name += ' copy'; c.objects.forEach(o => { o.id = newId('o'); }); DOC.stageLayouts.push(c); }) },
  { t: 'Delete', dim: DOC.stageLayouts.length === 1, f: () => mutate(() => { DOC.stageLayouts.splice(DOC.stageLayouts.indexOf(l), 1); DOC.screens.forEach(s => { if (s.layout === id) s.layout = DOC.stageLayouts[0].id; }); state.edit.target.id = DOC.stageLayouts[0].id; }) }]; };

/* themes: the list of themes, then the templates of the one open */
// One look for Edit's left column in every view, the slides view's (the owner, 22 November: "i prefer the slides view across
// all edit views"): what is picked from as plain rows, then its parts as pictures with a strip, under a row of actions.
// A tile's caption: the name may end in "…" (it is content, 06 rule 6) with the whole caption in its tooltip; a kind after it
// ("· Songs", "· Bible") is not a name and never shrinks
const edTile = (on, a, m, pic, n, label, kind) => html`<button class="edslide ${on ? 'on' : ''}" data-a="${a}" data-m="${m}" draggable="true" data-drag="edtile:${m.replace(':', ',')}" title="${kind ? label + ' · ' + kind : label}">${pic}<div class="strip"><span class="n">${two(n)}</span>${kind ? html`<span class="lbl split"><span class="tn">${label}</span><span class="tk">· ${kind}</span></span>` : html`<span class="lbl">${label}</span>`}</div></button>`;
// greyed by context, with the reason as the hover (as the app has it, 0e15f1d)
const edActs = (op, why = {}) => { const k = (w, label, title) => html`<button class="btn" data-a="${op}:${w}" ${{ disabled: !!why[w], title: why[w] || title || null }}>${label}</button>`;
  return html`<div class="edkeys ed-five">${k('add', 'Add')}${k('dup', 'Duplicate')}${k('del', 'Delete')}${k('up', '↑', 'Move up')}${k('down', '↓', 'Move down')}</div>`; };
const edWhy = (list, item, last) => { const i = list.indexOf(item); if (!item) return { dup: last.none, del: last.none, up: last.none, down: last.none };
  return { del: list.length === 1 ? last.one : '', up: i === 0 ? 'Already at the top' : '', down: i === list.length - 1 ? 'Already at the bottom' : '' }; };
function renderThemesLeft() {
  const t = edTarget(), th = t.theme, ver = t.tpl.version || null, vers = DOC.versions.filter(v => th.templates.some(tp => tp.version === v.id)), set = th.templates.filter(tp => (tp.version || null) === ver);
  const forName = f => ({ songs: 'Songs', bible: 'Bible', both: 'Songs and Bible', none: 'By hand' })[f];
  put('left', edKinds(), html`<div class="sect"><div class="sect-h"><span class="cap">Theme</span><button class="iconbtn" data-a="themeNew" title="New theme">${I.plus}</button></div>
      ${DOC.themes.map(x => html`<button class="rowbtn ${x === th ? 'on' : ''}" data-a="thPick:${x.id}" data-m="theme:${x.id}" ${x.builtIn ? null : { draggable: 'true', 'data-drag': `edtile:theme,${x.id}` }}><span class="ico ed-ico">${I.theme}</span><span class="t">${x.name}</span>${x.id === DOC.mainTheme ? html`<span class="ed-tag">Main</span>` : ''}</button>`)}</div>
    <div class="sect"><div class="sect-h"><span class="cap">Templates</span></div>
      <div class="ed-vers">${vers.length ? seg([['', 'Usual'], ...vers.map(v => [v.id, v.name])], ver || '', 'thVer') : html`<span class="sub">Usual templates</span>`}<button class="btn sm" data-a="versionNew" title="Add a version to this theme: other templates for a moment in the service, such as the offering">${I.plus} Version</button></div>
      ${ver ? html`<p class="ed-verline">Used while the ${versionName(ver)} version is on, on every screen with this theme.<button class="iconbtn" data-a="menu:themeVersion,${ver}" aria-label="More for this version">${I.more}</button></p>` : ''}
      ${edActs('edTplOp', edWhy(set, t.tpl, { none: 'No template is open', one: ver ? '' : 'A theme always keeps one usual template' }))}<div class="edslides">${set.map((tp, n) => edTile(tp === t.tpl, `tplPick:${tp.id}`, `tpl:${tp.id}`, thumb({ objects: tp.objects }, { raw: true, bg: th.bg }), n + 1, tp.name, forName(tp.for)))}</div></div>${objectsList(t)}`);
}
A.thPick = ([id]) => { state.themeSel = { theme: id, tpl: null, ver: null }; state.sels = []; render(); };
A.thVer = ([v]) => { const th = edTarget().theme; state.themeSel.ver = v || null; state.themeSel.tpl = (th.templates.find(tp => (tp.version || null) === (v || null)) || {}).id || null; state.sels = []; render(); };
A.tplPick = ([id]) => { state.themeSel.tpl = id; state.sels = []; render(); };
A.themeNew = () => ask('New theme', 'Name', '', v => mutate(() => { const th = { id: newId('theme'), name: v, bg: '#000000', picture: null, templates: [twoLang(), oneLang(), bibleTpl()] }; DOC.themes.push(th); state.themeSel = { theme: th.id, tpl: null }; }));
A.tplNew = () => ask('New template', 'Name', '', v => mutate(() => { const th = edTarget().theme, tp = { id: newId('tpl'), name: v, for: 'none', objects: [box('Main', 'main', { x: 120, y: 240, w: 1680, h: 600 }, { size: 96 }, 'The words of the song')] }; th.templates.push(tp); state.themeSel.tpl = tp.id; }));
M.theme = ([id]) => { const th = byId(DOC.themes, id); return [
  { t: 'Make It the Main Theme', on: DOC.mainTheme === id, f: () => mutate(() => { DOC.mainTheme = id; }) },
  { t: 'Use On', sub: DOC.screens.filter(s => s.kind === 'Audience').map(s => DOC.mainTheme === id && !s.theme ? { t: `${s.name} · follows the main theme`, on: true, dim: true, f: () => {} } : { t: s.name, on: s.theme === id, f: () => mutate(() => { s.theme = s.theme === id ? null : id; }) }) },
  { t: 'Duplicate', f: () => mutate(() => { const c = clone(th); c.id = newId('theme'); c.name += ' copy'; delete c.builtIn; c.templates.forEach(tp => { tp.id = newId('tpl'); tp.objects.forEach(o => { o.id = newId('o'); }); }); DOC.themes.push(c); }) },
  { t: 'Rename…', f: () => ask('Rename theme', 'Name', th.name, v => mutate(() => { th.name = v; })) },
  { t: 'Delete…', dim: th.builtIn || DOC.themes.length === 1, f: () => confirmDo(`Delete the theme “${th.name}”?`, 'Songs and screens that used it take the main theme. This can’t be undone.', 'Delete', () => mutate(() => { DOC.themes.splice(DOC.themes.indexOf(th), 1); if (DOC.mainTheme === id) DOC.mainTheme = DOC.themes[0].id; DOC.screens.forEach(s => { if (s.theme === id) s.theme = null; }); DOC.songs.forEach(s => { if (s.theme === id) s.theme = null; }); state.themeSel = { theme: DOC.mainTheme, tpl: null }; })) }]; };
M.tpl = ([id]) => { const th = edTarget().theme, tp = byId(th.templates, id); return [
  { t: 'Used For', sub: [['songs', 'Songs'], ['bible', 'Bible'], ['both', 'Songs and Bible'], ['none', 'By hand']].map(([k, n]) => ({ t: n, on: tp.for === k, f: () => mutate(() => { tp.for = k; }) })) },
  { t: 'Duplicate', f: () => mutate(() => { const c = clone(tp); c.id = newId('tpl'); c.name += ' copy'; c.objects.forEach(o => { o.id = newId('o'); }); th.templates.push(c); }) },
  { t: 'Rename…', f: () => ask('Rename template', 'Name', tp.name, v => mutate(() => { tp.name = v; })) },
  { t: 'Delete', dim: th.templates.length === 1, f: () => mutate(() => { th.templates.splice(th.templates.indexOf(tp), 1); state.themeSel.tpl = null; }) }]; };

/* ───────── middle: the slide, full size ───────── */
function renderEditCentre() {
  const t = edTarget(), live = edIsLive(t), stale = live && screenIsStale();
  $('media').hidden = true; $('foot').hidden = true; $('slides').className = 'ed';
  const what = { slide: `Slide ${two((t.k || 0) + 1)}`, template: t.tpl && t.tpl.version ? `Template · ${versionName(t.tpl.version)} version` : 'Template', prop: 'Prop', layout: 'Stage layout' }[t.type];
  if (t.type === 'prop' && !t.prop) { put('slides', html`<div class="ed-bar"><b>Props</b></div><div class="sh-empty"><b>No props yet</b><span>A prop is something shown over the slides: a logo, a name, a lower third. Add makes one.</span><div><button class="btn primary" data-a="edPropOp:add">${I.plus} Add a prop</button></div></div>`); return; }
  const bar = keys => html`<div class="ed-bar"><b>${t.title}</b><span class="sub">${what}</span>${live ? html`<span class="livetag">ON SCREEN</span>` : ''}<span class="sp"></span>${keys}</div>`;
  if (state.reflow && t.type === 'slide') {
    put('slides', html`${bar()}<div class="reflow"><textarea id="reflowText" spellcheck="true">${songText(t.song)}</textarea>
      <div class="row"><span class="sub">[Group] starts a group · a blank line starts a slide · -- starts the translation</span><button class="btn" data-a="reflow:cancel">Cancel</button><button class="btn primary" data-a="reflow:apply">Rebuild slides</button></div></div><div class="ed-hint sub">The slides keep their looks, labels and notes</div>`);
    return;
  }
  const z = state.zoom, width = z === 'Fit' ? 'min(100%, calc((100vh - 342px) * 16 / 9))' : (1920 * +z / 100) + 'px';
  put('slides', html`${bar(html`${t.type === 'slide' ? html`<button class="btn" data-a="edWords" title="The song's words as text">Words</button>` : ''}<button class="iconbtn ui-ur" data-a="undo" aria-label="Undo" title="Undo (${keyText('⌘Z')})">${I.undo}</button><button class="iconbtn ui-ur" data-a="redo" aria-label="Redo" title="Redo (${keyText('⇧⌘Z')})">${I.redo}</button><i class="rule"></i>
      <select class="sel" data-c="edZoom" aria-label="Zoom">${options(['Fit', '25', '50', '75', '100', '150', '200'].map(x => [x, x === 'Fit' ? 'Fit' : x + '%']), z)}</select><button class="btn ${state.gridOn ? 'onkey' : ''}" data-a="edGrid" title="A grid that boxes snap to">Grid</button><button class="btn sq ed-bd" data-a="menu:edBackdrop" aria-label="Backdrop" title="Backdrop: what shows behind the slide while you edit. It never goes on the screens."><i class="bd-sw bd-${edBackdrop()}" ${{ style: edBackdrop() === 'media' ? 'background:' + edBackdropMedia() : null }}></i></button>
      ${t.type === 'slide' ? html`<i class="rule"></i><button class="btn ${state.liveEdit ? 'onkey' : ''}" data-a="edLive" title="Send changes to the screens as they are made">Live edit</button>` : ''}`)}
    <div class="ed-stage ${z === 'Fit' ? '' : 'zoomed'}"><div class="ed-frame" style="width:${width}">${edAddRow()}<div class="thumb canvas bd-${edBackdrop()}" id="canvas" ${{ style: edBackdrop() === 'media' ? '--bd-media:' + edBackdropMedia() : null }}>${slideHTML(t.holder, t.ctx, true)}
      ${state.gridOn ? html`<i class="ed-grid"></i>` : ''}<i class="ed-safe"></i>${edRulers(t)}<i class="guide v"></i><i class="guide h"></i></div></div></div>
    <div class="ed-hint sub"><b class="ed-keys">Here the keyboard edits. Space and the arrows don’t run the show; click a slide or Clear All for that.</b>Click to pick · Shift-click picks more · drag to move · handles resize · click a picked text box again to type</div>
    ${stale ? html`<div class="stale"><span>The screen still shows the old version</span><button class="btn primary" data-a="edPush">Update screen</button></div>` : ''}`);
}
// Rulers in the slide's own pixels, with the picked object's extent marked.
function edRulers(t) {
  const e = edEff(t).filter(x => state.sels.includes(x.id)), tick = (list, per) => list.map(v => html`<i style="${per}:${per === 'left' ? v / 19.2 : v / 10.8}%">${v}</i>`);
  const L = e.length ? Math.min(...e.map(x => x.frame.x)) : 0, R = e.length ? Math.max(...e.map(x => x.frame.x + x.frame.w)) : 0, T = e.length ? Math.min(...e.map(x => x.frame.y)) : 0, B2 = e.length ? Math.max(...e.map(x => x.frame.y + x.frame.h)) : 0;
  return html`<div class="ed-ruler x">${tick([0, 200, 400, 600, 800, 1000, 1200, 1400, 1600, 1800], 'left')}${e.length ? html`<b style="left:${L / 19.2}%;width:${(R - L) / 19.2}%"></b>` : ''}</div>
    <div class="ed-ruler y">${tick([0, 200, 400, 600, 800, 1000], 'top')}${e.length ? html`<b style="top:${T / 10.8}%;height:${(B2 - T) / 10.8}%"></b>` : ''}</div>`;
}
C.edZoom = v => { state.zoom = v; render(); };
A.edGrid = () => { state.gridOn = !state.gridOn; render(); };
// The editor's backdrop (the owner, 28 November: on the black slide "you cant really see" a shadow being tried; "what do you think
// the bg should be? … or should it be checkered?"). A view of the editor only: what stands in for the slide's own background
// while editing. It never changes the slide, the theme or the screens, and is remembered on this computer.
const ED_BACKDROPS = [['check', 'Checkered'], ['slide', 'As on Screen'], ['light', 'Light'], ['media', 'The Media on Screen']];
const edBackdropMedia = () => { const m = state.mediaOn ? mediaById(state.mediaOn) : null; return m ? m.bg : null; };
const edBackdrop = () => { const b = DOC.settings.edBackdrop || 'check'; return b === 'media' && !edBackdropMedia() ? 'check' : b; };      // checkered unless chosen otherwise (the owner: "checkered should be defualt")
M.edBackdrop = () => ED_BACKDROPS.map(([k, t]) => ({ t, on: edBackdrop() === k, dim: k === 'media' && !edBackdropMedia(), f: () => { if (k === 'media' && !edBackdropMedia()) return refuse('No media is on screen'); DOC.settings.edBackdrop = k; render(); } }));
A.edWords = () => { state.reflow = true; state.sels = []; render(); };
A.edLive = () => { state.liveEdit = !state.liveEdit; if (state.liveEdit && edIsLive(edTarget())) putUp(); render(); };
A.edPush = () => { putUp(); render(); };
A.reflow = ([what]) => {
  if (what === 'cancel') { state.reflow = false; return render(); }
  const drafts = parseSongText($('reflowText').value); if (!drafts.length) return refuse('Type at least one line');
  mutate(() => { const t = edTarget(); t.song.slides = slidesFromDrafts(drafts, t.song.slides); state.edit.target.k = Math.min(t.k, drafts.length - 1); state.reflow = false; state.sels = []; });
};

/* adding objects: a row over the slide with every kind on view (the owner, 26 November: a menu called Add was hard for a
   first-timer to find a web page or text in). One click adds; the kinds with a choice (which shape, which picture, what the
   linked text shows) open that choice under the button, marked ▾. The list is M.edAdd, as the menu was. */
const ADD_ICON = { 'Text': 'addText', 'Shape': 'addShape', 'Picture or Video': 'addPic', 'Web Page': 'addWeb', 'NDI Source': 'addNdi', 'AirPlay': 'addPhone', 'Linked Text': 'addLinked', 'Screen Picture': 'monitor', 'A Box for Words': 'addBox' };
// Each key: its picture over a one-line name (x.s, short; the full name x.t is its tooltip and its menu entry), ▾ in the corner
// when it opens a choice. The keys share one width: the longest name's, so a longer translation widens them all alike.
const edAddRow = () => html`<div class="ed-add" role="toolbar" aria-label="Add to the slide"><span class="cap">Add</span><div class="ed-addkeys">${M.edAdd().filter(Boolean).map((x, i) =>
  html`<button class="btn ed-key" data-a="edAddTile:${i}" title="${x.sub ? `Add ${x.t.toLowerCase()}: choose which` : `Add ${x.t.toLowerCase()}`}" aria-label="${x.t}">${I[ADD_ICON[x.t]] || I.plus}<span>${x.s || x.t}</span>${x.sub ? html`<i class="ed-addm" aria-hidden="true">▾</i>` : ''}</button>`)}</div></div>`;
A.edAddTile = ([i], el) => { const x = M.edAdd().filter(Boolean)[+i]; if (!x) return; if (!x.sub) return x.f(); const r = el.getBoundingClientRect(); openMenu(x.sub, r.left, r.bottom + 4); };
M.edAdd = () => { const t = edTarget(); return [
  { t: 'Text', k: 'T', f: () => edInsert('text') },
  { t: 'Shape', s: 'Shape', sub: Object.entries(SHAPES).map(([k, n]) => ({ t: n, f: () => edInsert('shape', k) })) },
  { t: 'Picture or Video', s: 'Media', sub: DOC.media.map(m => ({ t: m.name, f: () => edInsert('media', m.id) })) },
  { t: 'Web Page', f: () => edInsert('web', '') },
  { t: 'NDI Source', f: () => edInsert('ndi', null) },
  { t: 'AirPlay', f: () => edInsert('mirror', null) },      // as built, 4f817ca: the screen of a device that shows it to this computer
  t.type !== 'template' && { t: 'Linked Text', sub: Object.entries(LINKS).map(([k, n]) => ({ t: n, f: () => edInsert('link', k) })) },
  t.type === 'layout' && { t: 'Screen Picture', s: 'Screen', sub: [{ t: 'Audience screens (main)', f: () => edInsert('screen', 'main') }, ...DOC.screens.filter(x => x.kind === 'Audience').map(x => ({ t: x.name, f: () => edInsert('screen', x.id) }))] },
  t.type === 'template' && { t: 'A Box for Words', s: 'Words Box', sub: ['main', 'translation', 'verse1', 'ref1', 'verse2', 'ref2'].map(r => ({ t: r, f: () => edInsert('role', r) })) }]; };
// An NDI source is chosen as a web page's address is: in the inspector, from the sources the finder sees on the network (the
// app's own outputs aren't offered: one shown in a slide would show itself). The line under it says what is happening.
const ndiLine = o => { const st = ndiState(), found = NDI_SOURCES.filter(n => !n.own).length, src = ndiSource(o.source);
  if (st === 'none') return 'NDI isn’t installed on this computer, so this box has nothing to show yet.';
  if (!o.source) return st === 'found' && found ? `${found} found on this network. The picture shows, live, while the slide is on screen.` : 'Looking for NDI on this network. A source shows here as soon as it starts sending.';
  if (!ndiHere(o.source)) return `“${src ? src.name : o.source}” isn’t sending now. On screen the slide shows without it until it is back.`;
  return 'The picture shows, live, while the slide is on screen.'; };
A.ndiLook = () => render();
function edInsert(kind, arg) {
  mutate(() => {
    const obs = edTarget().holder.objects; let o;
    // A new text box is named with its number on the slide ("Text 3"), in the language set at that moment, and keeps that
    // name; its sample words are drawn in the language set (as built, 24 November, 0f4542b)
    if (kind === 'text') o = obj('text', `Text ${obs.filter(x => x.kind === 'text').length + 1}`, { text: 'Text', frame: { x: 460, y: 440, w: 1000, h: 200 }, style: {} });
    if (kind === 'role') o = box(arg[0].toUpperCase() + arg.slice(1), arg, { x: 260, y: 400, w: 1400, h: 280 }, { size: 70 }, `Sample words for “${arg}”`);
    if (kind === 'link') o = link(LINKS[arg], arg, { x: 460, y: 80, w: 1000, h: 140 }, { size: 64, shadow: false }, arg === 'timer' ? { timer: DOC.timers[0] ? DOC.timers[0].name : '' } : {});
    if (kind === 'shape') o = obj('shape', SHAPES[arg], { shape: arg, fill: '#ff4a1a', frame: { x: 660, y: 390, w: 600, h: 300 } });
    if (kind === 'media') { const m = mediaById(arg); o = obj(m.video ? 'video' : 'image', m.name, { media: arg, scaling: 'Fill', frame: { x: 0, y: 0, w: 1920, h: 1080 } }); }
    if (kind === 'screen') o = obj('screen', 'Screen picture', { source: arg, frame: { x: 1160, y: 40, w: 720, h: 405 } });
    const same = k => obs.filter(x => x.kind === k).length, nth = (name, k) => same(k) ? `${name} ${same(k) + 1}` : name;      // a second one is "Web page 2", as the app names them
    // Anything that shows a picture of its own (a web page, an NDI source, AirPlay, a picture or video) fills the whole slide
    // when added (the owner, 26 November), not a small box
    if (kind === 'web') o = obj('web', nth('Web page', 'web'), { url: arg || '', frame: { x: 0, y: 0, w: 1920, h: 1080 } });
    if (kind === 'mirror') o = obj('mirror', nth('AirPlay', 'mirror'), { scaling: 'Fit', frame: { x: 0, y: 0, w: 1920, h: 1080 } });
    if (kind === 'ndi') o = obj('ndi', nth('NDI source', 'ndi'), { source: arg || '', scaling: 'Fit', quality: 'Full', sound: 'Off', frame: { x: 0, y: 0, w: 1920, h: 1080 } });
    // A picture or video goes just above the pictures and videos already at the bottom of the slide (so a logo added over a
    // full-slide background shows), under every text, shape and display box; with none there, to the bottom
    // (SoftPresenter2's ruling, 27 November). A web page, an NDI source or AirPlay fills the slide, so it goes behind the
    // words (the owner, 27 November: "land behind the words is fine"): just under the first box of words, over any picture.
    // The words stay in reach of a click, and the box is picked where no words are, or from the Objects list.
    if (kind === 'media') { const full = x => x.kind === 'shape' && x.frame && x.frame.x <= 0 && x.frame.y <= 0 && x.frame.x + x.frame.w >= 1920 && x.frame.y + x.frame.h >= 1080;   // an imported slide's Background rectangle
      const at = obs.findIndex(x => !['image', 'video'].includes(x.kind) && !full(x)); obs.splice(at < 0 ? obs.length : at, 0, o); }
    else if (['web', 'ndi', 'mirror'].includes(kind)) { const at = obs.findIndex(x => x.kind === 'text'); obs.splice(at < 0 ? obs.length : at, 0, o); }
    else obs.push(o);
    state.sels = [o.id]; state.itab = OWN_TAB[o.kind] || 'Box';
  });
  // A web page's address, or an NDI source, is chosen in the inspector, which takes the keyboard at once (as in the app)
  if (kind === 'web' || kind === 'ndi') setTimeout(() => { const f = document.querySelector(`[data-c="edIn:${kind === 'web' ? 'url' : 'source'}"]`); if (f) f.focus(); });
}
A.edPick = ([id], el, ev) => { state.tsel = null; if (ev && ev.shiftKey) state.sels.includes(id) ? state.sels.splice(state.sels.indexOf(id), 1) : state.sels.push(id); else state.sels = [id]; const o = edPicked(edTarget())[0]; if (o && !['Box', 'Animation'].includes(state.itab)) state.itab = OWN_TAB[o.kind] || 'Box'; render(); };      // Box and Animation stay open from one object to the next
A.edObjToggle = ([prop, id]) => mutate(() => { const o = byId(edTarget().holder.objects, id); o[prop] = !o[prop]; });
A.edObj = ([what]) => {
  const t = edTarget(), picked = edPicked(t); if (!picked.length) return;
  if (what === 'rename') return ask('Rename object', 'Name', picked[0].name, v => mutate(() => { edPicked(edTarget())[0].name = v; }));
  if (what === 'copy') { state.clip = { type: 'objects', objects: clone(picked), eff: clone(edEff(t).filter(e => state.sels.includes(e.id))) }; return toast(`${picked.length} object${picked.length > 1 ? 's' : ''} copied`); }
  mutate(() => {
    const obs = edTarget().holder.objects, sel = edPicked(edTarget());
    for (const o of sel) { const n = obs.indexOf(o);
      if (what === 'del') obs.splice(n, 1);
      if (what === 'front' && n < obs.length - 1) { obs.splice(n, 1); obs.splice(n + 1, 0, o); }
      if (what === 'back' && n > 0) { obs.splice(n, 1); obs.splice(n - 1, 0, o); } }
    if (what === 'del') state.sels = [];
    if (what === 'dup') state.sels = sel.map(o => { const e = edEff(t).find(x => x.id === o.id), c = clone(o); c.id = newId('o'); c.name += ' copy'; delete c.role; c.frame = { ...e.frame, x: e.frame.x + 40, y: e.frame.y + 40 }; if (o.kind === 'text') c.style = { ...e.style }; obs.push(c); return c.id; });
  });
};
A.edPaste = () => { if (!state.clip || state.clip.type !== 'objects') return; mutate(() => { const obs = edTarget().holder.objects; state.sels = state.clip.objects.map((o, n) => { const e = state.clip.eff[n], c = clone(o); c.id = newId('o'); delete c.role; c.frame = { ...e.frame, x: e.frame.x + 40, y: e.frame.y + 40 }; if (c.kind === 'text') c.style = { ...e.style }; obs.push(c); return c.id; }); }); };
A.edAlign = ([how]) => {
  const t = edTarget(), eff = edEff(t).filter(e => state.sels.includes(e.id)); if (!eff.length) return;
  const many = eff.length > 1, L = many ? Math.min(...eff.map(e => e.frame.x)) : 0, R = many ? Math.max(...eff.map(e => e.frame.x + e.frame.w)) : 1920, T = many ? Math.min(...eff.map(e => e.frame.y)) : 0, Bt = many ? Math.max(...eff.map(e => e.frame.y + e.frame.h)) : 1080;
  mutate(() => {
    const obs = edPicked(edTarget()), fr = o => eff.find(e => e.id === o.id).frame, put = (o, f) => { o.frame = { ...fr(o), ...f }; };
    if (how === 'spreadh' || how === 'spreadv') { const ax = how === 'spreadh' ? ['x', 'w'] : ['y', 'h'], sorted = [...obs].sort((a, b) => fr(a)[ax[0]] - fr(b)[ax[0]]), total = sorted.reduce((n, o) => n + fr(o)[ax[1]], 0), lo = how === 'spreadh' ? L : T, hi = how === 'spreadh' ? R : Bt, gap = (hi - lo - total) / Math.max(1, sorted.length - 1); let at = lo;
      sorted.forEach(o => { put(o, { [ax[0]]: Math.round(at) }); at += fr(o)[ax[1]] + gap; }); return; }
    obs.forEach(o => { const f = fr(o);
      if (how === 'left') put(o, { x: L }); if (how === 'right') put(o, { x: R - f.w }); if (how === 'center') put(o, { x: Math.round((L + R) / 2 - f.w / 2) });
      if (how === 'top') put(o, { y: T }); if (how === 'bottom') put(o, { y: Bt - f.h }); if (how === 'middle') put(o, { y: Math.round((T + Bt) / 2 - f.h / 2) }); });
  });
};

/* ───────── inspector: where the timers sit in Service ───────── */
// The inspector's tabs follow what is picked (the owner, 23 November: "instead of naming it shape … name it to something that
// makes sense"): the object's own tab first, named for what it is; then Box (where it sits, its size, the box's look, its order,
// rename, duplicate, delete); then Animation, on slides and props only. Several of one kind keep their kind's tab; several of
// different kinds share Box (and Animation).
const OWN_TAB = { text: 'Text', shape: 'Shape', image: 'Picture', video: 'Video', web: 'Web Page', ndi: 'NDI Source', mirror: 'AirPlay', screen: 'Screen' };
const inspTabs = (t, eff) => { const kinds = [...new Set(eff.map(e => e.kind))], own = kinds.length === 1 ? OWN_TAB[kinds[0]] : null;
  return [own, 'Box', t.type === 'slide' || t.type === 'prop' ? 'Animation' : null].filter(Boolean); };
function renderInspector() {
  const t = edTarget(), eff = edEff(t).filter(e => state.sels.includes(e.id)), o = eff[0];
  const none = { slide: 'Slide', template: 'Theme', prop: 'Prop', layout: 'Layout' }[t.type];
  const tabs = !o ? [none] : inspTabs(t, eff);
  if (!tabs.includes(state.itab)) state.itab = tabs[0];
  $('tabs').className = 'tabs' + (tabs.length === 1 ? ' one' : '');
  put('tabs', tabs.map(x => html`<button class="${x === state.itab ? 'on' : ''}" data-a="itab:${x}">${x}</button>`));
  const row = (label, ctl) => html`<div class="irow"><span class="cap">${label}</span><div class="ctl">${ctl}</div></div>`;
  const key = (face, on, a, title = '', mixed = false) => html`<button class="btn sq ${on ? 'onkey' : mixed ? 'mixed' : ''}" data-a="${a}" title="${mixed ? title + ': some are, some aren’t' : title}">${face}</button>`;
  // mixed: the words picked have several colours; none is ringed and the last well shows two of them
  const sw = (path, now, noneToo, mixed = null) => html`${noneToo ? html`<button class="swt none ${!now ? 'on' : ''}" data-a="edSet:${path}," title="None"></button>` : ''}${SWATCHES.map(c => html`<button class="swt ${now === c ? 'on' : ''}" style="background:${c}" data-a="edSet:${path},${c}" title="${c}"></button>`)}<label class="swt any ${now && !SWATCHES.includes(now) ? 'on' : ''}${mixed ? ' mixed' : ''}" title="${mixed ? 'Mixed colours: choose one for all' : 'Any colour'}" style="${mixed ? `background:linear-gradient(135deg, ${mixed[0]} 50%, ${mixed[1]} 50%)` : now && !SWATCHES.includes(now) ? 'background:' + now : ''}"><input type="color" data-c="edIn:${path}" value="${/^#[0-9a-f]{6}$/i.test(now || '') ? now : '#808080'}" aria-label="Any colour"></label>`;
  const sel = (path, list, now) => html`<select class="sel" data-c="edIn:${path}">${options(list, now == null ? '' : now)}</select>`;
  const num = (path, v, more = null) => html`<input class="num" type="number" data-c="edIn:${path}" value="${v}" ${more}>`;
  let body = '';
  if (!o) {
    if (t.type === 'slide') { const s = t.slide, th = themeFor(t.song);
      // Group: shown with its colour, changed from one menu (the owner, 27 November: "being able to change is good")
      body = [row('Group', html`<span class="ed-grp"><i class="dot" style="background:${groupColour(s.group || '')}"></i><span class="g">${s.group || 'None'}</span><span class="sp"></span><button class="btn quiet" data-a="menu:edGroupOf">Change…</button></span>`),
        row('Label', html`<select class="sel" data-c="edSlide:label">${options([['', 'None'], ...new Set([...LABELS, s.label].filter(Boolean))], s.label)}</select>`),
        row('Template', html`<select class="sel" data-c="edSlide:template">${options([['', 'Usual (the theme picks)'], ...th.templates.filter(x => x.for !== 'bible').map(x => [x.id, x.name])], s.template || '')}</select>`),
        row('Go to next', html`<select class="sel" data-c="edSlide:advance">${options([0, 3, 5, 8, 15, 30].map(n => [n, n ? `After ${n} seconds` : 'Off']), s.advance || 0)}</select>`),
        html`<div class="hint">Words take their place and look from the theme’s template until a box is moved or restyled here. Pick an object to change it.</div>
        <button class="btn" data-a="edThemeOf" style="justify-self:start">Edit this slide’s template: ${themeFor(t.song).name} · ${templateFor(s, t.song, 'songs').name}</button>`];
    }
    if (t.type === 'template') body = [row('Used for', html`<select class="sel" data-c="tplFor">${options([['songs', 'Songs'], ['bible', 'Bible'], ['both', 'Both'], ['none', 'Nothing by itself']], t.tpl.for)}</select>`),
      row('Behind', SWATCHES.map(c => html`<button class="swt ${t.theme.bg === c ? 'on' : ''}" style="background:${c}" data-a="thSet:bg,${c}"></button>`)),
      row('Picture', html`<select class="sel" data-c="thPicture">${options([['', 'None'], ...DOC.media.filter(m => !m.video).map(m => [m.id, m.name])], t.theme.picture || '')}</select>`),
      t.tpl.for === 'bible' ? '' : row('Song end', html`<span class="ed-grp"><span class="g em-now" style="${endMarkOf(t.theme).color ? 'color:' + endMarkOf(t.theme).color : ''}">${endMarkText(endMarkOf(t.theme))}</span><span class="sp"></span><button class="btn quiet" data-a="endLook:${t.theme.id}">Change…</button></span>`),
      html`<div class="hint">The colour and picture show behind every slide of this theme while no media is on. A template’s boxes say where each kind of words goes; its shapes and pictures are drawn behind the words.</div>`];
    if (t.type === 'prop' && !t.prop) body = '';
    else if (t.type === 'prop') body = [row('Clears', html`<select class="sel" data-c="propClears:${t.prop.id}">${options([0, 10, 30, 60].map(n => [n, n ? `After ${n} seconds` : 'Never']), t.prop.clears || 0)}</select>`), html`<div class="hint">A prop stays over the slides until it is taken off. Make it here like a slide.</div>`];
    if (t.type === 'layout') body = html`<div class="hint">Each box shows something live: the words on screen, the next slide, the clock, a timer, the notes. Add more from Add › Linked Text. Screens using this layout: ${DOC.screens.filter(s => s.layout === t.layout.id).map(s => s.name).join(', ') || 'none'}.</div>`;
  } else if (state.itab === 'Text') { const s = o.style, wn = wordsNow(o), w = wn.w, v = wn.sum, mx = p => v[p] === MIXED;
    const said = w ? wn.text.slice(w.from, w.to).replace(/\s+/g, ' ').trim() : '', quote = said.length > 26 ? said.slice(0, 25).trimEnd() + '…' : said;
    // The line that says what the four rows under it change: the words picked, or the whole box (and then every word in it).
    const scope = (label, note) => html`<div class="iscope"><span class="cap">${label}</span>${note ? html`<span class="sub">${note}</span>` : ''}</div>`;
    // ---- The Text tab redrawn (a proposal behind state.inspNew; ?demo=textnew): the app's whole set of controls, with what
    // is set once and left alone opening from a ⋯ key on its own row. Opening one lays a small panel OVER the rows under it;
    // no row moves or changes size (the owner's rule), and the panel closes on a click outside it or Esc.
    if (state.inspNew !== false) { const d = (k, v) => s[k] == null ? v : s[k], open = n => state.ipop === n;
      const more = (n, title, set) => html`<button class="btn sq imore ${open(n) ? 'onkey' : ''} ${set ? 'set' : ''}" data-a="ipop:${n}" aria-expanded="${open(n)}" title="${title}${set ? ' (changed)' : ''}">⋯</button>`;
      const pop = (n, title, rows, up) => open(n) ? html`<div class="ipop ${up ? 'up' : ''}" role="group" aria-label="${title}"><div class="ipop-h"><span class="cap">${title}</span><button class="iconbtn" data-a="ipop:${n}" aria-label="Close">${I.x}</button></div>${rows}</div>` : '';
      const prow = (label, ctl) => html`<div class="irow"><span class="cap">${label}</span><div class="ctl">${ctl}</div></div>`;
      const mini = (label, path, v, moreAttrs = null) => html`<label class="ed-mini">${label}${num(path, v, moreAttrs)}</label>`;
      const split = (label, on, path, n, title, set) => html`<span class="isplit"><button class="btn ${on ? 'onkey' : ''}" data-a="edToggle:${path}">${label}</button>${more(n, title, set)}</span>`;
      const rowp = (label, ctl, p) => html`<div class="irow ${p ? 'haspop' : ''}"><span class="cap">${label}</span><div class="ctl">${ctl}</div>${p || ''}</div>`;
      const grad = d('gradKind', ''), marg = ['L', 'T', 'R', 'B'].map(k => d('margin' + k, s.margin || 0));
      body = [scope(w ? 'Selected words' : eff.length > 1 ? `${eff.length} boxes` : 'The whole box', w ? `“${quote}”` : eff.length > 1 || o.linked ? '' : 'Select words in it to change only them'),
        row('Font', [html`<button class="btn ed-font ${mx('font') ? 'mixed' : ''}" data-a="fontSheet" style="${mx('font') ? '' : 'font-family:' + FONTS[v.font]}">${mx('font') ? 'Mixed' : v.font}</button>`, html`<select class="sel iweight" data-c="edIn:style.weight" aria-label="Weight">${options(['Regular', 'Medium', 'Semibold', 'Bold'], d('weight', v.bold === true ? 'Bold' : 'Regular'))}</select>`]),
        row('Size', [num('style.size', mx('size') ? '' : v.size, { min: '8', max: '400', placeholder: mx('size') ? 'Mixed' : null, class: mx('size') ? 'num mixed' : null, 'aria-label': 'Size' }), key('A−', false, 'edBump:style.size,-4', 'Smaller'), key('A+', false, 'edBump:style.size,4', 'Bigger')]),
        row('Style', [key('B', v.bold === true, 'edToggle:style.bold', 'Bold (⌘B)', mx('bold')), key(html`<i>I</i>`, v.italic === true, 'edToggle:style.italic', 'Italic (⌘I)', mx('italic')), key(html`<u>U</u>`, v.underline === true, 'edToggle:style.underline', 'Underlined (⌘U)', mx('underline')), key(html`<s>S</s>`, v.strike === true, 'edToggle:style.strike', 'Struck through', mx('strike'))]),
        // Colour: the swatches, any colour, and last a swatch that is a gradient: it opens the gradient's panel and is ringed while a gradient is on
        rowp('Colour', [sw('style.color', mx('color') || grad ? null : v.color, false, mx('color') ? v.colors.slice(0, 2) : null), html`<button class="swt grad ${grad ? 'on' : ''} ${open('gradient') ? 'open' : ''}" data-a="ipop:gradient" aria-expanded="${open('gradient')}" title="Gradient…" style="${grad ? `background:linear-gradient(${grad === 'angle' ? d('gradAngle', 90) : 180}deg, ${v.color || '#fff'}, ${d('gradTo', '#000000')})` : ''}"></button>`],
          pop('gradient', 'Gradient', [prow('Kind', sel('style.gradKind', [['', 'None: one colour'], ['linear', 'Top to bottom'], ['angle', 'At an angle']], grad)), prow('Angle', [num('style.gradAngle', d('gradAngle', 90), { step: '15', disabled: grad !== 'angle' }), html`<span class="sub">degrees</span>`]), prow('To', html`<span class="iswatches ${grad ? '' : 'off'}">${sw('style.gradTo', d('gradTo', '#000000'), false)}</span>`)])),
        w ? scope('The whole box', '') : '',
        row('Align', [['left', 'center', 'right'].map(a => key(I[a], s.align === a, `edSet:style.align,${a}`, a)), html`<i class="rule"></i>`, ['top', 'middle', 'bottom'].map(a => key(I[a], s.valign === a, `edSet:style.valign,${a}`, a))]),
        rowp('Effects', [split('Outline', !!s.stroke, 'style.stroke', 'outline', 'Outline: width and colour', false), split('Shadow', !!s.shadow, 'style.shadow', 'shadow', 'Shadow: angle, offset, blur, opacity and colour', false)],
          [pop('outline', 'Outline', [prow('Width', [num('style.strokeWidth', d('strokeWidth', 2), { min: '0', max: '20', step: '0.5' }), html`<span class="sub">points</span>`]), prow('Colour', html`<span class="iswatches">${sw('style.strokeColor', d('strokeColor', '#000000'), false)}</span>`), s.stroke ? '' : html`<p class="ipop-n">Outline is off. Its look is kept for when it is on.</p>`]),
           pop('shadow', 'Shadow', [prow('Throw', html`${mini('Angle', 'style.shadowAngle', s.shadowAngle, { step: '15' })}${mini('Offset', 'style.shadowOffset', s.shadowOffset, { min: '0' })}${mini('Blur', 'style.shadowBlur', s.shadowBlur, { min: '0' })}`), prow('Opacity', html`<input type="range" min="0" max="1" step="0.05" value="${d('shadowOpacity', .3)}" data-c="edIn:style.shadowOpacity" aria-label="Shadow opacity" style="flex:1"><span class="ipct">${Math.round(d('shadowOpacity', .3) * 100)}%</span>`), prow('Colour', html`<span class="iswatches">${sw('style.shadowColor', d('shadowColor', '#000000'), false)}</span>`), s.shadow ? '' : html`<p class="ipop-n">Shadow is off. Its look is kept for when it is on.</p>`])]),
        rowp('Spacing', [mini('Letters', 'style.spacing', s.spacing, { step: '1' }), mini('Lines', 'style.lineHeight', s.lineHeight, { step: '0.05', min: '0.8', max: '3' }), html`<span class="sp"></span>`, more('spacing', 'Margins and more spacing', marg.some(Boolean) || !!d('paraSpace', 0) || !!d('baseline', 0))],
          pop('spacing', 'Margins and spacing', [prow('Margins', html`<div class="num4">${['Left', 'Top', 'Right', 'Bottom'].map((n, i) => html`<label>${n}${num('style.margin' + 'LTRB'[i], marg[i], { min: '0', max: '300', step: '10' })}</label>`)}</div>`), prow('Spacing', html`${mini('Paragraph', 'style.paraSpace', d('paraSpace', 0), { min: '0', step: '2' })}${mini('Baseline', 'style.baseline', d('baseline', 0), { step: '1' })}`), html`<div class="ipop-f"><button class="btn" data-a="edSpacingReset">Reset Spacing</button></div>`], true)),
        row('Fitting', sel('style.scaling', ['None', 'Text down', 'Text up', 'Text up or down', 'Box up or down'], s.scaling)),
        rowp('Words', [sel('style.caps', [['none', 'As typed'], ['upper', 'ALL CAPITALS'], ['lower', 'all small'], ['title', 'Each Word'], ['titlecase', 'Like a Title']], s.caps), more('lines', 'Lines: breaks, bullets, scrolling, what the colour behind covers', (s.bullets && s.bullets !== 'none') || (s.scroll && s.scroll !== 'none') || d('breaks', 'none') !== 'none' || d('covers', 'lines') !== 'lines')],
          pop('lines', 'Lines', [prow('Breaks', sel('style.breaks', [['none', 'As typed'], ['join', 'Run together'], ['slash', 'Run together, with / between lines'], ['word', 'A word on each line'], ['letter', 'A letter on each line']], d('breaks', 'none'))), prow('Bullets', sel('style.bullets', [['none', 'Plain'], ['bullets', 'Bullets'], ['numbers', 'Numbers']], s.bullets)), prow('Scroll', sel('style.scroll', [['none', 'Still'], ['left', 'Scrolls left'], ['right', 'Scrolls right'], ['up', 'Scrolls up'], ['down', 'Scrolls down']], s.scroll)), prow('Behind', sel('style.covers', [['lines', 'Covers the lines only'], ['box', 'Covers the whole box']], d('covers', 'lines')))], true)),
        // one place for a text box's background (the owner, 28 November: "b"): its colour here, and its gradient from the last swatch
        rowp('Behind', html`<span class="ifill">${sw('style.bg', s.bg, true)}<button class="swt grad ${o.gradient ? 'on' : ''} ${open('boxgrad') ? 'open' : ''}" data-a="ipop:boxgrad" aria-expanded="${open('boxgrad')}" title="Gradient${o.gradient ? ' (on)' : ''}"></button></span>`,
          pop('boxgrad', 'Gradient', [prow('Kind', html`<select class="sel" data-c="edIn:gradient.kind">${options([['', 'None'], ['linear', 'Linear'], ['radial', 'Radial']], o.gradient ? o.gradient.kind : '')}</select>`), o.gradient && o.gradient.kind === 'linear' ? prow('Angle', [num('gradient.angle', o.gradient.angle, { step: '15' }), html`<span class="sub">degrees</span>`]) : '', o.gradient ? prow('To', sw('gradient.to', o.gradient.to)) : ''], true)),
        row('Shows', html`<select class="sel" data-c="edIn:linked">${options([['', 'Its own words'], ...Object.entries(LINKS)], o.linked || '')}</select>${o.linked === 'timer' ? html`<select class="sel" data-c="edIn:timer">${options(DOC.timers.map(x => x.name), o.timer)}</select>` : ''}`),
        t.type === 'template' ? row('Holds', html`<select class="sel" data-c="edIn:role">${options(['main', 'translation', 'verse1', 'ref1', 'verse2', 'ref2'], o.role || 'main')}</select>`) : '',
        html`<div class="ctl istyle"><button class="btn" data-a="edStyle:copy">Copy Style</button><button class="btn" data-a="edStyle:paste">Paste Style</button><span class="sp"></span><button class="btn sq imore" data-a="menu:edStyleMore" title="More: back to the theme, clear word styles">⋯</button></div>`];
    } else
    body = [scope(w ? 'Selected words' : eff.length > 1 ? `${eff.length} boxes` : 'The whole box', w ? `“${quote}”` : eff.length > 1 || o.linked ? '' : 'Select words in it to change only them'),
      row('Font', html`<button class="btn ed-font ${mx('font') ? 'mixed' : ''}" data-a="fontSheet" style="${mx('font') ? '' : 'font-family:' + FONTS[v.font]}">${mx('font') ? 'Mixed' : v.font}</button>`),
      row('Size', [num('style.size', mx('size') ? '' : v.size, { min: '8', max: '400', placeholder: mx('size') ? 'Mixed' : null, class: mx('size') ? 'num mixed' : null, 'aria-label': 'Size' }), key('A−', false, 'edBump:style.size,-4', 'Smaller'), key('A+', false, 'edBump:style.size,4', 'Bigger')]),
      row('Style', [key('B', v.bold === true, 'edToggle:style.bold', 'Bold (⌘B)', mx('bold')), key(html`<i>I</i>`, v.italic === true, 'edToggle:style.italic', 'Italic (⌘I)', mx('italic')), key(html`<u>U</u>`, v.underline === true, 'edToggle:style.underline', 'Underlined (⌘U)', mx('underline')), key(html`<s>S</s>`, v.strike === true, 'edToggle:style.strike', 'Struck through', mx('strike'))]),
      row('Colour', sw('style.color', mx('color') ? null : v.color, false, mx('color') ? v.colors.slice(0, 2) : null)),
      w ? scope('The whole box', '') : '',
      row('Align', [['left', 'center', 'right'].map(a => key(I[a], s.align === a, `edSet:style.align,${a}`, a)), html`<i class="rule"></i>`, ['top', 'middle', 'bottom'].map(a => key(I[a], s.valign === a, `edSet:style.valign,${a}`, a))]),
      row('Effects', html`<button class="btn ${s.stroke ? 'onkey' : ''}" data-a="edToggle:style.stroke">Outline</button><button class="btn ${s.shadow ? 'onkey' : ''}" data-a="edToggle:style.shadow">Shadow</button>`),
      // the row stays when Shadow is off, greyed, so nothing under it jumps (the owner's rule: nothing moves on a click)
      row('Shadow', html`<span class="ed-shrow ${s.shadow ? '' : 'off'}" title="${s.shadow ? '' : 'Shadow is off'}"><label class="ed-mini">Angle${num('style.shadowAngle', s.shadowAngle, { step: '15', disabled: !s.shadow })}</label><label class="ed-mini">Offset${num('style.shadowOffset', s.shadowOffset, { min: '0', disabled: !s.shadow })}</label><label class="ed-mini">Blur${num('style.shadowBlur', s.shadowBlur, { min: '0', disabled: !s.shadow })}</label></span>`),
      row('Margins', [num('style.margin', s.margin, { min: '0', max: '300', step: '10' }), html`<span class="sub">inside the box</span>`]),
      row('Spacing', html`<label class="ed-mini">Letters${num('style.spacing', s.spacing, { step: '1' })}</label><label class="ed-mini">Lines${num('style.lineHeight', s.lineHeight, { step: '0.05', min: '0.8', max: '3' })}</label>`),
      row('Capitals', sel('style.caps', [['none', 'As typed'], ['upper', 'ALL CAPITALS'], ['lower', 'all small'], ['title', 'Each Word']], s.caps)),
      row('Fitting', sel('style.scaling', ['None', 'Text down', 'Text up', 'Text up or down', 'Box up or down'], s.scaling)),
      row('Lines', [sel('style.bullets', [['none', 'Plain'], ['bullets', 'Bullets'], ['numbers', 'Numbers']], s.bullets), sel('style.scroll', [['none', 'Still'], ['left', 'Scrolls left'], ['right', 'Scrolls right'], ['up', 'Scrolls up'], ['down', 'Scrolls down']], s.scroll)]),
      row('Behind', sw('style.bg', s.bg, true)),
      row('Shows', html`<select class="sel" data-c="edIn:linked">${options([['', 'Its own words'], ...Object.entries(LINKS)], o.linked || '')}</select>${o.linked === 'timer' ? html`<select class="sel" data-c="edIn:timer">${options(DOC.timers.map(x => x.name), o.timer)}</select>` : ''}`),
      t.type === 'template' ? row('Holds', html`<select class="sel" data-c="edIn:role">${options([['', 'Nothing (just text)'], 'main', 'translation', 'verse1', 'ref1', 'verse2', 'ref2'], o.role || '')}</select>`) : '',
      html`<div class="ctl"><button class="btn" data-a="edStyle:copy">Copy style</button><button class="btn" data-a="edStyle:paste">Paste style</button>${t.type === 'slide' && o.role ? html`<button class="btn" data-a="edStyle:theme" title="Let the theme decide the box’s look and place again; words styled in it keep their own">Back to theme</button>` : ''}${o.spans && o.spans.length && !o.linked ? html`<button class="btn" data-a="edStyle:plain" title="Every word takes the box’s look again">Clear word styles</button>` : ''}</div>`];
  } else if (state.itab === 'Box') { const f = o.frame, g = o.gradient, st = o.stroke || { w: 0, color: '#ffffff' }, kinds = [...new Set(eff.map(e => e.kind))], words = kinds.every(k => k === 'text');
    const what = { text: 'text box', shape: 'shape', image: 'picture', video: 'video', web: 'web page', ndi: 'NDI source', screen: 'screen picture' };
    body = [eff.length > 1 ? html`<div class="iscope"><span class="cap">${eff.length} objects</span><span class="sub">${kinds.map(k => what[k] || k).join(', ')}</span></div>` : '',
      row('Place', html`<div class="num4">${['x', 'y', 'w', 'h'].map(p => html`<label>${p.toUpperCase()}${num('frame.' + p, Math.round(f[p]))}</label>`)}</div>`),
      row('Arrange', [['left', 'center', 'right', 'top', 'middle', 'bottom'].map(a => key(I[a], false, `edAlign:${a}`, `Align ${a}${eff.length > 1 ? '' : ' on the slide'}`)), eff.length > 2 ? html`<button class="btn" data-a="edAlign:spreadh">Spread ↔</button><button class="btn" data-a="edAlign:spreadv">Spread ↕</button>` : '']),
      row('Rotate', [num('rotation', o.rotation || 0, { step: '5', min: '-180', max: '180' }), html`<span class="sub">degrees</span>`]),
      row('Opacity', html`<input type="range" min="0" max="1" step="0.05" value="${o.opacity == null ? 1 : o.opacity}" data-c="edIn:opacity" aria-label="Opacity" style="flex:1">`),
      words ? [row('Fill', sw('fill', o.fill, true)), row('Gradient', html`<select class="sel" data-c="edIn:gradient.kind">${options([['', 'None'], ['linear', 'Linear'], ['radial', 'Radial']], g ? g.kind : '')}</select>${g && g.kind === 'linear' ? num('gradient.angle', g.angle, { step: '15' }) : ''}`), g ? row('To', sw('gradient.to', g.to)) : ''] : '',
      kinds.includes('shape') ? '' : row('Outline', [num('stroke.w', st.w, { min: '0', max: '60' }), SWATCHES.slice(0, 5).map(c => html`<button class="swt ${st.color === c ? 'on' : ''}" style="background:${c}" data-a="edSet:stroke.color,${c}"></button>`)]),
      row('Effects', html`<button class="btn ${o.shadow ? 'onkey' : ''}" data-a="edToggle:shadow">Shadow</button><button class="btn ${o.flipH ? 'onkey' : ''}" data-a="edToggle:flipH">Flip ↔</button><button class="btn ${o.flipV ? 'onkey' : ''}" data-a="edToggle:flipV">Flip ↕</button>`),
      row('Order', html`<button class="btn" data-a="edObj:front">Forward</button><button class="btn" data-a="edObj:back">Back</button>`),
      row('Object', html`<button class="btn" data-a="edObj:rename">Rename</button><button class="btn" data-a="edObj:dup">Duplicate</button><button class="btn" data-a="edObj:del">Delete</button>`)];
    // The Box tab, redrawn to the Text tab's pattern (28 November; ?boxold=1 shows the rows above for comparison): what is set
    // once opens from a key on its row as a small panel over the rows; no row moves; the two flips sit with Rotate; Opacity
    // reads its number; Outline is no longer a row of its own; a text box's fill and gradient are on the Text tab only.
    if (state.boxNew !== false) { const open = n => state.ipop === n, pct = Math.round((o.opacity == null ? 1 : o.opacity) * 100), media = kinds.some(k => k !== 'text' && k !== 'shape');
      const more = (n, title, set) => html`<button class="btn sq imore ${open(n) ? 'onkey' : ''} ${set ? 'set' : ''}" data-a="ipop:${n}" aria-expanded="${open(n)}" title="${title}${set ? ' (changed)' : ''}">⋯</button>`;
      const pop = (n, title, rows, up) => open(n) ? html`<div class="ipop ${up ? 'up' : ''}" role="group" aria-label="${title}"><div class="ipop-h"><span class="cap">${title}</span><button class="iconbtn" data-a="ipop:${n}" aria-label="Close">${I.x}</button></div>${rows}</div>` : '';
      const prow = (label, ctl) => html`<div class="irow"><span class="cap">${label}</span><div class="ctl">${ctl}</div></div>`;
      const rowp = (label, ctl, p) => html`<div class="irow ${p ? 'haspop' : ''}"><span class="cap">${label}</span><div class="ctl">${ctl}</div>${p || ''}</div>`;
      body = [eff.length > 1 ? html`<div class="iscope"><span class="cap">${eff.length} objects</span><span class="sub">${kinds.map(k => what[k] || k).join(', ')}</span></div>` : '',
        row('Place', html`<div class="num4">${['x', 'y', 'w', 'h'].map(p => html`<label>${p.toUpperCase()}${num('frame.' + p, Math.round(f[p]))}</label>`)}</div>`),
        row('Align', [['left', 'center', 'right', 'top', 'middle', 'bottom'].map(a => key(I[a], false, `edAlign:${a}`, `Align ${a}${eff.length > 1 ? '' : ' on the slide'}`)), eff.length > 2 ? html`<button class="btn" data-a="edAlign:spreadh">Spread ↔</button><button class="btn" data-a="edAlign:spreadv">Spread ↕</button>` : '']),
        row('Rotate', [num('rotation', o.rotation || 0, { step: '5', min: '-180', max: '180' }), html`<span class="sub ideg">°</span>`, key('↔', !!o.flipH, 'edToggle:flipH', 'Flip left to right'), key('↕', !!o.flipV, 'edToggle:flipV', 'Flip top to bottom')]),
        row('Opacity', [html`<input type="range" min="0" max="1" step="0.05" value="${o.opacity == null ? 1 : o.opacity}" data-c="edIn:opacity" aria-label="Opacity" style="flex:1">`, html`<span class="iread mono">${pct}%</span>`]),
        rowp('Effects', [kinds.includes('shape') ? '' : html`<span class="isplit"><button class="btn ${st.w > 0 ? 'onkey' : ''}" data-a="edBump:stroke.w,${st.w > 0 ? -st.w : 4}">Outline</button>${more('boxoutline', 'Outline', st.w > 0)}</span>`, html`<button class="btn ${o.shadow ? 'onkey' : ''}" data-a="edToggle:shadow">Shadow</button>`],
          pop('boxoutline', 'Outline', [prow('Width', [num('stroke.w', st.w, { min: '0', max: '60' }), html`<span class="sub">points</span>`]), prow('Colour', SWATCHES.slice(0, 9).map(c => html`<button class="swt ${st.color === c ? 'on' : ''}" style="background:${c}" data-a="edSet:stroke.color,${c}"></button>`))])),
        row('Order', html`<button class="btn" data-a="edObj:front">Forward</button><button class="btn" data-a="edObj:back">Back</button>`),
        row('Object', html`<button class="btn" data-a="edObj:rename">Rename</button><button class="btn" data-a="edObj:dup">Duplicate</button><button class="btn" data-a="edObj:del">Delete</button>`)]; }
  } else if (state.itab !== 'Animation') { const g = o.gradient, st = o.stroke || { w: 0, color: '#ffffff' }, m = (o.kind === 'image' || o.kind === 'video') && mediaById(o.media);      // the object's own tab
    body = o.kind === 'shape' ? [row('Shape', sel('shape', Object.entries(SHAPES), o.shape)), row('Fill', sw('fill', o.fill, true)), row('Gradient', html`<select class="sel" data-c="edIn:gradient.kind">${options([['', 'None'], ['linear', 'Linear'], ['radial', 'Radial']], g ? g.kind : '')}</select>${g && g.kind === 'linear' ? num('gradient.angle', g.angle, { step: '15' }) : ''}`), g ? row('To', sw('gradient.to', g.to)) : '',
        row('Outline', [num('stroke.w', st.w, { min: '0', max: '60' }), SWATCHES.slice(0, 5).map(c => html`<button class="swt ${st.color === c ? 'on' : ''}" style="background:${c}" data-a="edSet:stroke.color,${c}"></button>`)])]
      : o.kind === 'image' || o.kind === 'video' ? [row('File', html`<span class="ed-file" title="${m ? m.name : ''}">${m ? m.name : 'Gone from the media bin'}</span>`), row('Fits', sel('scaling', ['Fit', 'Fill', 'Stretch'], o.scaling || 'Fill')),
        o.kind === 'video' ? html`<p class="ed-line">It plays from the start while the slide is on screen.</p>` : '']
      : o.kind === 'mirror' ? [html`<p class="ed-line ${mirrorSet().on ? '' : 'care'}">${!mirrorSet().on ? 'AirPlay is switched off. Switch it on in Settings › AirPlay.' : state.mirrorDevice ? `${state.mirrorDevice} is showing its screen. It shows here, live, while the slide is on screen.` : `Nobody is showing a screen yet. On the iPhone or iPad, open Control Center, tap Screen Mirroring and choose ${mirrorSet().name}.`}</p>`,
        row('Fits', sel('scaling', ['Fit', 'Fill', 'Stretch'], o.scaling || 'Fit'))]
      : o.kind === 'ndi' ? [row('Source', html`<select class="sel" data-c="edIn:source">${options([['', ndiState() === 'none' ? 'NDI isn’t installed' : ndiState() === 'found' && NDI_SOURCES.some(n => !n.own) ? 'Choose a source…' : 'Looking…'], ...(ndiState() === 'found' ? NDI_SOURCES.filter(n => !n.own).map(n => [n.id, `${n.name} · ${n.host}`]) : []), ...(o.source && !ndiHere(o.source) ? [[o.source, `${ndiSource(o.source) ? ndiSource(o.source).name : o.source} · not sending`]] : [])], o.source || '')}</select><button class="btn" data-a="ndiLook" title="Look for NDI sources again">Look again</button>`),
        html`<p class="ed-line ${o.source && !ndiHere(o.source) && ndiState() !== 'none' ? 'care' : ''}">${ndiLine(o)}</p>${ndiState() === 'none' ? html`<p class="ed-line"><button class="btn" data-a="ndiIn:open">Install NDI…</button></p>` : ''}`,
        row('Fits', sel('scaling', ['Fit', 'Fill', 'Stretch'], o.scaling || 'Fit')),
        row('Quality', html`${sel('quality', ['Full', 'Light'], o.quality || 'Full')}<span class="sub">Light takes the sender’s smaller picture</span>`),
        row('Sound', html`<select class="sel" data-c="edIn:sound" disabled>${options(['Off'], 'Off')}</select><span class="sub">Sound comes later</span>`)]      // as the app has it (de5bc10): no way yet to take NDI's sound
      : o.kind === 'web' ? [row('Address', html`<input class="field" data-c="edIn:url" placeholder="https://…" value="${o.url == null ? '' : o.url}">`),
        html`<p class="ed-line ${o.url && !/^https:\/\//.test(o.url) ? 'care' : ''}">${o.url && !/^https:\/\//.test(o.url) ? 'Only web pages whose address starts with https:// can be shown.' : 'The page shows, live, while the slide is on screen.'}</p>`]
      : o.kind === 'screen' ? [row('Shows', html`<select class="sel" data-c="edIn:source">${options([['main', 'Audience screens (main)'], ...DOC.screens.filter(x => x.kind === 'Audience').map(x => [x.id, x.name])], o.source)}</select>`), html`<p class="ed-line">A live picture of that screen, for the stage.</p>`]
      : '';
  } else { const b = { in: 'None', from: 'Left', when: 'With the slide', delay: 0, out: 'None', byPara: false, ...(o.build || {}) };
    body = [row('Comes on', [sel('build.in', ['None', 'Dissolve', 'Fly In', 'Zoom'], b.in), b.in === 'Fly In' ? sel('build.from', ['Left', 'Right', 'Top', 'Bottom'], b.from) : '']),
      row('When', sel('build.when', ['With the slide', 'On a click of Next'], b.when)), row('Delay', [num('build.delay', b.delay, { min: '0', max: '10', step: '0.5' }), html`<span class="sub">seconds</span>`]),
      row('Goes off', sel('build.out', ['None', 'Dissolve', 'Fly Out', 'Zoom'], b.out)),
      o.kind === 'text' ? row('Text', html`<button class="btn ${b.byPara ? 'onkey' : ''}" data-a="edToggle:build.byPara">By paragraph</button>`) : '',
      html`<div class="hint">Next sets a slide’s click builds going in order before it moves on; Previous takes them back. They play in the preview on the right when the slide goes up.</div>`];
    // The Animation tab, redrawn to the Text tab's pattern (28 November; ?animold=1 shows the rows above). The app's tab kept
    // every row in place and greyed more than half of them for a box with no builds. Here a box has two rows, how it comes on
    // and how it goes off, each with one line saying what will happen; the rest opens from ⋯ as a small panel over the rows.
    if (state.animNew !== false) { const open = n => state.ipop === n, isText = o.kind === 'text', B = { secs: 0.5, outSecs: 0.5, outDelay: 0, to: 'Left', ...b }, inOn = B.in !== 'None', outOn = B.out !== 'None';
      const more = (n, title, on) => html`<button class="btn sq imore ${open(n) ? 'onkey' : ''}" data-a="ipop:${n}" aria-expanded="${open(n)}" ${{ disabled: !on, title: on ? title : 'Choose an effect first' }}>⋯</button>`;
      const pop = (n, title, rows) => open(n) ? html`<div class="ipop" role="group" aria-label="${title}"><div class="ipop-h"><span class="cap">${title}</span><button class="iconbtn" data-a="ipop:${n}" aria-label="Close">${I.x}</button></div>${rows}</div>` : '';
      const prow = (label, ctl) => html`<div class="irow"><span class="cap">${label}</span><div class="ctl">${ctl}</div></div>`;
      const rowp = (label, ctl, p) => html`<div class="irow ${p ? 'haspop' : ''}"><span class="cap">${label}</span><div class="ctl">${ctl}</div>${p || ''}</div>`;
      const says = t => html`<div class="irow isay"><span class="cap"></span><div class="ctl sub">${t}</div></div>`, secs = n => `${n} second${+n === 1 ? '' : 's'}`;
      const inSays = !inOn ? 'Shows with the slide, at once.' : `${B.when === 'With the slide' ? 'With the slide' : 'On a click of Next'}${isText && B.byPara ? ', a paragraph at a time' : ''}, over ${secs(B.secs)}${+B.delay ? `, after ${secs(B.delay)}` : ''}.`;
      const outSays = !outOn ? 'Stays until the slide changes.' : `When Next is clicked, over ${secs(B.outSecs)}${+B.outDelay ? `, after ${secs(B.outDelay)}` : ''}.`;
      const eff = edEff(t), nameOf = x => (x.kind === 'text' ? String(x.text || '').split('\n')[0] : x.name) || x.name || 'A box', built = x => ({ in: 'None', when: 'With the slide', out: 'None', ...(x.build || {}) });
      const order = [...eff.filter(x => built(x).in !== 'None' && built(x).when !== 'With the slide').map(x => `${nameOf(x)}: ${built(x).in}`), ...eff.filter(x => built(x).out !== 'None').map(x => `${nameOf(x)}: ${built(x).out}`)];
      body = [rowp('Comes on', [sel('build.in', ['None', 'Dissolve', 'Fly In', 'Zoom'], B.in), more('animin', 'Comes on: when, how long, and from where', inOn)],
          pop('animin', 'Comes on', [B.in === 'Fly In' ? prow('From', sel('build.from', ['Left', 'Right', 'Top', 'Bottom'], B.from)) : '', prow('Starts', sel('build.when', ['With the slide', 'On a click of Next'], B.when)),
            prow('Lasts', [num('build.secs', B.secs, { min: '0', max: '10', step: '0.1' }), html`<span class="sub">seconds</span>`]), prow('Delay', [num('build.delay', B.delay, { min: '0', max: '30', step: '0.5' }), html`<span class="sub">seconds</span>`]),
            isText ? prow('Text', [html`<button class="btn ${B.byPara ? 'onkey' : ''}" data-a="edToggle:build.byPara">By paragraph</button>`]) : '',
            isText && B.byPara ? html`<p class="ipop-say sub">${B.when === 'With the slide' ? 'Each paragraph follows the last after its time in seconds.' : 'Each click shows the next paragraph.'}</p>` : ''])), says(inSays),
        rowp('Goes off', [sel('build.out', ['None', 'Dissolve', 'Fly Out', 'Zoom'], B.out), more('animout', 'Goes off: how long, and to where', outOn)],
          pop('animout', 'Goes off', [B.out === 'Fly Out' ? prow('To', sel('build.to', ['Left', 'Right', 'Top', 'Bottom'], B.to)) : '', prow('Lasts', [num('build.outSecs', B.outSecs, { min: '0', max: '10', step: '0.1' }), html`<span class="sub">seconds</span>`]),
            prow('Delay', [num('build.outDelay', B.outDelay, { min: '0', max: '30', step: '0.5' }), html`<span class="sub">seconds</span>`]), html`<p class="ipop-say sub">It leaves when Next is clicked.</p>`])), says(outSays),
        html`<div class="iorder"><span class="cap">Click order</span>${order.length ? html`<ol>${order.map(x => html`<li>${x}</li>`)}</ol>` : html`<p class="sub">No builds wait for a click. Next goes straight to the next slide.</p>`}</div>`]; }
  }
  // Slide notes live in one place, the foot of this column, whatever is picked (the owner, 27 November: 4A)
  put('tabbody', html`<div class="insp">${body}</div>${t.type === 'slide' ? html`<div class="insp-foot"><button class="btn quiet" data-a="edNotes" title="For the operator and the stage screen">Slide Notes</button></div>` : ''}`);
}
// The redrawn inspector's ⋯ panels: one open at a time; a click outside it or Esc closes it
A.ipop = ([n]) => { state.ipop = state.ipop === n ? null : n; render(); };
A.edSpacingReset = () => edApplyMany({ 'style.spacing': 0, 'style.lineHeight': 1.25, 'style.paraSpace': 0, 'style.baseline': 0, 'style.marginL': 0, 'style.marginT': 0, 'style.marginR': 0, 'style.marginB': 0, 'style.margin': 0 });
const edApplyMany = set => mutate(() => { const tt = edTarget(), eff = edEff(tt); edPicked(tt).forEach(o => { const e = eff.find(x => x.id === o.id); for (const [p, v] of Object.entries(set)) setProp(o, e, p, v); }); });
M.edStyleMore = () => { const t = edTarget(), o = edPicked(t)[0]; return [{ t: 'Back to the Theme', dim: !(t.type === 'slide' && o && o.role), f: () => A.edStyle(['theme']) }, { t: 'Clear Word Styles', dim: !(o && o.spans && o.spans.length && !o.linked), f: () => A.edStyle(['plain']) }]; };
document.addEventListener('pointerdown', e => { if (!state.ipop || !e.target.closest) return; if (e.target.closest('.ipop') || e.target.closest('[data-a^="ipop:"]')) return; state.ipop = null; render(); }, true);
document.addEventListener('keydown', e => { if (e.key === 'Escape' && state.ipop) { e.preventDefault(); e.stopImmediatePropagation(); state.ipop = null; render(); } }, true);
M.edGroupOf = () => { const s = edTarget().slide; return [{ head: 'This slide’s group' }, ...[...new Set([s.group, ...DOC.groups.map(g => g.name)].filter(Boolean))].map(g => ({ t: g, on: s.group === g, f: () => mutate(() => { edTarget().slide.group = g; }) }))]; };
A.edNotes = () => { const s = edTarget().slide; if (!s) return; openSheet({ title: 'Slide notes', body: html`<textarea class="field ed-notes" data-c="edSlide:notes" placeholder="For the operator and the stage screen">${s.notes}</textarea>`, buttons: [{ t: 'Done', primary: true }] }); };
A.itab = ([x]) => { state.itab = x; renderRight(); };
// One html piece, not a bare list: main.js's font search still draws #fontList from it as a string, through the bridge.
const fontNames = () => [DEF_FONT, ...Object.keys(FONTS).filter(n => n !== DEF_FONT).sort((a, b) => a.localeCompare(b))];      // the app's order: its own face first, then the computer's A–Z
const fontRows = f => { const names = fontNames().filter(n => n.toLowerCase().includes(f.toLowerCase()));
  return names.length ? html`${names.map(n => html`<button class="rowbtn" data-a="fontPick:${n}"><span class="t" style="font-family:${FONTS[n]};font-size:17px">${n}</span></button>`)}` : html`<p class="ui-p sub">No font by that name</p>`; };
A.fontSheet = () => openSheet({ title: 'Font', body: html`<input class="field" id="fontFind" data-i="fontFind" placeholder="Search fonts"><div class="ui-list" id="fontList">${fontRows('')}</div>`, buttons: [{ t: 'Cancel' }] });
A.fontPick = ([n]) => { closeSheet(); edApply('style.font', () => n); };
C.edSlide = (v, [prop]) => { if (prop === 'notes') { edTarget().slide.notes = v; return; } mutate(() => { const s = edTarget().slide; s[prop] = prop === 'advance' ? +v : v || (prop === 'template' ? null : ''); }); };
C.tplFor = v => mutate(() => { edTarget().tpl.for = v; });
A.thSet = ([prop, v]) => mutate(() => { edTarget().theme[prop] = v; });
C.thPicture = v => mutate(() => { edTarget().theme.picture = v || null; });
C.propClears = (v, [id]) => mutate(() => { byId(DOC.props, id).clears = +v; });
A.edStyle = ([what]) => {
  const t = edTarget(), e = edEff(t).find(x => state.sels.includes(x.id)); if (!e || e.kind !== 'text') return;
  if (what === 'copy') { state.clip = { type: 'style', style: clone(e.style) }; return toast('Text style copied'); }
  if (what === 'paste' && (!state.clip || state.clip.type !== 'style')) return refuse('Copy a style first');
  if (what === 'plain') { state.tsel = null; return mutate(() => edPicked(edTarget()).forEach(o => { delete o.spans; })); }
  mutate(() => edPicked(edTarget()).forEach(o => { if (what === 'theme') { delete o.style; delete o.frame; } else if (o.kind === 'text') o.style = { ...(o.style || {}), ...clone(state.clip.style) }; }));
};

/* ───────── typing in a text box: kept when the box loses focus ───────── */
// from, to: the words to pick again (after a style was set while typing); none: the caret at the end.
function startTyping(id, from, to) {
  const el = document.querySelector(`#canvas [data-tx="${CSS.escape(id)}"]`); if (!el) return;
  el.setAttribute('contenteditable', 'plaintext-only'); el.focus();
  const r = document.createRange();
  if (from == null) { r.selectNodeContents(el); r.collapse(false); }
  else { const x = typedPoint(el, from), y = typedPoint(el, to == null ? from : to); r.setStart(x[0], x[1]); r.setEnd(y[0], y[1]); }
  const s = getSelection(); s.removeAllRanges(); s.addRange(r);
}
document.addEventListener('focusout', e => {
  const el = e.target, id = el.dataset && el.dataset.tx; if (!id || !el.hasAttribute('contenteditable')) return;
  el.removeAttribute('contenteditable');
  if (drawing) return;      // taken away by a redraw: what was typed was kept just before it
  const keep = [e.relatedTarget, pointerEl].some(n => n && n.closest && n.closest('aside.right, #sheet, #menu'));      // to the inspector or its font list: the words stay picked
  if (!keep) state.tsel = null;
  if (!el.isConnected) return;
  if (el.dataset.cancel) { delete el.dataset.cancel; state.tsel = null; return render(); }      // Escape: back as it was
  const t = edTarget(), o = byId(t.holder.objects, id), ef = edEff(t).find(x => x.id === id); if (!o || !ef) return;
  const r = readTyped(el, ef.style), same = r.text === (o.text || '') && JSON.stringify(r.spans) === JSON.stringify(tidySpans(o.text || '', o.spans, ef.style));
  if (keep && state.tsel) {      // to the inspector with words selected: what was typed is kept (one Undo step) and only the slide is redrawn, with the
    // words highlighted, so the field or key being pressed stays where it is
    if (!same) { undoStack.push(JSON.stringify(DOC)); redoStack = []; foldTyped(el, t, edEff(t)); fixState(); if (state.liveEdit && edIsLive(t)) putUp(); }
    VIEWS[state.mode].centre(); fitAll($('canvas')); return;
  }
  if (same) { if (el.querySelector('.tsel')) render(); return; }
  fromField = pointerHeld && !!pointerEl && !el.contains(pointerEl);
  try { mutate(() => foldTyped(el, edTarget(), edEff(edTarget()))); } finally { fromField = false; }
});

/* ───────── picking, moving and resizing on the slide ───────── */
let drag = null;
document.addEventListener('pointerdown', e => {
  if ((state.mode !== 'edit' && state.mode !== 'themes') || state.reflow) return;
  const cv = e.target.closest && e.target.closest('#canvas'); if (!cv || e.target.isContentEditable) return;
  if (state.tsel && !typingEl()) { state.tsel = null; render(); }      // the words picked for the inspector are let go
  const hd = e.target.closest('[data-hd]'), ob = e.target.closest('[data-ob]');
  if (!ob) { if (state.sels.length) { state.sels = []; render(); } return; }
  const id = ob.dataset.ob, was = state.sels.length === 1 && state.sels[0] === id;
  if (e.shiftKey) { state.sels.includes(id) ? state.sels.splice(state.sels.indexOf(id), 1) : state.sels.push(id); render(); return; }
  if (!state.sels.includes(id)) { state.sels = [id]; const o0 = byId(edTarget().holder.objects, id); if (!['Box', 'Animation'].includes(state.itab)) state.itab = OWN_TAB[o0.kind] || 'Box'; render(); }
  const t = edTarget(), eff = edEff(t), moving = edPicked(t).filter(o => !o.locked); if (!moving.length) return;
  e.preventDefault();
  drag = { ids: moving.map(o => o.id), start: Object.fromEntries(moving.map(o => [o.id, { ...eff.find(x => x.id === o.id).frame }])), hd: hd ? hd.dataset.hd : '', x: e.clientX, y: e.clientY, k: 1920 / $('canvas').getBoundingClientRect().width, moved: false, was, id, before: JSON.stringify(DOC), now: {},
    linesX: [0, 960, 1920, ...eff.filter(x => !state.sels.includes(x.id) && !x.hidden).flatMap(x => [x.frame.x, x.frame.x + x.frame.w / 2, x.frame.x + x.frame.w])], linesY: [0, 540, 1080, ...eff.filter(x => !state.sels.includes(x.id) && !x.hidden).flatMap(x => [x.frame.y, x.frame.y + x.frame.h / 2, x.frame.y + x.frame.h])] };
});
document.addEventListener('pointermove', e => {
  if (!drag) return;
  let dx = (e.clientX - drag.x) * drag.k, dy = (e.clientY - drag.y) * drag.k;
  if (!drag.moved && Math.abs(dx) + Math.abs(dy) < 4 * drag.k) return;
  drag.moved = true;
  const snap = v => state.gridOn ? Math.round(v / 40) * 40 : Math.round(v);
  let gv = false, gh = false;
  for (const id of drag.ids) {
    let { x, y, w, h } = drag.start[id];
    if (!drag.hd) { x += dx; y += dy;
      if (drag.ids.length === 1 && !state.gridOn) {        // snap an edge or the middle to the slide's edges and middle, and to the other objects'
        const near = (edges, lines) => { let best = null; for (const [off] of edges) for (const l of lines) { const d = l - off; if (Math.abs(d) < 14 && (!best || Math.abs(d) < Math.abs(best.d))) best = { d, l }; } return best; };
        const sx = near([[x], [x + w / 2], [x + w]], drag.linesX), sy = near([[y], [y + h / 2], [y + h]], drag.linesY);
        if (sx) { x += sx.d; gv = sx.l; } if (sy) { y += sy.d; gh = sy.l; } } }
    else { if (drag.hd.includes('e')) w = Math.max(40, w + dx); if (drag.hd.includes('s')) h = Math.max(40, h + dy);
      if (drag.hd.includes('w')) { const nw = Math.max(40, w - dx); x += w - nw; w = nw; } if (drag.hd.includes('n')) { const nh = Math.max(40, h - dy); y += h - nh; h = nh; } }
    const f = { x: snap(x), y: snap(y), w: snap(w), h: snap(h) }; drag.now[id] = f;
    const el = document.querySelector(`#canvas [data-ob="${id}"]`);
    if (el) Object.assign(el.style, { left: f.x / 19.2 + '%', top: f.y / 10.8 + '%', width: f.w / 19.2 + '%', height: f.h / 10.8 + '%' });
  }
  const GV = document.querySelector('.guide.v'), GH = document.querySelector('.guide.h');
  GV.classList.toggle('show', gv !== false); GH.classList.toggle('show', gh !== false); if (gv !== false) GV.style.left = gv / 19.2 + '%'; if (gh !== false) GH.style.top = gh / 10.8 + '%';
});
document.addEventListener('pointerup', () => {
  if (!drag) return;
  const d = drag; drag = null;
  if (d.moved) { undoStack.push(d.before); redoStack = []; const obs = edTarget().holder.objects; for (const id of d.ids) if (d.now[id]) byId(obs, id).frame = d.now[id]; return afterChange(); }
  const o = byId(edTarget().holder.objects, d.id);
  if (d.was && o && o.kind === 'text' && !o.linked && !d.hd) startTyping(d.id);     // a second click on a picked text box types in it
});

// Adding a version to a theme: a name (one the other themes use, so the screens switch together, or a new one) and a start:
// copies of the theme's usual song templates, Bible template, or both, to change on the canvas.
A.versionNew = () => { const th = edTarget().theme, have = DOC.versions.filter(v => th.templates.some(tp => tp.version === v.id)), others = DOC.versions.filter(v => !have.includes(v));
  const songs = th.templates.filter(tp => !tp.version && (tp.for === 'songs' || tp.for === 'both')), bible = th.templates.filter(tp => !tp.version && tp.for === 'bible');
  openSheet({ title: `Add a version to “${th.name}”`, body: html`<p class="ui-p">A version is another set of templates for a moment in the service, such as the offering, communion or a kids’ segment. Switching to it by name changes every screen whose theme has a version of that name, each in its own way; the others stay as they are.</p>
    <label class="ui-f"><span>Name</span><input class="field" id="verName" list="verNames" placeholder="${others[0] ? others[0].name : 'Offering'}" value="${others[0] ? others[0].name : ''}"><datalist id="verNames">${others.map(v => html`<option value="${v.name}"></option>`)}</datalist></label>
    ${others.length ? html`<p class="ui-p sub">${others.map(v => `“${v.name}”`).join(', ')} ${others.length === 1 ? 'is' : 'are'} in another theme: use the same name so the screens switch together.</p>` : ''}
    <div class="ui-f"><span>Start from copies of</span><label class="ui-chk"><input type="checkbox" id="verSongs" ${{ checked: !!songs.length, disabled: !songs.length }}> The song templates${songs.length ? ` (${songs.map(x => x.name).join(', ')})` : ''}</label><label class="ui-chk"><input type="checkbox" id="verBible" ${{ disabled: !bible.length }}> The Bible template${bible.length ? ` (${bible[0].name})` : ''}</label></div>
    <p class="ui-p sub">A kind it has no template for (songs or Bible) keeps the usual look while the version is on.</p>`,
    buttons: [{ t: 'Cancel' }, { t: 'Add version', primary: true, f: () => { const name = $('verName').value.trim(); if (!name) { refuse('A version needs a name'); return false; }
      const pick = [...($('verSongs').checked ? songs : []), ...($('verBible').checked ? bible : [])]; if (!pick.length) { refuse('Copy at least one template to start from'); return false; }
      let made;
      mutate(() => { let v = DOC.versions.find(x => x.name.toLowerCase() === name.toLowerCase()); if (!v) { v = { id: newId('ver'), name }; DOC.versions.push(v); }
        if (th.templates.some(tp => tp.version === v.id)) return refuse(`“${th.name}” already has the ${v.name} version`);
        const copies = pick.map(tp => { const c = clone(tp); c.id = newId('tpl'); c.version = v.id; c.objects.forEach(o => { o.id = newId('o'); }); return c; }); th.templates.push(...copies); made = copies[0]; state.themeSel.tpl = made.id; state.themeSel.ver = v.id; });
 } }] }); };
M.themeVersion = ([vid]) => { const th = edTarget().theme, v = byId(DOC.versions, vid), tps = th.templates.filter(tp => tp.version === vid);
  const copyable = th.templates.filter(tp => !tp.version && !tps.some(x => x.for === tp.for && x.name === tp.name));
  return [{ head: `The ${v.name} version` },
    { t: 'Rename…', f: () => ask('Rename version', 'Name', v.name, nv => mutate(() => { v.name = nv; }), { note: 'The name is shared: every theme’s version of this name is renamed with it.' }) },
    { t: 'Add a Copy Of', sub: copyable.length ? copyable.map(tp => ({ t: `${tp.name} (${tp.for})`, f: () => mutate(() => { const c = clone(tp); c.id = newId('tpl'); c.version = vid; c.objects.forEach(o => { o.id = newId('o'); }); th.templates.push(c); state.themeSel.tpl = c.id; }) })) : [{ t: 'Every usual template is in it already', dim: true, f: () => {} }] },
    { sep: true }, { t: `Remove It From “${th.name}”`, f: () => undoable(`Remove the ${v.name} version from “${th.name}”?`, `Its ${tps.length} template${tps.length === 1 ? '' : 's'} go. Screens using this theme keep the usual look while ${v.name} is on.`, 'Remove', () => mutate(() => {
      th.templates = th.templates.filter(tp => tp.version !== vid); state.themeSel.ver = null; if (!themesWith(vid).length) { DOC.versions = DOC.versions.filter(x => x.id !== vid); if (state.version && state.version.id === vid) state.version = null; DOC.playlists.forEach(p => p.items.forEach(it => { if (it.version === vid) { delete it.version; delete it.versionKeep; } })); } state.themeSel.tpl = null; })) }]; };

// The action rows of Edit's left column, each acting on the picture picked
const moveIn = (list, item, d, all = list) => { const i = list.indexOf(item), o = list[i + d]; if (!o) return; const a = all.indexOf(item), b = all.indexOf(o); [all[a], all[b]] = [all[b], all[a]]; };
A.edTplOp = ([what]) => { const t = edTarget(), th = t.theme, ver = state.themeSel.ver || null, set = th.templates.filter(tp => (tp.version || null) === ver), tp = t.tpl;
  // a new template starts with the open one's main box and is used By hand, so it never takes over song slides by itself (as the app has it)
  if (what === 'add') return ask('New template', 'Name', '', v => mutate(() => { const main = tp && tp.objects.find(o => o.role === 'main'), n = { id: newId('tpl'), name: v, for: 'none', objects: [main ? { ...clone(main), id: newId('o') } : box('Main', 'main', { x: 120, y: 240, w: 1680, h: 600 }, { size: 96 }, 'The words of the song')] }; if (ver) n.version = ver; th.templates.push(n); state.themeSel.tpl = n.id; }), { placeholder: 'Title slide' });
  if (what === 'dup') return mutate(() => { const c = clone(tp); c.id = newId('tpl'); c.name += ' copy'; c.objects.forEach(o => { o.id = newId('o'); }); th.templates.splice(th.templates.indexOf(tp) + 1, 0, c); state.themeSel.tpl = c.id; });
  if (what === 'del') { if (!ver && set.length === 1) return refuse('A theme keeps at least one usual template');
    return undoable(`Delete “${tp.name}”?`, ver && set.length === 1 ? `It is the last template of the ${versionName(ver)} version here, so the version leaves this theme.` : 'Slides that used it take another of the theme’s templates.', 'Delete', () => mutate(() => {
      th.templates.splice(th.templates.indexOf(tp), 1); state.themeSel.tpl = null; if (ver && !th.templates.some(x => x.version === ver)) { state.themeSel.ver = null; if (!themesWith(ver).length) DOC.versions = DOC.versions.filter(x => x.id !== ver); } })); }
  mutate(() => moveIn(set, tp, what === 'up' ? -1 : 1, th.templates)); };
A.edPropOp = ([what]) => { const p = edTarget().prop, L = DOC.props;
  if (what === 'add') return A.propNew();
  if (!p) return;
  if (what === 'dup') return mutate(() => { const c = clone(p); c.id = newId('prop'); c.name += ' copy'; c.objects.forEach(o => { o.id = newId('o'); }); L.splice(L.indexOf(p) + 1, 0, c); state.edit.target = { type: 'prop', id: c.id }; });
  if (what === 'del') return undoable(`Delete “${p.name}”?`, 'It comes off the screens if it is showing.', 'Delete', () => mutate(() => { L.splice(L.indexOf(p), 1); state.propsOn = state.propsOn.filter(x => x !== p.id); state.edit.target = { type: 'prop', id: L.length ? L[0].id : null }; }));      // the last one gone: the empty Props list stays
  mutate(() => moveIn(L, p, what === 'up' ? -1 : 1)); };
A.edLayoutOp = ([what]) => { const l = edTarget().layout, L = DOC.stageLayouts;
  if (what === 'add') return A.layoutNew();
  if (what === 'dup') return mutate(() => { const c = clone(l); c.id = newId('lay'); c.name += ' copy'; c.objects.forEach(o => { o.id = newId('o'); }); L.splice(L.indexOf(l) + 1, 0, c); state.edit.target = { type: 'layout', id: c.id }; });
  if (what === 'del') { if (L.length === 1) return refuse('Keep at least one stage layout'); return undoable(`Delete “${l.name}”?`, 'Stage screens using it take the first layout.', 'Delete', () => mutate(() => { L.splice(L.indexOf(l), 1); DOC.screens.forEach(x => { if (x.layout === l.id) x.layout = L[0].id; }); state.edit.target = { type: 'layout', id: L[0].id }; })); }
  mutate(() => moveIn(L, l, what === 'up' ? -1 : 1)); };
