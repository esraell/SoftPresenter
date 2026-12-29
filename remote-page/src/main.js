// Wiring: one handler each for clicks, right-clicks, changes, typing and keys; the clock; and the start.
'use strict';

/* ───────── clicks and menus ───────── */
// A card that opens on a click opens from the keyboard too: Enter or Space while it has the focus (not while a key or field inside it has)
document.addEventListener('keydown', e => { const c = e.target; if ((e.key === 'Enter' || e.key === ' ') && c.matches && c.matches('[role="button"][data-a]') && !e.metaKey && !e.ctrlKey && !e.altKey) { e.preventDefault(); e.stopPropagation(); const a = c.dataset.a; act(a, c, e); flushRender(); const again = document.querySelector(`[role="button"][data-a="${a}"]`); if (again) again.focus(); } }, true);
// Enter in a field marked data-enter does that field's main action (the stage message: show it)
document.addEventListener('keydown', e => { const f = e.target.closest && e.target.closest('input[data-enter]'); if (f && e.key === 'Enter' && !e.isComposing) { e.preventDefault(); act(f.dataset.enter, f, e); flushRender(); } });
// What a press took hold of: its key, and what that read. A touch's click goes to whatever stands under the finger as it lifts, and the list may have been drawn anew
// under it: a key that changes the screens acts only when it is the one that was pressed and reads the same. Clear, Next and Previous go by what they do alone (Next names what
// comes, so its words change just then). A click with no press behind it (a key, a screen reader, the page's own) isn't asked. A scroll doesn't let go of the press: the list
// drawn anew scrolls too, and a finger's own scroll cancels the press.
let pressed = null;
// Held on a key that switches something, Enter presses it once: each repeat would switch it back
document.addEventListener('keydown', e => { const el = e.key === 'Enter' && e.repeat && e.target.closest && e.target.closest('[data-a]'); if (el && isSwitch(el.dataset.a)) e.preventDefault(); }, true);
const PRESS_STEPS = new Set(['clear', 'step']), PRESS_SHOWS = new Set(['go', 'goAt', 'arrGo', 'media', 'playMp', 'brVerse', 'bnShow', 'phBShow', 'phShowMedia', 'phSongShow', 'phBTap', 'phBVerse', 'pickSongRow', 'vox', 'macro', 'message', 'messageQuick', 'stageMsg', 'prop', 'timer', 'out', 'test',
  'identify', 'video', 'annVideo', 'audio', 'remoteAnswer', 'sheetBtn', 'menuPick']);
const pressPic = el => { const i = el.querySelector('img'); return i ? i.getAttribute('src') : ''; };
// data-ref: what a key is of, where two can read alike or its name is only its place in a list (a verse's reference, a slide's id, the video that is on)
const samePress = (p, el) => { const name = el.dataset.a.split(':')[0]; if (p.a === el.dataset.a && (p.ref !== el.dataset.ref || p.on !== switchOn(p.a))) return false;      // of something else by now, or switched by somebody else since (SWITCHES, in remote.js)
  if (!PRESS_STEPS.has(name) && !PRESS_SHOWS.has(name)) return true;
  if (PRESS_STEPS.has(name)) return !p.a || p.a === el.dataset.a;      // a tap just beside a key: a phone gives it to the nearest one
  return p.a === el.dataset.a && (p.text === el.textContent && (!p.pic || !pressPic(el) || p.pic === pressPic(el))); };
const pressOf = e => { const el = e.target.closest && e.target.closest('[data-a]'); pressed = el ? { a: el.dataset.a, ref: el.dataset.ref, text: el.textContent, pic: pressPic(el), on: switchOn(el.dataset.a), up: 0, by: e.pointerType } : { a: '', up: 0 }; };
document.addEventListener('keydown', () => { if (pressed && pressed.up && !lifted) pressed = null; }, true);      // a press dragged off its key isn't held against the keyboard
// The key pressed, once what waited for the press is drawn: the page may stand otherwise by now, and what a key does is said by the page of now. A slide is
// found again by its id (tileNow) and a verse by its reference, wherever they stand, if they still have the words that were read; any other key is the one that does the same.
// While a finger rests on another key nothing is drawn: a slide that Enter shows is then told by what it does now, `a`, and its tile stays the old one.
function pressedNow(el) {
  const { a, ref } = el.dataset, says = el.textContent, tile = el.matches(TILE) && tileRead(a), held = pointerHeld, key = el => el && { a: el.dataset.a, el };
  if (!waiting.size || (held && !tile)) return key(el);
  const like = (how, is = () => true) => { const keys = [...document.querySelectorAll(how)].filter(is); return keys.find(k => k.getClientRects().length) || keys[0]; }; if (!held) flushRender();
  if (ref) { const does = a => a.split(/[:,]/).filter(x => !/\d/.test(x)).join(), of = `[data-ref="${CSS.escape(ref)}"]`, reads = k => k.textContent === says, same = like(`[data-a="${CSS.escape(a)}"]${of}`, reads) || like(`[data-a]${of}`, k => reads(k) && does(k.dataset.a) === does(a));
    if (same) pressed = null; return key(same); }      // the same key, or the one that does the same (its words without ids and places) at another place in its list
  if (!tile) return key(el.isConnected && el.dataset.a === a ? el : like(`[data-a="${CSS.escape(a)}"]`));
  const now = tileNow(tile); if (!now || slideWords(now.read) !== slideWords(tile.read)) return null; if (held) return { a: now.a, el };
  const there = tileRead(now.a); if (!there || there.s !== now.s) return null;
  pressed = null; return key(document.querySelector(`#slides [data-a="${now.a}"]`));
}
document.addEventListener('click', e => {      // one made with the keyboard is no press's, and leaves a finger's as it is
  const finger = e.detail ? null : pressed; if (!e.detail) pressed = null; try { clicked(e); } finally { pressed = finger; } });
function clicked(e) {
  if (pressed && pressed.up && e.timeStamp - pressed.up > 1000) pressed = null;      // a press that came to nothing (dragged off its key) isn't this click's
  if (e.target.closest && e.target.closest('.renaming')) return;      // a click inside a name being retyped places the caret, nothing else
  const el = e.target.closest('[data-a]'), inMenu = e.target.closest('#menu');
  if (el) lastAct = { rect: el.getBoundingClientRect(), at: Date.now() };      // where a refusal's cue goes
  if (state.menu && !inMenu && !(el && el.dataset.a.startsWith('menu:'))) closeMenu();
  if (!el) { if (e.target.id === 'scrim') document.body.classList.remove('nav-open'); if (e.target.id === 'sheet') closeSheet(); return; }
  if (el.disabled) return;
  if (pressed && !samePress(pressed, el)) { pressed = null; return render(); }      // nothing goes up, and the next tap finds the page as it is
  const early = pressed && pressed.early, now = pressedNow(el); if (!now || now.el.disabled || (pressed && !samePress(pressed, now.el))) { pressed = null; return; }
  if (early && now.el.closest('#slides, #left') && PRESS_SHOWS.has(now.a.split(':')[0])) { pressed = null; Object.assign(slidePress, { gap: FOLLOW_MOST / 2, again: true }); return; }      // the page has just moved the list: the finger was on its way to what stood there (as with a verse: phBTap). The list then stays the longest, also after another try: how soon that comes is no rhythm
  act(now.a, now.el, e); pressed = null;
  flushRender();
}
// A press lasts until its click: what waits for it (flushRender) would else take the key away in between. A mouse's click comes with its release; a finger's or a pen's is an
// event of its own, a moment later, and none comes after a long press: then the press is over CLICK_COMES after it lifts. A scroll or a drag cancels it at once, and so do a
// menu and leaving the page, which can keep the release to themselves. Only the main button presses: another gives no click.
// A finger's click can't be counted on: Safari gives none when anything on the page was drawn anew between the touch and its release (measured on an iPhone), and Chrome on Android
// none after half a second, a long press to it, of which it tells with a contextmenu. So let go on the key it began on, a finger gets its click from here (letGo), and the browser's
// own for that press is called off, or swallowed if it comes all the same. Where the long press opened a menu of the page's, began a drag, or the finger went elsewhere, there is none.
const CLICK_COMES = 400;
// Presses on the list of slides, as the page may move it only when none is about to come (phFollow, below): one is down, which fingers are on it (one that scrolls is no press any more),
// when the last one was over, when it began and how long after the one before it, that this one showed nothing and is made again, and when the page moved the list
const slidePress = { on: false, fingers: new Set(), at: 0, began: 0, gap: 0, again: false, moved: 0 };
let given = null, lifted = 0, rests = 0, pointerId = null;      // the timers that run from the release on, and from the press (PRESS_HOLDS); and whose press it is: a second finger neither takes nor ends the first one's
// The keyboard doesn't stay on what was pressed, or Enter would press that again and not show the slide chosen. A key reached with Tab keeps it; and Next, Previous and
// the Clear keys once clicked, as pressing them again does no harm, until a slide is marked for Enter (chosen, in core.js).
const pointerGone = clicked => { let key = pointerEl && pointerEl.closest && pointerEl.closest('button, summary, a, [role="button"]'); if (key && clicked === true && key.matches(STEP_KEYS)) key = null; clearTimeout(lifted); clearTimeout(rests); lifted = 0; pointerHeld = false; pointerEl = null; if (slidePress.on) Object.assign(slidePress, { on: false, at: Date.now() });
  setTimeout(() => { if (key && document.activeElement === key) key.blur(); flushRender(); }, 0); };
document.addEventListener('pointerdown', e => { if (dragging) dragOver(); if (e.button > 0 || (pointerHeld && !lifted && e.pointerId !== pointerId && !e.isPrimary)) return; pointerId = e.pointerId; given = null; pressOf(e); const now = Date.now(); slidePress.on = !!(e.target.closest && e.target.closest('#slides')); if (slidePress.on) Object.assign(slidePress, { began: now, gap: slidePress.again ? slidePress.gap : now - slidePress.began, again: false }); pressed.early = now - slidePress.moved < PH_B_SHIFT; clearTimeout(lifted); clearTimeout(rests); lifted = 0; pointerHeld = pressHolds = true; pointerEl = e.target;
  rests = setTimeout(() => { pressHolds = false; flushRender(); }, PRESS_HOLDS); }, true);
document.addEventListener('pointerup', e => { if (e.pointerId !== pointerId) return; if (pressed) pressed.up = e.timeStamp; clearTimeout(lifted); lifted = setTimeout(pointerGone, e.pointerType === 'touch' || e.pointerType === 'pen' ? CLICK_COMES : 0); }, true);
document.addEventListener('click', e => { if (given && e !== given && e.detail && e.timeStamp - given.timeStamp < 1000) { e.stopImmediatePropagation(); return e.preventDefault(); } if ((lifted || e === given) && e.detail) pointerGone(true); }, true);      // before the click does anything: what it changes is drawn at once
// The end of a touch is told to what the finger came down on, which may be out of the page by then; and it can be lost: a finger that comes down alone, anywhere, is the only one there is.
const fingerUp = e => { for (const t of e.changedTouches) slidePress.fingers.delete(t.identifier); if (!slidePress.fingers.size) slidePress.at = Date.now(); };
document.addEventListener('touchstart', e => { if (e.touches.length === 1) slidePress.fingers.clear(); if (!e.target.closest || !e.target.closest('#slides')) return;
  for (const t of e.changedTouches) slidePress.fingers.add(t.identifier); for (const how of ['touchend', 'touchcancel']) e.target.addEventListener(how, fingerUp); }, { capture: true, passive: true });
const pressEnds = () => { pressed = null; pointerGone(); };
const byFinger = () => !!pressed && (pressed.by === 'touch' || pressed.by === 'pen');
const longPress = e => { const el = e.target.closest && e.target.closest('[data-a]'); return !!el && byFinger() && pressed.a === el.dataset.a && pointerHeld && !lifted && e.button !== 2 && !e.target.closest('input, textarea, select'); };
// Told by touch events: only they can call the browser's click off, with the mouse events and the keyboard's move that go before it; and they are told to what the finger came down on,
// wherever it is by then, also once that is out of the page: so what is under the finger is asked for. What it presses is checked as with any click (clicked). Not a finger that has been off
// the key, moved as far as no tap does (Next, Previous and Clear only have to be under it), or stops a list running on; and a field, a link or a switch of the browser's own is the browser's.
const BROWSERS_OWN = 'input, textarea, select, label, summary, a[href], video, [contenteditable]';
let scrolled = { at: 0, box: null }, tapped = { a: '', at: 0, n: 0 };
document.addEventListener('scroll', e => { scrolled = { at: Date.now(), box: e.target }; }, { capture: true, passive: true });
document.addEventListener('touchstart', e => { const el = e.target.closest && e.target.closest('[data-a]'), t = e.changedTouches[0];
  if (e.touches.length !== 1 || !el || el.disabled || !byFinger() || !pointerHeld || lifted || pressed.a !== el.dataset.a || e.target.closest(BROWSERS_OWN) || (Date.now() - scrolled.at < BR_CLICK.run && scrolled.box.contains(el))) return;
  pressed.touch = { id: t.identifier, x: t.clientX, y: t.clientY }; e.target.addEventListener('touchmove', letGo, { passive: true }); e.target.addEventListener('touchend', letGo, { passive: false }); }, { capture: true, passive: true });
function letGo(e) {
  const p = pressed, from = p && p.touch, t = from && [...e.changedTouches].find(t => t.identifier === from.id); if (!t) return;
  const at = document.elementFromPoint(t.clientX, t.clientY), el = at && at.closest('[data-a]'), far = Math.hypot(t.clientX - from.x, t.clientY - from.y) > BR_CLICK.touch;
  if (dragging || !el || el.dataset.a !== p.a || (far && !PRESS_STEPS.has(p.a.split(':')[0]))) { p.touch = null; return; }
  if (e.type === 'touchmove') return;
  p.touch = null; if (e.cancelable) e.preventDefault(); const now = Date.now(); tapped = { a: p.a, at: now, n: tapped.a === p.a && now - tapped.at < 400 ? tapped.n + 1 : 1 };
  const mouse = type => new MouseEvent(type, { bubbles: true, cancelable: true, view: window, detail: tapped.n, clientX: t.clientX, clientY: t.clientY }), field = document.activeElement;
  if (at.dispatchEvent(mouse('mousedown')) && field && field.matches('input, textarea, select, [contenteditable]')) field.blur();      // as the browser's own would, unless the page keeps the keyboard there
  given = mouse('click'); at.dispatchEvent(given); if (tapped.n === 2) at.dispatchEvent(mouse('dblclick'));
}
window.addEventListener('pointerup', () => { if (!dragging) return; dragOver(); if (pressed) pressed.touch = null; });      // one that began a drag and is let go where it was isn't told of the drag's end
document.addEventListener('pointercancel', e => { if (e.pointerId === pointerId) pressEnds(); }, true); document.addEventListener('contextmenu', e => { if (longPress(e)) return e.preventDefault(); if (e.button === 2 && !pointerEl) pointerEl = e.target; pressEnds(); }, true);      // a right-click leaves the keyboard on a key too
document.addEventListener('visibilitychange', () => { if (document.hidden) { pressEnds(); slidePress.fingers.clear(); } }); window.addEventListener('blur', pointerGone);
document.addEventListener('contextmenu', e => {
  const el = e.target.closest('[data-m]'); if (!el) return;
  e.preventDefault();
  if (phApp()) return;      // a phone on the real page: a long press opens no menu
  const [kind, ...rest] = el.dataset.m.split(':'), args = rest.join(':').split(',');
  const was = state.menu; if (M[kind]) openMenu(M[kind](args), e.clientX, e.clientY);
  if (state.menu !== was) pressEnds();      // a finger's long press was for the menu
});
document.addEventListener('change', e => {
  if (e.target.matches('select, input[type=range]') && !e.target.closest('#sheet') && !(Date.now() - (e.target.keyedAt || 0) < 1000)) setTimeout(() => e.target.blur(), 0);      // (a slider moved by its own keys keeps the keyboard: see keydown)      // so the arrow keys go back to running the show
  const el = e.target.closest('[data-c]'); if (!el) return;
  const n = el.dataset.c.indexOf(':'), name = n < 0 ? el.dataset.c : el.dataset.c.slice(0, n), args = n < 0 ? [] : el.dataset.c.slice(n + 1).split(',');
  fromField = pointerHeld && !!pointerEl && pointerEl !== el && !el.contains(pointerEl);      // only when the press that ended the edit landed on something else
  try { if (C[name]) C[name](el.type === 'checkbox' ? el.checked : el.value, args, el); } finally { fromField = false; }
});
A.nav = () => document.body.classList.toggle('nav-open');
// PROPOSED, 15 December: the phone has four places, named in a row over Prev and Next, with Clear All first on the Screen tab (?phone=old is the phone as it was:
// what is on screen, the slides and the three keys, with the playlist in a drawer).
// PROPOSED, 15 December (the owner: "rethink the whole idea of this phone remote thing ... like apples remote tv"): three places.
// Remote is the clicker: what is on screen, what Next shows, and Next under the thumb. Service is everything that can go on
// (the items, an item's slides, the media, Find, and adding to it). Screen is what is on now and the extras. ?phonenav=four is the four places before.
// a phone on the remote page: what the app cannot take from a page is not offered at all (body.ph-app; the app session's test, 15 December)
const phApp = () => document.body.classList.contains('ph-app') && document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches;
const PH3 = !/[?&]phonenav=four/.test(location.search) && !/[?&]phone=old/.test(location.search);
// PROPOSED, 15 December (the owner: "lets work on the room role and other roles"). The app has three roles (remote/policy.rs):
// Control (the password: everything the page can do), Buttons (runs the show and keeps nothing) and Room (a phone that typed or
// scanned a room's code). Room was narrow at first; the owner widened it the same day: "i think it should be able to display
// media and so on, only i think it shouldnt be able to edit the settings but everything else people need for presentation i
// think it should be avalible". So a room phone has Control's page, less Settings; deleting what is kept on the box needs the
// password too. A role only hides. Served by the app, the page is told its role and the room's name by the snapshot (you.role,
// you.room); the sample takes them from ?role=room|buttons and ?room=. Both are read at each drawing, so the page follows the
// app's word when it comes.
const pageRole = () => REMOTE_MODE === 'app' ? (REMOTE.you && /^(room|buttons)$/.test(REMOTE.you.role) ? REMOTE.you.role : 'control')
  : (/[?&]role=(room|buttons)\b/.exec(location.search) || [])[1] || 'control';
const isRoom = () => pageRole() === 'room';
const roomName = () => REMOTE_MODE === 'app' ? (REMOTE.you && typeof REMOTE.you.room === 'string' ? REMOTE.you.room.trim() : '')
  : decodeURIComponent((/[?&]room=([^&]+)/.exec(location.search) || [])[1] || 'Youth Room');
// Where the room's two ways lead: the app's own addresses, or the sample's pages.
const roomJoinAt = () => REMOTE_MODE === 'app' ? '/join' : 'join.html?room=' + encodeURIComponent(roomName());
const roomLoginAt = () => REMOTE_MODE === 'app' ? '/login' : 'login.html';
const PH_TABS = PH3 ? [['playlist', 'Service'], ['bible', 'Bible'], ['media', 'Media'], ['live', 'More']] : [['slides', 'Slides'], ['playlist', 'Playlist'], ['media', 'Media'], ['live', 'Live']];
const phNavOf = t => document.body.classList.contains('ph-set') ? 'live' : PH3 && (t === 'slides' || t === 'import') ? 'playlist' : t;
const PH_HOME = PH3 ? 'playlist' : 'slides';
const phGo = t => { if (t !== 'slides' && typeof phWordsOff === 'function') phWordsOff(); requestAnimationFrame(() => { if (typeof phFree === 'function') phFree(); }); state.phTab = t; document.body.dataset.ph = t; phBDim(); if (typeof phNextDraw === 'function') phNextDraw(); document.body.classList.remove('nav-open'); for (const b of document.querySelectorAll('.ph-nav button')) { const on = b.dataset.a === 'phTab:' + phNavOf(t); b.classList.toggle('on', on); b.setAttribute('aria-selected', String(on)); } };
A.phTab = ([t]) => { if (document.body.classList.contains('ph-set')) phSetLeave(); if (t === 'bible') return A.phBible(); if (t === 'live' && state.phSec) { state.phSec = null; renderRight(); }      /* More always opens at its start, whatever was open in it before */ if (t === 'playlist') phFindLeave(); phGo(t); if (t === 'playlist') phFindBack(); };
// Find a Song, on Service under the playlist's name (the owner, 24 December: what the magnifying glass does wasn't seen): the search box, with the
// keyboard up. ‹ Service leaves it, and brings back the list it was opened over, at the same place, also from the song it opened,
// which may have put All Songs there. A list chosen meanwhile is what the person wants, and stays.
A.phFind = () => $('find').focus();
const phFindFrom = () => { if (!phApp() || (state.phFrom && state.phFrom.found)) return; state.phFrom = { src: { ...state.src }, top: state.phTab === 'playlist' ? $('left').scrollTop : 0 }; };
const phFindLeave = () => { const f = $('find'); if (!f.value && document.activeElement !== f) return; f.value = ''; renderFind(); f.blur(); };
function phFindBack() {
  const w = state.phFrom; state.phFrom = null; if (!w || !w.found) return;
  if (state.src.type !== w.src.type || state.src.id !== w.src.id) { if (!byId(w.src.type === 'pl' ? DOC.playlists : DOC.libraries, w.src.id) && w.src.id !== 'all') return;
    const open = state.openItem; A.src([w.src.type, w.src.id]); if (open && w.src.type === 'pl' && decks().some(d => d.key === open)) { state.openItem = open; render(); } }      // what Next is aimed at stays the item that was open
  $('left').scrollTop = w.top;
}
// PROPOSED, 15 December (the owner, asked what the phone still lacked to run a Room box by itself: "ok add those fix them").
// Reordering and removing a service's items, editing a slide's words, and the Bible, each as a phone page of its own. None of
// it is offered on the remote page until the app takes these from a page: there each key says so at once.
const phAtComputer = why => typeof REMOTE !== 'undefined' && REMOTE.on ? (refuse(why || AT_THE_COMPUTER), true) : false;
// The Room phone (PROPOSED, 15 December, second drawing; not approved). It is Control's page with two differences. On Screen,
// where Control has Settings and This Device, it has one row with the room's name: Leave This Room, and the way to the password
// for whoever needs settings. And when this phone stops being the room's phone, the page says so on one plain card and offers
// the one way back, the room's code. Why it stopped is said as the app tells it (remote.js, remoteRoomOut); in the sample:
//   ?role=room&roomstate=taken     another phone joined (the app closes the connection with 4409)
//   ?role=room&roomstate=released  the room's admin let the room go (4410)
//   ?role=room&roomstate=away      the app refused this phone on its return, after more than ten minutes away
//   ?role=room&roomstate=left      this phone left (it asked, and the app closed it with 4401)
//   ?role=room&roomstate=kept      this phone left while the main computer had the room: the screens stay the main's
//   ?role=room&roomstate=out       the app said only that this phone is signed out (4401, or refused on a return within ten minutes)
//   ?role=room&roomstate=desk      the main desk has the room (not built in the app yet): the keys rest under a band
const ROOM_OUT = {
  taken: ['Another phone is running this room now', 'This phone was signed out when it joined. To run the room again, ask them to leave first: the room’s code comes back on its screen once nobody is running it.'],
  released: ['This phone was signed out of the room', 'The room’s admin let the room go. Its code is on the room’s screen again.'],
  away: ['The room was let go', 'This phone was away for more than 10 minutes, so another phone could join with the room’s code.'],
  left: ['You left the room', 'To come back, use the code on the room’s screen.'],
  kept: ['You left the room', 'The main computer keeps the screens. To run the room again, use the room’s code once it is back on the screen.'],
  out: ['This phone isn’t running the room any more', 'To run it again, use the code on the room’s screen.'] };
function phRoomDraw() {
  const room = isRoom(), name = roomName(); document.body.classList.toggle('role-room', room);
  if (!room) { for (const id of ['phRoomOut', 'roomKeyWide']) { const e = $(id); if (e) e.remove(); } return; }
  const st = state.roomState || (REMOTE_MODE === 'app' ? '' : (/[?&]roomstate=(taken|released|away|left|kept|out|desk)/.exec(location.search) || [])[1] || ''); document.body.dataset.room = st;
  let band = $('phRoomBand'); if (!band) { band = document.createElement('div'); band.id = 'phRoomBand'; band.className = 'ph-roomband'; band.setAttribute('role', 'status'); document.querySelector('.main').prepend(band); }
  put(band, st === 'desk' ? html`<b>The main desk has this room</b><span>You can watch. The keys come back when the desk lets go.</span>` : '');
  // at a laptop's width the room's name is a key in the top bar, where Settings is for Control; it opens the same sheet
  { let k = $('roomKeyWide'); const home = document.querySelector('.top-right'); if (!k && home) { k = document.createElement('button'); k.id = 'roomKeyWide'; k.className = 'nbtn nkey room-key'; k.dataset.a = 'phRoom'; home.append(k); } if (k) put(k, html`<span class="rm-content">${name}</span><b class="mono">Room</b>`); }
  let out = $('phRoomOut'); const said = ROOM_OUT[st];
  if (!said) { if (out) out.remove(); return; }
  if (!out) { out = document.createElement('div'); out.id = 'phRoomOut'; out.className = 'ph-roomout'; out.setAttribute('role', 'alertdialog'); out.setAttribute('aria-labelledby', 'phRoomOutT'); document.body.append(out); }
  put(out, html`<main class="lg-card"><div class="lg-brand"><span class="mark"></span><b>SoftPresenter</b></div><p class="lg-what"><span class="rm-content">${name}</span></p>
    <h1 id="phRoomOutT" class="lg-h">${said[0]}</h1><p class="lg-p">${said[1]}</p>
    <a class="btn primary lg-go" href="${roomJoinAt()}">Type the Room’s Code</a></main>`);
}
A.phRoom = () => openSheet({ title: roomName(), body: html`<p class="ui-p">This device is running this room’s screens. Settings, and deleting what is kept on the box, need the password.</p><div class="ui-cards ph-room-cards">
    <button class="ui-card" data-a="phRoomLeave"><b>Leave This Room</b><span>This device stops running the room, and the room’s code comes back on its screen</span></button>
    <a class="ui-card" href="${roomLoginAt()}"><b>Sign In with the Password</b><span>For the room’s admin: everything, with settings</span></a></div>`, buttons: [{ t: 'Close' }] });
// Leaving with something showing would lock the room: the app lets a phone join only while nothing is on the screens, so nobody
// could take the room until an admin clears it (or the phone has been gone ten minutes). So the phone asks, and can clear first.
// What counts is what the app counts as it lets a phone join (remote.js, remoteOnAudience); the sample counts its own layers.
const phRoomShowing = () => REMOTE_MODE === 'app' ? remoteOnAudience() : anythingOn();
// While the main computer has the room (`status`'s room part: connected), its screens are the main's: this phone leaves without
// clearing, and without the question, since the app refuses a room phone's changes then and nothing of this phone's is on them.
// The card says the main keeps the screens (the owner, 16 December: "Clear All and Leave" is how hands change). The sample: ?roomstate=desk.
// Asked with a short wait: an app that doesn't answer within it counts as not driven by a main, and the usual question follows.
const phRoomMainHas = () => REMOTE_MODE === 'app'
  ? Promise.race([remoteSend(['status'], true).then(r => !!(r.ok && r.data && r.data.room && r.data.room.connected)), new Promise(done => setTimeout(() => done(false), 1500))])
  : Promise.resolve(document.body.dataset.room === 'desk');
