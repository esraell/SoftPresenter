'use strict';
// The link to SoftPresenter's Remote Control (the app's docs/remote-api.md): one WebSocket; the snapshot and each change
// take the place of the sample data; the show's controls go to the app as its own commands, aimed at this page's open item.
// Served by the app, the page starts here (window.SP_REMOTE). In the prototype, ?remote=fixture plays the app's captured
// samples through a stand-in socket, so the checks can run it without an app.
//
// Running the show works from here, and so does arranging the playlists; a song's words and the settings are changed at the
// computer for now. Every change goes to the app through remoteChange, and this page shows it once the app has made it. The page
// has no Undo of its own yet, so what takes something away asks first.

const REMOTE_MODE = window.SP_REMOTE === true ? 'app' : window.SP_REMOTE === 'fixture' || new URLSearchParams(location.search).get('remote') === 'fixture' ? 'fixture' : null;
const REMOTE = { uploads: [], queue: [], lastStep: 0, libs: {}, on: false, mode: null, socket: null, epoch: null, version: 0, parts: {}, you: null, offset: 0, nextId: 1, waiting: new Map(), overdue: new Set(), clock: null, heard: 0, since: 0, retry: 500,
  preview: null, lastBeat: 0, watch: 0, status: 'off', sent: [], slides: new Map(), loading: new Set(), lists: {}, library: null, refusedEdit: false, gone: { from: 0, until: 0, slide: null } };
// A press the app hasn't answered for NO_ANSWER ms: the page says so and takes no more presses until it is answered, except what
// takes something off the screens (takesOff). It is longer than
// the 5 seconds the app itself may wait for a video input's first picture or for a track, and than the time after which the app refuses a press that was on its way too long (LATE_AFTER, 3 seconds): a press this page has given up on
// is never carried out later by an app that knows `sent`. LATE is that time here, for a press that waited in this page (see step).
// A connection that doesn't open within OPEN_WITHIN is tried again; one with nothing heard for SILENT_FOR is dead.
const NO_ANSWER = 6000, LATE = 3000, OPEN_WITHIN = 10000, SILENT_FOR = 30000;
const NO_ANSWER_SAID = 'Waiting for SoftPresenter to answer. Try again in a moment.';
const AT_THE_COMPUTER = 'Changing songs, libraries and settings is done at the computer for now. Running the show and arranging playlists work from here.';
// Taking something off the screens is never refused for what else waits: the app refuses by its age one that comes too late.
const takesOff = ([a, b, c]) => a === 'clear' || ((a === 'message' || a === 'prop' || a === 'words') && b === 'hide') || (a === 'stage' && b === 'message' && c === 'clear');
const serverNow = () => Date.now() + REMOTE.offset;
// The app's values are checked where they come in: ids are plain words (a Uuid, a hex rev), colours are #rrggbb. Anything
// else is dropped, so nothing the app sends can change what an action's arguments are, or what a style does.
const ID = /^[\w-]{1,64}$/, okId = x => typeof x === 'string' && ID.test(x), okColour = c => /^#[0-9a-f]{6}$/i.test(String(c)) ? c : '#808080';
const ANSWERS = new Set(['outside:reload', 'outside:keep', 'mirror:allow', 'mirror:deny']);
// An id from a name, with nothing in it an action could split on (a name may hold a comma or a colon).
const nameId = (p, name) => p + [...String(name)].reduce((h, c) => (Math.imul(h, 31) + c.codePointAt(0)) >>> 0, 2166136261).toString(36);
const REASON = { edit: AT_THE_COMPUTER, settings: 'Settings are changed at the computer.' };
// The sample's names, kept for the checks: none may show once the app's state has come.
const SAMPLE_NAMES = [...DOC.songs.map(x => x.title), ...DOC.playlists.map(x => x.name), ...DOC.libraries.map(x => x.name), ...DOC.media.map(x => x.name), ...DOC.timers.map(x => x.name), ...DOC.messages.map(x => x.name),
  ...DOC.props.map(x => x.name), ...DOC.macros.map(x => x.name), ...DOC.screens.map(x => x.name), ...DOC.stageLayouts.map(x => x.name), ...((DOC.voxlive || {}).screens || []).map(x => x.name)];
const SCREEN_LIKE = clone(DOC.screens.find(x => x.kind === 'Audience') || DOC.screens[0]);      // the fields a screen needs here, filled from the app's list

/* ───────── the socket ───────── */
function remoteStart(mode = REMOTE_MODE) {
  remoteSliders(); remoteMenus();
  REMOTE.mode = mode; REMOTE.on = true; REMOTE.status = 'connecting';
  emptyDoc(); render(); remoteConnect();      // only reads are sent until someone presses something
  clearInterval(REMOTE.watch); REMOTE.watch = setInterval(remoteWatch, 5000);
}
// No beat for 30 seconds: the connection is dead, though nobody said so. The page lets go of it at once: on a silent network the
// browser says it is closed a minute later, or only when the network is back, and the page said "Connected" until then. Nor is
// a connection waited for that never opens (the network was silent when it was asked for).
function remoteWatch() {
  const ws = REMOTE.socket, now = Date.now(); if (!ws) return;
  if (now - (REMOTE.status === 'on' ? REMOTE.lastBeat : REMOTE.since) <= (ws.readyState === 0 ? OPEN_WITHIN : SILENT_FOR)) return;
  remoteLetGo(ws);
}
// Back in front after a phone's lock or another tab, or the network is there again: the page doesn't wait for its next look or its next
// try. Not connected, it tries at once, though never twice within a second, however quickly it is shown and hidden. Connected as far
// as it knows, it asks for a beat, which the connection's other end answers itself however busy the app is: neither that nor anything else
// heard within WAKE_ANSWER, and the connection died meanwhile. (What else is heard may have come before the lock: it only buys as long again.)
// The first two tries after waking are given up when they don't open within WAKE_OPEN (sent while the Wi-Fi was still coming back, they may
// never); after those a slow network has its usual time.
const WAKE_ANSWER = 1500, WAKE_OPEN = 2000;
function remoteWake() {
  if (!REMOTE.on || REMOTE.hold || REMOTE.out || document.visibilityState === 'hidden' || !['on', 'lost', 'connecting'].includes(REMOTE.status)) return;
  const ws = REMOTE.socket; REMOTE.quickTries = 2;
  if (!ws) { REMOTE.retry = 1000;
    if (REMOTE.asking && Date.now() - REMOTE.asking.since > WAKE_OPEN) REMOTE.asking.stop.abort();      // a room phone's question from before the lock: left unanswered it would hold up the next try
    if (REMOTE.again) remoteAgainIn(Math.max(0, 1000 - (Date.now() - REMOTE.since))); return; }      // none is waited for while a room phone asks whether it is still known: that goes first
  if (ws.readyState === 0) return remoteHurry(ws, Math.max(0, WAKE_OPEN - (Date.now() - REMOTE.since)));
  if (ws.readyState !== 1 || ws.asked) return;
  ws.asked = REMOTE.nextId++; ws.heard = false; ws.send(JSON.stringify({ type: 'beat', id: ws.asked }));
  const look = () => setTimeout(() => { if (!ws.asked || REMOTE.socket !== ws) return; if (!ws.heard) return remoteLetGo(ws, 0); ws.heard = false; look(); }, WAKE_ANSWER);
  look();
}
function remoteLetGo(ws, wait) { ws.letGo = true; if (wait !== undefined) REMOTE.retry = 500; remoteGone(ws, 0); ws.close(); if (wait !== undefined && REMOTE.again) remoteAgainIn(wait); }
// One of the first tries after waking: opened within `ms`, or given up and tried again
function remoteHurry(ws, ms) {
  if (!REMOTE.quickTries || ws.hurried) return; ws.hurried = true; REMOTE.quickTries--;
  setTimeout(() => { if (REMOTE.socket === ws && ws.readyState === 0) remoteLetGo(ws, 0); }, ms);
}
// The next try: one is waited for at a time
function remoteAgainIn(ms) {
  clearTimeout(REMOTE.again);
  REMOTE.again = setTimeout(() => { REMOTE.again = 0; if (REMOTE.on && !REMOTE.socket && REMOTE.status !== 'stopped' && !REMOTE.out) remoteConnect(); }, ms);
}
// How long this page missed what went on: out of sight or without a connection since `from`, until it has caught up (the first state on a new connection; on
// the one it had, the answer to remoteWake's beat, which comes after all that waited) and that is drawn. The phone's list goes by it (main.js): `slide` is the one on screen as it went, and where it stood, if it was in sight.
const REMOTE_DRAWN = 1000;
const remoteAway = () => { const g = REMOTE.gone; if (g.until !== Infinity) Object.assign(g, { slide: phStands() || (Date.now() < g.until ? g.slide : null), from: Date.now() }); g.until = Infinity; };      // (gone again before what it missed was drawn: as it went the first time)
const remoteCaughtUp = () => { if (REMOTE.gone.until === Infinity && document.visibilityState !== 'hidden') REMOTE.gone.until = Date.now() + REMOTE_DRAWN; };
document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'hidden') remoteAway(); });
document.addEventListener('visibilitychange', remoteWake); window.addEventListener('online', remoteWake);
window.addEventListener('pageshow', e => { if (e.persisted) remoteWake(); });      // brought back whole by the browser's Back; a page just loaded is connecting already
function remoteConnect() {
  const ws = REMOTE.mode === 'fixture' ? new FixtureSocket() : new WebSocket('wss://' + location.host + '/api/ws');
  REMOTE.socket = ws; ws.binaryType = 'blob'; REMOTE.since = Date.now(); REMOTE.clock = null; REMOTE.heard = 0; remoteHurry(ws, WAKE_OPEN);
  REMOTE.page ||= [...crypto.getRandomValues(new Uint32Array(4))].map(n => n.toString(36)).join('');
  ws.addEventListener('open', () => {
    if (REMOTE.socket !== ws) return ws.close();
    ws.opened = true; REMOTE.retry = 500; REMOTE.lastBeat = REMOTE.since = Date.now(); REMOTE.quickTries = 0;
    const hello = { type: 'hello', preview: remoteWatches(), page: REMOTE.page };      // the same name when it connects again by itself: disconnected at the computer while the network was silent, it is told then
    if (REMOTE.epoch) hello.resume = { epoch: REMOTE.epoch, version: REMOTE.version };
    ws.watches = hello.preview; ws.send(JSON.stringify(hello));
  });
  ws.addEventListener('message', e => {
    if (REMOTE.socket !== ws) return;      // let go of (remoteWatch)
    ws.heard = true;
    if (typeof e.data !== 'string') return remotePicture(e.data);
    let m; try { m = JSON.parse(e.data); } catch (_) { return; }
    let caught = !ws.told && (m.type === 'snapshot' || m.type === 'change'); if (caught) ws.told = true;
    if (ws.asked && m.id === ws.asked && m.type !== 'reply') { ws.asked = 0; caught = true; }      // remoteWake's beat, or an app from before it saying that it doesn't know it
    remoteTake(m); if (caught) remoteCaughtUp();
  });
  ws.addEventListener('close', e => {
    // Disconnected or signed out at the computer while the network was silent: it is said on the connection this page let go of,
    // maybe once it has connected again. It counts all the same, or Disconnect would last until the Wi-Fi is back.
    if (ws.letGo && REMOTE.socket !== ws && [4000, 4401, 4409, 4410].includes(e.code)) { const since = REMOTE.socket; REMOTE.socket = ws; if (since) since.close(); }
    remoteGone(ws, e.code);
  });
}
function remoteGone(ws, code) {
  if (REMOTE.socket !== ws) return; remoteAway();
  for (const [, done] of REMOTE.waiting) done({ ok: false, text: 'Not connected to SoftPresenter.' });      // not that they didn't get there: one may have, with only its answer lost
  REMOTE.waiting.clear(); REMOTE.overdue.clear(); REMOTE.stepAgain = 0; REMOTE.socket = null; REMOTE.left = remoteItemUp();
  if (REMOTE.out) return;      // this page is signed out of the room already: nothing to reconnect
  // The room phone's own codes: another phone joined (4409), the room was let go at the computer (4410). Only a room phone is sent them.
  if (code === 4409 || code === 4410) return remoteRoomOut(code === 4409 ? 'taken' : 'released');
  if (code === 4401) {      // signed out: the device was forgotten, or the password changed
    if (remoteRoomPage()) return remoteRoomOut(REMOTE.leaving || 'out');      // a room phone is told so on its card, not sent to the password; one leaving, as its leave said ('left' or 'kept')
    REMOTE.status = 'off'; return location.replace('/login'); }
  if (code === 4000) { REMOTE.status = 'stopped'; renderTop(); return trouble('Disconnected at the computer. Click Connect in the top bar to connect again.'); }
  REMOTE.status = 'lost'; renderTop();
  if (REMOTE.hold) return;      // ?away=lost: the look of a lost connection, held to be looked at
  const again = () => { remoteAgainIn(REMOTE.retry);
    REMOTE.retry = Math.min(REMOTE.retry * 2, 8000); };
  // A room phone coming back whose connection never opened: the app may have forgotten it while it was away (its WebSocket is
  // refused before it opens, so no code says why). The page's own address tells: a browser the app no longer knows is sent on
  // elsewhere, one it knows is given the page. Not reached at all (let go of as nothing was heard, too), or known: try again as usual.
  if (!ws.opened && !ws.letGo && REMOTE_MODE === 'app' && remoteRoomPage()) return remoteRoomRefused().then(out => out ? remoteRoomOut(out) : again());
  again();
}
/* ───────── the room phone ───────── */
// How long the app keeps the room for a phone that went (the app's ROOM_HELD_FOR): back within it, a phone is let in again.
const ROOM_HELD_MS = 10 * 60 * 1000;
const remoteRoomPage = () => typeof isRoom === 'function' && isRoom();
// Refused on a return: away longer than the app holds the room ('away', another phone could join meanwhile), or not ('out').
// Measured from the last word this page had from the app, which a locked phone's frozen page can't move on.
function remoteRoomRefused() {
  const stop = new AbortController(), asking = REMOTE.asking = { since: Date.now(), stop };
  return fetch('/', { redirect: 'manual', cache: 'no-store', credentials: 'same-origin', signal: stop.signal })
    .then(r => r.type === 'opaqueredirect' ? (Date.now() - REMOTE.lastBeat > ROOM_HELD_MS ? 'away' : 'out') : null, () => null).finally(() => { if (REMOTE.asking === asking) REMOTE.asking = null; });
}
// This phone runs the room no more: the whole page gives way to one card saying why (main.js, phRoomDraw), and nothing reconnects.
// Only a room phone is sent 4409 and 4410, so a page closed with them is a room page even if its snapshot hadn't come.
function remoteRoomOut(why) {
  REMOTE.out = true; REMOTE.status = 'off'; clearInterval(REMOTE.watch);
  if (!remoteRoomPage()) REMOTE.you = { ...(REMOTE.you || {}), role: 'room' };
  if (state.sheet) closeSheet();
  state.roomState = why; phRoomDraw(); renderTop();
}
// Leave This Room: said at once, then the app forgets this phone (POST /api/logout), which closes this page with 4401 and lets the
// room go (its code is on its screen again within a second). If the app can't be told, this phone still runs the room: the card
// goes and the page says so. With `kept`, the main computer has the room: its screens stay the main's, with no code drawn over
// them while it holds the room, and the card says so.
function remoteRoomLeave(kept) {
  if (REMOTE.leaving) return;
  const said = kept ? 'kept' : 'left';
  REMOTE.leaving = said; state.roomState = said; phRoomDraw();
  fetch('/api/logout', { method: 'POST', credentials: 'same-origin', cache: 'no-store' }).then(r => {
    if (!r.ok) throw new Error('not signed out');
    remoteRoomOut(said); const ws = REMOTE.socket; REMOTE.socket = null; if (ws) ws.close();
  }).catch(() => { if (REMOTE.out) return; REMOTE.leaving = false; state.roomState = ''; phRoomDraw(); refuse('This phone couldn’t leave the room. Try again.'); });
}
// What the app counts as on the audience screens as a phone joins the room (Remote::audience_screens_in_use): a slide, media,
// props, a message or announcements, but not sound. Read from the app's own word for its layers, not from this page's copy of them,
// which leaves out a message or a prop it couldn't match by name; so a phone never leaves unasked over something showing.
function remoteOnAudience() {
  const L = REMOTE.parts.live || {}, y = L.layers;
  if (y && typeof y === 'object') return !!(y.slides || y.media || y.props || y.messages || y.announcements);
  return !!L.live || !!(REMOTE.parts.media || {}).showing || (Array.isArray(L.props) && L.props.length > 0) || !!L.message || !!L.announcements;
}
function remoteTake(m) {
  if (typeof m.now === 'number') { REMOTE.offset = m.now - Date.now(); remoteClock(m.now); }
  if (m.type === 'snapshot') { if (REMOTE.epoch != null && m.epoch !== REMOTE.epoch) remoteForget(); REMOTE.epoch = m.epoch; REMOTE.version = m.version; REMOTE.parts = m.parts || {}; remoteBack(); REMOTE.you = m.you || null; REMOTE.lastBeat = Date.now(); REMOTE.status = 'on'; remoteApply(true); remoteLevel();
    if (state.src.type === 'lib' && !REMOTE.library && state.src.id === 'all') remoteFetchSongs(); else if (state.src.type === 'lib') { const l = byId(DOC.libraries, state.src.id); if (l && !REMOTE.libs[l.name]) remoteFetchLibrary(l.name); } }
  else if (m.type === 'change') { REMOTE.version = m.version; Object.assign(REMOTE.parts, m.parts || {}); remoteBack(); REMOTE.lastBeat = Date.now(); REMOTE.status = 'on'; remoteApply(false, Object.keys(m.parts || {})); if (m.parts && m.parts.live) remoteBand(); }
  else if (m.type === 'reply') { const done = REMOTE.waiting.get(m.id); REMOTE.waiting.delete(m.id); if (REMOTE.overdue.delete(m.id)) renderTop(); if (done) done(m.reply || { ok: false }); }
  else if (m.type === 'beat') REMOTE.lastBeat = Date.now();
  else if (m.type === 'error') trouble(m.text || 'The app couldn’t read what this page sent.');
}
// How far the app's clock is ahead of this page's, for the time a press is sent with. A message held up on its way makes the app's clock
// look behind, and a good press late, so of all that came on this connection the one that says the most counts: the least held up. (The
// two clocks needn't agree.) When the app's clock goes back, it was set back, and what was known no longer counts.
function remoteClock(now) {
  const ahead = now - Date.now();
  REMOTE.clock = REMOTE.clock === null || now < REMOTE.heard ? ahead : Math.max(REMOTE.clock, ahead); REMOTE.heard = now;
}
// The app started again: what was read from the one before is dropped and read again. Its slides' pictures have new addresses,
// so a slide kept from before would show a picture that is no longer there (the app's test, 14 December).
function remoteForget() { REMOTE.slides.clear(); for (const s of DOC.songs) s.same = ''; REMOTE.queue.length = 0; REMOTE.loading.clear(); REMOTE.libs = {}; REMOTE.library = null; REMOTE.found = null; REMOTE.find = null; REMOTE.lists = {}; REMOTE.tracks = null; REMOTE.tracksAsked = false; }
// The picture is asked for only while the page has a place that shows it: on a phone's narrow page it is hidden, and on a slow line a playing
// video's pictures would hold up everything else. Asked for again, the newest comes at once; until then the slide's own picture stands there, not an old one.
const remoteWatches = () => { const m = document.querySelector('.monitor'); return !!m && m.getClientRects().length > 0; };
function remoteWatchAsk() {
  const ws = REMOTE.socket, on = remoteWatches(); if (!ws || !ws.opened || ws.readyState !== 1 || ws.watches === on) return;
  ws.watches = on; ws.send(JSON.stringify({ type: 'preview', on }));
  if (!on && REMOTE.preview) { URL.revokeObjectURL(REMOTE.preview); REMOTE.preview = null; remotePaintPreview(); }
}
// The live preview: the first byte says what the picture is (1: what the audience sees), a JPEG after it.
function remotePicture(blob) {
  blob.slice(0, 1).arrayBuffer().then(head => {
    if (new Uint8Array(head)[0] !== 1) return;
    // A frame is decoded before it is shown, and goes into the picture already there: the picture is never rebuilt and never
    // empty, so nothing flickers while a video plays or a slide fades (the owner saw the picture's label flash between frames).
    const url = URL.createObjectURL(blob.slice(1, blob.size, 'image/jpeg')), seq = REMOTE.frame = (REMOTE.frame || 0) + 1, next = new Image();
    const show = () => { if (seq < (REMOTE.shownFrame || 0) || (REMOTE.socket && REMOTE.socket.watches === false)) return URL.revokeObjectURL(url);      // a later frame is up already, or none is wanted any more
      const old = REMOTE.preview, img = document.querySelector('#monLayers img.rm-preview'); REMOTE.shownFrame = seq; REMOTE.preview = url;
      if (img) { img.src = url; const kept = typeof monLast !== 'undefined' && monLast && monLast.querySelector('img.rm-preview'); if (kept) kept.src = url; } else remotePaintPreview();
      if (old) setTimeout(() => URL.revokeObjectURL(old), 1000); };
    next.src = url; (next.decode ? next.decode() : Promise.resolve()).then(show, show);
  });
}
// A command, as `sp` would type it. A refusal comes back in the app's own words, shown as the cue under what was clicked.
// An ok reply shows nothing, an end reached (`"at_end": true`) among them: the owner wants nothing said there; but one
// that went through with something to see to (its `warnings`: a change made but not saved over a song file changed
// outside SoftPresenter) shows each warning's words there, as a refusal's.
const remoteSays = r => !r.ok ? (r.text || 'SoftPresenter said no.')
  : (Array.isArray(r.warnings) ? r.warnings.map(w => w && w.text).filter(t => typeof t === 'string' && t).join('\n') : '');
