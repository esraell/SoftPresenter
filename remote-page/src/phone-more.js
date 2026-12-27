// The phone's More: the screens, the saved messages and the timers stand open, as they are what a service needs; the other parts open
// from their rows below. What of it is on the screens says so where it stands, with its own Clear, and the key More counts it.
// A Clear there takes only its own: `clear:messages` takes the stage's message and the screens' together.
const phMoreUp = () => (state.message ? 1 : 0) + (state.stageMsg ? 1 : 0) + (state.propsOn || []).length;
function phMoreCount() {
  const key = document.querySelector('.ph-nav [data-a="phTab:live"]'); if (!key) return; const n = phLinesHere() ? phMoreUp() : 0; if (key.dataset.n === String(n)) return; key.dataset.n = String(n);
  put(key, html`<span>More</span>${n ? html`<small><span class="rm-content">${n}</span> <span>on screen</span></small>` : ''}`);
}
function phMoreDraw() {
  const rest = $('phLiveRest'); if (!rest || !phLinesHere()) return;
  let box = $('pnMore'); if (!box) { box = document.createElement('div'); box.id = 'pnMore'; box.className = 'pn-more'; rest.prepend(box); }
  // A row that opens says in words what of it is on the screens, beside its lamp
  for (const [k, n] of [['props', (state.propsOn || []).length], ['audio', layerOn('audio') ? -1 : 0]]) { const key = document.querySelector(`#phRow-${k} .ph-open`); if (!key) continue;
    let w = key.querySelector('.pn-onw'); if (!w) { w = document.createElement('span'); w.className = 'pn-onw'; key.append(w); }
    if (w.dataset.n !== String(n)) { w.dataset.n = String(n); put(w, n ? html`${n > 0 ? html`<span class="rm-content">${n}</span> ` : ''}<span>on</span>` : ''); } }
  const saved = DOC.messages.filter(m => !m.quick), typed = state.message && !saved.some(m => m.id === state.message) ? (byId(DOC.messages, state.message) || { text: '' }).text : null, sig = JSON.stringify([!!state.audience, !!state.stage, typed, state.stageMsg, saved.map(m => [m.id, m.name, m.text, state.message === m.id]), DOC.timers.map(t => [t.id, t.name, !!t.run])]);
  if (box.dataset.sig !== sig) { box.dataset.sig = sig; put(box, html`<div class="pn-head"><span class="cap">Screens</span></div>
    ${[['audience', 'Audience'], ['stage', 'Stage']].map(([k, nm]) => html`<div class="pn-row"><span class="pn-rt"><b>${nm}</b><span class="${state[k] ? 'pn-ok' : ''}">${state[k] ? 'On' : 'Off'}</span></span><button class="pn-key" data-a="out:${k}">${state[k] ? 'Turn Off' : 'Turn On'}</button></div>`)}
    <div class="pn-head"><span class="cap">Messages</span><button data-a="phSec:Messages"><span>All messages</span>${I.next}</button></div>
    ${typed !== null ? html`<div class="pn-row on"><span class="pn-rt"><b class="rm-content">${typed}</b><em>On screen</em></span><button class="pn-key" data-a="messageQuick:clear">Clear</button></div>` : ''}
    ${state.stageMsg ? html`<div class="pn-row on"><span class="pn-rt"><b class="rm-content">${typeof state.stageMsg === 'string' ? state.stageMsg : ''}</b><span>Stage</span></span><button class="pn-key" data-a="stageMsg:clear">Clear</button></div>` : ''}
    ${saved.map(m => html`<div class="pn-row ${state.message === m.id ? 'on' : ''}"><span class="pn-rt"><b class="rm-content">${m.name}</b>${state.message === m.id ? html`<em>On screen</em>` : html`<span class="rm-content">${m.text}</span>`}</span><button class="pn-key" data-a="message:${m.id}">${state.message === m.id ? 'Clear' : 'Show'}</button></div>`)}
    <button class="ph-row-key" data-a="phMsgType"><span>Type a message for the screens</span>${I.next}</button>
    <div class="pn-head"><span class="cap">Timers</span><button data-a="phSec:Timers"><span>All timers</span>${I.next}</button></div>
    ${DOC.timers.length ? DOC.timers.map(t => html`<div class="pn-row ${t.run ? 'run' : ''}"><span class="pn-rt"><b class="rm-content">${t.name}</b><span class="pn-time mono" data-t="${t.id}">${fmt(t.left)}</span></span><button class="pn-key" data-a="timer:reset,${t.id}">Reset</button><button class="pn-key pn-go" data-a="timer:run,${t.id}">${t.run ? 'Stop' : 'Start'}</button></div>`) : html`<p class="ph-empty">No timers yet</p>`}`); }
  phMoreTimes();
}
// The timers' readouts, as they run
function phMoreTimes() { for (const el of document.querySelectorAll('#pnMore .pn-time')) { const t = byId(DOC.timers, el.dataset.t), s = t ? fmt(t.left) : ''; if (el.textContent !== s) el.textContent = s; } }
setInterval(() => { if (document.hidden) return; phFilmTimes(); if (!$('pnMore') || !$('pnMore').getClientRects().length) return; if (typeof REMOTE === 'object' && REMOTE.on && typeof remoteTimes === 'function') remoteTimes(); phMoreTimes(); }, 500);
// The typed message: its page opens with the box ready to type in
A.phMsgType = () => { A.phSec(['Messages']); const f = $('quickMsg'); if (f) f.focus(); };