A.phRoomLeave = () => { const go = kept => { closeSheet(); if (REMOTE_MODE === 'app') return remoteRoomLeave(kept); state.roomState = kept ? 'kept' : 'left'; phRoomDraw(); };
  if (state.roomAsking) return; state.roomAsking = true;      // a second tap while the app is asked does nothing
  phRoomMainHas().then(kept => { state.roomAsking = false;
  if (kept) return go(true);
  if (!phRoomShowing()) return go(false);
  openSheet({ title: 'Something is on the screen', body: html`<p class="ui-p">Nobody can join this room while something is showing. If you leave now, the screen stays as it is until an admin clears it.</p>`,
    buttons: [{ t: 'Cancel' }, { t: 'Clear All and Leave', primary: true, f: () => {
      if (REMOTE_MODE !== 'app') { A.clear(['all']); go(false); return; }
      // the page's usual Clear All, and its answer waited for: a phone leaves only once the screens are clear, or at once when the
      // main computer took the room meanwhile (the refusal says so in its data), leaving the screens to it
      remoteSend(['clear', 'all'], true).then(r => { if (r.ok) return go(false); if (r.data && r.data.main_in_control) return go(true); refuse(r.text || 'SoftPresenter said no.'); }); } }] }); }); };
// Settings on the phone: the sections as a list (reached from Screen), each opening as a page, with a way back in the top row.
// The pages are the computer's own, laid out for a narrow screen.
function phSetBackKey() { const b = document.querySelector('.ph-back-svc button'); if (!b) return; const set = document.body.classList.contains('ph-set'), page = set && state.phTab === 'slides';
  b.dataset.a = set ? 'phSetBack' : 'phTab:playlist'; const nm = !set ? 'Service' : page ? 'Settings' : 'Screen'; b.setAttribute('aria-label', 'Back to ' + nm); put(b, html`${I.prev}<b>${nm}</b>`); b.dataset.drawn = '1'; }
function phSetLeave() { document.body.classList.remove('ph-set'); if (state.mode === 'settings') { state.mode = 'show'; render(); } phSetBackKey(); }
A.phSettings = () => { if (phAtComputer()) return; state.mode = 'settings'; document.body.classList.add('ph-set'); render(); phGo('playlist'); phSetBackKey(); };
// Only what a phone can sensibly set is listed there. The rest is the computer's business (its keyboard, its terminal, its
// folders) or needs room a phone does not have (the table of groups).
// Phone remote is left to the computer too: its switch, port and "forget every device" could shut out the phone that set them.
const PH_SET = ['Screens', 'AirPlay', 'Sound', 'Slides', 'Language', 'Integrations', 'About'];
function phSetMark() { for (const b of document.querySelectorAll('#left [data-a^="section:"]')) b.classList.toggle('ph-not', !PH_SET.includes(b.dataset.a.slice(8))); for (const g of document.querySelectorAll('#left .st-navg')) g.classList.toggle('ph-not', !g.querySelector('[data-a^="section:"]:not(.ph-not)')); }
A.phSetBack = () => { if (state.phTab === 'slides') { phGo('playlist'); phSetBackKey(); } else { phSetLeave(); phGo('live'); } };
{ const sec0 = A.section; A.section = (args, el, ev) => { sec0(args, el, ev); if (document.body.classList.contains('ph-set')) { phGo('slides'); phSetBackKey(); const c = document.querySelector('.center'); if (c) c.querySelectorAll('*').forEach(e => { if (e.scrollTop) e.scrollTop = 0; }); } }; }
// Reorder or Remove: the service's items as rows with Up, Down and Remove. Undo takes a change back (in the sample).
A.phEdit = () => { if (onApp() && !remoteMay('change') && phAtComputer()) return; state.phEdit = !state.phEdit; document.body.classList.toggle('ph-editing', !!state.phEdit); state.phEditUndo = 0; phEditDraw(); };
function phEditDraw() {
  document.body.classList.toggle('ph-editing', !!state.phEdit && state.src.type === 'pl');
  if (!state.phEdit || state.src.type !== 'pl') { const e = $('phEdit'); if (e) e.remove(); return; }
  if (!$('phEdit')) { const e = document.createElement('div'); e.id = 'phEdit'; e.className = 'ph-edit'; $('left').prepend(e); }
  const items = playlist().items, nameOf = it => (decks().find(d => d.key === it.id) || {}).title || it.name || '';
  put('phEdit', html`<div class="ph-ed-h"><b class="rm-content">${playlist().name}</b>${state.phEditUndo ? html`<button class="btn" data-a="phEditUndo">Undo</button>` : ''}<button class="btn primary" data-a="phEdit">Done</button></div>
    ${items.length ? items.map((it, n) => html`<div class="ph-ed-row ${it.kind === 'header' ? 'head' : ''}"><span class="t rm-content">${nameOf(it)}</span>
      <button data-a="phMove:${it.id},-1" aria-label="Move up" ${{ disabled: n === 0 }}><span aria-hidden="true">↑</span><b>Up</b></button><button class="dn" data-a="phMove:${it.id},1" aria-label="Move down" ${{ disabled: n === items.length - 1 }}><span aria-hidden="true">↓</span><b>Down</b></button><button class="rm" data-a="phRemove:${it.id}">Remove</button></div>`) : html`<p class="ui-p">Nothing in this service yet.</p>`}`);
}
// (On a page that runs the app nothing here takes a change back, so there is no Undo and the app is asked before one is taken out.)
const phEditDid = () => { if (!onApp()) state.phEditUndo = (state.phEditUndo || 0) + 1; };
A.phMove = ([id, by]) => { const L = playlist().items, i = L.findIndex(x => x.id === id), j = i + +by; if (i < 0 || j < 0 || j >= L.length) return; moveItems([id], j); phEditDid(); phEditDraw(); };
A.phRemove = ([id]) => { removeItems([id]); if (onApp()) return; state.itemPick = []; phEditDid(); render(); phEditDraw(); };      // never the song itself: it stays in the library
A.phEditUndo = () => { if (!state.phEditUndo) return; A.undo(); state.phEditUndo--; render(); phEditDraw(); };
// Edit on the slides page: while it is on, tapping a slide opens its words to change and nothing goes on screen.
A.phWords = () => { if (!state.phWords && phAtComputer()) return; state.phWords = !state.phWords; document.body.classList.toggle('ph-words-edit', !!state.phWords); const k = document.querySelector('.ph-edkey'); if (k) { k.classList.toggle('on', !!state.phWords); k.setAttribute('aria-pressed', String(!!state.phWords)); k.textContent = state.phWords ? 'Done' : 'Edit'; } };
const phWordsOn = () => !!state.phWords && matchMedia(PH_QUERY).matches;
{ const go0 = A.go; A.go = (args, el, ev) => phWordsOn() ? A.phSlideEdit(args) : go0(args, el, ev); }
// On the phone a tap on Audience or Stage asks before it switches those screens off: one tap there switched every audience (or
// stage) screen, and the two keys sit at the top beside the find box, where a thumb lands by mistake. Switching them on again is
// one tap (the owner, 22 December). Switch Off sits on the left and Cancel on the right, where Next is, so a tap meant for Next
// cancels; and it sends off whatever happened meanwhile (someone at the computer may have switched them), never a toggle. A key
// of a keyboard (⇧⌘1, ⇧⌘2) still switches at once.
{ const out0 = A.out, ASK = {
    audience: ['Switch the audience screens off?', 'The congregation sees nothing on them until they are switched on again.'],
    stage: ['Switch the stage screens off?', 'The people on the stage see nothing on them until they are switched on again.'] };
  const off = (k, args, el, ev) => { if (typeof REMOTE !== 'undefined' && REMOTE.on) return remoteSend([k, 'off']); if (state[k]) out0(args, el, ev); };
  A.out = (args, el, ev) => { const k = args[0], ask = ASK[k];
    if (!ask || !el || !state[k] || !document.body.classList.contains('ph2') || !PH_NARROW.matches) return out0(args, el, ev);
    openSheet({ cls: 'ph-ask-off', title: ask[0], body: html`<p class="ui-p">${ask[1]}</p>`, buttons: [{ t: 'Switch Off', primary: true, f: () => off(k, args, el, ev) }, { t: 'Cancel' }] }); }; }
{ const at0 = A.goAt; A.goAt = (args, el, ev) => { if (!phWordsOn()) return at0(args, el, ev); const d = deckByKey(args[0]); return A.phSlideEdit([args[0], d ? d.seq[+args[1]] : -1]); }; }      // a group sung again is the same slide
for (const k of ['media', 'playMp']) { const f0 = A[k]; A[k] = (args, el, ev) => phWordsOn() && state.phTab === 'slides' ? refuse('Only a song’s slides have words to change here.') : f0(args, el, ev); }
const phWordsOff = () => { if (!state.phWords) return; state.phWords = false; document.body.classList.remove('ph-words-edit'); const k = document.querySelector('.ph-edkey'); if (k) { k.classList.remove('on'); k.setAttribute('aria-pressed', 'false'); k.textContent = 'Edit'; } };
A.phSlideEdit = ([key, n]) => { const d = deckByKey(key), sl = d && d.slides[+n]; if (!sl || !d.song) return refuse('Only a song’s slides have words to change here.');
  const box = sl.objects.find(o => o.role === 'main') || sl.objects.find(o => o.kind === 'text' && !o.linked); if (!box) return refuse('This slide has no words.');
  openSheet({ title: `${sl.group || 'Slide'} · ${d.title}`, body: html`<label class="ui-f"><span class="cap">Words</span><textarea class="field ph-words-box" id="phWordsBox" rows="6" spellcheck="true">${box.text || ''}</textarea></label>`,
    buttons: [{ t: 'Cancel' }, { t: 'Save', primary: true, f: () => { const v = $('phWordsBox').value.replace(/\s+$/, ''); if (v !== box.text) mutate(() => { box.text = v; }); } }] }); };
// The Bible on the phone: type a reference or pick a book and a chapter, then tap a verse to put it on screen. Next and Prev
// read on through the chapter, as at the computer. A passage goes into the service from the same page.
const phB = () => state.phB || (state.phB = { step: 'verses', test: 'nt' });
A.phBible = () => { phGo('bible'); phBibleDraw(); };
// PROPOSED, 21 December (the owner: "Yes, please build this ... Put it inside Service, as a key with the word Bible"): the Bible
// on the remote page. A reference typed in any of the app's languages (John 3:16, Johannes 3,16, Иоанна 3:16) is looked up with
// bible text alone, which leaves the Bible page at the computer as it is; its verses are listed in the translations the computer
// has chosen, and nothing reaches the screens until a verse is tapped or Show is (bible … --show, sent from those only). It sends back the mark that
// came with the passage (--expect): what the same words name can change at the computer meanwhile, and the app then puts nothing up.
// The translations are not listed apart: bible rows is refused to a phone, and the reply names the ones it used.
const phBRemote = () => typeof REMOTE !== 'undefined' && REMOTE.on;
// found: the passage open here. want: the one being looked up, until its answer comes or NO_ANSWER has passed. wire: a look-up
// the app hasn't answered. Only one is ever sent at a time, or look-ups given up on would take the places Next needs (remoteSend).
// hold: a passage this page looked up again by itself has just come, and may be another: Show waits PH_B_HOLD, so that the second
// tap of a double tap on the Show before it can't put it up unread.
// listed: the passage whose verses are drawn. shifted: when the lines over them last grew or went away, which moves every verse (headed: their height).
const phBR = () => state.phBR || (state.phBR = { recent: [], found: null, want: null, wire: false, hold: false, why: '' }), PH_B_HOLD = 1000, PH_B_SHIFT = 300;
// One state for the phone's page and the wide one (bible-remote.js), each with its own field; what is typed is kept while the wide page is away.
const phBField = () => state.mode === 'bible' ? $('bRef') : $('phBRef'), phBRedraw = () => state.mode === 'bible' ? brDraw() : phBibleDraw();
const phBSet = v => { phBR().typed = v; for (const f of [$('bRef'), $('phBRef')]) if (f && f.value !== v) f.value = v; };
const phBTyped = () => { const f = phBField(); return (f ? f.value : phBR().typed || '').trim(); };
// Show is there only for the passage the field names, and never while one is looked up: no answer can change it under a thumb.
// The Bible page is open, on a phone or wide: the Service behind it isn't seen, so no key may act on its open item or what is picked there.
const phBOpen = () => phBRemote() && (state.mode === 'bible' || (state.mode === 'show' && phApp() && state.phTab === 'bible'));
// What puts a passage up. On a phone, Show does; Space and what a clicker sends do too with nothing on screen (HomeState::bible_step, pick_key).
// On the wide page a verse has a ring: the first of the passage found, or the one clicked, until it has gone up; and that of the passage
// open whenever nothing is on screen. Enter puts up the verse ringed (picked: found, and not up since); Space and a clicker do only while
// nothing is on screen, and are Next otherwise, so a song is finished with a reading ringed (pick_key, in running.rs). The arrows, Previous and the Next key on the page never put a passage up.
// m.sent: a Show is on its way, so a press now is a Next behind it.
// A key pressed there while nothing is up, or while a Show waits for its answer, acts once: its repeats do nothing until it is let
// go, or a Space held a moment too long would put the passage up and run on through the chapter.
const phBRepeats = (e, does) => { if (!e) return false; const m = phBR(); if (!e.repeat) m.held = phBOpen() && (!state.on || !!m.sent); return e.repeat && !!m.held; };
// Next is dim while all it does is say how to put a passage up
// The Bible place of the four-place view is where the person is (the tab), not a mode left over from before
const phBHere = () => phLinesHere() ? phBRemote() && state.phTab === 'bible' : phBOpen();
const phBDim = () => document.body.classList.toggle('next-held', phBHere() && !state.on);
const PH_B_HELD = 'Look up a passage and press Show to put it on screen.';
const phBRing = () => state.mode === 'bible' && phBReady() && (!!phBR().picked || !state.on);
// The key pressed puts the passage up: Space, or what a clicker sends
const phBPuts = e => !!e && !/^Arrow/.test(e.key) && phBOpen() && phBReady() && !phBR().sent && !state.on;
const phBReady = () => { const m = phBR(); return !!m.found && !phBLooks() && !m.hold && phBTyped() === m.found.passage; };
const phBSay = (m, why) => { m.why = why; m.off = REMOTE.status !== 'on'; };      // off: said for want of a connection, so it goes once there is one
const phBNew = (m, why) => { m.why = why; m.hold = true; setTimeout(() => { m.hold = false; phBRedraw(); }, PH_B_HOLD); };
const phBMind = m => { if (m.off && REMOTE.status === 'on') { m.off = false; m.why = ''; } };
// again: why the page looks it up by itself, said beside what comes. words: words to find in the verses (bible search), not a reference
const phBLeave = () => { const f = phBField(); if (f) f.blur(); };
// show: the wish to put it up as soon as it is found (a verse clicked: brShow), told once whether it was. It belongs to this one
// look-up: another in its place, or anything pressed meanwhile (remotePressed), ends it.
// tap: a verse of the passage open, tapped on a phone (phBTap): looked up for its mark alone, so the passage, its name in the field and
// the place in the list stay as they are.
const phBLooks = () => { const w = phBR().want; return w && !w.tap ? w : null; };
const phBTell = (w, found) => { const show = w && w.show; if (!show) return; w.show = null; show(found); }, phBDrop = () => phBTell(phBR().want, false);
function phBAsk(ref, again = '', words = false, show = null, tap = false) {
  if (again && $('hint')) $('hint').classList.remove('on');      // said on the page itself, not over the tabs as well
  brNow.clicked = brNow.asked = null; phBDrop(); phBR().books = null; const m = phBR(), w = m.want = { ref, again, words, show, tap }; m.why = ''; if (!tap) { m.ring = ''; phBSet(ref); } phBRedraw();      // the field keeps the keyboard until something is found: in a look-up that fails, ← then moves in what was typed and not on the screens
  setTimeout(() => { if (m.want !== w) return; m.want = null; phBTell(w, false); if (w.tap) refuse(NO_ANSWER_SAID); else phBSay(m, NO_ANSWER_SAID); phBRedraw(); }, NO_ANSWER);      // of a verse tapped it is said by the finger: the page's top may be far up
  phBSend(m);
}
// In the view of four places a passage is read in its whole chapter: Next goes on through the chapter, so what it brings is on the list. The
// look-up is still the passage's own (its reference and mark), so what goes up and what Next does then stay as they are. It is read alone
// when it runs over two chapters, or when the chapter's words aren't the same as its own.
function phBWhole(w, r) {
  const d = r.ok && r.data, p = !w.words && !w.tap && phLinesHere() && d && Array.isArray(d.slides) && d.slides.length ? brPlace(d.passage) : null, ref = p && `${p.book} ${p.chapter}`;
  const now = phBR().want; if (!p || ref === w.ref || !now || now.ref !== w.ref) return r;      /* nobody waits for it any more, or its name is the chapter's */
  return remoteSend(['bible', 'text', ref], true).then(c => { const whole = c.ok && c.data; return whole && Array.isArray(whole.slides) && brHolds(whole, d) ? { ...r, data: { ...d, whole } } : r; });
}
function phBSend(m) {
  const w = m.want; if (!w || m.wire) return; m.wire = true;
  remoteSend(['bible', w.words ? 'search' : 'text', w.ref], true).then(r => phBWhole(w, r)).then(r => { m.wire = false;
    if (!m.want) return;      // given up on
    if (m.want.ref !== w.ref || m.want.words !== w.words) return phBSend(m);      // another was asked for meanwhile: its turn
    const asked = m.want; m.want = null; const d = r.ok && r.data, found = !!d && Array.isArray(d.slides) && d.slides.length > 0;
    if (asked.tap) { if (!found) refuse(r.text || BR_CHANGED); phBTell(asked, found ? d : null); return phBRedraw(); }
    if (w.words) { if (Array.isArray(d) && d.length) m.hits = { words: w.ref, verses: d }, phBTyped() === w.ref && phBLeave(); else phBSay(m, r.text || 'Nothing found'); return phBRedraw(); }
    if (found) { const of = d.whole || d, own = d.passage || w.ref, passage = of.passage || own;
      if (phBTyped() === w.ref) { phBSet(passage); phBLeave(); } m.hits = null;      // unless something else is being typed
      m.picked = true; m.found = { ref: w.ref, mark: d.mark, passage, bibles: d.bibles || [], slides: of.slides }; m.recent = [{ ref: w.ref, passage: own }, ...m.recent.filter(x => x.passage !== own && x.ref !== w.ref)].slice(0, 5);
      if (w.again) phBNew(m, w.again); }
    else phBSay(m, !r.ok && r.text ? r.text : `Nothing was found for “${w.ref}”. Type a book, a chapter and a verse.`);      // the passage open stays open
    phBRedraw(); if (state.mode !== 'bible') { phBTop(); if (found && d.whole) phBSight(m, d); } phBTell(asked, found); });
}
A.phBLook = ([n]) => { const past = n ? phBR().recent[+n] : null, ref = past ? past.ref : phBTyped(); if (!ref) return; if (!past && state.mode === 'bible') brLook(ref); else phBAsk(ref); };
// The first verse of the passage looked up is brought into sight in its chapter; at the chapter's start the page stays at its top
// What scrolls is the list under the field held upright, and the whole page of the Bible held sideways (styles.css, ph-b-list).
const phBTop = () => { phBR().at = 0; for (const e of [$('phBible'), $('phBList')]) if (e) e.scrollTop = 0; };
const phBScrolls = () => { const e = $('phBList'); return e && getComputedStyle(e).display !== 'contents' ? e : $('phBible'); };
// Turning the phone changes which of the two scrolls: the first verse in sight (m.at, by its number in the list) comes to the top again.
document.addEventListener('scroll', e => { const m = phBR(), box = e.target; if (!$('phBMid') || box !== phBScrolls() || (m.scrolls || box.id) !== box.id) return; m.scrolls = box.id;
  const rows = document.querySelectorAll('#phBMid .ph-b-v'), top = box.getBoundingClientRect().top + 1; let a = 0, z = rows.length; while (a < z) { const n = (a + z) >> 1; if (rows[n].getBoundingClientRect().bottom > top) z = n; else a = n + 1; }
  m.at = Math.min(a, Math.max(0, rows.length - 1)); }, { capture: true, passive: true });
window.addEventListener('resize', () => { const m = phBR(), box = $('phBMid') && phBScrolls(); if (!box || !box.clientHeight || !m.scrolls || m.scrolls === box.id) return; m.scrolls = box.id;
  const n = m.at || 0, row = n && document.querySelectorAll('#phBMid .ph-b-v')[n]; m.shifted = Date.now(); if (row) row.scrollIntoView({ block: 'start' }); else phBTop(); });
function phBSight(m, d) { const n = phBRows(m.found).findIndex(row => row.group === d.slides[0].group), el = n > 0 && document.querySelectorAll('#phBMid .ph-b-v')[n]; if (el) { el.scrollIntoView({ block: 'center' }); m.shifted = Date.now(); } }
// What sends --show: a verse tapped (phBTap) or the key Show on a phone, and a verse clicked or put up by a key on the wide page (brShow). As with a slide tapped (go, in remote.js), a Next
// pressed before the app answers already means the passage: it waits for the answer and goes on from there, and is dropped if the
// passage wasn't put up. settle: the wait begun when a verse was clicked, before its look-up; at: when that was. tap: the verse tapped on a phone, put up in place of the passage open.
function phBHold() { const m = phBR(), sent = m.sent = {}, settle = remoteHold(() => { if (m.sent === sent) m.sent = null; });
  REMOTE.stepAgain = 0; return r => settle(r, !r.ok); }
function phBPut(settle, at = Date.now(), tap = null) { if (!tap && !phBReady()) return settle && settle({ ok: false });
  const m = phBR(), f = tap || m.found, behind = settle ? [REMOTE.stepAgain, REMOTE.stepAgainAt] : [0, 0]; settle = settle || phBHold(); m.why = ''; phBRedraw(); state.cue = null; remoteOpen('shown');
  const sent = remoteSend(['bible', f.ref, '--show', '--expect', f.mark], false, at); [REMOTE.stepAgain, REMOTE.stepAgainAt] = behind;      // a Next pressed since the click still waits
  return sent.then(r => { if (!r.ok) remoteOpen(''); else if (tap) m.ring = ''; else if (m.found === f) m.picked = false; settle(r); phBRedraw();      // it has gone up: its ring goes
    if (r.code === 'changed' && (tap ? m.found === tap.of : m.found === f) && phBReady()) phBAsk(m.found.ref, r.text); }); }      // the words now name something else: it is shown here, never put up
A.phBShow = (args, el, ev) => { if (ev) brNow.showed = { at: Date.now(), x: ev.clientX, y: ev.clientY }; return phBPut(); };      // the key goes once a verse listed is up: the second tap of a double tap lands on nothing
// A verse of the passage open, tapped on a phone: as a click on the wide page's (A.brVerse), and by its rules for what a tap is (brPlain),
// so a finger that moved, or that only stopped the list, shows nothing. Where Show a slide with is A Double-Click, or isn't told,
// the first tap rings the verse and the next on the same one puts it up. What goes up is what was read here: its words, by the mark of its own look-up.
A.phBTap = ([n], el, ev) => {
  const m = phBR(), of = m.found, row = of && phBRows(of)[+n], at = Date.now(), showed = brNow.showed, moved = brPress.at - (m.shifted || 0); if (!row || !brPlain(el, ev) || !phBMay()) return;
  if (m.listed !== of || m.hold || (moved >= 0 && moved < PH_B_SHIFT)) return;      // what the finger is on isn't what would go up: another passage has come under it, or one looked up again that is still to be read, or the list has just moved
  if (showed && at - showed.at <= BR_CLICK.within && Math.hypot(ev.clientX - showed.x, ev.clientY - showed.y) <= brPress.still) return;
  const ref = brRef(row, row); brNow.showed = null;
  if (!brOneClick() && m.ring !== ref) { m.ring = ref; m.ringUp = phBUp(); return phBRedraw(); }
  brNow.showed = { at, x: ev.clientX, y: ev.clientY }; const settle = phBHold();      // a Next pressed from here on waits
  phBAsk(ref, '', false, d => {
    if (d && m.found === of && brAsRead(d, row)) return phBPut(settle, at, { ref, mark: d.mark, of });
    settle({ ok: false }); if (d && m.found === of) { if (phBReady()) phBAsk(of.ref, BR_CHANGED); else refuse(BR_CHANGED); } }, true);
};
A.phBAgain = () => { const m = phBR(); m.want = m.hits = null; m.why = ''; m.picked = true; phBSet(m.found.passage); phBRedraw(); };
// Its key says where it goes, as ‹ Service does: "Back" is Prev's word in German, Russian and Ukrainian, and Prev changes the screens.
A.phBBack = () => { const m = phBR(); m.found = null; m.ring = ''; m.why = ''; phBibleDraw(); };
// What Next does while a passage is on screen, from what the app says of it (`next` in the live part). Shown from here, a
// passage goes on through its whole chapter (the app names it so, "John 3:1-36"), but not when it is made as one slide or runs over
// two chapters. An item lined up here is what Next starts, after the verses of a passage from outside the playlist.
function phBNext() {
  const L = REMOTE.parts.live || {}, on = L.live, nx = L.next, outside = !Number.isInteger(L.live_item); if (!on || on.kind !== 'passage') return null;
  if (nx && nx.kind === 'slide' && nx.title === on.song && (outside || !REMOTE.lined)) return { chapter: outside && /\s\d+[:,]1-\d+$/.test(on.song), name: nx.group || on.song, words: nx.words || '' };
  if (REMOTE.lined) { const d = decks().find(x => x.key === state.openItem); return d && d.title ? { name: d.title } : null; }
  return !nx ? null : nx.kind === 'end' ? { end: true } : nx.kind === 'slide' ? { name: [nx.title, nx.group].filter(Boolean).join(' · '), words: nx.words || '' } : null;
}
// "От Иоанна 3:16" → 16, "John 3:16-18 (KJV)" → 16-18, "John 3:36-4:2" → 36-4:2; a name with no such end is shown whole
const phBVerseOf = group => { const s = String(group || '').replace(/\s*\([^()]*\)$/, ''), m = /\d[:,](\d+(?:-\d+(?:[:,]\d+)?)?)$/.exec(s); return m ? m[1] : s; };
// A slide's words end with its references ("John 3:16", or two side by side), after every translation's words
const phBIsRef = line => line.split('  ·  ').every(x => /^\S.{0,40} \d+[:,]\d+(-\d+([:,]\d+)?)?( \([^()]*\))?$/.test(x));
// The words on the screens, while they are a passage's
const phBUp = () => { const on = (REMOTE.parts.live || {}).live; return on && on.kind === 'passage' ? on.words : null; };
// The chapter on the screens, when the passage is no item of the playlist in front ("John 3:1-36" → "John 3"): its slides are on no list
// of the Service's, so the key over them opens it on the Bible page. One over two chapters opens the first.
const phBChapter = () => { const L = REMOTE.parts.live || {}, on = L.live; return REMOTE.on && on && on.kind === 'passage' && !Number.isInteger(L.live_item) ? String(on.song || '').replace(/(\d)[:,]\d.*$/, '$1') : ''; };
A.phBUpOpen = () => { const ref = phBChapter(); if (!ref) return A.phTab(['slides']); A.phBible();
  phBAsk(ref, '', false, found => { const on = found && document.querySelector('#phBMid .live'); if (on) on.scrollIntoView({ block: 'center' }); }); };      // opened at the verse on the screens