// A press (anything not `quiet`) says when it was pressed (`at`, else now), on the app's clock: the app refuses one that comes too late.
// `parts`: the parts of the state the press counts on, as this page shows them (docs/remote-api.md, `expect`): changed since, it is refused.
// (Or what they were at an earlier moment, as remoteSeen gave it.) A change is a press too ('change'), but remoteChange says what comes of it; what it sends of itself after that ('again') is no press.
// Something is pressed: what was pressed before it and still waits for its turn is dropped (a Next, see step; a verse clicked and
// still looked up, see brShow in bible-remote.js), so that a Clear, say, is never followed by it.
const remotePressed = () => { REMOTE.stepAgain = 0; REMOTE.pressedAt = Date.now(); phBDrop(); };
const remoteSeen = parts => ({ version: REMOTE.version, epoch: REMOTE.epoch, parts });
function remoteSend(args, how, at = Date.now(), ask, parts) {
  const quiet = !!how && how !== 'change' && how !== 'again', expect = Array.isArray(parts) ? remoteSeen(parts) : parts;
  REMOTE.sent.push(args);
  if (!quiet && how !== 'again') remotePressed();
  return new Promise(resolve => {
    const ws = REMOTE.socket;
    if (!ws || ws.readyState !== 1) return resolve({ ok: false, text: 'Not connected to SoftPresenter.' });
    const off = takesOff(args);
    if (!quiet && !off && REMOTE.overdue.size) return resolve({ ok: false, text: NO_ANSWER_SAID, busy: true });      // what is pressed now would only wait behind it
    if (!off && REMOTE.waiting.size >= 4) return resolve({ ok: false, text: NO_ANSWER_SAID, busy: true });      // the server lets four wait
    const id = REMOTE.nextId++; REMOTE.waiting.set(id, resolve);
    if (!quiet) setTimeout(() => { if (REMOTE.waiting.get(id) !== resolve) return; REMOTE.overdue.add(id); REMOTE.stepAgain = 0; renderTop(); }, NO_ANSWER);
    ws.send(JSON.stringify({ type: 'command', id, args: args.map(String), ...(ask ? { ask: String(ask) } : {}), ...(expect ? { expect } : {}), ...(quiet || REMOTE.clock === null ? {} : { sent: Math.round(at + REMOTE.clock) }) }));
  }).then(r => { const says = how ? '' : remoteSays(r); if (says) refuse(says); return r; });
}
// Every change to what is kept goes to the app through here, and nowhere else: a song, a playlist, a picture. Nothing on this
// page changes until the app has changed it. `seen`: the parts the change counts on (see remoteSend); when somebody else has
// changed one of them meanwhile, the app refuses and says so in its own words, and the page shows it as it is now. When the app
// asks before it does it, its question is this page's sheet, and the same change goes again with the yes. One change at a time:
// a second one pressed before the first is answered would count on what the first is about to change.
// The answer is the app's reply; a question not answered with yes is { ok: false, no: true }.
// `many`: one of several sent one after another. The app takes ten such commands a second; one it refused for that wasn't done, and is
// sent again a second later, with the page still taken up by the change, so nothing pressed meanwhile comes between. Only the first of them is a press (`pressed`): the rest drop no Next that waits.
async function remoteChange(args, seen, many = false, pressed = true) {
  if (pageRole() === 'buttons') { refuse(AT_THE_COMPUTER); return { ok: false }; }
  if (REMOTE.changing) { refuse(NO_ANSWER_SAID); return { ok: false, busy: true }; }
  const expect = Array.isArray(seen) ? remoteSeen(seen) : seen || null;
  const send = async token => { REMOTE.changing = true; try { let r = await remoteSend(args, pressed ? 'change' : 'again', undefined, token, expect);
    for (let n = 0; many && n < 5 && !r.ok && r.code === 'rate_limited'; n++) { await new Promise(go => setTimeout(go, 1000)); r = await remoteSend(args, 'again', undefined, token, Array.isArray(seen) ? remoteSeen(seen) : expect); }
    return r; } finally { REMOTE.changing = false; } };
  let r = await send(); const ask = !r.ok && r.data && r.data.ask;
  if (ask) {
    const q = String(ask.question || ''), at = q.lastIndexOf('?') + 1;
    const yes = await new Promise(done => { remoteConfirm(q.slice(0, at) || q, at ? q.slice(at).trim() : '', String(ask.yes || 'OK'), () => done(true)); state.sheet.shut = () => done(false); });
    if (!yes) return { ok: false, no: true };
    r = await send(ask.token);
  }
  const says = remoteSays(r); if (says) refuse(says);
  return r;
}
// The same, for a change whose result isn't on view here: the app's own word of it goes in the notices.
const remoteChangeSaid = (args, seen) => remoteChange(args, seen).then(r => { if (r.ok && r.text) toast(r.text); return r; });

/* ───────── the app's state, as this page's ───────── */
function emptyDoc() {      // never through clear(): only reads go to the app until someone presses something
  Object.assign(state, { live: null, on: null, mediaOn: null, mediaPl: null, propsOn: [], message: null, ann: null, vox: null, cue: null, heldDeck: null, heldBible: null }); undoStack = []; redoStack = [];
  Object.assign(DOC, { songs: [], libraries: [], playlists: [{ id: 'rpl:', name: 'Connecting…', items: [] }], media: [], mediaPlaylists: [], timers: [], messages: [], props: [], macros: [], audio: [], versions: [], groups: [], screens: [] });      // nothing of the sample shows on the real page
  state.src = { type: 'pl', id: 'rpl:' }; state.openItem = null; REMOTE.lined = false; REMOTE.last = undefined; REMOTE.frontName = undefined; state.mode = 'show'; state.edit.target = null; state.mediaView = null; state.picked = { deck: null, set: [] }; state.songPick = []; state.mediaPick = []; state.itemPick = [];
  NOTES.length = 0;
}
const TEST_PATTERNS = { ColorBars: 'bars', Grid: 'grid', White: 'white' };
const wordsSlideFrom = (s, img) => ({ id: s.id || newId('rs'), group: s.group || '', label: s.label || '', notes: '', enabled: s.enabled !== false, hotkey: s.hot_key || '', advance: 0, transition: null, template: null, actions: [], media: null, img: img || s.thumb || null, steps: s.steps || 0,
  objects: [obj('text', 'Words', { role: 'main', text: String(s.words || '').split(' / ').join('\n'), frame: { x: 120, y: 140, w: 1680, h: 800 }, style: { size: 80 } })] });
