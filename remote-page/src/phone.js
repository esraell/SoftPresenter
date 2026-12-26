// The phone view's own parts, one function each. The frame is the same on every page: Find and the screens' keys at the top, the page,
// then what is on screen, the four places, and Clear All, Prev and Next, which never move.

// What is on screen, in a few words, over the places on every page. Drawn only when what it says changes. A tap on it opens Details:
// each thing on the screens with its own Clear.
function phNowDraw(a, other, also) {
  phScreensDraw(); const el = $('phNow'); if (!el) return;
  const m = state.message ? byId(DOC.messages, state.message) : null, msg = !a && !other ? m : null, beside = m && !msg ? m.text : ''; if (m) also = also.filter(w => w !== 'Messages');      // a message is shown by its words, alone or beside a slide
  const th = phThen(); let key = $('phThen'); if (!key) { key = document.createElement('button'); key.id = 'phThen'; key.className = 'pn-show pn-thenkey'; key.hidden = true; el.after(key); put(key, html`Show`); }
  if (key.hidden !== !th) key.hidden = !th; if (th && key.dataset.a !== th.a) key.dataset.a = th.a;      /* beside the card, not in it: the card is a key itself */
  const sig = JSON.stringify([a, other, also, m && m.text, th]); if (el.dataset.sig === sig) return; el.dataset.sig = sig;
  // A verse on screen is named by its own reference, the last line of its words, not by its chapter's
  let ref = ''; if (a && a.words) { const lines = a.words.split('\n'); if (lines.length > 1 && phBIsRef(lines[lines.length - 1])) { ref = lines.pop(); a = { ...a, words: lines.join('\n'), lbl: ref, title: '' }; } }
  el.classList.toggle('on', !!(a || other || msg));
  put(el, html`<span class="cap">${a ? html`On screen${a.lbl ? html` · <span class="rm-content">${a.lbl}</span>` : ''}${a.title ? html` · <span class="rm-content">${a.title}</span>` : ''}${a.hidden ? html` · <span>words hidden</span>` : ''}`
      : msg ? html`On screen · <span>Message</span>` : other ? 'On screen' : also.length ? 'No slide on screen' : 'Nothing on screen'}</span>
    <div class="pn-words rm-content">${a ? a.words : msg ? msg.text : other}</div>
    ${beside || also.length || th ? html`<span class="pn-also">${th ? html`<span class="pn-then"><span>Then</span>: <span class="rm-content">${th.title}</span></span>${beside || also.length ? ' · ' : ''}` : ''}${beside ? html`<span>Message</span>: <span class="rm-content">${beside}</span>${also.length ? ' · ' : ''}` : also.length ? html`<span>Also on screen:</span> ` : ''}${also.map((w, i) => html`${i ? ' · ' : ''}<span>${w}</span>`)}</span>` : ''}`);
}

const PN_FIND = 'Find a song or a verse';      // the phone's box is too narrow for the window's longer words
// One key for the screens, with a lamp each: it opens the two switches. Switching one off asks first (A.out); on, it does not.
function phScreensDraw() {
  let k = $('pnScreens'); const home = document.querySelector('.top-right');
  if (!k && home) { k = document.createElement('button'); k.id = 'pnScreens'; k.className = 'pn-screens'; k.dataset.a = 'menu:pnScreens'; k.setAttribute('aria-haspopup', 'menu'); home.append(k); put(k, html`<i class="led"></i><i class="led"></i><span>Screens</span>`); }
  { const f = $('find'); if (f && phLinesHere() && !f.dataset.pn) { f.dataset.pn = '1'; f.placeholder = PN_FIND; } }
  if (k) { k.children[0].classList.toggle('on', !!state.audience); k.children[1].classList.toggle('on', !!state.stage); }
}
M.pnScreens = () => [['audience', 'Audience'], ['stage', 'Stage']].map(([k, t]) => ({ t, on: !!state[k], f: () => A.out([k], $('pnScreens')) }));
A.phDetails = () => { if (state.pnDetails && state.phTab === 'live') { state.pnDetails = false; document.body.classList.remove('pn-details'); return A.phTab([state.pnFrom || 'playlist']); }      // a second tap on the card closes it
  state.pnFrom = phNavOf(state.phTab || PH_HOME); state.pnDetails = true; state.phSec = null; if (document.body.classList.contains('ph-set')) phSetLeave(); phGo('live'); renderRight(); const r = document.querySelector('.right'); if (r) r.scrollTop = 0; };

// Esc clears the screens, as on the computer; but in the phone view not within a second of a text box closing (Enter closes the
// Find box, and the Esc that was meant for the box would clear what the people see).
{ let boxShut = 0; const isBox = e => !!(e && e.matches && e.matches('input:not([type=range]):not([type=checkbox]), textarea, [contenteditable="true"]'));
  document.addEventListener('focusout', e => { if (isBox(e.target)) boxShut = Date.now(); }, true);
  window.addEventListener('keydown', e => { if (e.key === 'Escape' && !isBox(e.target) && Date.now() - boxShut < 1000 && typeof phLinesHere === 'function' && phLinesHere()) { e.preventDefault(); e.stopImmediatePropagation(); } }, true); }

// A place's key tapped on its own place goes to that place's start: on Bible, from a passage back to the box, as the key over the passage does
{ const tab0 = A.phTab; A.phTab = (a, el, ev) => a[0] === 'bible' && phLinesHere() && document.body.dataset.ph === 'bible' && phBR().found ? A.phBBack() : tab0(a, el, ev); }

// The Bible box, tapped with a reference in it, has it picked: what is typed takes its place (a verse called out is typed over the last one)
document.addEventListener('focusin', e => { const el = e.target; if (el && el.id === 'phBRef' && el.value && phLinesHere()) setTimeout(() => { if (document.activeElement === el) el.select(); }, 0); });