// The verses of the passage open, a key each: one long enough for several slides is one verse. Whoever may not change the screens now (a
// room's phone while the main desk has the room) reads them, and has no key that does nothing.
const phBRows = f => brRowsOf(f, f), phBMay = () => !(isRoom() && document.body.dataset.room === 'desk');
// A verse's lines, a translation's each, read on from slide to slide; then the last slide's own references
const phBLines = row => { const said = row.slides.map(sl => brWords(sl.words)), refs = String(row.slides[row.slides.length - 1].words || '').split(' / ').filter(phBIsRef);
  return [...Array.from({ length: Math.max(...said.map(l => l.length)) }, (_, n) => said.map(l => l[n] || '').filter(Boolean).join(' ')), ...refs]; };
const phBNextSays = nx => nx.end ? html`<span>This is the end: Next changes nothing.</span>` : html`<span>${nx.chapter ? 'Next goes on through the chapter:' : 'Next:'}</span> <b class="rm-content">${nx.name}</b>${nx.words ? html`<em class="rm-content">${nx.words}</em>` : ''}`;
// Each part is drawn again only when what it says has changed: a change from the app never replaces a key under a finger.
function phBPart(id, says, draw) { const el = $(id), sig = JSON.stringify(says); if (el.said === sig) return; el.said = sig; put(el, draw()); }
function phBibleRemoteDraw() {
  const box = $('phBible'), m = phBR(), f = m.found;
  if (!$('phBMid')) { box.classList.add('ph-b-rm');
    put(box, html`<div class="ph-b-find"><input class="field" id="phBRef" placeholder="John 3:16" autocomplete="off" autocapitalize="words" enterkeyhint="search" aria-label="A book, chapter and verse"><button class="btn primary" data-a="phBLook"></button></div>
      <div class="ph-b-list" id="phBList"><div id="phBHead"></div><div id="phBMid"></div><div id="phBFoot"><div id="phBNext"></div><div id="phBShow"></div></div></div>`);
    $('phBRef').value = m.typed || ''; $('phBRef').addEventListener('input', () => { phBSet($('phBRef').value); phBibleDraw(); }); }
  phBMind(m);
  const key = box.querySelector('[data-a="phBLook"]'), looks = phBLooks(), looking = !!looks, says = looking ? 'Looking…' : 'Look Up';
  key.disabled = looking && phBTyped() === looks.ref; if (key.said !== says) { key.said = says; key.textContent = says; }
  const other = !!f && phBTyped() !== f.passage;
  if (phLinesHere()) phBPart('phBHead', [4, m.why, f && [f.passage, f.bibles], other, m.books], () => [m.why ? html`<p class="ph-b-why" role="status">${m.why}</p>` : '',
    html`<div class="pn-ph">${m.books ? html`<button class="pn-back" data-a="pnBooks:shut">${I.prev}<span>Bible</span></button>` : f && other ? html`<button class="pn-back" data-a="phBAgain">${I.prev}<span class="rm-content">${f.passage}</span></button>` : f ? html`<b><span class="rm-content">${f.passage}</span> <small class="rm-content">${f.bibles.map(b => String(b).toUpperCase()).join(' · ')}</small></b>` : html`<b>Bible</b>`}${m.books ? '' : html`<button class="pn-key" data-a="pnBooks">Books</button>`}</div>`]);
  else phBPart('phBHead', [m.why, f && [f.passage, f.bibles], other], () => [m.why ? html`<p class="ph-b-why" role="status">${m.why}</p>` : '',
    f ? other ? html`<button class="ph-b-up" data-a="phBAgain"><b class="rm-content">${f.passage}</b><span>Open Again</span></button>`
      : html`<button class="ph-b-up" data-a="phBBack">${I.prev}<span class="ph-b-back">Bible</span><span class="ph-b-name"><b class="rm-content">${f.passage}</b><span class="rm-content">${f.bibles.map(b => String(b).toUpperCase()).join(' · ')}</span></span></button>` : '']);
  const high = $('phBHead').offsetHeight; if (m.headed !== undefined && m.headed !== high) m.shifted = Date.now(); m.headed = high;
  const up = phBUp(), rows = f ? phBRows(f) : [], may = phBMay(), one = brOneClick(), said = r => r.slides.some(sl => sl.words === up), exact = !!up && rows.some(said), on = exact ? said : brOn, listed = rows.some(on);      // by its reference too, where two verses read alike
  if (m.ring && up !== m.ringUp && rows.some(r => on(r) && brRef(r, r) === m.ring)) m.ring = '';      // up since, from anywhere: its ring is spent
    const four = phLinesHere(), books = four && !!m.books;
  m.listed = books ? null : f; phBPart('phBMid', books ? ['books', m.books, UI.lang] : f ? [f.slides, up, m.ring, may] : m.recent, () => books ? phBBooksHtml(m.books) : f
    ? html`<div class="ph-b-vs">${rows.map((row, n) => { const says = html`<i class="rm-content">${row.label}</i><span class="rm-content">${phBLines(row).map(t => html`<span class="ph-b-line ${phBIsRef(t) ? 'ref' : ''}">${t}</span>`)}</span>`, cls = `ph-b-v ph-b-v-read ${on(row) ? 'live' : ''} ${m.ring && brRef(row, row) === m.ring ? 'cued' : ''}`;
      return may ? html`<button class="${cls}" data-a="phBTap:${n}" data-ref="${brRef(row, row)}">${says}</button>` : html`<div class="${cls}">${says}</div>`; })}</div>`
    : html`<p class="ph-b-note">Type a book, a chapter and a verse in any of the app’s languages, such as John 3:16 or Johannes 3,16. The verses come in the translations chosen at the computer.</p>
      ${m.recent.length ? html`<div class="ph-b-recent"><span class="cap">Looked up</span>${m.recent.map((r, n) => html`<button class="ph-row-key" data-a="phBLook:${n}" data-ref="${r.ref}"><span class="rm-content">${r.passage}</span>${I.next}</button>`)}</div>` : ''}`);
  // Show puts up the passage from its first verse, and is there until one of the verses listed is on the screens: Next goes on from it then
  const nx = phBNext(), ready = !four && phBReady() && may && !listed;      // the phone: a verse goes up by its own tap
  if (four) phBPart('phBNext', [!!f && may && !books, one, 4], () => f && may && !one && !books ? html`<p class="ph-b-note">Tap a verse, then tap it again to show it.</p>` : '');      /* where one tap shows a verse the list needs no words */
  else phBPart('phBNext', [nx, !!f && may, one], () => [f && may ? html`<p class="ph-b-note">${one ? 'Tap a verse to show it.' : 'Tap a verse, then tap it again to show it.'}</p>` : '', nx ? html`<p class="ph-b-next">${phBNextSays(nx)}</p>` : '']);
  phBPart('phBShow', ready && f.passage, () => ready ? html`<button class="ph-b-show" data-a="phBShow"><b>Show</b><span class="rm-content">${f.passage}</span></button>` : '');
}
A.phBStep = ([st, t]) => { Object.assign(phB(), { step: st }, t ? { test: t } : {}); phBibleDraw(); };
const phBLook = r => { if (!r || r.missing) return refuse(`This sample only has ${BIBLE_SAMPLE}`); lookUp(r, true); phB().step = 'verses'; phBibleDraw(); const b = $('phBible'); if (b) b.scrollTop = 0; };
A.phBRef = () => { const v = ($('phBRef') || {}).value || ''; if (!v.trim()) return; const r = parseRef(v); if (!r) return refuse('Type a book, a chapter and a verse, like John 3:16'); phBLook(r); if (r && !r.missing && /[:.,]\s*\d|\d\s+\d/.test(v)) { const e = document.querySelector(`.ph-b-v[data-a="phBVerse:${r.from}"]`); if (e) e.scrollIntoView({ block: 'center' }); } };
A.phBBook = ([code]) => { const b = BOOKS.find(x => x[0] === code || x.code === code); phB().book = b.name || b[1]; phB().n = b.chapters || b[2]; phB().step = 'chapters'; phBibleDraw(); };
A.phBChap = ([c]) => phBLook(parseRef(`${phB().book} ${c}`));
A.phBTurn = ([by]) => { const r = B().ref; phBLook(parseRef(`${r.book} ${r.chapter + +by}`)); };
A.phBVerse = ([v]) => { const r = B().ref; v = +v; B().opts.per = 'verse'; lookUp({ ...r, from: v, to: v }, true); const d = bibleDeck(), at = Math.max(0, d.slides.findIndex(sl => sl.v === v)); state.cue = null; go('bible', at); phBibleDraw(); };
A.phBAdd = () => { const r = B().ref, vs = chapterVerses(r.book, r.chapter), opt = sel => vs.map(v => html`<option value="${v}" ${{ selected: v === sel }}>${v}</option>`), on = state.live && state.live.deck === 'bible' && state.on ? (bibleDeck().slides[state.live.s] || {}).v : null;
  openSheet({ title: `Add from ${r.book} ${r.chapter}`, body: html`<div class="ph-b-range"><label class="ui-f"><span class="cap">From verse</span><select class="field" id="phBFrom">${opt(on || vs[0])}</select></label><label class="ui-f"><span class="cap">To verse</span><select class="field" id="phBTo">${opt(on || vs[vs.length - 1])}</select></label></div>`, note: `It goes to the end of ${playlist().name}`,
    buttons: [{ t: 'Cancel' }, { t: 'Add to the Service', primary: true, f: () => { const a = +$('phBFrom').value, b = +$('phBTo').value, p = { book: r.book, chapter: r.chapter, from: Math.min(a, b), to: Math.max(a, b) }, pl = playlist();
      if (pl.items.some(it => it.kind === 'passage' && samePassage(it.passage, p))) return refuse(`${refTitle(p)} is already in ${pl.name}`), false;
      mutate(() => { pl.items.push({ id: newId('it'), kind: 'passage', passage: p }); }); toast(`${refTitle(p)} added to ${pl.name}`); } }] }); };
function phBibleDraw() {
  if (waits(phBibleDraw)) return;
  let box = $('phBible'); if (!box) { box = document.createElement('div'); box.id = 'phBible'; box.className = 'ph-bible'; document.querySelector('.main').append(box); box.addEventListener('keydown', e => { if (e.key === 'Enter' && e.target.id === 'phBRef') { e.preventDefault(); if (phBRemote()) A.phBLook([]); else A.phBRef(); } }); }
  if (phBRemote()) return phBibleRemoteDraw();
  const m = phB(), r = B().ref, bk = x => ({ code: x.code || x[0], name: x.name || x[1], n: x.chapters || x[2] });
  const find = html`<div class="ph-b-find"><input class="field" id="phBRef" placeholder="John 3:16" autocomplete="off" autocapitalize="words" enterkeyhint="go" aria-label="A book, chapter and verse"><button class="btn primary" data-a="phBRef">Go</button></div>`;
  if (m.step === 'books') { const all = BOOKS.map(bk), ot = all.slice(0, 39), nt = all.slice(39), list = m.test === 'ot' ? ot : nt;
    return put('phBible', html`${find}<div class="ph-b-seg" role="group" aria-label="Testament"><button class="${m.test === 'ot' ? 'on' : ''}" data-a="phBStep:books,ot">Old Testament</button><button class="${m.test !== 'ot' ? 'on' : ''}" data-a="phBStep:books,nt">New Testament</button></div>
      <div class="ph-b-books">${list.map(b => html`<button data-a="phBBook:${b.code}" class="${b.name === r.book ? 'on' : ''}">${b.name}</button>`)}</div>`); }
  if (m.step === 'chapters') return put('phBible', html`${find}<button class="ph-b-up" data-a="phBStep:books">${I.prev}<b>${m.book}</b><span>Books</span></button>
    <div class="ph-b-chaps">${Array.from({ length: m.n }, (_, i) => i + 1).map(c => html`<button data-a="phBChap:${c}" class="${m.book === r.book && c === r.chapter ? 'on' : ''} ${hasText(m.book, c) ? '' : 'none'}">${c}</button>`)}</div>`);
  const vs = chapterVerses(r.book, r.chapter), first = (B().rows.find(x => x.bible !== 'none') || { bible: 'kjv' }).bible, onV = state.live && state.live.deck === 'bible' && state.on ? (bibleDeck().slides[state.live.s] || {}).v : null;
  put('phBible', html`${find}<div class="ph-b-head"><button class="ph-b-up" data-a="phBStep:books,${BOOKS.map(bk).findIndex(b => b.name === r.book) < 39 ? 'ot' : 'nt'}"><b>${r.book} ${r.chapter}</b><span>Change</span></button><button class="ph-b-turn" data-a="phBTurn:-1" aria-label="The chapter before" ${{ disabled: !hasText(r.book, r.chapter - 1) }}>${I.prev}</button><button class="ph-b-turn" data-a="phBTurn:1" aria-label="The next chapter" ${{ disabled: !hasText(r.book, r.chapter + 1) }}>${I.next}</button></div>
    <div class="ph-b-vs">${vs.map(v => html`<button class="ph-b-v ${v === onV ? 'live' : ''}" data-a="phBVerse:${v}"><i>${v}</i><span class="rm-content">${bibleText(first, r.book, r.chapter, v)}</span></button>`)}</div>
    <button class="ph-row-key" data-a="phBAdd"><span>Add a Passage to the Service…</span></button>`);
}
// PROPOSED, 15 December (the owner: "we need to be able to import songs in from the phone/tablet/laptop ... build around the most
// complex way"; "i should be able to upload .pro files and softpresetner files and so on from the phone, well basicly like from a
// computer can do"): importing on the phone, as a page of Service. Three steps: where from (files on this device, pasted words,
// TimelyChurch when it is connected), what was found (each file with what will happen to it, and a tick to leave it out), and
// where it goes (the library, and this service too). Every source ends in the same list.
// The kinds are the app's own (crates/sp-app: load.rs, deck.rs, media.rs, pack.rs, file_drop.rs), by their endings. In the app the
// file itself goes to SoftPresenter, which reads it as it reads a file chosen at the computer, and the list is what it answers.
// HERE, AS A SAMPLE ONLY, plain words and chord sheets are read in the page, and every other kind is listed by its ending
// with what the app does with that kind; nothing of those files is read.
const PH_KINDS = [
  ['words', 'txt text cho chordpro chopro crd'],                       // read here, for the sample
  ['song', 'sppres pcpres pro xml sps sqlite zip rtf doc docx odt'],   // a song file, or a songbook of them
  ['pack', 'sppack probundle'],
  ['deck', 'pptx ppsx pptm ppsm potx ppt pps key odp'], ['pdf', 'pdf'],
  ['picture', 'png jpg jpeg webp bmp gif heic heif tif tiff psd avif jp2'],
  ['video', 'mp4 mov m4v mkv webm avi wmv flv mpg mpeg m2ts mts ts ogv 3gp vob divx'],
  ['bible', 'spbible']];
const phKindOf = name => { const e = (/\.([^.]+)$/.exec(name) || [, ''])[1].toLowerCase(); return (PH_KINDS.find(([, l]) => l.split(' ').includes(e)) || ['other'])[0]; };
const phImp = () => state.phImp || (state.phImp = { step: 'source', rows: [], toService: true });
const phImpSong = sg => { const have = DOC.songs, words = sg.slides.some(x => slideWords(x).trim()), same = have.find(h => h.title === sg.title && songText(h) === songText(sg)), named = !same && have.find(h => h.title === sg.title);
  return { kind: 'words', name: sg.title, s: sg, state: !words ? 'empty' : same ? 'same' : named ? 'named' : 'new', pick: !!words && !same }; };
const phImpTake = (rows, from) => { Object.assign(phImp(), { rows, step: 'review', from }); phImportDraw(); };
const phImpFilesIn = files => Promise.all(files.map(f => { const kind = phKindOf(f.name), bare = f.name.replace(/\.[^.]+$/, '');
  return kind === 'words' ? f.text().then(t => ({ ...phImpSong(importSongText(f.name, t)), file: f.name })) : Promise.resolve({ kind, name: bare, file: f.name, f, state: kind === 'other' ? 'other' : 'new', pick: kind !== 'other', as: /\.(pptx|ppsx)$/i.test(f.name) ? 'slides' : 'pictures', canSlides: /\.(pptx|ppsx)$/i.test(f.name) }); })).then(rows => phImpTake(rows, 'files'));
const PH_TIMELY = () => [song('Morning by Morning', [['Verse 1', ['Morning by morning\nNew mercies I see', '']], ['Chorus', ['Great is your faithfulness', '']]]), song('Harbour Lights', [['Verse 1', ['A different first line here', '']]]), songById(DOC.songs[0].id)];
const PH_SAYS = {
  words: r => ({ new: `Song · ${r.s.slides.length} slide${r.s.slides.length === 1 ? '' : 's'} · ${[...new Set(r.s.slides.map(x => x.group))].join(', ')}`, same: 'Song · already in the library, word for word', named: 'Song · one with this name is here with other words: this comes in beside it', empty: 'No words were found in it' })[r.state],
  song: () => 'Song file · read as it comes in', pack: () => 'Song pack · its songs, themes and pictures; its playlist comes in as a new playlist',
  deck: r => r.as === 'slides' ? 'Presentation · as slides: the words stay words' : 'Presentation · as pictures: the exact look, a picture a slide',
  pdf: () => 'PDF · a picture slide for each page', picture: () => 'Picture · into Media', video: () => 'Video · into Media', bible: () => 'Bible · added to the Bibles',
  other: () => 'Not a kind of file SoftPresenter reads' };
function phImportDraw() {
  let box = $('phImport'); if (!box) { box = document.createElement('div'); box.id = 'phImport'; box.className = 'ph-import'; document.querySelector('.main').append(box); }
  const m = phImp(), t = timelySt(), pl = playlist();
  if (m.step === 'paste') return put('phImport', html`<h2>Paste the Words</h2><p class="ui-p">A song's name on the first line, then its words. A line that says Verse, Chorus or Bridge starts a new group.</p>
    <textarea id="phImpText" class="ph-imp-text" placeholder="Song name&#10;&#10;Verse 1&#10;The first line…" spellcheck="false"></textarea>
    <div class="ph-imp-foot"><button class="btn" data-a="phImpStep:source">Back</button><button class="btn primary" data-a="phImpPaste">Read It</button></div>`);
  if (m.step === 'review') { const n = m.rows.filter(r => r.pick).length, inService = m.rows.some(r => r.pick && /words|song|deck|pdf|picture|video/.test(r.kind));
    return put('phImport', html`<h2>${m.rows.length === 1 ? '1 File' : `${m.rows.length} Files`}</h2>
      <div class="ph-imp-list">${m.rows.map((r, i) => html`<div class="ph-imp-item"><button class="ph-imp-row ${r.pick ? 'on' : ''} is-${r.state}" data-a="phImpPick:${i}" role="checkbox" aria-checked="${r.pick}" ${{ disabled: r.state === 'empty' || r.state === 'same' || r.state === 'other' }}><i class="ph-tick"></i><span class="t"><b class="rm-content">${r.name}</b><span>${PH_SAYS[r.kind](r)}</span></span></button>
        ${r.kind === 'deck' && r.pick ? html`<div class="ph-imp-as" role="group" aria-label="How it comes in"><button class="${r.as === 'slides' ? 'on' : ''}" data-a="phImpAs:${i},slides" ${{ disabled: !r.canSlides }}>As Slides</button><button class="${r.as === 'pictures' ? 'on' : ''}" data-a="phImpAs:${i},pictures">As Pictures</button></div>` : ''}</div>`)}</div>
      ${inService ? html`<button class="ph-imp-row ph-imp-also ${m.toService ? 'on' : ''}" data-a="phImpAlso" role="checkbox" aria-checked="${m.toService}"><i class="ph-tick"></i><span class="t"><b>Add to This Service Too</b><span class="rm-content">${pl.name}</span></span></button>` : ''}
      <div class="ph-imp-foot"><button class="btn" data-a="phImpStep:source">Back</button><button class="btn primary" data-a="phImpGo" ${{ disabled: !n }}>${n === 1 ? 'Import 1' : `Import ${n}`}</button></div>`); }
  put('phImport', html`<h2>Import</h2>
    <button class="ph-imp-src" data-a="phImpFiles"><b>From This Device</b><span>Songs, song packs, presentations, PDFs, pictures and videos, several at once</span></button>
    <button class="ph-imp-src" data-a="phImpStep:paste"><b>Paste the Words</b><span>Copied from a message, a document or a web page</span></button>
    <button class="ph-imp-src" data-a="phImpTimely" ${{ disabled: !t.on }}><b>From TimelyChurch</b><span>${t.on ? html`<span class="rm-content">${t.church}</span>: the songs of its next service` : 'Not connected. It is connected in Settings, at the computer'}</span></button>`);
}
// On the remote page nothing is offered that would end in "not here": until the app takes a file from a page, the key says so at once.
A.phImport = () => { if (typeof REMOTE !== 'undefined' && REMOTE.on) return refuse('Importing from this device is done at the computer for now.'); state.phImp = null; phImp(); phGo('import'); phImportDraw(); };
A.phImpStep = ([st]) => { phImp().step = st; phImportDraw(); };
// no list of endings for the chooser: a phone greys out files whose endings it does not know, so every file can be chosen and the list says what each is
A.phImpFiles = () => pickFiles('', phImpFilesIn);
A.phImpPaste = () => { const v = ($('phImpText') || {}).value || ''; if (!v.trim()) return; phImpTake([phImpSong(importSongText('Pasted song', v))], 'paste'); };
A.phImpTimely = () => phImpTake(PH_TIMELY().map(phImpSong), 'timely');
A.phImpPick = ([i]) => { const r = phImp().rows[+i]; if (r) r.pick = !r.pick; phImportDraw(); };
A.phImpAs = ([i, how]) => { const r = phImp().rows[+i]; if (r && (how !== 'slides' || r.canSlides)) r.as = how; phImportDraw(); };
A.phImpAlso = () => { phImp().toService = !phImp().toService; phImportDraw(); };
A.phImpGo = () => { const m = phImp(), take = m.rows.filter(r => r.pick); if (!take.length) return;
  if (typeof REMOTE !== 'undefined' && REMOTE.on) return refuse('Importing from this device is done at the computer for now.');      // until the app takes a file from a page
  const count = { songs: 0, media: 0, other: 0 };
  mutate(() => { for (const r of take) {
    if (r.kind === 'picture' || r.kind === 'video') { const md = mediaFromFile(r.f); DOC.media.push(md); if (m.toService) playlist().items.push({ id: newId('it'), kind: 'media', media: md.id }); count.media++; continue; }
    if (r.kind === 'pack' || r.kind === 'bible') { count.other++; continue; }      // the sample has nothing to show for these
    const sg = r.s || song(r.name, r.kind === 'song' ? [['Verse 1', ['(read by SoftPresenter as it comes in)', '']]] : []);
    if (!r.s && r.kind !== 'song') sg.slides = [1, 2, 3].map(n => slide('', r.kind === 'deck' && r.as === 'slides' ? `Slide ${n}` : '', '', { label: `Page ${n}` }));
    if (!DOC.songs.includes(sg)) DOC.songs.push(sg); if (m.toService) playlist().items.push({ id: newId('it'), kind: 'song', song: sg.id }); count.songs++; } });
  state.phImp = null; phGo('playlist'); render(); toast(`${take.length === 1 ? '1 file' : take.length + ' files'} came in${m.toService && count.songs + count.media ? `: ${count.songs + count.media} at the end of ${playlist().name}` : ''}`); };
// The Remote page is drawn from the slides list itself (the slide on screen and the one after it), so it shows the same thing
// with the sample service and with the app behind it.
// The top row's left end holds the way back, or Live's preview. How much room it has depends on the words on Audience and Stage,
// which differ by language, so it is measured, not assumed.
function phFree() { const first = [document.querySelector('.top-mid .findwrap'), document.querySelector('.top-right')].filter(e => e && e.offsetParent).map(e => e.getBoundingClientRect().left); if (first.length) document.body.style.setProperty('--ph-free', Math.max(0, Math.min(...first) - 15) + 'px'); }
addEventListener('resize', phFree);
// The search box beside ‹ Service has what the key leaves: it is as wide as its word, in each language
function phBackRoom() { const k = document.querySelector('.ph-back-svc'); if (k && k.offsetWidth) document.body.style.setProperty('--ph-backw', k.offsetWidth + 8 + 'px'); }
function phRemoteDraw() {
  phFree(); phBDim();
  phRoomDraw(); document.body.classList.toggle('role-buttons', pageRole() === 'buttons');
  document.body.classList.toggle('ph-app', typeof REMOTE !== 'undefined' && !!REMOTE.on);      // on the remote page what the app cannot take from a page yet is not shown at all
  document.body.classList.toggle('rm-box', typeof REMOTE !== 'undefined' && atBox());      // at a Room box a few of those are taken, and show
  if (document.body.classList.contains('ph-set')) phSetMark();
  if (state.phTab === 'bible' && $('phBible') && (phBRemote() || !$('phBible').contains(document.activeElement))) phBibleDraw();
  if (!PH3 || !document.body.classList.contains('ph2')) return;
  let box = $('phRemote'); if (!box) { box = document.createElement('div'); box.id = 'phRemote'; box.className = 'ph-remote'; document.querySelector('.main').append(box);
    const back = document.createElement('div'); back.className = 'ph-back ph-back-svc'; { const k = document.createElement('button'); k.dataset.a = 'phTab:playlist'; k.setAttribute('aria-label', 'Back to Service'); back.append(k);
      back.addEventListener('mousedown', e => { if (document.activeElement === $('find')) e.preventDefault(); }); } document.body.append(back);      // pressed over the search, it isn't gone with the keyboard before the press is through
  }
  if (!$('phSvc')) { const more = document.createElement('div'); more.id = 'phSvc'; more.className = 'ph-svc'; $('left').append(more); }      // the list is drawn again with the service, and this goes with it
  put('phSvc', html`<button class="ph-row-key" data-a="menu:addItem"><span>Add to the Service…</span></button><button class="ph-row-key" data-a="phImport"><span>Import…</span>${I.next}</button>${state.src.type === 'pl' ? html`<button class="ph-row-key" data-a="phEdit"><span>Reorder or Remove…</span></button>` : ''}`);
  if (!$('phFindRow')) { const name = document.querySelector('#left .plbtn'); if (name) { const row = document.createElement('div'); row.id = 'phFindRow'; row.className = 'ph-findrow'; name.after(row); put(row, html`<button class="ph-row-key" data-a="phFind"><span>Find a Song</span>${I.next}</button>`); } }
  phEditDraw();
  { const b = document.querySelector('.ph-back-svc button'); if (b && !b.dataset.drawn) { b.dataset.drawn = '1'; put(b, html`${I.prev}<b>Service</b>`); } }
  // Drawn from what the page knows, never from the order of the list: the slide on screen, and what Next will put on as step() has it.
  const on = state.on, nx = nextPeek();
  const line = ((document.querySelector('#pgFoot .readout .l1') || {}).textContent || '').trim(), other = !on && line && !/^(Nothing|Backdrop)/.test(line) && (state.mediaOn || state.ann) ? line : '';
  const also = [on && state.mediaOn ? 'Media' : '', on && state.ann ? 'Announcements' : '', state.message ? 'Messages' : '', (state.propsOn || []).length ? 'Props' : ''].filter(Boolean);      // the parts' own names, which every language already has
  const a = on ? { lbl: on.group || '', title: on.title || '', words: on.hidden ? '' : slideWords(on.slide), hidden: !!on.hidden } : null;
  const openName = (decks().find(x => x.key === state.openItem) || {}).title || '';
  const verses = !!phBChapter();
  phTopDraw(a); phSvcMarks(); phSvcFollow(); phMediaDraw(); phSongFollow();
  const sig = JSON.stringify([a, nx, other, also, openName, verses, typeof REMOTE === 'object' && REMOTE.on]);
  if (box.dataset.sig === sig) return; box.dataset.sig = sig;
  const end = nx && nx.end, far = nx && !nx.end && a && nx.title && nx.title !== a.title;
  // The three are drawn once and only what they say changes (as #layers): a Next replaced while it is held gets no click
  if (!box.firstElementChild) put(box, html`<button class="phr-item"></button><div class="phr-now"></div><button class="phr-next" data-a="step:1"><span class="cap"></span><span class="phr-words rm-content"></span><span class="phr-go">Next ${I.next}</span></button>`);
  const [item, now, next] = box.children;
  item.dataset.a = verses ? 'phBUpOpen' : 'phTab:slides'; put(item, html`<b class="rm-content">${(a && a.title) || (nx && nx.title) || openName || 'Service'}</b><span>${verses ? 'All verses' : 'All slides'} ${I.next}</span>`);
  now.classList.toggle('on', !!(a || other));
  put(now, html`<span class="cap">${a ? html`On screen${a.lbl ? html` · <span class="rm-content">${a.lbl}</span>` : ''}${a.hidden ? html` · <span>words hidden</span>` : ''}` : other ? 'On screen' : also.length ? 'No slide on screen' : 'Nothing on screen'}</span><div class="phr-words rm-content">${a ? a.words : other}</div>${also.length ? html`<span class="phr-also"><span>Also on screen:</span> ${also.map((w, i) => html`${i ? ' · ' : ''}<span>${w}</span>`)}</span>` : ''}`);
  next.disabled = !!end;
  put(next.children[0], nx && !end ? html`<span>Next</span>${nx.build ? html` · <span>more of this slide</span>` : html` · <span class="rm-content">${far ? nx.title + ' · ' : ''}${nx.group}</span>`}` : 'Next');
  put(next.children[1], end ? (nx.item ? 'The end of this item' : 'The end of the service') : nx ? nx.words : '');
}
// PROPOSED, 15 December: the phone's Live page as one list. Each thing that can be on screen is a row once, with a lamp and,
// while it is on, a Clear key; a row with an arrow opens its part (timers, messages…) with the whole page, and Live goes back.
// ?phonelive=tabs is the six layer keys over the tabs, as before.
const PH_ROWS = [['slide', 'Slide'], ['media', 'Media'], ['announcements', 'Announcements'], ['messages', 'Messages', 'Messages'], ['props', 'Props', 'Props'], ['audio', 'Audio', 'Audio'], [null, 'Timers', 'Timers'], [null, 'Macros', 'Macros'], [null, 'Stage', 'Stage'], [null, 'Translation', 'VoxLive']];
// On the remote page the parts the app does not send yet are not listed (they would open on words that send you to the computer).
const PH_APP_LATER = ['Stage', 'VoxLive'];
// A part with nothing in it says so on the phone, where its page would otherwise be blank.
if (typeof TAB === 'object') for (const [tab, list, words] of [['Props', () => DOC.props, 'No props yet'], ['Macros', () => DOC.macros, 'No macros yet'], ['Timers', () => DOC.timers, 'No timers yet']]) {
  const orig = TAB[tab]; if (orig) TAB[tab] = () => (list() || []).length ? orig() : [orig(), html`<p class="ph-empty">${words}</p>`]; }
