// The phone view's own parts, one function each. The frame is the same on every page: the live picture at the top with the words and the
// picture that are on, each with its Clear; the page; then Clear All, Prev and Next, and the four places. None of it ever moves.
// One rule everywhere: a name with an arrow opens, and shows nothing; words and pictures go on the screens with the tap.

// The live picture is the page's one preview (#program .monitor): on the phone it stands in the top strip, on a wide window in its own place.
function phTopPlace() {
  const mon = $('monThumb') && $('monThumb').parentElement, here = phLinesHere(); if (!mon) return null;
  let top = $('pnTop'); if (!top) { if (!here) return null; top = document.createElement('section'); top.id = 'pnTop'; top.className = 'pn-top'; document.body.prepend(top);
    // drawn once, and then only what they say changes: a Clear key under a finger is never replaced
    put(top, html`<div class="pn-up">${[['words', 'Words', 'slide'], ['pic', 'Picture', 'media']].map(([k, nm, layer]) => html`<div class="pn-r" id="pnUp-${k}"><div class="pn-rn"><small id="pnUn-${k}">${nm}</small><b></b></div><button class="pn-clr" id="pnUc-${k}" data-a="clear:${layer}" aria-labelledby="pnUn-${k} pnUc-${k}">Clear</button></div>`)}</div>`); }
  if (here && mon.parentElement !== top) top.prepend(mon); else if (!here && mon.parentElement === top) $('pgHead').after(mon);
  return here ? top : null;
}
PH_NARROW.addEventListener('change', () => { phTopPlace(); render(); });
// A name in the strip: cut with dots at its end, never pushing its Clear
function phUpRow(k, name, content, layer) {
  const row = $('pnUp-' + k), b = row.querySelector('b'), sig = JSON.stringify([name, content]); row.classList.toggle('none', !name);
  if (b.dataset.sig !== sig) { b.dataset.sig = sig; b.className = name && content ? 'rm-content' : ''; b.replaceChildren(name || 'None'); }
  const key = row.querySelector('.pn-clr'); if (key.dataset.a !== 'clear:' + layer) key.dataset.a = 'clear:' + layer;
}
function phTopDraw(a) {
  { const f = $('find'); if (f && phLinesHere() && !f.dataset.pn) { f.dataset.pn = '1'; f.placeholder = PN_FIND; } }
  if (!phTopPlace()) return;
  // A verse is named by its own reference, the last line of its words, not by its chapter's
  let words = ''; if (a) { const lines = String(a.words || '').split('\n'), ref = lines[lines.length - 1]; words = lines.length > 1 && phBIsRef(ref) ? ref : a.title || a.lbl; }
  phUpRow('words', a ? words || 'On screen' : '', !!words, 'slide');
  // Announcements cover the picture under them, so they are what is named, and what Clear takes off first
  const m = state.mediaOn && mediaById(state.mediaOn), ann = layerOn('announcements');
  phUpRow('pic', ann ? annName() || 'Announcements' : m ? mediaLabel(m) : state.mediaOn ? 'On screen' : '', ann ? !!annName() : !!m, ann ? 'announcements' : 'media');
  phNextDraw(); phMoreCount();
}
const PN_FIND = 'Find a song';

// The Next key says what it will bring: the slide's part and first words, or the name of the item opened since. With nothing to bring ('') it is
// dim and says nothing; where the app hasn't told (null) it says nothing either, but isn't dim.
function phNextBrings() {
  const remote = typeof REMOTE === 'object' && REMOTE.on, first = w => String(w || '').split('\n').map(l => l.trim()).find(Boolean) || '';
  const slide = (g, w) => [g, first(w)].filter(Boolean).join(' · '), start = d => d && phShowAct(d) ? d.title || (d.media && d.media.name) || (d.mp && d.mp.name) || '' : '';
  if (phBHere()) { if (!state.on) return ''; const nx = phBNext(); if (nx) return nx.end ? '' : slide(nx.name, nx.words); }
  if (cueHere() && !state.on) { const d = deckByKey(state.cue.deck), sl = d && d.slides[d.seq[state.cue.q]]; if (sl) return slide(sl.group || d.title, slideWords(sl)); }
  if (!remote) { const nx = nextPeek(); if (nx && nx.build) return phStepNext(); return !nx || nx.end ? '' : nx.title && !(state.on && state.on.title === nx.title) ? nx.title : slide(nx.group, nx.words); }
  if (REMOTE.lined) return start(deckByKey(state.openItem));
  const L = REMOTE.parts.live || {}, nx = L.next; if (nx && nx.kind === 'end') return '';
  if (nx && nx.kind === 'build') return phStepNext();
  if (nx && nx.title && !(L.live && L.live.song === nx.title)) return nx.title;      // another item's start is named by the item
  if (nx && (nx.group || nx.words)) return slide(nx.group, nx.words);
  return state.on || state.mediaOn ? null : start(deckByKey(state.openItem));
}
// (These are the page's own words, in a place that holds content: put in the language here.)
function phStepNext() { const s = stepSays(); return s ? UI.say(`Step ${Math.min(s.at + 1, s.of)} of ${s.of}`) : null; }      // at the last one still, while something of it waits for its time
function phNextDraw() {
  const el = $('pnNext'); if (!el) return; const says = phNextBrings(), words = says || ''; if (el.textContent !== words) { el.className = 'pn-nw rm-content'; el.textContent = words; }
  // Dim, but still a key: this phone may be a moment behind the computer, which decides what Next does
  document.body.classList.toggle('pn-nonext', phLinesHere() && says === '');
}

// Esc clears the screens, as on the computer; but in the phone view not within a second of a text box closing (Enter closes the
// Find box, and the Esc that was meant for the box would clear what the people see).
{ let boxShut = 0; const isBox = e => !!(e && e.matches && e.matches('input:not([type=range]):not([type=checkbox]), textarea, [contenteditable="true"]'));
  document.addEventListener('focusout', e => { if (isBox(e.target)) boxShut = Date.now(); }, true);
  window.addEventListener('keydown', e => { if (e.key === 'Escape' && !isBox(e.target) && Date.now() - boxShut < 1000 && typeof phLinesHere === 'function' && phLinesHere()) { e.preventDefault(); e.stopImmediatePropagation(); } }, true); }

// A place's key tapped on its own place goes to that place's start: on Bible, from a passage back to the box, as the key over the passage does
{ const tab0 = A.phTab; A.phTab = (a, el, ev) => a[0] === 'bible' && phLinesHere() && document.body.dataset.ph === 'bible' && phBR().found ? A.phBBack() : tab0(a, el, ev); }

// The Bible box, tapped with a reference in it, has it picked: what is typed takes its place (a verse called out is typed over the last one)
document.addEventListener('focusin', e => { const el = e.target; if (el && el.id === 'phBRef' && el.value && phLinesHere()) setTimeout(() => { if (document.activeElement === el) el.select(); }, 0); });