// Read again after a change, a song or passage keeps the slides it had until the new ones come (`same`: what it is, whatever its key is by now): with none
// the list would close up and stand at its top under the finger. A passage split another way loses its own at once. A tap on one goes by its id; one with none sends nothing until they are read (go).
let slidesBefore = new Map();
// The same slides, to look at and to name: a song's by their ids too; a passage's are made anew at each reading
const sameSlides = (a, b, passage) => a.length > 0 && a.length === b.length && a.every((x, i) => ['group', 'label', 'enabled', 'hotkey', 'img', 'steps', passage ? 'group' : 'id'].every(k => x[k] === b[i][k]) && slideWords(x) === slideWords(b[i]));
function songObject(key, title, more) {
  const cached = REMOTE.slides.get(key);
  return { id: key, title, info: { artist: '', author: '', publisher: '', year: '', ccli: '' }, notes: '', theme: null, transition: null, loop: false, arrangements: [], arrangement: null,
    slides: cached ? cached.slides : (more.same && slidesBefore.get(more.same)) || [], loaded: !!cached, ...more };
}
// The video inputs the app finds (parts.inputs, 16 December): its NDI sources, by name only (no picture of each comes to the
// page), each with the app's page id for it, which is all a page sends back. The sample's sources and capture cards go; a tile's
// source the app doesn't find now is still named, from the bin. A camera or capture card on the app's computer isn't offered, and
// not being listed says nothing of its tile (inputKind; '' from an app that doesn't say the kind, of one it names no computer for).
function remoteInputs() {
  const X = REMOTE.parts.inputs || {}, found = (Array.isArray(X.sources) ? X.sources : []).filter(x => x && okId(x.id));
  NDI_SOURCES.length = 0; CARD_INPUTS.length = 0;
  // AirPlay's entry is no NDI source (a slide's NDI box can't take it): one input of its own, with whether it is on and who shows
  const air = found.find(x => x.airplay), A2 = X.airplay || {};
  state.airplay = air ? { id: air.id, on: !!A2.on, how: String(A2.how || ''), device: A2.device ? String(A2.device) : '', atOnce: !!A2.at_once, letIn: !!A2.let_in } : null;
  for (const x of found) if (!x.airplay) NDI_SOURCES.push({ id: x.id, name: String(x.name || x.source || ''), host: String(x.computer || '') });
  for (const m of DOC.media) if (m.input && m.inputKind === 'network' && !(air && m.input === air.id) && !NDI_SOURCES.some(n => n.id === m.input)) NDI_SOURCES.push({ id: m.input, name: m.inputName, host: m.inputFrom });
  state.ndi = X.ndi === 'none' ? 'none' : X.ndi === 'found' ? 'found' : 'looking';
  state.ndiEmpty = false; state.noCards = true;
  state.ndiLost = state.ndi === 'found' ? DOC.media.filter(m => m.input && m.inputKind === 'network' && !found.some(x => x.id === m.input)).map(m => m.input) : [];
  if (state.sheet && state.sheet.key === 'inputPick') inputSheet(state.sheet.inputFor);
}
// The window that chooses a video input asks the app to look (`inputs`), and again every few seconds while it is
// open: the app looks for a while each time it is asked, and what it finds comes in parts.inputs, with an id for each.
let remoteInputsT = 0;
function remoteLookForInputs() {
  clearTimeout(remoteInputsT);
  remoteSend(['inputs'], true);
  remoteInputsT = setTimeout(() => { if (state.sheet && state.sheet.key === 'inputPick') remoteLookForInputs(); }, 5000);
}
function remoteApply(all, changed = []) {
  if (all && DOC.voxlive) { DOC.voxlive.connected = false; DOC.voxlive.screens = []; }      // the sample's VoxLive is not the app's: no Translation tab until the app sends its own
  const P = REMOTE.parts, has = k => all || changed.includes(k);
  // The app's language and its way of writing numbers (parts.app): the page's words follow it, live (remote-lang.js)
  if (has('app') && P.app && typeof UI === 'object') UI.set(P.app.language, P.app.format);
  if (has('bin')) {
    REMOTE.mediaById = !!(P.bin || {}).by_id;
    DOC.media = ((P.bin || {}).items || []).filter(b => okId(b.id)).map(b => ({ id: b.id, num: b.number, name: b.name, bg: '#151515', poster: b.poster || null, video: b.kind === 'video', length: 0, loop: !!b.loop, scaling: b.fit === 'fit' ? 'Scale to Fit' : 'Scale to Fill',
      refused: typeof b.refused === 'string' ? b.refused : '',      /* why it can't be shown now, in the app's words */
      sent: b.sent === true,      /* sent from a page: its file goes with it when it is deleted (16 December) */
      ...(b.input && okId(b.input.id) ? { input: b.input.id, inputName: String(b.input.name || b.name || ''), inputFrom: String(b.input.computer || ''), inputKind: ['network', 'device', 'airplay'].includes(b.input.kind) ? b.input.kind : b.input.computer ? 'network' : '', bg: '#262626' } : {}) }));      /* a video input: the app's page id for its source (16 December) */
    DOC.mediaPlaylists = ((P.bin || {}).playlists || []).filter(p => okId(p.id)).map(p => ({ id: p.id, name: p.name, items: (Array.isArray(p.items) ? p.items : []).map(x => x && typeof x === 'object' ? x.id : x).filter(okId), follow: null, announce: p.announce === true }));      // the app sends each playlist's items (15 December)
  }
  if (has('inputs') || has('bin')) remoteInputs();
  if (has('timers')) DOC.timers = (P.timers || []).filter(t => okId(t.id)).map(t => { const k = t.kind || {};
    return { id: t.id, name: t.name, kind: k.type === 'countdown' ? 'down' : k.type === 'countdown_to' ? 'to' : 'up', start: k.type === 'countdown' ? k.seconds || 0 : k.type === 'elapsed' ? k.start || 0 : 0,
      at: k.type === 'countdown_to' ? `${two(k.hour)}:${two(k.minute)}` : '10:30', left: 0, run: !!t.running, description: t.description, app: t }; });
  // The typed message is the app's own kept one, marked `quick` in its list; the Messages plate shows it as its own, never among
  // the saved cards. An app that doesn't say (before dev.36) is read by that message's English name, as well as can be done.
  if (has('messages')) { const list = P.messages || [], says = list.some(m => typeof m.quick === 'boolean');
    DOC.messages = list.map(m => ({ id: nameId('rm', m.name), appId: okId(m.id) ? m.id : null, name: m.name, text: m.text || '', leaves: m.leaves_after || 0, look: '', showing: !!m.showing, quick: says ? m.quick === true : m.name === 'Quick message' })); }
  if (has('props')) DOC.props = (P.props || []).map(p => ({ id: nameId('rp', p.name), name: p.name, clears: p.clears_after || 0, objects: [], showing: !!p.showing }));
  if (has('macros')) DOC.macros = (P.macros || []).map(m => ({ id: nameId('rc', m.name), name: m.name, color: okColour(m.color), atStart: !!m.startup, steps: [], appSteps: m.steps || [] }));
  if (has('versions')) DOC.versions = ((P.versions || {}).versions || []).filter(v => okId(v.id)).map(v => ({ id: v.id, name: v.name }));
  if (has('screens')) DOC.screens = ((P.screens || {}).screens || []).map((x, n) => ({ ...clone(SCREEN_LIKE), id: 'rs' + n, name: x.name, kind: x.kind === 'stage' ? 'Stage' : 'Audience', on: x.shown !== false, doing: x.doing || '', tone: x.tone }));
  if (all) remoteSend(['groups'], true).then(r => { if (r.ok && Array.isArray(r.data)) { DOC.groups = r.data.map(g => ({ name: g.group, color: okColour(g.color), key: g.key || '', names: g.names || [] })); render(); } });      // the groups' colours, for the dots under the slides
  if (has('library')) { const rev = (P.library || {}).rev;      // the library changed: the lists open here are read again
    if (REMOTE.library && REMOTE.library.rev !== rev) remoteFetchSongs();
    for (const name of Object.keys(REMOTE.libs)) if (REMOTE.libs[name].rev !== rev) remoteFetchLibrary(name); }
  if (has('playlist') || has('playlists') || has('bin') || has('library') || has('passages')) remotePlaylists();
  if (has('notices')) remoteNotices();
  const upWas = remoteInputUp(); remoteLive();
  if (upWas !== remoteInputUp() && state.sheet && state.sheet.key === 'inputPick') inputSheet(state.sheet.inputFor);      // the open list says whether the one on the media layer has a picture
  remoteOpen(all ? 'connected' : '');
  remoteTimes();
  fixState(); render();
  if (REMOTE.stepped) REMOTE.stepped();
}
// The playlists: the one in front with its items; the others by name (their items come when asked for).
function remotePlaylists() {
  const P = REMOTE.parts, front = P.playlist || { items: [] }, songs = new Map(); slidesBefore = new Map(DOC.songs.filter(s => s.same && s.slides.length).map(s => [s.same, s.slides]));
  // Another playlist put in front: told by the name that comes with its items; the list of playlists comes up to a second later.
  const switched = REMOTE.frontName !== undefined && REMOTE.frontName !== front.name; REMOTE.frontName = front.name;
  const was = (() => { const pl = DOC.playlists.find(p => p.front), it = pl && pl.items.find(i => i.id === state.openItem); if (!it) return null;
    const so = it.song && byId(DOC.songs, it.song); return { kind: it.kind, appId: so && so.appId, title: so ? so.title : it.name || '', rev: pl.rev, uid: it.uid }; })();
  // An item changed in place at the computer keeps its own id, so its slides are kept under what it holds as well: the song's id, or a passage's name and Bibles
  const holds = i => nameId('t', i.id || [i.title, ...(i.bibles || [])].join('\n'));
  // A song is read again when the library changes; a passage when `passages` says that it may be other slides (each passage put up changes the
  // library's rev), or with the library too, by an app that doesn't say
  const revOf = i => i.kind === 'passage' && P.passages ? '' : okId((P.library || {}).rev) ? P.library.rev : 'x', splitOf = i => i.kind === 'passage' ? `p${Number((P.passages || {}).split) || 0}` : '';
  const keyOf = i => (okId(i.uid) ? `is${i.uid}r${revOf(i)}` : `is${okId(front.rev) ? front.rev : 'x'}n${Number(i.item) | 0}`) + splitOf(i) + holds(i);
  const item = i => {
    const uid = okId(i.uid) ? i.uid : null, id = uid ? 'ru' + uid : 'ri' + (Number(i.item) | 0), base = { id, num: Number(i.item) | 0, uid };      // an item's own id, kept across moves
    if (i.kind === 'header') return { ...base, kind: 'header', name: i.title };
    if (i.kind === 'placeholder') return { ...base, kind: 'placeholder', name: i.title, song: null };
    if (i.kind === 'media') { const m = DOC.media.find(x => x.num === i.number); return { ...base, kind: 'media', media: m ? m.id : 'gone' }; }
    if (i.kind === 'media_playlist') { const mp = DOC.mediaPlaylists.find(x => x.name === i.title); return { ...base, kind: 'mediaPlaylist', mp: mp ? mp.id : 'gone' }; }
    if (i.missing) return { ...base, kind: 'song', song: 'gone', title: i.title };
    // a song or a passage: its slides come with `slides item N`, kept under the item's number and the playlist's rev
    const key = keyOf(i);
    songs.set(key, songObject(key, i.title, { appId: okId(i.id) ? i.id : null, num: i.number || null, item: i.item, uid, passage: i.kind === 'passage', notInLibrary: true, same: uid ? uid + splitOf(i) + holds(i) : '' }));
    return { ...base, kind: 'song', song: key };
  };
  // An item's slides are asked for by its place in the playlist in front. With another put in front, or an item put in or moved, the answer may
  // be of the item that has the place now: one the list has changed under is asked for again (remotePump), and one that came just before the change isn't kept.
  const list = [front.name, ...(front.items || []).map(i => (i.uid || '') + holds(i))].join('\n');
  if (list !== REMOTE.list) { REMOTE.list = list; REMOTE.listed = (REMOTE.listed || 0) + 1;
    for (const [key, x] of REMOTE.slides) if (x.item && Date.now() - x.at < 3000 && !(front.items || []).some(i => Number(i.item) === x.item && keyOf(i) === key)) REMOTE.slides.delete(key); }
  const frontItems = (front.items || []).map(item);
  // A built-in playlist shows its label in the app's language ("Culto") while its stored name ("Service") keeps its id the
  // same through a language switch; commands name it by its number (the app refuses the stored name while it shows another)
  const shown = x => (typeof x.label === 'string' && x.label) || x.name;
  // A name that two of them have doesn't say which: their ids take the number too, and the order it was counted in, so an id from
  // before the order changed is nobody's, never another playlist's.
  const all = P.playlists || [], listId = p => nameId('rpl', all.some(x => x !== p && sameName(x.name, p.name)) ? [p.name, p.number, p.order_rev].join('\n') : p.name);
  DOC.playlists = all.map(p => ({ id: listId(p), name: shown(p), labelled: shown(p) !== p.name, num: p.number, rev: p.rev, orderRev: p.order_rev, front: !!p.front, items: p.front ? frontItems : [], count: !p.front && Number.isInteger(p.items) ? p.items : undefined }));      // count: for a playlist that is not open, what the app says is in it (headers counted too: the app sends one number); the open one counts its own rows
  REMOTE.lists = { ...REMOTE.lists, ...Object.fromEntries(DOC.playlists.map(({ id, name, num, orderRev }) => [id, { name, num, orderRev }])) };      // one renamed, moved or deleted since is still named to the app as it was, and the app says it changed
  DOC.songCount = Number.isInteger((P.library || {}).songs) ? P.library.songs : undefined;      // and how many songs the library has, however many the page has read
  if (!DOC.playlists.length) DOC.playlists = [{ id: nameId('rpl', front.name || ''), name: shown(front) || 'Playlist', front: true, items: frontItems }];
  const libSongs = remoteLibrarySongs();
  DOC.songs = [...songs.values(), ...libSongs];
  const open = state.src.type === 'lib' && remoteSong(state.openSong); if (open) { for (const m of [state.cue, state.picked]) if (m && m.deck === 'lib-' + state.openSong) m.deck = 'lib-' + open.id; state.openSong = open.id; }      // the song open in a library stays open when the library changes, and its page id with it
  // A library's songs are read when it is opened; its count comes before, with those that can't be found among them (null: not known).
  DOC.libraries = ((P.library || {}).libraries || []).map(l => { const read = REMOTE.libs[l.name], songs = read ? read.songs.map(x => libKey(x.id)) : [];
    return { id: nameId('rl', l.name), name: l.name, songs, count: Number.isInteger(l.songs) ? Math.max(0, l.songs - (Number.isInteger(l.missing) ? l.missing : 0)) : read ? songs.length : null }; });
  const f = DOC.playlists.find(p => p.front) || DOC.playlists[0];
  if (was && was.rev !== front.rev) {      // reordered, added to or taken from elsewhere: the open item is found again by what it is
    const same = it => { const so = it.song && songs.get(it.song); return it.kind === was.kind && (so ? (was.appId ? so.appId === was.appId : so.title === was.title) : (it.name || '') === was.title); };
    // An item with an id of its own is found by it or has gone; another copy of its song is not the one that was open.
    const now = frontItems.find(i => i.id === state.openItem); if (!now || (!was.uid && !same(now))) { const found = !was.uid && frontItems.find(same); state.openItem = found ? found.id : null; }
    state.itemPick = []; if (!was.uid) state.cue = null;      // with ids, followMarks keeps it or lets it go
  }
  const onAll = state.src.type === 'lib' && (state.src.id === 'all' || DOC.libraries.some(l => l.id === state.src.id));      // All Songs or a library stays open; anything else goes back to the playlist in front
  if (!onAll && (state.src.type !== 'pl' || !byId(DOC.playlists, state.src.id) || !byId(DOC.playlists, state.src.id).front)) state.src = { type: 'pl', id: f.id };
  remoteOpen(switched ? 'switched' : '');
}
// What is on screen: the item's own id, or the song's
const remoteItemUp = () => { const P = REMOTE.parts, L = P.live || {}, on = L.live, it = Number.isInteger(L.live_item) && ((P.playlist || {}).items || []).find(i => i.item === L.live_item);
  return on ? (it && it.uid) || on.id || on.song : null; };