function phLiveDraw() {
  if (!document.body.classList.contains('ph-list')) return;
  let box = $('phLive'); if (!box) { box = document.createElement('div'); box.id = 'phLive'; box.className = 'ph-live'; $('layers').before(box); }
  // Clear All comes first. It and the rows with a Clear key are drawn once and then only switched, so the key under a finger is never replaced.
  // Two kinds of thing, two looks: what only comes off the screen is a row each with a Clear key (lit while it is on; only
  // the key clears, as the rows under them open on a tap; dimmed while nothing is on, but still a key, as a phone a moment behind may not know yet), and what opens is a
  // list of rows with an arrow
  const clears = PH_ROWS.filter(r => r[0]), opens = (k, nm, tab) => html`<div class="ph-row" id="phRow-${k || tab}"><button class="ph-open" data-a="phSec:${tab}"><i class="led"></i><span class="nm" id="phNm-${k || tab}">${nm}</span></button>${k ? html`<button class="ph-clr" id="phClr-${k}" aria-labelledby="phClr-${k} phNm-${k}" data-a="clear:${k}">Clear</button>` : ''}<button class="ph-go" data-a="phSec:${tab}" aria-label="${nm}">${I.next}</button></div>`;
  if (!box.firstElementChild) put(box, html`<button class="clearall ph-clearall" data-a="clear:all">Clear All</button><div class="ph-live-rest" id="phLiveBack"></div>
    <div class="ph-live-rest" id="phLiveRest"><div class="cap ph-cap">Clear from the screen</div><div class="ph-layers">${clears.filter(r => !r[2]).map(([k, nm]) => html`<div class="layer" id="phRow-${k}"><i class="led"></i><span class="nm" id="phNm-${k}">${nm}</span><button class="ph-act" id="phClr-${k}" aria-labelledby="phClr-${k} phNm-${k}" data-a="clear:${k}">Clear</button></div>`)}</div><div class="cap ph-cap">Open</div>
      ${clears.filter(r => r[2]).map(r => opens(...r))}<div class="ph-live-rest" id="phLiveMore"></div></div>`);
  { const all = box.firstElementChild; all.classList.toggle('idle', !(anythingOn() || state.stageMsg)); all.hidden = !!state.phSec; }
  document.body.classList.toggle('ph-sec', !!state.phSec); $('phLiveRest').hidden = !!state.phSec;
  put('phLiveBack', state.phSec ? html`<div class="ph-back"><button data-a="phBack" aria-label="Back to Screen">${I.prev}<b>${tabName(state.phSec)}</b></button></div>` : '');
  for (const [k, , tab] of clears) { const lit = layerOn(k) || (k === 'messages' && !!state.stageMsg); $('phRow-' + k).classList.toggle('on', lit); if (tab) $('phClr-' + k).hidden = !lit; }      // a row lights for what is on a screen and can be cleared; a running timer is neither
  put('phLiveMore', PH_ROWS.filter(([k, , tab]) => !k && (tab !== 'VoxLive' || voxReady()) && !(PH_APP_LATER.includes(tab) && typeof REMOTE === 'object' && REMOTE.on)).map(r => opens(...r)),
    isRoom() ? html`<button class="ph-row-key ph-device ph-roomrow" data-a="phRoom"><span class="rm-content">${roomName()}</span><i>Room</i>${I.next}</button>`
    : [html`<button class="ph-row-key ph-device" data-a="phSettings"><span>Settings</span>${I.next}</button>`,
    typeof REMOTE !== 'undefined' && REMOTE.on ? html`<button class="ph-row-key" data-a="menu:link"><span>This Device…</span></button>` : '']);
  if (state.vox && $('phRow-VoxLive')) $('phRow-VoxLive').classList.add('on');
  phMoreDraw();
}
A.phSec = ([t]) => { state.phSec = t; state.tab = t; renderRight(); const r = document.querySelector('.right'); if (r) r.scrollTop = 0; };
A.phBack = () => { state.phSec = null; renderRight(); };
// The phone's slides, two ways: a list of rows with their words, or the pictures two across. The choice is kept on the phone.
const phView = v => { document.body.classList.toggle('ph-grid', v === 'grid'); try { localStorage.setItem('sp-phone-slides', v); } catch (_) {}
  let box = $('phView'); if (!box) { box = document.createElement('div'); box.id = 'phView'; box.className = 'ph-view'; box.setAttribute('role', 'group'); box.setAttribute('aria-label', 'Slides'); $('slides').before(box); }
  box.replaceChildren(...[['list', 'List'], ['grid', 'Pictures']].map(([k, nm]) => { const b = document.createElement('button'); b.textContent = nm; b.dataset.a = 'phView:' + k; b.className = k === v ? 'on' : ''; b.setAttribute('aria-pressed', String(k === v)); return b; }));
  { const b = document.createElement('button'); b.textContent = 'Edit'; b.dataset.a = 'phWords'; b.className = 'ph-edkey' + (state.phWords ? ' on' : ''); b.setAttribute('aria-pressed', String(!!state.phWords)); box.append(b); } };
A.phView = ([v]) => phView(v);
// On the phone the slide Next goes to is marked, so the key's result is seen before it is pressed: the slide after the one on screen, in the order shown.
// Once for each slide that goes on screen the one after it is brought into view too, as far as the one on screen stays in view. A tap on a slide may be followed by the next at once, aimed
// where the list stood: so the list waits until no press and no scroll has come for a while, and no finger is on it. Next and the computer don't touch the list, and it goes along with
// them at once if so, however far that is by then. Whoever scrolls the list meanwhile has chosen its place, until a slide goes up in what is in sight there, or right after it.
// How long: twice the time between the last two presses, so that it never moves just before the next tap of a steady rhythm. Two presses further apart than FOLLOW_APART are no
// rhythm, or one so slow that the list has moved long before the next.
const FOLLOW_LEAST = 1500, FOLLOW_MOST = 5000, FOLLOW_APART = 4000, FOLLOW_NEW = 2500;
const followRest = (gap = slidePress.gap) => gap > FOLLOW_APART ? FOLLOW_NEW : Math.max(FOLLOW_LEAST, Math.min(FOLLOW_MOST, 2 * gap));
const phTiles = () => { const all = [...document.querySelectorAll('#slides .slide[data-a^="go"]')], at = all.findIndex(e => e.classList.contains('live')); return { all, at, live: all[at], next: at >= 0 ? all[at + 1] : null, before: all[at - 1] }; };
// The slide that went up since which the list waits, and where it stood: elsewhere by now, the list was scrolled, by hand or as an item was opened. (What is drawn anew above it leaves it there: placeAfter.)
let follow = null, followLater = 0;
const tileTop = a => { const el = document.querySelector(`#slides [data-a="${a}"]`), box = $('slides'); return el && box.clientHeight ? el.getBoundingClientRect().top - box.getBoundingClientRect().top : NaN; };
const tileStays = p => { const now = p && tileNow(p.tile); return !!now && Math.abs(tileTop(now.a) - p.top) < 3; }, followStays = () => tileStays(follow);
const inSight = e => { const b = $('slides').getBoundingClientRect(), r = e && e.getBoundingClientRect(); return !!r && r.bottom > b.top && r.top < b.bottom; };
const tileAt = el => { const tile = tileRead(el.dataset.a); return tile && { tile, top: tileTop(tile.a) }; };
const phStands = () => { const { live } = phTiles(); return followStays() ? follow : inSight(live) ? tileAt(live) : null; };      // the slide on screen, or the one the list waits by
function phFollow() {
  clearTimeout(followLater); if (!followStays()) { follow = null; return; }
  const rest = slidePress.on || slidePress.fingers.size ? FOLLOW_LEAST : Math.max(slidePress.at, brNow.scrolled) + followRest() - Date.now(); if (rest > 0) { followLater = setTimeout(phFollow, rest); return; }
  follow = null; phBring();
}
function phBring(up) {      // `up`: also when it is above
  const box = $('slides'), { live, next } = phTiles(); if (!live || !box.clientHeight || !matchMedia(PH_QUERY).matches) return;
  const b = box.getBoundingClientRect(), top = live.getBoundingClientRect().top - b.top - 60, by = up && top < 0 ? top : Math.min((next || live).getBoundingClientRect().bottom - b.bottom + 12, top), was = box.scrollTop, stood = tileStays(REMOTE.gone.slide);
  if (by > 0 || up) { box.scrollTop += by; if (stood) REMOTE.gone.slide = phStands();      // moved by the page itself, nobody left it
    if (Math.abs(box.scrollTop - was) > 1) slidePress.moved = Date.now(); }
}
// A slide that goes up elsewhere while the list waits, put up at the computer, is no reason to leave where a finger is about to tap: the list waits on only for one in sight, or next in order
// (or a few on: several Nexts can come between two drawings). A phone that was locked or without the network, though, comes back to a slide that went out of its sight meanwhile: with what it
// missed the list goes to it, at once, if the slide that was on screen as the phone went still stands where it stood in sight: who had left it before, or since, stays there, and so does who touches the list.
let followWas = null;
const FOLLOW_NEXTS = 3;
const phReturned = () => { const g = REMOTE.gone; return Date.now() < g.until && !slidePress.on && !slidePress.fingers.size && slidePress.began <= g.from && tileStays(g.slide); };
function phWentUp({ all, at, live, before }) {
  const tile = tileRead(live.dataset.a);
  const last = followWas && tileNow(followWas), was = last ? all.findIndex(e => e.dataset.a === last.a) : -1, onward = was >= 0 && at > was && at <= was + FOLLOW_NEXTS; followWas = tile;
  if (followStays() && (inSight(live) || onward)) return;      // waited for since one before it, with no scroll in between
  follow = inSight(live) || inSight(before) ? tileAt(live) : null; if (!follow && phReturned()) phBring(true);
}
{ let due = false, seen = ''; const mark = () => { due = false; if (!document.body.classList.contains('ph2')) return; const tiles = phTiles(), { at, live, next } = tiles;
    try { phRemoteDraw(); } catch (e) { console.error(e); }
    for (const e of document.querySelectorAll('#slides .ph-next')) if (e !== next) e.classList.remove('ph-next'); if (next && !next.classList.contains('ph-next')) next.classList.add('ph-next');
    const d = state.on && state.live, up = d ? `${d.deck.startsWith('lib-') ? state.on.title : d.deck},${state.on.n}` : '', fresh = up !== seen; if (!up || (at >= 0 && $('slides').clientHeight)) seen = up;      // by what it is: its tile is another at each redraw
    if (fresh && live && $('slides').clientHeight) phWentUp(tiles); if (fresh) phFollow(); };
  addEventListener('DOMContentLoaded', () => { new MutationObserver(() => { if (!due) { due = true; requestAnimationFrame(mark); } }).observe($('slides'), { childList: true, subtree: true, attributes: true, attributeFilter: ['class'] }); mark(); }); if (document.readyState !== 'loading') dispatchEvent(new Event('DOMContentLoaded')); }
// A tap on the phone's small picture of what is on screen makes it wide.
const PH_NARROW = matchMedia(PH_QUERY); PH_NARROW.addEventListener('change', () => { if (!phBRemote()) return; if (state.mode === 'bible') render(); else if (!phApp() && document.body.dataset.ph === 'bible') A.mode(['bible']); });      // the Bible stays open as the window goes from one page to the other
{ let from = null;      // a press and a release in one spot, not a click: a phone sends no click for a picture
  document.addEventListener('pointerdown', e => { from = PH_NARROW.matches && document.body.classList.contains('ph2') && e.target.closest('#program .monitor') ? [e.clientX, e.clientY] : null; });
  document.addEventListener('pointerup', e => { if (from && Math.hypot(e.clientX - from[0], e.clientY - from[1]) < 12 && e.target.closest('#program .monitor')) document.body.classList.toggle('ph-wide'); from = null; }); }

/* ───────── typing ───────── */
const TYPED = {
  pickFilter: v => { if (!$('pickList')) return; state.sheet.filter = v; put('pickList', pickRows()); },
  quickDraft: v => { msgTyped('quick', v); const none = $('quickNone'); if (none) none.hidden = !messageNoTimer({ text: v }); }, stageDraft: v => msgTyped('stage', v),      // words half typed on the Messages plate are kept through a redraw (on the remote page the app's changes redraw it at any moment)
  find: () => renderFind(),
  filter: (v, el) => { state.filter = v; renderShowLeft(); const f = document.querySelector('[data-i="filter"]'); f.focus(); f.setSelectionRange(v.length, v.length); },
  size: v => { DOC.settings.size = +v; document.documentElement.style.setProperty('--tile', v + 'px'); },
  vseek: v => { const r = rowVideo(), e = $('vSeek'); if (r) { v = Math.max(r.m.in || 0, Math.min(vidEndAt(r.m), +v)); r.v.pos = v; if (e && +e.value !== v) e.value = v; }      // the handle stays between the video's points, as the jumps do
    syncVideo(); paintClock(); if (e && r) e.style.setProperty('--p', (r.m.length ? +v / r.m.length * 100 : 0) + '%'); },
  volume: v => { const a = state.audio; a.volume = +v; if (+v > 0) a.muted = false; syncAudio(); document.querySelectorAll('[data-i="volume"]').forEach(e => { e.style.setProperty('--p', v + '%'); if (e !== document.activeElement) e.value = v; }); for (const id of ['aVol', 'soundPctM']) if ($(id)) $(id).textContent = v + '%'; },
  soundLevel: v => { DOC.settings.sound.video.level = +v; document.querySelectorAll('[data-i="soundLevel"]').forEach(e => e.style.setProperty('--p', v + '%')); if ($('soundPct')) $('soundPct').textContent = v + '%'; syncVideo(); },
  seek: v => { const a = state.audio; a.pos = +v; syncAudio(); paintAudio(); },
  bref: v => typedRef(v),
  bdFind: v => bdFind(v),
  biblesFilter: v => { put('biblesList', biblesList(v)); }, bbFind: v => { bbState().q = v; bbDraw(); },
  fontFind: v => { put('fontList', fontRows(v)); },
  timelyCode: v => { const b = $('timelyGo'), t = timelySt(); if (b) b.disabled = !(timelyFits(v) && !t.pairing && !t.wait); },      // Connect is greyed until what is typed is as long as a pairing code
};
document.addEventListener('input', e => { const k = e.target.dataset && e.target.dataset.i; if (k && TYPED[k]) TYPED[k](e.target.value, e.target); });
document.addEventListener('pointerup', e => { if (e.target.matches && e.target.matches('input[type=range]')) e.target.blur(); });

