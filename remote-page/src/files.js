// Real files: song words, pictures, videos and audio chosen from this computer. They stay in the browser; nothing is uploaded.
'use strict';

function pickFiles(accept, done) {
  const inp = document.createElement('input'); inp.type = 'file'; inp.accept = accept; inp.multiple = true;
  inp.addEventListener('change', () => { if (inp.files.length) done([...inp.files]); });
  inp.click();
}
const natural = (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' });       // Slide2 before Slide10

/* ───────── song words from a text, lyric or ChordPro file ───────── */
const SECTION_RE = /^(verse|chorus|refrain|bridge|pre-?\s?chorus|intro|outro|ending|tag|interlude|куплет|запев|припев|приспів|мост|бридж|вступление|окончание)\s*(\d*)\s*[:.]?$/i;
const SECTION_EN = { refrain: 'Chorus', 'куплет': 'Verse', 'запев': 'Verse', 'припев': 'Chorus', 'приспів': 'Chorus', 'мост': 'Bridge', 'бридж': 'Bridge', 'вступление': 'Intro', 'окончание': 'Ending' };
function importSongText(fileName, raw) {
  const info = { artist: '', author: '', publisher: '', year: '', ccli: '' }; let title = '';
  const text = raw.replace(/^﻿/, '').replace(/\r\n?/g, '\n'), chordpro = /\{\s*(title|t|soc|start_of_chorus|comment|c|start_of_verse|sov)\b/i.test(text);
  const lines = []; let tab = false;
  for (let ln of text.split('\n')) {
    if (chordpro) {
      if (/^\s*#/.test(ln)) continue;
      const d = /^\s*\{\s*([a-z_]+)\s*:?\s*(.*?)\s*\}\s*$/i.exec(ln);
      if (d) { const k = d[1].toLowerCase(), v = d[2];
        if (k === 'title' || k === 't') title = v; else if (k === 'artist' || k === 'subtitle' || k === 'st') info.artist = v; else if (k === 'composer' || k === 'lyricist') info.author = v; else if (k === 'copyright') info.publisher = v; else if (k === 'year') info.year = v;
        else if (k === 'comment' || k === 'c') lines.push('', `[${v}]`); else if (/^(soc|start_of_chorus)$/.test(k)) lines.push('', `[${v || 'Chorus'}]`); else if (/^(sov|start_of_verse)$/.test(k)) lines.push('', `[${v || 'Verse'}]`); else if (/^(sob|start_of_bridge)$/.test(k)) lines.push('', `[${v || 'Bridge'}]`);
        else if (/^(eoc|eov|eob|end_of_)/.test(k)) lines.push(''); else if (/^(sot|start_of_tab)$/.test(k)) tab = true; else if (/^(eot|end_of_tab)$/.test(k)) tab = false;
        continue; }
      if (tab) continue;
      ln = ln.replace(/\[[^\]]*\]/g, '').replace(/\s{2,}/g, ' ');       // the chords are taken out
    }
    lines.push(ln.trimEnd());
  }
  const body = [];
  for (const ln of lines) { const t = ln.trim(); let m;      // the footer song services add
    if ((m = /^CCLI Song\s*#\s*(\d+)/i.exec(t))) { info.ccli = m[1]; continue; }
    if (/^CCLI Licen[cs]e\s*#/i.test(t) || /^For use solely with/i.test(t)) continue;       // a church's own licence number is never kept
    if ((m = /^©\s*(\d{4})?\s*(.*)$/.exec(t))) { info.year = m[1] || info.year; info.publisher = m[2] || info.publisher; continue; }
    if (/ \| /.test(t) && !SECTION_RE.test(t)) { info.author = t.replace(/ \| /g, ', '); continue; }
    body.push(ln);
  }
  while (body.length && !body[0].trim()) body.shift();
  const isHead = t => SECTION_RE.test(t.trim()) || /^\[.+\]$/.test(t.trim());
  if (!title && body.length > 1 && !body[1].trim() && !isHead(body[0])) title = body.shift().trim();
  if (!title) title = fileName.replace(/\.[^.]+$/, '');
  const drafts = []; let group = 'Verse 1', cur = null;
  for (const ln of body) { const t = ln.trim(), sq = /^\[(.+)\]$/.exec(t), m = SECTION_RE.exec(sq ? sq[1] : t);
    if (m) { const base = SECTION_EN[m[1].toLowerCase()] || m[1][0].toUpperCase() + m[1].slice(1).toLowerCase().replace(/^pre.*/i, 'Pre-chorus'); group = (base + ' ' + m[2]).trim(); if (base === 'Verse' && !m[2]) group = 'Verse 1'; cur = null; continue; }
    if (sq) { group = sq[1].trim(); cur = null; continue; }
    if (!t) { cur = null; continue; }
    if (!cur) { cur = { group, lines: [] }; drafts.push(cur); }
    cur.lines.push(t);
  }
  const made = song(title, []); made.info = info; made.slides = [];
  for (const d of drafts) { const n = Math.ceil(d.lines.length / 4), size = Math.ceil(d.lines.length / n);       // more than four lines are shared out evenly
    for (let i = 0; i < d.lines.length; i += size) made.slides.push(slide(d.group, d.lines.slice(i, i + size).join('\n'), '')); }
  if (!made.slides.length) made.slides.push(slide('Verse 1', '', ''));
  return made;
}
function addImportedSongs(list) {
  const have = DOC.songs, fresh = list.filter(s => !have.some(h => h.title === s.title && songText(h) === songText(s))), same = list.filter(s => !fresh.includes(s));      // a song already here word for word isn't added twice
  if (fresh.length) mutate(() => { fresh.forEach(s => { DOC.songs.push(s); if (state.src.type === 'lib' && state.src.id !== 'all') byId(DOC.libraries, state.src.id).songs.push(s.id); });
    if (state.src.type !== 'lib') state.src = { type: 'lib', id: 'all' };
    state.openSong = fresh[0].id; state.mode = 'show'; });
  importReport('Songs', fresh.map(s => ({ name: s.title, note: `${s.slides.length} slide${s.slides.length === 1 ? '' : 's'} · ${[...new Set(s.slides.map(x => x.group))].length} groups`, a: `openImported:${s.id}` })), same.map(s => ({ name: s.title, note: 'Already here, word for word' })));
}
// What an import did: what came in, and what was passed over and why.
function importReport(what, came, skipped) {
  const row = x => html`<div class="ui-row"><span class="t">${x.name}</span><span class="sub">${x.note}</span>${x.a ? html`<button class="btn sm" data-a="${x.a}">Open</button>` : ''}</div>`;
  openSheet({ title: `${what}: ${came.length} came in${skipped.length ? `, ${skipped.length} passed over` : ''}`, wide: true,
    body: came.length || skipped.length ? html`${came.length ? html`<span class="cap">Came in</span><div class="ui-list">${came.map(row)}</div>` : ''}${skipped.length ? html`<span class="cap" style="margin-top:8px">Passed over</span><div class="ui-list">${skipped.map(row)}</div>` : ''}` : html`<p class="ui-p">Nothing to bring in.</p>`,
    note: came.length ? 'Undo takes the whole import back' : '', buttons: [{ t: 'Done', primary: true }] });
}
A.openImported = ([id]) => { closeSheet(); state.mode = 'show'; state.src = { type: 'lib', id: 'all' }; state.openSong = id; render(); };

/* ───────── pictures and videos ───────── */
function mediaFromFile(f) {
  const url = URL.createObjectURL(f), video = f.type.startsWith('video/');
  const m = { id: newId('m'), name: f.name, url, real: true, scaling: 'Scale to Fill', bg: video ? 'linear-gradient(135deg, #24242b, #101014)' : `url("${url}") center / cover no-repeat #000` };
  if (video) { m.video = true; m.loop = true; m.length = 60; const v = document.createElement('video'); v.preload = 'metadata'; v.src = url; v.onloadedmetadata = () => { const real = mediaById(m.id); if (real && isFinite(v.duration)) { real.length = Math.max(1, Math.round(v.duration)); render(); } }; }
  return m;
}
function addMediaFiles(files) { const made = files.filter(f => /^(image|video)\//.test(f.type)).map(mediaFromFile); if (!made.length) return refuse('Choose pictures or videos'); mutate(() => { DOC.media.push(...made); if (state.mediaView) byId(DOC.mediaPlaylists, state.mediaView).items.push(...made.map(m => m.id)); });  }
function addPictureSlides(files) {
  const pics = files.filter(f => f.type.startsWith('image/')).sort(natural); if (!pics.length) return refuse('Choose pictures. A presentation or a PDF is turned into pictures by the app.');
  mutate(() => { const s = song(pics.length === 1 ? pics[0].name.replace(/\.[^.]+$/, '') : 'Imported slides', []);
    s.slides = pics.map((f, n) => { const m = { ...mediaFromFile(f), deck: true }; m.bg = `url("${m.url}") center / contain no-repeat #fff`; DOC.media.push(m); return slide('', '', '', { label: `Page ${n + 1}`, objects: [obj('image', f.name, { media: m.id, frame: { x: 0, y: 0, w: 1920, h: 1080 } })] }); });
    DOC.songs.push(s); state.src = { type: 'lib', id: 'all' }; state.openSong = s.id; state.mode = 'show'; });
  importReport('Pictures', pics.map((p, n) => ({ name: p.name, note: `Slide ${n + 1}` })), files.filter(p => !p.type.startsWith('image/')).map(p => ({ name: p.name, note: 'Not a picture' })));
}

/* ───────── audio: a real file plays; the sample tracks are silent ───────── */
const audioEl = new Audio();
audioEl.addEventListener('ended', () => { const a = state.audio, pl = audioPl(); if (pl) audioEnded(a, pl); else a.playing = false; syncAudio(); render(); });
function syncAudio() {
  const a = state.audio, pl = audioPl(), tr = pl && pl.tracks[a.track], real = tr && tr.url;
  if (!real || !a.playing) { if (!audioEl.paused) audioEl.pause(); if (!real) audioEl.removeAttribute('src'); return; }
  if (audioEl.dataset.url !== tr.url) { audioEl.dataset.url = tr.url; audioEl.src = tr.url; audioEl.currentTime = a.pos || 0; }
  audioEl.volume = a.muted ? 0 : a.volume / 100;
  if (Math.abs(audioEl.currentTime - a.pos) > 1.5) audioEl.currentTime = a.pos;
  if (audioEl.paused) audioEl.play().catch(() => {});
}
function addAudioFiles(files) {
  const made = files.filter(f => f.type.startsWith('audio/')).map(f => ({ name: f.name.replace(/\.[^.]+$/, ''), url: URL.createObjectURL(f), length: 180 })); if (!made.length) return refuse('Choose audio files');
  made.forEach(t => { const el = new Audio(); el.preload = 'metadata'; el.src = t.url; el.onloadedmetadata = () => { const real = DOC.audio.flatMap(p => p.tracks).find(x => x.url === t.url); if (real && isFinite(el.duration)) { real.length = Math.round(el.duration); render(); } }; });
  mutate(() => { audioPl().tracks.push(...made); }); toast(`${made.length} track${made.length > 1 ? 's' : ''} added`);
}