// The app's first word after a break: when the show has gone to another item meanwhile, the one lined up here may have been up
// already, and Next would start it again.
function remoteBack() { if (REMOTE.left === undefined) return; if (REMOTE.left !== remoteItemUp()) REMOTE.lined = false; REMOTE.left = undefined; }
// The page's open item, decided here and nowhere else (the owner, 25 November: Next always moves what the audience sees;
// opening an item only lines it up; putting one of its slides on screen makes Next move it from then on). It follows the item
// of the playlist in front that is on screen, whoever put it there: this page, another, the computer, `sp`, or Continuous.
// One opened here that isn't on screen is lined up: it stays open until it goes on screen (a picture or video shown, on the
// media or the Announcements layer, or a media playlist playing), is taken out, or another is opened. With the open item gone
// and nothing of this playlist on screen, nothing is open, and Next is a plain `next`: the computer's own. The same while
// something from outside the playlist is on screen (a verse of the Bible page, a library's song) with nothing lined up
// (REMOTE.away): the open item keeps its place in the list, but Next is sent with no aim. At the end of that song or verse it
// then does what the computer's Next does, which may start the playlist's open item again (a verse stays at its end only
// while the window's Bible page is open).
// A connection lost and made again keeps an item lined up only if the show is still on the item it was on (remoteBack).
// With the screen clear, it follows the item last on screen if that has changed since this page last knew: the show went on and
// was cleared while the page was away, and Next aimed at the item it had left would start that one again. An opened picture,
// video or media playlist that is up is that item too: Next goes on from it, in words cleared over it first, as the computer's
// does. Once one is open here it stays so while it is up (not one on the Announcements layer: Next only puts that on again).
// `why`: 'opened' (an item opened here, or one of its slides tapped), 'shown' (a slide from outside the playlist tapped),
// 'connected' (a snapshot): with nothing on screen and nothing open, the item Next at the computer acts on opens (one lined up
// there, say), without one the item the show was last on, or before anything has been shown the first song. With something else on screen nothing
// does: a page opened in mid-service must not start the service's first song after a Clear.
// 'switched' (another playlist put in front): with nothing open, the first song opens. While something else is still on screen
// Next goes on in that (REMOTE.away); once it is cleared, Next starts the first song. A plain `next` there would go on in the last
// song shown, one of the playlist before. The app can't start a header or a placeholder, so neither is opened.
function remoteOpen(why) {
  const P = REMOTE.parts, L = P.live || {}, on = L.live, M = P.media || {}, items = (frontPl() || {}).items || [], at = id => items.find(i => i.id === id);
  const live = (on && (Number.isInteger(L.live_item) ? items.find(i => i.num === L.live_item) : on.id && items.find(i => i.song && (byId(DOC.songs, i.song) || {}).appId === on.id))) || null;      // found as remoteLive finds it
  const goesOn = i => !!i && (i === live || (i.kind === 'media' && !!M.showing && i.media === M.showing.id) || (i.kind === 'mediaPlaylist' && !!M.media_playlist && i.mp === M.media_playlist.id));      // up, and Next goes on from it
  const up = i => goesOn(i) || (!!i && i.kind === 'media' && !!M.announcements && i.media === M.announcements.item);
  if (why === 'opened') { REMOTE.lined = !up(at(state.openItem)); REMOTE.stepAgain = 0; }      // a press that waits (see step) was not meant for this one
  if (!at(state.openItem)) state.openItem = null;
  if (!state.openItem || up(at(state.openItem))) REMOTE.lined = false;
  const last = Number.isInteger(L.last_item) ? items.find(i => i.num === L.last_item) : null, moved = !!last && REMOTE.last !== undefined && last.id !== REMOTE.last;
  const acts = Number.isInteger(L.next_item) ? items.find(i => i.num === L.next_item) : null;      // what Next at the computer acts on
  REMOTE.last = last ? last.id : REMOTE.last || null;
  if (live && !REMOTE.lined) state.openItem = live.id;
  else if (!on && moved && !REMOTE.lined && why !== 'switched' && !goesOn(at(state.openItem))) state.openItem = last.id;
  else if (!state.openItem && why === 'connected' && !on && (acts || last)) state.openItem = (acts || last).id;
  else if (!state.openItem && (why === 'switched' || (why === 'connected' && !on))) state.openItem = (items.find(i => i.kind === 'song') || items.find(i => i.kind !== 'header' && i.kind !== 'placeholder') || {}).id || null;
  REMOTE.away = !REMOTE.lined && (why === 'shown' || (!!on && !live));
}
function remoteNotices() {
  const list = REMOTE.parts.notices || [];
  NOTES.length = 0;
  for (const n of list) if (n.kind !== 'ask' && Number.isSafeInteger(n.id)) NOTES.push({ id: n.id, kind: n.kind, text: n.text, time: new Date((n.time || 0) * 1000), seen: !!n.seen, action: null });
}
// questions from the app, with its own answers as buttons
// A question the page may not answer shows without its buttons, saying where it is answered. A device that wants to show its
// screen is let in from here at a room's own box only; anywhere else that is decided at the computer (the app refuses it too).
const remoteAsks = () => (REMOTE.parts.notices || []).filter(n => n.kind === 'ask' && Number.isSafeInteger(n.id)).map(n => { const acts = n.actions || [], mirror = acts.some(a => /^mirror:/.test(String(a.id))), letIn = !!(state.airplay && state.airplay.letIn), ok = acts.filter(a => ANSWERS.has(a.id) && (!mirror || letIn));
  // said before the tap: with an AirPlay box on a slide that is up, letting the device in shows it there with no click
  const atOnce = !!(state.airplay && state.airplay.atOnce) && acts.some(a => a.id === 'mirror:allow');
  if (mirror && !letIn) return { kind: 'ask', text: n.text, html: html`${n.text} <span class="sub">Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.</span>`, actions: [] };
  return { kind: 'ask', text: n.text, html: atOnce ? html`${n.text} <b class="ask-now">An AirPlay box is on the screens now, so its picture will show at once, with its sound if the box has Sound on.</b>` : null, actions: ok.map(a => [a.label, `remoteAnswer:${n.id},${a.id}`]) }; });
A.remoteAnswer = ([id, action]) => remoteSend(['notices', 'answer', id, action]);
// What is on screen, and the switches beside it.
const remoteInputUp = () => [state.mediaOn, state.inputNow && state.inputNow.id, state.inputNow && state.inputNow.state].join(' ');
function remoteLive() {
  const L = REMOTE.parts.live || {}, on = L.live;
  state.audience = L.audience_on !== false; state.stage = L.stage_on !== false; state.identify = !!L.identify; DOC.settings.continuous = !!L.continuous;
  state.test = TEST_PATTERNS[L.test_pattern] || 'off';
  state.stageMsg = L.stage_message && L.stage_message.on ? L.stage_message.text || '' : '';
  const V = (REMOTE.parts.versions || {}).on; state.version = V && V.id ? { id: V.id, keep: !!V.keep, from: null } : null;
  if (!on) { state.on = null; state.live = null; }
  else {
    deckCache = null; const all = decks();      // never those of the last drawing: their songs may be under way again
    const deck = (Number.isInteger(L.live_item) && all.find(d => d.item && d.item.num === L.live_item)) || (on.id && all.find(d => d.song && d.song.appId === on.id)) || null;
    const s = (on.slide || 1) - 1, song = deck && deck.song, there = song && song.slides[s];
    const old = !!there && !song.loaded && slideWords(there) !== slideWords(wordsSlideFrom({ words: on.words })), sl = old ? null : there;      // slides from before: the one with this number may be another by now
    state.live = deck ? { deck: deck.key, q: old ? -1 : deck.seq ? deck.seq.indexOf(s) : s, s: old ? -1 : s } : null;
    const was = state.on;
    state.on = { slide: sl ? clone(sl) : wordsSlideFrom({ words: on.words, group: '' }, L.thumb), songId: song ? song.id : null, kind: on.kind === 'passage' ? 'bible' : 'songs', raw: true, bg: '#000000',
      title: on.song || '', group: sl ? sl.group : '', n: on.slide, total: on.slides, hidden: !!L.words_hidden, tr: DOC.settings.transition, stamp: was && was.title === on.song && was.n === on.slide ? was.stamp : Date.now() };
    state.on.slide.img = L.thumb || state.on.slide.img; state.on.slide.steps = L.builds || 0;      // at the step it is at: the app's picture and count of the slide that is up
  }
  const media = REMOTE.parts.media || {};
  state.mediaOn = media.showing ? media.showing.id : null;
  state.ndiMuted = media.ndi_muted;
  state.inputNow = media.input && okId(media.input.id) ? media.input : null;      // whether the video input there has a picture; an app from before it sends none, and nothing is said
  state.message = L.message ? ((DOC.messages.find(m => m.name === L.message) || {}).id || null) : null;
  { const m = quickMsg(); if (m && state.message === m.id) msgTaken('quick', m.text); msgTaken('stage', state.stageMsg); }
  state.propsOn = (L.props || []).map(n => (DOC.props.find(p => p.name === n) || {}).id).filter(Boolean);
  remoteAudio();
  // the announcements layer: the app says whether it is on and what is on it; the page shows that it is, and its name
  state.ann = (L.layers && L.layers.announcements) || L.announcements ? { remote: true, name: typeof L.announcements === 'string' ? L.announcements : '' } : null; state.advanceLeft = 0; state.build = L.build || 0;
}
// How long until the clock comes round to `target` (both in the same unit, `hour` of it an hour), or, below zero, how long ago it
// came: it stands at zero for 12 hours (a time from 6:00 AM up to 6:00 PM) or 6 hours (any other), then counts to the next time. The
// app's own rule is `beside` in crates/sp-app/src/timers.rs, and the overlays' is `beside` in remote/overlay/overlay.js.
function untilClock(target, day, hour) {
  const since = ((day - target) % (24 * hour) + 24 * hour) % (24 * hour);
  return since < (target >= 6 * hour && target < 18 * hour ? 12 : 6) * hour ? -since || 0 : 24 * hour - since;
}
// Nothing that ticks is sent: times are worked out from when things started, on the app's clock.
function remoteTimes() {
  const now = serverNow();
  for (const t of DOC.timers) {
    const a = t.app || {}, k = a.kind || {}, counted = (a.counted_ms || 0) + (a.started_at ? now - a.started_at : 0);
    if (k.type === 'countdown') t.left = Math.max(a.overrun ? -Infinity : 0, Math.round(((k.seconds || 0) * 1000 - counted) / 1000));
    else if (k.type === 'elapsed') t.left = Math.round(Math.min((k.start || 0) * 1000 + counted, k.end == null ? Infinity : k.end * 1000) / 1000);
    else if (k.type === 'countdown_to') {
      if (a.running) {
        const local = Math.floor(now / 1000) + (a.local_offset_seconds || 0);
        const day = ((local % 86400) + 86400) % 86400;
        const target = k.hour * 3600 + k.minute * 60 + (k.second || 0);
        // One with days of the week counts within its day, never over midnight
        const left = (a.days || []).length ? target - day : untilClock(target, day, 3600);
        t.left = a.overrun ? left : Math.max(0, left);
      } else {
        t.left = a.held_seconds ?? 0;
      }
    }
    t.run = !!a.running;
  }
  const v = (REMOTE.parts.media || {}).video;
  if (v) {
    const length = v.duration_ms == null ? null : v.duration_ms / 1000;
    const startsAt = v.starts_at ?? 0, endsAt = v.ends_at ?? length;
    // A point set: the start after the video's beginning, or the end before its length (both are always sent, as bounds)
    const trimmed = startsAt > 0.001 || (endsAt != null && length != null && endsAt < length - 0.001);
    let pos = (v.started_at ? now - v.started_at : v.position_ms || 0) / 1000;
    if (v.started_at && v.loop && endsAt > startsAt && pos >= endsAt) pos = startsAt + (pos - startsAt) % (endsAt - startsAt);      // only a running video goes round: paused at its end point, it is at its end point
    Object.assign(state.video, { playing: !!v.playing, pos: Math.min(endsAt ?? Infinity, Math.max(startsAt, pos)),
      loop: !!v.loop, mute: !!v.mute, startsAt, endsAt, trimmed, endAction: v.end_action, goesOn: v.goes_on });
    // The design draws the points on the media item itself: the groove's hatching (in, out) and the handle's “Then …” (end)
    const on = state.mediaOn && mediaById(state.mediaOn);
    if (on && on.video) { if (length != null) on.length = length; on.in = trimmed ? startsAt : 0; on.out = trimmed && endsAt != null && length != null && endsAt < length - 0.001 ? endsAt : 0; on.end = ['stop', 'clear', 'loop', 'next'].includes(v.end_action) ? v.end_action : null; }
    DOC.settings.sound.video.level = v.volume ?? 100;
  } else {
    Object.assign(state.video, { startsAt: null, endsAt: null, trimmed: false, endAction: null });
  }
  const au = REMOTE.parts.audio || {};
  state.audio.pos = Math.floor((au.started_at ? now - au.started_at : au.position_ms || 0) / 1000);
}
function remoteTick() { if (REMOTE.status !== 'on') return paintClock();      // the app is gone: nothing counts on without it
  remoteTimes(); remoteAudioPlace(); paintAudio(); paintClock(); }      // in place, as the sample's clock does: a press is never lost to a redraw

// The audio player (the app since 9bc1cc6). The status names the playing track, where it is (from when it started, on the
// app's clock, or where it was paused) and the switches; the tracks' names come from `audio`, asked for when the track isn't
// among those known. Only the playing track's length is sent, so the others show none.
function remoteAudio() {
  const a = REMOTE.parts.audio || {}, names = REMOTE.tracks || [], at = names.indexOf(a.track);
  if (a.track && at < 0 && !REMOTE.tracksAsked) { REMOTE.tracksAsked = true;
    remoteSend(['audio'], true).then(r => { REMOTE.tracksAsked = false; if (r.ok && Array.isArray(r.data)) { REMOTE.tracks = r.data.filter(x => typeof x === 'string'); remoteAudio(); render(); } }); }
  const list = names.length ? names : a.track ? [a.track] : [];
  DOC.audio = [{ id: 'app', name: '', tracks: list.map(n => ({ name: n, length: n === a.track ? Math.round((a.length_ms || 0) / 1000) : 0 })) }];
  Object.assign(state.audio, { pl: 'app', track: Math.max(0, list.indexOf(a.track)), playing: !!a.playing && !a.paused, muted: !!a.mute, volume: a.volume == null ? state.audio.volume : a.volume,
    shuffle: !!a.shuffle, through: !!a.through, loop: !!a.loop, crossfade: a.crossfade || 0 });
  remoteAudioPlace();
}
function remoteAudioPlace() { const a = REMOTE.parts.audio || {}, len = Math.round((a.length_ms || 0) / 1000);
  state.audio.pos = Math.max(0, Math.min(len, Math.floor((a.started_at ? serverNow() - a.started_at : a.position_ms || 0) / 1000))); }
// its keys send the app's own commands; what they did comes back in the status
remoteWrapA('audio', (orig, [what, n]) => { const a = state.audio, pl = audioPl(), app = REMOTE.parts.audio || {}, onoff = k => ['audio', k, a[k] ? 'off' : 'on'];
  if (what === 'track') { const t = pl && pl.tracks[+n]; return t && remoteSend(['audio', 'play', t.name]); }
  if (what === 'play') { const t = pl && pl.tracks[a.track]; return app.playing || app.paused ? remoteSend(['audio', 'pause']) : t ? remoteSend(['audio', 'play', t.name]) : refuse('There is no track to play. Add music at the computer.'); }
  if (what === 'next' || what === 'prev') return remoteSend(['audio', what === 'prev' ? 'previous' : 'next']);
  if (what === 'fwd' || what === 'back') return remoteSend(['audio', 'seek', what === 'fwd' ? '+15' : '-15']);
  if (what === 'through' || what === 'shuffle' || what === 'loop') return remoteSend(onoff(what));
  if (what === 'mute') return remoteSend(['audio', 'mute', a.muted ? 'off' : 'on']);      // the app keeps the level to come back to
  return refuse('Adding music is done at the computer for now.'); });
// a slider is sent once it has settled, not at every step of a drag
// (wrapped when the page starts as a remote: the sliders' own handlers are defined after this file)
function remoteSliders() { if (remoteSliders.done) return; remoteSliders.done = true;
  remoteWrapA('findSong', (orig, a) => { orig(a); if (state.src.type === 'pl') remoteOpen('opened'); });      // a song found in the playlist is lined up as one opened (defined after this file too)
  const later = {}, settle = (k, f) => { clearTimeout(later[k]); later[k] = setTimeout(f, 250); }, seek = TYPED.seek, vseek = TYPED.vseek, volume = TYPED.volume, cross = C.crossfade;
  TYPED.seek = v => { if (!REMOTE.on) return seek(v); state.audio.pos = +v; paintAudio(); settle('seek', () => remoteSend(['audio', 'seek', String(Math.round(+v))])); };
  TYPED.vseek = v => {
    if (!REMOTE.on) return vseek(v);
    const item = state.mediaOn, sv = state.video, to = Math.max(sv.startsAt ?? 0, Math.min(sv.endsAt ?? Infinity, +v)), e = $('vSeek');      // kept between the video's points, as the jumps are
    sv.pos = to; if (e && +e.value !== to) e.value = to;
    paintClock();
    settle('vseek', () => { if (item && item === state.mediaOn) remoteSend(['video', 'seek', String(to)]); });
  };
  const soundLevel = TYPED.soundLevel;
  TYPED.soundLevel = (v, el) => { if (!REMOTE.on) return soundLevel(v, el); if (!atBox()) { renderRight(); return refuse('The volume videos play at is set at the computer for now.'); }      // the slider goes back
    soundLevel(v, el); settle('soundLevel', () => remoteSend(['video', 'level', String(Math.round(+v))]).then(r => { if (!r.ok) remoteLevel(); })); };      // refused: back to the app's
  TYPED.volume = (v, el) => { volume(v, el); if (REMOTE.on) settle('volume', () => remoteSend(['audio', 'volume', String(Math.round(+v))])); };
  C.crossfade = v => REMOTE.on ? remoteSend(['audio', 'crossfade', String(+v)]) : cross(v); }