/* ───────── keys ───────── */
// What a key does in the show: the keys in Settings › Keys each do what their row says (the F keys only off a Mac, where they
// are the system's); / opens find, always. Anything else is not a show key here.
const keyAction = k => k === '/' ? 'find' : keyRows().includes(k) ? DOC.settings.keyDoes[k] : undefined;      // only the keys in Settings › Keys' list: on a Mac an F key only once added
const KEY_CLEARS = { clearAll: 'all', clearSlide: 'slide', clearMedia: 'media', clearProps: 'props', clearAudio: 'audio', clearMessages: 'messages' };
// What a show key does, by the action its row in Settings › Keys names. Returns whether it took the key. First and Last act in
// the Service view only, as Home and End always have; the rest in Service and Bible (and Settings, where the show runs on).
function runKeyAction(does, e) {
  if (!does) return false;
  const took = () => { if (e) e.preventDefault(); return true; }, front = () => state.src.type === 'pl' ? playlist() : DOC.playlists[0];
  if (does === 'nothing') return took();      // set to do nothing: not a letter, not anything else
  if (does === 'find') { took(); $('find').focus(); return true; }
  if ((does === 'next' || does === 'previous') && phBRepeats(e, does)) return took();
  if (does === 'next') { took(); if (phBPuts(e)) A.phBShow(); else step(1); return true; }
  if (does === 'previous') { took(); step(-1); return true; }
  if (does === 'clearAll') { took(); state.picked = { deck: null, set: [] }; clear('all'); return true; }
  if (KEY_CLEARS[does]) { took(); clear(KEY_CLEARS[does]); return true; }
  // Hide the Words: the words off the audience screens, the slide's background and media left up (Clear Slide takes the background too)
  if (does === 'hideWords') { took(); if (state.on && !state.on.hidden) { state.on.hidden = true; render(); } return true; }
  // Show Again: back what Hide the Words or a clear last took off, if nothing has gone up since; else nothing
  if (does === 'showAgain') { took(); if (state.on && state.on.hidden) { state.on.hidden = false; render(); } else if (!state.on && state.lastOff) { state.on = state.lastOff; state.lastOff = null; render(); } return true; }
  // Show Selected: what Enter puts on screen: the cued slide or verse, else the picked slide, else the open item from its first slide
  if (does === 'showSelected') { took(); if (e && e.repeat) return true;      // held, it shows once
    if (state.mode === 'bible' && phBRemote()) return brEnter(e), true;
    if (phBOpen()) return A.phBShow(), true;      // the passage named on the page, as its Show key does
    if (enterWaits()) return true;
    if (cueHere()) return goCue(), true;
    if (goPicked()) return true;
    const d = state.mode === 'bible' ? deckByKey('bible') : decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem));
    if (d && d.slides && d.seq.length) go(d.key, 0); return true; }
  if (does === 'addToPlaylist') { took(); const pl = front();
    if (phBOpen()) return A.brAdd([]), true;
    if (state.mode === 'bible') return A.bibleAdd([pl.id]), true;
    if (state.mode === 'show' && state.src.type === 'lib' && state.openSong) { const sg = songById(state.openSong); if (!sg) return true;      // the open one was deleted at the computer
      mutate(() => { pl.items.push({ id: newId('it'), kind: 'song', song: sg.id }); }); toast(`Added ${sg.title} to ${pl.name}.`); return true; }
    refuse('Open a song in a library, or a passage in Bible, to add it to the playlist'); return true; }
  if (does === 'removeFromPlaylist') { took(); if (state.mode === 'show' && !phBOpen() && state.src.type === 'pl' && itemSel().length) removeItems(itemSel()); else refuse('Pick an item in the playlist to take it out'); return true; }
  if (does === 'goBible') { took(); A.mode(['bible']); return true; }
  if (does === 'goService') { took(); A.mode(['show']); return true; }
  // In Bible, First and Last go to the first and last verse (as the app has it, SoftPresenter2 26 November): of the passage on
  // screen if one is, else of the one open here
  if ((does === 'first' || does === 'last') && state.mode === 'bible' && phBRemote()) { took(); return true; }      // the app has no command for the first verse of what this page shows
  if ((does === 'first' || does === 'last') && state.mode === 'bible') { const ld = state.live && state.live.deck.startsWith('bible') && deckByKey(state.live.deck), d = ld || bibleDeck(), n = d && (d.seq || d.slides || []).length;
    if (!n) return false; took(); go(d.key, does === 'first' ? 0 : n - 1); return true; }
  if (state.mode !== 'show') return false;
  const cur = (state.live && deckByKey(state.live.deck)) || decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem));
  if (!cur || !cur.slides) return false;
  if (does === 'first') { took(); go(cur.key, 0); return true; }
  if (does === 'last') { took(); go(cur.key, cur.seq.length - 1); return true; }
  return false;
}
// The F keys' rows act while typing in the find box or the Bible reference too (they type nothing), as a SoftProjector operator
// searches and then presses F5: Show Selected shows the first result or the passage typed, Add to Playlist adds it
function typedKey(k, e, el) {
  const does = isFKey(k) && keyAction(k); if (!does) return false;
  e.preventDefault();
  if (does === 'nothing') return true;      // a key set to do nothing leaves the typing alone
  if (does !== 'showSelected' && does !== 'addToPlaylist') { el.blur(); return runKeyAction(does, e); }
  const r = phBRemote() ? null : parseRef(el.value);      // the app reads references for the remote page, from the find box's own row
  if (el.id === 'find' && does === 'addToPlaylist') return findAdd(), true;
  if (r && !r.missing) { clearTimeout(brefTimer); if (el.id === 'find') { noteTyped(el.value); el.value = ''; renderFind(); } el.blur(); lookUp(r); return runKeyAction(does, e); }      // as Enter does in each
  const first = el.id === 'find' && firstFound(); if (!first) { refuse(el.id === 'find' ? (remoteLooking() ? 'Looking…' : 'Nothing found to show') : 'Type a reference to show'); return true; }
  first.click(); return runKeyAction(does, e);
}
document.addEventListener('keydown', e => {
  if (state.keyCapture) { e.preventDefault(); e.stopPropagation(); return keyCaptured(e); }      // Settings › Keys › Add a Key is listening
  const el = e.target, k = e.key, cmd = e.metaKey || e.ctrlKey;
  // The show's keys go by their place on the keyboard, not the letter it types, so they work with any layout (C is the chorus
  // with a Russian layout too, where it types "с"); typing a reference in Bible still takes the letter typed.
  const pk = /^Key[A-Z]$/.test(e.code || '') ? e.code.slice(3).toLowerCase() : e.code === 'Slash' ? '/' : /^Digit[0-9]$/.test(e.code || '') ? e.code.slice(5) : k;
  // Command-N opens New Song, wherever the keyboard is not in a field (the app's rule). A browser keeps Command-N for its own new window, so in a browser tab this page never hears it: there Control-N does it, and the New key over the list
  if (cmd && pk === 'n' && !e.shiftKey && !e.altKey && !state.sheet && !state.menu && state.mode !== 'settings' && !(el.matches && el.matches('input, textarea, select, [contenteditable]'))) { e.preventDefault(); return A.newSong(); }
  if (state.menu) {       // a menu is open: the arrows move in it, Enter chooses, Esc closes
    const items = [...document.querySelectorAll('#menu .ui-mi:not(.dim)')], at = items.indexOf(document.activeElement);
    if (k === 'Escape') { e.preventDefault(); return closeMenu(); }
    if (k === 'ArrowDown' || k === 'ArrowUp') { e.preventDefault(); if (items.length) items[(Math.max(at, k === 'ArrowDown' ? -1 : 0) + (k === 'ArrowDown' ? 1 : -1) + items.length) % items.length].focus(); return; }
    if (k === 'ArrowRight' && at >= 0 && items[at].querySelector('.go')) { e.preventDefault(); return items[at].click(); }
    if (k === 'ArrowLeft' && state.menu.stack.length > 1) { e.preventDefault(); return A.menuBack(); }
    if (k === 'Enter' || k === ' ') { e.preventDefault(); if (at >= 0) items[at].click(); return; }
    return;
  }
  if (el.id === 'find') {
    if (typedKey(k, e, el)) return;
    if (k === 'Escape') { el.value = ''; renderFind(); el.blur(); }
    if (k === 'Enter' && cmd) { e.preventDefault(); return findAdd(); }
    if (k === 'Enter') { const r = !phBRemote() && parseRef(el.value); if (r && !r.missing) { noteTyped(el.value); el.value = ''; renderFind(); el.blur(); return lookUp(r); } const first = firstFound(), looking = remoteLooking(); if (first) first.click(); else if (looking) looking.enter = true; }      // still looked for: the first one opens as the answer comes
    return;
  }
  if (el.id === 'bRef' && phBRemote()) { const does = isFKey(k) && keyAction(k);      // the app reads what is typed: Enter asks it
    if (does) { e.preventDefault(); if (does !== 'nothing') { el.blur(); runKeyAction(does, e); } }
    else if (k === 'Enter' && !e.isComposing) { e.preventDefault(); if (!e.repeat) A.phBLook([]); }
    else if (k === 'Escape') el.blur();
    return; }
  if (el.id === 'bRef') {
    if (typedKey(k, e, el)) return;
    if (k === 'Enter') { const r = parseRef(el.value); if (r && !r.missing) { clearTimeout(brefTimer); el.blur(); lookUp(r); } else if (B().hint[0] && k === 'Enter') A.bibleHint([0]); }
    if (k === 'Tab' && B().hint.length && !$('bHint').hidden) { e.preventDefault(); A.bibleHint([0]); }
    if (k === 'Escape') el.blur();
    return;
  }
  if (el.isContentEditable) {
    if (k === 'Escape') { el.dataset.cancel = '1'; el.blur(); }      // back as it was, styled words and all
    if (k === 'Enter' && cmd) el.blur();
    if (cmd && !e.altKey && !e.shiftKey && /^[biu]$/i.test(k)) { e.preventDefault(); return A.edToggle([`style.${{ b: 'bold', i: 'italic', u: 'underline' }[k.toLowerCase()]}`]); }      // the words picked, or with none the whole box
    return;
  }
  if (k === 'Escape' && el.matches && el.matches('.sc-name input, .st-in')) { el.value = el.defaultValue; el.blur(); return; }      // a name retyped in place: Escape puts it back
  if (el.matches && el.matches('input[type=range]') && /^(Arrow|Home|End|Page)/.test(k)) { el.keyedAt = Date.now(); return; }      // a slider that has the keyboard takes its own keys: they move it, and never the slides
  if (k === 'Escape' && state.sheet && !state.menu && el.matches && el.matches('#sheet input:not([type=range]), #sheet textarea, #sheet select')) { e.preventDefault(); return closeSheet(); }      // Escape leaves a window from inside its field too
  if (el.matches && el.matches('input:not([type=range]), textarea, select')) { if (k === 'Enter' && state.sheet && el.tagName === 'INPUT') { const b = $('sheet').querySelector('.btn.primary'); if (b) b.click(); } return; }
  if (state.sheet) { if (k === 'Escape') closeSheet(); else if (k === 'Enter' && $('sheet').querySelector('.ui-choice.on:not([disabled])')) { e.preventDefault(); $('sheet').querySelector('.ui-choice.on').click(); } return; }      // Enter takes the choice ringed
  if (k === 'Escape' && state.notesOpen) { e.preventDefault(); return A.notesOpen(); }      // Escape closes the list of notices, and clears nothing
  if (state.mode === 'bible' && k === 'Escape' && state.bible.optsOpen && !state.sheet && !state.menu) { e.preventDefault(); return A.boClose(); }      // Escape leaves Slide Options, as it leaves a window
  if (k === 'Escape' && state.mode === 'show' && state.srcMenu) { e.preventDefault(); state.srcMenu = false; return renderShowLeft(); }      // Escape closes the chooser; it never clears the screens then
  if (k === 'Escape' && state.mode === 'edit' && state.reflow) { e.preventDefault(); state.reflow = false; return render(); }      // and the words editor
  if (cmd && !e.altKey && cmdKey(e.code, e.shiftKey)) return e.preventDefault();
  if (e.altKey && !cmd && altKey(e.code)) return e.preventDefault();
  if (k === '?') { e.preventDefault(); return A.keysSheet(); }
  if (state.chord && k === 'Escape') { e.preventDefault(); return endChord(); }
  if (state.chord && /^[1-9]$/.test(k) && !cmd) { e.preventDefault(); return chordPick(+k); }
  if (cmd && k.toLowerCase() === 'z') { e.preventDefault(); return e.shiftKey ? A.redo() : A.undo(); }

  if (state.mode === 'edit' || state.mode === 'themes') {     // here the keyboard belongs to what is being edited, not the show
    const t = edTarget(), picked = edPicked(t);
    if (cmd && k.toLowerCase() === 'c') return A.edObj(['copy']);
    if (cmd && k.toLowerCase() === 'v') return A.edPaste();
    if (cmd && k.toLowerCase() === 'd') { e.preventDefault(); return A.edObj(['dup']); }
    if (cmd && k.toLowerCase() === 'a') { e.preventDefault(); state.sels = t.holder.objects.filter(o => !o.locked).map(o => o.id); return render(); }
    if (cmd) return;
    // Clearing from the Edit view is by keys alone, since its right column is the inspector (the app, e4713a6). Here only Esc
    // and the F keys run the show, and only when their row in Settings › Keys clears something: the rest of the keyboard is
    // the editor's. Esc does it only when the editor has nothing for it to do (nothing picked, no drag, a fresh press: the
    // first Esc lets go of a picked box, and a held one never clears)
    { const does = keyAction(k), off = KEY_CLEARS[does] || does === 'hideWords';      // the clears and Hide the Words: what takes something off
      if (off && isFKey(k)) return runKeyAction(does, e);
      if (off && k === 'Escape' && !picked.length && !e.repeat) return runKeyAction(does, e); }
    if (k.toLowerCase() === 't' && !picked.length) return edInsert('text');
    if (!picked.length && (k === 'Delete' || k === 'Backspace')) { e.preventDefault(); return ({ slide: () => A.edSlideOp(['del']), template: () => A.edTplOp(['del']), prop: () => A.edPropOp(['del']), layout: () => A.edLayoutOp(['del']) })[t.type]?.(); }      // with nothing picked on the canvas, Delete acts on the list's picked one, in every list
    if (!picked.length) { if (t.type === 'slide' && (k === 'ArrowUp' || k === 'ArrowDown')) { e.preventDefault(); const n = t.k + (k === 'ArrowUp' ? -1 : 1); if (n >= 0 && n < t.song.slides.length) A.edSlideGo([n]); } return; }
    if (k === 'Escape') { state.sels = []; return render(); }
    if (k === 'Delete' || k === 'Backspace') { e.preventDefault(); return A.edObj(['del']); }
    const by = e.shiftKey ? 1 : 10, mv = { ArrowLeft: [-by, 0], ArrowRight: [by, 0], ArrowUp: [0, -by], ArrowDown: [0, by] }[k];
    if (mv) { e.preventDefault(); const eff = edEff(t); mutate(() => edPicked(edTarget()).filter(o => !o.locked).forEach(o => { const f = eff.find(x => x.id === o.id).frame; o.frame = { ...f, x: f.x + mv[0], y: f.y + mv[1] }; })); }
    return;
  }

  if (phBOpen() && state.mode === 'show') {      // the phone's Bible page: of the keys below, only what runs the screens
    const does = keyAction(keyIdOf(e)) || keyAction(pk) || keyAction(k); if (!cmd && !e.altKey && does !== 'first' && does !== 'last') runKeyAction(does, e); return; }
  const p = phBOpen() ? { deck: null, set: [] } : state.picked, d = p.deck && deckByKey(p.deck);
  if (cmd && d && d.song && p.set.length && 'cxv'.includes(k.toLowerCase())) { e.preventDefault(); return slideOp(p.deck, p.set[0], { c: 'copy', x: 'cut', v: 'paste' }[k.toLowerCase()]); }
  if (cmd && k.toLowerCase() === 'a' && state.mode === 'show') { e.preventDefault();      // ⌘A picks every row of the left column's list
    if (state.src.type === 'pl') { state.itemPick = itemIds(); state.itemAnchor = state.itemPick[0]; } else if (state.src.type === 'lib') state.songPick = librarySongs().map(s => s.id); return renderShowLeft(); }
  if (cmd || e.altKey) return;
  if (e.shiftKey && (k === 'ArrowUp' || k === 'ArrowDown') && state.mode === 'show' && state.src.type === 'pl') { e.preventDefault();      // Shift-↑/↓ grow or shrink the pick from the anchor
    const ids = itemIds(), a = state.itemAnchor || state.openItem || ids[0], c = ids[Math.max(0, Math.min(ids.length - 1, ids.indexOf(state.itemCursor || a) + (k === 'ArrowUp' ? -1 : 1)))];
    state.itemAnchor = a; state.itemCursor = c; state.itemPick = itemRange(a, c); return renderShowLeft(); }
  if ((k === 'Delete' || k === 'Backspace') && state.mode === 'show' && state.src.type === 'pl' && !(d && d.song && p.set.length) && !state.mediaPick.length && itemSel().length) { e.preventDefault(); return removeItems(itemSel()); }
  if ((k === 'Delete' || k === 'Backspace') && state.mediaView && state.mediaPick.length && !(d && d.song && p.set.length)) { e.preventDefault(); const mp = byId(DOC.mediaPlaylists, state.mediaView); if (mp.follow) return refuse('It follows a folder: what is in the folder is in it, by name'); const all = [...state.mediaPick]; state.mediaPick = []; return mutate(() => { mp.items = mp.items.filter(x => !all.includes(x)); }); }      // in a media playlist's view, Delete removes from that playlist only, at once
  if ((k === 'Delete' || k === 'Backspace') && !(d && d.song && p.set.length) && ((state.songPick.length && !phBOpen()) || state.mediaPick.length)) {      // what is picked in the list last clicked
    e.preventDefault(); const songs = !phBOpen() && state.songPick.length, ids = songs ? [...state.songPick] : [...state.mediaPick];
    return confirmDo(songs ? `Delete ${ids.length} song${ids.length > 1 ? 's' : ''}?` : `Take ${ids.length} item${ids.length > 1 ? 's' : ''} out of the bin?`, songs ? 'They leave every library; playlists keep their place and show them as missing. This can’t be undone.' : 'The files stay where they are.', 'Delete', () => mutate(() => {
      if (songs) { DOC.songs = DOC.songs.filter(s => !ids.includes(s.id)); DOC.libraries.forEach(l => { l.songs = l.songs.filter(x => !ids.includes(x)); }); state.songPick = []; }
      else { DOC.media = DOC.media.filter(m => !ids.includes(m.id)); DOC.mediaPlaylists.forEach(pl => { pl.items = pl.items.filter(x => !ids.includes(x)); }); state.mediaPick = []; } }));
  }
  if ((k === 'Delete' || k === 'Backspace') && d && d.song && p.set.length) { e.preventDefault(); const key = p.deck, s = p.set[0], n = p.set.length; return undoable(n > 1 ? `Delete ${n} slides?` : 'Delete this slide?', 'Undo brings them back.', 'Delete', () => slideOp(key, s, 'delete')); }
  if (k === 'Enter' && e.repeat && !(el.closest && el.closest('button, a, summary'))) return e.preventDefault();      // held since something else took it: it shows nothing
  // a key's row goes by its place (keyIdOf); in Bible, letters and digits type a reference whatever a row says
  const does = state.mode === 'bible' && (/^[a-z0-9]$/i.test(pk) || /^[\p{L}\p{N}]$/u.test(k)) ? undefined :      // …or the letter a key types there (ю on the . key of a Russian layout)
     keyAction(keyIdOf(e)) || keyAction(pk) || keyAction(k);
  if (cueHere() && !state.on && ((k === 'ArrowRight' && does === 'next') || (k === 'ArrowLeft' && does === 'previous'))) { e.preventDefault(); return moveCue(k === 'ArrowRight' ? 1 : -1); }      // nothing on screen: the arrows choose (while they are still Next and Previous), Space or Enter put it on
  if ((state.mode === 'bible' || (does !== 'first' && does !== 'last')) && runKeyAction(does, e)) return;      // First and Last wait for Service's own checks below; Bible's run here
  if (state.mode === 'bible' && (k === 'ArrowUp' || k === 'ArrowDown')) { e.preventDefault(); const dir = k === 'ArrowUp' ? -1 : 1;      // as the app has it (a55e297), the owner's rule:
    if (state.on || phBRemote()) return state.on ? step(dir) : undefined;      // something on screen: the arrows stay with it, as Space does
    if (cueHere()) return moveCue(dir);                                // nothing on screen: they move the pick
    const bd = bibleDeck(), at = Math.max(0, bd.slides.findIndex(sl => sl.v === B().ref.from)); setCue('bible', state.bible.opts.per === 'verse' ? at : 0); render(); return followLive('.cued'); }      // nothing picked: pick the passage's first verse
  if (k === 'Enter' && state.mode === 'bible' && phBRemote()) { const at = el.closest && el.closest('button, a, summary, [data-a]'); if (at && !at.matches('#brBody .cued') && at !== brAwaited()) return; e.preventDefault(); return brEnter(e); }      // on another key it presses that one, as ever
  if (k === 'Enter' && state.mode === 'show' && !(el.closest && el.closest('button, a, summary')) && enterWaits()) return e.preventDefault();
  if (k === 'Enter' && cueHere() && !(el.closest && el.closest('button, a, summary'))) { e.preventDefault(); return goCue(); }      // the cued slide or verse goes on screen
  if (state.mode === 'bible' && k.length === 1 && /[\p{L}\p{N}]/u.test(k)) { e.preventDefault(); const f = $('bRef'); f.focus(); f.value = k; f.setSelectionRange(1, 1); f.dispatchEvent(new Event('input', { bubbles: true })); return; }      // a letter starts a new reference, rather than jumping the song on screen
  if (state.mode !== 'show') return;
  if (k === 'ArrowUp' || k === 'ArrowDown') {       // the item above or below, passing over headers
    e.preventDefault(); const dir = k === 'ArrowUp' ? -1 : 1;
    if (state.src.type === 'lib') { const list = librarySongs(), n = list.findIndex(s => s.id === state.openSong) + dir; if (list[n]) A.openSong([list[n].id], 'key'); return; }      // at either end: nothing, silently
    const all = decks(); for (let n = all.findIndex(x => x.key === state.openItem) + dir; n >= 0 && n < all.length; n += dir) if (all[n].kind !== 'header') return A.openItem([all[n].key, 'key']);
    return;      // at either end of the playlist: nothing, silently
  }
  if (k === 'Enter' && !(el.closest && el.closest('button, a, summary'))) {      // the open item goes on screen from its first slide
    const d = decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem)); e.preventDefault(); if (goPicked()) return;
    if (d && d.slides && d.seq.length) return go(d.key, 0); if (d && d.kind === 'media' && d.media) return showMedia(d.media.id); if (d && d.kind === 'mediaPlaylist' && d.mp) return playMediaPlaylist(d.mp.id);
    return;
  }
  const cur = (state.live && deckByKey(state.live.deck)) || decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem));
  if (!cur || !cur.slides) return;
  if ((does === 'first' || does === 'last') && runKeyAction(does, e)) return;
  if (/^[a-z0-9]$/i.test(pk)) {         // a slide's own hot key first, then the group that letter stands for
    const K = pk.toUpperCase(); let s = cur.slides.findIndex(sl => sl.hotkey === K);
    if (s < 0) { const g = DOC.groups.find(x => x.key === K); if (g) s = cur.slides.findIndex(sl => sl.group === g.name && sl.enabled !== false); }
    if (s >= 0) go(cur.key, null, s);
  }
});

// The audio player's moving parts, without redrawing the tab (a redraw would take the slider out of a dragging hand)
function paintAudio() { const a = state.audio, pl = audioPl(), tr = pl && pl.tracks[a.track], s = $('aSeek'); if (!s) return;
  $('aGone').textContent = mmss(a.pos); $('aLeft').textContent = audioLeft(tr, a);
  if (document.activeElement !== s || !pointerHeld) s.value = a.pos; s.style.setProperty('--p', (tr && tr.length ? a.pos / tr.length * 100 : 0) + '%'); }

/* ───────── getting around by keys ───────── */
let chordTimer = 0;
function startChord(kind) { endChord(); state.chord = { kind }; document.body.classList.add('chord-' + kind); chordTimer = setTimeout(endChord, 4000); }
function endChord() { clearTimeout(chordTimer); state.chord = null; document.body.classList.remove('chord-tab', 'chord-media'); }
function chordPick(n) {       // after Option-1…7 or Option-M, a number does that thing: start a timer, show a message, run a macro, show a picture
  const kind = state.chord.kind, sel = kind === 'media' ? '#media .clip[data-drag]' : { Timers: '[data-a^="timer:run"]', Messages: '.card [data-a^="message:"]', Props: '.card [data-a^="prop:"]', Macros: '.lv-run', Stage: '.lv-lay', Audio: '[data-a^="audio:track"]', VoxLive: '.card [data-a^="vox:"]' }[state.tab];
  const el = sel && [...document.querySelectorAll(kind === 'media' ? sel : '#tabbody ' + sel)][n - 1];
  if (el) el.click(); startChord(kind);
}
// The keys, as the app has them (keys.rs, master ed55269 and 1949738): Command on a Mac, Ctrl elsewhere. A browser keeps
// ⌘1–⌘3 for its own tabs, so here the views keep ⌥S, ⌥B and ⌥E (the app: ⌘1, ⌘2, ⌘3); everything else is the app's key.
const toBible = () => { state.mode = 'bible'; render(); const f = $('bRef'); if (f) { f.focus(); f.select(); } return true; };
function cmdKey(code, shift) {
  if (shift) switch (code) {
    case 'Digit1': A.out(['audience']); return true;
    case 'Digit2': A.out(['stage']); return true;
    case 'KeyM': if (state.mode === 'show' || state.mode === 'bible') { if (state.mode === 'bible' && state.bibleNew) state.bible.mediaShown = true; else state.mediaHidden = false; render(); startChord('media'); } return true;
    default: return false;
  }
  switch (code) {
    case 'KeyB': return state.mode === 'edit' || state.mode === 'themes' ? false : toBible();      // in the editor it is Bold
    case 'Comma': A.mode(['settings']); return true;
    case 'KeyF': $('find').focus(); return true;
    case 'KeyP': return altKey('KeyP');
    case 'KeyO': return altKey('KeyO');
    default: return false;
  }
}
function altKey(code) {
  const digit = /^Digit([1-9])$/.exec(code), tabs = [...document.querySelectorAll('#tabs [data-a^="tab:"]')];
  if (digit) { const t = tabs[+digit[1] - 1]; if (!t) return false; t.click(); startChord('tab'); return true; }
  switch (code) {
    case 'KeyS': A.mode(['show']); return true;
    case 'KeyB': return toBible();
    case 'KeyE': A.mode(['edit']); return true;
    case 'KeyP': { state.mode = 'show'; state.srcMenu = true; render(); const b = document.querySelector('.sh-panel .sh-src.on [data-a^="src:"]') || document.querySelector('.sh-panel [data-a^="src:"]'); if (b) b.focus(); return true; }
    case 'KeyO': { if (state.live && state.on && /^(bible|vox)/.test(state.live.deck)) { refuse('The verse or caption on screen has no menu.'); return true; }
      const s = document.querySelector('#slides .live[data-m]') || document.querySelector('#slides .pickd[data-m]'); if (!s) { refuse('Put a slide on screen, or pick one, to open its menu'); return true; }
      const r = s.getBoundingClientRect(), [kind, ...rest] = s.dataset.m.split(':'); openMenu(M[kind](rest.join(':').split(',')), r.left + 24, r.top + 24); return true; }
  }
  return false;
}
const keyList = a => keysDoing(a).map(keyLabel).join('  ');
const onoffKeys = () => html`<button class="btn ${DOC.settings.showKeys ? 'onkey' : ''}" data-a="showKeys">${sw(DOC.settings.showKeys, 'On', 'Off')}</button>`;
A.showKeys = () => { DOC.settings.showKeys = !DOC.settings.showKeys; render(); if (state.sheet) A.keysSheet(); };
// Quick Help (the owner, 28 November: "when the mouse is hovering over the bible input field, the helper text comes down, and
// that's kinda unnecessary when they don't need it … it should only show up if they click on the question mark button in the top
// right, just like Logic Pro has it"). Hints are off until the ? key at the top right is lit. Three hints show whatever it is set to:
// why a greyed control is greyed, the whole of a name cut short, and the ? key's own, since it has to explain itself.
// Drawn two ways for him to choose: a hint under the thing pointed at (the default here), or one panel that stays put (?qh=panel).
// A hint for literally everything (the owner, 28 November: "we should add hints for litterly everything now since people turn it
// on deliberitly to find out what things do"). Where a control has no hint written on it, one comes from, in this order:
// this table, by what the control does (its action, then its action without its last part); then the sentence of the Settings
// row it sits in. A control with neither shows nothing, and the self-test counts those.
const QH_HINTS = {
  find: 'Find a song, a line of its words, or a Bible verse. Press / to start typing.',
  openItem: 'Open this item. Its slides show in the middle; nothing changes on screen.',
  inputPick: 'Use this video input.', inFold: 'Show or hide what is known about this input’s feed.', inMute: 'Turn this input’s sound on or off.', addInput: 'Add a live video input from the network.',
  go: 'Put this slide on screen.', goAt: 'Put this slide on screen.',
  media: 'Show this picture or video on the media layer, behind the words.',
  fillSlot: 'Choose what goes in this empty place in the playlist.',
  mediaKind: 'How pictures and videos go on screen.', playMp: 'Play this media playlist’s items one after another, on the media layer.',
  'trans:Cut': 'Change slides at once, with no fade.', 'trans:Dissolve': 'Fade from one slide to the next.', trans: 'How one slide changes to the next.',
  monitor: 'Which screens this preview shows: the audience’s or the stage’s.',
  'timer:run': 'Start this timer, or stop it.', 'timer:reset': 'Put this timer back to its full time.', timer: 'This timer’s controls.', timerOpen: 'This timer. Click to open its settings under it; click again to fold them away.', timerSet: 'Change this timer. It is kept as you type.', timerClock: 'Choose the time with keys, an hour or five minutes at a step.', timerPad: 'Step the time. It is kept at once.', timerKind: 'How this timer counts: down from a length, down to a time of day, or up.', timerOver: 'Go on counting past the end, so a running-over shows.',
  tab: 'Show this list in the right column.', mode: 'Go to this part of SoftPresenter.', 'mode:settings': 'Open Settings.',
  clear: 'Take this layer off the screens.', 'clear:all': 'Take everything off the screens.',
  bibleSide: 'What the left column shows: the books, the passages shown before, or nothing.',
  bibleBooks: 'Choose a book.', bibleChapter: 'Open this chapter.', bibleVerse: 'Click to pick. Double-click to put it on screen.',
  bRef: 'Type a reference, such as John 3:16, and press Enter.',
  'bibleView:Page': 'Show the chapter as a page of text.', 'bibleView:Slides': 'Show the passage as the slides that go on screen.', bibleView: 'How the passage is laid out here.',
  bibleOptions: 'How verses are split into slides, and what shows with them.', bibleFold: 'Change which translations show.',
  edKind: 'What to edit: slides, themes, props or stage layouts.', edSong: 'Edit this song’s slides.', edSlideGo: 'Edit this slide.',
  edPick: 'Pick this box on the slide. Double-click to rename it.', edZoom: 'How large the slide is drawn here. It doesn’t change the slide.',
  'itab:Text': 'The words’ look: font, size, colour and spacing.', 'itab:Box': 'The box itself: its place, size, turn and order.', 'itab:Animation': 'How the box comes onto the slide and leaves it.', itab: 'A page of this box’s settings.',
  fontSheet: 'Choose the font.', 'edIn:style.weight': 'How heavy the letters are.', 'edIn:style.size': 'The size of the words, in points.',
  'edIn:frame': 'Where the box is and how big, in the slide’s pixels (1920 × 1080).', 'edIn:rotation': 'Turn the box, in degrees.',
  'edIn:opacity': 'How solid the box is. At 100% nothing shows through it.', 'edIn:gradient': 'Fade the background from one colour to another.',
  'edIn:stroke': 'The outline’s width, in points.', 'edIn:style': 'A part of the words’ look.', edIn: 'Change this value.',
  'edStyle:copy': 'Copy this box’s look, to paste onto another.', 'edStyle:paste': 'Give this box the look that was copied.', edStyle: 'Copy or paste a box’s look.',
  'edBump:stroke': 'Outline the box. ⋯ sets the outline’s width and colour.',
  'edToggle:shadow': 'A soft shadow under the box.', 'edToggle:style.bold': 'Bold.', 'edToggle:style.italic': 'Italic.', 'edToggle:style.underline': 'Underline.', 'edToggle:style.strike': 'A line through the words.',
  'edObj:front': 'Bring this box in front of the one above it.', 'edObj:back': 'Send this box behind the one below it.', 'edObj:rename': 'Name this box.', 'edObj:dup': 'Make a copy of this box.', 'edObj:del': 'Delete this box.',
  edSet: 'Use this colour.', thSet: 'Use this colour.', ipop: 'More settings for this row.', edLive: 'Send changes to the screens as they are made.', words: 'Edit all the song’s words at once, as text.',
  section: 'Open this page of Settings.', setup: 'Go through the first-time setup again. Your answers are filled in.',
  scrOpen: 'Open this screen’s settings, or go back to all the screens.', scrOn: 'Switch this screen on or off.',
  scrPurpose: 'What this screen is for. Choosing one sets the screen up for that job.', scrSet: 'Send this screen to this display or output.',
  scrFine: 'The rest of this screen’s settings: layers, see-through, key, colour and edges.', scrLayer: 'Show or hide this layer on this screen.',
  'scrMove': 'Move this screen up or down the list.', scrRemove: 'Remove this screen from SoftPresenter. The display itself is left alone.', scrAdd: 'Add a screen.',
  integ: 'Open this integration’s page.', integAsk: 'Tell us which app or device you’d like SoftPresenter to work with.',
  report: 'Tell us what isn’t working, or what you’d like SoftPresenter to do.', askKind: 'Choose what this is.', askSee: 'Show exactly what is sent with it.',
  updCheck: 'Look for a newer SoftPresenter now.', updNotes: 'What changed in each version.', updCancel: 'Stop the download and delete what was fetched.', updNow: 'Install the update and start SoftPresenter again.',
  reportsSee: 'Show the next report, whole, before anything is sent.', reportsCopy: 'Copy the report.',
  rmDrop: 'Close this device’s connection. It stays remembered.', rmForget: 'Forget this device. It signs in, or pairs, again.', rmForgetAll: 'Forget every device.',
  deckPair: 'Show a one-time code to pair a Stream Deck or Companion.', quickHelp: 'Quick Help: switch it on, then point at anything to see what it does. For every key, press ?',
  keysSheet: 'The list of every key.', sheetClose: 'Close this window.', sheetBtn: null,
  lvPick: 'Choose one. The one in use is ticked.', propOpen: 'Open or close this prop’s settings.', propSet: 'Change this prop. It is kept as you leave the field.', propClears: 'Whether the prop goes away by itself after some seconds.', propPic: 'Make the prop from a picture, without the editor.', macroName: 'This macro’s name.', macroColour: 'This macro’s colour.', propEdit: 'Open this prop in the editor, where it is drawn like a slide.', audioRename: 'Type a new name where the name stands.', audioName: 'The name. Enter keeps it; Escape leaves it as it was.', vidFold: 'Show or put away the deeper control of the video.', vidEnd: 'What the video does when it ends.', vidMark: 'Start or end the video at the place it is at now, every time it plays.', msgTo: 'Where the typed message goes: the audience screens, or the stage. A lit lamp means one is up there.', messageQuick: 'Show what is typed in the field on the screens, or take it off.', messageOpen: 'Open or close this message’s settings.', messageSet: 'Change this message. It is kept as you leave the field.', messageLeaves: 'Whether the message goes away by itself after some seconds.', messageLook: 'How the message is drawn on the screens.', message: 'Show this message on the screens, or take it off.',
  'setPick:copyrightAt,first': 'Show the copyright line on a song’s first slide.', 'setPick:copyrightAt,last': 'Show the copyright line on a song’s last slide.',
  'setPick:copyrightAt,every': 'Show the copyright line on every slide of a song.', 'setPick:copyrightAt,none': 'Never show the copyright line.', setPick: 'Use this choice.',
  'setVal:ccliLicence': 'Your church’s CCLI licence number, shown in the copyright line.', setVal: 'Change this value.',
  endLook: 'Choose the end mark’s sign, size, colour and place.', transPick: 'Change slides this way.', transSheet: 'Every kind of change between slides, with its time and direction.',
  'view:grid': 'Show the slides as a grid of pictures.', 'view:list': 'Show the slides as a list of their words.', 'view:table': 'Show the slides as a table, with their groups and keys.', view: 'How the slides are laid out here.',
  'i:filter': 'Type to show only the items whose names have these letters.', 'i:size': 'How large the slides are drawn here.',
  'edSlideOp:add': 'Add a slide after this one.', 'edSlideOp:dup': 'Make a copy of this slide.', 'edSlideOp:del': 'Delete this slide.', edSlideOp: 'Add, copy, delete or move this slide.',
  'edSlide:label': 'The slide’s group, such as Verse or Chorus.', 'edSlide:template': 'Which of the theme’s layouts this slide uses.', 'edSlide:advance': 'Go on to the next slide by itself after a time.', edSlide: 'A setting of this slide.',
  edThemeOf: 'Edit the theme layout this slide uses.',
  'test:off': 'Take the test picture off the screens.', test: 'Put a test picture on the screens, for lining them up.',
  scrDetails: 'A technical line on every card: its output in full, format, key and theme.', scrAddAsk: 'Add a screen, starting from what it is for.',
  bdChoose: 'Choose the picture the audience screens show where they would be black.', bdClear: 'Take the backdrop away. The screens are black again when nothing is showing.', bdFit: 'Fill the screen with the backdrop, or show all of it.', bdKeep: 'Lit, the backdrop is here every time SoftPresenter opens. Dark, it goes when SoftPresenter quits.', bdSet: 'Use this picture as the backdrop.', bdPl: 'Show every picture, or only this media playlist’s.',
  mirrorOn: 'Let a phone, iPad or Mac show its screen through SoftPresenter.',
  soundMain: 'Make this the main sound output.', sound: 'Choose where this sound plays.', volume: 'How loud the music plays.', soundLevel: 'How loud a video’s sound plays.', 'i:volume': 'How loud the music plays.', 'i:soundLevel': 'How loud a video’s sound plays.',
  'soundStream:music': 'Send music to the stream. Off keeps walk-in music out of it.', 'soundStream:video': 'Send a video’s sound to the stream.',
  groupAdd: 'Add a group, such as Bridge or Tag, with its own colour.', groupName: 'This group’s name.', groupColour: 'This group’s colour.', groupKey: 'The key that goes to this group.',
  'mcpLevel:off': 'No AI assistant can connect.', 'mcpLevel:prep': 'An assistant can find songs and passages and prepare playlists. It can’t change the screens.', 'mcpLevel:run': 'An assistant can also change what is on screen, asking you each time.', mcpLevel: 'What an AI assistant may do.',
  endLookSet: 'Use this for the end mark.', endLookSize: 'Make the end mark smaller or larger.',
  uiSize: 'How large the buttons and words are in your windows.',
  'clickMode:one': 'A click on any slide puts it on screen.', 'clickMode:double': 'A double-click puts a slide on screen. Within the item already on screen, one click does; on the Bible page it always takes two.', 'keyStyle:standard': 'SoftPresenter’s own keys.', 'keyStyle:softprojector': 'Esc and the full stop take the slide off screen.', keyStyle: 'Which set of keys runs the show.',
  keyDoes: 'Choose what this key does in the show.', keyAdd: 'Add another key, or a clicker’s button, and choose what it does.', keysReset: 'Put every key back to what it did at first.',
  cvFilter: 'Show only these rows.',
  brVerse: 'Puts this verse on the screens. Where slides go up with a double-click, the first click rings it and the next puts it up.',
  'step:-1': 'Go back to the slide before.', 'step:1': 'Go on to the next slide.', step: 'Go to the slide before or after.',
  nav: 'Show or hide the playlist.', audioPl: 'Choose which audio playlist plays.', 'i:seek': 'Move to another place in the track.',
  'audio:play': 'Play the track, or pause it.', 'audio:track': 'Play this track.', 'audio:add': 'Add music to this audio playlist.', audio: 'A control of the audio player.',
  out: 'Switch these screens on or off.', menu: 'More to do with this.', say: null };