// The phone's Media: over the pictures, the announcements (each media playlist made for them, with Start, and Stop while it runs)
// and the one key that adds pictures or videos from this phone.
function phMediaDraw() {
  const media = $('media'); if (!media || !document.body.classList.contains('pn')) return;
  if (!phLinesHere()) { for (const id of ['pnMedia', 'pnFilm']) { const old = $(id); if (old) old.remove(); } return; }      /* the wide page has no such box: it would stand between the foot and the pictures, whose look goes by their being neighbours */
  let film = $('pnFilm'); if (!film) { film = document.createElement('div'); film.id = 'pnFilm'; film.className = 'pn-film'; film.dataset.film = ''; media.before(film); }
  let box = $('pnMedia'); if (!box) { box = document.createElement('div'); box.id = 'pnMedia'; box.className = 'pn-media'; film.before(box); }
  phFilmDraw();
  const on = layerOn('announcements'), name = on ? annName() : '', lists = DOC.mediaPlaylists.filter(p => p.announce), runs = p => on && (lists.length === 1 || name === p.name || name.startsWith(p.name + ' ('));      // the app names what runs "List (picture)"
  const mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView), sig = JSON.stringify([lists.map(p => [p.id, p.name, runs(p)]), on, mv && mv.name, !!state.ndiMedia]); if (box.dataset.sig === sig) return; box.dataset.sig = sig;
  put(box, html`${lists.map(p => html`<div class="pn-row ${runs(p) ? 'on' : ''}"><span class="pn-rt"><b>Announcements</b>${p.name === 'Announcements' ? '' : html`<span class="rm-content">${p.name}</span>`}</span><button class="pn-key" data-a="${runs(p) ? 'clear:announcements' : 'playMp:' + p.id}">${runs(p) ? 'Stop' : 'Start'}</button></div>`)}
    <div class="pn-mhead"><b class="${mv ? 'rm-content' : ''}">${mv ? mv.name : 'All Media'}</b><button class="pn-key" data-a="menu:mediaSrc" aria-haspopup="menu">Change</button><button class="pn-key" data-a="addMedia">Add</button></div>`);
}
addEventListener('resize', () => phMediaDraw());      /* a window made wide or narrow: the box goes or comes */
// Add Video Input, a rare act, is the last row of the chooser beside the Add key
{ const src0 = M.mediaSrc; M.mediaSrc = () => { const all = src0(); return phLinesHere() && state.ndiMedia ? [...all, { sep: true }, { t: 'Add Video Input', f: () => A.addInput([]) }] : all; }; }