// All Songs: the app's list, each song with its own id (asked for when All Songs is opened, and again when the library changes)
function remoteFetchSongs() {
  const rev = (REMOTE.parts.library || {}).rev;
  return remoteSend(['songs'], true).then(r => {
    if (!r.ok || !Array.isArray(r.data)) return;
    REMOTE.library = { rev, songs: r.data.filter(x => x && okId(x.id)).map(x => ({ id: x.id, num: x.number, title: x.title })) };
    remotePlaylists(); fixState(); render();
  });
}
const libKey = id => { const rev = (REMOTE.parts.library || {}).rev; return `sg${id}r${okId(rev) ? rev : 'x'}`; };
function remoteLibrarySongs() {      // every song in a list open here, once each
  const seen = new Map();
  for (const list of [REMOTE.library, ...Object.values(REMOTE.libs), REMOTE.found]) for (const x of (list && list.songs) || []) if (!seen.has(x.id)) seen.set(x.id, songObject(libKey(x.id), x.title, { appId: x.id, num: x.num, same: x.id }));
  return [...seen.values()];
}
// The find box: the app looks through the whole library, titles and words, as this page has only the songs it has opened. It is asked once
// typing rests, one question at a time, and an answer counts only for what is typed now. It gives the best FIND_ROOM, as its own find box does.
// Returns what is known for these words: { songs, wait } (wait: the app hasn't answered yet).
const FIND_AFTER = 300, FIND_ROOM = 6;
function remoteFind(want) {
  if (!REMOTE.on || (want.length < 2 && !/^\d$/.test(want))) return null;      // one letter is in every song
  const rev = (REMOTE.parts.library || {}).rev, f = REMOTE.find;
  if (f && f.want === want && f.rev === rev) return f;
  REMOTE.find = { want, rev, songs: [], wait: true };
  clearTimeout(REMOTE.findSoon); REMOTE.findSoon = setTimeout(remoteFindAsk, FIND_AFTER);
  return REMOTE.find;
}
// What the app is still looking for: the words in the box now
const remoteLooking = () => { const f = REMOTE.find; return REMOTE.on && f && f.wait && f.want === $('find').value.trim() ? f : null; };
function remoteFindAsk() {
  const f = REMOTE.find; if (!f || !f.wait || REMOTE.finding || $('find').value.trim() !== f.want) return;
  const asked = REMOTE.finding = remoteSend(['search', '--limit', FIND_ROOM, f.want], true); asked.then(r => {
    REMOTE.finding = null;
    if (REMOTE.find !== f) return remoteFindAsk();      // something else is typed by now: its turn
    if (r.busy || r.code === 'rate_limited' || r.text === 'Not connected to SoftPresenter.') { REMOTE.findSoon = setTimeout(remoteFindAsk, 1000); return; }      // not asked, so nothing is known
    const all = r.ok && Array.isArray(r.data) ? r.data.filter(x => x && okId(x.id) && typeof x.song === 'string') : [];
    f.songs = all.slice(0, FIND_ROOM).map(x => ({ id: x.id, num: x.number, title: x.song, at: Array.isArray(x.slides) && x.slides[0] > 0 ? x.slides[0] - 1 : 0 }));
    f.wait = false; if ($('find').value.trim() !== f.want) return;
    renderFind(); const first = f.enter && document.activeElement === $('find') && firstFound(); if (first) first.click();      // Return was pressed while it was looked for; opened only, as Return does
  });
}
// A song found there opens as one found on the page does: nothing goes on screen. One that is an item of the open playlist opens there.
A.findLib = ([id, at]) => {
  const x = ((REMOTE.find || {}).songs || []).find(s => s.id === id); if (!x) return;
  const here = state.src.type === 'pl' && DOC.songs.find(s => s.notInLibrary && s.appId === id);
  if (here) return A.findSong([here.id, at]);
  REMOTE.found = { songs: [x] }; remotePlaylists(); fixState(); state.src = { type: 'lib', id: 'all' }; A.findSong([libKey(id), at]);
  if (!REMOTE.library) remoteFetchSongs();      // All Songs is beside it now, with every song
};
A.findAll = () => { const f = $('find'); f.value = ''; renderFind(); f.blur(); if (state.mode !== 'show') A.mode(['show']); if (phApp()) phGo('playlist'); A.src(['lib', 'all']); };
// A library of its own: its songs, each with its id (a song that can't be found has none, and isn't listed)
function remoteFetchLibrary(name) {
  const rev = (REMOTE.parts.library || {}).rev;
  remoteSend(['library', name], true).then(r => {
    if (!r.ok || !Array.isArray(r.data)) return;
    REMOTE.libs[name] = { rev, songs: r.data.filter(x => x && !x.missing && okId(x.id)).map(x => ({ id: x.id, num: x.number, title: x.title })) };
    remotePlaylists(); fixState(); render();
  });
}

// Slides are read a few at a time, so a long playlist opens at once and a press never loses to the page's own reading: the server
// allows a page 20 commands a second, with 40 in hand, and a service of 60 items read at once used all of it, so that a press in that
// moment was refused. Reads take READS_AT_ONCE at once and READS_A_SECOND after that, two at a time, and none for READ_AFTER_PRESS after something was
// pressed. First the open item, the one on screen and the rows in sight; the rest follow. One the app was too busy for is tried
// again a little later; one the server refused for the rate is asked again later too, and says nothing.
const READS_A_SECOND = 8, READS_AT_ONCE = 8, READ_AFTER_PRESS = 400, READ_WAIT_MOST = 2000, READ_REFUSED = 1500;      // a short service is read at once, as before: 8 in hand, 8 a second after them
// The place in the queue of the one to read next. The rows are looked up once for all of them: a service can have hundreds, and this runs for every read.
function remoteReadNext() {
  const waiting = new Set(REMOTE.queue.map(x => x.id)), rows = new Map(), ranks = new Map();
  for (const row of document.querySelectorAll('#left [data-a^="openItem:"]')) { const key = row.dataset.a.slice(9); if (!rows.has(key)) rows.set(key, row); }
  for (const d of decks()) {
    if (!d.song || !waiting.has(d.song.id) || ranks.has(d.song.id)) continue;
    if (d.key === state.openItem || (state.live && state.live.deck === d.key)) { ranks.set(d.song.id, 0); continue; }
    const row = rows.get(d.key), r = row && row.getClientRects().length ? row.getBoundingClientRect() : null;
    ranks.set(d.song.id, r && r.bottom > -innerHeight / 2 && r.top < innerHeight * 1.5 ? 1 : 2);
  }
  let at = 0, best = 9; REMOTE.queue.forEach((x, k) => { const rank = ranks.has(x.id) ? ranks.get(x.id) : 3; if (rank < best) { best = rank; at = k; } });
  return at;
}
function remoteLoadVisible() {
  if (!REMOTE.on || REMOTE.status !== 'on') return;
  for (const d of decks()) { const so = d.song; if (so && !so.loaded && !REMOTE.loading.has(so.id) && !REMOTE.queue.some(x => x.id === so.id)) REMOTE.queue.push({ id: so.id, tries: 0 }); }
  remotePump();
}
// One that waited outside the queue goes back into it, unless a drawing in the meantime has put it there already.
function remoteAgain(job) { if (!REMOTE.loading.has(job.id) && !REMOTE.queue.some(x => x.id === job.id)) REMOTE.queue.push(job); remotePump(); }
function remotePump() {
  while (REMOTE.loading.size < 2 && REMOTE.queue.length) {
    const now = Date.now(); REMOTE.readLeft = Math.min(READS_AT_ONCE, (REMOTE.readLeft === undefined ? READS_AT_ONCE : REMOTE.readLeft) + (now - (REMOTE.readAt || now)) * READS_A_SECOND / 1000); REMOTE.readAt = now;
    /* Presses come first, but not for ever: after READ_WAIT_MOST of waiting for them, one read goes out all the same (the open item
       first, then the rows in sight, then the rest), so steady quick pressing never leaves the list empty. One read can't use up the allowance. */
    let press = (REMOTE.pressedAt || 0) + READ_AFTER_PRESS - now;
    if (press > 0) { REMOTE.readHeld = REMOTE.readHeld || now; press = Math.min(press, REMOTE.readHeld + READ_WAIT_MOST - now); } else REMOTE.readHeld = 0;
    const wait = Math.max(REMOTE.readLeft >= 1 ? 0 : (1 - REMOTE.readLeft) * 1000 / READS_A_SECOND, press);
    if (wait > 0) { clearTimeout(REMOTE.pumpSoon); REMOTE.pumpSoon = setTimeout(remotePump, wait + 5); return; }
    REMOTE.readHeld = 0;
    const job = REMOTE.queue.splice(remoteReadNext(), 1)[0], so = byId(DOC.songs, job.id); if (!so || so.loaded) continue;
    REMOTE.readLeft -= 1;
    REMOTE.loading.add(so.id); REMOTE.maxLoading = Math.max(REMOTE.maxLoading || 0, REMOTE.loading.size);
    const place = so.item, listed = REMOTE.listed, args = so.item ? ['slides', 'item', so.item] : so.appId ? ['slides', so.appId] : ['slides', so.num];
    remoteSend(args, true).then(r => {
      REMOTE.loading.delete(job.id);
      if (r.ok && Array.isArray(r.data)) {
        if (place && listed !== REMOTE.listed) { REMOTE.queue.push(job); return remotePump(); }      // one no longer in the playlist is let go there
        const now = byId(DOC.songs, job.id), read = r.data.map(x => wordsSlideFrom(x)), as = !!now && sameSlides(now.slides, read, now.passage), slides = as ? now.slides : read; REMOTE.slides.set(job.id, { slides, item: place, at: Date.now() });
        if (now) { now.slides = slides; now.loaded = true; }
        const was = JSON.stringify(state.live); deckCache = null; remoteLive();
        if (!as || JSON.stringify(state.live) !== was) render(); else if (state.mode === 'show' && state.src.type === 'lib') renderShowLeft();      // the slides that stand there already: nothing is drawn anew
      } else if (r.code === 'rate_limited' && REMOTE.on) setTimeout(() => remoteAgain(job), READ_REFUSED);      // refused for the rate: not a try lost
      else if (job.tries < 3 && REMOTE.on) setTimeout(() => remoteAgain({ ...job, tries: job.tries + 1 }), 800 * (job.tries + 1));
      remotePump();
    });
  }
}

/* ───────── the show's controls, sent to the app ───────── */
function remoteWrap(name, fn) { const orig = window[name]; window[name] = function (...a) { return REMOTE.on ? fn(orig, ...a) : orig(...a); }; }
function remoteWrapA(name, fn) { const orig = A[name]; if (!orig) return; A[name] = function (...a) { return REMOTE.on ? fn(orig, ...a) : orig(...a); }; }
const frontPl = () => DOC.playlists.find(p => p.front) || DOC.playlists[0];
// An item of the playlist in front, whatever the page lists: with All Songs or a library listed too, Next is aimed at the
// page's open item, never left to be the computer's.
const aimOf = key => { const it = ((frontPl() || {}).items || []).find(i => i.id === key); if (!it) return null;
  return it.uid ? ['--aim', it.uid] : it.num ? ['--aim', it.num, '--rev', REMOTE.parts.playlist ? REMOTE.parts.playlist.rev : ''] : null; };
// `read`: the slide meant, when its song may be being read again
remoteWrap('go', (orig, key, q, s, read) => {
  const d = deckByKey(key); if (!d || !d.slides) return;
  if (q == null) q = d.seq.indexOf(s);
  const aim = aimOf(key), none = (!d.song || d.song.loaded) && !d.slides.length;      // a presentation with no slides: no slide to name, and the app puts nothing on screen
  // The slide read here is named by its id: another may have its number at the computer by now, and the app shows this one or says it has gone
  const at = q >= 0 ? d.seq[q] : s, x = d.slides[at], id = slideId(d, x || read);
  if (!none && !id && (!x || (d.song && !d.song.loaded))) return;      // being read again, the number it had says nothing
  const n = none ? [] : [id ? '#' + id : at + 1];
  state.cue = null;
  // the tapped slide's item is open at once, so a Next pressed before the app answers is aimed at it (see remoteOpen)
  // A passage's slides are counted as this page last read them: split another way since, the number would be another verse's
  if (aim) { const was = [state.openItem, REMOTE.lined]; state.openItem = key; remoteOpen('opened');
    return remoteSend(['go', aim[0], aim[1], ...n, ...aim.slice(2)], false, undefined, undefined, d.song && d.song.passage && REMOTE.parts.passages ? ['passages'] : null).then(r => { if (!r.ok && state.openItem === key) { [state.openItem, REMOTE.lined] = was; remoteOpen(''); render(); } return r; }); }      // not put up: what was open before the tap is open again
  if (d.song && (d.song.appId || d.song.num)) { remoteOpen('shown'); return remoteSend(['go', d.song.appId || d.song.num, ...n]).then(r => { if (!r.ok) remoteOpen(''); return r; }); }      // not put up: Next is aimed as before
  refuse('That can’t be put on screen from here yet.');
});
remoteWrap('step', (orig, dir, at = Date.now(), waited = false) => {
  // On the Bible page a press goes on in what is on screen, or starts nothing: with nothing there it would be the Service's open item,
  // which isn't seen there. Asked again when a press that waited is let go; and since a clear may not have reached this page yet, the app
  // is told as well (--going-on), and refuses the press unless a slide is on screen when it comes. waited: pressed there and let go now, maybe after a change to Service.
  const four = phLinesHere(), here = phBHere(), bible = here || waited;      // the view of four places too: on its Bible place with nothing on screen Next starts nothing, for the Service's open item isn't seen there
  if (bible && !state.on && !REMOTE.stepping) return here && dir > 0 && !four ? refuse(phBHeld()) : undefined;
  const marked = cueHere(); followMarks(); 
  if (!bible && !state.on && (dir > 0 ? Date.now() < enterFrom : marked && !cueHere())) return render();      // the marked slide has gone just now, or is on its way up: Next waits as Enter does
  if (!bible && cueHere() && !state.on) { if (dir < 0) return moveCue(-1, true);
    // Next puts the marked slide up. When the app says it has gone, that is all this press does: nothing else goes up later, past a Clear maybe; the next press is a plain Next
    const c = state.cue, sent = goMarked(c.deck, c.q, c.s, c.read);
    if (!sent && beingRead(c.deck)) return;      // no id to name it by until it is read (a passage's): the mark stays, and a plain Next would start the item from its first slide
    state.cue = null;
    if (sent) return sent; }
  if (Date.now() - REMOTE.lastStep < 90) return;      // a held key repeats faster than the server takes messages
  // A press waits until what the one before did is on this page: sent sooner, it would be aimed at the item on screen before
  // it (at a song's end, the song Continuous has just left) and start that one again. One press waits, the last one; anything else pressed or opened after it drops it, so it can't move
  // past a slide tapped since, or put words up after a Clear.
  if (REMOTE.stepping) { if (REMOTE.overdue.size) return refuse(NO_ANSWER_SAID); REMOTE.stepAgain = dir; REMOTE.stepAgainAt = at; REMOTE.stepAgainBible = bible || (four && phBOpen()); return; }
  REMOTE.lastStep = Date.now();
  const aim = REMOTE.away ? null : aimOf(state.openItem), settle = remoteHold();
  remoteSend([dir > 0 ? 'next' : 'previous', ...(aim || []), ...(bible ? ['--going-on'] : [])], bible ? 'change' : false, at).then(r => {
    if (bible) { const says = r.code === 'refused_here' ? OLDER_APP : remoteSays(r); if (says) refuse(says); }      // an app that doesn't know the word: never a bare Next in its place
    settle(r); });
});
const OLDER_APP = 'SoftPresenter is older than this page. Load the page again.';
// What is on its way to the screens holds the Next pressed behind it, until the function given back is called with the app's
// answer. drop: nothing went up, so the Next that waited isn't sent either. over: called once it holds nothing any more, before that Next is sent.
function remoteHold(over = () => {}) {
  const up = remoteUp();
  const done = () => { if (REMOTE.stepping !== done) return; REMOTE.stepping = REMOTE.stepped = null; const again = REMOTE.stepAgain; REMOTE.stepAgain = 0; over(); if (again && Date.now() - REMOTE.stepAgainAt > LATE) refuse(NO_ANSWER_SAID); else if (again) { REMOTE.lastStep = 0; step(again, REMOTE.stepAgainAt, REMOTE.stepAgainBible); } };      // one that waited too long is too late here as well
  REMOTE.stepping = done; REMOTE.stepped = null;
  return (r, drop) => { if (REMOTE.stepping !== done) return;
    if (drop) REMOTE.stepAgain = 0;
    if (!r.ok || (r.data && r.data.at_end) || remoteUp() !== up) return done();      // nothing moved, or its change came before its answer
    REMOTE.stepped = () => { if (remoteUp() !== up) done(); }; setTimeout(done, 500); };      // its change comes right after its answer (remoteApply): one that moves what is on screen, not any change of the live part; if none does, nothing it did shows
}
// What the audience sees of the slides and pictures, as far as a step can change it
const remoteUp = () => { const P = REMOTE.parts, L = P.live || {}, on = L.live || {}, M = P.media || {}; return JSON.stringify([L.live_item, on.id, on.song, on.slide, L.build, (M.showing || {}).id, (M.media_playlist || {}).id, (M.announcements || {}).item]); };
remoteWrap('clear', (orig, layer) => { remoteSend(['clear', layer || 'all']); if (layer === 'messages' && state.stageMsg) remoteSend(['stage', 'message', 'clear']); });      // the stage's message has its own command (the app session, 15 December)
// Hide the Words and Show Again are the app's to carry out: what is hidden, and what a clear took off, only it knows. The page's
// picture changes when the app says the words are hidden (remoteLive), and stays as it is when it says no (its why is shown, as for any press).
const WORDS_KEYS = { hideWords: 'hide', showAgain: 'show' };
A.showAll = () => remoteSend(['show-all']);
remoteWrap('runKeyAction', (orig, does, e) => { const word = WORDS_KEYS[does]; if (!word) return orig(does, e); if (e) e.preventDefault(); remoteSend(['words', word]); return true; });
// A media item is named to the app by its own id where the app takes one (its bin part says by_id), never by its place in the
// bin: with tiles dragged to new places a number can be a second stale, and a tap would show a different picture (the app's
// media-updates review, 28 November). An older app, which knows only numbers and names, gets those.
remoteWrap('showMedia', (orig, id) => { const m = mediaById(id); if (m) remoteSend(['media', 'show', REMOTE.mediaById ? m.id : m.num || m.name]); });
remoteWrap('playMediaPlaylist', (orig, id) => { const mp = byId(DOC.mediaPlaylists, id); if (mp) remoteSend(['media-playlist', 'play', mp.id]); });      // by its id: two may have one name; the app picks the layer by its tick
// The announcements layer: a presentation, or a picture or video, by its own id
remoteWrap('playAnnSong', (orig, id) => { const s = songById(id), n = s && (s.appId || s.num); if (n) remoteSend(['announce', n]); });
remoteWrap('playAnnMedia', (orig, id) => { const m = mediaById(id); if (m) remoteSend(['announce', 'media', REMOTE.mediaById ? m.id : m.num || m.name]); });
remoteWrap('announceFrom', (orig, list, id) => remoteSend(['announce', 'media-playlist', list, '--from', id]));      // only an app that sends the tick (`announce`) is asked this: it knows --from
remoteWrap('versionKeep', (orig, keep) => remoteSend(['version', 'keep', keep ? 'on' : 'off']));
remoteWrap('versionUse', (orig, id, keep) => remoteSend(id ? ['version', 'use', versionName(id), ...(keep ? ['--keep'] : [])] : ['version', 'off']));
// A change is refused, and what the page would have said after it ("Added 2 songs…") is not said: in the same turn a
// notice is dropped.
remoteWrap('mutate', () => { refuse(AT_THE_COMPUTER); REMOTE.refusedNow = true; queueMicrotask(() => { REMOTE.refusedNow = false; }); });
remoteWrap('toast', (orig, ...a) => { if (!REMOTE.refusedNow) return orig(...a); });
// A sheet that could only end in that sentence says it at once, instead of asking for a name first (14 December: the app's
// test found the import sheet; these are its kin). None of them leads to anything the app is sent. The page's own
// question, signing out, asks through the real one.
// One whose answer the app is sent says so itself (APP_KEEPS, its last argument).
const remoteConfirm = confirmDo, remoteAsk = ask, appKeeps = a => !!a.length && !!a[a.length - 1] && a[a.length - 1].app === true;
for (const name of ['ask', 'confirmDo']) remoteWrap(name, (orig, ...a) => appKeeps(a) && remoteMay('change') ? orig(...a) : refuse(AT_THE_COMPUTER));
remoteWrap('pickSong', (orig, ...a) => { if (!appKeeps(a) || !remoteMay('change')) return refuse(AT_THE_COMPUTER); if (REMOTE.library) return orig(...a);      // every song of the library, read first if it wasn't yet
  remoteFetchSongs().then(() => REMOTE.library ? orig(...a) : refuse('SoftPresenter said no.')); });