const qhFind = el => { for (const attr of ['data-a', 'data-c', 'data-i']) { let k = el.getAttribute(attr); if (k && attr === 'data-i') k = 'i:' + k; while (k) { if (QH_HINTS[k]) return QH_HINTS[k]; const cut = Math.max(k.lastIndexOf(','), k.lastIndexOf('.'), k.lastIndexOf(':')); k = cut > 0 ? k.slice(0, cut) : ''; } }
  if (el.id && QH_HINTS[el.id]) return QH_HINTS[el.id];
  const row = el.closest('.sline'), line = row && row.querySelector(':scope > div:first-child > span'); if (line && line.textContent.trim()) return line.textContent.trim();
  if (el.tagName === 'SUMMARY') return 'Open or close this part.';
  return ''; };
const qhHintOf = el => el.getAttribute('title') || el.dataset.hint || qhFind(el);
const QH_PANEL = new URLSearchParams(location.search).get('qh') === 'panel';
const qhOn = () => !!DOC.settings.quickHelp;
const qhPaint = () => { const b = document.querySelector('.keysbtn'); if (b) { b.classList.toggle('onkey', qhOn()); b.setAttribute('aria-pressed', String(qhOn())); }
  let p = document.getElementById('qhpanel'); if (QH_PANEL && qhOn()) { if (!p) { p = document.createElement('div'); p.id = 'qhpanel'; document.body.appendChild(p); } qhSay(null); } else if (p) p.remove(); qhHide(); };
const qhTipEl = () => document.getElementById('qhtip') || (() => { const t = document.createElement('div'); t.id = 'qhtip'; t.hidden = true; t.setAttribute('role', 'tooltip'); document.body.appendChild(t); return t; })();
const qhHide = () => { const t = document.getElementById('qhtip'); if (t) t.hidden = true; };
const qhName = el => (el.getAttribute('aria-label') || (el.querySelector(':scope > span') || el).textContent || '').replace(/\s+/g, ' ').trim().slice(0, 40);
const qhSay = (el, hint) => { const p = document.getElementById('qhpanel'); if (!p) return;
  put(p, html`<div class="qh-h"><span class="cap">Quick Help</span><button class="btn sm" data-a="keysSheet">Every Key</button></div><b>${el ? qhName(el) || 'This' : 'Point at anything'}</b><p>${el ? hint : 'Its name and what it does show here. Click ? again to put Quick Help away.'}</p>`); };
const qhTip = (el, hint) => { const t = qhTipEl(), r = el.getBoundingClientRect(); t.textContent = hint; t.hidden = false; const w = t.offsetWidth, h = t.offsetHeight;
  t.style.left = Math.max(8, Math.min(innerWidth - w - 8, r.left + r.width / 2 - w / 2)) + 'px'; t.style.top = (r.bottom + 8 + h > innerHeight ? r.top - h - 8 : r.bottom + 8) + 'px'; };
// A hint lives in title in this prototype. On pointing, it moves to data-hint so the browser's own tip never shows, and Quick Help decides.
document.addEventListener('mouseover', e => { const el = e.target.closest && e.target.closest('[title], [data-hint], button, select, input, summary, [data-a], [data-c]'); if (!el) { qhHide(); return; }
  if (el.hasAttribute('title')) { el.dataset.hint = el.getAttribute('title'); el.removeAttribute('title'); }
  const hint = el.dataset.hint || qhFind(el); if (!hint) return qhHide();
  const greyed = el.disabled || el.matches('.na, [aria-disabled="true"]'), cut = el.scrollWidth > el.clientWidth + 1, always = greyed || cut || el.dataset.always === '1';
  if (qhOn() && QH_PANEL && !always) { qhHide(); return qhSay(el, hint); }
  // No key says what it is on hover unless ? is lit (the owner, 9 December: "when hovering over any button it shoudnt say what
  // it is, only if the question mark button in the top right is turned on, thats for any button"). Before, a key drawn as a
  // picture alone always said its name. What still shows without ?: why a greyed key is greyed, and a name that is cut off.
  if (qhOn() || always) qhTip(el, hint); else qhHide(); }, true);
document.addEventListener('mouseout', e => { const el = e.target.closest && e.target.closest('[data-hint], button, select, input, summary, [data-a], [data-c]'); if (el && !el.contains(e.relatedTarget)) { qhHide(); if (QH_PANEL && qhOn()) qhSay(null); } }, true);
document.addEventListener('mousedown', qhHide, true);
A.quickHelp = () => { DOC.settings.quickHelp = !qhOn(); qhPaint(); };
A.keysSheet = () => {
  // ← and → move the cue only while they are still Previous and Next; the clears no key does are their buttons alone
  const cueKeys = ['ArrowLeft', 'ArrowRight'].filter(k => DOC.settings.keyDoes[k] === (k === 'ArrowLeft' ? 'previous' : 'next')),
    layersLeft = [['clearSlide', 'the slide'], ['clearMedia', 'media'], ['clearProps', 'props'], ['clearAudio', 'audio'], ['clearMessages', 'messages']].filter(([a]) => !keysDoing(a).length).map(([, w]) => w);
  const groups = [
    // The keys Settings › Keys changes say what they do now: an action no key does is left out, and keys set to do nothing say so
    ['Running the slides', [...[['showSelected', 'Show the chosen slide or verse, as Enter does'], ['showAgain', 'Show again what was hidden or cleared, if nothing went up since'], ['next', 'Next slide'], ['previous', 'Previous slide'], ['first', 'First slide of the song, or verse in Bible'], ['last', 'Last slide of the song, or verse in Bible']].filter(([a]) => keysDoing(a).length).map(([a, what]) => [keyList(a), what]),
      ['↑  ↓', 'The item above or below, picked at its first slide; in Bible, the verse before or after'], ['Enter', 'The picked slide or verse goes on screen (after a search, or ↑ ↓)'],
      ...(cueKeys.length ? [[cueKeys.map(keyLabel).join('  '), `With nothing on screen, move the pick; ${[...keysDoing('next').filter(k => k !== 'ArrowRight').map(keyLabel), 'Enter'].join(' or ')} puts it on`]] : []), ['A letter', 'Jump to a group (C for the chorus), or a slide’s own hot key']]],
    ['Clearing', (cl => [...cl.filter(([a]) => keysDoing(a).length).map(([a, what]) => [keyList(a), what]),
      ...(!keysDoing('clearAll').length ? [['Button only', 'Clear everything: the Clear All key']] : []),
      ...(layersLeft.length ? [['Button only', `Clear ${layersLeft.length > 1 ? layersLeft.slice(0, -1).join(', ') + ' or ' + layersLeft[layersLeft.length - 1] : layersLeft[0]}: the layer keys under the preview`]] : []),
      ...(keysDoing('nothing').length ? [[keyList('nothing'), 'Nothing in the show, as set in Settings › Keys']] : [])])([['clearAll', 'Clear everything'], ['hideWords', 'Hide the words; the background stays up'], ['clearSlide', 'Clear the slide'], ['clearMedia', 'Clear the media'], ['clearProps', 'Clear the props'], ['clearAudio', 'Stop the audio'], ['clearMessages', 'Clear the message']])],
    ['Going places', [...[['goService', 'Service'], ['goBible', 'Bible'], ['addToPlaylist', 'Add the open song, or the passage, to the playlist'], ['removeFromPlaylist', 'Take the picked items out of the playlist']].filter(([a]) => keysDoing(a).length).map(([a, what]) => [keyList(a), what]), ['⌥S  ⌥B  ⌥E', 'Service, Bible (ready for a reference), Edit (in the app ⌘1 ⌘2 ⌘3; a browser keeps those)'], ['⌘B', 'Bible, too (Bold while editing a slide)'], ['⌘,', 'Settings'], ['⌘P', 'Playlists and libraries'], ['/  ⌘F', 'Find a song, a line or a verse'], ['?', 'This list']]],
    ['The live tools', [['⌥1 … ⌥7', 'Open Timers, Messages, Props, Macros, Stage, Audio, VoxLive'], ['then 1 … 9', 'Start that timer, show that message or prop, run that macro, switch the stage to that layout, play that track'], ['⇧⌘M  then 1 … 9', 'Show that picture or video'], ['⇧⌘1  ⇧⌘2', 'Audience screens, stage screens, on or off'], ['⌘O', 'The menu for the slide on screen']]],
    ['Menus and windows', [['↑  ↓', 'Move'], ['→  ←', 'Open a group of choices; go back'], ['Enter', 'Choose'], ['Esc', 'Close']]],
    ['Changing things', [['⌘Z  ⇧⌘Z', 'Undo, redo'], ['⌘C  ⌘X  ⌘V', 'Copy, cut, paste the picked slides (objects in Edit)'], ['Delete', 'Delete what is picked: what Undo brings back goes at once (playlist items, slides, a media playlist’s items); songs in a library, pictures in the bin and screens ask first'], ['⇧↑  ⇧↓  ⌘A', 'Pick several in the left column: grow the pick, or pick them all'], ['T  ⌘D  ⌘A', 'In Edit: a new text box, duplicate, pick everything'], ['Arrows', 'In Edit: nudge the picked object (Shift for one pixel)'], ['⌘B  ⌘I  ⌘U', 'Typing in a box: bold, italic, underlined, for the words selected (or the whole box)']]],
  ];
  openSheet({ title: 'Keys', wide: true, body: html`<div class="ui-keyson"><b>Show keys on buttons</b><span>A small tag beside each button with its key. Also in Settings › Keys.</span>${onoffKeys()}</div><div class="ui-keys">${groups.map(([name, rows]) => html`<section><span class="cap">${name}</span>${rows.map(([k, what]) => html`<div class="ui-key"><span class="ks">${k.split(/\s{2,}/).map(x => html`<kbd class="st-key mono">${keyText(x)}</kbd>`)}</span><span>${what}</span></div>`)}</section>`)}</div>`,
    note: 'The keys listed in Settings › Keys do what it says there. Any other key can be added.', buttons: [{ t: 'Done', primary: true }] });
};