// The film or camera that is on, with its keys in words: in Media, and on its own page in Service. What takes it off is Clear, at the top.
function phFilm() {
  const box = typeof REMOTE === 'object' && REMOTE.on && atBox();      /* a Room box has no computer to set how loud it plays: here is the one place */
  const r = rowVideo(); if (r) return { ref: r.m.id, name: mediaLabel(r.m), key: r.key, video: true, playing: !!r.v.playing, mute: !!r.v.mute, seek: r.key === 'video', level: box && r.key === 'video' ? DOC.settings.sound.video.level : null };
  const m = state.mediaOn && mediaById(state.mediaOn); if (!m) return null;
  const says = m.input ? inputSays(inputRow(m)) : '';      // a camera that sends no picture says so
  if (typeof state.ndiMuted === 'boolean') return { ref: m.id, name: mediaLabel(m), key: 'video', mute: state.ndiMuted, says };
  return m.input && !(typeof REMOTE === 'object' && REMOTE.on) ? { ref: m.id, name: mediaLabel(m), act: 'inMute', mute: inputMuted(m), says } : says ? { ref: m.id, name: mediaLabel(m), says, still: true } : null;
}
function phFilmDraw() {
  const f = phLinesHere() ? phFilm() : null, sig = JSON.stringify([f, UI.lang]);
  for (const box of document.querySelectorAll('[data-film]')) { if (box.dataset.sig === sig) continue; box.dataset.sig = sig;
    put(box, !f ? '' : html`<div class="pn-row on pn-frow"><span class="pn-rt"><b class="rm-content">${f.name}</b>${f.video ? html`<span>${f.playing ? 'Playing' : 'Paused'}</span>` : f.says ? html`<span class="in-say" role="status">${f.says}</span>` : html`<em>On screen</em>`}</span>
      ${f.video ? html`<button class="pn-key" data-a="${f.key}:play" data-ref="${f.ref}">${f.playing ? 'Pause' : 'Play'}</button>` : ''}
      ${f.seek ? html`<div class="pn-seek"><span class="mono" data-gone></span><input type="range" min="0" step="1" data-i="vseek" aria-label="Place in the video"><span class="mono" data-left></span></div>` : ''}
      ${f.level != null ? html`<div class="pn-seek pn-vol"><span>Volume</span><input type="range" min="0" max="100" value="${f.level}" data-i="soundLevel" style="--p:${f.level}%" aria-label="The video's volume"></div>` : ''}
      ${f.still ? '' : html`<div class="pn-fkeys">${f.video ? html`<button class="pn-key" data-a="${f.key}:restart" data-ref="${f.ref}">Start Over</button>` : ''}<button class="pn-key" data-a="${f.act || f.key + ':mute'}" data-ref="${f.ref}">${f.mute ? 'Sound On' : 'Sound Off'}</button></div>`}</div>`); }
  phFilmTimes();
}
// A film's key is for the film it was drawn for: with another on by now it does nothing, and the keys are drawn for that one
for (const k of ['video', 'annVideo', 'inMute']) { const act = A[k]; if (act) A[k] = (a, el, ev) => { if (el && el.closest && el.closest('[data-film]')) { const f = phFilm(); if (!f || String(f.ref) !== el.dataset.ref) return phFilmDraw(); } return act(a, el, ev); }; }
function phFilmTimes() {
  const r = rowVideo(); if (!r || r.key !== 'video') return; const { m, v } = r;
  for (const row of document.querySelectorAll('.pn-seek:not(.pn-vol)')) { const bar = row.querySelector('input'); if (bar.max !== String(m.length)) bar.max = m.length;
    if (document.activeElement !== bar) bar.value = v.pos; bar.style.setProperty('--p', (m.length ? v.pos / m.length * 100 : 0) + '%');
    row.querySelector('[data-gone]').textContent = mmss(v.pos); row.querySelector('[data-left]').textContent = '-' + mmss(Math.max(0, vidEndAt(m) - v.pos)); }
}

// The Bible's books, for whoever would rather tap than type: a testament, a book, a chapter. Picking one only looks it up.
A.pnBooks = ([shut]) => { phBR().books = shut ? null : { test: (phBR().books || {}).test || 'nt' }; phBibleDraw(); $('phBible').scrollTop = 0; };
A.pnTest = ([test]) => { phBR().books = { test }; phBibleDraw(); };
A.pnBook = ([n]) => { if (BOOKS[+n].chapters === 1) return A.pnChap([n, 1]); phBR().books = { ...phBR().books, n: +n }; phBibleDraw(); $('phBible').scrollTop = 0; };
A.pnChap = ([n, c]) => { phBR().books = null; phBAsk(`${brNames(UI.lang)[+n]} ${c}`); };
const phBBooksHtml = ({ test, n }) => { const names = brNames(UI.lang), at = test === 'ot' ? 0 : 39;
  return n != null ? html`<div class="pn-h2 rm-content">${names[n]}</div><div class="ph-b-chaps">${Array.from({ length: BOOKS[n].chapters }, (_, i) => html`<button data-a="pnChap:${n},${i + 1}">${i + 1}</button>`)}</div>`
    : html`<div class="ph-b-seg" role="group"><button class="${test === 'ot' ? 'on' : ''}" data-a="pnTest:ot">Old Testament</button><button class="${test === 'ot' ? '' : 'on'}" data-a="pnTest:nt">New Testament</button></div>
      <div class="ph-b-books">${names.slice(at, test === 'ot' ? 39 : 66).map((name, i) => html`<button class="rm-content" data-a="pnBook:${at + i}">${name}</button>`)}</div>`; };