remoteWrap('renameInPlace', () => { refuse(AT_THE_COMPUTER); return true; });      // a name is not opened for typing either (true: it was dealt with, so no sheet is asked for)
remoteWrap('slideOp', () => refuse(AT_THE_COMPUTER));      // a slide's words aren't all here, so it isn't copied from here either
remoteWrap('exportSheet', () => refuse('Exporting is done at the computer for now.'));
remoteWrapA('mode', (orig, [m]) => REASON[m] ? refuse(REASON[m]) : orig([m]));      // Edit isn't on the page yet: a tap says so
// A key that switches something on and off does what it said when the press began. Switched by somebody else since, it would undo that (Audience stays the
// same key under a finger, and a phone's tap lands on whatever key stands there as the finger lifts): then it does nothing (samePress, in main.js).
const SWITCHES = { out: k => state[k], identify: () => state.identify, continuous: () => DOC.settings.continuous,
  audio: k => state.audio[{ play: 'playing', mute: 'muted', through: 'through', shuffle: 'shuffle', loop: 'loop' }[k]],
  video: k => k === 'mute' && typeof state.ndiMuted === 'boolean' ? state.ndiMuted : state.video[{ play: 'playing', mute: 'mute', loop: 'loop' }[k]],
  message: id => state.message === id, prop: id => state.propsOn.includes(id), timer: (what, id) => what === 'run' && (byId(DOC.timers, id) || {}).run };
const isSwitch = a => Object.hasOwn(SWITCHES, a.split(':')[0]);
const switchOn = a => { const [name, args = ''] = a.split(':'); return isSwitch(a) && !!SWITCHES[name](...args.split(',')); };
remoteWrapA('out', (orig, [k]) => remoteSend([k, state[k] ? 'off' : 'on']));
remoteWrapA('identify', () => remoteSend(['identify', state.identify ? 'off' : 'on']));
remoteWrapA('test', (orig, [k]) => remoteSend(['test', k]));
remoteWrapA('timer', (orig, [what, id]) => { const t = byId(DOC.timers, id); if (t) remoteSend(['timer', what === 'run' ? (t.run ? 'stop' : 'start') : 'reset', t.name]); });
// Hide names the message read here: another may be up at the computer by now, and that one stays. (Clear is for whatever is up.)
// Two may have one name, and the app says by name which is up: it is the one marked as showing.
const hideMessage = id => { const first = byId(DOC.messages, id), m = first && (DOC.messages.find(x => x.name === first.name && x.showing) || first); return remoteSend(['message', 'hide', ...(m ? [m.appId || m.name] : [])]); };
remoteWrapA('message', (orig, [id]) => { const m = byId(DOC.messages, id); if (m) { if (state.message === id) hideMessage(id); else remoteSend(['message', 'show', m.name]); } });
remoteWrapA('prop', (orig, [id]) => { const p = byId(DOC.props, id); if (p) remoteSend(['prop', state.propsOn.includes(id) ? 'hide' : 'show', p.name]); });
remoteWrapA('macro', (orig, [id]) => { const m = byId(DOC.macros, id); if (m) remoteSend(['macro', 'run', m.name]); });
const REMOTE_JUMP = { fwd: 10, fwd1: 1, back1: -1, back10: -10 };      // the handle's jumps, kept between the video's points
remoteWrapA('video', (orig, [what]) => { const v = state.video;
  if (what === 'mute' && typeof state.ndiMuted === 'boolean') return remoteSend(['video', 'mute', state.ndiMuted ? 'off' : 'on']);
  remoteSend(what === 'play' ? ['video', v.playing ? 'pause' : 'play'] : what === 'restart' ? ['video', 'restart'] : REMOTE_JUMP[what] ? ['video', 'seek', String(Math.max(v.startsAt ?? 0, Math.min(v.endsAt ?? videoOn()?.length ?? Infinity, v.pos + REMOTE_JUMP[what])))] : what === 'loop' || what === 'mute' ? ['video', what, v[what] ? 'off' : 'on'] : ['video', what]); });
// The video handle's deeper rows: what happens at the end, and its start and end points, are the app's own commands
remoteWrapA('vidEnd', (orig, [e]) => remoteSend(['video', 'end', e]));
remoteWrapA('vidMark', (orig, [w]) => w === 'in' ? remoteSend(['video', 'starts-at', 'here']) : w === 'out' ? remoteSend(['video', 'ends-at', 'here']) : remoteSend(['video', 'starts-at', 'reset']).then(() => remoteSend(['video', 'ends-at', 'reset'])));
// The Messages plate's own message: for the stage (the app's `stage message`), or typed for the screens (its quick message)
remoteWrapA('stageMsg', (orig, [what]) => { const f = $('stageMsg'), text = f ? f.value.trim() : ''; if (what !== 'show') { state.stageDraft = state.stageSent = ''; return remoteSend(['stage', 'message', 'clear']); } if (!text) return refuse('Type the message first.'); state.stageDraft = text; remoteSend(['stage', 'message', text]).then(r => { if (r.ok) msgTaken('stage', text); }); });
remoteWrapA('messageQuick', (orig, [what]) => { const f = $('quickMsg'), text = f ? f.value.trim() : ''; if (what !== 'show') { state.quickDraft = state.quickSent = ''; return hideMessage(state.message); } if (!text) return refuse('Type the message first.'); state.quickDraft = text; remoteSend(['message', 'show', '--text', text]).then(r => { if (r.ok) msgTaken('quick', text); }); });
// Video inputs (16 December): Add Video Input opens the window with the app's own sources, and a click adds one, as the window's
// chooser does (`media input add ID`). A tile's input is changed at the computer (that is a change, refused as one), and NDI is
// installed there.
remoteWrapA('addInput', orig => { orig(); remoteLookForInputs(); });
// A media tile's Delete… (16 December): the app takes the item out of the bin, and a file sent from a page with it; the
// owner: "yes it should be able to remove and add media", the room's phone too. The app asks first, once, in its own words: what
// still uses it, and whether its file goes too (23 December). It refuses what is on the screens, without a question.
const remoteDeleteMedia = m => remoteChangeSaid(['media', 'delete', REMOTE.mediaById ? m.id : m.num || m.name]);
remoteWrapA('inputPick', (orig, [id]) => { if (state.sheet && state.sheet.inputFor) return orig([id]); closeSheet(); if (okId(id)) remoteSend(['media', 'input', 'add', id]); });
remoteWrapA('ndiIn', () => refuse(REASON.settings));
// What makes or changes things opens nothing here: it says at once where it is done (a form filled in vain helps nobody).
for (const name of ['transSheet', 'messageEdit', 'timerEdit', 'propNew', 'macroNew', 'importSheet', 'macroStepDel', 'macroAtStart']) remoteWrapA(name, () => refuse(REASON.edit));
/* ───────── the menus ───────── */
// A menu here holds what the app takes from a page like this one, and nothing else. Its lines say so where they are written
// (`app`, see openMenu). A heading, a rule or a line that leads to more goes when nothing is left under it.
const remoteMay = who => who === 'show' || (!!who && pageRole() !== 'buttons' && (pageRole() !== 'room' || (who !== 'password' && (who !== 'box' || atBox()))));
function remoteLines(items) {
  const kept = [], out = [];
  for (const it of items) { if (!it) continue;
    if (it.sep || it.head || (it.app && remoteMay(it.app))) kept.push(it);
    else if (!it.app && it.sub) { const sub = remoteLines(it.sub); if (sub.length) kept.push({ ...it, sub }); } }
  kept.forEach((it, n) => { const next = kept[n + 1], bare = !next || next.sep || next.head;
    if (it.head ? !bare : it.sep ? out.length && !out[out.length - 1].sep : true) out.push(it); });
  while (out.length && out[out.length - 1].sep) out.pop();
  return out;
}
// The things that have a menu here (their ⋯ shows). Of the others every line is done at the computer.
const remoteHasMenu = kind => kind === 'media' || (kind === 'importMenu' ? atBox() : ['song', 'item', 'pl', 'addItem'].includes(kind) && pageRole() !== 'buttons');
// (wrapped when the page starts as a remote: some are defined after this file)
function remoteMenus() { if (remoteMenus.done) return; remoteMenus.done = true;
  for (const kind of ['song', 'item', 'slide', 'pl', 'lib', 'addItem', 'media', 'mediaSrc', 'transAll', 'version', 'importMenu', 'track', 'audioPl', 'message', 'prop', 'timer', 'macro']) {
    const orig = M[kind]; M[kind] = args => REMOTE.on ? remoteLines(orig(args)) : orig(args); } }
/* ───────── the playlists ───────── */
// What show.js does to a playlist is a command of the app's here. An item goes by its own id, so it is that item wherever it has
// been moved to; a playlist by its name, or by its number and the order it was read in when the name wouldn't do (two share it, it is a number, or it
// is the app's own name for it, shown in the app's language); a place is counted in
// the playlist as this page shows it, and the app refuses it when that has changed.
const undoAt = () => atBox() ? '' : html` <span>Undo at the computer puts this back.</span>`;      // at a Room box nobody sits at the computer
const remoteItem = id => { const it = byId((frontPl() || {}).items || [], id); return it ? it.uid || String(it.num) : /^ru/.test(id) ? id.slice(2) : ''; };
const remoteItems = ids => ids.length === 1 ? [remoteItem(ids[0])] : ids.map(remoteItem).map(x => /^\d{1,5}$/.test(x) ? x : '#' + x);
const remoteList = id => { const now = byId(DOC.playlists, id), p = now || (REMOTE.lists || {})[id] || { name: '' };
  const byNumber = !now || p.labelled || /^#?\d+$/.test(p.name.trim()) || hasTwin(p);      // gone since: by its number in the order of then, which the app refuses, so another of its name is never meant
  return byNumber && Number.isSafeInteger(p.num) && okId(p.orderRev) ? { name: String(p.num), rev: ['--rev', p.orderRev] } : { name: p.name, rev: [] }; };
// A song's page id ends in the library's rev, so its slides are read again when that changes. One chosen before the change, in a picker
// or for a name sheet that was open, is still that song.
const songBase = id => (/^(sg|is)[0-9a-f-]{36}r/.exec(id) || [''])[0], remoteSong = id => songById(id) || DOC.songs.find(s => songBase(id) && songBase(s.id) === songBase(id));
const remoteSongIds = songs => songs.map(remoteSong).map(s => s && (s.appId || s.num)).filter(Boolean).map(String);
const noSong = songs => refuse(songs.every(remoteSong) ? AT_THE_COMPUTER : CHANGED_SINCE);      // why there is nothing to send: a song the app can't be told of, or one that has gone
// A sheet that asked for a name stays, with what was typed, until the app has taken it (false: see ask).
const remoteFromSheet = change => { const sheet = state.sheet; change.then(r => { if (r.ok && sheet && state.sheet === sheet) closeSheet(); }); return false; };
remoteWrap('playlistNew', (orig, name) => remoteFromSheet(remoteChange(['playlist', 'new', name])));      // it isn't opened: that would put it in front at the computer too
remoteWrap('playlistRename', (orig, id, name) => { const p = byId(DOC.playlists, id), l = remoteList(id); if (p && p.name === name) return; return remoteFromSheet(remoteChange(['playlist', 'rename', l.name, 'to', name, ...l.rev], ['playlists'])); });
remoteWrap('playlistDelete', (orig, id) => { const p = byId(DOC.playlists, id), seen = remoteSeen(['playlists']); if (!p) return refuse(CHANGED_SINCE); if (!remoteMay('password')) return refuse(AT_THE_COMPUTER);
  const items = Number.isInteger(p.count) ? p.count : p.items.length;
  remoteConfirm(`Delete “${p.name}”?`, html`${hasTwin(p) ? html`<span>${`Another playlist has the same name. This one is number ${p.num} in the list; items in it: ${items}.`}</span> ` : ''}<span>Its songs stay in the library.</span>${p.front ? html` <span>It is open now, so another playlist opens in its place.</span>` : ''}${undoAt()}`, 'Delete', () => { const now = byId(DOC.playlists, id), l = remoteList(id); remoteChange(['playlist', 'delete', l.name, ...l.rev], now && now.rev === p.rev ? ['playlists'] : seen); }); });      // changed while it was asked: refused, and looked at again
