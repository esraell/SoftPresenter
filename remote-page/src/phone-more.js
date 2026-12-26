// The phone's More: the two parts used most in a service stand open at its top, the saved messages with Show and the timers with
// Start and Reset; the other parts open from their rows below. What clears one thing from the screens is Details (a tap on the
// On screen card), which is this same page showing only those rows.
function phMoreDraw() {
  const rest = $('phLiveRest'); if (!rest || !document.body.classList.contains('pn')) return;
  let box = $('pnMore'); if (!box) { box = document.createElement('div'); box.id = 'pnMore'; box.className = 'pn-more'; rest.prepend(box); }
  document.body.classList.toggle('pn-details', !!state.pnDetails);
  phDetailsDraw(rest);
  // A row that opens says in words what of it is on the screens, beside its lamp
  for (const [k, n] of [['props', (state.propsOn || []).length], ['audio', layerOn('audio') ? -1 : 0]]) { const key = document.querySelector(`#phRow-${k} .ph-open`); if (!key) continue;
    let w = key.querySelector('.pn-onw'); if (!w) { w = document.createElement('span'); w.className = 'pn-onw'; key.append(w); }
    if (w.dataset.n !== String(n)) { w.dataset.n = String(n); put(w, n ? html`${n > 0 ? html`<span class="rm-content">${n}</span> ` : ''}<span>on</span>` : ''); } }
  const saved = DOC.messages.filter(m => !m.quick), sig = JSON.stringify([saved.map(m => [m.id, m.name, m.text, state.message === m.id]), DOC.timers.map(t => [t.id, t.name, !!t.run])]);
  if (box.dataset.sig !== sig) { box.dataset.sig = sig; put(box, html`<div class="pn-head"><span class="cap">Messages</span><button data-a="phSec:Messages"><span>All messages</span>${I.next}</button></div>
    ${saved.map(m => html`<div class="pn-row ${state.message === m.id ? 'on' : ''}"><span class="pn-rt"><b class="rm-content">${m.name}</b><span class="rm-content">${m.text}</span></span><button class="pn-key" data-a="message:${m.id}">${state.message === m.id ? 'Hide' : 'Show'}</button></div>`)}
    <button class="ph-row-key" data-a="phMsgType"><span>Type a message for the screens</span>${I.next}</button>
    <div class="pn-head"><span class="cap">Timers</span><button data-a="phSec:Timers"><span>All timers</span>${I.next}</button></div>
    ${DOC.timers.length ? DOC.timers.map(t => html`<div class="pn-row ${t.run ? 'run' : ''}"><span class="pn-rt"><b class="rm-content">${t.name}</b><span class="pn-time mono" data-t="${t.id}">${fmt(t.left)}</span></span><button class="pn-key" data-a="timer:reset,${t.id}">Reset</button><button class="pn-key pn-go" data-a="timer:run,${t.id}">${t.run ? 'Stop' : 'Start'}</button></div>`) : html`<p class="ph-empty">No timers yet</p>`}`); }
  phMoreTimes();
}
// The timers' readouts, as they run
function phMoreTimes() { for (const el of document.querySelectorAll('#pnMore .pn-time')) { const t = byId(DOC.timers, el.dataset.t), s = t ? fmt(t.left) : ''; if (el.textContent !== s) el.textContent = s; } }
setInterval(() => { if (document.hidden || !$('pnMore') || !$('pnMore').getClientRects().length) return; if (typeof REMOTE === 'object' && REMOTE.on && typeof remoteTimes === 'function') remoteTimes(); phMoreTimes(); }, 500);
// The typed message: its page opens with the box ready to type in
A.phMsgType = () => { A.phSec(['Messages']); const f = $('quickMsg'); if (f) f.focus(); };

// The phone's Media: over the pictures, the announcements (each media playlist made for them, with Start, and Stop while it runs)
// and the one key that adds pictures or videos from this phone.
function phMediaDraw() {
  const media = $('media'); if (!media || !document.body.classList.contains('pn')) return;
  if (!phLinesHere()) { const old = $('pnMedia'); if (old) old.remove(); return; }      /* the wide page has no such box: it would stand between the foot and the pictures, whose look goes by their being neighbours */
  let box = $('pnMedia'); if (!box) { box = document.createElement('div'); box.id = 'pnMedia'; box.className = 'pn-media'; media.before(box); }
  const on = layerOn('announcements'), name = on ? annName() : '', lists = DOC.mediaPlaylists.filter(p => p.announce), runs = p => on && (lists.length === 1 || name === p.name || name.startsWith(p.name + ' ('));      // the app names what runs "List (picture)"
  const mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView), sig = JSON.stringify([lists.map(p => [p.id, p.name, runs(p)]), on, mv && mv.name, !!state.ndiMedia]); if (box.dataset.sig === sig) return; box.dataset.sig = sig;
  put(box, html`${lists.map(p => html`<div class="pn-row ${runs(p) ? 'on' : ''}"><span class="pn-rt"><b>Announcements</b>${p.name === 'Announcements' ? '' : html`<span class="rm-content">${p.name}</span>`}</span><button class="pn-key" data-a="${runs(p) ? 'clear:announcements' : 'playMp:' + p.id}">${runs(p) ? 'Stop' : 'Start'}</button></div>`)}
    <div class="pn-mhead"><button class="mh-key mh-pick" data-a="menu:mediaSrc" aria-haspopup="menu"><span class="${mv ? 'rm-content' : ''}">${mv ? mv.name : 'All Media'}</span>${I.chev}</button><button class="pn-key" data-a="addMedia">${I.plus} Add</button></div>`);
}
addEventListener('resize', () => phMediaDraw());      /* a window made wide or narrow: the box goes or comes */
// Add Video Input, a rare act, is the last row of the chooser beside the Add key
{ const src0 = M.mediaSrc; M.mediaSrc = () => { const all = src0(); return phLinesHere() && state.ndiMedia ? [...all, { sep: true }, { t: 'Add Video Input', f: () => A.addInput([]) }] : all; }; }

// Details: what is on the screens, each with its own Clear, first; what is not on is one quiet line. Drawn only when that changes,
// so a Clear key under a finger is never replaced.
const PN_LAYERS = [['slide', 'Slide'], ['media', 'Media'], ['announcements', 'Announcements'], ['messages', 'Messages'], ['props', 'Props'], ['audio', 'Audio']];
function phDetailsDraw(rest) {
  let box = $('pnDetails'); if (!box) { box = document.createElement('div'); box.id = 'pnDetails'; box.className = 'pn-dets'; rest.prepend(box); }
  if (!state.pnDetails) return;
  const lit = k => layerOn(k) || (k === 'messages' && !!state.stageMsg), on = PN_LAYERS.filter(([k]) => lit(k)), off = PN_LAYERS.filter(([k]) => !lit(k)), sig = on.map(x => x[0]).join();
  if (box.dataset.sig === sig) return; box.dataset.sig = sig;
  put(box, html`<div class="cap ph-cap">${on.length ? 'Clear from the screen' : 'Nothing on screen'}</div>
    ${on.map(([k, nm]) => html`<div class="pn-row on"><span class="pn-rt"><b>${nm}</b></span><button class="pn-key" data-a="clear:${k}">Clear</button></div>`)}
    ${on.length && off.length ? html`<p class="pn-off"><span>Not on screen:</span> ${off.map(([, nm], i) => html`${i ? ' · ' : ''}<span>${nm}</span>`)}</p>` : ''}`);
}