/* ───────── find: songs, lines and verses from one box ───────── */
// On the remote page a reference typed in the search box opens the Bible page, the phone's or the wide one, and is looked up there. The app judges it: this
// only tells what looks like one, a book's name and a chapter (in any language), and after them perhaps a verse or more ([1]). A bare
// number is a song's.
const FIND_REF = /^\s*(?:[1-5]\s*\.?\s*)?\p{L}[\p{L}\p{M}\s.’'-]*\d+(?:(\s*[:.,]\s*|\s+)\d+[\d\s:.,;–-]*)?\s*$/u;
A.phBFind = () => { const f = $('find'), ref = f.value.trim(); f.value = ''; renderFind(); f.blur(); if (!ref) return; A.mode(['bible']); phBAsk(ref); };
function renderFind() {
  const box = $('found'), text = $('find').value, want = text.trim().toLowerCase(), ref = parseRef(text);
  if (want && waits(renderFind)) return;      // a result pressed with a mouse takes the keyboard from the box, which draws the list again
  box.hidden = !want; phFoundRoom(); if (!want) { $('foundSay').textContent = $('foundSay').said = ''; return; }
  // each result says what kind it is at a glance: a note in the library tint for a song, an open book in the scripture tint for the Bible
  const row = (a, title, tag, line, ref) => { const kind = a.startsWith('bible') ? 'bible' : 'song', drag = kind === 'bible' ? 'passage,' + a.slice(10) : 'song,' + a.slice(9).split(',')[0];
    return html`<button class="fd-row ${kind}" data-a="${a}" ${ref ? { 'data-ref': ref } : {}} draggable="true" data-drag="find:${drag}" title="Drag it into a playlist${kind === 'song' ? ' or a library' : ''}"><i class="fd-ico">${kind === 'bible' ? I.book : I.note}</i><b>${title}</b><span class="mono">${tag}</span><em>${line}</em></button>`; };
  const refOf = (s, k) => { const id = slideId({ song: s, slides: s.slides }, s.slides[k]); return id && `${s.same || s.id} ${id}`; };      // same: its id changes with the library
  const lang = readLang(text), bib = bibleIn(lang) || 'kjv', short = BIBLE_DATA.bibles[bib].short;      // Bible rows in the language being read
  const noBible = phBRemote();      // the sample's verses are not the app's, which is asked (phBFind)
  const asks = noBible && FIND_REF.exec(text), askRow = asks && html`<button class="fd-row bible" data-a="phBFind"><i class="fd-ico">${I.book}</i><b>${text.trim()}</b><span class="mono">Bible</span><em data-say>Look Up</em></button>`;
  const rows = !ref || noBible ? [] : ref.missing ? [html`<div class="none">This sample only has ${BIBLE_SAMPLE}</div>`] : [row(`bibleOpen:${ref.book},${ref.chapter},${ref.from},${ref.to}`, refTitle(ref, bib), `Bible · ${short}`, bibleText(bib, ref.book, ref.chapter, ref.from))];
  if (askRow && asks[1]) rows.push(askRow);      // with a verse it can hardly be a song: first, so Enter takes it. A chapter alone ("Psalm 23") may be, and comes after them
  let n = 0; const shown = new Set();      // the app's ids of the songs listed already
  for (const s of DOC.songs) for (let k = 0; k < s.slides.length && n < 6; k++) if ([s.title, s.slides[k].group, allWords(s.slides[k])].join('\n').toLowerCase().includes(want)) { shown.add(s.appId); rows.push(row(`findSong:${s.id},${k}`, s.title, s.slides[k].group ? `Song · ${s.slides[k].group}` : 'Song', slideWords(s.slides[k]).split('\n')[0], refOf(s, k))); n++; }
  if (/^\d+$/.test(want)) for (const s of DOC.songs) if (s.from && s.from.no === +want) { rows.push(row(`findSong:${s.id},0`, s.title, `Song · № ${s.from.no}`, slideWords(s.slides[0]).split('\n')[0], refOf(s, 0))); n++; }      // a song from the catalog, by the catalog's number for it
  rows.push(...catFind(want, Math.max(2, 6 - n)));      // then the downloaded songbooks' songs, before Bible verses
  if (!ref && !noBible && want.length >= 3) { let b = 0; const src = BIBLE_DATA.text[bib]; for (const book in src) for (const ch in src[book]) for (const v in src[book][ch]) if (b < 3 && src[book][ch][v].toLowerCase().includes(want)) { rows.push(row(`bibleOpen:${book},${ch},${v},${v}`, refTitle({ book, chapter: +ch, from: +v, to: +v }, bib), `Bible · ${short}`, src[book][ch][v])); b++; } }
  const lib = asks && asks[1] ? null : remoteFind(text.trim());      // a reference with a verse is no song
  if (lib) for (const x of lib.songs) if (!shown.has(x.id)) rows.push(html`<button class="fd-row song" data-a="findLib:${x.id},${x.at}"><i class="fd-ico">${I.note}</i><b class="rm-content">${x.title}</b><span class="mono">Song</span><em data-say>All Songs</em></button>`);
  if (askRow && !asks[1]) rows.push(askRow);
  // The list has a line at its foot saying what the keys do. After a drop the box rests: it has given the keyboard back to
  // the show (Space, the arrows, Return and letters run the slides), so the list says so and steps back: its rows dim, the
  // box's words dim, and / shows in the box again. The rows still drag, for the next song. (SoftPresenter2's ask, 27 November.)
  const resting = document.activeElement !== $('find');
  box.classList.toggle('resting', resting); $('find').classList.toggle('resting', resting);
  // a screen reader hears it from a line that is always there: one put in with its words already in it isn't read out
  const says = rows.length ? '' : lib && lib.wait ? 'Looking…' : 'Nothing found'; if ($('foundSay').said !== says) $('foundSay').textContent = $('foundSay').said = says;
  put(box, rows.length ? rows : lib && lib.wait ? html`<div class="none">Looking…</div>` : html`<div class="none">Nothing found</div>${REMOTE.on ? html`<button class="fd-row song" data-a="findAll"><i class="fd-ico">${I.library}</i><b>All Songs</b></button>` : ''}`, resting
    ? html`<div class="fd-foot rest"><span>The keys run the slides again.</span><span><b>Drag</b> another in</span><span><kbd>/</kbd> or a click in the box to search again</span><span><kbd>${keyText('esc')}</kbd> Close</span></div>`
    : html`<div class="fd-foot"><span><kbd>↵</kbd> Open</span><span><kbd>${keyText('⌘↵')}</kbd> Add to Playlist</span><span><kbd>${keyText('esc')}</kbd> Close</span></div>`);
}
// the list follows the box: typing while it holds the keyboard, resting when it doesn't; a click anywhere else while it rests
// ends the search, as Esc does (the list would otherwise stay over the slides' top line)
$('find').addEventListener('focus', () => { phFindFrom(); phBackRoom(); if ($('find').value.trim()) renderFind(); });
$('find').addEventListener('blur', () => setTimeout(() => { if ($('find').value.trim()) renderFind(); }, 0));
document.addEventListener('pointerdown', e => { const f = $('find'); if (!f.value.trim() || document.activeElement === f) return;
  if (e.target.closest && (e.target.closest('#found') || e.target.closest('#find') || e.target.closest('.ph-back-svc'))) return; f.value = ''; renderFind(); }, true);
// ⌘Return in find: the first result goes into the playlist in front (a passage as one item), and nothing goes on screen
// The first result, which Enter and Show Selected take; the key under "Nothing found" is none
function firstFound() { return document.querySelector('#found [data-a]:not([data-a="findAll"])'); }
function findAdd() {
  const f = $('find'), r = parseRef(f.value), first = firstFound(), p = state.src.type === 'pl' ? playlist() : DOC.playlists[0];
  let item = null, name = '';
  if (r && !r.missing) { item = { kind: 'passage', passage: { book: r.book, chapter: r.chapter, from: r.from, to: r.to } }; name = refTitle(r); }
  else if (first && first.dataset.a.startsWith('findSong:')) { const id = first.dataset.a.slice(9).split(',')[0]; item = { kind: 'song', song: id }; name = songById(id).title; }
  else if (first && first.dataset.a.startsWith('findLib:')) { item = { kind: 'song' }; name = first.querySelector('b').textContent; }      // refused with the rest: see mutate, in remote.js
  else if (first && first.dataset.a.startsWith('findCat:')) { const key = first.dataset.a.slice(12).split(',')[0]; item = { kind: 'song', catKey: key }; name = catSong(key).title; }      // from the catalog: it joins the library as it goes in
  else if (first && first.dataset.a.startsWith('bibleOpen:')) { const [book, ch, v] = first.dataset.a.slice(10).split(','); item = { kind: 'passage', passage: { book, chapter: +ch, from: +v, to: +v } }; name = refTitle(item.passage); }
  if (!item) return refuse(remoteLooking() ? 'Looking…' : 'Nothing to add');
  mutate(() => { if (item.catKey) { item.song = catJoin(item.catKey).id; delete item.catKey; } p.items.push({ id: newId('it'), ...item }); }); f.value = ''; renderFind(); f.blur(); if (!(state.mode === 'show' && state.src.type === 'pl' && p === playlist())) toast(`${name} added to ${p.name}`);      // only when it went out of sight
}
A.findSong = ([id, k]) => { if (state.phFrom) state.phFrom.found = true;       // jump to it and cue that slide; nothing goes on screen until Enter
  $('find').value = ''; $('found').hidden = true; $('find').blur(); state.mode = 'show'; deckCache = null;
  const onPhone = document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches && typeof phGo === 'function';      // on the phone the song found opens, with the slide marked
  let d = decks().find(x => x.song && x.song.id === id);
  if (!d) { state.src = { type: 'lib', id: 'all' }; state.openSong = id; deckCache = null; d = decks()[0]; } else if (state.src.type === 'lib') state.openSong = id; else state.openItem = d.key;
  setCue(d.key, null, +k); render();
  const show = () => { const el = document.querySelector('#slides .cued'); if (el) el.scrollIntoView({ block: 'center' }); };
  if (onPhone) return requestAnimationFrame(() => { phGo('slides'); show(); requestAnimationFrame(show); });      // the list is hidden until its page shows, and a hidden list cannot be scrolled (the app session's fourth pass, 15 December)
  show();
};

/* ───────── the clock: it changes only the text it owns, and redraws the rest only when something really changed ───────── */
function paintClock() {
  $('clock').textContent = new Date().toLocaleTimeString('en-GB');
  for (const t of DOC.timers) { const el = document.querySelector(`[data-time="${CSS.escape(t.id)}"]`); if (el) el.textContent = fmt(t.left); }
  const run = DOC.timers.find(t => t.run && !(t.app && t.app.by_itself && !t.app.on_screen)), rt = $('runTimer');      // one that counts because it is its day only while a screen shows it, as in the window
  rt.hidden = !run; if (run) { if (!rt.firstChild || rt.firstChild.nodeType !== 1) { const n = document.createElement('span'), tm = document.createElement('span'); n.className = 'rt-n'; tm.className = 'rt-t'; rt.replaceChildren(n, tm); } rt.firstChild.textContent = run.name; rt.lastChild.textContent = fmt(run.left); rt.title = run.name; }      // the name gives way before the time does
  const r = rowVideo(), m = r && r.m, v = r ? r.v : state.video;
  if (m && $('vSeek')) { if (document.activeElement !== $('vSeek')) $('vSeek').value = v.pos; $('vSeek').style.setProperty('--p', (m.length ? v.pos / m.length * 100 : 0) + '%'); $('vGone').textContent = mmss(v.pos); const left = Math.max(0, vidEndAt(m) - v.pos); $('vLeft').textContent = '-' + mmss(left);
    const soon = state.vidLook && v.playing && vidEnd(m, v) !== 'loop' && left <= 30, last = soon && left <= 10; for (const id of ['vLeft', 'vLeftD']) { const e = $(id); if (e) { e.textContent = '-' + mmss(left); e.classList.toggle('soon', !!soon && !last); e.classList.toggle('last', !!last); } } if ($('vGoneD')) $('vGoneD').textContent = mmss(Math.max(0, v.pos - (m.in || 0))); }
  if (onApp() && !r && $('roBig') && inputSince() != null) $('roBig').textContent = mmss(inputSecs());      // a video input's time since its first picture came
  const a = state.audio, pl = audioPl(), tr = pl && pl.tracks[a.track];
  paintAudio();
  if ($('lvAdv')) $('lvAdv').textContent = state.advanceLeft;
  renderMonitor();
}
function tick() {
  if (typeof REMOTE !== 'undefined' && REMOTE.on) return remoteTick();      // the app keeps the time: nothing is worked out here but the clocks
  let changed = false;
  for (const t of DOC.timers) { if (!t.run || LINK.on) continue; /* linked, the app keeps the time */ if (t.kind === 'up') { t.left++; if (t.end != null && !t.over && t.left >= t.end) { t.run = false; changed = true; } } else { if (t.kind === 'to') t.left = secondsTo(t.at); else if (t.left > 0 || t.over) t.left--; if (t.left <= 0 && !(t.over && t.kind === 'down')) { t.left = 0; t.run = false; changed = true; } } }      // Runs over: a count down goes on below zero, a count up goes on past Stops at
  const m = videoOn(), v = state.video;
  if (m && m.url && v.playing && !$('monVideo').hidden) { const el = $('monVideo'); v.pos = Math.floor(el.currentTime); if (el.ended) { if (state.mediaPl) state.mediaPl.left = 0; else { v.playing = false; changed = true; } } }
  else if (m && v.playing) { v.pos++; const hi = vidEndAt(m); if (v.pos >= hi) { const e = vidEnd(m, v); if (state.mediaPl) { v.pos = m.length; state.mediaPl.left = 0; } else if (e === 'loop') v.pos = m.in || 0; else { v.pos = hi; v.playing = false; changed = true; if (e === 'clear' || e === 'next') clear('media'); if (e === 'next') step(1); } } }
  if (state.mediaPl) { const mp = byId(DOC.mediaPlaylists, state.mediaPl.id), cur = mp && mediaById(mp.items[state.mediaPl.n]);
    if (!mp) state.mediaPl = null; else { if (!cur || !cur.video) state.mediaPl.left--; if (state.mediaPl.left <= 0) { state.mediaPl.n = (state.mediaPl.n + 1) % mp.items.length; state.mediaPl.left = 8; showMedia(mp.items[state.mediaPl.n], true); changed = true; } } }
  if (state.ann && state.ann.media) { const am = annMedia(), av = state.annVideo; if (!am) state.ann = null;
    else if (am.video && av && av.playing) { av.pos++; if (av.pos >= am.length) { if (av.loop) av.pos = 0; else { av.pos = am.length; av.playing = false; changed = true; } } } }
  else if (state.ann && !state.ann.remote) { const s = songById(state.ann.song); if (!s) state.ann = null; else if (--state.ann.left <= 0) { state.ann.q = (state.ann.q + 1) % s.slides.length; state.ann.left = s.slides[state.ann.q].advance || 8; changed = true; } }
  if (state.message && state.messageLeft > 0 && --state.messageLeft === 0) { const msg = byId(DOC.messages, state.message); if (msg && msg.once) DOC.messages.splice(DOC.messages.indexOf(msg), 1); state.message = null; changed = true; }
  for (const id of [...state.propsOn]) { const p = byId(DOC.props, id); if (p && p.left > 0 && --p.left === 0) { state.propsOn.splice(state.propsOn.indexOf(id), 1); changed = true; } }
  const a = state.audio, pl = audioPl();
  if (a.playing && pl && pl.tracks[a.track] && pl.tracks[a.track].url) a.pos = Math.floor(audioEl.currentTime);      // a real file keeps its own time
  else if (a.playing && pl && pl.tracks[a.track]) { a.pos++; if (a.pos >= pl.tracks[a.track].length) { audioEnded(a, pl); changed = true; } }
  if (state.advanceLeft > 0 && state.on && --state.advanceLeft === 0) return step(1);
  const typing = document.activeElement && document.activeElement.matches('input, textarea, select, [contenteditable]');
  { const b = $('roBig'), im = state.mediaOn && mediaById(state.mediaOn), rv = rowVideo(); if (b) b.textContent = rv ? mmss(Math.max(0, vidEndAt(rv.m) - rv.v.pos)) : im && im.input ? mmss(inputSecs()) : b.textContent; }
  { const e = $('inTime'), im = state.mediaOn && mediaById(state.mediaOn); if (e && im && im.input) { e.textContent = mmss(inputSecs()); const f = $('inFrames'), x = inputOf(im); if (f && x) f.textContent = inputFrames(x); } }      /* a live input's stats count on */
  if (changed && !typing && !state.menu && !drag) render(); else paintClock();
}

/* ───────── start ───────── */
// Served by SoftPresenter, the address's testing switches (?demo=, ?selftest…) are ignored: a demo presses buttons, and there they would press them in the real app.
const q = new URLSearchParams(REMOTE_MODE === 'app' ? '' : location.search);
if (REMOTE_MODE) { document.body.classList.add('rm-page'); remoteStart(); const away = new URLSearchParams(location.search).get('away');      // ?remote=fixture&away=lost|stopped: the page without the app, held to be looked at
  if (away && REMOTE_MODE === 'fixture') setTimeout(() => { REMOTE.hold = true; REMOTE.socket && REMOTE.socket.close(away === 'stopped' ? 4000 : 1006); }, 600); }      // served by SoftPresenter: its own state; only reads are sent until someone presses something
else { go(DOC.playlists[0].items[3].id, null, 2); showMedia('m1'); }          // start as the app's sample does
tick(); setInterval(tick, 1000);
requestAnimationFrame(() => scrollToDeck(state.openItem, false));
const DEMOS = {
  pres: () => presChoice('Sermon.pptx'), preskey: () => presChoice('Easter.key'), presnone: () => { state.noDrawApp = true; presChoice('Easter.key'); }, presin: () => { presImport('Sermon.pptx', 'slides'); },      // Testing aid: ?demo=name opens a state to look at
  bible: () => { lookUp(parseRef('ps 23 1-4')); go('bible', null, 1); }, bibleRows: () => { state.mode = 'bible'; B().fold = false; B().view = 'slides'; render(); }, bibleOptions: () => { state.mode = 'bible'; render(); A.bibleOptions(); },
  bibles: () => { state.mode = 'bible'; render(); A.biblesSheet(); },
  biblenew: () => { state.bibleNew = true; DEMOS.bible(); }, biblesnew: () => { state.bibleNew = true; DEMOS.bible(); A.bbOpen(); }, biblenewone: () => { state.bibleNew = true; B().rows.splice(1); DEMOS.bible(); }, biblenewpassage: () => { state.bibleNew = true; B().opts.per = 'passage'; B().opts.refAt = 'none'; DEMOS.bible(); },
  backdrop: () => { DOC.settings.edBackdrop = 'check'; DEMOS.edit(); }, backdropblack: () => { DOC.settings.edBackdrop = 'slide'; DEMOS.edit(); }, backdroplight: () => { DOC.settings.edBackdrop = 'light'; DEMOS.edit(); }, backdropmedia: () => { DOC.settings.edBackdrop = 'media'; DEMOS.edit(); },
  animtab: () => { DEMOS.edit(); state.itab = 'Animation'; render(); },
  animset: () => { DEMOS.edit(); const o = edTarget().holder.objects.find(x => x.id === state.sels[0]); o.build = { in: 'Fly In', from: 'Bottom', when: 'On a click of Next', delay: 0, secs: 0.5, out: 'Dissolve', byPara: true }; state.itab = 'Animation'; render(); },
  animin: () => { DEMOS.animset(); state.ipop = 'animin'; render(); }, animout: () => { DEMOS.animset(); state.ipop = 'animout'; render(); },
  // media in rows: many items (mediarows), three rows (mediarows3), one (mediarows1); add ?mediarow=1 for the one long row
  mediarows: () => { if (DOC.media.some(x => x.id === 'mx0')) return render(); const base = DOC.media.slice(); for (let i = 0; i < 17; i++) { const b = base[i % base.length]; DOC.media.push({ ...b, id: 'mx' + i, name: ['Sunrise', 'Pines', 'Harbour', 'Linen', 'Slate', 'Meadow', 'Dusk', 'Stone', 'River', 'Cloud', 'Field', 'Amber', 'Night', 'Shore', 'Hills', 'Frost', 'Ember 2'][i] }); } render(); },
  mediarows3: () => { DOC.settings.mediaRows = 3; DEMOS.mediarows(); }, mediarows2: () => { DOC.settings.mediaRows = 2; DEMOS.mediarows(); },
  boxtab: () => { DEMOS.edit(); state.itab = 'Box'; render(); }, boxgrad: () => { DEMOS.edit(); state.ipop = 'boxgrad'; render(); }, boxoutline: () => { DEMOS.boxtab(); state.ipop = 'boxoutline'; render(); },
  edit: () => { enterEdit(DOC.playlists[0].items[3].id, 2); state.sels = [edTarget().holder.objects[0].id]; state.itab = 'Text'; render(); }, editShape: () => { enterEdit(DOC.playlists[0].items[3].id, 0); edInsert('shape', 'star'); }, textnew: () => { state.inspNew = true; DEMOS.edit(); }, textnewshadow: () => { state.inspNew = true; state.ipop = 'shadow'; DEMOS.edit(); }, textnewspacing: () => { state.inspNew = true; state.ipop = 'spacing'; DEMOS.edit(); }, textnewlines: () => { state.inspNew = true; state.ipop = 'lines'; DEMOS.edit(); }, textnewgrad: () => { state.inspNew = true; state.ipop = 'gradient'; DEMOS.edit(); },
  themes: () => { state.mode = 'themes'; render(); }, layout: () => editOther('layout', DOC.stageLayouts[0].id), prop: () => editOther('prop', DOC.props[1].id),
  settings: () => { state.mode = 'settings'; render(); }, integrations: () => { state.mode = 'settings'; state.section = 'Integrations'; render(); }, groups: () => { state.mode = 'settings'; state.section = 'Groups'; render(); },
  coverage: () => { state.mode = 'settings'; state.section = 'Coverage'; render(); }, general: () => { state.mode = 'settings'; state.section = 'General'; render(); },
  video: () => { showMedia('m4'); state.video.pos = 37; render(); }, library: () => { state.srcMenu = true; render(); }, lib: () => A.src(['lib', 'all']),
  menu: () => { const el = document.querySelector('[data-m^="slide:"]'), r = el.getBoundingClientRect(); openMenu(M.slide(el.dataset.m.slice(6).split(',')), r.left + 60, r.top + 40); },
  easy: () => { DOC.settings.view = 'easy'; render(); }, table: () => { DOC.settings.view = 'table'; render(); }, newsong: () => A.newSong(), import: () => A.importSheet(), setup: () => A.setup([0]),
  audio: () => { state.tab = 'Audio'; A.audio(['track', '1']); }, macros: () => { state.tab = 'Macros'; render(); }, props: () => { state.tab = 'Props'; A.prop([DOC.props[0].id]); A.prop([DOC.props[1].id]); A.message([DOC.messages[1].id]); },
  stage: () => { state.monitor = 'Stage'; state.tab = 'Stage'; DOC.timers[0].run = true; render(); }, vox: () => { state.tab = 'VoxLive'; A.vox(['v1']); }, voxlook: () => { state.mode = 'settings'; state.section = 'Integrations'; render(); A.voxLook(['v1']); },
  keys: () => { state.mode = 'settings'; state.section = 'Keys'; render(); },
  remote: () => { state.mode = 'settings'; state.section = 'Phone remote'; render(); },
  integ: (id) => { state.mode = 'settings'; state.section = 'Integrations'; state.integ = id; render(); },
  integlist: () => DEMOS.integ(null), ha: () => { haSt().on = true; DEMOS.integ('ha'); }, haoff: () => DEMOS.integ('ha'), hadown: () => { Object.assign(haSt(), { on: true, unreachable: true }); DEMOS.integ('ha'); },
  // A video that dims the lights as it starts and brings them up as it ends (the owner's first case); hamedia shows it connected, hamediaoff dimmed
  hamedia: () => { haSt().on = true; DEMOS.hamediaoff(true); }, hamediaoff: (on) => { const v = DOC.media.find(m => m.video) || DOC.media[0]; v.starts = [{ do: 'ha', kind: 'scene', name: 'Sanctuary dim' }]; v.ends = [{ do: 'ha', kind: 'light', name: 'House lights', on: true, level: 100, fade: 3 }, { do: 'run', id: DOC.macros[0] && DOC.macros[0].id }];
    if (!on) haSt().on = false; state.mode = 'show'; render(); mediaActsSheet(v.id); },
  macronewer: () => { haSt().on = true; const m = DOC.macros[0]; m.steps = [...m.steps.slice(0, 1), { do: 'unknown', raw: { kind: 'midi_note', channel: 1, note: 60 } }, { do: 'ha', kind: 'scene', name: 'Worship' }]; state.mode = 'show'; state.tab = 'Macros'; state.macroOpen = m.id; render(); },
  macrosbroken: () => { DOC.settings.broken = { macros: true }; state.mode = 'show'; state.tab = 'Macros'; render(); toast('macros.json couldn’t be read. It is left as it was; macros can’t be changed until SoftPresenter starts again.', { kind: 'trouble' }); },
  binbroken: () => { DOC.settings.broken = { bin: true }; state.mode = 'show'; render(); },
  hapack: () => { haSt().on = true; const m = DOC.macros[0]; m.steps = [m.steps[0], { do: 'ha', kind: 'scene', name: 'Sanctuary dim', held: 'pack' }, { do: 'ha', kind: 'scene', name: 'Worship' }]; state.mode = 'show'; state.tab = 'Macros'; state.macroOpen = m.id; render(); },
  findsongs: () => { state.mode = 'settings'; state.section = 'Song files'; render(); },
  findresults: () => { const f = fsState(); Object.assign(f, { phase: 'results', rows: FIND_SAMPLE.slice(), picked: { f1: true, f2: true, f3: true } }); DEMOS.findsongs(); },
  findsearching: () => { const f = fsState(); Object.assign(f, { phase: 'searching', rows: FIND_SAMPLE.slice(0, 2), picked: { f1: true, f2: true }, where: 'Downloads' }); DEMOS.findsongs(); },
  findnone: () => { Object.assign(fsState(), { phase: 'none', rows: [] }); DEMOS.findsongs(); },
  findimporting: () => { const f = fsState(); Object.assign(f, { phase: 'importing', rows: FIND_SAMPLE.slice(), picked: { f1: true, f2: true, f3: true }, pct: 40, total: 3518, done: FIND_SAMPLE.slice(0, 3), skipped: 29 }); DEMOS.findsongs(); },
  finddone: () => { const f = fsState(); Object.assign(f, { phase: 'done', rows: FIND_SAMPLE.slice(), picked: { f1: true, f2: true, f3: true }, total: 3518, done: FIND_SAMPLE.slice(0, 3), skipped: 29 }); DEMOS.findsongs(); },
  integvox: () => DEMOS.integ('vox'), integvoxoff: () => { DOC.voxlive.connected = false; DEMOS.integ('vox'); }, integwla: () => { const st = catState(); st.have = { en: { at: Date.now() - 3 * 864e5 } }; st.dl = { ru: { pct: 42 } }; DEMOS.integ('wla'); },
  integwlanone: () => DEMOS.integ('wla'), integwlaoff: () => { catState().offline = true; DEMOS.integ('wla'); }, integwlalook: () => { catState().looking = true; DEMOS.integ('wla'); },
  integcanva: () => { DOC.settings.canva = true; DEMOS.integ('canva'); }, integcanvaoff: () => { DOC.settings.canva = false; canvaSt().oldScript = true; DEMOS.integ('canva'); },
  integcanvanew: () => { DOC.settings.canva = true; Object.assign(canvaSt(), { pages: 0, divider: 0, design: '' }); DEMOS.integ('canva'); },
  integtimely: () => { timelySt().on = true; DEMOS.integ('timely'); }, integtimelyoff: () => DEMOS.integ('timely'),
  // TimelyChurch's card in each state the app's has (the same names as the app's SOFTPRESENTER_TIMELYCHURCH_SHOW, where it has them)
  integtimelyheld: () => { const t = timelySt(); t.on = true; t.services[0].held = true; DEMOS.integ('timely'); },
  integtimelyheldtwo: () => { const t = timelySt(); t.on = true; t.services[0].held = t.services[2].held = true; DEMOS.integ('timely'); },
  integtimelyunreachable: () => { Object.assign(timelySt(), { on: true, trouble: true }); DEMOS.integ('timely'); },
  integtimelyunread: () => { Object.assign(timelySt(), { on: true, unread: 'locked' }); DEMOS.integ('timely'); },
  integtimelydenied: () => { Object.assign(timelySt(), { on: true, unread: 'denied' }); DEMOS.integ('timely'); },
  integtimelypaused401: () => { Object.assign(timelySt(), { on: true, paused: 'TimelyChurch didn’t recognise this computer’s connection just now. If it keeps saying so, disconnect here and connect again with a new pairing code.' }); DEMOS.integ('timely'); },
  integtimelypaused403: () => { Object.assign(timelySt(), { on: true, paused: 'Your church’s TimelyChurch subscription isn’t active, so its services can’t come in for now.' }); DEMOS.integ('timely'); },
  integtimelypairing: () => { timelySt().pairing = true; DEMOS.integ('timely'); },
  integtimelywait: () => { timelySt().wait = '2:32 PM'; DEMOS.integ('timely'); },
  integtimelycode: () => { DEMOS.integ('timely'); const f = $('timelyCode'); f.value = 'DEMO-20'; TYPED.timelyCode(f.value); },
  integtimelyrefused: () => { timelySt().said = 'TimelyChurch didn’t take that pairing code. Make a new one in TimelyChurch (Worship › Setlists › Devices) and type it here.'; DEMOS.integ('timely'); },
  integtimelygone: () => { timelySt().gone = true; DEMOS.integ('timely'); }, rmoff: () => { DOC.settings.remote = false; DEMOS.remote(); },
  rmfirst: () => { DOC.settings.remote = false; Object.assign(rmSet(), { password: false, devices: [], pages: [] }); DEMOS.remote(); },
  rmnone: () => { Object.assign(rmSet(), { pages: [] }); DEMOS.remote(); },
  rmwarn: () => { Object.assign(rmSet(), { short: true, wrong: 3 }); state.rmChange = true; DEMOS.remote(); for (const d of document.querySelectorAll('.st-rmmore')) d.open = true; }, font: () => { DEMOS.edit(); A.fontSheet(); },
  build: () => { const sl = DOC.songs[1].slides[2]; sl.objects[1].build = { in: 'Fly In', from: 'Bottom', when: 'On a click of Next', out: 'None' }; go(DOC.playlists[0].items[3].id, null, 2); step(1); render(); },
  john1: () => { lookUp(parseRef('john 1')); B().view = 'slides'; const t0 = performance.now(); render(); document.title = 'RENDER ' + Math.round(performance.now() - t0) + 'ms'; },
  dbg: () => { const sc = document.createElement('script'); sc.src = 'dbg.js'; document.body.appendChild(sc); },
  identify: () => { state.mode = 'settings'; state.identify = true; render(); }, ann: () => { state.ann = { song: DOC.songs[5].id, q: 0, left: 8 }; render(); },
};
// the dashboard look, all of it at one address: ?dash=1 (cards as plates) or ?dash=2 (cards as strips). The tab keys were
// approved on 9 December (no pictures, the chosen key held down, the page under them changing at once); the layer keys in
// their tray and the cards are proposals.
// Since 9 December it is how the prototype looks ("can we add this the current desing into the site that way we can then
// continue working off of that"); ?dashold=1 shows the column as it was, for comparison.
if (!q.get('dashold') && !q.get('tabs')) { state.tabLook = 'd'; state.tabLit = 'c'; document.body.classList.add('dash', 'dash-card-a', 'notray'); /* The playing video's controls: the handle (the owner's choice, 9 December) is the look; ?video=b|c show the two he turned down, ?video=old the row alone.
   Any ?video= value also puts a sample video on, to look at; ?open=1 starts with the controls open. */
  /* Video inputs (approved 11 December: "ok amazing, add this stuff to the defualt view now"): the two Add tiles, the window that
     chooses an input, an input's tile, its row and stats under the preview, and the readout used while media is on by itself.
     ?ndisrc=old shows the page without them; the other values are states to look at. */
  if (q.get('ndisrc') !== 'old') { state.ndiMedia = true; const w = q.get('ndisrc') || '1';      /* states to look at: none, looking, empty, lost, nocards, nothing */
    if (w === 'none' || w === 'looking') state.ndi = w; if (w === 'empty') state.ndiEmpty = true; if (w === 'nocards' || w === 'nothing') state.noCards = true; if (w === 'nothing') state.ndiEmpty = true;
    if (w === 'lost') { DOC.media.push({ id: 'm-ndi', name: 'Camera 1', input: 'STREAM-PC (Camera 1)', bg: 'linear-gradient(160deg,#2b3a4a,#11161c 70%)', scaling: 'Scale to Fill' }); state.ndiLost = ['STREAM-PC (Camera 1)']; } }
  /* Approved on 10 December ("add ?media=3&list=i&dots=3 to the normal look"): the slides' dots as lamps in their group's colour,
     one row of keys over the media strip in place of two, and the service list's redrawn icons. ?dots=old, ?media=old and
     ?list=old each show that part as it was, for comparison. */
  if (q.get('dots') !== 'old') document.body.classList.add('sdot', 'sdot-3');
  if (q.get('bible') !== 'old' && !q.has('selftest') && !/strict\.html$/.test(location.pathname)) state.bibleNew = true;      // strict.html is the self-test under the app's policy: it runs without ?selftest, and checks the view as it was      // PROPOSED, 11 December: the Bible view's simpler top line, Show key and reading room (?bible=old for the view as it was)
  if (q.get('phone') !== 'old') { document.body.classList.add('ph2'); document.body.dataset.ph = state.phTab = state.phTab || PH_HOME; if (PH3) document.body.classList.add('ph-three', 'pn'); let v = q.get('phoneslides'); if (v !== 'grid' && v !== 'list') { try { v = localStorage.getItem('sp-phone-slides'); } catch (_) {} } phView(v === 'grid' ? 'grid' : 'list'); }
  if (q.get('phonestrip') === 'on') document.body.classList.add('ph-strip');
  if (q.get('phonelive') !== 'tabs' && q.get('phone') !== 'old') document.body.classList.add('ph-list');
  if (q.get('phonepreview') === 'big') document.body.classList.add('ph-big');
  if (q.get('phonevid') === 'full') document.body.classList.add('phonevid-full');      // PROPOSED, 14 December: on a phone the open video handle leaves out two rows (?phonevid=full for all its rows)
  if (q.get('opts') === 'popup') state.boPopup = true;
  if (q.get('get') === 'old') state.getOld = true;
  if (q.get('backdrop') === 'old') state.bdOld = true;      // the page without the backdrop (approved 13 December)      // the chooser without its Add songs part
  if (q.get('face') === 'old') document.body.classList.add('face-old');      // the computer's own faces, as before 11 December (?face=old)
  if (q.get('media') !== 'old') { state.mediaLook = 3; document.body.classList.add('md1', 'md2', 'md3'); }
  if (q.get('list') !== 'old') { state.listLook = 'i'; document.body.classList.add('li'); }
  { const vq = q.get('video'); state.vidLook = vq === 'old' ? null : /^[bc]$/.test(vq || '') ? vq : 'a'; state.vidMore = q.get('more') ? +q.get('more') : state.vidLook === 'a' ? 2 : 0; if (state.vidLook) document.body.classList.add('vid-' + state.vidLook); if (q.get('open')) state.vidOpen = true;
    if (vq) { const m = DOC.media.find(x => x.video); if (m) { state.mediaOn = m.id; state.video.pos = 52; state.video.loop = false; m.end = 'stop'; } } } if (q.get('link')) document.body.classList.add('showlink'); /* ?keychain=3|2|1 shows the one notice for saved sign-ins macOS kept back: Try Again brings all but the last back, then the last */ if (q.get('keychain')) keychainNote(['VoxLive', 'TimelyChurch', 'Canva Sync'].slice(0, Math.max(1, Math.min(3, +q.get('keychain') || 3)))); /* ?notice=error|warn|update|new puts one sample notice of that kind in the list, to see the Notices key's lamp */ if (q.get('notice')) { const k = { error: ['trouble', 'The second screen stopped answering'], warn: ['warn', 'The disk is nearly full'], update: ['update', 'SoftPresenter 0.9.1 is ready to install'], new: ['info', 'Added to Sunday morning'] }[q.get('notice')]; if (k) NOTES.unshift({ kind: k[0], text: k[1], time: new Date() }); } /* the Sample data key is the prototype's own, not the product's: hidden unless ?link=1 */ }
render();      // the first drawing came before these were read
if (/^[abcd]$/.test(q.get('tabs') || '')) state.tabLook = q.get('tabs'); if (/^(a|b|c)$/.test(q.get('lit') || '')) state.tabLit = q.get('lit'); if (/^(fade|slide|rise)$/.test(q.get('page') || '')) state.pageAnim = q.get('page');      // the tab row's three looks, to choose from
if (q.get('mediarow')) state.mediaRowsOff = true; if (q.get('boxold')) state.boxNew = false; if (q.get('animold')) state.animNew = false;      // the Box tab as it was, for comparison
qhPaint();
const runDemo = () => { const name = q.get('demo'); if (Object.prototype.hasOwnProperty.call(DEMOS, name)) DEMOS[name](); };      // a demo of the page's own only, never a name every object has
runDemo();
// The two screen switches are written in the page itself: their keys, as the computer names them
for (const [id, k] of [['outAudience', '⇧⌘1'], ['outStage', '⇧⌘2']]) { const b = $(id); if (b) { b.title = b.title.replace(k, keyText(k)); const t = b.querySelector('.kh'); if (t) t.textContent = keyText(k); } }
if (q.has('lang') || q.has('probe')) { const sc = document.createElement('script'); sc.src = 'langtool.js'; document.body.appendChild(sc); }      // Testing aid: the app's words in another language, or stretched, and where they don't fit
if (q.has('linktest')) { const sc = document.createElement('script'); sc.src = 'linktest.js'; document.body.appendChild(sc); }      // Testing aid
if (q.has('selftest')) { const sc = document.createElement('script'); sc.src = 'selftest.js'; document.body.appendChild(sc); }
if (q.has('remotetest')) { const sc = document.createElement('script'); sc.src = 'remotetest.js'; document.body.appendChild(sc); }      // Testing aid: with ?remote=fixture
// A double-click on an object's name renames it.
document.addEventListener('dblclick', e => { { const strip = e.target.closest && e.target.closest('.edslide .strip'); if (strip) return A.edGroupRename([strip.closest('.edslide').dataset.drag.split(':')[1]]); } const el = e.target.closest('[data-a^="edPick:"]'); if (el) { state.sels = [el.dataset.a.slice(7)]; A.edObj(['rename']); } });
DEMOS.keys2 = () => { DOC.settings.showKeys = true; altKey('Digit4'); };      // Testing aid: the key hints and the numbered picks
DEMOS.keysheet = () => A.keysSheet();
// Settings › Keys with two rows changed (a Windows operator's Esc clears only the slide; Space does nothing), and the list after it
DEMOS.keyschanged = () => { DOC.settings.keyDoes.Escape = 'clearSlide'; DOC.settings.keyDoes[' '] = 'nothing'; DEMOS.keys(); };
// SoftProjector's key style (add &keys=pc for its F keys), its ? list, the end of a song's mark, words hidden, and setup's question answered
DEMOS.keyspj = () => { setKeyStyle('softprojector'); DEMOS.keys(); };
DEMOS.keyspjsheet = () => { setKeyStyle('softprojector'); A.keysSheet(); };
DEMOS.endmark = () => { DOC.settings.endMark = true; render(); };
DEMOS.endmarkcopy = () => { DOC.settings.endMark = true; DOC.settings.copyrightAt = 'last'; render(); };
DEMOS.slidesend = () => { DOC.settings.endMark = true; state.mode = 'settings'; state.section = 'Slides'; render(); };
DEMOS.endlook = () => { DEMOS.slidesend(); A.endLook(); };
DEMOS.endlookdots = () => { DEMOS.slidesend(); themeFor().endMark = { mark: '•', size: 110, color: '#ffc400', at: 'bottom' }; render(); A.endLook(); };
DEMOS.hidewords = () => { runKeyAction('hideWords'); };
DEMOS.su0pj = () => { A.setup(['0']); A.suFrom(['yes']); };
DEMOS.keyschangedsheet = () => { DOC.settings.keyDoes.Escape = 'clearSlide'; DOC.settings.keyDoes[' '] = 'nothing'; A.keysSheet(); };
if (['keys2', 'keysheet', 'keyschanged', 'keyschangedsheet', 'keyspj', 'keyspjsheet', 'endmark', 'endmarkcopy', 'slidesend', 'endlook', 'endlookdots', 'hidewords', 'su0pj'].includes(q.get('demo'))) runDemo();
DEMOS.arr = () => { const g = DOC.songs[0].arrangements[0].groups; g.splice(1, 1, 'Chorus', 'Chorus', 'Chorus'); deckCache = null; go(decks().find(d => d.song === DOC.songs[0]).key, 3); };      // Testing aid: a group sung three times
if (q.get('demo') === 'arr') DEMOS.arr();

DEMOS.sound = () => { state.mode = 'settings'; state.section = 'Sound'; DOC.settings.sound.music = { to: 'usb', pair: 1 }; DOC.settings.sound.video.to = 'tv'; render(); };
if (q.get('demo') === 'sound') DEMOS.sound();
// Testing aids for the design review: states that had no demo of their own
Object.assign(DEMOS, { messages: () => { state.tab = 'Messages'; render(); }, timers: () => { state.tab = 'Timers'; DOC.timers[0].run = true; render(); }, webctl: () => { state.mode = 'settings'; state.section = 'Web control'; render(); },
  bslides: () => { state.mode = 'bible'; B().view = 'slides'; render(); }, chooser: () => { state.srcMenu = true; render(); }, onescreen: () => { state.monScreen = DOC.screens[1].id; render(); }, cleared: () => { A.clear(['all']); },
  editwords: () => { A.mode(['edit']); const b = document.querySelector('[data-a^="edWords"], [data-a="words"]'); if (b) b.click(); }, scropen: () => { state.mode = 'settings'; state.section = 'Screens'; state.scrOpen = DOC.screens[0].id; render(); } });
if (['messages', 'timers', 'webctl', 'bslides', 'chooser', 'onescreen', 'cleared', 'editwords', 'scropen'].includes(q.get('demo'))) runDemo();
if (q.has('dump')) setTimeout(() => { const sc = document.createElement('script'); sc.src = 'handoff/dump.js'; document.body.appendChild(sc); }, 400);      // the hand-off's measuring pass
if (q.has('schema')) setTimeout(() => { const sc = document.createElement('script'); sc.src = 'handoff/schema.js'; document.body.appendChild(sc); }, 300);
// Testing aids: the find list with both kinds, a cued verse, a cued slide
Object.assign(DEMOS, { findmix: () => { $('find').value = 'light'; renderFind(); }, cuebible: () => { lookUp(parseRef('gen 1 4')); }, cueshow: () => { A.openItem([decks().find(d => d.song).key, 'key']); } });
if (['findmix', 'cuebible', 'cueshow'].includes(q.get('demo'))) runDemo();
Object.assign(DEMOS, { blists: () => { lookUp(parseRef('jn 3 16')); DOC.settings.bibleBooks = 'lists'; render(); }, bru: () => { lookUp(parseRef('jn 3 16')); DOC.settings.bibleLang = 'ru'; render(); } });      // Testing aids: the book lists, and the page in Russian
if (['blists', 'bru'].includes(q.get('demo'))) runDemo();
// Testing aids: the Screens page in each state the hand-off measures
Object.assign(DEMOS, {
  scrndi: () => { state.mode = 'settings'; state.section = 'Screens'; state.scrOpen = DOC.screens[1].id; render(); },
  scrstage: () => { state.mode = 'settings'; state.section = 'Screens'; state.scrOpen = DOC.screens.find(x => x.kind === 'Stage').id; render(); },
  scrdeck: () => { DOC.screens.splice(2, 0, { id: 'scr-sw', kind: 'Audience', name: 'Switcher', to: 'Lyrics', format: '1080i59.94', formatFrom: 'card', keyer: 'fill', on: true, theme: DOC.themes[1] ? DOC.themes[1].id : null, layers: ['slide', 'props', 'messages'], colour: '#000000', edges: [0, 0, 0, 0], bgMode: 'solid', tint: '#4fc3f7' }); state.mode = 'settings'; state.section = 'Screens'; state.scrOpen = 'scr-sw'; render(); },
  scrkey: () => { DOC.screens.splice(2, 0, { id: 'scr-k', kind: 'Audience', name: 'Stream key', to: 'NDI', ndiName: 'SoftPresenter Stream key', on: true, theme: null, layers: [...ALL_LAYERS], colour: '#000000', edges: [0, 0, 0, 0], bgMode: 'solid', keyOf: DOC.screens[1].id, tint: '#ffd54f' }); state.mode = 'settings'; state.section = 'Screens'; state.scrOpen = 'scr-k'; render(); },
  scrclash: () => { DOC.screens[2].to = 'Display: HP 27f'; DOC.screens[2].disconnected = false; state.mode = 'settings'; state.section = 'Screens'; render(); },
  scrident: () => { state.identify = true; state.mode = 'settings'; state.section = 'Screens'; render(); },
  scrnostage: () => { DOC.screens = DOC.screens.filter(x => x.kind !== 'Stage'); state.mode = 'settings'; state.section = 'Screens'; render(); },
});
if (['scrndi', 'scrstage', 'scrdeck', 'scrkey', 'scrclash', 'scrident', 'scrnostage'].includes(q.get('demo'))) runDemo();
Object.assign(DEMOS, { picks: () => { const it = playlist().items; state.openItem = it[2].id; state.itemAnchor = it[2].id; state.itemPick = [it[2].id, it[3].id, it[5].id]; render(); } });      // Testing aid: several items picked
if (q.get('demo') === 'picks') DEMOS.picks();
Object.assign(DEMOS, { renaming: () => { const s = DOC.songs[1]; setTimeout(() => { const it = M.song([s.id]).find(x => x && x.t === 'Rename'); it.f(); }, 50); } });      // Testing aid: a song being renamed in place
if (q.get('demo') === 'renaming') DEMOS.renaming();
Object.assign(DEMOS, { scrtech: () => { DOC.settings.scrDetails = true; DOC.screens[0].bgMode = 'clear'; state.mode = 'settings'; state.section = 'Screens'; render(); } });      // Testing aid: Details on, and a screen changed in Fine-tune
if (q.get('demo') === 'scrtech') DEMOS.scrtech();
Object.assign(DEMOS, { macrostart: () => { state.tab = 'Macros'; state.macroOpen = DOC.macros[0].id; DOC.macros[0].atStart = true; render(); } });      // Testing aid: a macro that runs when SoftPresenter opens
if (q.get('demo') === 'macrostart') DEMOS.macrostart();
Object.assign(DEMOS, {      // Testing aids: theme versions
  vers1: () => { playlist().items[3].version = 'ver-offering'; render(); },
  vers2: () => { playlist().items[3].version = 'ver-offering'; render(); go(playlist().items[3].id, 0); },
  vers3: () => { A.mode(['edit']); A.edKind(['themes']); state.themeSel = { theme: DOC.themes[0].id, tpl: DOC.themes[0].templates[3].id }; render(); },
  vers4: () => { A.mode(['edit']); A.edKind(['themes']); state.themeSel = { theme: DOC.themes[1].id, tpl: DOC.themes[1].templates[2].id }; render(); } });
if (['vers1', 'vers2', 'vers3', 'vers4'].includes(q.get('demo'))) runDemo();
Object.assign(DEMOS, { vers5: () => { A.mode(['edit']); A.edKind(['themes']); state.themeSel = { theme: DOC.themes[1].id, tpl: null }; render(); DOC.themes[1].templates = DOC.themes[1].templates.filter(t => !t.version); render(); A.versionNew(); } });      // Testing aid: adding a version to a theme
if (q.get('demo') === 'vers5') DEMOS.vers5();
Object.assign(DEMOS, { itemmenu: () => { playlist().items[3].version = 'ver-offering'; render(); setTimeout(() => { const b = document.querySelector(`[data-a="menu:item,${playlist().items[3].id}"]`); if (b) b.click(); }, 60); } });      // Testing aid: an item's menu with its Version section
if (q.get('demo') === 'itemmenu') DEMOS.itemmenu();
Object.assign(DEMOS, {      // Testing aids: notices, the status button and its list
  notes: () => { toast('“Harbour Lights” added to Wednesday Evening'); toast('Reading Ukrainian_Ogienko.xml…'); toast('Installed Ukrainian Ogienko'); trouble('SoftPresenter didn’t answer. Open it, then connect again, and it will carry on from where it stopped.'); NOTES.forEach((n, k) => { n.time = new Date(Date.now() - (k + 1) * 4 * 60000); }); NOTES[3].seen = true; render(); setTimeout(() => { state.notesOpen = true; renderNote(); }, 60); },
  notesnew: () => { toast('“Harbour Lights” added to Wednesday Evening'); trouble('SoftPresenter didn’t answer. Open it, then connect again.'); render(); },
  // A newer build installed over the running copy (as built, 24 November): said once, as information; nothing restarts by itself
  reports: () => { A.setup([4]); }, reportseu: () => { state.reportsEU = true; DOC.settings.reports = null; A.setup([4]); },
  // Quick Help: on with a hint showing (qhelp), off with only a greyed key's reason showing (qhelpoff); add &qh=panel for the panel
  qhelp: () => { DOC.settings.quickHelp = true; qhPaint(); const el = document.getElementById('outAudience'); if (el) el.dispatchEvent(new MouseEvent('mouseover', { bubbles: true })); },
  qhelpoff: () => { DOC.settings.quickHelp = false; qhPaint(); const el = document.getElementById('outAudience'); if (el) el.dispatchEvent(new MouseEvent('mouseover', { bubbles: true })); },
  qhelpself: () => { DOC.settings.quickHelp = false; qhPaint(); const el = document.querySelector('.keysbtn'); if (el) el.dispatchEvent(new MouseEvent('mouseover', { bubbles: true })); },
  // Report a Problem or Ask for Something: from Settings' key (report), an idea (reportidea), what is sent (reportsee), untick (reportbare)
  report: () => { state.mode = 'settings'; state.section = 'About'; state.integAsk = null; render(); A.report(); },
  reportidea: () => { DEMOS.report(); A.askKind(['idea']); }, reportsee: () => { DEMOS.report(); A.askSee(); },
  reportbare: () => { DEMOS.report(); askSt().incl = false; askSheet(); }, reportsent: () => { DEMOS.report(); askSt().phase = 'sent'; askSheet(); },
  // Request an Integration: the card, and its window empty, filled, sending, sent, and failed
  integask: () => { state.mode = 'settings'; state.section = 'Integrations'; state.integ = null; state.integAsk = null; render(); A.integAsk(); },
  integaskcard: () => { state.mode = 'settings'; state.section = 'Integrations'; state.integ = null; render(); const el = document.querySelector('.st-icard.more'); if (el) el.scrollIntoView({ block: 'end' }); },
  integaskfilled: () => { DEMOS.integask(); Object.assign(askSt(), { app: 'Planning Center', what: 'Bring this week’s plan in as a playlist, with its songs in order.', how: 'Our worship leader plans every Sunday there.' }); askSheet(); },
  integasksending: () => { DEMOS.integaskfilled(); askSt().phase = 'sending'; askSheet(); }, integasksent: () => { DEMOS.integaskfilled(); askSt().phase = 'sent'; askSheet(); },
  integaskfail: () => { DEMOS.integaskfilled(); Object.assign(askSt(), { phase: 'failed', why: 'network' }); askSheet(); },
  // a screen's VoxLive captions switch (shown while VoxLive is connected and has screens)
  scrvox: () => { DOC.voxlive.connected = true; state.mode = 'settings'; state.section = 'Screens'; state.scrOpen = DOC.screens[0].id; state.scrFine = true; render(); const el = document.querySelector('[data-a^="scrVox:"]'); if (el) el.scrollIntoView({ block: 'center' }); },
  scrvoxoff: () => { DOC.screens[0].vox = false; DEMOS.scrvox(); },
  // Stream Deck and Companion: the card's page in each state, the pairing window in each state, and the Phone remote page
  deck: () => { DOC.settings.remote = true; rmSet(); state.mode = 'settings'; state.section = 'Integrations'; state.integ = 'deck'; render(); },
  decknone: () => { const r = rmSet(); r.devices = r.devices.filter(d => d.kind !== 'paired'); DEMOS.deck(); },
  deckoff: () => { DEMOS.deck(); DOC.settings.remote = false; render(); }, decknopw: () => { const r = rmSet(); r.devices = r.devices.filter(d => d.kind !== 'paired'); r.password = false; DEMOS.deck(); DOC.settings.remote = false; render(); },
  decklocal: () => { rmSet().local = true; rmSet().pages = []; DEMOS.deck(); },
  deckpair: () => { DEMOS.decknone(); A.deckPair(); }, deckedit: () => { DEMOS.deckpair(); A.deckEdit(); },
  deckpaired: () => { DEMOS.deckpair(); deckStop(); deckDone(); deckSheet(); render(); }, deckexpired: () => { DEMOS.deckpair(); deckStop(); deckP().phase = 'expired'; deckSheet(); },
  deckclosed: () => { DEMOS.deckpair(); deckStop(); deckP().phase = 'closed'; deckSheet(); }, deckpairlocal: () => { rmSet().local = true; rmSet().pages = []; DEMOS.decknone(); A.deckPair(); },
  rmdevices: () => { DOC.settings.remote = true; rmSet(); state.mode = 'settings'; state.section = 'Phone remote'; render(); }, rmlocal: () => { rmSet().local = true; rmSet().pages = []; DEMOS.rmdevices(); },
  ndi: () => { state.mode = 'settings'; state.section = 'Integrations'; state.integ = 'ndi'; render(); },
  // Windows, with something on screen: installing waits (open with ?os=windows)
  ndiheld: () => { state.ndi = 'none'; DEMOS.ndi(); }, ndiheldnewer: () => { state.ndiNewer = true; DEMOS.ndi(); Object.assign(ndiUp(), { phase: 'newer' }); render(); }, ndiheldwindow: () => { state.ndi = 'none'; DEMOS.ndi(); A.ndiIn(['open']); }, ndihelddownloaded: () => { state.ndiNewer = true; DEMOS.ndi(); Object.assign(ndiUp(), { phase: 'downloaded' }); render(); }, ndinewer: () => { state.ndiNewer = true; DEMOS.ndi(); A.ndiUp(['check']); }, ndicardnone: () => { state.ndi = 'none'; DEMOS.ndi(); },
  sundi: () => { state.ndi = 'none'; A.setup([SU_STEPS.indexOf('Screens')]); }, sundiok: () => { state.ndi = 'found'; A.setup([SU_STEPS.indexOf('Screens')]); },
  ndiinstall: () => { state.ndi = 'none'; DEMOS.ndi(); A.ndiIn(['open']); }, ndilicence: () => { state.ndi = 'none'; DEMOS.ndi(); state.ndiIn = null; ndiIn().phase = 'licence'; ndiInSheet(); }, ndiinstaller: () => { state.ndi = 'none'; state.ndiInstaller = true; DEMOS.ndi(); state.ndiIn = null; ndiIn().phase = 'installer'; ndiInSheet(); },
  ndidone: () => { state.ndi = 'none'; DEMOS.ndi(); state.ndiIn = null; ndiIn().phase = 'done'; ndiInSheet(); }, ndiupdate: () => { state.ndiNewer = true; DEMOS.ndi(); Object.assign(ndiUp(), { phase: 'newer' }); A.ndiUp(['update']); }, ndiupdatefail: () => { state.ndiNewer = true; state.ndiFail = 'blocked'; DEMOS.ndi(); Object.assign(ndiUp(), { phase: 'newer' }); A.ndiUp(['update']); },
  ndiupdatelicence: () => { state.ndiNewer = true; state.ndiLicenceChanged = true; DEMOS.ndi(); Object.assign(ndiUp(), { phase: 'newer' }); A.ndiUp(['update']); },
  ...Object.fromEntries(['network', 'blocked', 'disk', 'file', 'closed'].map(w => ['ndifail' + w, () => { state.ndi = 'none'; DEMOS.ndi(); state.ndiIn = null; if (w === 'closed') state.ndiInstaller = true; Object.assign(ndiIn(), { phase: 'failed', why: w, failedAt: w === 'closed' ? 2 : 0 }); ndiInSheet(); }])),
  updpublic: () => { state.mode = 'settings'; state.section = 'About'; Object.assign(updSt(), { phase: 'found-public' }); render(); },
  updblocked: () => { state.mode = 'settings'; state.section = 'About'; Object.assign(updSt(), { phase: 'failed', why: 'blocked' }); render(); },
  updnewer: () => { clear('all'); state.updNewer = true; state.mode = 'settings'; state.section = 'About'; render(); A.updCheck(); },
  notenewer: () => { toast('A newer SoftPresenter has been installed. Quit and reopen SoftPresenter to use it.'); render(); },
  // The sp command installed by itself at the first start from an installed place (as built, 24 November, 7557fd8): one notice
  // AirPlay (as built, 24 November): the pane switched on and waiting; a device asking; a box with a device showing
  mirror: () => { mirrorSet().on = true; state.mode = 'settings'; state.section = 'AirPlay'; render(); },
  mirrorask: () => { mirrorSet().on = true; state.mirrorAsk = 'Ana’s iPhone'; render(); },
  mirrorbox: () => { mirrorSet().on = true; state.mirrorDevice = 'Ana’s iPhone'; DEMOS.edit(); edInsert('mirror', null); render(); },
  spready: () => { toast(WINDOWS ? 'The sp command is ready for the terminal (%LOCALAPPDATA%\\SoftPresenter\\bin\\sp.cmd), and its folder is on your PATH. In PowerShell, type softpresenter instead. Settings › Integrations › Command Line can remove it.'
    : 'The sp command is ready for the terminal (~/.local/bin/sp). SoftPresenter added a line for it to ~/.zshrc. Settings › Integrations › Command Line can remove it.'); render(); },
  noteask: () => { state.changedOutside = DOC.songs[1].id; render(); },
  noterefuse: () => { render(); setTimeout(() => { go(playlist().items[7].id, 2); refuse('That playlist is empty'); }, 80); } });
if (['notes', 'notesnew', 'noteask', 'noterefuse', 'notenewer', 'spready', 'mirror', 'mirrorask', 'mirrorbox'].includes(q.get('demo'))) runDemo();
Object.assign(DEMOS, {      // Testing aid: words styled inside a box, some of them selected (mixed looks) for the inspector
  words: () => { enterEdit(null, 0, DOC.songs[1].id); const m = DOC.songs[1].slides[0].objects.find(o => o.role === 'main'), t = m.text, a = t.indexOf('the light'), b = t.indexOf('You are');
    m.spans = [{ from: a, to: a + 9, italic: true, size: 104, color: '#8fc8ff' }]; state.sels = [m.id]; state.itab = 'Text'; state.tsel = { id: m.id, from: b, to: a + 9 }; render(); } });
if (q.get('demo') === 'words') DEMOS.words();
// Testing aids: the first-run setup and the song catalog (designed 23 November; awaiting the owner)
const suDemo = (step, langs, more) => { catState().have = {}; A.setup([0]); const u = state.su; u.langs = langs; u.songs = Object.fromEntries(CAT_LANGS.map(l => [l, langs.includes(l)])); suLangsDone(); u.step = step; if (more) more(u); suOpen(); };
const catDemoSong = () => { let s; mutate(() => { s = catJoin('ru1'); s.from.changed = true; s.from.newer = true; }); return s; };
Object.assign(DEMOS, {
  su0: () => suDemo(0, ['ru', 'en']), su1: () => suDemo(1, ['ru', 'en']), su2: () => suDemo(2, ['ru', 'en']), su2off: () => suDemo(2, ['ru', 'en'], () => { catState().offline = true; }),
  su2found: () => suDemo(2, ['ru', 'en'], u => { Object.assign(u.find, { phase: 'results', rows: FIND_SAMPLE.map(r => ({ ...r, here: 0 })), picked: { f1: true, f2: true, f3: true, f4: true } }); }),
  su2none: () => { CATALOG.langs.uk.songs = 0; suDemo(2, ['uk', 'en']); },      // a language with no songs yet, Ukrainian standing in
  su3: () => suDemo(3, ['ru', 'en'], () => { catState().dl = { ru: { pct: 38 }, en: { pct: 71 } }; }), su3uk: () => suDemo(3, ['uk', 'en']), su3one: () => suDemo(3, ['en']), su3es: () => suDemo(3, ['es']),
  su4: () => suDemo(4, ['ru', 'en'], () => { catState().dl = { ru: { pct: 54 } }; catState().have.en = { at: Date.now() }; }),
  su4one: () => suDemo(4, ['ru', 'en'], u => { u.one = 'Built-in Display'; u.aud = 'In a window for now'; u.stage = null; }),      // only the display SoftPresenter's window is on
  su5: () => suDemo(5, ['ru', 'en'], () => { catState().dl = { ru: { pct: 62 } }; catState().have.en = { at: Date.now() }; }),      // Ready, with Reports its last line
  su5eu: () => { state.reportsEU = true; DOC.settings.reports = null; DEMOS.su5(); },      // where reports start off (EU, EEA, UK)
  su5see: () => { DEMOS.su5(); state.su.fold = 'reports'; suOpen(); },      // what the reports send, unfolded
  su5skip: () => suDemo(5, ['en'], u => { u.skipped = { 2: true, 3: true, 4: true }; }),
  su5fail: () => suDemo(5, ['ru', 'en'], () => { catState().fail = { ru: 'the connection dropped part way' }; catState().have.en = { at: Date.now() }; }),
  suagain: () => { catSample(); DOC.settings.setupDone = true; DOC.settings.langs = ['ru', 'en']; A.setup([1]); },
  catfind: () => { catSample(); $('find').value = '245'; renderFind(); }, catfind2: () => { catSample(); $('find').value = 'harbour'; renderFind(); },
  catlist: () => { catSample(); A.src(['cat', 'wla']); A.openCat(['wla-ru1']); },
  catlib: () => { catSample(); DOC.settings.langs = ['ru', 'en']; const s = catDemoSong(); A.src(['lib', DOC.libraries.find(l => l.catalog).id]); A.openSong([s.id]); },
  catinfo: () => { catSample(); DOC.settings.langs = ['ru', 'en']; const s = catDemoSong(); A.src(['lib', DOC.libraries.find(l => l.catalog).id]); A.openSong([s.id]); A.songInfo([s.id]); },
  catchooser: () => { catSample(); state.srcMenu = true; render(); },
  catset: () => { catSample(); state.mode = 'settings'; state.section = 'Integrations'; state.integ = 'wla'; render(); },
});
if (/^(su|cat)/.test(q.get('demo') || '')) runDemo();
// Testing aid: the sample backgrounds: offered in the media bin's list, offered by an empty bin, and once added
Object.assign(DEMOS, {
  samplesmenu: () => setTimeout(() => { const el = document.querySelector('[data-a="menu:mediaSrc"]'), r = el.getBoundingClientRect(); openMenu(M.mediaSrc(), r.left, r.bottom + 4); }, 50),
  samplesempty: () => { DOC.media = []; DOC.mediaPlaylists.forEach(p => { p.items = []; }); state.mediaOn = null; render(); },
  samples: () => A.sampleBackgrounds(),
});
if (/^samples/.test(q.get('demo') || '')) runDemo();
// Testing aid: an NDI source in a slide: just added (its source to choose), finding none, without NDI, chosen, and stopped
Object.assign(DEMOS, {
  ndiadd: () => { DEMOS.edit(); edInsert('ndi', null); render(); },
  ndinone: () => { state.ndi = 'looking'; DEMOS.edit(); edInsert('ndi', null); render(); },
  ndimissing: () => { state.ndi = 'none'; DEMOS.edit(); edInsert('ndi', null); render(); },
  ndiobj: () => { DEMOS.edit(); edInsert('ndi', 'STREAM-PC (Camera 1)'); render(); },
  ndilost: () => { DEMOS.edit(); edInsert('ndi', 'STREAM-PC (Camera 1)'); state.ndiLost = ['STREAM-PC (Camera 1)']; trouble('NDI “Camera 1” stopped sending. Its slides show without it until it is back.'); render(); },
  webadd: () => { DEMOS.edit(); edInsert('web', ''); render(); },
});
if (/^(ndi|webadd|deck|rmdevices|rmlocal|integask|scrvox|qhelp|mediarows|report)/.test(q.get('demo') || '')) runDemo();
// Testing aid: the inspector's tabs for each kind: a picture, a web page's Box, and two kinds picked together
Object.assign(DEMOS, {
  insppic: () => { DEMOS.edit(); edInsert('media', 'm1'); render(); },
  inspbox: () => { DEMOS.edit(); edInsert('web', 'https://example.org/live'); state.itab = 'Box'; render(); },
  inspmixed: () => { DEMOS.edit(); edInsert('web', 'https://example.org/live'); state.sels.push(edTarget().holder.objects[0].id); render(); },
});
if (/^insp/.test(q.get('demo') || '')) runDemo();
// Testing aid: the homes of what the Mac menu gave up: Settings › About, and the media strip folded
Object.assign(DEMOS, { about: () => { state.mode = 'settings'; state.section = 'About'; render(); }, mediafold: () => { state.mediaHidden = true; render(); } });
if (['about', 'mediafold'].includes(q.get('demo'))) runDemo();
// Installing and updating (26 November; the app's design doc, 6.6): the sample starts with a slide on screen, so each demo
// clears the screens first unless its name ends in live. Every state of Settings › About › Updates, the notices,
// the two sheets that offer a proper install, and the Windows Setup program's dialog. Add &keys=pc for Windows, &os=linux for apt.
{ const about = (phase, more = {}, live) => () => { state.mode = 'settings'; state.section = 'About'; if (!live) clear('all'); Object.assign(updSt(), more); updGo(phase); render(); };
  const mock = step => () => { const sc = document.createElement('script'); sc.src = 'setupmock.js'; sc.onload = () => setupMock(step); document.body.appendChild(sc); };      // not packed into the app: bundle.py leaves setupmock out
  Object.assign(DEMOS, { upd: about('idle'), updchecking: about('checking'), upddownloading: about('downloading', { pct: 42 }), updgetting: about('preparing'), updgettinglive: about('preparing', {}, true),
    updready: about('ready'), updreadylive: about('ready', {}, true), updinstalling: about('installing'), updupdated: about('updated'), updupdatedlive: about('updated', {}, true), updwentback: about('wentback'), updback: about('back'),
    updfailed: about('failed', { why: 'signature' }), updfailedfile: about('failed', { why: 'file' }), updfailednet: about('failed', { why: 'network' }),
    updcantpc: about('idle', { place: 'folder' }), updcantmac: about('idle', { place: 'outside' }), updcantadmin: about('idle', { place: 'admin' }), updapt: about('apt'),
    updoff: () => { updSet().keep = false; about('idle')(); }, upddev: () => { state.updDev = true; about('idle')(); }, whatsnew: () => { about('idle')(); setTimeout(A.updNotes, 60); }, whatsnewnext: () => { about('ready')(); setTimeout(A.updNotes, 60); },
    // the Notices list with everything updating ever says in it
    updnotes: () => { for (const [p, more] of [['ready'], ['updated'], ['wentback'], ['failed', { why: 'signature' }], ['idle', { place: WINDOWS ? 'folder' : APPLE ? 'outside' : 'installed' }]]) { Object.assign(updSt(), more || {}); updGo(p); } render(); A.notesOpen(); },
    // a copy that isn't installed, at start: the sheet; with something on screen, no sheet; and after Install, the notice
    installpc: () => { clear('all'); updSt().place = 'folder'; render(); updOffer(); }, installpclive: () => { updSt().place = 'folder'; render(); updOffer(); },
    installedpc: () => { DEMOS.installpc(); A.sheetBtn([1]); A.notesOpen(); }, movemac: () => { clear('all'); updSt().place = 'outside'; render(); updOffer(); },
    wsetup1: mock('1'), wsetup1b: mock('1b'), wsetup2: mock('2'), wsetup2b: mock('2b'), wsetup3: mock('3'), wsetupfail: mock('fail'), wfinishing: mock('finishing') });
  if (/^(upd|install|movemac|wsetup|wfinishing|whatsnew)/.test(q.get('demo') || '')) runDemo(); }

// On a phone on the real page a macro's card doesn't open either (the others' don't on any page that runs the app: cardOpens).
{ const orig = A.macroOpen; A.macroOpen = a => { if (!phApp()) orig(a); }; }
// The Service page's own rows live in the list's box, which is drawn again whenever the list changes: put them back each time.
{ const left = document.getElementById('left'); if (left && typeof MutationObserver === 'function') new MutationObserver(() => { if (document.body.classList.contains('ph2') && !document.getElementById('phSvc')) requestAnimationFrame(() => { try { phRemoteDraw(); } catch (e) { console.error(e); } }); }).observe(left, { childList: true }); }
// A playlist or library picked on the phone closes the chooser, as picking from a list does.

// Try Again on the saved sign-ins notice: the app asks macOS for each one again. Here, to show a part coming back: all but the last
// return at the first press, and the last at the second.
A.keychainRetry = () => { const left = state.keychain || []; keychainNote(left.length > 1 ? left.slice(-1) : []); };
{ const src = A.src; A.src = a => { const r = src(a); if (document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches && state.srcMenu) { state.srcMenu = false; render(); } return r; }; }