async function remoteSongsInto(name, songs) { const said = []; let r = { ok: true };
  for (const song of songs) { const l = name(); r = await remoteChange(['playlist', 'add', song, 'to', l.name, ...l.rev], ['playlists'], true, song === songs[0]); if (!r.ok) break; if (r.text) said.push(r.text); }
  if (said.length) toast(said.join(' ')); return r; }
remoteWrap('songsInto', (orig, id, songs) => { const ids = remoteSongIds(songs); if (!ids.length) return noSong(songs); remoteSongsInto(() => remoteList(id), ids); });
remoteWrap('playlistNewWith', (orig, name, songs) => { const ids = remoteSongIds(songs); if (!ids.length) return noSong(songs);
  return remoteFromSheet(remoteChange(['playlist', 'new', name]).then(r => { if (r.ok) remoteSongsInto(() => { const p = DOC.playlists.find(x => x.name === name); return p ? remoteList(p.id) : { name, rev: [] }; }, ids); return r; })); });
// Into the playlist in front, at its place; or, when another has been put in front while a sheet was open, at the end of the one meant
remoteWrap('addItem', (orig, it, into = (playlist() || {}).id, at) => {
  const f = frontPl() || {}, front = f.id === into, l = remoteList(into), where = front ? ['at', String((at == null ? afterOpen(f) : at) + 1)] : [], mp = it.mp && byId(DOC.mediaPlaylists, it.mp), m = it.media && mediaById(it.media);
  const what = it.kind === 'song' ? ['add', ...remoteSongIds([it.song])] : it.kind === 'media' ? ['media', m && (REMOTE.mediaById ? m.id : String(m.num || m.name))] : it.kind === 'mediaPlaylist' ? ['media-playlist', mp && mp.id] : ['header', 'placeholder'].includes(it.kind) ? [it.kind, it.name] : [];
  if (!what[1]) return it.kind === 'song' ? noSong([it.song]) : refuse(AT_THE_COMPUTER);
  return remoteFromSheet(remoteChange(['playlist', ...what, ...where, ...(front ? [] : [it.kind === 'song' ? 'to' : 'in', l.name, ...l.rev])], [front ? 'playlist' : 'playlists'])); });
remoteWrap('moveItems', (orig, ids, to) => { remoteChange(['playlist', 'move', ...remoteItems(ids), 'to', String(to + 1)], ['playlist']); });
remoteWrap('fillItem', (orig, id, { song, media }) => { const m = media && mediaById(media), what = media ? ['media', m && (REMOTE.mediaById ? m.id : String(m.num || m.name))] : remoteSongIds([song]);
  if (!what[what.length - 1]) return media ? refuse(AT_THE_COMPUTER) : noSong([song]); remoteChange(['playlist', 'fill', remoteItem(id), 'with', ...what], ['playlist']); });
// The computer takes items out at once, since its Undo is at hand; here it is asked
remoteWrap('removeItems', (orig, ids) => { if (!remoteMay('change')) return refuse(AT_THE_COMPUTER);
  const rev = playlist().rev, seen = remoteSeen(['playlist']), gone = playlist().items.filter(i => ids.includes(i.id)), named = gone.map(i => (decks().find(d => d.key === i.id) || {}).title || i.name || ''); if (!gone.length) return;
  remoteConfirm('Remove from Playlist', html`<span class="rm-content">${named.join(', ')}</span>${undoAt()}`, 'Remove', () => { remoteChange(['playlist', 'remove', ...remoteItems(gone.map(i => i.id))], (frontPl() || {}).rev === rev ? ['playlist'] : seen); }); });
// Only what these take can be dropped: items and songs, pictures and videos, in the playlists
remoteWrap('dropFor', (orig, ...a) => { const t = orig(...a); if (!t || t.what === 'stay' || !remoteMay('change')) return null;
  return ['moveItem', 'mediaAfterItem', 'mediaInSlot'].includes(t.what) || (t.what === 'songTo' && t.type === 'pl') || (['findToItem', 'findInSlot'].includes(t.what) && dragging.args[0] === 'song') ? t : null; });
/* What a Room box takes from its phone, and from a page signed in with its password, though nobody is at its computer to do it: how loud
   videos play, a song's theme, transition and loop, a new song and a new audio playlist. The app says which it is (you.room_box) and
   decides; at an ordinary computer each still says where it is done. */
const atBox = () => REMOTE.on && !!REMOTE.you && REMOTE.you.room_box === true && pageRole() !== 'buttons';
// How loud videos play is in the state only while one plays, so it is asked for as the page connects
function remoteLevel() { if (atBox()) remoteSend(['video', 'level'], true).then(r => { const v = r.ok && r.data && r.data.level; if (typeof v === 'number') { DOC.settings.sound.video.level = v; renderRight(); } }); }
// The app's themes, by id and name; null, with why, when it doesn't say
const remoteThemes = () => remoteSend(['themes', '--ids'], true).then(r => { if (!r.ok) { refuse(r.text || 'SoftPresenter said no.'); return null; }
  return ((r.data && r.data.themes) || []).filter(t => t && okId(t.id) && t.name).map(t => ({ id: t.id, name: String(t.name) })); });
// A song's theme, transition and loop aren't in the state: the menu opens at once with the three grey, and they are ticked as the app answers
remoteWrap('songLook', (orig, s) => {
  const id = s.appId || (s.passage ? null : s.num); if (!atBox() || !id) return orig(s);
  const theme = { t: 'Theme', app: 'change', dim: true, sub: [] }, trans = { t: 'Transition', app: 'change', dim: true, sub: [] }, loop = { t: 'Loop to First Slide', app: 'change', dim: true }, set = (...a) => remoteChange(['song', a[0], id, ...a.slice(1)]);
  remoteSend(['song', 'info', id], true).then(async r => {
    if (!r.ok || !r.data) return refuse(r.text || 'SoftPresenter said no.');
    const themes = await remoteThemes(), d = r.data, plain = k => String(k).replace(/[\s_]/g, '').toLowerCase(), was = d.transition; if (!themes) return;
    theme.sub = [{ t: 'The songs theme', on: !themes.some(t => t.name === d.theme) && d.theme !== 'Blank', f: () => set('theme', 'main') }, ...themes.map(t => ({ t: t.name, on: t.name === d.theme, f: () => set('theme', t.id) }))];
    // The seconds it has are kept when another kind is chosen, and the app keeps its direction
    const secs = was && was.seconds > 0 ? Math.round(was.seconds * 100) / 100 : .7;
    trans.sub = transitionSub(was && { kind: TRANSITIONS.find(k => plain(k) === plain(was.kind)) }, v => v ? set('transition', ...v.kind.toLowerCase().split(' '), String(v.kind === 'Cut' ? 0 : secs)) : set('transition', 'none'));
    trans.sub[0].t = 'Usual';      // which one that is, this page isn't told
    loop.on = !!d.loops; loop.f = () => set('loop', d.loops ? 'off' : 'on');
    theme.dim = trans.dim = loop.dim = false;
    if (state.menu && state.menu.stack.some(list => list.includes(loop))) renderMenu();
  });
  return [theme, trans, loop];
});
// New Song and New Slides: the sheet with the app's themes. It stays open, with what was typed, until the app has made the song.
remoteWrapA('newSong', orig => { if (!atBox()) return refuse(REASON.edit); const into = { ...state.src }; remoteThemes().then(themes => { if (themes) { REMOTE.themes = themes; REMOTE.newInto = into; orig([]); } }); });      // into the list that is open as the key is pressed, whatever is in front by the time it is made
remoteWrap('newSongMake', (orig, a) => {
  const src = REMOTE.newInto || state.src, pl = src.type === 'pl' ? byId(DOC.playlists, src.id) : null, lib = src.type === 'lib' && src.id !== 'all' ? byId(DOC.libraries, src.id) : null, has = a.words.trim();
  if (src.id !== 'all' && !pl && !lib) { refuse(CHANGED_SINCE); return false; }      // that list has gone
  const at = pl && pl.front ? pl.items.findIndex(i => i.id === state.openItem) : -1, create = $('npCreate'); if (create) create.disabled = true;
  remoteChangeSaid(['song', 'new', a.title, ...(a.start === 'blank' ? ['--blank'] : has ? ['--words', a.words] : []), ...(a.theme ? ['--theme', a.theme] : []),
    ...(pl ? ['--playlist', remoteList(pl.id).name, ...(at < 0 ? [] : ['at', String(at + 2)])] : [])], pl ? ['playlist', 'playlists'] : null).then(async r => {      // right after the open item, as at the computer
    const open = $('npCreate') === create; if (!r.ok) { if (open && create) create.disabled = false; return; }
    if (open) closeSheet();
    const id = r.data && r.data.id; if (!okId(id)) return;
    if (has && (a.author || a.ccli)) await remoteChange(['song', 'info', id, ...(a.author ? ['author=' + a.author] : []), ...(a.ccli ? ['ccli=' + a.ccli] : [])]);
    if (lib) await remoteChange(['library', 'add', id, 'to', lib.name]);
  });
  return false;
});
// A new audio playlist, by its name. Which one the page's list shows is still chosen at the computer.
remoteWrapA('audioNew', () => { if (!atBox()) return refuse(REASON.edit);
  remoteSend(['audio', 'playlists'], true).then(r => { if (!r.ok) return refuse(r.text || 'SoftPresenter said no.');
    const have = (Array.isArray(r.data) ? r.data : []).map(n => ({ name: String(n).replace(/ \(\d+ tracks\)$/, '') }));
    remoteAsk('New audio playlist', 'Name', freshName(have, 'Playlist'), name => { remoteChangeSaid(['audio', 'playlist', 'new', name]); }); }); });
// The backdrop is set at the computer (the app keeps its command from pages: it can name a file on the computer), and a folder is imported there
for (const name of ['bdSet', 'bdClear', 'bdChoose', 'bdFile', 'bdFit', 'bdKeep']) remoteWrapA(name, () => refuse('The backdrop is set at the computer for now: Settings › Screens.'));
remoteWrapA('importFolder', () => refuse('Importing a folder of songs is done at the computer for now.'));
// Nothing is imported from here yet, and no file chooser opens to say otherwise (the app's test, 14 December: Song Files… said a song came in)
for (const name of ['importDo', 'importPres', 'npFiles']) remoteWrapA(name, (orig, [what]) => { closeSheet(); refuse(what === 'folder' ? 'Importing a folder of songs is done at the computer for now.' : REASON.edit); });
remoteWrapA('freeSongbooks', () => refuse('Free songbooks are added at the computer for now.'));
// Pictures and videos from this device (16 December): Add Media opens its own picker (a phone's photos and files). Each file
// chosen is asked about first (its name, size and first bytes, POST /api/media/upload?check), so a refusal is said in the app's
// words before a large file is sent; then it is sent as it is, one file after another (the next goes while the app still reads
// the one before: 409 says the app is only now putting that one away), with a tile in the strip saying how much has gone, until the app's own tile comes in its place. The app checks everything again as the file comes.
remoteWrapA('addMedia', () => pickFiles('image/*,video/*', remoteUpload));
let uploadSeq = 0;
function remoteUploadTiles() { return typeof REMOTE === 'object' && REMOTE.on ? REMOTE.uploads.map(u => html`<button class="clip" disabled title="${u.name}" aria-label="${u.name} ${u.pct}%"><div class="pic" style="background:#151515"><span class="vlen">${u.pct}%</span></div><div class="nm">${u.name}</div></button>`) : []; }
async function remoteUpload(files) {
  const wait = ms => new Promise(go => setTimeout(() => go(true), ms));
  for (const f of files) {
    let head;
    try { head = new Uint8Array(await f.slice(0, 64).arrayBuffer()); } catch { refuse('SoftPresenter said no.'); continue; }
    while (REMOTE.uploads.length > 2) await wait(200);      // three on their way at most, so the page's other requests have connections left
    let asked;
    do { asked = await remoteUploadPost('/api/media/upload?check', f, head, { 'X-SP-Size': String(f.size) }); } while (asked.status === 409 && REMOTE.uploads.length && await wait(300));
    if (!asked.ok) { refuse(asked.text || 'SoftPresenter said no.'); continue; }
    await new Promise(gone => remoteUploadPost('/api/media/upload', f, f, {}, gone).then(sent => { gone(); if (sent.ok) toast(sent.text); else refuse(sent.text || 'SoftPresenter said no.'); }));
  }
}
// One POST, as XMLHttpRequest sends it (it says how much of a file has gone, and `gone` is called once all of it has); the app's JSON answer, or why there is none.
function remoteUploadPost(path, f, body, more = {}, gone) {
  return new Promise(resolve => {
    const whole = body === f, u = whole ? { id: ++uploadSeq, name: f.name, pct: 0 } : null;
    const done = r => { if (u) { REMOTE.uploads.splice(REMOTE.uploads.indexOf(u), 1); render(); } resolve(r); };
    const x = new XMLHttpRequest(); x.open('POST', path);
    x.setRequestHeader('Content-Type', 'application/octet-stream'); x.setRequestHeader('X-SP-Name', encodeURIComponent(f.name));
    for (const [k, v] of Object.entries(more)) x.setRequestHeader(k, v);
    if (u) { REMOTE.uploads.push(u); render(); x.upload.onprogress = e => { const pct = Math.min(99, Math.floor(100 * e.loaded / Math.max(1, e.total || f.size))); if (pct !== u.pct) { u.pct = pct; render(); } }; if (gone) x.upload.onload = () => gone(); }
    x.onload = () => { let r = null; try { r = JSON.parse(x.responseText); } catch { r = null; } done(r && typeof r === 'object' ? { ...r, status: x.status } : { ok: false, text: 'SoftPresenter said no.' }); };
    x.onerror = x.onabort = x.ontimeout = () => done({ ok: false, text: 'Not connected to SoftPresenter.' });
    x.send(body);
  });
}
remoteWrapA('sampleBackgrounds', () => refuse('The sample backgrounds are added at the computer for now: the media bin’s list, Add the Sample Backgrounds.'));
// A message shown once: the app keeps it as "Quick message"
remoteWrapA('continuous', () => remoteSend(['continuous', DOC.settings.continuous ? 'off' : 'on']));
remoteWrapA('notesOpen', orig => { const closing = state.notesOpen; orig([]); if (closing) remoteSend(['notices', 'seen'], true); });
remoteWrapA('notesClear', () => remoteSend(['notices', 'clear']));
remoteWrapA('undo', () => refuse('Undo for changes made from here comes with the next step. Use Undo at the computer.'));
remoteWrapA('redo', () => refuse('Undo for changes made from here comes with the next step. Use Undo at the computer.'));
// Opening an item here lines it up, unless it is the one on screen (remoteOpen); a ⌘- or Shift-click only picks it
remoteWrapA('openItem', (orig, a, el, ev) => { orig(a, el, ev); if (!(ev && (ev.metaKey || ev.ctrlKey || ev.shiftKey))) remoteOpen('opened'); });
// another playlist: the app runs from the one in front, so choosing one here puts it in front there too
remoteWrapA('src', (orig, [type, id]) => { if (type === 'lib' && id === 'all') { orig([type, id]); if (!REMOTE.library) remoteFetchSongs(); return; }
  if (type === 'lib') { const l = byId(DOC.libraries, id); if (!l) return; orig([type, id]); if (!REMOTE.libs[l.name]) remoteFetchLibrary(l.name); return; }
  const p = byId(DOC.playlists, id); if (!p) return orig([type, id]);
  if (p.front) { const open = state.openItem; orig([type, id]); state.openItem = open; remoteOpen(); return render(); }      // back to the playlist in front from All Songs or a library: its open item is the one it had, not its first song
  const args = Number.isSafeInteger(p.num) && okId(p.orderRev) ? [String(p.num), '--rev', p.orderRev] : [p.name];
  remoteSend(['playlist', 'open', ...args]); });
remoteWrap('render', orig => {
  if (state.mode !== 'show' && state.mode !== 'bible') { const why = REASON[state.mode] || REASON[state.mode === 'themes' ? 'edit' : 'settings']; state.mode = 'show'; state.sels = []; setTimeout(() => refuse(why), 0); }
  orig(); remoteLoadVisible();
});
// Each mode not yet open to a page says why, where it is chosen.
function remoteBand() {
  // Without the app the page says so in words, and what it last knew goes grey: nothing here is live until the app answers
  // again (the app's test, 14 December: for 16 s the page kept "on screen" and the lit Audience and Stage keys)
  const away = REMOTE.status === 'lost' || REMOTE.status === 'stopped' || REMOTE.overdue.size > 0; let band = $('rmAway');
  if (!band) { band = document.createElement('div'); band.id = 'rmAway'; band.setAttribute('role', 'status'); const say = document.createElement('span'), again = document.createElement('button'); again.className = 'btn sm'; again.dataset.a = 'remoteAgain'; again.textContent = 'Connect Again'; band.append(document.createElement('i'), say, again); document.body.append(band); }
  // A room phone whose room the main computer has taken only watches: said while it is so, in the words its presses are refused in
  const led = REMOTE.status === 'on' && !REMOTE.leaving && remoteRoomPage() && !!((REMOTE.parts.live || {}).room || {}).connected;
  document.body.classList.toggle('rm-away', away); band.hidden = !away && !led; band.lastChild.hidden = REMOTE.status !== 'stopped';
  band.querySelector('span').textContent = REMOTE.status === 'stopped' ? 'Disconnected at the computer.' : REMOTE.status === 'on' ? (away ? NO_ANSWER_SAID : 'The main computer is in control of this room.') : 'Not connected to SoftPresenter. Trying again…';
}
remoteWrap('renderTop', orig => {
  orig();
  const why = { edit: REASON.edit };
  for (const b of document.querySelectorAll('#modes [data-a^="mode:"]')) { const m = b.dataset.a.slice(5); if (why[m]) { b.classList.add('rm-not'); b.title = why[m]; } }
  const gear = $('gear'); if (gear) { gear.classList.add('rm-not'); gear.title = REASON.settings; }
  remoteBand();
  const c = $('connBtn'); if (!c) return;
  c.classList.add('rm'); c.classList.toggle('live', REMOTE.status === 'on'); c.classList.toggle('lost', REMOTE.status === 'lost' || REMOTE.status === 'stopped');
  c.querySelector('span').textContent = { on: 'Connected', connecting: 'Connecting…', lost: 'Reconnecting…', stopped: 'Connect', off: 'Not connected' }[REMOTE.status] || 'Not connected';
  c.title = REMOTE.status === 'on' ? `Running SoftPresenter${REMOTE.you ? ` as ${REMOTE.you.device}` : ''}` : REMOTE.status === 'stopped' ? 'Disconnected at the computer: click to connect again' : 'Waiting for SoftPresenter';
});
A.remoteAgain = () => { if (REMOTE.status !== 'stopped') return; REMOTE.page = null; REMOTE.status = 'connecting'; renderTop(); remoteConnect(); };
M.link = () => REMOTE.on ? [
  { head: REMOTE.you ? REMOTE.you.device : 'This device' },
  REMOTE.status === 'stopped' ? { t: 'Connect Again', f: () => A.remoteAgain() } : null,
  { t: 'Sign Out of This Device…', f: () => remoteConfirm('Sign out of this device?', 'SoftPresenter forgets this device. Signing in again needs the password.', 'Sign Out', () => remoteSignOut()) },
].filter(Boolean) : [];
function remoteSignOut() {
  if (REMOTE.mode === 'fixture') { REMOTE.status = 'off'; return renderTop(); }
  fetch('/api/logout', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{}' }).finally(() => location.replace('/login'));
}
// The preview shows what the app sends: the audience's picture, as a JPEG (until the first comes, the live slide's own
// picture). The stage's and one screen's pictures come with step 2 of the API.
remoteWrap('monitorHTML', orig => {
  if (state.monitor !== 'Audience' || monScreen()) return html`<div class="bg" style="background:#000"></div><div class="off">This picture comes to the remote page with the next step</div>`;
  if (!REMOTE.preview) return orig();
  return html`<img class="rm-preview" src="${REMOTE.preview}" alt="" aria-label="What the audience sees" data-say draggable="false">${state.audience ? '' : html`<div class="off">The audience screens are off</div>`}`;
});
function remotePaintPreview() { if (REMOTE.on) renderMonitor(); }
new ResizeObserver(remoteWatchAsk).observe(document.querySelector('.monitor'));      // hidden, it has no size


// The tabs whose state the page isn't sent yet say so, rather than show anything that isn't the app's.
for (const [tab, what] of [['Stage', 'Choosing the stage layouts'], ['VoxLive', 'VoxLive']]) {
  const orig = TAB[tab];
  TAB[tab] = () => REMOTE.on ? html`<div class="lv-h"><span class="cap">${tab}</span></div><p class="ui-p sub rm-later">${what} comes to the remote page with the next step. Use the computer for now.</p>` : orig();
}

/* ───────── a stand-in for the app's socket, playing its captured samples (the checks, ?remote=fixture) ───────── */
// It replays the app's own clock as captured (each message's `now`), so times are worked out as they would be live.
class FixtureSocket extends EventTarget {
  // It beats like the app (BEAT_EVERY, 15 seconds), so the page's watch, which counts a connection dead after 30 seconds without a
  // beat, doesn't drop it every half minute and connect again (which brought the sample back in English).
  static BEAT = 15000;
  constructor() { super(); this.readyState = 0; this.binaryType = 'blob'; setTimeout(() => { this.readyState = 1; this.dispatchEvent(new Event('open'));
    this.beat = setInterval(() => this.emit(JSON.stringify({ type: 'beat', now: Date.now() })), FixtureSocket.BEAT); }, 0); }
  emit(data) { setTimeout(() => { if (this.readyState === 1) { const e = new MessageEvent('message', { data: typeof data === 'string' ? data : data }); this.dispatchEvent(e); } }, 0); }
  // ?fixture=es plays the same state in Spanish; ?fixture=first (or first-es) the untouched first playlist ("Service", "Culto")
  get mode() { return new URLSearchParams(location.search).get('fixture') || window.SP_FIXTURE || ''; }
  send(text) {
    const m = JSON.parse(text), F = window.REMOTE_FIXTURE, md = this.mode, es = /es$/.test(md), first = /^first/.test(md) && F.firstStart;
    const AU = F.audio || {};
    if (m.type === 'hello') { window.fixtureEmit = key => this.emit(JSON.stringify((first && first[key]) || AU[key] || F[key]));
      if (md === 'audio' && AU.snapshotAudio) { this.emit(JSON.stringify(AU.snapshotAudio)); if (m.preview) this.picture(); return; }      // a test sends a change or an error
      this.emit(JSON.stringify(first ? (es ? first.snapshotSpanish : first.snapshot) : es && F.snapshotSpanish ? F.snapshotSpanish : F.snapshot)); if (m.preview) this.picture(); return; }
    if (m.type === 'beat') return this.emit(JSON.stringify({ type: 'beat', now: Date.now(), id: m.id }));
    if (m.type === 'preview') { if (m.on) this.picture(); return; }
    if (m.type !== 'command') return;
    const a = m.args, reply = r => this.emit(JSON.stringify({ type: 'reply', id: m.id, reply: r }));
    // The app publishes its state right after a command, so a change often reaches the page before the command's reply
    // (dev.31). ?changefirst=1 plays them in that order; the page must behave the same either way, since it draws from
    // changes alone and a reply only answers the question asked.
    const changeFirst = new URLSearchParams(location.search).get('changefirst') === '1';
    if (a[0] === 'audio' && AU.snapshotAudio) { const then = (r, change) => { if (change && changeFirst) this.emit(JSON.stringify(AU[change])); reply(r.reply); if (change && !changeFirst) this.emit(JSON.stringify(AU[change])); };
      if (a.length === 1) return then(AU.replyAudioList);
      if (a[1] === 'loop' && a[2] === 'on') return then(AU.replyLoopOn, 'changeAfterLoopOn');
      if (a[1] === 'seek') return a[2] === '+15' ? then(AU.replySeekPlus15, 'changeAfterSeek') : +a[2] > 40 ? then(AU.replySeekPastEnd) : reply({ ok: true, text: 'Done.' });
      if (a[1] === 'pause') return then(AU.replyPause, 'changeAfterPause');
      return reply({ ok: true, text: 'Done.' }); }
    if (a[0] === 'menu') return reply(es && F.refusedSpanish ? F.refusedSpanish : F.replies.refused);
    if (a[0] === 'settings' && /^language=/.test(String(a[2] || ''))) return reply(F.refusedLanguageFromPage || { ok: false, text: 'The app’s language is chosen at the computer.' });
    if (first && a[0] === 'playlist' && a[1] === 'open' && a[2] === 'Service') return reply(first.refusedOpenServiceSpanish || { ok: false, text: 'No playlist called “Service”.' });
    const more = F.answers && (F.answers[a.join(' ')] || F.answers[a.slice(0, 2).join(' ')]); if (more) return reply(more);      // sample/answers.js
    if (a[0] === 'slides' && a[1] === 'item') return reply(a[2] === '2' ? F.replies.slidesItem2 : { ok: true, text: '', data: [] });
    if (a[0] === 'slides' && a[1] === ((F.replies.songs.data || []).find(x => x.title === 'Harbour Lights') || {}).id) return reply(F.replies.slidesItem2);      // Harbour Lights, by its id
    if (a[0] === 'playlist' && a.length === 1) return reply(F.replies.playlist);
    if (a[0] === 'songs') return reply(F.replies.songs);
    if (a[0] === 'library') return reply({ ok: true, text: '', data: [...F.replies.songs.data.slice(1).map(x => ({ number: x.number, title: x.title, id: x.id, missing: false })), { number: 9, title: 'A song that has gone', id: null, missing: true }] });      // the shape since 787c892
    if (a[0] === 'groups') return reply({ ok: true, text: '', data: [{ key: 'C', group: 'Chorus', names: ['chorus', 'chorus 1'], color: '#cc4eb4' }, { key: 'V', group: 'Verse', names: ['verse'], color: '#4285f4' }] });      // docs/cli.md's own example
    if (a[0] === 'next') { reply({ ok: true, text: 'On screen: Harbour Lights, slide 2 of 2 (Chorus).' }); this.emit(JSON.stringify(F.change)); return; }
    if (a[0] === 'previous') return reply({ ok: true, text: 'That is the first slide of Harbour Lights, and Continuous is off.', data: { at_end: true } });      // an end reached: ok, the why in text (docs/remote-api.md)
    reply({ ok: true, text: 'Done.' });
  }
  picture() { const c = document.createElement('canvas'); c.width = 64; c.height = 36; const g = c.getContext('2d'); g.fillStyle = '#1d2a3a'; g.fillRect(0, 0, 64, 36);
    c.toBlob(b => this.emit(new Blob([new Uint8Array([1]), b])), 'image/jpeg'); }
  close(code = 1000) { if (this.readyState === 3) return; this.readyState = 3; clearInterval(this.beat); this.dispatchEvent(new CloseEvent('close', { code })); }
}
// A slide picture the app can't give leaves the slide's words showing. One it has no time for now (503) is asked for again until
// it comes, as long as the page shows its place: nothing else would bring it. One it can't draw as it is (422), or doesn't have,
// isn't. One entry for each picture, whichever address it was asked for under: each time it is a new one, as Safari keeps one that
// was refused as refused for as long as the page is open. It goes with the picture's last place, and its pause with it.
const PICTURE_AGAIN = 2000, PICTURE_AGAIN_MOST = 15000, pictures = new Map(); let picturesAgain = 0, picturesWatch = 0;
const pictureName = img => (img.getAttribute('src') || '').split('?')[0], picturePlaces = name => [...document.querySelectorAll('img.sl-img')].filter(img => pictureName(img) === name);
function pictureGone(name, p) { pictures.delete(name); clearTimeout(p.asking); if (p.off) p.off.abort(); }
function picturesWatched() { const here = new Set([...document.querySelectorAll('img.sl-img')].map(pictureName)); let any = false;
  for (const [name, p] of pictures) if (p.asking) { if (here.has(name)) any = true; else pictureGone(name, p); }
  if (!any) { clearInterval(picturesWatch); picturesWatch = 0; } }
function pictureAsk(name, p, wait) { if (!picturesWatch) picturesWatch = setInterval(picturesWatched, 250);
  if (!p.asking) p.asking = setTimeout(async () => {
  const later = ms => { p.asking = 0; pictureAsk(name, p, ms); };
  if (REMOTE.status !== 'on') return later(1000);      // the connection is away: it is asked for once it is back
  const address = `${name}?again=${++picturesAgain}`; p.off = new AbortController(); let status = 0, told = 0, its = name;
  try { const answer = await fetch(address, { signal: p.off.signal }); status = answer.status; told = 1000 * (answer.headers.get('Retry-After') || 0); its = new URL(answer.url).pathname; if (status === 200) await answer.blob(); } catch (_) { status = 0; /* away for a moment, or off */ }
  if (pictures.get(name) !== p) return;
  // (Where the app sent the page on, it is the picture of what the slide is now: shown, but not kept under the old address, which is the slide's again after an undo.)
  if (status === 200) { p.asking = 0; p.came = its === name ? address : ''; for (const img of picturePlaces(name)) img.src = address; return; }
  // (The slide may look different by now, and the app have sent the page on: what can't be drawn is what it was sent to.)
  if (status === 422) { pictureCant.add(its); for (const img of picturePlaces(its)) { if (img.previousElementSibling && img.previousElementSibling.matches('.sl-words')) img.previousElementSibling.classList.add('sl-cant'); img.hidden = true; } }
  if (status === 422 ? its === name : status && status !== 503) return pictureGone(name, p);
  p.wait = Math.min(2 * p.wait, PICTURE_AGAIN_MOST); later(Math.max(p.wait, told)); }, wait); }
document.addEventListener('error', e => { const img = e.target; if (!img || !img.matches || !img.matches('img.sl-img')) return;
  img.hidden = true;
  const name = pictureName(img), src = img.getAttribute('src'); if (!name.startsWith('/thumb/') || pictureCant.has(name)) return;
  if (!pictures.has(name)) pictures.set(name, { wait: PICTURE_AGAIN, came: '', asking: 0 });
  const p = pictures.get(name);
  if (p.came && p.came !== src) { img.src = p.came; return; }      // drawn anew since: the one that came
  p.came = ''; pictureAsk(name, p, p.wait); }, true);
document.addEventListener('load', e => { const img = e.target; if (!img || !img.matches || !img.matches('img.sl-img')) return; img.hidden = false; const p = pictures.get(pictureName(img)); if (p) p.wait = PICTURE_AGAIN; }, true);
