// Checks the link to the app's Remote Control against its captured samples. Loaded by checks.html (see checks.py).
'use strict';
(async function () {
  const fails = [], q = s => document.querySelector(s), all = s => [...document.querySelectorAll(s)];
  let n = 0, area = '';
  const ok = (name, cond) => { n++; if (!cond) fails.push(`${area}: ${name}`); };
  const wait = (ms = 30) => new Promise(r => setTimeout(r, ms));
  const until = async (f, ms = 3000) => { for (let t = 0; t < ms; t += 30) { if (f()) return true; await wait(30); } return false; };
  const stepped = async () => { await until(() => !REMOTE.stepping, 1000); await wait(100); };      // a Next whose change moves nothing on screen (the stand-in's, past the last slide) is done at the page's 500 ms backstop
  const phHome = 'phTab:' + (PH_TABS.some(t => t[0] === 'remote') ? 'remote' : 'playlist'), phNew = () => typeof phLinesHere === 'function' && phLinesHere();      // the phone view's first place, and whether it is the view of four places
  const foot = () => { const bar = box('.mobilebar'); return phNew() && bar.top < 4 ? { top: innerHeight, bottom: innerHeight } : bar; };      // sideways the four-place view's bar is as high as the page (keys at the right, places at the left): what stands over the foot stands at the page's end
  const phBibleKey = () => q('.ph-svc [data-a="phBible"]') ? '.ph-svc [data-a="phBible"]' : 'phTab:bible';      // Bible is a place of its own in the view of four places
  const click = s => { const e = typeof s === 'string' ? q(s.startsWith('[') || s.startsWith('#') || s.startsWith('.') ? s : `[data-a="${s}"]`) : s; if (!e) throw new Error('no element ' + s); e.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true })); };
  const allSongs = () => { if (phNew() && state.pnPage) A.pnBack(); click('src:lib,all'); };      // the lists are chosen on Service's own list, not on an item's page
  const key = k => document.body.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
  // A finger's tap as an iPhone's Safari has it: pointerdown, touchstart, pointerup, touchend, each told to what it came down on; then the click, but none when anything on the page was
  // drawn anew in between (`anew` does that), nor when touchend was answered with preventDefault. `by` slides the finger, `during` happens while it is down.
  let touches = 700;
  const iphone = async (el, { anew = true, by = [0, 0], during, late } = {}) => { el.scrollIntoView({ block: 'nearest' }); await wait(200); const b = el.getBoundingClientRect(), x = b.x + b.width / 2, y = b.y + Math.min(b.height / 2, 40), on = document.elementFromPoint(x, y), id = ++touches; if (!el.contains(on)) return 'covered';
    const pointer = (type, dx = 0, dy = 0) => on.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, button: 0, pointerId: id, isPrimary: true, pointerType: 'touch', clientX: x + dx, clientY: y + dy })), point = (dx, dy) => ({ identifier: id, target: on, clientX: x + dx, clientY: y + dy });
    const touch = (type, dx = 0, dy = 0) => { const e = Object.assign(new Event(type, { bubbles: true, cancelable: true }), { changedTouches: [point(dx, dy)], touches: type === 'touchend' ? [] : [point(dx, dy)] }); on.dispatchEvent(e); return e; };
    let changed = false; const see = new MutationObserver(() => { changed = true; }); see.observe(document.body, { childList: true, subtree: true });
    pointer('pointerdown'); touch('touchstart'); await wait(40); if (anew) { const i = document.createElement('i'); document.body.append(i); i.remove(); } if (during) await during(); if (by[0] || by[1]) { pointer('pointermove', ...by); touch('touchmove', ...by); } await wait(40);
    see.takeRecords().length && (changed = true); see.disconnect(); pointer('pointerup', ...by); const off = touch('touchend', ...by).defaultPrevented; const far = Math.hypot(...by) > 16;
    if (late || (!changed && !off && !far)) { await wait(late || 4); (document.elementFromPoint(x, y) || document.body).dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: 1, clientX: x, clientY: y })); } await wait(80); return off ? 'called off' : ''; };
  const sentSince = i => REMOTE.sent.slice(i).map(a => a.join(' '));
  let refusals = 0; { const orig = window.refuse; window.refuse = (...x) => { refusals++; return orig(...x); }; }
  // A key held down: the press, then its repeats, then let go
  const hold = async (k, times = 4) => { const say = (type, repeat) => document.body.dispatchEvent(new KeyboardEvent(type, { key: k, repeat, bubbles: true, cancelable: true })); say('keydown', false); for (let n = 0; n < times; n++) { await wait(100); REMOTE.lastStep = 0; say('keydown', true); } say('keyup', false); await wait(60); };
  // Harbour Lights' item in the playlist in front: by its own id ("ru" + uid) since the app gives items one, else by number
  const HARB = () => playlist().items.find(x => x.song && byId(DOC.songs, x.song) && byId(DOC.songs, x.song).title === 'Harbour Lights'), HK = () => HARB().id;
  const aimText = (n, rev) => HARB().uid ? `--aim ${HARB().uid}` + (n != null ? ` #${byId(DOC.songs, HARB().song).slides[n - 1].id}` : '') : `--aim ${HARB().num}` + (n != null ? ` #${byId(DOC.songs, HARB().song).slides[n - 1].id}` : '') + ` --rev ${rev}`;
  // The page in another role: the sample page takes it from its address, the served one from the app
  const asRole = (role, f) => { const you = REMOTE.you, here = location.pathname + location.search + location.hash; REMOTE.you = { ...(you || {}), role }; history.replaceState(null, '', location.pathname + (location.search ? location.search + '&' : '?') + 'role=' + role + location.hash); try { return f(); } finally { REMOTE.you = you; history.replaceState(null, '', here); } };
  const asRoleFor = async (role, f) => { let done; asRole(role, () => { done = [REMOTE.you, location.pathname + location.search + location.hash]; }); const you = REMOTE.you, here = location.pathname + location.search + location.hash; REMOTE.you = done[0]; history.replaceState(null, '', done[1]); try { return await f(); } finally { REMOTE.you = you; history.replaceState(null, '', here); } };      // the same, for checks that wait
  const ONLY = (new URLSearchParams(location.search).get('only') || '').split('|').filter(Boolean);      // checks.html?only=words|words runs the blocks named so, while one is being worked on; the result line says so
  const run = async (name, fn) => { if (ONLY.length && !ONLY.some(w => name.includes(w))) return; area = name; try { await fn(); } catch (e) { fails.push(`${name}: threw after ${n} checks: ${e.message}`); } };

  await run('Connecting', async () => {
    ok('it connects and takes the snapshot', await until(() => REMOTE.status === 'on'));
    ok('the top bar says so, in a calm light (orange means on screen)', q('#connBtn span').textContent === 'Connected' && q('#connBtn').classList.contains('rm') && getComputedStyle(q('#connBtn i')).backgroundColor === 'rgb(47, 211, 107)');
    ok('the playlist in front, with its items', playlist().name === 'Sunday Morning' && playlist().items.length === 6 && playlist().items[0].kind === 'header');
    ok('what is on screen comes from the app', state.on && state.on.title === 'Harbour Lights' && state.on.n === 1 && state.message === DOC.messages[0].id && DOC.messages[0].name === 'Parking');
    ok('the song’s slides come when it is in view, as the app’s pictures', await until(() => all(`[data-a^="go:${HK()},"] .sl-img`).length === 2) && q(`[data-a^="go:${HK()},"] .sl-img`).getAttribute('src').startsWith('/thumb/'));
    const t = DOC.timers[0]; ok('a running timer is worked out from when it started, on the app’s clock', t && t.run && t.left > 280 && t.left <= 300);
    // The app too busy to draw a picture (503, twice): asked for again until it is there, with no change on the slide
    { const late = document.createElement('img'); late.className = 'sl-img'; document.body.append(late); late.src = `/thumb/${crypto.randomUUID()}/usual/bu5y.jpg`;
      ok('a picture the app is too busy for is not shown broken', await until(() => late.hidden));
      ok('and comes when the app has it', await until(() => !late.hidden && late.naturalWidth > 0, 9000));
      const anew = document.createElement('img'), src = late.getAttribute('src').split('?')[0]; anew.className = 'sl-img'; late.replaceWith(anew); anew.src = src;
      ok('and is there at once when the page draws it anew', await until(() => !anew.hidden && anew.naturalWidth > 0, 1500));
      // The one that came can fail too, on a poor network: it is asked for again as any other
      anew.dispatchEvent(new Event('error')); await until(() => anew.getAttribute('src').includes('?again=') && !anew.hidden, 1500);
      const came = anew.getAttribute('src'); anew.dispatchEvent(new Event('error'));
      ok('one that came and then failed is asked for again', came.includes('?again=') && anew.hidden && await until(() => !anew.hidden && anew.getAttribute('src') !== came && anew.naturalWidth > 0, 4000)); anew.remove(); }
    // Too much on it to draw (422): not asked for again, and its words are there, or its number
    { const id = crypto.randomUUID(), heavy = `/thumb/${id}/usual/70b16.jpg`, place = document.createElement('div'), asked = async () => +await (await fetch(`/thumb/${id}/usual/asked.jpg`)).text(); place.className = 'thumb'; document.body.append(place);
      const song = { slides: [{ id: 'a', img: '/none', objects: [] }, { id: 'b', img: heavy, objects: [] }] }, draw = slide => { put(place, slideHTML(slide, { song })); };
      draw(song.slides[1]); const no = () => getComputedStyle(place.querySelector('.sl-words'), '::before').content;
      ok('no number while the picture may come', !no().includes('2'));
      ok('a slide that can’t be drawn shows its number', await until(() => no() === '"2"', 6000) && (!place.querySelector('.sl-img') || place.querySelector('.sl-img').hidden));
      const n = await asked(); draw(song.slides[1]); await wait(2300); ok('and isn’t asked for again, drawn anew too', n === 2 && await asked() === n && !place.querySelector('.sl-img') && no() === '"2"');
      draw({ ...song.slides[1], objects: [{ kind: 'text', role: 'main', text: 'Lanterns' }] }); ok('or its words, when the page has them', place.querySelector('.sl-words').textContent === 'Lanterns' && no() === 'none'); place.remove(); }
    // The slide was changed, to one with too much on it, as its picture was asked for (307, then 422): that one can't be drawn, and the one asked for still can, as after an undo
    { const of = `/thumb/${crypto.randomUUID()}/usual/`, late = document.createElement('img'); late.className = 'sl-img'; document.body.append(late); late.src = of + '0ld.jpg';
      ok('the picture the app sent the page on to is the one that can’t be drawn', await until(() => pictureCant.has(of + '70b16.jpg'), 6000) && !pictureCant.has(of + '0ld.jpg')); late.remove(); }
    // The slide was changed as its picture was asked for (307, then 200): the new one is shown in its place, but isn't what is there under the old address once the change is undone. (A browser that keeps a picture as refused says so again: Safari.)
    { const of = `/thumb/${crypto.randomUUID()}/usual/`, place = () => { const img = document.createElement('img'); img.className = 'sl-img'; document.body.append(img); img.src = of + 'm0ved.jpg'; return img; };
      const one = place(); ok('a slide changed meanwhile shows its new picture', await until(() => !one.hidden && one.naturalWidth === 96, 6000)); one.remove(); await fetch(of + 'und0.jpg');
      const two = place(); two.dispatchEvent(new Event('error')); await wait(100);
      ok('and its own again once that is undone', await until(() => !two.hidden && two.complete && two.naturalWidth > 0 && two.getAttribute('src').includes('?again='), 6000) && two.naturalWidth !== 96); two.remove(); }
    // One that has been asked for with longer and longer pauses is asked for soon when its place is there anew
    { const name = `/thumb/${crypto.randomUUID()}/usual/57a11.jpg`, place = () => { const img = document.createElement('img'); img.className = 'sl-img'; document.body.append(img); img.src = name; return img; };
      const one = place(); await until(() => pictures.has(name), 6000); pictures.get(name).wait = PICTURE_AGAIN_MOST; one.remove();
      ok('a picture’s pause goes with its place', await until(() => !pictures.has(name), 1500)); const two = place(); ok('and starts anew with it', await until(() => pictures.has(name), 6000) && pictures.get(name).wait === PICTURE_AGAIN); two.remove(); }
    // A picture whose place has gone from the page is no longer asked for
    { const had = window.fetch; let signal = null; window.fetch = (a, o) => { if (String(a).includes('57a11')) signal = o.signal; return had(a, o); };
      const gone = document.createElement('img'); gone.className = 'sl-img'; document.body.append(gone); gone.src = `/thumb/${crypto.randomUUID()}/usual/57a11.jpg`;
      ok('it is asked for', await until(() => signal, 9000) && !signal.aborted); gone.remove(); ok('and no longer once its place has gone', await until(() => signal.aborted, 1000)); window.fetch = had; }
    // Asked for only where the page shows it: a playing video's pictures nobody sees held up a phone's taps on a slow line (26 December)
    const shown = () => !!q('#monLayers img.rm-preview') && q('#monLayers img.rm-preview').src.startsWith('blob:') && q('#monLayers').children.length === 1, mon = q('.monitor');
    if (!mon.getClientRects().length) { await wait(300); ok('a page that hides the live preview doesn’t ask for it', REMOTE.socket.watches === false && !REMOTE.preview && !q('#monLayers img.rm-preview')); }
    else { ok('the live preview is the app’s picture', await until(shown) && REMOTE.socket.watches === true);
      mon.style.display = 'none'; ok('hidden, it is no longer asked for, and the old picture goes', await until(() => REMOTE.socket.watches === false && !REMOTE.preview) && !q('#monLayers img.rm-preview'));
      mon.style.display = ''; ok('shown again, it is asked for and comes', await until(() => REMOTE.socket.watches === true && shown())); }
    ok('opening the page sent the app nothing but questions', REMOTE.sent.every(a => ['slides', 'songs', 'groups'].includes(String(a[0])) || (a[0] === 'playlist' && a.length <= 2 && a[1] !== 'open')) && !REMOTE.sent.some(a => ['go', 'next', 'previous', 'clear', 'media'].includes(String(a[0]))));
    { const had = DOC.timers, bar = on => { DOC.timers = [{ id: 'w', name: 'Doors', kind: 'to', left: 60, run: true, app: { by_itself: true, on_screen: on } }]; paintClock(); return !q('#runTimer').hidden; };
      ok('a countdown counting because it is its day is in the top bar only while a screen shows it', !bar(false) && bar(true)); DOC.timers = had; paintClock(); }
    // A countdown to a time of day: the target, the time on the app's clock and what is left (below zero: how long ago it came). The app's own test (timers.rs) has these rows and more
    { const had = DOC.timers, wrong = [], secs = ([h, m, s]) => h * 3600 + m * 60 + s, rows = [[[0,0,0], [23,0,0], 3600], [[0,0,0], [23,59,59], 1], [[0,0,0], [0,0,5], -5], [[0,0,0], [6,0,0], 64800], [[23,59,59], [0,0,5], -6], [[23,59,59], [8,0,0], 57599], [[0,30,0], [23,45,0], 2700], [[11,0,0], [10,30,0], 1800], [[11,0,0], [11,20,0], -1200], [[11,0,0], [20,0,0], -32400], [[11,0,0], [23,30,0], 41400], [[11,0,0], [0,0,0], 39600], [[9,0,0], [22,0,0], 39600], [[19,0,0], [6,30,0], 45000], [[19,0,0], [0,30,0], -19800], [[6,0,0], [17,59,59], -43199], [[6,0,0], [18,0,0], 43200], [[18,0,0], [23,59,59], -21599], [[18,0,0], [0,0,0], 64800]];
      for (const [to, at, left] of rows) for (const overrun of [false, true]) {
        const offset = () => secs(at) - Math.floor(serverNow() / 1000), one = { app: { kind: { type: 'countdown_to', hour: to[0], minute: to[1], second: to[2] }, running: true, overrun } };
        DOC.timers = [one]; for (let tries = 0; tries < 3; tries++) { one.app.local_offset_seconds = offset(); remoteTimes(); if (offset() === one.app.local_offset_seconds) break; }      // again if a second went by between
        if (one.left !== (overrun ? left : Math.max(0, left))) wrong.push(`${to} at ${at}: ${one.left}`); }
      // One with days of the week counts within its day: zero from its time to midnight, then the whole way to its time that day
      for (const [to, at, left] of [[[10,0,0], [0,0,0], 36000], [[10,0,0], [9,59,59], 1], [[10,0,0], [22,0,0], -43200], [[10,0,0], [23,0,0], -46800], [[19,0,0], [0,30,0], 66600], [[19,0,0], [23,59,59], -17999]]) for (const overrun of [false, true]) {
        const offset = () => secs(at) - Math.floor(serverNow() / 1000), one = { app: { kind: { type: 'countdown_to', hour: to[0], minute: to[1], second: to[2] }, days: ['sun'], running: true, overrun } };
        DOC.timers = [one]; for (let tries = 0; tries < 3; tries++) { one.app.local_offset_seconds = offset(); remoteTimes(); if (offset() === one.app.local_offset_seconds) break; }
        if (one.left !== (overrun ? left : Math.max(0, left))) wrong.push(`${to} at ${at}, on Sundays: ${one.left}`); }
      DOC.timers = had; remoteTimes(); ok(`a countdown to a time of day counts over midnight and stands at zero after it, one with days within its day ${wrong.join('; ')}`, !wrong.length); }
    { const r0 = refusals; click('mode:edit'); const one = refusals > r0; click('mode:settings');
      ok('Edit and Settings can be tapped, and the tap says why they wait (a greyed key looked broken on a phone)', one && refusals > r0 + 1 && state.mode === 'show' && !q('#gear').disabled && q('[data-a="mode:edit"]').classList.contains('rm-not'));
      ok('Bible doesn’t wait: its key is as Service’s', !q('[data-a="mode:bible"]').disabled && !q('[data-a="mode:bible"]').classList.contains('rm-not')); }
    ok('pictures and videos show the app’s poster, in the playlist and in the bin', !!q('[data-a="media:'+DOC.media[0].id+'"] .thumb .sl-img') && !!q('.bin .clip .pic .sl-img') && q('.bin .clip .pic .sl-img').getAttribute('src') === DOC.media[0].poster);
    ok('the groups’ colours are the app’s', DOC.groups.length === 2 && groupColour('Chorus') === '#cc4eb4' && !DOC.groups.some(g => g.name === 'Bridge'));
    ok('the screens are the app’s, not the sample’s', DOC.screens.length === 1 && DOC.screens[0].name === 'Screen 1');
    click('tab:Stage'); ok('a tab whose state isn’t sent yet says so, and shows nothing of the sample', /next step/.test(q('#tabbody').textContent) && !q('#tabbody [data-a^="stageLay:"]')); click('tab:Timers');
    ok('nothing half-drawn', seams(document.body).length === 0);
  });
  // What is changed at the computer while something is read or pressed here. The app is stood in for: its songs, the playlist in front as it
  // has it by now (order), and its answers about slides, which wait while `held` is a list.
  let rev = 0;      // never one twice: what was read under it is kept
  const atComputer = async f => {
    const was = { ...REMOTE.parts }, sock = REMOTE.socket, id = (k, n) => `${k.charCodeAt(0).toString(16)}00000${n}-0000-4000-8000-000000000000`, uid = k => id(k, 1), sid = k => id(k, 2), slide = (k, n) => id(k, n + 3);
    const take = parts => remoteTake({ type: 'change', version: REMOTE.version + 1, parts });
    const app = { songs: {}, order: [], listed: ['X', 'Y'], held: null, still: false, kinds: {}, uid, sid, slide, take, go: (k, n) => `go --aim ${uid(k)} #${slide(k, n)}`, deck: k => deckByKey('ru' + uid(k)), words: k => ((app.deck(k) || {}).slides || []).map(slideWords).join('|') };
    for (const k of 'ABCDEXY') app.songs[k] = [1, 2, 3].map(n => ({ id: slide(k, n), group: `Verse ${n}`, words: `${k} ${n}` }));
    const reply = (m, data) => remoteTake({ type: 'reply', id: m.id, reply: data ? { ok: true, text: '', data } : { ok: false, text: 'There is no such song.' } });
    app.answer = m => { const a = m.args, k = a[1] === 'item' ? app.order[+a[2] - 1] : Object.keys(app.songs).find(x => sid(x) === a[1]); reply(m, k && app.songs[k].map((x, n) => ({ slide: n + 1, ...x }))); };
    app.release = () => { const list = app.held || []; app.held = null; list.forEach(app.answer); };
    sock.send = text => { const m = JSON.parse(text), a = m.args || [];
      if (a[0] === 'slides') return app.held ? app.held.push(m) : setTimeout(() => app.answer(m), 0);
      if (a[0] === 'songs') return setTimeout(() => reply(m, app.listed.map((k, n) => ({ id: sid(k), number: n + 1, title: k }))), 0);
      if (a[0] === 'go') { const by = String(a[a.length - 1]), there = by[0] !== '#' || Object.values(app.songs).flat().some(x => '#' + x.id === by);      // a slide deleted by now is refused, as the app does
        return setTimeout(() => there ? reply(m, {}) : remoteTake({ type: 'reply', id: m.id, reply: { ok: false, code: 'not_found', text: 'It changed.' } }), 0); }
      if (a[0] === 'next' && app.still) return setTimeout(() => reply(m, { at_end: true }), 0);
      return FixtureSocket.prototype.send.call(sock, text); };
    app.put = (list, name = was.playlist.name, more = {}) => { app.order = list; const now = `${9000 + ++rev}-1`; take({ playlists: was.playlists.map(p => p.front ? { ...p, name, rev: now, items: list.length } : p), playlist: { ...was.playlist, name, rev: now, live_item: null, items: list.map((k, n) => ({ item: n + 1, uid: uid(k), id: app.kinds[k] ? null : sid(k), number: n + 1, kind: app.kinds[k] || 'song', title: k, missing: false })) }, ...more }); };
    app.library = () => take({ library: { ...was.library, rev: `${9000 + ++rev}-1` } });      // some song was changed
    app.read = async k => { const done = await until(() => app.deck(k) && app.deck(k).song.loaded && !REMOTE.waiting.size); await wait(60); return done; };
    app.sends = async g => { const i = REMOTE.sent.length; await g(); await wait(20); return sentSince(i).filter(x => /^(go|next|audience|stage|message|prop|timer|audio|video|continuous) /.test(x)).join('|'); };
    app.up = (k, n) => take({ live: { ...REMOTE.parts.live, live_item: app.order.indexOf(k) + 1, live: { id: sid(k), kind: 'song', number: 1, song: k, slide: n, slides: app.songs[k].length, words: app.songs[k][n - 1].words, item: null, playlist: null } } });
    app.enter = () => app.sends(() => runKeyAction('showSelected'));
    app.tap = (k, n) => app.sends(() => click(`go:ru${uid(k)},${n}`));
    try { REMOTE.library = null; REMOTE.libs = {}; take({ live: { ...was.live, live: null, live_item: null, next_item: null, last_item: null, audience_on: true } }); await f(app); }
    finally { app.release(); delete sock.send; REMOTE.library = null; REMOTE.libs = {}; state.cue = null; state.picked = { deck: null, set: [] }; if (state.src.type !== 'pl') state.src = { type: 'pl', id: frontPl().id };
      take(Object.fromEntries(['playlist', 'playlists', 'library', 'live', 'messages', 'props', 'timers', 'bin', 'media', 'audio'].filter(k => was[k] !== undefined).map(k => [k, was[k]]))); await until(() => !REMOTE.waiting.size);
      for (const key of [...REMOTE.slides.keys()]) if (Object.keys(app.songs).some(k => key.includes(uid(k)) || key.includes(sid(k)))) REMOTE.slides.delete(key);      // the next check has other songs under these ids, at the library's old revision
      await wait(120); }
  };
  // The server allows a page 20 commands a second, with 40 in hand, reads and presses alike. A service of 60 items read at once used it up, and a press
  // in that moment was refused: the page reads a few a second, what is open and in sight first, and not right after a press.
  await run('The page’s own reading never costs a press: services of 60 and 360 items', () => atComputer(async app => {
    const sock = REMOTE.socket, answer = sock.send, no = m => setTimeout(() => remoteTake({ type: 'reply', id: m.id, reply: { ok: false, code: 'rate_limited', text: 'Too many commands at once; slow down.' } }), 0);
    for (const many of [60, 360]) {
      const keys = Array.from({ length: many }, (_, n) => String.fromCharCode(0x400 + many + n)); for (const k of keys) app.songs[k] = [1, 2, 3].map(n => ({ id: app.slide(k, n), group: `Verse ${n}`, words: `${k} ${n}` }));
      let left = 40, at = performance.now(), reads = 0, readsNo = 0, pressNo = 0, most = 0, pressed = 0, soon = 0; const times = [];
      sock.send = text => { const m = JSON.parse(text), a = m.args || []; if (m.type !== 'command') return answer(text);
        const now = performance.now(); left = Math.min(40, left + (now - at) * .02); at = now;
        if (a[0] !== 'slides') pressed = now; else if (pressed && now - pressed < 300) soon++;
        if (left < 1) { a[0] === 'slides' ? readsNo++ : pressNo++; return no(m); }
        left--; if (a[0] === 'slides') { reads++; times.push(now); most = Math.max(most, times.filter(t => now - t < 1000).length); } return answer(text); };
      const r0 = refusals; app.put(keys); await until(() => reads >= 3, 4000); await wait(700);
      ok(`${many} items: the open item is read first (${reads} reads so far)`, !!app.deck(keys[0]) && app.deck(keys[0]).song.loaded);
      const before = reads, sent = await app.tap(keys[0], 1); ok(`${many} items: a press during the reading goes up (${sent})`, sent === `go --aim ${app.uid(keys[0])} 2` && pressNo === 0);      /* by its number: these songs' ids are longer than an id of the app's */
      await wait(350); ok(`${many} items: and no read goes out in the 0.3 s after it (${soon})`, pressed > 0 && soon === 0);
      await wait(1500); ok(`${many} items: no read is refused, and at most sixteen go out in a second (${reads} reads, ${readsNo} refused, ${most} in a second)`, readsNo === 0 && reads > before && most <= 16 && refusals === r0);
      if (many === 60) ok(`60 items: all are read in the end (${keys.filter(k => app.deck(k) && app.deck(k).song.loaded).length})`, await until(() => keys.every(k => app.deck(k) && app.deck(k).song.loaded), 15000) && readsNo === 0);
      sock.send = answer; }
    // keys pressed four times a second without a pause: a read waits for them 2 s at most, then one goes out all the same
    { const keys = Array.from({ length: 6 }, (_, n) => String.fromCharCode(0x3a0 + n)); for (const k of keys) app.songs[k] = [1, 2, 3].map(n => ({ id: app.slide(k, n), group: `Verse ${n}`, words: `${k} ${n}` }));
      const at = []; let quick = 0, last = 0; sock.send = text => { const m = JSON.parse(text); if (m.type === 'command' && m.args[0] === 'slides') { const now = performance.now(); at.push(now); if (last && now - last < 1500) quick++; last = now; } return answer(text); };
      remotePressed(); const press = setInterval(remotePressed, 250), t0 = performance.now(); app.put(keys);
      const one = await until(() => at.length >= 1, 4000), first = Math.round(at[0] - t0); await until(() => at.length >= 2, 4000); clearInterval(press);
      ok(`under steady quick presses a read goes out after 2 s, one at a time (the first after ${first} ms, ${at.length} in all, ${quick} close together)`, one && first >= 1800 && first < 3000 && at.length >= 2 && quick === 0);
      ok('and when the presses stop, the rest is read', await until(() => keys.every(k => app.deck(k) && app.deck(k).song.loaded), 6000)); sock.send = answer; }
    // refused for the rate all the same (another page of the same device has used the allowance): asked again later, and nothing is said
    { const k = 'Z'; app.songs[k] = [1, 2, 3].map(n => ({ id: app.slide(k, n), group: `Verse ${n}`, words: `${k} ${n}` })); let refuse = 2; const r0 = refusals;
      sock.send = text => { const m = JSON.parse(text); if (m.type === 'command' && m.args[0] === 'slides' && refuse > 0) { refuse--; return no(m); } return answer(text); };
      app.put([k]); ok(`a read refused for the rate is asked again until it is taken, without a word (${2 - refuse} refused)`, await until(() => !!app.deck(k) && app.deck(k).song.loaded, 6000) && refuse === 0 && refusals === r0); sock.send = answer; }
  }));
  await run('An item’s slides are its own, whatever changes while they are read', () => atComputer(async app => {
    app.held = []; app.put(['A', 'B']); await until(() => app.held.length === 2); app.order = ['C', 'A', 'B']; app.release(); await wait(20); app.put(['C', 'A', 'B']); await app.read('A'); await app.read('B');
    ok(`an item put in, the answer before the change (${app.words('A')} · ${app.words('B')})`, app.words('A') === 'A 1|A 2|A 3' && app.words('B') === 'B 1|B 2|B 3');
    let sent = await app.tap('B', 1); ok(`a tap shows the slide read there, named by its id (${sent})`, sent === app.go('B', 2));
    app.held = []; app.put(['D', 'E']); await until(() => app.held.length === 2); app.put(['C', 'D', 'E']); app.release(); await app.read('D'); await app.read('E');
    ok(`and after it (${app.words('D')} · ${app.words('E')})`, app.words('D') === 'D 1|D 2|D 3' && app.words('E') === 'E 1|E 2|E 3');
    // another playlist is opened while the first one's songs are still being read, and then the first again: nobody is at the computer
    for (const back of ['before', 'after']) { app.library(); await app.read('D'); app.held = []; app.library(); app.put(['A', 'B', 'C']); await until(() => app.held.length === 2); app.put(['X', 'Y'], 'Evening'); const old = app.held; app.held = [];
      if (back === 'before') { old.forEach(app.answer); app.release(); await app.read('X'); ok(`the one opened has its own (${app.words('X')})`, app.words('X') === 'X 1|X 2|X 3'); app.put(['A', 'B', 'C']); }
      else { const answers = old.map(m => () => { app.order = ['X', 'Y']; app.answer(m); }); app.put(['A', 'B', 'C']); answers.forEach(f => f()); app.order = ['A', 'B', 'C']; app.release(); }
      await app.read('A'); await app.read('B'); ok(`the first opened again ${back} the answers has its own (${app.words('A')} · ${app.words('B')})`, app.words('A') === 'A 1|A 2|A 3' && app.words('B') === 'B 1|B 2|B 3'); }
    sent = await app.tap('A', 2); ok(`and a tap there shows the slide read (${sent})`, sent === app.go('A', 3));
    // an item changed in place keeps its own id: another song in it, or another passage
    { app.put(['A', 'B']); await app.read('A'); await app.read('B'); const own = REMOTE.parts.playlist.items[0], C = { id: app.sid('C'), title: 'C' }, holds = (k, x) => { app.order = [k, 'B']; const P = REMOTE.parts.playlist; app.take({ playlist: { ...P, rev: P.rev + 'a', items: [{ ...own, ...x }, P.items[1]] } }); }, says = k => app.words('A') === `${k} 1|${k} 2|${k} 3`;
      app.held = []; holds('C', C); await wait(20); ok(`another song in the same item: the old one’s slides are gone at once (${app.words('A')})`, app.words('A') === ''); app.release(); await app.read('A'); ok(`and its own are read (${app.words('A')})`, says('C'));
      holds('A', {}); await app.read('A'); app.held = []; app.library(); await until(() => app.held.length === 2); app.order = ['C', 'B']; app.release(); await wait(20); holds('C', C); await app.read('A'); holds('A', {}); await app.read('A'); ok(`changed as its slides were read, and changed back: its own again (${app.words('A')})`, says('A'));
      const verse = { id: null, kind: 'passage' }; holds('D', { ...verse, title: 'John 3:16' }); await app.read('A'); holds('E', { ...verse, title: 'John 3:17' }); await app.read('A'); ok(`another passage in it (${app.words('A')})`, says('E')); holds('A', {}); await app.read('A'); }
    // a passage is read again when the app says that passages may be other slides, not whenever a song changes or a passage goes up somewhere
    { const had = app.songs.E, P = 'ru' + app.uid('E'); app.kinds.E = 'passage'; app.songs.E = [1, 2, 3].map(n => ({ group: `John 3:${n}`, words: `E ${n}` })); app.take({ passages: { split: 1 } }); app.put(['A', 'E']); await app.read('A'); await app.read('E');
      app.held = []; app.library(); await until(() => app.held.length > 0); await wait(40); const asked = app.held.map(m => m.args.join(' ')).join('|'), sent = await app.tap('E', 1); ok(`the library changed: only the song is read again, and a tap on a verse goes through (${asked} · ${sent})`, asked === 'slides item 1' && sent === `go --aim ${app.uid('E')} 2`); app.release(); await app.read('A');
      app.held = []; app.take({ passages: { split: 2 } }); await until(() => app.held.length > 0); ok('and the passage when its slides may have changed', app.held.some(m => m.args.join(' ') === 'slides item 2') && !deckByKey(P).song.loaded); app.release(); await app.read('E');
      delete app.kinds.E; app.songs.E = had; app.take({ passages: null }); app.put(['A', 'B']); await app.read('A'); await app.read('B'); }
    // one id twice, in a song's file changed by hand: only its number says which
    app.songs.A = [...app.songs.A, app.songs.A[1]]; app.library(); await app.read('A'); sent = await app.tap('A', 3); ok(`of two slides with one id the one tapped goes up (${sent})`, sent === `go --aim ${app.uid('A')} 4`);
  }));
  await run('The song open in All Songs stays the one Enter shows', () => atComputer(async app => {
    app.put(['A', 'B']); await app.read('A'); allSongs(); await until(() => !!REMOTE.library && librarySongs().length === 2);
    const open = () => (decks()[0] || {}).title || '', name = t => librarySongs().find(s => s.title === t), read = () => until(() => decks()[0] && decks()[0].song.loaded && !REMOTE.waiting.size);
    click(`openSong:${name('Y').id}`); await read(); app.library(); ok(`when any song is changed at the computer (${open()})`, open() === 'Y'); await read(); await wait(40);
    let sent = await app.enter(); ok(`Enter puts it up (${sent})`, sent === `go ${app.sid('Y')} #${app.slide('Y', 1)}`);
    app.listed = ['X']; app.library(); await until(() => librarySongs().length === 1 && !REMOTE.waiting.size); await wait(40); sent = await app.enter(); ok(`deleted there, no other song goes up in its place (${open()} ${sent})`, !open() && !sent);
    { let bad = ''; for (const does of ['showSelected', 'addToPlaylist', 'removeFromPlaylist', 'showAgain', 'hideWords', 'first', 'last', 'next', 'previous']) try { REMOTE.lastStep = 0; runKeyAction(does); await wait(40); } catch (e) { bad += `${does}: ${e.message} `; }
      ok(`and every key of the show can be pressed (${bad})`, !bad); await stepped(); }
    click(`openSong:${name('X').id}`); await read(); await wait(40); sent = await app.enter(); ok(`and one opened after that does (${sent})`, sent === `go ${app.sid('X')} #${app.slide('X', 1)}`);
  }));
  await run('Enter never shows another slide than the one marked', () => atComputer(async app => {
    const A = 'ru' + app.uid('A'), song = app.songs.A, more = [{ id: app.slide('A', 0), group: 'Intro', words: 'A 0' }, ...song], put = async slides => { app.songs.A = slides; app.library(); await app.read('A'); }, marks = () => (state.cue ? 1 : 0) + state.picked.set.length, aim = n => app.go('A', n), next = `next --aim ${app.uid('A')}`, onward = () => app.sends(() => { REMOTE.lastStep = 0; step(1); }), at = () => state.cue ? state.cue.s : state.picked.set[0]; app.still = true;
    app.put(['A', 'B']); await app.read('A'); state.openItem = A;
    for (const [what, mark] of [['cued', s => { setCue(A, null, s); render(); }], ['picked', s => pickSlide(A, s)]]) {
      const none = () => { state.cue = null; state.picked = { deck: null, set: [] }; render(); };
      mark(1); await put(more); let sent; ok(`a slide put in before the one ${what}: the mark stays on it (${at()})`, at() === 2); sent = await app.enter(); ok(`and it goes up (${sent})`, sent === aim(2)); none();
      await put(song); mark(1); await put([song[1], song[2], song[0]]); ok(`moved, the mark goes with it (${at()})`, at() === 0); sent = await app.enter(); ok(`and it goes up from there (${sent})`, sent === aim(2)); none();
      await put(song); mark(1); app.put(['B', 'A']); await app.read('A'); sent = await app.enter(); ok(`its item moved in the playlist: it goes up (${sent})`, sent === aim(2)); app.put(['A', 'B']); await app.read('A'); state.openItem = A; none();
      mark(1); app.held = []; app.songs.A = more; app.library(); await wait(40); sent = await app.enter(); ok(`nothing is sent while the song is read again (${sent})`, !sent && marks() === 1); sent = await app.sends(() => go(A, 1)); ok(`and a slide shown meanwhile goes by its id (${sent})`, sent === aim(2));
      if (what === 'cued') { mark(1); sent = await onward(); ok(`but Next puts it up (${sent})`, sent === aim(2)); } app.release(); await app.read('A'); none();
      await put(song); mark(1); await put([song[0]]); sent = await app.enter(); ok(`the one ${what} deleted: nothing goes up (${sent})`, !sent && !marks()); sent = await app.enter(); ok(`nor by a second Enter (${sent})`, !sent); sent = await onward(); ok(`nor by Next within a second (${sent})`, !sent); await wait(1050); sent = await onward(); ok(`then Next does what it always does (${sent})`, sent === next); none();
      // deleted, and this page hasn't been told yet: the app says no
      await put(song); mark(1); app.songs.A = [song[0]]; sent = await app.enter(); const second = await app.enter(); ok(`deleted just now: a second Enter puts nothing up after the app’s no (${sent} · ${second})`, sent === aim(2) && !second);
      mark(1); { const r0 = refusals; sent = await onward(); await wait(40); if (what === 'cued') { ok(`Next then puts nothing else up: the mark goes, and the page says why (${sent})`, sent === aim(2) && !state.cue && refusals === r0 + 1); sent = await onward(); ok(`nor does another within a second (${sent})`, !sent); await wait(1050); sent = await onward(); } ok(`the next Next does what it always does (${sent})`, sent === next); } none();
      await put(song); mark(1); await put([song[0], { ...song[1], words: 'A 2 mended' }, song[2]]); sent = await app.enter(); ok(`another word in it, or a change elsewhere, and it goes up at once (${sent})`, sent === aim(2)); none(); await put(song); }
    app.held = []; app.put(['A', 'B', 'C']); await until(() => app.held.length > 0); { const sent = await app.sends(() => go('ru' + app.uid('C'), 1)); ok(`one never read yet isn’t sent without a number (${sent})`, !sent); } app.release(); await app.read('C'); app.put(['A', 'B']); await app.read('A');
    // a slide with no lasting id (a passage's), or with one that another has too, can't be named while it is read again: Next waits with its mark
    { const had = app.songs.A, C = 'ru' + app.uid('C'); app.kinds.C = 'passage'; app.songs.C = [1, 2, 3].map(n => ({ group: `John 3:${n}`, words: `C ${n}` })); app.songs.A = [...song, song[1]];
      app.put(['A', 'C']); await app.read('A'); await app.read('C');
      for (const [what, deck, n, says] of [['a verse of a passage', C, 2, `go --aim ${app.uid('C')} 3`], ['one of two slides with one id', A, 3, `go --aim ${app.uid('A')} 4`]]) {
        state.openItem = deck; setCue(deck, null, n); render(); app.held = []; app.library(); await until(() => app.held.length === 2); let sent = await onward(); ok(`${what} marked: Next puts nothing else up while it is read again (${sent})`, !sent && !!state.cue && state.cue.s === n);
        app.release(); await app.read('A'); await app.read('C'); sent = await onward(); ok(`and then that one (${sent})`, sent === says); state.cue = null; }
      delete app.kinds.C; app.songs.A = had; app.put(['A', 'B']); app.library(); await app.read('A'); }
    // the Enter key itself, with slides picked by Command-click
    { const enter = () => app.sends(() => key('Enter')), pick = (k, n) => q(`[data-a="go:ru${app.uid(k)},${n}"]`).dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, metaKey: true })), none = () => { state.picked = { deck: null, set: [] }; };
      await app.read('B'); state.openItem = A; render(); let sent = await enter(); ok(`Enter with nothing picked: the open item from its first slide (${sent})`, sent === aim(1));
      pick('A', 2); sent = await enter(); ok(`one picked: that one (${sent})`, sent === aim(3)); none(); state.openItem = A; pick('B', 1); sent = await enter(); ok(`also in another item (${sent})`, sent === app.go('B', 2)); none();
      state.openItem = A; pick('A', 1); pick('A', 2); sent = await enter(); ok(`several: none, and not the first (${sent})`, !sent); none(); pick('A', 1); await put(more); sent = await enter(); ok(`another slide has its number by now: still that one (${sent})`, sent === aim(2)); await put(song); none();
      pick('A', 1); click(`openItem:ru${app.uid('B')}`); sent = await enter(); ok(`another item opened since: that one’s first (${sent})`, sent === app.go('B', 1)); state.openItem = A; none(); render(); }
    allSongs(); await until(() => !!REMOTE.library && librarySongs().length === 2); const y = librarySongs().find(s => s.title === 'Y'), read = () => until(() => decks()[0] && decks()[0].song.loaded && !REMOTE.waiting.size);
    click(`openSong:${y.id}`); await read(); setCue('lib-' + y.id, 2); render(); app.library(); await read(); await wait(40); const sent = await app.enter(); ok(`one cued in All Songs is still the one after the library has changed (${sent})`, sent === `go ${app.sid('Y')} #${app.slide('Y', 3)}`);
  }));
  await run('The keyboard stays on the slide it was on, never on its place', () => atComputer(async app => {
    const was = state.phTab, phone = matchMedia(PH_QUERY).matches; if (phone) click('phTab:slides');
    const song = app.songs.A, more = [{ id: app.slide('A', 0), group: 'Intro', words: 'A 0' }, ...song], put = async slides => { app.songs.A = slides; app.library(); await app.read('A'); await app.read('B'); };
    const name = (k, n) => `go:ru${app.uid(k)},${n}`, on = () => document.activeElement.dataset.a || '', tab = (k, n) => { key('Tab'); q(`[data-a="${name(k, n)}"]`).focus(); };
    const enter = () => app.sends(() => { const el = document.activeElement; if (el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })) && el.matches('button')) el.click(); });      // a key that has the keyboard is pressed by Enter
    app.put(['A', 'B']); await app.read('A'); await app.read('B'); state.openItem = 'ru' + app.uid('B'); render();
    tab('A', 1); render(); ok(`the slides drawn anew, it is where it was (${on()})`, on() === name('A', 1));
    await put(more); ok(`a slide put in before it: it goes along (${on()})`, on() === name('A', 2)); let sent = await enter(); ok(`and Enter shows it (${sent})`, sent === app.go('A', 2));
    await put(song); ok(`and back (${on()})`, on() === name('A', 1)); app.put(['B', 'A']); await app.read('A'); ok(`and with its item moved (${on()})`, on() === name('A', 1)); app.put(['A', 'B']); await app.read('A'); await app.read('B');
    app.held = []; app.library(); await until(() => app.held.length === 2); await wait(20); app.answer(app.held.splice(app.held.findIndex(m => +m.args[2] === 2), 1)[0]); await wait(20); sent = await enter(); ok(`while its song is read again it stays, and Enter shows it (${sent})`, app.deck('B').song.loaded && !app.deck('A').song.loaded && sent === app.go('A', 2));
    app.release(); await app.read('A'); ok(`and once it is read (${on()})`, on() === name('A', 1));
    await put([song[0], song[2]]); sent = await enter(); ok(`deleted, it goes to no other slide, and Enter shows none (${on()} ${sent})`, !on() && !sent); await put(song);
    tab('A', 1); click(`openItem:ru${app.uid('B')}`); sent = await enter(); ok(`another item opened since: Enter is for that one (${sent})`, sent === app.go('B', 1));
    const t = q(`[data-a="${name('A', 1)}"]`); t.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); t.dispatchEvent(new PointerEvent('pointercancel', { bubbles: true })); t.focus(); render(); ok(`a slide pressed with a finger or a mouse doesn’t keep it (${on()})`, !on()); if (phone) click('phTab:' + was);
  }));
  await run('Enter after a key is pressed with a mouse or a finger', () => atComputer(async app => {
    const was = state.phTab, phone = matchMedia(PH_QUERY).matches, B = 'ru' + app.uid('B'); if (phone) click('phTab:slides'); app.put(['A', 'B']); await app.read('A'); await app.read('B'); app.up('A', 1); await wait(40);
    const said = async g => { const i = REMOTE.sent.length; await g(); await wait(40); return sentSince(i).filter(x => /^(go|audience|stage|clear|next|previous)( |$)/.test(x)).join('|'); }, has = el => el === document.activeElement;
    const enter = (mark = () => {}) => { enterFrom = 0; state.cue = null; state.picked = { deck: null, set: [] }; state.openItem = B; mark(); return said(() => { const el = document.activeElement; if (el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })) && el.matches('button')) el.click(); }); };
    // a press as Chrome makes it: it gives the key the keyboard, a mouse's as it goes down, a finger's just before the click
    const press = (el, pointerType, off) => said(async () => { const at = { bubbles: true, cancelable: true, button: 0, pointerType }; el.dispatchEvent(new PointerEvent('pointerdown', at)); if (pointerType === 'mouse') el.focus();
      (off ? document.body : el).dispatchEvent(new PointerEvent('pointerup', at)); if (off) return; if (pointerType === 'touch') { await wait(20); el.focus(); } el.dispatchEvent(new MouseEvent('click', { ...at, detail: 1 })); });
    const dark = () => app.take({ live: { ...REMOTE.parts.live, audience_on: false, stage_on: false } }), lit = () => app.take({ live: { ...REMOTE.parts.live, audience_on: true, stage_on: true } }), tile = () => q(`[data-a="go:ru${app.uid('A')},1"]`);
    let sent = await press(tile(), 'mouse', true); const next = await enter(); ok(`a slide pressed and the mouse dragged off it: Enter shows the open item (${sent} · ${next})`, !sent && next === app.go('B', 1));
    for (const how of ['mouse', 'touch']) for (const [sel, says] of [['#outAudience', 'audience on'], ['#outStage', 'stage on']]) {
      dark(); await wait(40); const el = all(sel).find(e => e.getClientRects().length) || q(sel); sent = await press(el, how); lit(); await wait(40); const then = await enter(); ok(`${says} with a ${how === 'mouse' ? 'mouse' : 'finger'}, then Enter: the open item, and the key isn’t pressed again (${sent} · ${then})`, sent === says && then === app.go('B', 1)); }
    { const el = tile(), right = { bubbles: true, cancelable: true, button: 2 }; el.dispatchEvent(new PointerEvent('pointerdown', { ...right, pointerType: 'mouse' })); el.focus(); const had = has(el); el.dispatchEvent(new MouseEvent('contextmenu', right)); closeMenu(); await wait(40); const then = await enter(); ok(`a slide right-clicked, then Enter: the open item (${had} · ${then})`, had && then === app.go('B', 1)); }
    // Next, Previous and the Clear keys do no harm twice: Enter is the same key again, until a slide is marked
    // (at a computer's width Previous and Next are drawn for fingers only, and the runner has a mouse: here they stand as on a touch screen)
    app.still = true; if (!phone) $('transport').style.display = 'grid'; const missing = new Set(); for (const how of ['mouse', 'touch']) for (const [sel, says] of [['[data-a="step:1"]', 'next'], ['[data-a="step:-1"]', 'previous'], ['[data-a="clear:slide"]', 'clear slide']]) {
      const el = all(sel).find(e => e.getClientRects().length), rest = async () => { app.up('A', 2); await stepped(); REMOTE.lastStep = 0; state.openItem = B; }; if (!el) { missing.add(says); continue; }
      await rest(); sent = await press(el, how); await rest(); const twice = await enter(); ok(`${says} with a ${how}, then Enter: the same key again (${sent} · ${twice})`, sent.startsWith(says) && twice.startsWith(says) && !/go /.test(twice));
      for (const [what, mark] of [['cued', () => { setCue(B, null, 1); render(); }], ['picked', () => pickSlide(B, 1)]]) { await rest(); await press(el, how); await rest(); const then = await enter(mark); ok(`${says} with a ${how}, a slide ${what}, then Enter: that slide (${then})`, then === app.go('B', 2)); } }
    // reached with Tab, Previous moves the mark and stays the key Enter presses, also held down
    { const L = REMOTE.parts.live, el = all('[data-a="step:-1"]').find(e => e.getClientRects().length); app.take({ live: { ...L, live: null, live_item: null } }); await wait(40); state.openItem = B; setCue(B, null, 2); render(); key('Tab'); el.focus(); const had = has(el);
      const press = repeat => { if (document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', repeat, bubbles: true, cancelable: true })) && has(el)) el.click(); }, sent = await said(() => { press(false); press(true); }); ok(`Enter on Previous twice: the mark goes back twice, and nothing goes up (${had} · ${sent} · ${state.cue && state.cue.s})`, had && !sent && !!state.cue && state.cue.s === 0 && has(el));
      // Clear has the keyboard, and Previous comes from a key of its own
      const clear = all('[data-a^="clear:"]').find(e => e.getClientRects().length); if (clear) { setCue(B, null, 2); render(); clear.focus(); const on = has(clear); runKeyAction('previous'); const then = await said(() => { const at = document.activeElement; if (at.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })) && at.matches('button')) at.click(); }); ok(`Clear pressed, then the mark moved: Enter shows the marked slide (${on} · ${then})`, on && then === app.go('B', 2)); await wait(40); setCue(B, null, 0); render(); }
      el.blur(); const held = await said(() => { press(true); runKeyAction('showSelected', new KeyboardEvent('keydown', { key: 'F5', repeat: true })); }), then = await said(() => press(false)); ok(`an Enter held since before shows no marked slide, a new one does (${held} · ${then})`, !held && then === app.go('B', 1)); app.take({ live: L }); await wait(40); }
    ok(`every key was there to press (missing: ${[...missing].join(', ')})`, [...missing].every(k => phone && k === 'clear slide')); $('transport').style.display = ''; app.still = false; state.cue = null; state.picked = { deck: null, set: [] };
    { const el = phNew() ? q('#mobilebar [data-a="phTab:live"]') : q('#outAudience'); key('Tab'); el.focus(); const had = has(el); el.click(); await wait(40); ok(`a key reached with Tab keeps the keyboard (${had} · ${has(el)})`, had && has(el)); el.blur(); } if (state.sheet) closeSheet(); if (phone) click('phTab:' + was);
  }));
  await run('A drag never leaves the page standing still', () => atComputer(async app => {
    app.put(['A', 'B']); await app.read('A'); allSongs(); await until(() => !!REMOTE.library && librarySongs().length === 2); const read = () => until(() => decks()[0] && decks()[0].song.loaded && !REMOTE.waiting.size), id = t => librarySongs().find(s => s.title === t).id;
    click(`openSong:${id('Y')}`); if (phNew() && state.pnPage) A.pnBack(); await read(); await wait(40); const row = q(`#left [data-drag="song:${id('Y')}"]`), ev = (type, on) => on.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true }));
    ev('dragstart', row); ok('a song is dragged', !!dragging && dragging.el === row); app.library(); await read(); await wait(60); ok('the library is read again meanwhile: what is dragged stays on the page', row.isConnected);
    app.listed = ['X', 'Y', 'A']; app.library(); await until(() => librarySongs().length === 3 && !REMOTE.waiting.size); await wait(40);
    // it is taken off the page all the same, so its end never reaches it
    ev('dragstart', q(`#left [data-drag="song:${id('X')}"]`) || row); document.body.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, buttons: 1 })); const still = !!dragging; document.body.dispatchEvent(new PointerEvent('pointermove', { bubbles: true })); await wait(40); const over = !dragging, row2 = q(`#left [data-drag="song:${id('Y')}"]`); ok('a mouse that moves with no button down has let go of it', still && over && all('#left [data-a^="openSong:"]').length === 3); ev('dragstart', row2); app.listed = ['X', 'Y']; app.library(); await until(() => librarySongs().length === 2 && !REMOTE.waiting.size); await wait(40);
    row2.remove(); ev('dragend', row2); ok('its end is not told then', !!dragging); $('slides').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); $('slides').dispatchEvent(new PointerEvent('pointerup', { bubbles: true })); await wait(60);
    const left = !!dragging; if (left) { dragging = null; render(); } ok('the next press ends it, and the page is drawn again', !left && !document.body.classList.contains('is-dragging') && all('#left [data-a^="openSong:"]').length === 2);
  }));
  await run('The slides stay where they are scrolled to while a song is read again', () => atComputer(async app => {
    const was = state.phTab, phone = matchMedia(PH_QUERY).matches, id = n => `41${String(n + 10).padStart(6, '0')}-0000-4000-8000-000000000000`, tile = `[data-a="go:ru${app.uid('A')},20"]`, box = $('slides'), at = { bubbles: true, cancelable: true, button: 0, detail: 1 };
    app.songs.A = [...Array(30)].map((_, n) => ({ id: id(n), group: `Verse ${n + 1}`, words: `A ${n + 1}` })); app.put(['A', 'B']); await app.read('A'); await app.read('B'); if (phone) click('phTab:slides'); await wait(60);
    const near = (a, b) => Math.abs(a - b) < 1; q(tile).scrollIntoView({ block: 'center' }); await wait(60); const top = box.scrollTop;
    // a finger comes down, a song changes at the computer, its slides are read again, and the finger lifts
    q(tile).dispatchEvent(new PointerEvent('pointerdown', at)); app.held = []; app.library(); await until(() => app.held.length === 2); await wait(40); const during = box.scrollTop; app.release(); await app.read('A'); await app.read('B'); const after = box.scrollTop;
    ok(`the list stays where it was, while they are read and after (${top} · ${during} · ${after})`, top > 0 && near(during, top) && near(after, top));
    const sent = await app.sends(() => { q(tile).dispatchEvent(new PointerEvent('pointerup', at)); q(tile).dispatchEvent(new MouseEvent('click', at)); }); ok(`and the slide pressed goes up (${sent})`, sent === `go --aim ${app.uid('A')} #${id(20)}`);
    box.scrollTop = box.scrollHeight; await wait(60); const end = box.scrollTop; render(); ok(`at its end too, drawn anew (${end} · ${box.scrollTop})`, end > top && near(box.scrollTop, end));
    // the slide on screen brings the next one into view once, and whoever scrolls back after that stays there
    if (phone) { const at = n => q(`[data-a="go:ru${app.uid('A')},${n}"]`), foot = async n => { at(n).scrollIntoView({ block: 'end' }); box.scrollTop += 4; await wait(60); return box.scrollTop; };
      state.openItem = 'ru' + app.uid('A'); render(); let from = await foot(10); app.up('A', 11); await until(() => box.scrollTop > from + 2, 6000); ok(`a slide put on screen brings the next one into view (${from} · ${box.scrollTop})`, box.scrollTop > from + 2);
      from = await foot(10); render(); await wait(80); const drawn = box.scrollTop; app.library(); await app.read('A'); await app.read('B'); await wait(5200); ok(`scrolled back, it stays there however often the page is drawn anew (${from} · ${drawn} · ${box.scrollTop})`, near(drawn, from) && near(box.scrollTop, from));
      from = await foot(11); app.up('A', 12); await until(() => box.scrollTop > from + 2, 6000); ok(`and the next slide put on screen does it again (${from} · ${box.scrollTop})`, box.scrollTop > from + 2); }
    box.scrollTop = 0; if (phone) click('phTab:' + was);
  }));
  await run('The slide on screen is marked where it is, also when another is switched off', () => atComputer(async app => {
    const was = state.phTab, phone = matchMedia(PH_QUERY).matches, song = app.songs.A, on = () => all('#slides .live[data-a^="go"]').map(e => e.dataset.a).join('|'), third = `go:ru${app.uid('A')},2`; if (phone) click('phTab:slides');
    app.put(['A']); await app.read('A'); app.up('A', 3); await wait(40); ok(`the third is on screen (${on()})`, on() === third);
    for (const [says, enabled] of [['off', false], ['on again', true]]) { app.songs.A = [song[0], { ...song[1], enabled }, song[2]]; app.library(); await app.read('A'); ok(`the second switched ${says}: the third is still the one marked (${on()})`, on() === third); }
    if (phone) click('phTab:' + was);
  }));
  await run('A switch somebody else has just switched is left as it is', () => atComputer(async app => {
    const L = () => REMOTE.parts.live, at = { bubbles: true, cancelable: true, button: 0, detail: 1 }, tab = state.tab, tracks = REMOTE.tracks, vid = 'aaaaaaaa-0000-4000-8000-000000000001';
    const sound = more => ({ audio: { ...REMOTE.parts.audio, track: 'Hymn.mp3', playing: true, paused: false, mute: false, ...more } }), film = more => ({ media: { announcements: null, media_playlist: null, showing: { id: vid }, video: { playing: true, position_ms: 0, duration_ms: 60000, loop: false, mute: false, volume: 80, ...more } } });
    REMOTE.tracks = ['Hymn.mp3']; app.take({ bin: { ...REMOTE.parts.bin, items: [...REMOTE.parts.bin.items, { id: vid, kind: 'video', name: 'Welcome.mp4', number: 2, fit: 'fill', loop: false }, { id: vid.replace(/1$/, '2'), kind: 'video', name: 'Goodbye.mp4', number: 3, fit: 'fill', loop: false }] } });
    const cont = document.createElement('button'); cont.id = 'contKey'; cont.dataset.a = 'continuous'; document.body.append(cont);      // the page draws it in one of its looks only
    app.take({ props: [{ name: 'Logo', clears_after: null, showing: false }] }); const M = REMOTE.parts.messages.find(m => !m.quick).name, T = REMOTE.parts.timers[0], P = 'Logo';
    const each = [['Audience', '#outAudience', on => ({ live: { ...L(), audience_on: on } }), 'audience on', 'audience off'], ['Stage', '#outStage', on => ({ live: { ...L(), stage_on: on } }), 'stage on', 'stage off'],
      ['a message', `#tabbody [data-a="message:${nameId('rm', M)}"]`, on => ({ live: { ...L(), message: on ? M : null } }), `message show ${M}`, `message hide ${(REMOTE.parts.messages.find(m => m.name === M) || {}).id || M}`, 'Messages'],
      ['a prop', `#tabbody [data-a="prop:${nameId('rp', P)}"]`, on => ({ live: { ...L(), props: on ? [P] : [] } }), `prop show ${P}`, `prop hide ${P}`, 'Props'],
      ['a timer', `#tabbody [data-a="timer:run,${T.id}"]`, on => ({ timers: REMOTE.parts.timers.map(t => t.id === T.id ? { ...t, running: on, started_at: on ? serverNow() : null } : t) }), `timer start ${T.name}`, `timer stop ${T.name}`, 'Timers'],
      ['the music', '#tabbody [data-a="audio:play"]', on => sound({ paused: !on }), 'audio pause', 'audio pause', 'Audio'], ['its sound', '#tabbody [data-a="audio:mute"]', on => sound({ mute: on }), 'audio mute on', 'audio mute off', 'Audio'],
      ['a video', '[data-a="video:play"]', on => film({ playing: on }), 'video play', 'video pause'], ['its sound', '[data-a="video:mute"]', on => film({ mute: on }), 'video mute on', 'video mute off'],
      ['Continuous', '#contKey', on => ({ live: { ...L(), continuous: on } }), 'continuous on', 'continuous off']];
    for (const [what, sel, parts, onSays, offSays, inTab] of each) { if (inTab) click('tab:' + inTab);
      // the click lands on the key that stands there as the finger lifts
      const press = mid => app.sends(async () => { q(sel).dispatchEvent(new PointerEvent('pointerdown', at)); if (mid) { mid(); await wait(20); } q(sel).dispatchEvent(new PointerEvent('pointerup', at)); q(sel).dispatchEvent(new MouseEvent('click', at)); if (state.sheet && state.sheet.cls === 'ph-ask-off') { if (mid) closeSheet(); else click('sheetBtn:0'); } });      // (a phone asks before it switches Audience or Stage off)
      for (const on of [true, false]) { app.take(parts(on)); await until(() => !!q(sel)); let sent = await press(() => app.take(parts(!on))); ok(`${what}, ${on ? 'off' : 'on'} under the finger, isn’t switched back (${sent})`, !sent); if (on) { const enter = repeat => q(sel).dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', repeat, bubbles: true, cancelable: true })), first = enter(false), again = enter(true); ok(`${what}: Enter presses it, held down only once (${first} · ${again})`, first && !again); } sent = await press(); ok(`${what}: the next press does what the key says then (${sent})`, sent === (on ? onSays : offSays)); } }
    // the video's keys are the video's that was on when they were pressed
    { const of = n => { const { media } = film({}); return { media: { ...media, showing: { id: vid.replace(/1$/, n) } } }; }, press = (k, mid) => app.sends(async () => { const sel = `[data-a="video:${k}"]`; q(sel).dispatchEvent(new PointerEvent('pointerdown', at)); app.take(mid); await wait(20); q(sel).dispatchEvent(new PointerEvent('pointerup', at)); q(sel).dispatchEvent(new MouseEvent('click', at)); });
      app.take(of(1)); await until(() => !!q('[data-a="video:play"]')); const fold = !q('[data-a="video:fwd1"]'); if (fold) click('vidFold');
      for (const [k, says] of [['play', 'video pause'], ['mute', 'video mute on'], ['fwd1', 'video seek 1']]) { app.take(of(1)); await wait(40); let sent = await press(k, of(1)); ok(`the video’s ${k}, with news during the press (${sent})`, sent === says); app.take(of(1)); await wait(40); sent = await press(k, of(2)); ok(`another video on by then: ${k} does nothing to it (${sent})`, !sent); } if (fold) { app.take(of(1)); await wait(40); click('vidFold'); } }
    // another message has gone up at the computer, and this page hasn't been told: Hide names the one it read, by its id
    { const [X, Y] = ['Parking', 'Nursery'].map((name, n) => ({ id: `d${n}000000-0000-4000-8000-000000000000`, name, text: name, showing: !n, leaves_after: null, quick: false })); click('tab:Messages'); app.take({ messages: [X, Y], live: { ...L(), message: X.name } }); await wait();
      let sent = await app.sends(() => click(`message:${nameId('rm', X.name)}`)); ok(`Hide is for the message it was read on (${sent})`, sent === `message hide ${X.id}`);
      app.take({ messages: [{ ...X, quick: true }, Y] }); await wait(); sent = await app.sends(() => A.messageQuick(['clear'])); ok(`and so is Take off (${sent})`, sent === `message hide ${X.id}`);
      app.take({ messages: [{ ...X, showing: false }, { ...Y, name: X.name, showing: true }] }); await wait(); sent = await app.sends(() => click(`message:${nameId('rm', X.name)}`)); ok(`of two with one name, for the one that is up (${sent})`, sent === `message hide ${Y.id}`);
      const i = REMOTE.sent.length; A.clear(['messages']); await wait(20); ok('Clear takes off whatever message is up', sentSince(i).includes('clear messages')); }
    // words typed over a message that is up, and news during the press on Change it
    { const D = { id: 'd2000000-0000-4000-8000-000000000000', name: 'Quick message', showing: true, leaves_after: null, quick: true }, stage = !!q('[data-a="msgTo:stage"]');
      for (const [what, to, field, k, up, says] of [['the screens', 'screens', '#quickMsg', 'messageQuick:show', text => ({ messages: [{ ...D, text }], live: { ...L(), message: D.name } }), 'message show --text '], ['the stage', 'stage', '#stageMsg', 'stageMsg:show', text => ({ live: { ...L(), stage_message: { on: true, text } } }), 'stage message ']]) {
        if (!stage && to === 'stage') continue; if (stage) click('msgTo:' + to); app.take(up('Old words')); await wait(); const f = q(field), had = f.value; f.focus(); f.value = 'New words'; f.dispatchEvent(new Event('input', { bubbles: true })); f.blur();
        const sel = `[data-a="${k}"]`, sent = await app.sends(async () => { q(sel).dispatchEvent(new PointerEvent('pointerdown', at)); app.take(up('Old words')); await wait(20); q(sel).dispatchEvent(new PointerEvent('pointerup', at)); q(sel).dispatchEvent(new MouseEvent('click', at)); });
        ok(`a message for ${what} is sent with the words typed (${had} · ${sent})`, had === 'Old words' && sent === says + 'New words'); app.take(up('New words')); await wait(); app.take(up('Others’ words')); await wait(); ok(`and once it is up, the field says what is up for ${what} (${q(field).value})`, q(field).value === 'Others’ words'); 
        // what is up is said beside them while other words stand in the field: as they are typed, after a no, and until the app answers
        { const send = REMOTE.socket.send, words = () => `${q(field).value} / ${(q('#msgOver span') || {}).textContent || ''}`, type = t => { const f = q(field); f.value = t; f.dispatchEvent(new Event('input', { bubbles: true })); }, news = () => { app.take({ live: { ...L() } }); return wait(); }; let how = 'no', late = null;
          REMOTE.socket.send = text => { const m = JSON.parse(text), answer = ok => remoteTake({ type: 'reply', id: m.id, reply: ok ? { ok, text: '', data: {} } : { ok, text: 'No.' } }); if (!/^(message|stage)$/.test(m.args[0])) return send(text); if (how === 'late') late = answer; else setTimeout(() => answer(how === 'yes'), 0); };
          try { type('Mine'); const typed = words(); click(k); await news(); const no = words(); how = 'late'; click(k); await news(); const slow = words(); ok(`${what}: while others are up, they are named beside the words typed (${typed} · ${no} · ${slow})`, [typed, no, slow].every(x => x === 'Mine / Others’ words'));
            late(true); await wait(); app.take(up('Theirs')); await wait(); ok(`replaced before this page saw them up: the field is what is up (${words()})`, words() === 'Theirs / ');
            how = 'yes'; type('Again'); click(k); await wait(); app.take(up('Again')); await wait(); app.take({ live: { ...L(), message: null, stage_message: null } }); await wait(); ok(`off by itself or at the computer: the words sent are there to send again (${words()})`, words() === 'Again / ');
            app.take(up('Again')); await wait(); click(k.replace('show', 'clear')); await wait(); app.take({ live: { ...L(), message: null, stage_message: null } }); await wait(); ok(`taken off here, the field is empty (${words()})`, words() === ' / ');
          } finally { REMOTE.socket.send = send; } } }
      if (stage) click('msgTo:screens'); state.quickDraft = state.stageDraft = state.quickSent = state.stageSent = ''; }
    { const parts = each[0][2], sel = '#outAudience'; app.take(parts(true)); q(sel).dispatchEvent(new PointerEvent('pointerdown', at)); app.take(parts(false)); await wait();      // a press dragged off its key, and the key used from the keyboard afterwards
      const sent = await app.sends(() => q(sel).click()); ok(`a press that came to nothing isn’t held against the keyboard (${sent})`, sent === 'audience on');
      app.take(parts(true)); q(sel).dispatchEvent(new PointerEvent('pointerdown', at)); document.body.dispatchEvent(new PointerEvent('pointerup', at)); app.take(parts(false)); await wait(); const told = await app.sends(() => { key('F13'); A.out(['audience']); }); ok(`nor against a key that switches with no click (${told})`, told === 'audience on'); q(sel).dispatchEvent(new PointerEvent('pointercancel', at)); }
    cont.remove(); REMOTE.tracks = tracks; click('tab:' + tab);
  }));
  await run('A tap shows what was pressed, or nothing', () => atComputer(async app => {
    const at = { bubbles: true, cancelable: true, button: 0, detail: 1 }, tile = (k, n) => `[data-a="go:ru${app.uid(k)},${n}"]`, aim = (k, n) => app.go(k, n + 1), ev = (sel, C, type, more) => q(sel).dispatchEvent(new C(type, { ...at, ...more }));
    // the click lands on what stands there as the finger lifts: `on`
    const tap = async (sel, mid, on = sel) => { const i = REMOTE.sent.length; ev(sel, PointerEvent, 'pointerdown'); if (mid) await mid(); ev(on, PointerEvent, 'pointerup'); ev(on, MouseEvent, 'click'); await wait(20); return sentSince(i).filter(x => /^(go|next|previous|clear|macro|media) ?/.test(x)).join('|'); };
    app.put(['A', 'B']); await app.read('A'); await app.read('B');
    let sent = await tap(tile('A', 1), async () => { app.put(['B', 'A']); await app.read('A'); await app.read('B'); }, tile('B', 1)); ok(`another slide has come under the finger: nothing goes up (${sent})`, !sent);
    sent = await tap(tile('B', 1)); ok(`the next tap shows it (${sent})`, sent === aim('B', 1));
    const other = async words => { app.songs.A = app.songs.A.map((s, n) => n === 1 ? { ...s, words } : s); app.library(); await app.read('A'); };
    sent = await tap(tile('A', 1), () => other('A changed')); ok(`the same key with other words: nothing goes up (${sent})`, !sent); sent = await tap(tile('A', 1)); ok(`the next tap shows it (${sent})`, sent === aim('A', 1));
    { const el = q(tile('A', 1)); sent = await tap(tile('A', 1), () => { const e = q(tile('A', 1)); e.replaceWith(e.cloneNode(true)); }); ok(`the same slide drawn anew goes up (${sent})`, sent === aim('A', 1) && q(tile('A', 1)) !== el); }
    { const i = REMOTE.sent.length; ev('#slides', PointerEvent, 'pointerdown'); ev(tile('A', 0), PointerEvent, 'pointerup'); ev(tile('A', 0), MouseEvent, 'click'); await wait(20); ok('a slide that has come where nothing was pressed doesn’t go up', !sentSince(i).some(x => /^go /.test(x))); }
    // Clear, Next and Previous go through, whatever they say by now
    for (const [sel, says] of [...new Set(all('[data-a^="clear:"]').map(e => e.dataset.a))].map(a => [`[data-a="${a}"]`, `clear ${a.slice(6)}`]).concat([['[data-a="step:1"]', 'next'], ['[data-a="step:-1"]', 'previous']])) { REMOTE.lastStep = 0; await stepped(); let was, now;
      sent = await tap(sel, () => { was = q(sel); now = was.cloneNode(true); now.append(' other words'); was.replaceWith(now); }); if (now.isConnected) now.replaceWith(was); ok(`${says} goes through with other words under the finger (${sent})`, sent.startsWith(says)); }
    // also when the press began just beside them
    for (const [sel, says] of [['[data-a="clear:all"]', 'clear all'], ['[data-a="clear:slide"]', 'clear slide'], ['[data-a="step:1"]', 'next'], ['[data-a="step:-1"]', 'previous']]) { REMOTE.lastStep = 0; await stepped(); const i = REMOTE.sent.length; ev('#layers', PointerEvent, 'pointerdown'); ev('#layers', PointerEvent, 'pointerup'); ev(sel, MouseEvent, 'click'); await wait(20); sent = sentSince(i).join('|'); ok(`${says} goes through from a tap beside it (${sent})`, sent.startsWith(says)); }
    await stepped();
    // with no press behind it: a screen reader, a press before the page was there, one cancelled or long over, and the keyboard
    const bare = async (how, sel = tile('A', 2)) => { const i = REMOTE.sent.length; how(sel); await wait(20); return sentSince(i).filter(x => /^go /.test(x)).join('|'); }, lone = sel => ev(sel, MouseEvent, 'click');
    pressed = null; sent = await bare(lone); ok(`a click with no press shows its slide (${sent})`, sent === aim('A', 2));
    ev(tile('A', 0), PointerEvent, 'pointerdown'); ev(tile('A', 0), PointerEvent, 'pointercancel'); sent = await bare(lone); ok(`and after a press that was cancelled (${sent})`, sent === aim('A', 2));
    ev(tile('A', 0), PointerEvent, 'pointerdown'); ev('#slides', PointerEvent, 'pointerup'); sent = await bare(sel => q(sel).click()); ok(`and by the keyboard after one dragged off its key (${sent})`, sent === aim('A', 2));
    ev(tile('A', 0), PointerEvent, 'pointerdown'); ev('#slides', PointerEvent, 'pointerup'); await wait(1050); sent = await bare(lone); ok(`and later (${sent})`, sent === aim('A', 2));
    // a mouse: its click goes to the element it pressed and let go of, or to nothing when that has been replaced meanwhile
    { const mouse = async (sel, mid) => { const el = q(sel), m = { ...at, pointerType: 'mouse' }, i = REMOTE.sent.length; el.dispatchEvent(new PointerEvent('pointerdown', m)); el.focus(); await mid(); (el.isConnected ? el : document.body).dispatchEvent(new PointerEvent('pointerup', m)); (el.isConnected ? el : document.body).dispatchEvent(new MouseEvent('click', m)); await wait(20); return sentSince(i).filter(x => /^go /.test(x)).join('|'); };
      const news = async (n = 4) => { for (let k = 0; k < n; k++) { app.take({ live: { ...REMOTE.parts.live, stream: k }, timers: REMOTE.parts.timers.map(t => ({ ...t })) }); app.library(); await wait(100); } };
      sent = await mouse(tile('A', 1), news); ok(`a slide pressed with a mouse while news comes every 100 ms goes up (${sent})`, sent === aim('A', 1)); await app.read('A'); await app.read('B');
      const song = app.songs.A, change = slides => async () => { app.songs.A = slides; app.library(); await news(2); await app.read('A'); }, first = { id: app.slide('A', 0), group: 'Intro', words: 'A 0' };
      sent = await mouse(tile('A', 1), change([first, ...song])); ok(`one put in before it meanwhile: still the slide pressed (${sent})`, sent === aim('A', 1)); ok(`and the page is drawn then (${app.words('A')})`, !!q(tile('A', 3)));
      sent = await mouse(tile('A', 2), change([first, song[0], song[2]])); ok(`the slide pressed deleted meanwhile: nothing goes up (${sent})`, !sent);
      sent = await mouse(tile('A', 1), change([first, { ...song[0], words: 'Other words' }, song[2]])); ok(`given other words meanwhile: nothing goes up (${sent})`, !sent);
      app.songs.A = song; app.library(); await app.read('A'); await wait(40); }
    // a press that gives neither a release nor a click: the page is drawn all the same
    { const song = app.songs.A, shows = async words => { app.songs.A = [{ ...song[0], words }, ...song.slice(1)]; app.library(); await app.read('A'); await wait(40); return q(tile('A', 0)).textContent.includes(words); }, down = more => ev(tile('A', 0), PointerEvent, 'pointerdown', { pointerType: 'mouse', ...more });
      down({ button: 2 }); ok('the right button holds nothing', await shows('Right'));
      down({ ctrlKey: true }); ok('(the main one does)', !(await shows('Main'))); ev(tile('A', 0), MouseEvent, 'contextmenu'); closeMenu(); await wait(40); ok('a menu ends the press', q(tile('A', 0)).textContent.includes('Main'));
      down(); const held = !(await shows('Held')); Object.defineProperty(document, 'hidden', { value: true, configurable: true }); try { document.dispatchEvent(new Event('visibilitychange')); } finally { delete document.hidden; } await wait(40); ok('and so does leaving the page', held && q(tile('A', 0)).textContent.includes('Held'));
      down(); const rests = !(await shows('Rests')); await wait(1700); ok('and one that never ends holds the page for a moment only', rests && q(tile('A', 0)).textContent.includes('Rests'));
      ev(tile('A', 0), PointerEvent, 'pointercancel'); app.songs.A = song; app.library(); await app.read('A'); await wait(40); }
    // held longer than the page waits, it is drawn under the finger: the click then counts only for what was pressed
    { const song = app.songs.A, long = async (sel, mid) => { const i = REMOTE.sent.length, el = q(sel); ev(sel, PointerEvent, 'pointerdown'); await mid(); await wait(1600); const anew = !el.isConnected || q(sel) !== el; ev(sel, PointerEvent, 'pointerup'); ev(sel, MouseEvent, 'click'); await wait(20); if (state.sheet) closeSheet(); return [anew, sentSince(i).filter(x => /^(go|audience) /.test(x)).join('|')]; }, news = slides => async () => { app.songs.A = slides; app.library(); await app.read('A'); };
      let [anew, sent] = await long(tile('A', 1), news([{ ...song[0], words: 'A 1 mended' }, ...song.slice(1)])); ok(`a click after 1.5 s: the slide still there goes up (${anew} · ${sent})`, anew && sent === aim('A', 1));
      [anew, sent] = await long(tile('A', 1), news([{ id: app.slide('A', 0), group: 'Intro', words: 'A 0' }, ...song])); ok(`another in its place: nothing goes up (${anew} · ${sent})`, anew && !sent);
      const L = REMOTE.parts.live, aud = on => app.take({ live: { ...L, audience_on: on } }); for (const on of [false, true]) { aud(on); await wait(40); [, sent] = await long('#outAudience', async () => aud(!on)); ok(`Audience switched ${on ? 'off' : 'on'} meanwhile: it is left so (${sent})`, !sent && state.audience === !on); }
      app.take({ live: L }); app.songs.A = song; app.library(); await app.read('A'); await wait(40); }
    // a finger's press is its own: neither a second finger, nor the keyboard, nor the computer's clock being set ends it
    { const down = (sel, id) => ev(sel, PointerEvent, 'pointerdown', { pointerId: id, pointerType: 'touch' }), up = (sel, id) => ev(sel, PointerEvent, 'pointerup', { pointerId: id, pointerType: 'touch' }), go = async f => { const i = REMOTE.sent.length; await f(); await wait(20); return sentSince(i).filter(x => /^go /.test(x)).join('|'); };
      const node = q(tile('A', 1)); down(tile('A', 1), 7); down(tile('B', 2), 8); up(tile('B', 2), 8); render(); await wait(450); const stood = node.isConnected; sent = await go(() => { up(tile('A', 1), 7); if (stood) ev(tile('A', 1), MouseEvent, 'click'); }); ok(`a second finger comes and goes: the first one’s slide goes up (${stood} · ${sent})`, stood && sent === aim('A', 1));
      down(tile('A', 1), 9); up(tile('A', 1), 9); key('Shift'); q('#outStage').click(); sent = await go(() => ev(tile('B', 1), MouseEvent, 'click')); ok(`a key used from the keyboard before the finger’s click: that still shows only what was pressed (${sent})`, !sent); if (state.sheet) closeSheet();
      const clock = Date.now; down(tile('A', 1), 10); up(tile('A', 1), 10); sent = await go(() => { try { Date.now = () => clock() + 5000; ev(tile('B', 1), MouseEvent, 'click'); } finally { Date.now = clock; } }); ok(`nor does the clock set forward let another slide up (${sent})`, !sent); await wait(450); }
    // Enter on a slide reached with Tab, while a finger rests on another key: nothing is drawn meanwhile, and the slide's number is another's by now
    { const song = app.songs.A, first = { id: app.slide('A', 0), group: 'Intro', words: 'A 0' }, hold = async slides => { const el = q(tile('A', 1)); key('Tab'); el.focus(); ev('#outStage', PointerEvent, 'pointerdown', { pointerId: 21, pointerType: 'touch' }); app.songs.A = slides; app.library(); await app.read('A'); const old = app.words('A') !== all('#slides [data-a^="go:ru' + app.uid('A') + '"] .ph-words').map(e => e.textContent).join('|');
        const i = REMOTE.sent.length; el.click(); await wait(20); const sent = sentSince(i).filter(x => /^go /.test(x)).join('|'); ev('#outStage', PointerEvent, 'pointercancel', { pointerId: 21, pointerType: 'touch' }); await wait(40); app.songs.A = song; app.library(); await app.read('A'); return [old, sent]; };
      let [old, sent] = await hold([first, ...song]); ok(`Enter on a slide with a finger on another key, one put in before it: that slide (${old} · ${sent})`, old && sent === aim('A', 1));
      [old, sent] = await hold([song[0], song[2]]); ok(`deleted: nothing goes up (${old} · ${sent})`, old && !sent); }
    // a key named by its place in a list: Edit on a slide, and a song found, with a slide put in before it during the press
    { const song = app.songs.A, first = { id: app.slide('A', 0), group: 'Intro', words: 'A 0' }, had = [A.editSlide, A.findSong, A.menu]; let got = ''; A.editSlide = A.menu = args => { got = args.join(); }; A.findSong = ([id, k]) => { const s = songById(id); got = s ? slideWords(s.slides[k]) : 'no such song'; };
      const find = words => { q('#find').value = words; renderFind(); }, press = async (sel, mid) => { got = ''; const el = q(sel); el.dispatchEvent(new PointerEvent('pointerdown', at)); app.songs.A = [first, ...song]; app.library(); await app.read('A'); if (mid) mid(); el.dispatchEvent(new PointerEvent('pointerup', at)); (el.isConnected ? el : document.body).dispatchEvent(new MouseEvent('click', at)); await wait(40); const did = got; app.songs.A = song; app.library(); await app.read('A'); await wait(40); return did; }, K = 'ru' + app.uid('A');
      try { let did = await press(`#slides [data-a="editSlide:${K},1"]`); ok(`Edit is for the slide it was pressed on (${did})`, did === `${K},2`);
        if (q(`#slides [data-a="menu:slide,${K},1"]`)) { did = await press(`#slides [data-a="menu:slide,${K},1"]`); ok(`and so is More (${did})`, did === `slide,${K},2`); }
        find(song[1].words); const row = all('#found [data-a^="findSong:"]').find(e => e.dataset.a.endsWith(',1')); did = row ? await press(`#found [data-a="${row.dataset.a}"]`, renderFind) : 'no such row'; ok(`a slide found is still that slide (${did})`, !!row && did === song[1].words);
      } finally { [A.editSlide, A.findSong, A.menu] = had; find(''); } }
    // the tile of a slide sung again goes by its place in the order sung: that is changed under the press
    { const s = app.deck('A').song, order = (...n) => { s.arrangements = [{ id: 'x', groups: n.map(k => `Verse ${k}`) }]; s.arrangement = 'x'; deckCache = null; render(); }, again = n => `#slides [data-a="goAt:ru${app.uid('A')},${n}"]`;      /* the tile; the phone's list has a key of the same action for each slide */
      order(1, 2, 1); sent = await tap(again(2)); ok(`a verse sung again goes up (${sent})`, sent === aim('A', 0));
      const el = q(again(2)); el.dispatchEvent(new PointerEvent('pointerdown', at)); order(1, 2, 3, 1); const i = REMOTE.sent.length; el.dispatchEvent(new PointerEvent('pointerup', at)); el.dispatchEvent(new MouseEvent('click', at)); await wait(20); sent = sentSince(i).filter(x => /^go /.test(x)).join('|'); ok(`and with another verse at its place in the order by then, still that one (${sent})`, sent === aim('A', 0));
      s.arrangements = []; s.arrangement = null; deckCache = null; render(); }
    // ordinary taps while the time and the stream redraw the page
    // (the click goes where a browser sends a mouse's: to the element pressed, or to nothing when that is gone)
    { let got = 0; const tap = async (sel, mid) => { const el = q(sel), on = () => el.isConnected ? el : document.body, i = REMOTE.sent.length; el.dispatchEvent(new PointerEvent('pointerdown', at)); await mid(); on().dispatchEvent(new PointerEvent('pointerup', at)); on().dispatchEvent(new MouseEvent('click', at)); await wait(20); return sentSince(i).filter(x => /^go /.test(x)).join('|'); };
      for (let n = 0; n < 100; n++) { const L = REMOTE.parts.live; sent = await tap(tile(n % 2 ? 'A' : 'B', n % 3), async () => { app.take({ live: { ...L, stream: n }, timers: REMOTE.parts.timers.map(t => ({ ...t })) }); render(); await wait(1); }); if (sent === aim(n % 2 ? 'A' : 'B', n % 3)) got++; } ok(`a hundred taps while the page is drawn anew: none lost (${got})`, got === 100); }
  }));
  // A verse that goes up raises the library's revision, and with it the page read every item again: its list stood empty meanwhile and came back at its top.
  await run('The list stays where it is when a verse goes up', () => atComputer(async app => {
    const at = { bubbles: true, cancelable: true, button: 0, detail: 1 }, box = $('slides'), tab = state.phTab, L = () => REMOTE.parts.live, titles = { P: 'John 3:1-20', Q: 'Esther 8:9-10' };
    const verses = (k, n) => Array.from({ length: n }, (_, i) => ({ id: `${k}${i + 1}`, group: `Verse ${i + 1}`, words: `${k} ${i + 1}` }));
    app.songs.P = verses('P', 20); app.songs.Q = verses('Q', 2); app.songs.A = verses('A', 12);
    let split = 5; const items = list => list.map((k, n) => titles[k] ? { item: n + 1, uid: app.uid(k), kind: 'passage', title: titles[k], text: titles[k], bibles: ['kjv'], missing: false } : { item: n + 1, uid: app.uid(k), id: app.sid(k), number: n + 1, kind: 'song', title: k, missing: false });
    const put = (list, more) => { app.order = list; app.take({ playlist: { ...REMOTE.parts.playlist, rev: `${9000 + ++rev}-1`, live_item: null, items: items(list) }, ...more }); };
    const tile = (k, n) => q(`#slides [data-a="go:ru${app.uid(k)},${n}"]`), frames = async () => { await wait(60); await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); await wait(20); };
    const show = async e => { e.scrollIntoView({ block: 'center' }); await frames(); return box.scrollTop; }, asked = i => sentSince(i).filter(x => x.startsWith('slides ')), gone = i => sentSince(i).filter(x => /^go /.test(x)).join('|');
    // a finger: the click goes to what stands at that place as it lifts
    const finger = async (e, mid) => { const i = REMOTE.sent.length, r = e.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2, here = () => document.elementFromPoint(x, y) || document.body;
      here().dispatchEvent(new PointerEvent('pointerdown', at)); if (mid) await mid(); here().dispatchEvent(new PointerEvent('pointerup', at)); here().dispatchEvent(new MouseEvent('click', at)); await wait(20); return gone(i); };
    const up = async (k, n) => { app.take({ live: { ...L(), live: { song: titles[k] || k, slide: n + 1, slides: app.songs[k].length, words: `${k} ${n + 1}`, kind: titles[k] ? 'passage' : 'song', id: titles[k] ? null : app.sid(k) }, live_item: app.order.indexOf(k) + 1 } }); await frames(); };
    phGo('slides');
    try {
      put(['A', 'P', 'B', 'Q'], { passages: { split } }); for (const k of 'APBQ') await app.read(k);
      let top = await show(tile('P', 10)), i = REMOTE.sent.length; ok(`the list is long enough to scroll (${top})`, top > 200);
      // a verse goes up, and the library's new revision comes; the app takes its time
      await up('P', 10); top = box.scrollTop; app.held = []; app.library(); const place = box.scrollTop, words = app.words('P'); await wait(100);
      ok(`a passage is not asked for again (${asked(i).join('|')})`, !asked(i).includes('slides item 2')); ok('its verses stand there all the while', words === app.songs.P.map(s => s.words).join('|')); ok(`the list keeps its place (${top}, ${place}, ${box.scrollTop})`, place === top && box.scrollTop === top);
      let sent = tile('P', 11) ? await finger(tile('P', 11)) : 'no such verse there'; ok(`and a tap just after shows the verse pressed (${sent})`, sent === `go --aim ${app.uid('P')} 12`);
      app.release(); await app.read('A'); await app.read('P'); await frames(); ok(`also once the songs are read (${top}, ${box.scrollTop})`, box.scrollTop === top);
      // a real tap leaves the keyboard on the slide, and Chrome says that it is gone while the list is being replaced, half empty
      for (const [k, n] of [['P', 10], ['Q', 1], ['A', 7]]) { await show(tile(k, n)); await up(k, n); tile(k, n).focus({ preventScroll: true }); const at = box.scrollTop, had = document.activeElement === tile(k, n); app.library(); const now = box.scrollTop; for (const x of 'APBQ') await app.read(x); await frames();
        ok(`${k} ${n + 1} tapped, and the library's news: the list keeps its place (${at}, ${now}, ${box.scrollTop})`, had && now === at && box.scrollTop === at); }
      await show(tile('P', 12)); sent = await finger(tile('P', 12), async () => { app.held = []; app.library(); await wait(60); }); ok(`with the finger down as it comes, the verse pressed goes up (${sent})`, sent === `go --aim ${app.uid('P')} 13`); app.release(); await app.read('A'); await app.read('P');
      // a song is read again: it shows what it had, and a tap sends nothing until it is read
      top = await show(tile('A', 7)); app.held = []; app.library(); await wait(60); ok(`a song keeps its slides while it is read again (${app.words('A').split('|').length})`, app.words('A') === app.songs.A.map(s => s.words).join('|')); ok(`and the list its place (${top}, ${box.scrollTop})`, box.scrollTop === top);
      const aim = [state.openItem, REMOTE.lined]; state.openItem = 'ru' + app.uid('B'); sent = tile('A', 7) ? await finger(tile('A', 7)) : ''; ok(`a tap on it sends nothing yet (${sent})`, !sent); ok('and Next is still for the item that was open', state.openItem === 'ru' + app.uid('B')); [state.openItem, REMOTE.lined] = aim;
      { const had = state.openItem; state.openItem = 'ru' + app.uid('A'); render(); sent = await app.enter(); ok(`nor does Enter (${sent})`, !sent); state.openItem = had; render(); }
      { const node = tile('A', 7); app.release(); await app.read('A'); ok('read, and the same as before: nothing is drawn anew', !!node && tile('A', 7) === node); await frames(); } ok(`the place is kept (${top}, ${box.scrollTop})`, box.scrollTop === top); sent = await finger(tile('A', 7)); ok(`and a tap shows the slide (${sent})`, sent === `go --aim ${app.uid('A')} 8`);
      // a slide put in before the one on screen: its words are the app's, not those of the slide that had its number
      await up('A', 3); const old = app.songs.A; app.held = []; app.songs.A = [{ id: 'A0', group: 'Intro', words: 'A 0' }, ...old]; app.take({ live: { ...L(), live: { ...L().live, slide: 5, slides: 13, words: 'A 4' } } }); app.library(); await wait(60);
      ok(`what is on screen is not read from the slides it had (${state.on && slideWords(state.on.slide)})`, !!state.on && slideWords(state.on.slide) === 'A 4'); app.release(); await app.read('A'); ok(`then the new slides are there (${app.words('A').slice(0, 9)})`, app.words('A').startsWith('A 0|A 1')); ok(`and the one on screen is marked (${state.live && state.live.q})`, !!state.live && state.live.q === 4); app.songs.A = old; app.library(); await app.read('A');
      app.take({ live: { ...L(), live: null, live_item: null } }); await frames();
      // the end of the list
      box.scrollTop = box.scrollHeight; await frames(); top = box.scrollTop; app.take({ timers: REMOTE.parts.timers.map(t => ({ ...t })) }); render(); await frames(); ok(`the list’s end stays there as it is drawn anew (${top}, ${box.scrollTop})`, top > 200 && box.scrollTop === top);
      // the slide on screen at the foot of the view, the next below it: a drawing anew doesn't pull the list to it again
      await show(tile('P', 5)); await up('P', 5); box.scrollTop += tile('P', 5).getBoundingClientRect().bottom - box.getBoundingClientRect().bottom + 1; await frames(); top = box.scrollTop; app.take({ timers: REMOTE.parts.timers.map(t => ({ ...t })) }); render(); await frames(); ok(`nor to the slide on screen (${top}, ${box.scrollTop})`, box.scrollTop === top);
      app.take({ live: { ...L(), live: null, live_item: null } });
      // what must be read again: another split, another passage in its place, and by the revision with an app that sends no `passages`
      i = REMOTE.sent.length; app.held = []; app.songs.P = verses('S', 4); app.take({ passages: { split: ++split } }); await wait(60); ok('split another way, its old verses go at once', !tile('P', 1)); app.release(); await app.read('P'); ok(`and it is read again (${app.words('P')})`, app.words('P') === 'S 1|S 2|S 3|S 4' && asked(i).includes('slides item 2'));
      titles.P = 'Psalms 23:1-4'; app.songs.P = verses('Z', 4); app.held = []; put(['A', 'P', 'B', 'Q']); await wait(60); i = REMOTE.sent.length; if (tile('P', 1)) await finger(tile('P', 1)); ok(`another passage under the same item: a tap on the old verses sends nothing (${gone(i)})`, !gone(i)); app.release(); await app.read('P'); await wait(60); ok(`and the new one’s are shown (${app.words('P')})`, app.words('P') === 'Z 1|Z 2|Z 3|Z 4');
      app.take({ passages: null }); await app.read('P'); i = REMOTE.sent.length; app.songs.P = verses('Y', 4); app.library(); await app.read('P'); await wait(60); ok(`an app that sends no word of its passages: read again by the revision (${app.words('P')})`, app.words('P') === 'Y 1|Y 2|Y 3|Y 4');
      // All Songs: the song open there
      app.songs.X = verses('X', 30); allSongs(); await until(() => !!REMOTE.library && librarySongs().length === 2); const open = () => (decks()[0] || {}).key, x = n => q(`#slides [data-a="go:${open()},${n}"]`), read = () => until(() => decks()[0] && decks()[0].song.loaded && !REMOTE.waiting.size);
      click(`openSong:${librarySongs().find(s => s.title === 'X').id}`); await read(); phGo('slides'); top = await show(x(20)); ok(`a song in All Songs is long enough to scroll (${top})`, top > 200); app.held = []; app.library(); await wait(60); ok(`it keeps its slides while the library is read again (${decks()[0].slides.length})`, decks()[0].slides.length === 30 && box.scrollTop === top);
      sent = x(20) ? await finger(x(20)) : ''; ok(`a tap sends nothing yet (${sent})`, !sent); app.release(); await read(); await frames(); ok(`the place is kept (${top}, ${box.scrollTop})`, box.scrollTop === top); sent = await finger(x(20)); ok(`and a tap shows the slide (${sent})`, sent === `go ${app.sid('X')} 21`);
    } finally { app.release(); app.take({ passages: null }); box.scrollTop = 0; if (tab) phGo(tab); }
  }));
  await run('While a song is read again its old slides are only looked at', () => atComputer(async app => {
    const tab = state.phTab, box = $('slides'), a = 'ru' + app.uid('A'), at = (k, n) => q(`#slides [data-a="go:ru${app.uid(k)},${n}"]`), frames = async () => { await wait(60); await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); await wait(20); };
    const verses = (k, n) => Array.from({ length: n }, (_, i) => ({ id: `${k}${i + 1}`, group: `Verse ${i + 1}`, words: `${k} ${i + 1}` })), show = async (k, n, block = 'center') => { at(k, n).scrollIntoView({ block }); await frames(); return box.scrollTop; };
    const up = async (k, n) => { app.take({ live: { ...REMOTE.parts.live, live: { id: app.sid(k), kind: 'song', number: 1, song: k, slide: n + 1, slides: app.songs[k].length, words: app.songs[k][n].words }, live_item: app.order.indexOf(k) + 1 } }); await frames(); };
    const again = async () => { app.held = []; app.library(); await wait(60); const during = box.scrollTop; app.release(); for (const k of app.order) await app.read(k); await frames(); return during; };
    app.songs.A = verses('A', 20); app.songs.B = verses('B', 24); app.put(['A', 'B']); app.library(); await app.read('A'); await app.read('B'); phGo('slides');
    const sock = REMOTE.socket, send = sock.send; sock.send = text => { const m = JSON.parse(text); if (['next', 'previous', 'clear'].includes((m.args || [])[0])) setTimeout(() => remoteTake({ type: 'reply', id: m.id, reply: { ok: true, text: '' } }), 0); else send(text); };
    try {
      // every way to a slide's number, with a slide put in before them; and what works without one
      state.openItem = a; render(); pickSlide(a, 2); app.held = []; app.songs.A = [{ id: 'A0', group: 'Intro', words: 'A 0' }, ...app.songs.A]; app.library(); await wait(60); const i = REMOTE.sent.length, goes = () => sentSince(i).filter(x => /^go /.test(x)).join('|');
      runKeyAction('showSelected'); await wait(); ok(`a slide picked before stays picked, and Enter shows none (${goes()})`, !goes() && state.picked.set.join() === '2'); state.picked = { deck: null, set: [] };
      for (const f of [() => runKeyAction('showSelected'), () => runKeyAction('first'), () => runKeyAction('last'), () => A.goAt([a, 2]), () => go(a, null, 2)]) { f(); await wait(); } setCue(a, null, 2); runKeyAction('showSelected'); await wait(); ok('one marked there waits with its mark', !!state.cue && state.cue.s === 2); state.cue = null; ok(`Enter, First, Last, a tap: slides with no lasting id aren't sent for (${goes()})`, !goes());
      for (const [says, f] of [['next', () => step(1)], ['previous', () => step(-1)], ['clear slide', () => click('clear:slide')]]) { REMOTE.lastStep = 0; await stepped(); const n = REMOTE.sent.length; f(); await wait(20); ok(`${says} works as ever (${sentSince(n).join('|')})`, sentSince(n).some(x => x.startsWith(says))); } await stepped();
      app.release(); await app.read('A'); await app.read('B'); await wait(300); ok(`and nothing goes up later by itself (${goes()})`, !goes()); const sent = await app.tap('A', 2); ok(`read again, a tap has the number of now (${sent})`, sent === `go --aim ${app.uid('A')} 3`);
      app.take({ live: { ...REMOTE.parts.live, live: null, live_item: null } }); await frames();
      // scrolled by hand between two verses: the next verse and the library's change leave the list there
      await show('A', 3); await up('A', 3); let top = await show('B', 5), during = await again(); ok(`scrolled away from the verse on screen, the list stays (${top}, ${during}, ${box.scrollTop})`, top > 200 && during === top && box.scrollTop === top); await up('A', 4); during = await again(); ok(`also as the next verse goes up (${top}, ${during}, ${box.scrollTop})`, during === top && box.scrollTop === top);
      // the last item, at its last verses
      await up('B', 22); top = await show('B', 23, 'end'); during = await again(); ok(`the last item’s last verse stays in its place (${top}, ${during}, ${box.scrollTop})`, during === top && box.scrollTop === top); box.scrollTop = box.scrollHeight; await frames(); top = box.scrollTop; during = await again(); ok(`and the list its end (${top}, ${during}, ${box.scrollTop})`, during === top && box.scrollTop === top);
      // on a phone a slide put on screen still brings the next one into view, once
      if (matchMedia(PH_QUERY).matches) { const foot = async n => { at('B', n).scrollIntoView({ block: 'end' }); box.scrollTop += 4; await frames(); return box.scrollTop; }; let from = await foot(10); await up('B', 10); ok(`a slide put on screen brings the next one into view (${from}, ${box.scrollTop})`, box.scrollTop > from + 2);
        from = await foot(10); await again(); ok(`scrolled back, the list stays there (${from}, ${box.scrollTop})`, box.scrollTop === from); from = await foot(11); await up('B', 11); ok(`and the next one put on screen does it again (${from}, ${box.scrollTop})`, box.scrollTop > from + 2); }
      // the count beside a song in All Songs is of slides that were read
      allSongs(); await until(() => !!REMOTE.library && librarySongs().length === 2); const y = () => librarySongs().find(s => s.title === 'Y'), row = () => { const e = q(`#left [data-a="openSong:${y().id}"] .meta`); return e && e.textContent; }, read = () => until(() => y().loaded && !REMOTE.waiting.size);
      click(`openSong:${y().id}`); await read(); await wait(40); const had = row(); app.held = []; app.library(); await wait(60); const then = row(); app.release(); await read(); await wait(60); ok(`a song’s count is not said while it is read again (${had}, ${then}, ${row()})`, had === '3' && then === '' && row() === '3');
    } finally { sock.send = send; app.release(); box.scrollTop = 0; if (tab) phGo(tab); }
  }));
  // Chrome on Android makes a press of half a second a long one: a contextmenu, and no click as the finger lifts
  await run('A finger held on a key lets go of it as after a tap', () => atComputer(async app => {
    const was = state.phTab, phone = matchMedia(PH_QUERY).matches, tile = n => q(`#slides [data-a="go:ru${app.uid('A')},${n}"]`), shown = sel => all(sel).find(e => e.getClientRects().length); app.still = true;
    if (phone) click('phTab:slides'); else $('transport').style.display = 'grid'; app.put(['A', 'B']); await app.read('A'); await app.read('B'); const song = app.songs.A;
    const under = ([x, y]) => document.elementFromPoint(x, y) || document.body, middle = el => { const r = el.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; };
    // a finger's release is told to the key it pressed, wherever it is by then; one taken off the page meanwhile is told of nothing, and what stands there is
    const held = async (el, { by = 'touch', button = 0, long = true, mid, to, cancel, click: after } = {}) => { el.scrollIntoView({ block: 'nearest' }); await wait(20); const from = middle(el), i = REMOTE.sent.length, at = ([x, y], more) => ({ bubbles: true, cancelable: true, button, pointerId: 31, pointerType: by, clientX: x, clientY: y, ...more }), on = () => el.isConnected ? el : under(from);
      const touch = (type, [x, y]) => by === 'touch' && el.dispatchEvent(Object.assign(new Event(type, { bubbles: true, cancelable: true }), { changedTouches: [{ identifier: 31, clientX: x, clientY: y }], touches: type === 'touchend' ? [] : [{}] }));
      el.dispatchEvent(new PointerEvent('pointerdown', at(from))); touch('touchstart', from); if (long) el.dispatchEvent(new PointerEvent('contextmenu', at(from))); if (mid) await mid(); const end = to ? to() : from;
      on().dispatchEvent(new PointerEvent(cancel ? 'pointercancel' : 'pointerup', at(end))); touch(cancel ? 'touchcancel' : 'touchend', end); if (after !== undefined) { await wait(after); under(end).dispatchEvent(new MouseEvent('click', at(end, { detail: 1 }))); } await wait(40);
      return sentSince(i).filter(x => /^(go|next|previous|clear)( |$)/.test(x)).join('|'); };
    const rest = async () => { app.up('A', 3); await stepped(); await wait(460); REMOTE.lastStep = 0; }, keys = [['Next', () => shown('[data-a="step:1"]'), x => /^next[^|]*$/.test(x)], ['Previous', () => shown('[data-a="step:-1"]'), x => /^previous[^|]*$/.test(x)], ['Clear', () => shown('[data-a^="clear:"]'), x => /^clear [^|]*$/.test(x)], ['a slide', () => tile(1), x => x === app.go('A', 2)]], tab = to => phone && click('phTab:' + to);
    for (const [name, el, right] of keys) { let sent; tab(name === 'Clear' ? 'live' : 'slides'); if (phNew() && name === 'Clear') { app.up('A', 3); await wait(60); }
      await wait(60); ok(`(${name} is there)`, !!el()); const other = () => name === 'a slide' ? tile(0) : name === 'Clear' ? all('[data-a^="clear:"]').find(e => e.getClientRects().length && e.dataset.a !== el().dataset.a) : tile(1);
      await rest(); sent = await held(el()); ok(`${name} held and let go: once (${sent})`, right(sent));
      await rest(); sent = await held(el(), { click: 10 }); ok(`${name}, with a click coming as well: once (${sent})`, right(sent)); await rest(); sent = await held(el(), { click: 450 }); ok(`${name}, with one coming late: once (${sent})`, right(sent));
      await rest(); sent = await held(el(), { long: false, mid: () => wait(700), click: 10 }); ok(`${name} held where a click comes and nothing is said of a long press: once (${sent})`, right(sent));
      await rest(); sent = await held(el(), { to: () => middle(other()) }); ok(`${name}, let go on another key: nothing (${sent})`, !sent); await rest(); sent = await held(el(), { to: () => middle(other()), click: 10 }); ok(`${name}, let go on another key with a click there: nothing (${sent})`, !sent); await rest(); sent = await held(el(), { to: () => [-5, -5] }); ok(`${name}, let go beside the page: nothing (${sent})`, !sent);
      await rest(); sent = await held(el(), { cancel: true }); ok(`${name} held, then scrolled or dragged: nothing (${sent})`, !sent);
      await rest(); sent = await held(el(), { by: 'mouse', button: 2 }); closeMenu(); ok(`${name} right-clicked: nothing (${sent})`, !sent); await rest(); sent = await held(el(), { by: 'mouse' }); closeMenu(); ok(`${name} with a Mac’s Ctrl-click: nothing (${sent})`, !sent);
      await rest(); await held(el()); tab('slides'); const again = await held(tile(0)); ok(`and right after ${name} the next press is its own (${again})`, again === app.go('A', 1)); }
    // where touch drags, Chrome begins one from a long press: not from a slide, whose place is changed at the computer; and one let go where it began holds the page no longer
    { tab('slides'); await rest(); const drag = el => { const e = new DragEvent('dragstart', { bubbles: true, cancelable: true }); el.dispatchEvent(e); return !e.defaultPrevented && !!dragging; }; let began, sent = await held(tile(1), { long: false, mid: () => { began = drag(tile(1)); } }); ok(`a slide held is no drag, and goes up (${began} · ${sent})`, !began && sent === app.go('A', 2));
      await rest(); const row = q('.bin [data-a^="media:"]'); sent = await held(row, { long: false, mid: () => { began = drag(row); } }); ok(`a picture held is one, and let go there it is over (${began} · ${sent})`, began && !sent && !dragging); dragOver();
      tile(1).dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, pointerType: 'mouse' })); began = drag(tile(1)); tile(1).dispatchEvent(new DragEvent('dragend', { bubbles: true })); ok('a mouse still drags a slide', began && !dragging); tile(1).dispatchEvent(new PointerEvent('pointercancel', { bubbles: true })); }
    // drawn anew under the finger: the press is for what it named
    const more = [{ id: app.slide('A', 0), group: 'Intro', words: 'A 0' }, ...song], change = slides => { app.songs.A = slides; app.library(); };
    await rest(); let sent = await held(tile(1), { mid: async () => { change(more); await wait(200); } }); ok(`a slide put in above meanwhile: the slide pressed (${sent})`, sent === app.go('A', 2)); change(song); await app.read('A');
    await rest(); sent = await held(tile(1), { mid: async () => { change([song[0], song[2]]); await wait(200); } }); ok(`the slide deleted meanwhile: nothing (${sent})`, !sent); change(song); await app.read('A');
    await rest(); sent = await held(tile(1), { mid: async () => { change(more); await wait(1700); } }); ok(`held until the page is drawn anew under it: that slide or nothing (${sent})`, tile(3) && (!sent || sent === app.go('A', 2))); change(song); await app.read('A');
    await rest(); sent = await held(tile(1), { mid: async () => { change([song[0], { ...song[1], words: 'Other words' }, song[2]]); await wait(1700); } }); ok(`with other words by then: nothing (${sent})`, tile(1).textContent.includes('Other') && !sent); change(song); await app.read('A');
    await rest(); sent = await held(shown('[data-a="step:1"]'), { mid: async () => { app.up('A', 1); change(more); await wait(1700); } }); ok(`Next, with what comes next changed meanwhile: next, once (${sent})`, /^next[^|]*$/.test(sent)); change(song); await app.read('A');
    // where a long press has a meaning of its own, it keeps it: an item's menu (a phone has none)
    if (!phone) { state.openItem = 'ru' + app.uid('A'); render(); await held(q(`#left [data-a="openItem:ru${app.uid('B')}"]`)); ok('an item held opens its menu, and isn’t opened itself', !!state.menu && state.openItem === 'ru' + app.uid('A')); closeMenu(); $('transport').style.display = ''; }
    else click('phTab:' + was);
  }));
  // The view of four places has no page of all slides: an item's slides are keys under it, in the Service list. What the two blocks
  // below hold for that page, this one holds for the list.
  await run('The phone’s service follows the screens, and never under a finger', () => atComputer(async app => {
    if (!phNew()) return;
    const id = n => `43${String(n + 10).padStart(6, '0')}-0000-4000-8000-000000000000`, tab = state.phTab;
    app.songs.A = Array.from({ length: 24 }, (_, i) => ({ id: id(i), group: `Verse ${i + 1}`, words: `A ${i + 1}` })); app.put(['A', 'B']); await app.read('A'); await app.read('B'); click(phHome); state.pnPage = null; click(`#left [data-a="openItem:ru${app.uid('A')}"]`); await wait(80);
    const box = { get scrollTop() { return phSvcBox() ? phSvcBox().scrollTop : -1; }, getBoundingClientRect: () => (phSvcBox() || $('left')).getBoundingClientRect() }, lit = () => q('#left .pn-line.live'), inSight = () => { const l = lit(); if (!l) return false; const r = l.getBoundingClientRect(); return r.top >= box.getBoundingClientRect().top - 1 && r.bottom <= q('#mobilebar').getBoundingClientRect().top + 1; };
    const finger = n => { const point = { identifier: 77, target: document.body, clientX: 2, clientY: 2 }; document.body.dispatchEvent(Object.assign(new Event(n ? 'touchstart' : 'touchend', { bubbles: true }), { touches: n ? [point] : [], changedTouches: [point] })); };
    try {
      app.up('A', 1); await wait(200); ok('the slide on screen is lit on its item’s page', !!lit() && all('#left .pn-line').length === 24);
      app.up('A', 20); await wait(250); ok('one far below put up at the computer comes into sight', inSight());
      { const next = q('#left .pn-line.pn-nxl'); ok('and the one that comes next, where the app names one', !next || next.getBoundingClientRect().bottom <= q('#mobilebar').getBoundingClientRect().top + 1); }
      svcBegan = 0; finger(1); const at = box.scrollTop; app.up('A', 2); await wait(300); ok('with a finger down nothing moves', box.scrollTop === at && !inSight());
      finger(0); await wait(400); ok('nor right after it lifts: the next tap may be on its way', box.scrollTop === at);
      await wait(2600); ok('a while later the list has gone to the slide on screen', inSight());
      // Taps in a steady rhythm: the list waits twice the time between them, and a tap that comes just as it has moved shows nothing
      for (const n of [1, 0, 1, 0]) { finger(n); await wait(n ? 60 : 1140); } { const at = box.scrollTop; app.up('A', 21); await wait(700); ok('two taps 1.2 seconds apart: 1.8 seconds after the last the list is still where it was', box.scrollTop === at); await wait(900); ok('and then it goes along', box.scrollTop !== at && inSight()); }
      { const press = async () => { const l = all('#left .pn-line').find(e => { const r = e.getBoundingClientRect(); return !e.classList.contains('live') && r.top > box.getBoundingClientRect().top + 4 && document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)?.closest('.pn-line') === e; }), i = REMOTE.sent.length; if (!l) return 'no line'; await iphone(l, { late: 60 }); return sentSince(i).filter(x => /^go /.test(x)).join('|'); };
        slidePress.moved = Date.now() + 5000; const early = await press(); slidePress.moved = 0; ok(`a slide pressed just as the list has moved under the finger does not go up (${early || 'nothing'})`, early === ''); await wait(500);
        const then = await press(); ok(`and pressed again it does (${then})`, /^go --aim /.test(then)); await wait(1200); app.up('A', 2); await wait(200); }
      { const at = slidePress.moved; svcStep = Date.now(); app.up('A', 23); await wait(250); ok('after a Next it goes along at once, and says when it moved', slidePress.moved > at && inSight()); app.up('A', 2); await wait(250); }
      // The list changed at the computer above what is in sight: it stays under the finger, and the press shows what stood there
      { app.up('A', 12); await wait(5200); const now = () => document.querySelector(`#left .pn-line[data-a="goAt:ru${app.uid('A')},12"]`), top = () => now() ? now().getBoundingClientRect().top : NaN, first = top(); ok('the slide looked at stands in sight', first > box.getBoundingClientRect().top);
        for (const [says, list] of [['a song put in above', ['C', 'A', 'B']], ['two', ['C', 'D', 'A', 'B']], ['both taken out', ['A', 'B']], ['one put in below', ['A', 'C', 'B']]]) { app.put(list, undefined, { live: { ...REMOTE.parts.live, live_item: list.indexOf('A') + 1 } }); await wait(120); const at = top(); for (const k of list) await app.read(k); await wait(60); ok(`${says}: the slides in sight stay where they are (${first} · ${at} · ${top()})`, Math.abs(at - first) <= 2.5 && Math.abs(top() - first) <= 2.5); }
        await wait(400); const i = REMOTE.sent.length; await iphone(now(), { late: 60 }); ok(`and one pressed goes up (${sentSince(i).join(' | ')})`, sentSince(i).some(x => x === `go --aim ${app.uid('A')} #${id(12)}`)); app.put(['A', 'B']); app.up('A', 2); await wait(3000); }
      const line = all('#left .pn-line')[4], y = line.getBoundingClientRect().top, i = REMOTE.sent.length; click(line); await wait(150);
      ok('a tap on a slide shows that one, by its id', sentSince(i).some(x => x === `go --aim ${app.uid('A')} #${id(4)}`));
      { const now = all('#left .pn-line')[4]; ok('and it stays where the finger is', Math.abs(now.getBoundingClientRect().top - y) <= 2.5); }
    } finally { click('phTab:' + (tab || PH_HOME)); }
  }));
  await run('What is in sight stays in its place when the list changes above it', () => atComputer(async app => {
    if (phNew()) return;      // the page of all slides is not part of the view of four places
    const was = state.phTab, phone = matchMedia(PH_QUERY).matches, box = $('slides'), id = (k, n) => `${k.charCodeAt(0).toString(16)}${String(n + 10).padStart(6, '0')}-0000-4000-8000-000000000000`, make = (k, n) => Array.from({ length: n }, (_, i) => ({ id: id(k, i), group: `Verse ${i + 1}`, words: `${k} ${i + 1}` }));
    const tile = (k, n) => q(`#slides [data-a="go:ru${app.uid(k)},${n}"]`), at = (k, n) => tile(k, n) ? tile(k, n).getBoundingClientRect().top : NaN, near = (a, b) => Math.abs(a - b) <= 2.5; if (phone) click('phTab:slides');
    for (const [k, n] of [['A', 24], ['B', 24], ['C', 6], ['D', 6]]) app.songs[k] = make(k, n); const put = async list => { app.put(list); const first = at('B', 10); for (const k of list) await app.read(k); return first; };
    await put(['A', 'B', 'D']); tile('B', 10).scrollIntoView({ block: 'center' }); await wait(60); let top, x, y; const aim = () => { const r = tile('B', 10).getBoundingClientRect(); top = r.top; x = r.left + r.width / 2; y = r.top + r.height / 2; };      // (an open item's mark is two pixels)
    // pressed where it stood before the change, without another look
    const press = () => app.sends(() => { const e = { bubbles: true, cancelable: true, button: 0, pointerId: 32, pointerType: 'touch', clientX: x, clientY: y, detail: 1 }, el = document.elementFromPoint(x, y) || document.body; el.dispatchEvent(new PointerEvent('pointerdown', e)); el.dispatchEvent(new PointerEvent('pointerup', e)); el.dispatchEvent(new MouseEvent('click', e)); }), wants = `go --aim ${app.uid('B')} #${id('B', 10)}`;
    for (const [says, list] of [['a song put in above', ['C', 'A', 'B', 'D']], ['and taken out', ['A', 'B', 'D']], ['the song above moved below', ['B', 'A', 'D']], ['and back', ['A', 'B', 'D']], ['the song above taken out', ['B', 'D']], ['two put in at once', ['C', 'A', 'B', 'D']], ['one below taken out', ['C', 'A', 'B']]]) { aim(); const first = await put(list), then = at('B', 10), sent = await press();
      ok(`${says}: the slide stays under the finger, at once and once the song is read, and is the one shown (${top} · ${first} · ${then} · ${sent})`, near(first, top) && near(then, top) && sent === wants); }
    { const had = app.songs.A; for (const [says, slides] of [['slides put in a song above', [...make('E', 3), ...had]], ['and taken out', had]]) { aim(); app.songs.A = slides; app.library(); await app.read('A'); await app.read('B'); ok(`${says} (${top} · ${at('B', 10)})`, near(at('B', 10), top)); } }
    // a song put in between: the last slide of the one above it is only just in sight, and the finger is on its way to one below
    { await put(['A', 'B', 'D']); box.scrollTop += tile('A', 23).getBoundingClientRect().bottom - box.getBoundingClientRect().top - 12; await wait(60); const last = at('B', 2), e = tile('B', 2).getBoundingClientRect(); await put(['A', 'C', 'B', 'D']); ok(`one put in between, with little of the one above it in sight: the slides below stay (${last} · ${at('B', 2)})`, e.top < box.getBoundingClientRect().bottom && near(at('B', 2), last)); }
    // an item opened at the top of the list, its slides still being read: its start can be a pixel above the edge
    { app.songs.F = make('F', 24); app.held = []; app.put(['A', 'F', 'B']); await until(() => app.held.length > 0); await wait(60); const mark = () => all('#slides .sh-at')[1].getBoundingClientRect(), edge = box.getBoundingClientRect().top; box.scrollTop += Math.round(mark().bottom - edge) + 1; await wait(60); const from = mark().bottom - edge; app.release(); await app.read('F'); await wait(60); const to = mark().bottom - edge; ok(`one opened at the top, its start a pixel above the edge, stays there as its slides come (${from} · ${to})`, from < 0 && from > -2 && near(from, to)); }
    // at the start the songs' slides may come in any order: the list stays at its top
    { app.held = []; app.put(['X', 'Y']); app.songs.X = make('X', 24); app.songs.Y = make('Y', 24); box.scrollTop = 0; await until(() => app.held.length === 2); await wait(40); const [one, two] = app.held.splice(0); app.answer(two); await wait(60); app.answer(one); app.release(); await app.read('X'); await app.read('Y'); ok(`the first song's slides come last: the list is at its top (${box.scrollTop})`, box.scrollTop < 1 && !!tile('X', 0)); }
    app.songs.X = make('X', 3); app.songs.Y = make('Y', 3); await put(['A', 'B', 'D']); tile('B', 10).scrollIntoView({ block: 'center' }); await wait(60);
    if (phone) { aim(); const had = app.songs.B, first = had.findIndex((_, n) => tile('B', n).getBoundingClientRect().bottom > box.getBoundingClientRect().top + 1); app.songs.B = had.filter((_, n) => n !== first); app.library(); await app.read('B'); await app.read('A'); const el = all('#slides [data-a^="go:"]').find(e => e.textContent.includes('B 11')); ok(`the first one in sight deleted: the others stay (${first} · ${top} · ${el.getBoundingClientRect().top})`, first < 10 && near(el.getBoundingClientRect().top, top)); app.songs.B = had; app.library(); await app.read('A'); await app.read('B'); }
    // a passage has no slides while it is read again: it is gone back to
    { app.kinds.E = 'passage'; app.songs.E = Array.from({ length: 24 }, (_, i) => ({ group: `John 3:${i + 1}`, words: `E ${i + 1}` })); app.take({ passages: { split: 1 } }); app.put(['A', 'E', 'D']); for (const k of 'AED') await app.read(k); tile('E', 12).scrollIntoView({ block: 'center' }); await wait(60); const t = at('E', 12); app.held = []; app.take({ passages: { split: 2 } }); await until(() => app.held.length > 0); await wait(60); const gone = !tile('E', 12); app.release(); await app.read('E'); ok(`a passage read again comes back where it was (${t} · ${at('E', 12)})`, gone && near(at('E', 12), t)); delete app.kinds.E; app.take({ passages: null }); }
    box.scrollTop = 0; if (phone) click('phTab:' + was);
  }));
  if (matchMedia(PH_QUERY).matches && !phNew()) await run('The next slide is brought into view once nobody is tapping', () => atComputer(async app => {
    const was = state.phTab, box = $('slides'), id = n => `41${String(n + 10).padStart(6, '0')}-0000-4000-8000-000000000000`, tile = n => q(`#slides [data-a="go:ru${app.uid('A')},${n}"]`), go = n => `go --aim ${app.uid('A')} #${id(n)}`, foot = () => box.getBoundingClientRect().bottom;
    app.songs.A = Array.from({ length: 40 }, (_, n) => ({ id: id(n), group: `Verse ${n + 1}`, words: `A ${n + 1}` })); app.put(['A', 'B']); await app.read('A'); await app.read('B'); click('phTab:slides'); state.openItem = 'ru' + app.uid('A'); render();
    // slide n whole at the foot of the list, the one after it cut. still: as if nobody had touched or scrolled the list for long; a first tap then has the list wait 2.5 s
    const cut = async (n, up = 1) => { app.up('A', up); await wait(60); tile(n).scrollIntoView({ block: 'end' }); box.scrollTop += 14; await wait(60); return box.scrollTop; }, still = async () => { await wait(60); Object.assign(slidePress, { at: 0, began: 0, gap: 0, again: false, moved: 0 }); brNow.turned = brNow.scrolled = 0; }, middle = n => { const r = tile(n).getBoundingClientRect(); return [r.left + r.width / 2, Math.min(r.top + r.height / 2, foot() - 4)]; };
    let lifted = 0; let shown = ''; const tap = ([x, y], during = () => {}) => app.sends(async () => { const e = { bubbles: true, cancelable: true, button: 0, pointerId: 33, pointerType: 'touch', clientX: x, clientY: y, detail: 1 }, el = document.elementFromPoint(x, y); shown = el.closest('[data-a]') && el.closest('[data-a]').dataset.a; el.dispatchEvent(new PointerEvent('pointerdown', e)); during(); await wait(60); el.dispatchEvent(new PointerEvent('pointerup', e)); lifted = performance.now(); el.dispatchEvent(new MouseEvent('click', e)); });
    const moves = async (from, ms) => { while (performance.now() - lifted < ms) { if (Math.abs(box.scrollTop - from) > 1) return performance.now() - lifted; await wait(10); } return 0; };
    // a finger's own scroll, as the browser tells of one (it cancels the press first)
    const slides = (how, el = box) => el.dispatchEvent(new Event(how, { bubbles: true })), swipe = by => { slides('touchmove'); box.scrollTop += by; };
    // fingers by name, as the browser tells of them: those on the glass now, and the one it is about. An end is told to what the finger came down on
    const down = new Map(), finger = (how, id, el) => { if (how === 'touchstart') down.set(id, { identifier: id, target: el }); const of = down.get(id); if (how !== 'touchstart') down.delete(id); of.target.dispatchEvent(Object.assign(new Event(how, { bubbles: true }), { touches: [...down.values()], changedTouches: [of] })); }, whole = n => { const r = tile(n).getBoundingClientRect(), b = box.getBoundingClientRect(); return r.top >= b.top - 1 && r.bottom <= b.bottom + 1; };
    await still(); let from = await cut(10); const blind = middle(11); let sent = await tap(middle(10)); app.up('A', 11); let moved = await moves(from, 1000); ok(`after a tap the list stands still for a second (${sent} · ${moved})`, sent === go(10) && !moved);
    sent = await tap(blind); ok(`the next one, pressed where it stood before the last tap, goes up (${sent})`, sent === go(11)); app.up('A', 12); moved = await moves(from, 6000); await wait(30); ok(`then, with no tap for twice as long as between those two, the one after it comes into view (${Math.round(moved)} ms · ${tile(12).getBoundingClientRect().bottom - foot()})`, moved >= 2000 && moved < 5600 && tile(12).getBoundingClientRect().bottom <= foot());
    await still(); from = await cut(10); app.up('A', 11); lifted = performance.now(); moved = await moves(from, 600); ok(`put up by Next or at the computer, it comes at once (${Math.round(moved)} ms)`, moved > 0 && moved < 400);
    sent = await tap(middle(12)); ok(`a tap just as the list has moved shows nothing (${sent})`, !sent); await wait(350); sent = await tap(middle(12)); ok(`and the one after it does (${sent})`, sent === go(12));
    await still(); from = await cut(10); app.up('A', 11); await until(() => box.scrollTop > from + 1); sent = await tap(middle(12), () => app.put(['A', 'B', 'C'])); ok(`also when something changes at the computer during that tap (${shown} · ${sent})`, /^go:/.test(shown) && !sent); app.put(['A', 'B']); await app.read('A');
    // a picture between two songs is in the same list
    { app.kinds.M = 'media'; app.put(['A', 'M', 'B']); { const P = REMOTE.parts.playlist, m = DOC.media.find(m => m.num); app.take({ playlist: { ...P, rev: P.rev + 'm', items: P.items.map(i => i.kind === 'media' ? { ...i, number: m.num } : i) } }); } await app.read('A'); await app.read('B'); app.up('A', 1); await still(); const pic = () => q('#slides .slide[data-a^="media:"]'), next = q(`#slides [data-a="go:ru${app.uid('B')},0"]`), on = () => { const r = pic().getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; };
      next.scrollIntoView({ block: 'end' }); box.scrollTop -= 20; await wait(60); from = box.scrollTop; app.up('A', 40); await until(() => box.scrollTop > from + 1); let n = REMOTE.sent.length; await tap(on()); const none = sentSince(n).join('|'), hit = shown; await wait(350); n = REMOTE.sent.length; await tap(on()); const one = sentSince(n).join('|');
      ok(`nor does a tap on a picture there, just as the list has moved; the one after it does (${hit} · ${none} · ${one})`, box.scrollTop > from + 1 && /^media:/.test(hit) && !/media|video|go /.test(none) && one.length > 0); delete app.kinds.M; app.put(['A', 'B']); await app.read('A'); await app.read('B'); }
    // tapped through in a steady rhythm, the slide after the one on screen cut at the foot each time
    for (const every of [1600, 1700, 1800, 1900]) { app.up('A', 1); await still(); const got = []; let next = performance.now(); for (let n = 10; n < 16; n++) { if (n === 10) await cut(10); await wait(next - performance.now()); next += every; got.push(await tap(middle(n)) === go(n) ? 'yes' : 'no'); app.up('A', n + 1); await wait(60); tile(n + 1).scrollIntoView({ block: 'end' }); box.scrollTop -= 20; }
      ok(`six taps, one each ${every / 1000} s, all count (${got})`, got.every(x => x === 'yes')); }
    // refused once, tried again at once, and on in the rhythm: the short time to the second try is no rhythm
    { await still(); from = await cut(10); app.up('A', 11); await until(() => box.scrollTop > from + 1); const got = []; let next = performance.now(); for (const [n, then] of [[11, 800], [11, 1700], [12, 1700], [13, 1700], [14, 0]]) { await wait(next - performance.now()); next += then; const sent = await tap(middle(n)); got.push(sent === go(n) ? 'yes' : sent || 'no'); if (sent) { app.up('A', n + 1); await wait(60); tile(n + 1).scrollIntoView({ block: 'end' }); box.scrollTop -= 20; } }
      ok(`after one that shows nothing, the next ones count (${got})`, got.join() === 'no,yes,yes,yes,yes'); }
    await still(); from = await cut(10); await tap(middle(10)); app.up('A', 11); await wait(100); swipe(-120); await wait(100); from = box.scrollTop; moved = await moves(from, 2900); ok(`scrolled by hand meanwhile, it stays there (${moved})`, !moved);
    from = await cut(10); swipe(-1); for (let n = 0; n < 6; n++) { await wait(80); swipe(-1); } from = box.scrollTop; app.up('A', 11); lifted = performance.now(); moved = await moves(from, 1000); ok(`put up at the computer just as a finger has scrolled the list, the list isn’t moved in its glide (${moved})`, !moved); moved = await moves(from, 6000); ok(`but once it has come to rest (${Math.round(moved)} ms)`, moved > 0);
    await still(); from = await cut(10); { finger('touchstart', 1, tile(10)); swipe(-1); await wait(1700); from = box.scrollTop; app.up('A', 11); lifted = performance.now(); moved = await moves(from, 1700); ok(`nor under a finger that rests on it after a scroll (${moved})`, !moved); render(); finger('touchend', 1); lifted = performance.now(); moved = await moves(from, 6000); ok(`it comes once that finger is gone (${Math.round(moved)} ms)`, moved >= 1400); }
    await still(); from = await cut(10); await tap(middle(10)); app.up('A', 11); await wait(200); slides('touchmove'); await cut(11, 11); await wait(150); sent = await tap(middle(11)); app.up('A', 12); from = box.scrollTop; moved = await moves(from, 6000); ok(`tapped, scrolled and tapped again: the slide after the second one comes into view (${sent} · ${Math.round(moved)} ms)`, sent === go(11) && moved > 0);
    { finger('touchstart', 1, tile(9)); finger('touchstart', 2, tile(10)); finger('touchend', 1); await still(); from = await cut(10); app.up('A', 11); lifted = performance.now(); moved = await moves(from, 1700); ok(`two fingers on the list and one lifted: not under the other (${moved})`, !moved); finger('touchend', 2); lifted = performance.now(); moved = await moves(from, 6000); ok(`it comes once both are gone (${Math.round(moved)} ms)`, moved >= 1400); }
    // the end of a touch on the list was never told; from then on only Next is used
    { finger('touchstart', 1, tile(10)); down.clear(); const key = $('mobilebar'); finger('touchstart', 2, key); finger('touchend', 2); await still(); from = await cut(10); app.up('A', 11); lifted = performance.now(); moved = await moves(from, 600); ok(`a finger whose end was never told doesn’t hold the list once another touch comes (${Math.round(moved)} ms)`, moved > 0); down.clear(); finger('touchstart', 1, tile(12)); finger('touchend', 1); }
    // scrolled a little after a tap, either way, or gone to another tab and back: the list stays, and Next, twice, brings what it shows into view again
    for (const [says, f] of [['scrolled up a little', () => swipe(-40)], ['scrolled down a little', () => swipe(10)], ['another tab and back', async () => { click('phTab:playlist'); await wait(2700); click('phTab:slides'); }]]) { await still(); await cut(10); await tap(middle(10)); app.up('A', 11); await wait(200); await f(); await wait(60); from = box.scrollTop; await wait(2700); const stood = Math.abs(box.scrollTop - from) < 1; for (const n of [12, 13]) { app.up('A', n); await wait(150); } ok(`${says} after a tap: Next, twice, and the slide on screen and the one after it are in view (${stood} · ${Math.round(tile(12).getBoundingClientRect().bottom - foot())} · ${Math.round(tile(13).getBoundingClientRect().bottom - foot())})`, stood && whole(12) && whole(13)); }
    // no finger scrolls it: the page itself, as another item is opened from the playlist
    for (const by of [250, 1500]) { await still(); await cut(30); await tap(middle(30)); app.up('A', 31); await wait(200); box.scrollTop -= by; await wait(60); from = box.scrollTop; moved = await moves(from, 2900); ok(`gone to another place in the list after a tap, ${by} px away: it stays there (${moved})`, !moved); }
    // while the list waits after a tap, the computer puts up something far from there
    for (const [says, k, n] of [['a slide far below', 'A', 36], ['another item', 'B', 2]]) { await still(); from = await cut(10); await tap(middle(10)); app.up('A', 11); await wait(200); app.up(k, n); lifted = performance.now(); moved = await moves(from, 2900); ok(`${says} put up at the computer while the list waits after a tap: it stays (${moved})`, !moved); }
    // out of sight (a locked phone) or without the network while slides went by: with the first state after that the list goes to the slide on screen, once
    { const seen = how => { for (const [k, v] of [['visibilityState', how], ['hidden', how === 'hidden']]) Object.defineProperty(document, k, { value: v, configurable: true }); document.dispatchEvent(new Event('visibilitychange')); };
      try { for (const [says, n, on] of [['further down', 20, 10], ['further up', 2, 30]]) { await still(); await cut(on); app.up('A', on + 1); await wait(60); from = await cut(on, on + 1); seen('hidden'); app.up('A', n + 1); seen('visible'); lifted = performance.now(); moved = await moves(from, 600); const there = whole(n), blind = await tap(middle(n + 1)); await wait(350); const then = await tap(middle(n + 1));
          ok(`the phone was locked and the slide on screen is ${says}: the list goes there at once, a tap just then shows nothing, the next one does (${Math.round(moved)} ms · ${there} · ${blind} · ${then})`, moved > 0 && moved < 400 && there && !blind && then === go(n + 1)); }
        await still(); await cut(10, 11); seen('hidden'); seen('visible'); swipe(-5); from = box.scrollTop; app.up('A', 26); lifted = performance.now(); moved = await moves(from, 1200); ok(`scrolled by hand before that state came: the list stays (${moved})`, !moved);
        await still(); from = await cut(10, 11); seen('hidden'); seen('visible'); await wait(1300); app.up('A', 26); lifted = performance.now(); moved = await moves(from, 1200); ok(`a slide put up far away later than that doesn’t move it (${moved})`, !moved);
      } finally { delete document.visibilityState; delete document.hidden; }
      // `up`: put up while the network was gone; f: what is done on the phone meanwhile
      const lost = async (up, f = () => {}) => { const ws = REMOTE.socket, L = REMOTE.parts.live; REMOTE.hold = true; remoteGone(ws, 1006); await wait(60); f(); await wait(30); from = box.scrollTop; REMOTE.hold = false; REMOTE.socket = ws; ws.told = false;
        ws.emit(JSON.stringify({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...L, live: { ...L.live, slide: up, words: app.songs.A[up - 1].words } } } })); lifted = performance.now(); return moves(from, 1200); };
      await still(); await cut(10, 11); moved = await lost(21); ok(`the network was gone meanwhile: the same with the first state after it (${Math.round(moved)} ms)`, moved > 0 && moved < 400 && whole(20));
      await still(); await cut(10, 11); moved = await lost(15); ok(`gone for a moment, four Nexts: the list goes along (${Math.round(moved)} ms)`, moved > 0 && moved < 400 && whole(14));
      await still(); await cut(30, 11); await still(); moved = await lost(12); ok(`gone for a moment, one Next, and the person had left the slide on screen before: the list stays (${moved})`, !moved);
      await still(); await cut(10, 11); moved = await lost(21, () => scrollToDeck('ru' + app.uid('B'), false)); ok(`another item was opened meanwhile: the list stays there (${moved})`, !moved && Math.abs(from - box.scrollTop) < 1); }
    // many Nexts while a finger rests on the list: further on than the list is high
    for (const away of [false, true]) { await still(); await cut(10); finger('touchstart', 1, tile(10)); for (let n = 11; n <= 36; n++) { app.up('A', n); await wait(30); } const far = tile(35).getBoundingClientRect().top - foot() > box.clientHeight; if (away) swipe(-30); await wait(60); from = box.scrollTop; finger('touchend', 1); lifted = performance.now(); moved = await moves(from, 2900); await wait(60);
      ok(away ? `the same, and that finger scrolled the list after them: it stays there (${far} · ${moved})` : `many Nexts under a resting finger: once it is gone the slide on screen and the next are in view (${far} · ${Math.round(moved)} ms)`, far && (away ? !moved : moved >= 1400 && whole(35) && whole(36))); }
    await still(); from = await cut(10); await tap(middle(10)); for (const n of [11, 12, 13, 14, 15]) { app.up('A', n); await wait(100); } await moves(from, 6000); await wait(60); ok(`gone on past the foot meanwhile, the one on screen and the next are both in view (${tile(15).getBoundingClientRect().bottom - foot()})`, tile(15).getBoundingClientRect().bottom <= foot() && tile(14).getBoundingClientRect().top > box.getBoundingClientRect().top);
    box.scrollTop = 0; click('phTab:' + was);
  }));
  // A passage's slides change in number when the theme does, or when its split comes late: they are read again, and a tap says
  // what it was counted in, so the app never answers it with another verse.
  await run('A passage split another way', async () => {
    const P = REMOTE.parts.playlist, uid = '0a0a0a0a-0000-4000-8000-0000000000e8', num = P.items.length + 1, sock = REMOTE.socket, sent = [];
    const items = [...P.items, { item: num, uid, kind: 'passage', title: 'Esther 8:9-10', text: 'Esther 8:9-10', missing: false }];
    let parts = 1, still = 1;
    const take = parts => remoteTake({ type: 'change', version: REMOTE.version + 1, parts });
    // the app's own version and the one each part changed at, which this page may not have heard of yet: a go naming a part changed since is refused
    const app = { playlist: 0, passages: 0 }, moves = part => { app[part] = REMOTE.version + 1; };
    const refused = m => ((m.expect || {}).parts || []).filter(part => !(part in app) || app[part] > m.expect.version);
    sock.send = text => { const m = JSON.parse(text), a = m.args || []; sent.push(m);
      if (a[0] === 'go' && a[2] === uid) { const moved = refused(m); m.passed = !moved.length; return sock.emit(JSON.stringify({ type: 'reply', id: m.id, reply: moved.length ? { ok: false, text: 'That changed since this page last showed it. Look again, then try.', data: { moved } } : { ok: true, text: '' } })); }
      if (a[0] === 'slides' && a[1] === 'item' && +a[2] === num && still) { still--; return sock.emit(JSON.stringify({ type: 'reply', id: m.id, reply: { ok: false, text: 'The slides of Esther 8:9-10 are still being made; try again in a moment.' } })); }
      if (a[0] === 'slides' && a[1] === 'item' && +a[2] === num) return sock.emit(JSON.stringify({ type: 'reply', id: m.id, reply: { ok: true, text: '', data: [...Array(parts).fill('Esther 8:9'), 'Esther 8:10'].map((group, n) => ({ slide: n + 1, group, words: `${group}, part ${n + 1}` })) } }));
      return FixtureSocket.prototype.send.call(sock, text); };
    const deck = () => deckByKey('ru' + uid), tap = async (key, n) => { const at = sent.length; go(key, n); await wait(5); return sent.slice(at).find(m => m.args[0] === 'go'); };
    try {
      take({ playlist: { ...P, items }, passages: { split: 3 } });
      ok('its slides are read, asked for again while the app is still splitting it', await until(() => deck() && deck().slides.length === 2) && still === 0);
      const old = await tap('ru' + uid, 1);
      ok('a tap on verse 10 is a go for slide 2, and says which state of the passages it was counted in', old && old.args.join(' ') === `go --aim ${uid} 2` && !!old.expect && old.expect.version === REMOTE.version && old.expect.epoch === REMOTE.epoch && old.expect.parts.join() === 'passages');
      ok('and goes through', old && old.passed);
      // a song is up and verse 9 is tapped, and before the page hears of it verse 10; Clear, then a verse; another item put up by somebody else
      moves('playlist'); const quick = [await tap('ru' + uid, 0), await tap('ru' + uid, 1)];
      ok('two quick taps both go through, whatever else is on screen by then', quick.every(m => m && m.passed));
      take({ playlist: { ...P, items, live_item: num } }); ok('another item on screen leaves its slides as they are', deck().slides.length === 2);
      take({ playlist: { ...P, items, live_item: null } }); ok('and so does Clear', deck().slides.length === 2);
      moves('passages'); const late = await tap('ru' + uid, 1); ok('a tap just after a new split, not yet heard of, is refused', late && !late.passed);
      take({ live: { ...REMOTE.parts.live, live: null, live_item: null } }); setCue('ru' + uid, null, 1); parts = 3; take({ passages: { split: 4 } });
      ok('split another way, the old slides are gone at once', deck().slides.length !== 2);
      ok('and are read again', await until(() => deck().slides.length === 4));
      ok(`a verse marked for Next is still the one marked, where it stands now (${state.cue && state.cue.s})`, !!state.cue && state.cue.s === 3);
      const now = await tap('ru' + uid, 3); ok('verse 10 is slide 4 now', now && now.args.join(' ') === `go --aim ${uid} 4` && now.passed && now.expect.version > old.expect.version);
      const song = await tap(HK(), 0); ok('a song’s slide is asked for as ever', song && !song.expect);
    } finally { delete sock.send; remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { playlist: P, passages: null, live: REMOTE.parts.live } }); state.openItem = HK(); render(); await wait(60); }
  });

  await run('The sample’s other answers', async () => {
    const at = n => REMOTE.slides.get(playlist().items[n - 1].song);
    ok('Morning Hills has slides of its own', await until(() => !!at(3)) && at(3).slides.length === 4);
    const r = await remoteSend(['bible', 'text', 'Johannes 3,16-18'], true), d = r.data || {};
    ok('a passage looked up comes verse by verse, in both translations', r.ok && d.passage === 'Johannes 3,16-18' && (d.bibles || []).join() === 'syn,kjv' && (d.slides || []).length === 3 && d.slides[0].group === 'От Иоанна 3:16' && /For God so loved/.test(d.slides[0].words));
    ok('one the sample doesn’t have is refused', !(await remoteSend(['bible', 'text', 'John 99'], true)).ok);
  });
  await run('Running the show', async () => {
    let i = REMOTE.sent.length; key('ArrowRight');
    ok('Next goes to the app, aimed at this page’s open item', sentSince(i).includes(`next ${aimText(null, REMOTE.parts.playlist.rev)}`));
    ok('and what the app then shows comes back', await until(() => state.on && state.on.n === 2) && q(`[data-a="go:${HK()},1"]`).classList.contains('live'));
    i = REMOTE.sent.length; click(`[data-a="go:${HK()},0"]`);
    ok('a click on a slide is a go, aimed at its item', sentSince(i).includes(`go ${aimText(1, REMOTE.parts.playlist.rev)}`));
    if (DOC.media.length) { const wasBy = REMOTE.mediaById, m0 = DOC.media[0];
      REMOTE.mediaById = true; i = REMOTE.sent.length; showMedia(m0.id);
      ok('a tap on a picture names it to the app by its own id, never its place in the bin', sentSince(i).includes(`media show ${m0.id}`));
      REMOTE.mediaById = false; i = REMOTE.sent.length; showMedia(m0.id);
      ok('an older app, which takes no ids, gets the number', sentSince(i).includes(`media show ${m0.num || m0.name}`));
      // the bin reordered at the computer behind the page: a second item, then the two change places before the page hears of it
      const were = DOC.media.slice(), m1 = { ...m0, id: m0.id + 'b', num: (m0.num || 1) + 1, name: 'Second' }; DOC.media = [m0, m1];
      const n0 = m0.num, n1 = m1.num; m0.num = n1; m1.num = n0;      // the page's numbers are now a moment stale
      REMOTE.mediaById = true; i = REMOTE.sent.length; showMedia(m1.id);
      ok('after the bin is reordered behind the page, a tap still sends the tapped item’s id, whatever its number now is', sentSince(i).includes(`media show ${m1.id}`) && !sentSince(i).some(s => s === `media show ${m0.id}` || /^media show \d+$/.test(s)));
      m0.num = n0; DOC.media = were; REMOTE.mediaById = wasBy;
      // a media playlist whose clicks play on the announcements layer (its tick at the computer): the strip says so, and a tap does it
      { const had = REMOTE.parts.bin, pl = { id: '0a0a0a0a-0000-4000-8000-0000000000f1', name: 'Welcome', items: [m0.id] }, view = state.mediaView, line = () => (q('.mh-ann') || {}).textContent || '';
        const show = (list, on) => { REMOTE.parts.bin = { ...had, playlists: [list] }; remoteApply(false, ['bin']); state.mediaView = on; render(); i = REMOTE.sent.length; };
        show({ ...pl, announce: true }, pl.id); click(`.bin .clip[data-a="media:${m0.id}"]`); playMediaPlaylist(pl.id);
        ok('a tap in a media playlist set to the announcements plays it there from that picture, its Play asks the app as ever, and the strip says so', line() === 'Clicks here play on the Announcements layer' && sentSince(i).join('|') === `announce media-playlist ${pl.id} --from ${m0.id}|media-playlist play ${pl.id}`);
        { const were = DOC.media.slice(), cam = { ...m0, id: m0.id + 'c', name: 'Camera', input: 'card:check' }; DOC.media = [...were, cam]; byId(DOC.mediaPlaylists, pl.id).items.push(cam.id); render();
          ok('with a video input in it, the strip says that goes behind the words', line() === 'Clicks here play on Announcements; video inputs go behind the words'); DOC.media = were; }
        show({ ...pl, announce: true }, null); A.media([m0.id]);
        ok('the same picture in All Media goes behind the words, with no such line', !line() && sentSince(i).length === 1 && sentSince(i)[0].startsWith('media show '));
        show(pl, pl.id); A.media([m0.id]); playMediaPlaylist(pl.id);
        ok('an app that says nothing of it is sent what it knows', !line() && sentSince(i).length === 2 && sentSince(i)[0].startsWith('media show ') && sentSince(i)[1] === `media-playlist play ${pl.id}`);
        REMOTE.parts.bin = had; remoteApply(false, ['bin']); state.mediaView = view; render(); }
      // a file that can't be shown: its tile says why, in the app's own words
      const bin = REMOTE.parts.bin, why = 'Clip.mp4: The video could not be played.', tip = () => q(`.bin .clip[data-a="media:${m0.id}"]`).title;
      const told = refused => { REMOTE.parts.bin = { ...bin, items: bin.items.map(b => b.id === m0.id ? { ...b, refused } : b) }; remoteApply(false, ['bin']); render(); };
      told(why); const said = tip(); told(null); const after = tip(); REMOTE.parts.bin = bin; remoteApply(false, ['bin']); render();
      ok('a picture or video the app can’t show says why on its tile, and no longer once it can', said === why && after === ''); }
    i = REMOTE.sent.length; click('clear:all');
    ok('Clear All', sentSince(i).includes('clear all'));
    i = REMOTE.sent.length; click('out:audience'); if (!q('#sheet').hidden) click([...q('#sheet').querySelectorAll('[data-a^="sheetBtn:"]')].find(b => /Switch Off/.test(b.textContent)));      // on a phone it asks first
    ok('the audience switch', sentSince(i).includes('audience off'));
    i = REMOTE.sent.length; click('tab:Messages'); click(`message:${DOC.messages[0].id}`);
    ok('a message showing is hidden by name', sentSince(i).includes(`message hide ${DOC.messages[0].appId || DOC.messages[0].name}`));
    i = REMOTE.sent.length; click('tab:Timers'); click(`timer:run,${DOC.timers[0].id}`);
    ok('a running timer is stopped by name', sentSince(i).includes('timer stop Countdown'));
    ok('nothing here changed the page’s copy: the app’s answer does that', state.audience === true && state.message === DOC.messages[0].id && DOC.messages[0].name === 'Parking');
  });
  // A browser gives no click for a press that began on something no longer on the page, so the keys that run the show, and every part of them a
  // press can take hold of, stay the same through a draw; the show, the tab and what is lit change meanwhile.
  await run('Next, Previous and the Clear keys are the same keys after the page is drawn again', async () => {
    const had = { on: state.on, message: state.message, propsOn: state.propsOn, stageMsg: state.stageMsg, phSec: state.phSec, tab: state.tab }, playing = state.audio.playing, tab = state.phTab, phone = document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches;
    const draw = () => { render(); phRemoteDraw(); }, set = lit => { Object.assign(state, { on: lit ? { ...had.on, slide: clone(REMOTE.slides.get(HARB().song).slides[0]), group: 'Other', title: 'Other' } : null, message: lit ? 'one' : null, propsOn: lit ? ['one'] : [], stageMsg: '', phSec: null }); state.audio.playing = lit; draw(); };
    try {
      set(true); const keys = all('[data-a="step:1"], [data-a="step:-1"], [data-a^="clear:"]:not(.vk)'), det = new Set(keys.filter(k => phNew() && k.closest('#pnMore'))), lost = () => keys.filter(k => !det.has(k)).flatMap(k => held.get(k)).filter(e => !e.isConnected)      /* More's rows for a typed message are there only while it is on */
       .map(e => (e.closest('[data-a]') || e).dataset.a || e.tagName).join(' ');
      const held = new Map(keys.map(k => [k, [k, ...[...k.querySelectorAll('*')].filter(e => getComputedStyle(e).pointerEvents !== 'none')]]));
      ok(`there are Next and Previous at both widths, and a Clear key a layer (${keys.length})`, keys.filter(k => k.dataset.a === 'step:1').length === 2 + !!q('.phr-next') && new Set(keys.map(k => k.dataset.a)).size === 9);
      draw(); ok(`drawn again as it was (${lost()})`, !lost()); set(false); ok(`with everything off the screen (${lost()})`, !lost());
      if (phone && phNew()) { const top = k => q(`#pnTop [data-a="clear:${k}"]`), row = k => top(k).closest('.pn-r');      // the view of four places: words and picture each have a Clear at the top, on every place
        const at = ['slide', 'media'].map(k => [top(k), top(k).getBoundingClientRect()]); draw(); ok('with nothing on, both Clear keys stand there, dim, beside None', ['slide', 'media'].every(k => row(k).classList.contains('none') && row(k).querySelector('b').textContent === 'None'));
        set(true); ok('with a slide on, its row names it and the picture’s doesn’t', !row('slide').classList.contains('none') && row('slide').querySelector('b').textContent.trim().length > 1 && row('media').classList.contains('none'));
        ok('and neither key has moved, changed size or been drawn anew', at.every(([k, r]) => { const now = k.getBoundingClientRect(); return k.isConnected && now.top === r.top && now.left === r.left && now.width === r.width && now.height >= 44; }));
        click('phTab:live'); draw(); ok('More is open and marked', all('.ph-nav [aria-selected="true"]').map(e => e.dataset.a).join() === 'phTab:live' && q('#pnMore').getClientRects().length > 0);
        A.phSec(['Props']); draw(); ok('a part opened from the list has the page, with the way back', !q('#phLiveRest').getClientRects().length && !!q('#phLive [data-a="phBack"]')); click('phBack'); ok('which gives the list back', q('#pnMore').getClientRects().length > 0 && !q('#phLive [data-a="phBack"]')); }
      else if (phone) { click('phTab:live'); draw(); ok('a layer with nothing on it has no Clear key in the list then', q('#phRow-props').getClientRects().length > 0 && ['messages', 'props', 'audio'].every(k => !q('#phClr-' + k).getClientRects().length));
        ok('the tab opened is the one marked', all('.ph-nav [aria-selected="true"]').map(e => e.dataset.a).join() === 'phTab:live' && all('.ph-nav .on').length === 1);
        set(true); ok('and with something on it, it has', ['messages', 'props', 'audio'].every(k => q('#phClr-' + k).getClientRects().length > 0));
        A.phSec(['Props']); draw(); ok('a part opened from the list has the page, with the way back', !q('#phLiveRest').getClientRects().length && !!q('#phLive [data-a="phBack"]')); click('phBack'); ok('which gives the list back', q('#phLiveRest .ph-layers').getClientRects().length > 0 && !q('#phLive [data-a="phBack"]')); }
      ok(`and after all of it (${lost()})`, !lost());
    } finally { Object.assign(state, had); state.audio.playing = playing; if (phone) click('phTab:' + (tab || PH_HOME)); draw(); await wait(60); }
  });
  // Held for a second while the playlist changes and pictures come five times a second. A browser gives the click to the key only if what was pressed is still on the page.
  await run('Next, Previous and Clear held while the page changes', () => atComputer(async app => {
    const tab = state.phTab, phone = document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches, up = n => app.take({ live: { ...REMOTE.parts.live, live_item: 1, live: { id: app.sid('A'), kind: 'song', number: 1, song: 'A', slide: n, slides: 3, words: `A ${n}`, item: null, playlist: null } } });
    app.put(['A', 'B']); await app.read('A'); await app.read('B'); let n = 0; const news = () => { n++; app.put(n % 2 ? ['A', 'B', 'C'] : ['A', 'B']); up(1 + n % 3); REMOTE.socket.picture(); };
    const hold = async (sel, touch, off) => { const key = all(sel).find(e => e.getClientRects().length); if (!key) return 'no key'; const r = key.getBoundingClientRect(), x = r.x + r.width / 2, y = r.y + r.height / 2, on = document.elementFromPoint(x, y), i = REMOTE.sent.length, e = { bubbles: true, cancelable: true, button: 0, detail: 1, pointerId: 41, isPrimary: true, pointerType: touch ? 'touch' : 'mouse', clientX: x, clientY: y };
      on.dispatchEvent(new PointerEvent('pointerdown', e)); const t = setInterval(news, 200); await wait(1000); const to = off ? document.body : on.isConnected ? on : document.elementFromPoint(x, y);
      to.dispatchEvent(new PointerEvent('pointerup', e)); if (touch) await wait(60); if (off) document.body.dispatchEvent(new MouseEvent('click', e)); else if (on.isConnected) on.dispatchEvent(new MouseEvent('click', e)); await wait(150); clearInterval(t); await stepped(); REMOTE.lastStep = 0; return sentSince(i).filter(x => /^(next|previous|clear|go)\b/.test(x)).join('|'); };
    const keys = phone ? [['slides', '#mobilebar [data-a="step:1"]', /^next[^|]*$/], ['slides', '#mobilebar [data-a="step:-1"]', /^previous[^|]*$/], ['bible', '#mobilebar [data-a="clear:all"]', /^clear all$/], phNew() ? ['media', '#pnTop [data-a="clear:slide"]', /^clear slide$/] : ['live', '#phClr-slide', /^clear slide$/]]
      : [[0, '#transport [data-a="step:1"]', /^next[^|]*$/], [0, '#transport [data-a="step:-1"]', /^previous[^|]*$/], [0, '#layers .clearall', /^clear all$/], [0, '#layers [data-a="clear:slide"]', /^clear slide$/]];
    if (!phone) q('#transport').style.display = 'grid';      // on a touch screen they are there at this width too; these browsers have a mouse
    try { for (const [at, sel, wants] of keys) { if (at) click('phTab:' + at); up(2); await wait(80); for (const touch of [true, false]) { const sent = await hold(sel, touch); ok(`${sel} held with ${touch ? 'a finger' : 'a mouse'} acts once (${sent})`, wants.test(sent)); } const sent = await hold(sel, true, true); ok(`${sel} left with the finger does nothing (${sent})`, !sent); }
    } finally { q('#transport').style.display = ''; if (phone) click('phTab:' + (tab || PH_HOME)); }
  }));
  // What a phone's browser sends for a finger, in its order; an iPhone may leave the click out.
  await run('Next, Previous and Clear by finger, with no click from the browser', () => atComputer(async app => {
    const tab = state.phTab, phone = document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches, up = n => app.take({ live: { ...REMOTE.parts.live, live_item: 1, live: { id: app.sid('A'), kind: 'song', number: 1, song: 'A', slide: n, slides: 3, words: `A ${n}`, item: null, playlist: null } } });
    app.put(['A', 'B']); await app.read('A'); await app.read('B'); let n = 0, id = 60;
    const start = sel => {
      const key = all(sel).find(e => e.getClientRects().length); if (!key) throw new Error(`no key ${sel} (${document.body.dataset.ph}, on: ${!!state.on})`); const r = key.getBoundingClientRect(), x = r.x + r.width / 2, y = r.y + r.height / 2, on = document.elementFromPoint(x, y), f = { key, on, x, y, x0: x, y0: y, id: ++id }; send(f, 'pointerdown'); send(f, 'touchstart'); return f; };
    const send = (f, type, more = {}) => { const point = { identifier: f.id, target: f.on, clientX: f.x, clientY: f.y }, e = type.startsWith('touch') ? Object.assign(new Event(type, { bubbles: true, cancelable: true }), { changedTouches: [point], touches: /start|move/.test(type) ? [point] : [], ...more }) : new (type === 'click' || type === 'contextmenu' ? MouseEvent : PointerEvent)(type, { bubbles: true, cancelable: true, button: 0, detail: type === 'click' ? 1 : 0, pointerId: f.id, isPrimary: true, pointerType: 'touch', clientX: f.x, clientY: f.y, ...more }); f.on.dispatchEvent(e); return e; };
    const lift = f => { send(f, 'pointerup'); return send(f, 'touchend'); }, move = (f, dx, dy) => { f.x = f.x0 + dx; f.y = f.y0 + dy; send(f, 'pointermove'); send(f, 'touchmove'); };
    const sent = async g => { REMOTE.lastStep = 0; await stepped(); const i = REMOTE.sent.length; await g(); await wait(60); await stepped(); return sentSince(i).filter(x => /^(next|previous|clear|go)\b/.test(x)).map(x => x.replace(/^(next|previous)\b.*/, '$1')).join('|'); };
    const is = async (name, wants, g) => { const s = await sent(g); ok(`${name} (${s})`, s === wants); };
    const keys = phone ? [['slides', '#mobilebar [data-a="step:1"]', 'next'], ['slides', '#mobilebar [data-a="step:-1"]', 'previous'], ['bible', '#mobilebar [data-a="clear:all"]', 'clear all'], phNew() ? ['media', '#pnTop [data-a="clear:slide"]', 'clear slide'] : ['live', '#phClr-slide', 'clear slide']]
      : [[0, '#transport [data-a="step:1"]', 'next'], [0, '#transport [data-a="step:-1"]', 'previous'], [0, '#layers .clearall', 'clear all'], [0, '#layers [data-a="clear:slide"]', 'clear slide']];
    if (!phone) q('#transport').style.display = 'grid';
    try { for (const [at, sel, what] of keys) { if (at) click('phTab:' + at); up(2); await wait(80);
        await is(`${sel} held a second while the page changes`, what, async () => { const f = start(sel), t = setInterval(() => { n++; app.put(n % 2 ? ['A', 'B', 'C'] : ['A', 'B']); up(1 + n % 3); REMOTE.socket.picture(); }, 200); await wait(1000); clearInterval(t); lift(f); });
        // As measured on an iPhone: its click comes a few ms after the release, unless the page changed under the finger
        for (const [how, changes] of [['with the page still', false], ['with the page drawn anew under it', true]]) await is(`${sel} tapped on an iPhone ${how}`, what, async () => { let changed = false; const see = new MutationObserver(() => { changed = true; }); see.observe(document.body, { childList: true, subtree: true });
          const f = start(sel); await wait(60); if (changes) { n++; app.put(n % 2 ? ['A', 'B', 'C'] : ['A', 'B']); up(3); render(); } await wait(60); const off = lift(f).defaultPrevented; see.disconnect(); if (changes) ok('it was drawn anew', changed); if (!changed && !off) { await wait(4); send(f, 'click'); } });
        await is(`${sel} tapped`, what, async () => { const f = start(sel); await wait(60); ok('and the browser’s click is called off', lift(f).defaultPrevented); });
        await is(`${sel} held, then its pointer cancelled, as for a scroll or a drag`, '', async () => { const f = start(sel); await wait(30); send(f, 'pointercancel'); await wait(30); send(f, 'touchend'); });
        await is(`${sel} held on Android, with its menu event`, what, async () => { const f = start(sel); await wait(30); ok('which opens nothing', send(f, 'contextmenu').defaultPrevented); lift(f); });
        await is(`${sel} with a click coming late`, what, async () => { const f = start(sel); lift(f); await wait(350); send(f, 'click'); });
        await is(`${sel} with the click first`, what, async () => { const f = start(sel); send(f, 'click'); send(f, 'pointerup'); send(f, 'touchend'); });
        await is(`${sel} left and let go outside`, '', async () => { const f = start(sel); move(f, 0, -300); lift(f); });
        await is(`${sel} left and come back`, '', async () => { const f = start(sel); move(f, 0, -300); move(f, 0, 0); lift(f); });
        await is(`${sel} scrolled with the finger`, '', async () => { const f = start(sel); move(f, 0, 12); send(f, 'pointercancel'); send(f, 'touchend'); });
        await is(`${sel} with the touch taken away`, '', async () => { const f = start(sel); send(f, 'pointercancel'); send(f, 'touchcancel'); });
        await is(`${sel}: a second finger does nothing, the first acts`, what, async () => { const f = start(sel), g = { ...f, id: ++id }, both = { touches: [{}, {}] }; send(g, 'pointerdown', { isPrimary: false }); send(g, 'touchstart', both); send(g, 'pointerup', { isPrimary: false }); send(g, 'touchend'); lift(f); });
        await is(`${sel} pressed by a screen reader right after a finger`, what + '|' + what, async () => { const f = start(sel); lift(f); await wait(120); await stepped(); f.on.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: 0 })); }); }
      const [at, next] = keys.find(k => k[2] === 'next'); if (at) click('phTab:' + at); await wait(60);
      await is('Next that has nothing after it by the time it is let go', '', async () => { const f = start(next); f.key.disabled = true; lift(f); f.key.disabled = false; });
      if (phone && !phNew()) { click('phTab:live'); await wait(60); await is('Clear under a finger that stops the running list', '', async () => { q('#phLive').parentElement.dispatchEvent(new Event('scroll')); lift(start('#phClr-slide')); }); click('phTab:' + at); await wait(60); }
      await is('ten quick taps are ten steps', Array(10).fill('next').join('|'), async () => { for (let k = 0; k < 10; k++) { const f = start(next); await wait(50); lift(f); await wait(70); up(1 + k % 2); await until(() => !REMOTE.stepping, 600); } });
    } finally { q('#transport').style.display = ''; if (phone) click('phTab:' + (tab || PH_HOME)); }
  }));
  await run('A finger’s tap counts when the page changes under it: slides, switches and menus', () => atComputer(async app => {
    const was = state.phTab, phone = document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches, tile = n => q(`#slides [data-a="go:ru${app.uid('A')},${n}"]`), tab = to => phone && click('phTab:' + to);
    app.put(['A', 'B']); await app.read('A'); await app.read('B'); tab('slides'); await wait(60); const song = app.songs.A;
    try { for (const [how, o] of [['with the page still', { anew: false }], ['with the page drawn anew', {}], ['with the click coming late all the same', { late: 300 }]]) { const sent = await app.sends(() => iphone(tile(1), o)); ok(`a slide tapped ${how} (${sent})`, sent === app.go('A', 2)); await wait(1000); }
      let sent = await app.sends(() => iphone(tile(1), { during: () => { app.put(['A', 'B', 'C']); render(); REMOTE.socket.picture(); } })); ok(`a slide tapped as the playlist grows below it (${sent})`, sent === app.go('A', 2)); await wait(1000);
      sent = await app.sends(() => iphone(tile(1), { by: [40, 0] })); ok(`a finger drawn sideways over a slide shows nothing (${sent})`, !sent); await wait(500);
      sent = await app.sends(() => iphone(tile(1), { by: [6, 4] })); ok(`one that wobbles shows it (${sent})`, sent === app.go('A', 2)); await wait(1000);
      sent = await app.sends(() => iphone(tile(1), { during: async () => { app.songs.A = [{ ...song[1], words: 'Other words' }, ...song.slice(1).map((x, n) => ({ ...x, id: `new${n}`, words: `New ${n}` }))]; app.library(); await app.read('A'); await wait(PRESS_HOLDS); } })); ok(`a slide whose words are others by then isn’t shown (${sent})`, !sent); app.songs.A = song; app.library(); await app.read('A'); await wait(500);
      const id = 'd1000000-0000-4000-8000-000000000000'; app.take({ messages: [{ id, name: 'Parking', text: 'Parking', showing: false, leaves_after: null, quick: false }] }); if (phone) { tab('live'); await wait(60); click('phSec:Messages'); } else click('tab:Messages'); await wait(80);
      const key = () => all(`[data-a="message:${(DOC.messages[0] || {}).id}"]`).find(e => e.getClientRects().length); ok('(a message’s switch is there)', !!key()); if (key()) { sent = await app.sends(() => iphone(key())); ok(`a switch turns once (${sent})`, /^message (show|hide) [^|]+$/.test(sent)); } await wait(500);
      let hits = 0; const open = () => openMenu([{ t: 'A row', f: () => { hits++; } }], 100, 200); open(); await iphone(q('#menu [data-a="menuPick:0"]')); ok(`a menu’s row does its thing once (${hits})`, hits === 1); closeMenu();
      open(); await iphone(phone ? q('#mobilebar [data-a="step:1"]') : q('#layers [data-a="clear:props"]')); ok('and a tap elsewhere closes the menu', !state.menu); closeMenu();
      const field = document.createElement('input'); field.dataset.a = 'noSuchKey'; field.style.cssText = 'position:fixed;left:100px;top:300px;width:120px;height:40px;z-index:99999'; document.body.append(field); ok('a field’s tap is left to the browser', await iphone(field) !== 'called off'); field.focus(); await iphone(phone ? q('#mobilebar [data-a="step:1"]') : q('#layers [data-a="clear:props"]')); ok('and a tap on a key puts the keyboard away, as a click does', document.activeElement !== field); field.remove();
    } finally { if (phone) { if (state.phSec) click('phBack'); click('phTab:' + (was || PH_HOME)); } }
  }));
  await run('The phone: Clear All is beside Prev and Next on every place', async () => {
    if (!phNew()) return;      // the phone view only
    const seen = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden', bar = q('#mobilebar');
    ok('there are four places, each a key with its word', PH_TABS.length === 4 && PH_TABS.every(t => seen(bar.querySelector(`[data-a="phTab:${t[0]}"]`)) && bar.querySelector(`[data-a="phTab:${t[0]}"]`).textContent.trim().length > 1));
    let was = ''; for (const t of PH_TABS.map(x => x[0])) { click('phTab:' + t); await wait(60);
      const keys = ['step:-1', 'clear:all', 'step:1'].map(a => bar.querySelector(`[data-a="${a}"]`));
      ok(`${t}: Prev, Clear All and Next are in the bar in one row, each 44 px high or more`, keys.every(seen) && keys.every(k => k.offsetHeight >= 44) && new Set(keys.map(k => Math.round(k.getBoundingClientRect().top))).size === 1);
      ok(`${t}: nothing runs out of the page sideways`, document.documentElement.scrollWidth <= innerWidth + 1);
      const top = [q('#pnTop .monitor'), ...all('#pnTop .pn-clr')], at = top.map(e => { const r = e.getBoundingClientRect(); return [r.left, r.top, r.width, r.height].map(Math.round).join(); }).join(' '); was = was || at;
      ok(`${t}: the live picture and both Clear keys are at the top, in the same places (${at})`, top.length === 3 && top.every(seen) && at === was); }
    { const b = q('#pnTop .pn-rn b'), old = b.textContent, high = () => q('#pnTop').offsetHeight, one = (b.textContent = 'A', high()), two = (b.textContent = 'A long name of a song that takes more than two lines here', high()); b.textContent = old;
      ok(`the strip at the top is as high with a long name as with a short one (${one}, ${two})`, one === two && one > 0); }
    click(phHome); await wait(30);
    const k = bar.querySelector('[data-a="clear:all"]'), i = REMOTE.sent.length; click(k);
    ok('a tap on Clear All clears everything', sentSince(i).includes('clear all'));
    render(); ok('drawn again, the key under the finger is the same key', k.isConnected && k === bar.querySelector('[data-a="clear:all"]'));
  });
  await run('The phone’s service: a name opens, its words show', async () => {
    if (!phNew()) return;
    click(phHome); state.pnPage = null; render(); await wait(60); const was = state.openItem, seen = e => !!e && e.getClientRects().length > 0, lines = () => all('#left .pn-line').filter(seen), shows = i => sentSince(i).filter(x => /^(go|media|media-playlist|clear) ?/.test(x));
    ok('the list is names only: no Show key and no words in it', !all('#left .pn-show, #left .pn-line').some(seen) && all('#left [data-a^="openItem:"]').filter(seen).length > 1);
    ok('each name is a key of 44 px or more', all('#left [data-a^="openItem:"]').filter(seen).every(e => e.offsetHeight >= 44));
    const d = decks().find(d => d.song && !phItemUp(d)); if (!d) return ok('the sample has a song that is not on screen', false);
    let i = REMOTE.sent.length; click(`#left [data-a="openItem:${d.key}"]`); await until(() => lines().length > 0, 1500);
    ok('a tap on a name opens its own page and shows nothing', document.body.classList.contains('pn-open') && state.openItem === d.key && !shows(i).length && lines().length > 0);
    ok('the page has the name and the way back, and the list has gone', q('#left .pn-ph').textContent.includes(d.title) && seen(q('[data-a="pnBack"]')) && !all('#left .item').some(e => seen(e) && !e.closest('.pn-after')));
    ok('each slide is a key 44 px high or more', lines().every(l => l.offsetHeight >= 44));
    { const n = decks().findIndex(x => x.key === d.key), next = decks().slice(n + 1).find(x => phShowAct(x)), key = q('#left .pn-after [data-a^="openItem:"]'); ok(`under the last line stands what comes after (${key ? key.dataset.a : 'nothing'})`, next ? !!key && key.dataset.a === `openItem:${next.key}` && /After this/.test(q('#left .pn-after').textContent) : !key);
      if (key) { i = REMOTE.sent.length; click(key); await wait(120); ok('which opens it, and shows nothing', state.openItem === next.key && !shows(i).length); click(`pnBack`); await wait(60); click(`#left [data-a="openItem:${d.key}"]`); await until(() => lines().length > 0, 1500); } }
    i = REMOTE.sent.length; click(lines()[lines().length > 1 ? 1 : 0]); await wait(150); ok('a tap on its words shows them, aimed at the item', shows(i).length === 1 && /^go --aim /.test(shows(i)[0]));
    click('pnBack'); await wait(60); ok('Service gives the list back', !document.body.classList.contains('pn-open') && all('#left [data-a^="openItem:"]').filter(seen).length > 1);
    const m = decks().find(d => phShowAct(d) === 'media'); if (m) { i = REMOTE.sent.length; click(`#left [data-a="openItem:${m.key}"]`); await wait(120); const tile = q('#left .pn-tile'); ok('a picture’s name opens a page with one large picture, and shows nothing', seen(tile) && tile.offsetWidth > 250 && !shows(i).length);
      i = REMOTE.sent.length; click(tile); await wait(120); ok(`a tap on the picture shows it (${shows(i).join(' | ')})`, shows(i).length === 1 && /^media/.test(shows(i)[0])); click('pnBack'); await wait(60); }
    if (was) { state.openItem = was; render(); await wait(40); }
  });
  await run('The phone: a song found opens as its own page', async () => {
    if (!phNew()) return;
    click(phHome); state.pnPage = null; await wait(60); const src = JSON.stringify(state.src);
    const inList = decks().find(d => d.song && d.key !== state.openItem) || decks().find(d => d.song), i = REMOTE.sent.length;
    if (inList) { A.findSong([inList.song.id, 0]); await wait(120);
      ok('one of the service opens there, on the Service place, and shows nothing', document.body.dataset.ph === 'playlist' && document.body.classList.contains('pn-open') && state.openItem === inList.key && !state.sheet && !sentSince(i).some(x => /^go /.test(x))); click('pnBack'); }
    const out = DOC.songs.find(x => !x.notInLibrary && !decks().some(d => d.song && d.song.id === x.id));
    if (out) { const j = REMOTE.sent.length; A.findSong([out.id, 0]); await until(() => all('#left .pn-line').length > 0, 2000);
      ok('any other opens as a page too, and the Service lists what it listed', !state.sheet && document.body.classList.contains('pn-open') && q('#left .pn-ph').textContent.includes(out.title) && JSON.stringify(state.src) === src && document.body.dataset.ph === 'playlist');
      ok('which shows nothing by itself', !sentSince(j).some(x => /^go /.test(x)));
      const k = REMOTE.sent.length, line = q('#left .pn-line'); ok('each slide is a key', !!line); if (line) { click(line); await wait(120); ok('a tap on a slide asks the app for it, by the song', sentSince(k).some(x => /^go \S+ 1$/.test(x))); }
      click('pnBack'); await wait(30); }
    ok('the old page of all slides is not where a found song goes', document.body.dataset.ph !== 'slides');
  });
  await run('The phone: More and Media', async () => {
    if (!phNew()) return;
    const seen = e => !!e && e.getClientRects().length > 0, had = { message: state.message, stageMsg: state.stageMsg, propsOn: state.propsOn }, count = () => { const e = q('.ph-nav [data-a="phTab:live"] small'); return e ? e.textContent.replace(/\s+/g, ' ').trim() : ''; };
    try {
      click('phTab:live'); await wait(80);
      ok('More opens with the screens, Messages and Timers, and the way to all of each', ['out:audience', 'out:stage', 'phSec:Messages', 'phSec:Timers', 'phMsgType'].every(a => seen(q(`#pnMore [data-a="${a}"]`))));
      ok('its keys carry words and are 44 px high or more', all('#pnMore .pn-key').filter(seen).every(k => k.textContent.trim().length > 1 && k.offsetHeight >= 44));
      Object.assign(state, { message: null, stageMsg: '', propsOn: [] }); render(); await wait(60); ok(`with nothing of More on the screens its key says only More (${count()})`, count() === '');
      state.message = DOC.messages[0].id; render(); await wait(60); const k = q(`#pnMore [data-a="message:${DOC.messages[0].id}"]`); ok(`a message on the screens: the key says 1 on screen, and its row has Clear (${count()})`, count() === '1 on screen' && !!k && k.textContent.trim() === 'Clear');
      state.message = null; state.stageMsg = 'Two minutes'; render(); await wait(60); ok('a stage message has its row with Clear', /Two minutes/.test(q('#pnMore').textContent) && seen(q('#pnMore [data-a="stageMsg:clear"]')));
      { DOC.messages.push({ id: 'typed1', name: 'Quick message', text: 'Nursery: a parent is needed', quick: true }); state.message = 'typed1'; render(); await wait(60); let i = REMOTE.sent.length; click('stageMsg:clear'); await wait(60); const one = sentSince(i).join(' | ');
        state.stageMsg = 'Two minutes'; state.message = 'typed1'; render(); await wait(60); i = REMOTE.sent.length; click('messageQuick:clear'); await wait(60); const two = sentSince(i).join(' | ');
        ok(`with a message on the stage and one on the screens, each Clear takes only its own (${one}; ${two})`, one === 'stage message clear' && /^message hide [^|]+$/.test(two)); DOC.messages = DOC.messages.filter(m => m.id !== 'typed1'); state.message = null; render(); await wait(30); }
    } finally { Object.assign(state, had); render(); }
    click('phTab:media'); await wait(80); const pick = q('.pn-mhead [data-a="menu:mediaSrc"]'), add = q('.pn-mhead [data-a="addMedia"]');
    ok('Media: the list’s name, then Change and Add, each a word', seen(pick) && seen(add) && pick.textContent.trim() === 'Change' && add.textContent.trim() === 'Add' && [pick, add].every(e => e.offsetHeight >= 44) && q('.pn-mhead b').getBoundingClientRect().left <= 16);
    ok('no Add tile stands among the pictures', !all('#media .sh-addtile').some(seen));
    click(phHome); await wait(30);
  });
  await run('The phone: Esc right after a text box closes clears nothing', async () => {
    if (!phNew()) return;
    const f = q('#find'); f.focus(); await wait(30); f.blur(); const i = REMOTE.sent.length; key('Escape'); await wait(60);
    ok('nothing is cleared within a second of the box closing', !sentSince(i).some(x => /^clear/.test(x)));
  });
  await run('Every way in, and the server’s limits', async () => {
    const back = async () => { await wait(40); return state.mode === 'show' && !!q('#slides .grid'); };
    // Bible opens: the phone's page on a phone, the wide one else. It sends nothing, and Service is one key away
    const phone = document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches, bible = async () => { await wait(40); const there = phone ? document.body.dataset.ph === 'bible' && state.mode === 'show' : state.mode === 'bible' && !!q('#slides #bRef'); phone ? click(phHome) : A.mode(['show']); await wait(); return there; };
    let r0 = refusals, i0 = REMOTE.sent.length; document.body.dispatchEvent(new KeyboardEvent('keydown', { key: '∫', code: 'KeyB', altKey: true, bubbles: true, cancelable: true }));
    ok('⌥B opens the Bible page', await bible() && refusals === r0);
    click('mode:bible'); ok('and so does its key', await bible() && refusals === r0 && !sentSince(i0).some(x => /^bible/.test(x)));
    r0 = refusals; document.body.dispatchEvent(new KeyboardEvent('keydown', { key: '´', code: 'KeyE', altKey: true, bubbles: true, cancelable: true }));
    ok('⌥E too', await back() && refusals > r0);
    r0 = refusals; document.body.dispatchEvent(new KeyboardEvent('keydown', { key: ',', code: 'Comma', metaKey: true, bubbles: true, cancelable: true }));
    ok('⌘, too', await back() && refusals > r0);
    r0 = refusals; document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'b', code: 'KeyB', metaKey: true, bubbles: true, cancelable: true }));
    ok('⌘B opens the Bible page too', await bible() && refusals === r0);
    r0 = refusals; click(`[data-a="editSlide:${HK()},0"]`); ok('the pencil on a slide too', await back() && refusals > r0);
    const keep = q('[data-a="clear:all"]'); tick(); tick(); ok('the clock ticks in place: the buttons under the pointer stay the same buttons', keep.isConnected && keep === q('[data-a="clear:all"]'));
    ok('slides are read two at a time at most', (REMOTE.maxLoading || 0) <= 2);
    const img = q(`[data-a="go:${HK()},0"] .sl-img`); img.dispatchEvent(new Event('error'));
    ok('a slide picture the app can’t give leaves its words showing', img.hidden && /harbour lights are shining/i.test(q(`[data-a="go:${HK()},0"] .sl-words`).textContent));
    let i = REMOTE.sent.length; key('ArrowRight'); key('ArrowRight'); key('ArrowRight');
    ok('a held key doesn’t flood the app', sentSince(i).filter(x => x.startsWith('next')).length === 1);
    await stepped();
    const atEnd = refusals, hintWas = (q('#hint') || {}).textContent; i = REMOTE.sent.length; key('ArrowLeft'); await wait(40);
    ok('at an end the app answers ok with the why, and the page says nothing', sentSince(i).some(x => x.startsWith('previous')) && refusals === atEnd && (q('#hint') || {}).textContent === hintWas);
  });
  await run('Names, and someone else changing the playlist', async () => {
    const v = REMOTE.version;
    remoteTake({ type: 'change', version: v + 1, now: REMOTE.parts.live ? Date.now() + REMOTE.offset : Date.now(), parts: { messages: [{ name: 'Coffee, tea: after', text: 'In the hall', showing: false }] } });
    click('tab:Messages'); let i = REMOTE.sent.length; click(`message:${DOC.messages[0].id}`);
    ok('a name with a comma and a colon still works: ids are never built from names', sentSince(i).includes('message show Coffee, tea: after'));
    const pl = REMOTE.parts.playlist, items = pl.items.slice(), [h, a, b, ...rest] = items;
    state.openItem = HK();
    remoteTake({ type: 'change', version: v + 2, parts: { playlist: { ...pl, rev: 'reordered1', items: [h, { ...b, item: 2 }, { ...a, item: 3 }, ...rest.map(x => ({ ...x }))] } } });
    const open = playlist().items.find(x => x.id === state.openItem), so = open && byId(DOC.songs, open.song);
    ok('reordered elsewhere, the open item follows its song, not its place', !!so && so.title === 'Harbour Lights' && open.num === 3);
    await stepped(); i = REMOTE.sent.length; key('ArrowRight');
    ok('and Next is aimed at where it now is, with the new rev', sentSince(i).includes(HARB().uid ? `next --aim ${HARB().uid}` : 'next --aim 3 --rev reordered1'));
    await wait(120);
  });
  await run('Items by their own id, All Songs, and screen kinds (the app since 2342f24)', async () => {
    const v = REMOTE.version, pl = REMOTE.parts.playlist, uids = ['6148368d-7262-44cb-9cbf-389667f98e5b', '032fb9a3-4bc7-4f35-9cc6-23ca08c68153', '9f75b90a-22d8-4c2a-907d-cab4589f9399', 'a1b2c3d4-0000-4000-8000-000000000004', 'a1b2c3d4-0000-4000-8000-000000000005', 'a1b2c3d4-0000-4000-8000-000000000006'];
    const withUid = pl.items.map((x, n) => ({ ...x, item: n + 1, uid: uids[n] }));
    remoteTake({ type: 'change', version: v + 1, parts: { playlist: { ...pl, rev: 'u1', items: withUid } } });
    const harbourItem = playlist().items.find(x => x.song && byId(DOC.songs, x.song).title === 'Harbour Lights'); state.openItem = harbourItem.id; render();
    await stepped(); let i = REMOTE.sent.length; key('ArrowRight');
    ok('an item with its own id is aimed by it, with no rev needed', harbourItem.id === 'ru' + harbourItem.uid && sentSince(i).includes(`next --aim ${harbourItem.uid}`));
    const [h, a2, b2, ...rest] = withUid;
    remoteTake({ type: 'change', version: v + 2, parts: { playlist: { ...pl, rev: 'u2', items: [h, { ...b2, item: 2 }, { ...a2, item: 3 }, ...rest] } } });
    { const it = playlist().items.find(x => x.id === state.openItem); ok('moved elsewhere, the open item is the same item, by its id', state.openItem === harbourItem.id && it && byId(DOC.songs, it.song).title === 'Harbour Lights' && it.num !== harbourItem.num); }
    i = REMOTE.sent.length; allSongs(); await until(() => !!REMOTE.library);
    ok('All Songs opens with the app’s list, songs only, each by its id', sentSince(i).includes('songs') && librarySongs().map(s => s.title).join('|') === 'Sample song|Harbour Lights|Morning Hills');
    const hb = librarySongs()[1]; click(`openSong:${hb.id}`);
    ok('a song from All Songs shows its slides, read by its id', await until(() => byId(DOC.songs, hb.id) && byId(DOC.songs, hb.id).loaded) && sentSince(i).includes(`slides ${hb.appId}`));
    await wait(120); i = REMOTE.sent.length; click(`[data-a="go:lib-${hb.id},1"]`);
    ok('and a click on one goes up by the song’s id', sentSince(i).includes(`go ${hb.appId} #${byId(DOC.songs, hb.id).slides[1].id}`));
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { library: { songs: 3, rev: '4-1', libraries: [{ name: 'Hymns, old', songs: 3, missing: 1 }, { name: 'Not told' }] } } });
    const lib = DOC.libraries.find(l => l.name === 'Hymns, old'), libCount = name => { const row = all('.sh-src.lib').find(e => e.querySelector('.t').textContent === name); return row && ((row.querySelector('.meta') || {}).textContent || ''); };
    ok('a library not opened yet has the number of songs it lists, and none at all while that isn’t known', await until(() => libCount('Hymns, old') === '2') && libCount('Not told') === '');
    i = REMOTE.sent.length; click(`src:lib,${lib.id}`); await until(() => !!REMOTE.libs['Hymns, old']);
    ok('a library of its own opens with its songs, each by its id, leaving out one that can’t be found', sentSince(i).includes('library Hymns, old') && librarySongs().map(s => s.title).join('|') === 'Harbour Lights|Morning Hills');
    click(`src:pl,${frontPl().id}`);
    remoteTake({ type: 'change', version: v + 3, parts: { screens: { ...REMOTE.parts.screens, screens: [...REMOTE.parts.screens.screens, { name: 'Stage TV', kind: 'stage', shown: true, tone: 'good', doing: 'In a window' }] } } });
    ok('a stage screen is a stage screen', DOC.screens.length === 2 && DOC.screens[1].kind === 'Stage');
    await wait(120);
  });
  await run('Every control here sends, or says why not; none changes the page’s copy', async () => {
    const skip = /^(menu|tab|monitor|openItem|notesOpen|view|keysSheet|nav|src|sheetClose|macroOpen|mode|msgTo|messageOpen|mediaHide|goLiveSlide|addMedia)\b/;      // these only move this page's own view (addMedia opens this device’s own file picker)
    const els = all('#layers [data-a], #pgFoot [data-a], #tabbody [data-a], #foot [data-a], #media [data-a]').filter(e => !skip.test(e.dataset.a) && !e.disabled);
    let bad = [];
    for (const e of els) { const a = e.dataset.a, before = JSON.stringify(DOC), s0 = REMOTE.sent.length, r0 = refusals;
      const live = q(`[data-a="${a}"]`); if (!live) continue; live.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true })); closeSheet(); closeMenu(); await wait(5);
      if (JSON.stringify(DOC) !== before || (REMOTE.sent.length === s0 && refusals === r0)) bad.push(a); }
    ok(`every one (${els.length}) sent a command or said why, and changed nothing here${bad.length ? ': ' + bad.join(' ') : ''}`, els.length > 10 && !bad.length);
  });
  await run('A message’s time and timers', async () => {
    // The app's own test (messages.rs) has the same rows: what is typed, and what the screens show (here with each timer's seconds in place of its time)
    const had = { timers: DOC.timers, messages: DOC.messages, open: state.msgOpen, draft: state.quickDraft, message: state.message }, wrong = [], overlay = [];
    try {
      DOC.timers = [['Sermon', 60], ['sermon', 120], ['Part 1: Talk', 180], ['A}B', 240], ['A', 300], ['Walk  In', 360], ['Twin', 420], ['Twin', 480], ['Проповедь', 540], ['Λογος', 600]].map(([name, left], n) => ({ id: 'tk' + n, name, kind: 'down', start: left, left, run: false }));
      const now = { timers: Object.fromEntries(DOC.timers.map((t, n) => ['z' + (90 - n), { number: n + 1, name: t.name, left: t.left }])) };      // as the overlays have them: by id, in no order
      for (const [typed, want] of [['{Clock} {clock} {CLOCK} { Clock }', 'C C C C'], ['{Timer: Sermon} {timer:Sermon} {TIMER : Sermon }', '60 60 60'], ['{Timer: sermon} {Timer: SERMON}', '120 60'], ['{timer:part 1: talk}', '180'],
        ['{Timer: A}B} {Timer: A} {Timer: A}, {Timer: A}', '240 300 300, 300'], ['{timer:walk in}{timer:Twin}', '360420'], ['{timer:проповедь}', '540'], ['{timer:ΛΟΓΟΣ}', '600'], ['In {Timer: Gone} now{timer:}{Timer: }', 'In  now'],
        ['{sic} {Clocks} {Timer} {Timer Sermon} {} {', '{sic} {Clocks} {Timer} {Timer Sermon} {} {'], ['{Timer: Sermon', '{Timer: Sermon'], ['{Timer: oops {Clock} {{Clock}}', '{Timer: oops C {C}']]) {
        const got = fillMessage(typed, () => 'C', t => String(t.left)); if (got !== want) wrong.push(`${typed}: ${got}`);
        const over = overlayRules.filled(typed, now, () => 'C', t => String(t.left))(); if (over !== want) overlay.push(`${typed}: ${over}`); }
      ok(`the overlays fill in the same ${overlay.join('; ')}`, !overlay.length);
      let asked = 0, left = 5; const again = overlayRules.filled('{timer:A} '.repeat(5000), now, () => 'C', () => { asked++; return String(left); }), first = again(); left = 4;
      ok('an overlay works out a timer once however often it is named, and shows it when it changes', asked === 1 && first === '5 '.repeat(5000) && again() === '4 '.repeat(5000) && asked === 2);
      // Words made to be slow (64 KB of tokens never closed) are read in one pass; the bound is far above what that takes
      DOC.timers = [...DOC.timers, ...['}'.repeat(999), '{timer:'.repeat(142)].map((name, n) => ({ id: 'tl' + n, name, kind: 'down', start: 1, left: 1, run: false }))]; const from = performance.now();
      for (const slow of ['{timer:'.repeat(9000) + '}', '{timer:'.repeat(4600) + '}'.repeat(32000), '{'.repeat(64000)]) { fillMessage(slow, () => 'C', () => 'T'); overlayRules.filled(slow, { timers: Object.fromEntries(DOC.timers.map((t, n) => ['s' + n, { number: n + 1, name: t.name }])) }, () => 'C', () => 'T')(); }
      const took = Math.round(performance.now() - from); ok(`and words made to be slow don’t hold the page (${took} ms)`, took < 10000);
      ok(`are filled in as on the screens, in the old form too, and other braces stay ${wrong.join('; ')}`, !wrong.length);
      DOC.messages = [{ id: 'mt1', name: 'Soon', text: 'In {timer:Gone}', leaves: 0, look: 'Band' }, { id: 'mt2', name: 'Talk', text: 'In {timer:Sermon}', leaves: 0, look: 'Band' }];
      state.message = null; state.quickDraft = 'In {Timer: Gone}'; state.msgOpen = 'mt2'; click('tab:Messages'); if (q('[data-a="msgTo:screens"]')) click('msgTo:screens'); renderRight();
      const says = () => all('#tabbody .say, #quickNone').filter(e => !e.hidden && /There is no such timer/.test(e.textContent)).length;
      ok('a timer that isn’t there is said under the typed words and on the message’s card, and on no other', says() === 2);
      const type = words => { const f = q('#quickMsg'); f.value = words; f.dispatchEvent(new Event('input', { bubbles: true })); };
      type('Welcome {sic}'); const without = says(); type('In {timer:Gone}'); ok('and it comes and goes as the words are typed', without === 1 && says() === 2); type('');
      const hint = () => { const f = q('[data-c="messageSet:mt2,text"]'); return f ? f.closest('label').title : ''; }, bad = [];
      for (const code of ['de', 'es', 'ru', 'uk']) { await UI.set(code); await wait(60); if (/What the screens/.test(hint()) || !/\{Clock\}/.test(hint()) || !/\{Timer: Name\}/.test(hint()) || /There is no such timer/.test(q('#tabbody').textContent)) bad.push(`${code}: ${hint()}`); }
      ok(`the hint beside the words is in the app’s language, its {Clock} and {Timer: …} as they are typed ${bad.join('; ')}`, !bad.length);
    } finally { await UI.set('en'); DOC.timers = had.timers; DOC.messages = had.messages; state.msgOpen = had.open; state.quickDraft = had.draft; state.message = had.message; click('tab:Timers'); }
  });
  await run('The timer an overlay’s address names', async () => {
    const list = names => ({ timers: Object.fromEntries(names.map((name, n) => ['z' + (90 - n), { number: n + 1, name }])) }), at = (names, name) => (overlayRules.timerCalled(list(names), name) || {}).number;
    const names = ['Проповедь', 'проповедь', 'Walk  In', '7', 'Twin', 'Twin'];
    ok('none: the first in the list, also when one is added, and with a name of digits after it', at(names, '') === 1 && at([...names, 'Extra', '1'], '') === 1 && at([], '') === undefined);
    ok('the one called exactly so, before one that differs in capitals', at(names, 'проповедь') === 2 && at(names, 'Проповедь') === 1);
    ok('else the first that differs in capitals or spaces', at(names, 'ПРОПОВЕДЬ') === 1 && at(names, ' walk in') === 3);
    ok('a name of digits, the first of two alike, and none that isn’t there', at(names, '7') === 4 && at(names, 'Twin') === 5 && at(names, 'Gone') === undefined);
  });
  await run('A message shown once', async () => {
    click('tab:Messages'); if (q('[data-a="msgTo:screens"]')) click('msgTo:screens'); q('#quickMsg').value = 'Lights on, north lot'; let i = REMOTE.sent.length;
    click('messageQuick:show');
    ok('goes to the app as its quick message', sentSince(i).includes('message show --text Lights on, north lot'));
    if (q('[data-a="msgTo:stage"]')) { click('msgTo:stage'); q('#stageMsg').value = 'Two minutes'; i = REMOTE.sent.length; click('stageMsg:show');
      ok('a message for the stage goes to the app as its stage message', sentSince(i).includes('stage message Two minutes')); click('msgTo:screens'); }
    click('tab:Timers');
  });
  await run('The sample beats like the app, so it stays connected', async () => {
    // The app sends a beat every 15 seconds and the page counts a connection dead after 30 without one; a stand-in that never beat
    // was counted dead every half minute, connected again, and came back in English. Here its beat is made quick to be seen.
    if (typeof FixtureSocket !== 'function') return;
    const was = FixtureSocket.BEAT; FixtureSocket.BEAT = 40;
    const ws = new FixtureSocket(); let beats = 0; ws.addEventListener('message', e => { try { if (JSON.parse(e.data).type === 'beat') beats++; } catch (_) {} });
    await new Promise(r => setTimeout(r, 200)); ws.close(); const after = beats; await new Promise(r => setTimeout(r, 120));
    FixtureSocket.BEAT = was;
    ok('the stand-in sends beats', after >= 2);
    ok('and stops when it is closed', beats === after);
    ok('as often as the app does, every 15 seconds', was === 15000);
  });
  await run('The phone: a picture in Service says Tap, not Click', async () => {
    if (!(document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches && matchMedia('(hover: none)').matches)) return;      // a phone, touched
    click('phTab:playlist'); await wait();
    const pic = [...document.querySelectorAll('#left [data-a^="openItem:"]')].find(e => (deckByKey(e.dataset.a.split(':')[1]) || {}).media);
    if (!pic) return ok('the sample has a picture in Service', false);
    const i = REMOTE.sent.length; click(pic); await wait();
    const say = q('.grid .slide .lbl.say');
    ok('opening it sends nothing', !sentSince(i).filter(x => !/^slides /.test(x)).length);      // but the page's own reading of the service, which goes on at its pace
    ok('its key says Tap to show it', !!say && say.textContent.trim() === 'Tap to show it');
    { // the sample has no media playlist in Service, so its card is drawn here, as Service draws it
      const box = document.createElement('div'); put(box, deckHTML({ kind: 'mediaPlaylist', key: 'check-mp', title: 'Check', mp: { id: 'check-mp', name: 'Check', items: [] } }));
      const lbl = [...box.querySelectorAll('.grid .slide .lbl')].find(e => /play them round/.test(e.textContent));
      ok('a media playlist’s key says tap to play them round, put in the app’s language', !!lbl && /tap to play them round/.test(lbl.textContent) && lbl.classList.contains('say'));
      put(box, deckHTML({ kind: 'mediaPlaylist', key: 'check-mp', title: 'Check', mp: { id: 'check-mp', name: 'Check', items: ['a'], announce: true } }));
      ok('one set to the announcements says that it plays over the slides', box.querySelector('.grid .slide .lbl.say').textContent === 'Plays on Announcements · over the slides'); }
    click(phHome); await wait();
  });
  await run('The phone: Audience and Stage ask before they switch the screens off', async () => {
    if (!(document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches)) return;      // the phone view only
    const sent = i => sentSince(i).filter(x => /^(audience|stage) /.test(x)), open = () => !q('#sheet').hidden;
    const keys = () => [...q('#sheet').querySelectorAll('[data-a^="sheetBtn:"]')], key = w => keys().find(b => b.textContent.trim() === w);
    const was = { audience: state.audience, stage: state.stage }; state.audience = true; state.stage = true; render(); await wait();
    let i = REMOTE.sent.length; click('out:audience');
    ok('a tap on Audience sends nothing yet, and asks', sent(i).length === 0 && open() && /audience screens off/i.test(q('#sheet').textContent));
    { const k = keys(), next = q('.mobilebar [data-a="step:1"]'), r = b => b.getBoundingClientRect(), last = k[k.length - 1];
      ok('Cancel, not Switch Off, is the key on the right, where Next is', last && last.textContent.trim() === 'Cancel' && !!key('Switch Off') && (!next || r(key('Switch Off')).right <= r(next).left + 1 || r(key('Switch Off')).bottom <= r(next).top + 1 || r(key('Switch Off')).top >= r(next).bottom - 1));
      ok('and Switch Off stays in the left half, clear of a Next as wide as half the bar', r(key('Switch Off')).right <= innerWidth / 2); }
    click(key('Cancel')); ok('Cancel leaves them as they are', sent(i).length === 0 && !open());
    click('out:stage'); ok('Stage asks too', sent(i).length === 0 && open() && /stage screens off/i.test(q('#sheet').textContent));
    state.stage = false; render(); await wait();      // meanwhile someone switches them at the computer
    click(key('Switch Off')); ok('Switch Off always switches off, whatever happened meanwhile', sent(i).join('|') === 'stage off' && !open());
    i = REMOTE.sent.length; state.audience = false; render(); await wait(); click('out:audience');
    ok('switching them on again is one tap, with no question', sent(i).join('|') === 'audience on' && !open());
    state.audience = was.audience; state.stage = was.stage; render(); await wait();
  });
  // The checks run upright. This puts the sideways rules into force while `f` measures (the page's own sheet, so the policy
  // allows it); `low` adds those for very little height. Widths stay the upright phone's.
  const sideways = async (low, f) => {
    const isSide = r => r.media && r.media.mediaText.includes('orientation: landscape') && !/720px|640px/.test(r.media.mediaText) && (low || !r.media.mediaText.includes('340px'));
    const sheet = [...document.styleSheets].find(sh => { try { return [...sh.cssRules].some(isSide); } catch { return false; } });
    const inner = [...sheet.cssRules].filter(isSide).flatMap(r => [...r.cssRules].map(x => x.cssText)), at = sheet.cssRules.length; inner.forEach((t, k) => sheet.insertRule(t, at + k));
    try { await wait(); await f(); } finally { for (let k = inner.length - 1; k >= 0; k--) sheet.deleteRule(at + k); await wait(); }
  };
  const box = n => (n = typeof n === 'string' ? q(n) : n) && n.getBoundingClientRect();
  await run('The four-place view: a page opens at its start, however far the list was scrolled', () => atComputer(async app => {
    if (!phNew()) return;
    const all = [...'ABCDEFGHIJKLMNOPQRST']; for (const k of all) app.songs[k] = [1, 2, 3].map(n => ({ id: app.slide(k, n), group: `Verse ${n}`, words: `${k} ${n}` })); app.put(all); for (const k of 'KL') await app.read(k); click(phHome); await wait(80); const b = q('#left'), row = k => q(`#left [data-a="openItem:ru${app.uid(k)}"]`);
    b.scrollTop = 1e5; await wait(80); const far = b.scrollTop; row('K').scrollIntoView({ block: 'center' }); await wait(300); const at = b.scrollTop; ok(`the list is scrolled (${Math.round(at)} of ${Math.round(far)})`, at > 100);
    click(`#left [data-a="openItem:ru${app.uid('K')}"]`); await wait(200); ok(`the page of an item is at its start, its first line in sight (${b.scrollTop})`, b.scrollTop === 0 && !!q('#left .pn-line'));
    click('pnBack'); await wait(200); ok(`and back, the list stands where it stood (${Math.round(b.scrollTop)})`, Math.abs(b.scrollTop - at) < 3);
  }));
  await run('The four-place view: Next says what it brings', () => atComputer(async app => {
    if (!phNew()) return;
    app.put(['A', 'B', 'C']); for (const k of 'ABC') await app.read(k); click(phHome); await wait(80);
    const live = (k, n, next, at) => app.take({ live: { ...REMOTE.parts.live, live_item: app.order.indexOf(k) + 1, next, next_slide: at || null, live: { id: app.sid(k), kind: 'song', number: 1, song: k, slide: n, slides: 3, words: app.songs[k][n - 1].words, item: null, playlist: null } } });
    const says = () => q('#pnNext').textContent, dim = () => document.body.classList.contains('pn-nonext'), slide = (g, w) => ({ kind: 'slide', title: 'A', group: g, words: w }), end = { kind: 'end', of: 'item' }, open = k => click(`#left [data-a="openItem:ru${app.uid(k)}"]`), back = () => { if (q('[data-a="pnBack"]')) click('pnBack'); };
    live('A', 1, slide('Verse 2', 'A 2'), 2); await wait(200); const at = box('.mobilebar .nextbtn');
    ok(`the slide the app names, by its part and first words (${says()})`, /Verse 2/.test(says()) && /A 2/.test(says()) && !dim());
    live('A', 2, slide('Chorus', 'A 1'), 1); await wait(200); ok(`even one above: a chorus sung after each verse (${says()})`, /Chorus/.test(says()));
    open('B'); await wait(200); ok(`a song opened is what Next brings: its name (${says()})`, says() === app.deck('B').title && !dim());
    { const i = REMOTE.sent.length; click('step:1'); await wait(60); ok(`and Next puts it up (${sentSince(i).join(' | ')})`, sentSince(i).some(x => /^next/.test(x))); await stepped(); }
    live('B', 1, { ...slide('Verse 2', 'B 2'), title: 'B' }, 2); await wait(200); ok(`up, Next goes on in it (${says()})`, /Verse 2/.test(says()));
    live('C', 3, { kind: 'end', of: 'playlist' }); back(); open('C'); await wait(200); ok(`at the very end the key is dim and names nothing (${says()})`, dim() && says() === '');
    ok('and has not moved or changed size', ['top', 'left', 'width', 'height'].every(k => box('.mobilebar .nextbtn')[k] === at[k])); back();
  }));
  await run('The four-place view: a page goes along with the show, and what comes after goes past films and playlists', () => atComputer(async app => {
    if (!phNew()) return;
    { const B = REMOTE.parts.bin || {}; app.take({ bin: { ...B, items: [...(B.items || []), { id: '0f0f0f0f-0000-4000-8000-0000000000f1', number: 91, name: 'Welcome Film', kind: 'video', fit: 'fit' }], playlists: [...(B.playlists || []), { id: '0f0f0f0f-0000-4000-8000-0000000000f2', name: 'Notices', items: [], announce: true }] } }); await wait(60); }
    const film = DOC.media.find(x => x.num === 91), list = DOC.mediaPlaylists.find(x => x.name === 'Notices'); if (!film || !list) return ok('the check’s film and media playlist are in the bin', false);
    app.put(['A', 'B', 'C', 'D', 'E']); const P = REMOTE.parts.playlist, M0 = REMOTE.parts.media || {};
    app.take({ playlist: { ...P, rev: P.rev + '1', items: P.items.map((it, n) => n === 1 ? { ...it, kind: 'media', id: null, number: film.num, title: film.name } : n === 3 ? { ...it, kind: 'media_playlist', id: null, title: list.name } : it) } });
    for (const k of 'ACE') await app.read(k); click(phHome); state.pnPage = null; render(); await wait(120);
    const keys = decks().map(d => d.key), after = () => (q('#left .pn-after [data-a^="openItem:"]') || { dataset: {} }).dataset.a, open = n => click(`#left [data-a="openItem:${keys[n]}"]`), back = () => { if (q('[data-a="pnBack"]')) click('pnBack'); };
    const press = async el => { const i = REMOTE.sent.length; click(el); await wait(60); return sentSince(i).filter(x => /^(go|media|media-playlist) /.test(x)).join('|'); };
    ok('the service has a song, a film, a song, a media playlist and a song', decks().length === 5 && !!decks()[1].media && !!decks()[3].mp);
    open(0); await wait(120); ok(`after the first song stands the film (${after()})`, after() === `openItem:${keys[1]}`);
    let sent = await press(q('#left .pn-after [data-a^="openItem:"]')); ok(`its name opens it and shows nothing (${sent})`, !sent && !!q('#left .pn-tile') && after() === `openItem:${keys[2]}`);
    sent = await press(q('#left .pn-tile')); ok(`a tap on its picture puts the film up (${sent})`, /^media show /.test(sent));
    app.take({ media: { ...M0, showing: { id: film.id }, media_playlist: null, video: { playing: true, position_ms: 2000, duration_ms: 90000, starts_at: 0, ends_at: 90, end_action: 'stop', loop: false, mute: false, volume: 80 } } }); await wait(200);
    ok('with the film up its page has Pause, Start Over and the sound, each a word', ['play', 'restart', 'mute'].every(a => { const k = q(`#left .pn-film [data-a$=":${a}"]`); return k && k.getClientRects().length && k.offsetHeight >= 44 && k.textContent.trim().length > 3; }));
    ok('and the picture’s row at the top names it', /Welcome Film/.test(q('#pnUp-pic').textContent) && !q('#pnUp-pic').classList.contains('none'));
    { const i = REMOTE.sent.length; click('#pnTop [data-a="clear:media"]'); await wait(60); ok(`its Clear takes the picture only (${sentSince(i).join(' | ')})`, sentSince(i).join() === 'clear media'); }
    app.take({ media: { ...M0, showing: null, media_playlist: null, video: null } }); await wait(120); ok('with the film gone its keys have gone too', !q('#left .pn-film [data-a]'));
    back(); open(3); await wait(120); sent = await press(q('#left .pn-tile')); ok(`a media playlist is put up the same way (${sent})`, /^media-playlist play /.test(sent)); ok(`and after it stands the last song (${after()})`, after() === `openItem:${keys[4]}`);
    // What the tile is for can change under a finger: then it puts nothing up
    { await wait(500); const k = q('#left .pn-tile'), was = k.dataset.a, i = REMOTE.sent.length; await iphone(k, { during: () => { k.dataset.a = `phShowMedia:${keys[1]}`; }, late: 60 }); await wait(60); const up = sentSince(i).filter(x => /^(go|media|media-playlist) /.test(x)).join('|'); ok(`a picture that is another once the finger lifts puts nothing up (${up || 'nothing'})`, !up); if (k.isConnected) k.dataset.a = was; }
    back(); open(4); await wait(120); ok('after the last item stands nothing', !after()); back(); await wait(500);
  }));
  await run('The four-place view: the Bible box, More’s words and a film’s tile', async () => {
    if (!phNew()) return;
    const tab = state.phTab;
    try {
      click('phTab:live'); await wait(80);
      { const had = state.propsOn, word = () => (q('#phRow-props .pn-onw') || { textContent: '' }).textContent.replace(/\s+/g, ' ').trim();
        if (q('#phRow-props')) { state.propsOn = ['a', 'b']; render(); await wait(60); const two = word(); state.propsOn = []; render(); await wait(60); const none = word(); state.propsOn = had; render();
          ok(`More’s Props row says how many are on the screens, and nothing with none (${two} · ${none})`, two === '2 on' && none === ''); } }
      click('phTab:media'); await wait(80);
      { const m = DOC.media.find(x => x.video); if (m) { const len = m.length; m.length = 0; render(); await wait(60); const said = all('.bin .vlen span').some(e => e.textContent === 'Video' && e.getClientRects().length); m.length = len; render();
          ok('a film whose length the app does not send says Video on its tile', said); } }
      click('phTab:bible'); await wait(120);
      { const f = q('#phBRef'); if (f) { f.blur(); f.value = 'John 3:16'; f.focus(); f.dispatchEvent(new FocusEvent('focusin', { bubbles: true })); await wait(60);
          ok(`a tap on the Bible box picks what is in it, so typing replaces it (${f.selectionStart}-${f.selectionEnd})`, document.activeElement !== f || (f.selectionStart === 0 && f.selectionEnd === f.value.length)); ok('the box took the keyboard', document.activeElement === f || !document.hasFocus()); f.value = ''; f.blur(); } }
    } finally { click('phTab:' + tab); await wait(60); }
  });
  await run('The four-place view leaves the wide page as it was', async () => {
    if (innerWidth < 1000) return;
    render(); await wait(60);
    ok('the wide page has no box of the phone’s top, Media or page in sight, and has its live picture', !!q('.right .program .monitor') && ['#pnMedia', '#pnTop', '.pn-page', '.mobilebar'].every(s => !q(s) || !q(s).getClientRects().length) && !q('#pnMedia'));
    const foot = q('.center > .foot'), media = q('#media');
    ok('and the pictures stand right after the foot, as their look needs', !!foot && !!media && foot.nextElementSibling === media);
  });
  await run('The phone view holds for a phone held sideways, and lays out for it', async () => {
    // A touch phone held sideways (landscape, at most 500 px high) gets every phone rule, the page's own test for the phone view
    // says so too, and the sideways layout keeps Prev and Next on screen.
    const SIDE = '(pointer: coarse) and (orientation: landscape) and (max-height: 500px)', SHORT = ['(max-device-width: 500px)', '(max-device-height: 500px)'];
    const media = [...document.styleSheets].flatMap(sh => { try { return [...sh.cssRules]; } catch { return []; } }).filter(r => r.media).map(r => r.media.mediaText);
    const phone = media.filter(m => m.includes('max-width: 720px'));
    ok('every phone rule holds for a phone held sideways too', phone.length > 50 && phone.every(m => m.includes(SIDE) && SHORT.every(x => m.includes(x))));
    { const pick = document.createElement('select'); $('sheet').append(pick); const im = getComputedStyle(pick).backgroundImage; pick.remove();
      ok('a choice in a sheet has its arrow, and no picture the page’s policy refuses', !(document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches) || (/gradient/.test(im) && !/data:/.test(im))); }
    ok('no style asks for a picture the page’s policy refuses', [...document.styleSheets].every(sh => [...sh.cssRules].every(r => !/url\(["']?data:/.test(r.cssText))));
    ok('the page’s own phone test says so too', typeof PH_QUERY === 'string' && PH_QUERY.includes('(max-width: 720px)') && PH_QUERY.includes(SIDE) && SHORT.every(x => PH_QUERY.includes(x)));
    ok('a tablet never counts: only a screen whose short side is at most 500 px', phone.every(m => m.split(',').filter(q => q.includes(SIDE)).every(q => SHORT.some(x => q.includes(x)))));
    ok('a phone that says it can hover counts as well: no rule asks for hover', [PH_QUERY, ...media.filter(m => m.includes('orientation: landscape'))].every(m => !m.includes('hover')));
    ok('a phone held upright whose keyboard makes the page low doesn’t: its width is at most 500 px', PH_QUERY.split(',').filter(x => x.includes('max-device-width')).every(x => x.includes('(min-width: 501px)')));
    if (!(document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches)) return;
    const was = document.body.dataset.ph; if (q('[data-a="phTab:remote"]')) click(phHome); await wait();
    if (phNew()) { await sideways(true, async () => {        // the view of four places
        const nav = box('.mobilebar > .ph-nav'), prev = box('.mobilebar [data-a="step:-1"]'), next = box('.mobilebar [data-a="step:1"]'), clr = box('.mobilebar [data-a="clear:all"]'), strip = box('#pnTop'), pic = box('#pnTop .monitor');
        ok(`sideways, Clear All, Prev and Next stand in a column at the right edge, Clear All apart and Next the largest (${Math.round(prev.top - clr.bottom)} px apart, Next ${Math.round(next.height)} high)`, clr.bottom <= prev.top && prev.bottom <= next.top && [prev, next].every(r => Math.abs(r.left - clr.left) < 2) && next.right > innerWidth - 24 && next.height >= prev.height && prev.top - clr.bottom >= 12 && [clr, prev, next].every(r => r.height >= 44));
        ok('the places stand in a column at the left edge, each a key of 44 px or more', nav.left < 24 && nav.height > nav.width && all('.mobilebar > .ph-nav button').every(e => box(e).height >= 44) && nav.bottom <= innerHeight);
        ok('and the live picture with both Clear keys stands between them, at the top', strip.top < 2 && pic.left >= nav.right && parseFloat(getComputedStyle(q('#pnTop')).paddingRight) >= innerWidth - next.left && all('#pnTop .pn-clr').every(e => box(e).height >= 44));      // these checks lay a page as narrow as an upright phone out sideways, so there is no room to measure the row itself
        ok('the list has the room between them, down to the page’s end', box('#left').left >= nav.right - 1 && box('#left').right <= next.left + 1);
        { const small = all('.mobilebar button').filter(x => x.getClientRects().length && x.getBoundingClientRect().height < 44).map(x => `${x.dataset.a} ${Math.round(x.getBoundingClientRect().height)}`); ok(`and every key there is at least 44 px high (${small.join(', ')})`, !small.length); }
        ok('and the bar is as high as the page keeps free for it', Math.abs(box('.mobilebar').height - parseFloat(getComputedStyle(q('.main')).paddingBottom || 0)) < 3 || Math.abs(innerHeight - box('.mobilebar').top - box('.mobilebar').height) < 1); });
      if (was && q(`[data-a="phTab:${was}"]`)) click(`phTab:${was}`); await wait(); return; }
    await sideways(true, async () => {
      const nav = box('.mobilebar > .ph-nav'), prev = box('.mobilebar [data-a="step:-1"]'), next = box('.mobilebar [data-a="step:1"]');
      const now = box('#phRemote > .phr-now'), pad = box('#phRemote > .phr-next'), words = box('#phRemote > .phr-now .phr-words');
      ok('sideways, the tabs, Prev and Next share one row along the bottom', nav && prev && next && Math.abs((nav.top + nav.bottom) / 2 - (prev.top + prev.bottom) / 2) < 8 && nav.right <= prev.left && prev.right <= next.left);
      ok('sideways, what is on screen and the Next pad sit side by side, as tall as each other', now && pad && Math.abs(now.top - pad.top) < 1 && now.right <= pad.left && Math.abs(now.height - pad.height) < 1);
      ok('and the words on screen show', words && words.height >= 40);
      const small = [...document.querySelectorAll('.mobilebar button, #phRemote > .phr-item, #phRemote > .phr-next')].filter(x => x.getClientRects().length).filter(x => { const r = x.getBoundingClientRect(); return r.height < 44; });      // their width comes from the phone's width, which the checks can't make sideways
      ok('and every key there is at least 44 px high', small.length === 0);
      const bar = box('.mobilebar');
      ok('and they fill the room down to the bottom row', now && bar && bar.top - now.bottom >= 0 && bar.top - now.bottom < 24);
    });
    if (was && was !== 'remote' && q(`[data-a="phTab:${was}"]`)) click(`phTab:${was}`); await wait();
  });
  await run('The phone sideways: a video, the notice and a menu keep their place over the bar', async () => {
    if (!(document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches)) return;
    const vid = 'aaaaaaaa-0000-4000-8000-000000000003', kept = { bin: REMOTE.parts.bin, media: REMOTE.parts.media, live: REMOTE.parts.live }, over = (a, b) => a && b && b.top - a.bottom >= 0 && b.top - a.bottom < 24;
    click(phHome); await wait();
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...kept.live, message: DOC.messages[0].name }, bin: { ...kept.bin, items: [...kept.bin.items, { id: vid, kind: 'video', name: 'Morning light.mp4', number: 2, fit: 'fill', loop: false }] },
      media: { announcements: null, media_playlist: null, showing: { id: vid }, video: { playing: false, position_ms: 20000, duration_ms: 120000, starts_at: 0, ends_at: 120, end_action: 'stop', loop: false, mute: false, volume: 80 } } } });
    try {
      ok('a video’s keys are in the row over the bar', phNew() || await until(() => !!q('#pgFoot > .pg-ctx .lv-vid')));
      for (const low of [false, true]) await sideways(low, async () => { const say = low ? 'with little height: ' : '';
        const bar = foot(), row = box('#pgFoot > .pg-ctx'), key = box('#pgFoot > .vd-handle'), now = box('#phRemote > .phr-now'), pad = box('#phRemote > .phr-next');
        if (phNew()) ok(say + 'nothing stands over the page: a film’s keys are in Media', !row || !row.width); else { ok(say + 'the video’s row sits right over the bar', over(row, bar));
        ok(say + 'and its key is in it', key && key.top >= row.top && key.bottom <= row.bottom && key.right <= row.right); }
        if (!phNew()) { ok(say + 'what is on screen ends above it, and shows', over(now, row) && now.height >= 40);
        { const none = s => { const e = q('#phRemote > .phr-now > ' + s); return !!e && getComputedStyle(e).display === 'none'; };      // upright there is height enough, so what gives way is read, not measured
          ok(say + 'with a slide on, “Also on screen” gives way to its words' + (low ? ', and the label too' : ''), none('.phr-also') && none('.cap') === low); }
        ok(say + 'the Next pad keeps its height, clear of the row', over(pad, bar) && row.right <= pad.left); }
        const away = q('#rmAway'), hid = away.hidden; away.hidden = false;
        ok(say + 'the notice that the app is gone sits right over the bar', over(box(away), bar)); away.hidden = hid; });
      ok('upright it lies over the bar as before, under both', phNew() || over(box('#pgFoot > .pg-ctx'), box('.mobilebar')) && (phNew() || over(box('#phRemote > .phr-next'), box('#pgFoot > .pg-ctx'))));
    } finally { remoteTake({ type: 'change', version: REMOTE.version + 1, parts: kept }); await wait(); }
    click('phTab:live'); await wait(); click('menu:link'); await wait();
    try { await sideways(false, async () => { const menu = q('#menu');
      ok(`a menu sits right over the bar, and may use the height over it (${Math.round(foot().top - box(menu).bottom)} · ${getComputedStyle(menu).maxHeight} of ${innerHeight})`, over(box(menu), foot()) && parseFloat(getComputedStyle(menu).maxHeight) > innerHeight - (phNew() ? (innerHeight - foot().top) + 110 : 110)); });
    } finally { closeMenu(); click(phHome); await wait(); }
  });
  // The Bible page's look-ups, answered here as the app answers bible text (docs/cli.md): `answer` gives a reply, or a promise of one.
  const B_VERSE = (v, group) => ({ group: group || `John 3:${v}`, slide: 1, words: `Also ${v} / For ${v} / Johannes 3:${v} / John 3:${v}` });
  const B_FOUND = (passage, slides) => ({ ok: true, text: '', data: { bibles: ['lut1912', 'kjv'], passage, slides: slides || [B_VERSE(16), B_VERSE(17)], mark: `mark:${passage}` } });
  const phoneBible = async f => {
    if (!(document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches)) return;      // the phone view only
    const orig = window.remoteSend, live = REMOTE.parts.live, p = { answer: args => B_FOUND(args[2]) };
    // `shown` answers Show in the same way, in place of the stand-in; a refusal is said as remoteSend says one
    window.remoteSend = (args, quiet, at) => args[0] === 'bible' && args[1] === 'text' ? (REMOTE.sent.push(args), Promise.resolve(p.answer(args)))
      : p.shown && args[0] === 'bible' && args.includes('--show') ? (REMOTE.sent.push(args), Promise.resolve(p.shown(args)).then(r => { if (!r.ok) refuse(r.text); return r; })) : orig(args, quiet, at);
    p.type = async t => { const el = q('#phBRef'); el.value = t; el.dispatchEvent(new Event('input', { bubbles: true })); await wait(); };
    p.look = async t => { await p.type(t); click('#phBible [data-a="phBLook"]'); await wait(60); };
    p.show = () => q('#phBible [data-a="phBShow"]');
    // what is ready to go up: the view of four places has no Show, its verses go up by a tap, and the passage's name stands over them
    p.ready = ref => phNew() ? !p.show() && ((q('#phBible .pn-ph b') || {}).textContent || '').includes(ref) && all('#phBible .ph-b-v').length > 0 : !!p.show() && p.show().textContent.includes(ref);
    p.back = () => click(phNew() ? 'phTab:bible' : '#phBible [data-a="phBBack"]');
    p.live = async (on, more) => { remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...live, live_item: null, next_item: null, next: null, ...more, live: on } } }); await wait(60); };
    p.up = (more, v = 16) => p.live({ ...live.live, id: null, item: null, number: null, kind: 'passage', song: 'John 3:1-36', slide: v, slides: 36, words: B_VERSE(v).words }, more);
    p.clicks = async how => { const { slide_click, ...rest } = REMOTE.parts.app; remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { app: how ? { ...rest, slide_click: how } : rest } }); await wait(); };
    // John 3 has 20 verses, and a verse of it asked for is that verse alone
    p.chapter = args => { const m = /^John 3:(\d+)$/.exec(args[2]); return m ? B_FOUND(args[2], [B_VERSE(+m[1])]) : B_FOUND('John 3:1-20', Array.from({ length: 20 }, (_, n) => B_VERSE(n + 1))); };
    p.key = v => q(`#phBible [data-a="phBTap:${v - 1}"]`);
    // A finger's tap on a verse: `moved` slides it (px), `scrolls` moves the list under it, `swipe` is a list still running on when the finger comes down, `held` holds it (ms), `bare` is a click no finger made
    p.tap = async (v, o = {}) => { const el = p.key(v), at = { bubbles: true, cancelable: true, button: 0, pointerType: 'touch', clientX: 200, clientY: 300 + (o.y || 0) }, list = p.list(), rolls = () => list.dispatchEvent(new Event('scroll'));
      if (o.swipe) { el.dispatchEvent(new Event('touchmove', { bubbles: true })); rolls(); await wait(o.swipe); }
      if (!o.bare) { el.dispatchEvent(new PointerEvent('pointerdown', at)); if (o.moved) el.dispatchEvent(new PointerEvent('pointermove', { ...at, clientY: 300 + o.moved })); if (o.scrolls) { await wait(20); el.dispatchEvent(new Event('touchmove', { bubbles: true })); rolls(); }
        if (o.held) await wait(o.held); if (o.under) await o.under(); (el.isConnected ? el : document.body).dispatchEvent(new PointerEvent('pointerup', at)); }
      const on = o.lands ? p.key(v) : el; if (on.isConnected) on.dispatchEvent(new MouseEvent('click', { ...at, detail: 1, clientY: 300 + (o.moved || 0) + (o.y || 0) })); await wait(o.after == null ? 80 : o.after); };      // lands: on the key that stands there as the finger lifts
    p.list = () => { const e = $('phBList'); return e && getComputedStyle(e).display !== 'contents' ? e : $('phBible'); };      // what scrolls
    p.ring = () => all('#phBible .ph-b-v.cued').map(e => e.querySelector('i').textContent).join();
    p.onScreen = () => all('#phBible .ph-b-v.live').map(e => e.querySelector('i').textContent).join();
    const app = REMOTE.parts.app; state.openItem = HK(); remoteOpen('opened');      // the song on screen is the open item, so nothing is lined up
    try { click('phTab:playlist'); await wait(); click(phBibleKey()); await wait(); if (state.phBR) state.phBR.found = null; await f(p); }
    finally { window.remoteSend = orig; brNow.showed = null; remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live, app } }); click(phHome); await wait(); }
  };
  const putUp = v => `bible text John 3:${v}|bible John 3:${v} --show --expect mark:John 3:${v}`, ups = i => sentSince(i).filter(x => /--show/.test(x));
  await run('The phone’s Bible: a tap on a verse shows it, and nothing less does', () => phoneBible(async p => {
    p.answer = p.chapter; p.shown = () => ({ ok: true, text: '' }); await p.clicks('one'); await p.look('John 3'); await p.live(null);
    const list = p.list(), says = () => q('#phBNext').textContent, fresh = () => wait(560);
    ok('every verse is a key of 44 px or more, and the page says what a tap does', all('#phBible button.ph-b-v').length === 20 && all('#phBible .ph-b-v').every(e => box(e).height >= 44) && (phNew() ? !says() : /Tap a verse to show it\./.test(says())));      // the four-place view marks the next verse in the list and needs no words for one tap
    ok('with nothing of it on the screens Show is there for the whole of it', phNew() ? !p.show() : !!p.show() && /John 3:1-20/.test(p.show().textContent));
    list.scrollTop = 300; await wait(200); const top = list.scrollTop;
    for (const [name, o] of [['a finger that slides on it', { moved: 40 }], ['one that scrolls the list a little', { scrolls: true }], ['one that only stops the list as it runs on from a swipe', { swipe: 40 }], ['one held down', { held: 900 }], ['a click no finger made', { bare: true }]]) {
      const i = REMOTE.sent.length; await p.tap(16, o); ok(`${name} shows nothing, and asks for nothing`, !sentSince(i).length); await wait(200); }
    let i = REMOTE.sent.length; await p.tap(16, { swipe: 260 }); ok(`a tap once the list has come to rest shows the verse, by the mark of its own look-up (${sentSince(i).join('|')})`, sentSince(i).join('|') === putUp(16));
    ok('the passage, its name and the place in the list stay', q('#phBRef').value === 'John 3:1-20' && all('#phBible .ph-b-v').length === 20 && !q('[data-a="phBAgain"]') && Math.abs(list.scrollTop - top) < 2);
    ok('and it isn’t marked as on screen before the app says so', !p.onScreen());
    await p.up({ next: { kind: 'slide', title: 'John 3:1-36', group: 'John 3:17', words: 'For' } }); ok('up, it is marked, Next goes on from it through the chapter, and Show has gone', p.onScreen() === '16' && (phNew() ? /17/.test(q('#pnNext').textContent) : /through the chapter: John 3:17/.test(says())) && !p.show());
    await fresh(); REMOTE.lastStep = 0; i = REMOTE.sent.length; click('step:1'); await wait(20); ok('Next goes on in it, aimed at no song', phNew() ? /^next( --aim \S+)? --going-on$/.test(sentSince(i).join('|')) : sentSince(i).join('|') === 'next --going-on');      /* in the view of four places the item open in Service may be named too; the app goes on in what is on screen */ await stepped(); await p.up();
    i = REMOTE.sent.length; await p.tap(18, { after: 20 }); await p.tap(18); ok('a double tap shows it once', ups(i).join('|') === putUp(18).split('|')[1]); await fresh();
    i = REMOTE.sent.length; await p.tap(5, { after: 0 }); await p.tap(7, { y: 90 }); ok('of two verses tapped one after the other the last one goes up last', ups(i).pop() === putUp(7).split('|')[1]); await fresh();
    ok('nothing typed or opened is lost: Looked up holds only what was looked up', !phBR().recent.some(x => /3:(5|7|16|18)$/.test(x.ref)));
    // a change from the app while the finger is down doesn’t take the verse from under it
    await p.live(null); i = REMOTE.sent.length; await p.tap(12, { under: () => p.up() }); ok('a change from the app under the finger doesn’t lose the tap', ups(i).join('|') === putUp(12).split('|')[1]); await fresh();
    // the same passage looked up twice reads the same, and isn't drawn anew: its verses still answer
    { await p.look('John 3'); await p.look('John 3'); await wait(360); i = REMOTE.sent.length; await p.tap(8); ok('looked up a second time, its verses still show at a tap', ups(i).join('|') === putUp(8).split('|')[1]); await fresh(); }
    // another passage's answer comes while the finger is on a verse of the one still drawn
    { let give; await p.live(null); await p.look('John 3'); await fresh(); p.answer = () => new Promise(f => { give = f; }); await p.look('Psalm 23'); const other = B_FOUND('Psalm 23:1-6', Array.from({ length: 6 }, (_, n) => B_VERSE(n + 1, `Psalm 23:${n + 1}`))); p.answer = args => B_FOUND(args[2], [B_VERSE(5, args[2])]);
      i = REMOTE.sent.length; await p.tap(5, { under: async () => { give(other); await wait(60); } }); ok(`a passage that comes in under the finger isn’t shown in place of the verse read there (${sentSince(i).join('|')})`, !sentSince(i).length && phBR().found.passage === 'Psalm 23:1-6'); await wait(60); ok('and it is listed once the finger is up', all('#phBible .ph-b-v').length === 6); await fresh();
      i = REMOTE.sent.length; await p.tap(5); ok('then a tap shows its verse', ups(i).join('|') === 'bible Psalm 23:5 --show --expect mark:Psalm 23:5'); await fresh(); p.answer = p.chapter; await p.look('John 3'); await wait(360); }
    // the list drawn anew under the finger: the same verse, and another one in its place
    { const anew = async () => { $('phBMid').said = ''; phBRedraw(); await wait(20); }; i = REMOTE.sent.length; await p.tap(12, { lands: true, under: anew }); ok(`the same verse drawn anew under the finger goes up (${sentSince(i).join('|')})`, ups(i).join('|') === putUp(12).split('|')[1]); await fresh();
      i = REMOTE.sent.length; await p.tap(12, { lands: true, under: () => { const el = p.key(12), other = p.key(13).cloneNode(true); other.dataset.a = el.dataset.a; el.replaceWith(other); } }); ok(`another verse in its place shows nothing (${sentSince(i).join('|')})`, !sentSince(i).length);
      i = REMOTE.sent.length; await p.tap(12, { lands: true, under: () => { p.key(12).querySelector('span').textContent = 'Other words'; } }); ok(`nor do other words in the same key (${sentSince(i).join('|')})`, !sentSince(i).length);
      await anew(); await wait(360); i = REMOTE.sent.length; await p.tap(12); ok(`and the next tap shows the verse (${sentSince(i).join('|')})`, ups(i).join('|') === putUp(12).split('|')[1]); await fresh(); }
    // a line over the verses goes away just before the finger lands
    { phBSay(phBR(), 'Why it wasn’t shown.'); phBRedraw(); await wait(360); phBR().why = ''; phBRedraw(); i = REMOTE.sent.length; await p.tap(9); ok('a tap right after the verses have moved shows nothing', !sentSince(i).length); await wait(400); await p.tap(9); ok('and a moment later it does', ups(i).join('|') === putUp(9).split('|')[1]); await fresh(); }
  }));
  await run('The phone’s Bible: a finger’s tap on a verse counts when the page changes under it', () => phoneBible(async p => {
    p.answer = p.chapter; await p.look('John 3:1-20'); await wait(900); const shows = i => sentSince(i).filter(x => /--show/.test(x)).length;
    for (const [how, o, wants] of [['drawn anew', {}, 1], ['still', { anew: false }, 1], ['drawn anew, the click late', { late: 300 }, 1], ['and the finger drawn sideways', { by: [40, 0] }, 0]]) { const i = REMOTE.sent.length, said = await iphone(p.key(3), o); await wait(120); ok(`the page ${how} (${said} · ${shows(i)})`, shows(i) === wants); await wait(1100); }
  }));
  await run('The four-place view: a verse looked up comes in its chapter', () => phoneBible(async p => {
    if (!phNew()) return; p.answer = p.chapter; p.shown = () => ({ ok: true, text: '' }); await p.clicks('one'); await p.live(null); let i = REMOTE.sent.length; await p.look('John 3:16'); const list = p.list(), at = v => p.key(v).getBoundingClientRect(), box = list.getBoundingClientRect();
    ok(`the chapter is read after it, and nothing goes on the screens (${sentSince(i).join('|')})`, sentSince(i).join('|') === 'bible text John 3:16|bible text John 3');
    ok('all its verses are listed, under the chapter’s name', all('#phBible .ph-b-v').length === 20 && p.ready('John 3:1-20') && q('#phBRef').value === 'John 3:1-20');
    ok('and the verse asked for is in sight', list.scrollTop > 0 && at(16).top >= box.top && at(16).bottom <= box.bottom);
    ok('Looked up names what was asked for', phBR().recent[0].passage === 'John 3:16' && phBR().recent[0].ref === 'John 3:16');
    await wait(400); i = REMOTE.sent.length; await p.tap(16); ok(`a tap shows that verse alone, as before (${sentSince(i).join('|')})`, sentSince(i).join('|') === putUp(16));
    await p.up({ next: { kind: 'slide', title: 'John 3:1-36', group: 'John 3:17', words: 'For' } }); ok('up, it is marked, and what Next brings is on the list', p.onScreen() === '16' && !!p.key(17));
    await p.live(null); await p.look('John 3:1'); ok('its first verse opens the chapter at the top', list.scrollTop === 0 && all('#phBible .ph-b-v').length === 20);
    // the chapter reads otherwise, or can’t be read: the verse stands alone
    p.answer = args => args[2] === 'John 3' ? B_FOUND('John 3:1-20', Array.from({ length: 20 }, (_, n) => ({ ...B_VERSE(n + 1), words: 'Other' }))) : p.chapter(args); await p.look('John 3:16'); ok('a chapter with other words isn’t put round it', all('#phBible .ph-b-v').length === 1 && p.ready('John 3:16'));
    p.answer = args => args[2] === 'John 3' ? { ok: false, text: 'Not now.' } : p.chapter(args); await p.look('John 3:17'); ok('nor is one that can’t be read, and nothing is said of it', all('#phBible .ph-b-v').length === 1 && p.ready('John 3:17') && !phBR().why);
    // something else is typed while the chapter is read: it stays, and so does the field’s keyboard
    { let give; p.answer = args => args[2] === 'John 3' ? new Promise(f => { give = () => f(p.chapter(args)); }) : p.chapter(args); await p.look('John 3:18'); await p.type('Mark 1'); give(); await wait(60); ok('what is typed meanwhile stays', q('#phBRef').value === 'Mark 1'); }
  }));
  await run('The four-place view: an empty place says what it is, and no key touches the field', async () => {
    if (!phNew()) return; await atComputer(async app => { app.kinds.B = 'placeholder'; app.put(['A', 'B', 'C']); click('phTab:playlist'); await wait(100); const row = [...all('#left .item')].find(x => x.textContent.includes('B'));
      ok('in plain words, dim, with no arrow', !!row && /An empty place/.test(row.textContent) && !row.querySelector('.pn-re svg') && +getComputedStyle(row.querySelector('.rowbtn')).opacity < 1);
      const f = q('#find, .find').getBoundingClientRect(), l = $('left').getBoundingClientRect(); ok(`the list ends short of the field (${Math.round(l.top - f.bottom)})`, l.top - f.bottom >= 6); });
    await UI.set('ru'); await wait(60); ok('Playing and its like are no capitals in Russian', UI.t ? UI.t('Playing') === 'Играет' : !/ИГРАЕТ/.test(document.body.textContent)); await UI.set('en'); await wait(60);
  });
  await run('The phone’s Bible: held upright, the field stays above the verses', () => phoneBible(async p => { if (!phNew()) return;
    const list = p.list(), find = q('#phBible .ph-b-find'), field = q('#phBRef'), side = matchMedia('(orientation: landscape) and (max-height: 500px)').matches, over = e => { const b = box(e), t = document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2); return !!t && e.contains(t); };
    p.answer = p.chapter; await p.look('John 3'); const first = box(find).top; ok('the list is long enough to scroll', list.scrollHeight > list.clientHeight + 200);
    ok(`at its start nothing lies under the field (${Math.round(box(q('#phBHead')).top - box(find).bottom)})`, box(q('#phBHead')).top >= box(find).bottom - 1 && box(find).top >= box($('phBible')).top - 1);
    if (!side) ok('the field stands in nothing that scrolls: a phone’s keyboard would move the page away from it', (() => { for (let e = field.parentElement; e; e = e.parentElement) if (/auto|scroll/.test(getComputedStyle(e).overflowY) && e.scrollHeight > e.clientHeight + 1) return false; return true; })());
    list.scrollTop = list.scrollHeight; await wait(60);
    if (side) return ok('sideways it scrolls away with the list', box(find).bottom <= box(list).top) || (list.scrollTop = 0);
    ok(`at the list’s end the field and Look Up are where they were (${Math.round(first)}, ${Math.round(box(find).top)})`, Math.abs(box(find).top - first) < 1 && over(field) && over(q('#phBible [data-a="phBLook"]')));
    ok('and the last verse is in sight under them', box(p.key(20)).bottom <= box(list).bottom + 1 && over(p.key(20)));
    const hidden = []; for (let v = 20; v > 0; v--) { p.key(v).scrollIntoView({ block: 'nearest' }); if (box(p.key(v)).top < box(find).bottom - 1) hidden.push(v); } ok(`each verse brought into sight lies under the field, not behind it (${hidden.join()})`, !hidden.length);
    list.scrollTop = list.scrollHeight; await wait(60); await p.look('John 3'); ok('another look-up from down there starts at the top of what it found', list.scrollTop === 0);
    /* turned: the other of the two scrolls, as styles.css has it sideways */
    const turn = async on => { $('phBList').style.display = on ? 'contents' : ''; $('phBible').style.overflowY = on ? 'auto' : ''; window.dispatchEvent(new Event('resize')); await wait(60); }, stands = () => 1 + all('#phBible .ph-b-v').findIndex(e => box(e).bottom > box(p.list()).top + 1);
    p.key(9).scrollIntoView({ block: 'start' }); await wait(60); const was = stands(); await turn(true); ok(`turned sideways the list stands at the same verse (${was}, ${stands()})`, was > 5 && p.list() === $('phBible') && stands() === was); await turn(false); ok(`and turned back (${stands()})`, p.list() === list && stands() === was);
    await turn(true); await p.look('John 3'); await turn(false); ok('a passage looked up while it was turned starts at its top', list.scrollTop === 0); }));
  await run('The phone’s Bible: with Show a slide with set to A Double-Click', () => phoneBible(async p => {
    p.answer = p.chapter; p.shown = () => ({ ok: true, text: '' }); await p.clicks('double'); await p.look('John 3'); await p.live(null); const fresh = () => wait(560);
    ok('the page says that it takes two taps', /Tap a verse, then tap it again to show it\./.test(q('#phBNext').textContent));
    await wait(360); let i = REMOTE.sent.length; await p.tap(16); const line = getComputedStyle(p.key(16)).boxShadow; ok('the first tap lights its border and sends nothing', !sentSince(i).length && p.ring() === '16' && line !== 'none' && line !== getComputedStyle(p.key(15)).boxShadow); await fresh();
    await p.tap(17); ok('another verse tapped takes it over', !sentSince(i).length && p.ring() === '17');
    await p.tap(17, { moved: 40 }); await p.tap(17, { scrolls: true }); await wait(200); ok('a finger that scrolls isn’t the second tap', !sentSince(i).length && p.ring() === '17');
    await p.tap(17); ok('the second tap shows it, and the border goes', sentSince(i).join('|') === putUp(17) && !p.ring()); await p.tap(17); ok('a third right after does nothing', ups(i).length === 1 && !p.ring()); await fresh();
    await p.up(); await p.tap(16); ok('the verse on the screens takes two taps as well', p.ring() === '16' && p.onScreen() === '16' && ups(i).length === 1);
    await p.tap(20); await p.up({}, 20); ok('a verse come on the screens from anywhere has no border left', !p.ring() && p.onScreen() === '20');
    await p.clicks(null); i = REMOTE.sent.length; await p.tap(15); ok('not told which it is, one tap only lights the border', !sentSince(i).length && p.ring() === '15');
  }));
  await run('The phone’s Bible: a verse tapped goes up only as it was read', () => phoneBible(async p => {
    p.answer = p.chapter; await p.clicks('one'); await p.look('John 3'); await p.live(null); const list = p.list(), fresh = () => wait(560);
    p.answer = args => args[2] === 'John 3' ? p.chapter(args) : B_FOUND(args[2], [{ ...B_VERSE(16), words: 'Other words / John 3:16' }]); let i = REMOTE.sent.length; list.scrollTop = 300; await wait(200); await p.tap(16);
    ok('one that reads otherwise by now is not shown: the passage is looked up again, with why', !ups(i).length && sentSince(i).join('|') === 'bible text John 3:16|bible text John 3' && /has changed/.test(q('#phBHead').textContent) && list.scrollTop === 0); await wait(560); i = REMOTE.sent.length; await p.tap(16); ok('and for a second, while it is still to be read, a tap shows nothing', !sentSince(i).length); await wait(900);
    p.answer = p.chapter; p.shown = () => ({ ok: false, code: 'changed', text: 'The Bible page at the computer has changed.' }); i = REMOTE.sent.length; await p.tap(16); await wait(60);
    ok('nor when the app itself says it has changed', sentSince(i).join('|') === putUp(16) + '|bible text John 3' && !p.onScreen()); await wait(1000);
    p.answer = args => args[2] === 'John 3' ? p.chapter(args) : { ok: false, text: 'Not now.' }; let r0 = refusals; i = REMOTE.sent.length; await p.tap(16); ok('a look-up refused says why, and shows nothing', refusals === r0 + 1 && !ups(i).length && all('#phBible .ph-b-v').length === 20); await fresh();
    let give; p.answer = () => new Promise(f => { give = f; }); p.shown = () => ({ ok: true, text: '' }); i = REMOTE.sent.length; await p.tap(16); ok('while it is looked up the page stands still', p.ready('John 3') && !q('[data-a="phBLook"]').disabled && !/Looking/.test(q('[data-a="phBLook"]').textContent));
    A.clear(['all']); await wait(); give(p.chapter(['', '', 'John 3:16'])); await wait(80); ok('a Clear pressed meanwhile keeps it off', !ups(i).length); await fresh();
    // whoever may not change the screens now reads the verses, and has no key that does nothing
    const was = state.roomState; p.answer = p.chapter;
    await asRoleFor('room', async () => { state.roomState = 'desk'; render(); await wait(60); ok('while the main desk has the room the verses are there to read, with no keys', !q('#phBible button.ph-b-v') && all('#phBible .ph-b-v').length === 20 && !p.show() && !/Tap a verse/.test(q('#phBNext').textContent) && +getComputedStyle(q('#phBible .ph-b-v')).opacity === 1);
      state.roomState = ''; render(); await wait(60); ok('and the keys come back with the room', all('#phBible button.ph-b-v').length === 20 && p.ready('John 3')); });
    state.roomState = was; render(); await wait();
    await asRoleFor('buttons', async () => { render(); await wait(60); i = REMOTE.sent.length; await p.tap(16); ok('a phone that runs the show shows a verse as well', ups(i).length === 1); }); render(); await wait();
    for (const l of ['de', 'es', 'ru', 'uk']) { const said = []; for (const how of ['one', 'double']) { await p.clicks(how); await UI.set(l); await wait(60); said.push(q('#phBNext').textContent); } ok(`what a tap does is said in the page’s language (${l}: ${said.join(' / ')})`, (phNew() ? !said[0] && said[1].length > 10 && !/verse|Next/.test(said[1]) : said.every(t => t.length > 10 && !/verse|Next/.test(t)) && said[0] !== said[1])); }
    await UI.set('en'); await wait(60);
  }));
  await run('A verse long enough for two slides is one key', () => phoneBible(async p => {
    const two = [{ group: 'John 3:16', slide: 1, words: 'For God so loved the world, / Also hat Gott' }, { group: 'John 3:16', slide: 2, words: 'that he gave his only begotten Son / die Welt geliebt / John 3:16' }, B_VERSE(17)];
    p.answer = args => B_FOUND(args[2], args[2] === 'John 3:16' ? two.slice(0, 2) : two); p.shown = () => ({ ok: true, text: '' }); await p.clicks('one'); await p.look('John 3:16-17'); await p.live(null);
    ok('with its words read on, a translation’s after the other', all('#phBible .ph-b-v').length === 2 && [...p.key(16 - 15).querySelectorAll('.ph-b-line')].map(e => e.textContent).join('|') === 'For God so loved the world, that he gave his only begotten Son|Also hat Gott die Welt geliebt|John 3:16');
    await wait(360); const i = REMOTE.sent.length; await p.tap(1); ok('and a tap shows it from its start', ups(i).join('|') === 'bible John 3:16 --show --expect mark:John 3:16');
    await p.live({ ...REMOTE_FIXTURE.snapshot.parts.live.live, id: null, item: null, kind: 'passage', song: 'John 3:1-36', slide: 17, slides: 37, words: two[1].words }); ok('and it is marked while either is on the screens', p.onScreen() === '16');
  }));
  await run('The phone: the Bible looks up with bible text, and Show puts the passage on screen', () => phoneBible(async p => {
    const shows = i => sentSince(i).filter(x => /--show/.test(x)), i = REMOTE.sent.length;
    click('phTab:playlist'); await wait();
    { const k = q(phNew() ? '#mobilebar [data-a="phTab:bible"]' : '.ph-svc [data-a="phBible"]'); ok('Service has a key with the word Bible', !!k && k.offsetParent !== null && /Bible/.test(k.textContent)); }
    click(phBibleKey()); await wait();
    ok('opening it sends nothing', sentSince(i).length === 0 && !!q('#phBRef'));
    await p.type('Johannes 3,16-17');
    ok('typing sends nothing', sentSince(i).length === 0);
    click('#phBible [data-a="phBLook"]'); await wait(60);
    ok('Look Up sends bible text, and only that', sentSince(i).join('|') === 'bible text Johannes 3,16-17' + (phNew() ? '|bible text Johannes 3' : ''));      // the view of four places reads its chapter too
    ok('its verses are listed, in both translations', q('#phBible').querySelectorAll('.ph-b-v').length === 2 && /Also 16/.test(q('#phBible').textContent) && /For 16/.test(q('#phBible').textContent));
    p.list().scrollTop = 200; p.list().dispatchEvent(new Event('scroll')); await wait();
    ok('scrolling the verses sends no --show', shows(i).length === 0);
    const j = REMOTE.sent.length; if (!phNew()) click('#phBible [data-a="phBShow"]'); await wait();
    if (!phNew()) ok('Show sends the passage with --show and the mark it came with, once', sentSince(j).join('|') === 'bible Johannes 3,16-17 --show --expect mark:Johannes 3,16-17');
    // the app says the passage is on (as it would after Show): Next and Prev go on through it, aimed at no song of the playlist
    const verseOn = n => p.live({ ...REMOTE.parts.live.live, id: null, item: null, song: 'Johannes 3,16-17', kind: 'passage', number: null, slide: n, slides: 2, words: 'Also hat Gott die Welt geliebt' });
    await verseOn(1);
    const k = REMOTE.sent.length; click('step:1'); await wait(20); await verseOn(2); await wait(600); click('step:-1'); await wait(20); await verseOn(1); await wait(600);
    ok('Next and Prev after it send next and previous, never a song or an item', phNew() ? /^next( --aim \S+)? --going-on\|previous( --aim \S+)? --going-on$/.test(sentSince(k).join('|')) : sentSince(k).join('|') === 'next --going-on|previous --going-on');
    p.back(); await wait();
    ok('the passage is kept under Looked up', /Johannes 3,16-17/.test(q('#phBible .ph-b-recent').textContent) && shows(k).length === 0);
    { const m = phBR(), at = { bubbles: true, cancelable: true, button: 0, detail: 1 }, other = { ref: 'Mark 1:1-2', passage: 'Mark 1:1-2' }; m.recent = [other, m.recent[0]]; phBibleDraw(); const el = q('#phBible [data-a="phBLook:1"]'), i = REMOTE.sent.length, want = m.recent[1].ref;
      el.dispatchEvent(new PointerEvent('pointerdown', at)); m.recent = [m.recent[1], other]; phBibleDraw(); el.dispatchEvent(new PointerEvent('pointerup', at)); el.dispatchEvent(new MouseEvent('click', at)); await wait(80); ok(`one pressed there is looked up, wherever it stands by then (${sentSince(i)[0]})`, sentSince(i)[0] === `bible text ${want}`); }
  }));
  await run('The phone’s Bible: Show is there only for the passage the field names', () => phoneBible(async p => {
    p.answer = () => B_FOUND('John 3:16-17'); await p.look('jn 3 16-17');
    ok('a passage found puts its name in the field', q('#phBRef').value === 'John 3:16-17' && p.ready('John 3:16-17'));
    await p.type('Psalm 23');
    ok('another reference typed takes Show away, and the verses stay', !p.show() && all('#phBible .ph-b-v').length === 2);
    { const i = REMOTE.sent.length; A.phBShow([]); ok('and nothing else can show it', sentSince(i).length === 0); }
    if (q('[data-a="phBAgain"]')) click('phBAgain'); await wait();
    // Every key on the passage's screen: the words it carries (its name read out, where it has only a picture), less the app's own.
    // Two may carry the same only when they do the same, as ‹ Service and the Service tab do.
    { const word = k => { const c = k.cloneNode(true); c.querySelectorAll('.rm-content, svg').forEach(x => x.remove()); const by = (k.getAttribute('aria-labelledby') || '').split(' ').filter(Boolean).map(id => $(id).textContent).join(' '); return (by || c.textContent.trim() || k.getAttribute('aria-label') || k.title || '').replace(/\s+/g, ' ').toLowerCase(); };
      const twice = () => { const seen = {}, bad = []; for (const k of all('button').filter(x => x.getClientRects().length && word(x))) { const w = word(k); const does = phNew() && k.dataset.a === 'phBBack' ? 'phTab:bible' : k.dataset.a; if (w in seen && seen[w] !== does) bad.push(w); seen[w] = does; } return bad; };      /* there the Bible place's key, tapped on a passage, does what the key over the passage does */
      const at = (q('#phBible [data-a="phBBack"] .ph-b-back') || {}), names = [], bad = [];
      const cut = () => { const r = q('#phBible').getBoundingClientRect(); return all('#phBible button').filter(k => k.getClientRects().length && (k.getBoundingClientRect().right > r.right + 1 || k.scrollWidth > k.clientWidth + 1 || [...k.querySelectorAll('span:not(.rm-content)')].some(x => x.scrollWidth > x.clientWidth + 1 && getComputedStyle(x).display !== 'inline'))).map(k => k.textContent.trim()); }, off = [], narrow = async () => { const b = q('#phBible'); b.style.width = '316px'; off.push(...cut()); if (q('#phBRef').clientWidth < 110) off.push('the field'); b.style.width = ''; };      // a key past the edge of the place, or a word past its key's; sideways at the width the place has on a phone 568 wide
      for (const l of ['de', 'es', 'ru', 'uk', 'en']) { await UI.set(l); await wait(60); names.push(at.textContent);
        if (phNew()) { off.push(...cut()); await sideways(true, narrow); A.pnBooks([]); await wait(40); off.push(...cut()); await sideways(true, narrow); A.pnBooks(['shut']); await wait(40); }
        ok(`the keys looked at hold Show, Prev and the key over the passage (${l})`, (phNew() ? ['pnBooks', 'phBLook', 'step:-1', 'step:1'] : ['phBShow', 'phBBack', 'step:-1', 'step:1']).every(x => all(`[data-a="${x}"]`).some(k => k.getClientRects().length)));
        bad.push(...twice().map(w => `${l}: ${w}`)); for (const low of [false, true]) await sideways(low, async () => bad.push(...twice().map(w => `${l}, sideways: ${w}`))); }
      if (!phNew()) ok('the key over the passage says where it goes, in the page’s language', names.join() === 'Bibel,Biblia,Библия,Біблія,Bible');
      if (phNew()) ok('every key of the Bible place is whole, in every language, upright and sideways' + (off.length ? ` (${off.join('; ')})` : ''), !off.length);
      ok('no two keys on the passage’s screen carry the same words, unless they do the same' + (bad.length ? ` (${bad.join('; ')})` : ''), !bad.length); }
    ok('Open Again puts its name back, and Show with it', q('#phBRef').value === 'John 3:16-17' && p.ready('John 3:16-17'));
    let give; p.answer = () => new Promise(r => { give = r; }); await p.look('Psalm 23');
    ok('while another passage is looked up there is no Show', !p.show() && /Looking/.test(q('#phBible [data-a="phBLook"]').textContent));
    { const i = REMOTE.sent.length; A.phBShow([]); ok('nor does a late tap show anything', sentSince(i).length === 0); }
    give(B_FOUND('Psalm 23:1-2')); await wait(60);
    ok('its answer brings Show for it', p.ready('Psalm 23:1-2') && q('#phBRef').value === 'Psalm 23:1-2');
    p.back(); await wait(); p.answer = args => B_FOUND(args[2]); await p.type('Mark'); click('#phBible .ph-b-recent [data-a^="phBLook:"]'); await wait(60);
    ok('opened from Looked up, the field names it too', p.ready(q('#phBRef').value) && q('#phBRef').value !== 'Mark');
    p.answer = () => ({ ok: false, text: 'There is no book like that.' }); await p.look('Jhn 99');
    ok('a look-up that fails says why and leaves the passage open', /There is no book like that/.test(q('#phBible').textContent) && all('#phBible .ph-b-v').length === 2 && !p.show() && !!q('[data-a="phBAgain"]'));
    p.answer = args => B_FOUND(args[2]); await p.look('John 3:16-17');
    const show = p.show(), field = q('#phBRef'); remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...REMOTE.parts.live, message: 'Parking' } } }); await wait(80); await p.up({ next: { kind: 'slide', title: 'John 3:1-36', group: 'John 3:31', words: 'For' } }, 30);
    ok('a change from the app, or in what Next brings, doesn’t replace Show or the field under a finger', (phNew() || !!show) && p.show() === show && q('#phBRef') === field);
    const refs = all('#phBible .ph-b-up b, #phBible .ph-b-v i, #phBible .ph-b-show span'); ok('every reference is the app’s words, never put in another language here', refs.length >= (phNew() ? 2 : 4) && refs.every(e => e.closest('.rm-content')));
    document.body.classList.add('rm-away'); const grey = getComputedStyle(q('#phBible')).filter; document.body.classList.remove('rm-away');
    ok('without the app the page goes grey', grey.includes('grayscale'));
  }));
  await run('The phone’s Bible: Show never puts up another passage than the one read here', () => phoneBible(async p => {
    if (phNew()) return;      // no Show there: a verse goes up by its own tap, which the checks above hold to the same
    // Псалом 22 is Russian and Ukrainian alike: Ukrainian typed at the computer since makes it another psalm (docs/remote-api.md)
    const psalm = n => { const f = B_FOUND(`Псалтирь ${n}:1-2`, [B_VERSE(1, `Псалтирь ${n}:1`), B_VERSE(2, `Псалтирь ${n}:2`)]); f.data.mark = `PSA.${n}`; return f; }, WHY = 'The Bible page at the computer has changed.';
    p.answer = () => psalm(22); await p.look('Псалом 22');
    p.shown = () => ({ ok: false, text: WHY, code: 'changed' }); p.answer = () => psalm(21);
    const i = REMOTE.sent.length; click(p.show()); await wait(80);
    ok('refused, it is looked up again, and nothing else is sent', sentSince(i).join('|') === 'bible Псалом 22 --show --expect PSA.22|bible text Псалом 22');
    ok('the page says why, and shows what the words now name', q('#phBible .ph-b-why') && q('#phBible .ph-b-why').textContent === WHY && q('#phBRef').value === 'Псалтирь 21:1-2' && /Псалтирь 21:1-2/.test(q('#phBible .ph-b-up b').textContent));
    ok('and says it once, not over the tabs as well', !q('#hint.on'));
    { const k = REMOTE.sent.length; A.phBShow([]); ok('the second tap of a double tap doesn’t put that up', !p.show() && sentSince(k).length === 0); }
    ok('Show comes back a moment later', await until(() => !!p.show()) && /Псалтирь 21:1-2/.test(p.show().textContent));
    p.shown = () => ({ ok: true, text: '' }); const j = REMOTE.sent.length; click(p.show()); await wait();
    ok('and sends the new mark', sentSince(j).join('|') === 'bible Псалом 22 --show --expect PSA.21' && !q('#phBible .ph-b-why'));
    click('#phBible [data-a="phBBack"]'); await wait();
    ok('Looked up has the words once, by what they name now', all('#phBible .ph-b-recent button').filter(b => /Псалтирь/.test(b.textContent)).map(b => b.textContent.trim()).join('|') === 'Псалтирь 21:1-2');
    // the field changed before the refusal came: what is typed there stays
    p.answer = () => psalm(22); await p.look('Псалом 22'); let give; p.shown = () => new Promise(r => { give = r; }); click(p.show()); await wait(); await p.type('Joh'); const k = REMOTE.sent.length;
    give({ ok: false, text: WHY, code: 'changed' }); await wait(60);
    ok('nothing is looked up over a reference being typed', sentSince(k).length === 0 && q('#phBRef').value === 'Joh');
  }));
  await run('The phone’s Bible: a Show the app refuses changes nothing here', () => phoneBible(async p => {
    if (phNew()) return;      // no Show there: a verse goes up by its own tap, which the checks above hold to the same
    await p.look('John 3:16-17'); const was = [state.openItem, REMOTE.lined, REMOTE.away];
    p.shown = () => ({ ok: false, text: 'A Bible slide is open in the Edit view at the computer.' }); const i = REMOTE.sent.length, r0 = refusals; click(p.show()); await wait(60);
    ok('it says why, and isn’t looked up again', refusals === r0 + 1 && sentSince(i).length === 1);
    ok('no verse is marked as on screen, and nothing is said of Next', !all('#phBible .ph-b-v.live').length && !q('#phBible .ph-b-next'));
    ok('the passage and Show stay, to try again', !!p.show() && all('#phBible .ph-b-v').length === 2);
    ok('and Next is aimed as before', [state.openItem, REMOTE.lined, REMOTE.away].join() === was.join() && !REMOTE.away);
  }));
  await run('The phone’s Bible: Next right after Show is the passage’s', () => phoneBible(async p => {
    if (phNew()) return;      // no Show there: a verse goes up by its own tap, which the checks above hold to the same
    await p.look('John 3:16-17'); let give; const press = async () => { await stepped(); REMOTE.lastStep = 0; const i = REMOTE.sent.length; click('step:1'); await wait(); return sentSince(i).join('|'); };
    p.shown = () => new Promise(r => { give = r; }); click(p.show()); await wait();
    let i = REMOTE.sent.length; REMOTE.lastStep = 0; click('step:1'); await wait(60); ok('before the app answers, Next waits', !sentSince(i).length);
    give({ ok: false, text: 'Not now.' }); await wait(700); ok('refused, it is dropped: the song on screen doesn’t move', !sentSince(i).length && !REMOTE.stepping);
    ok('and one pressed then is aimed at the open item again', /^next --aim /.test(await press())); await stepped();
    click(p.show()); await wait(); i = REMOTE.sent.length; REMOTE.lastStep = 0; click('step:1'); await wait(60); give({ ok: true, text: '' }); await p.up(); await wait(60); ok('answered, it goes on from the passage, with no aim at the song before', sentSince(i).join('|') === 'next --going-on'); await stepped();
    { await p.live(null); await p.look('John 3:16'); click(p.show()); await wait(); i = REMOTE.sent.length; REMOTE.lastStep = 0; click('step:1'); await wait(60); give({ ok: true, text: '' }); await wait(800); ok(`where the passage doesn’t come on screen, the Next behind it isn’t sent (${sentSince(i).join('|')})`, !sentSince(i).length); }
    await p.live(null); await p.look('John 3:16'); p.shown = () => { p.up(); return { ok: true, text: '' }; }; i = REMOTE.sent.length; await hold(' ', 9); ok(`Space held puts it up and stays there (${sentSince(i).join('|')})`, sentSince(i).join('|') === 'bible John 3:16 --show --expect mark:John 3:16');
  }));
  await run('The phone’s Bible keeps no room for a video’s row it doesn’t show', () => phoneBible(async p => {
    const vid = 'aaaaaaaa-0000-4000-8000-000000000003', kept = { bin: REMOTE.parts.bin, media: REMOTE.parts.media }, over = (a, b) => a && b && b.top - a.bottom >= 0 && b.top - a.bottom < 24;
    await p.look('John 3:16-17');
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { bin: { ...kept.bin, items: [...kept.bin.items, { id: vid, kind: 'video', name: 'Morning light.mp4', number: 2, fit: 'fill', loop: false }] },
      media: { announcements: null, media_playlist: null, showing: { id: vid }, video: { playing: false, position_ms: 20000, duration_ms: 120000, starts_at: 0, ends_at: 120, end_action: 'stop', loop: false, mute: false, volume: 80 } } } });
    try {
      ok('a video is on', await until(() => !!q('#pgFoot > .pg-ctx .lv-vid')));
      const fits = say => { ok(say + 'its row isn’t drawn', !q('#pgFoot > .pg-ctx').getClientRects().length); ok(say + 'the page goes down to the bar', over(box('#phBible'), foot())); ok(say + 'and Show is on it', phNew() ? all('#phBible .ph-b-v').length > 0 : !!p.show() && box(p.show()).bottom <= foot().top); };
      fits('upright: ');
      for (const low of [false, true]) await sideways(low, async () => fits(low ? 'sideways with little height: ' : 'sideways: '));
    } finally { remoteTake({ type: 'change', version: REMOTE.version + 1, parts: kept }); await wait(); }
  }));
  await run('The phone sideways: the menus and the room’s notice keep clear of the notch', async () => {
    const side = [...document.styleSheets].flatMap(sh => { try { return [...sh.cssRules]; } catch { return []; } }).filter(r => r.media && r.media.mediaText.includes('orientation: landscape') && !/720px|640px|340px/.test(r.media.mediaText)).flatMap(r => [...r.cssRules]);      // no screen here has a notch, so what is written is read
    for (const [what, sel] of [['a menu', '#menu'], ['the room’s notice', '.ph-roomband']]) ok(what, side.some(r => r.selectorText && r.selectorText.endsWith(sel) && /safe-area-inset-left/.test(r.style.left) && /safe-area-inset-right/.test(r.style.right)));
  });
  await run('The phone’s Bible: a look-up without an answer ends', () => phoneBible(async p => {
    const wasTimeout = window.setTimeout; let late = null, give; p.answer = () => new Promise(r => { give = r; });
    window.setTimeout = (f, ms, ...x) => ms === NO_ANSWER ? (late = f, 0) : wasTimeout(f, ms, ...x);
    try {
      await p.look('John 3:16'); if (late) late(); late = null; await wait();
      const key = q('#phBible [data-a="phBLook"]');
      ok('after six seconds it says so, and can be tried again', q('#phBible').textContent.includes(NO_ANSWER_SAID) && !key.disabled && /Look Up/.test(key.textContent));
      const i = REMOTE.sent.length; await p.look('Psalm 23');
      ok('another waits its turn, so look-ups never take the places Next needs', sentSince(i).length === 0);
      const old = give; old(B_FOUND('John 3:16')); await wait(60); if (phNew()) { ok('an answer no one waits for has no chapter read after it', !sentSince(i).some(x => x === 'bible text John 3')); }
      ok('it is sent when the old answer comes, which opens nothing', sentSince(i).join('|') === 'bible text Psalm 23' && !all('#phBible .ph-b-v').length);
      give(B_FOUND('Psalm 23:1-2')); await wait(60); ok('and is found', p.ready('Psalm 23:1-2'));
    } finally { window.setTimeout = wasTimeout; }
  }));
  await run('The phone’s Bible: verse numbers and references', () => phoneBible(async p => {
    p.answer = args => args[2] === 'John 3' ? { ok: false, text: '' } : B_FOUND('John 3:16-18', [{ group: 'John 3:16-18 (KJV)', slide: 1, words: 'For God so loved / John 3:16-18 (KJV)' }, { group: 'John 3:36-4:2', slide: 2, words: 'He that believeth / John 3:36-4:2' }]); await p.look('John 3:16-18');
    const nums = all('#phBible .ph-b-v i');
    ok('a passage on one slide is numbered by its whole range, without the translation', nums.map(e => e.textContent).join('|') === '16-18|36-4:2');
    ok('and the number fits beside the words', nums.every(e => e.scrollWidth <= e.clientWidth + 1 && box(e).right <= box(e.nextElementSibling).left));
    const lines = all('#phBible .ph-b-v .ph-b-line'), size = e => parseFloat(getComputedStyle(e).fontSize);
    ok('a slide’s own reference is smaller than its words', lines.length === 4 && size(lines[1]) < size(lines[0]));
  }));
  await run('The four-place view: on the Bible place with nothing on screen Next starts nothing', () => phoneBible(async p => {
    if (!phNew()) return;
    const tab = state.phTab, held = () => document.body.classList.contains('next-held'), steps = i => sentSince(i).filter(x => /^(next|go|previous)\b/.test(x));
    try {
      await p.live(null); click('phTab:bible'); await wait(100); await p.look('John 3:16-17');
      let i = REMOTE.sent.length; const r0 = refusals; A.step([1]); await wait(100);
      ok(`a verse looked up, nothing on screen: Next sends nothing, says nothing, and is dim (${steps(i).join('|')} · ${q('#hint') ? q('#hint').textContent.slice(0, 40) : ''})`, !steps(i).length && refusals === r0 && held() && document.body.classList.contains('pn-nonext'));
      await p.up(); i = REMOTE.sent.length; A.step([1]); await wait(100);
      ok(`with a verse up, Next goes on in it (${steps(i).join('|')})`, steps(i).some(x => /^next/.test(x)) && !held());
      await p.live(null); click(phHome); await wait(100); ok('on Service the key is not held back', !held());
      click('phTab:media'); await wait(100); ok('nor on Media, whatever was open before', !held());
    } finally { click('phTab:' + tab); await wait(60); }
  }));
  await run('The phone’s Bible says what Next does after Show', () => phoneBible(async p => {
    await p.look('John 3:16-17'); const says = () => (q('#phBible .ph-b-next') || { textContent: '' }).textContent, four = phNew(), brings = () => phNew() ? q('#pnNext').textContent : '';
    ok('with a song on screen it says nothing of Next', !says());
    const next = (group, title, words) => ({ next: { kind: 'slide', title: title || 'John 3:1-36', group, words: words || 'For God sent not his Son' } });
    await p.up(next('John 3:17'));
    ok(`it says that Next goes on through the chapter, and what it brings (${brings()})`, four ? /17/.test(brings()) && /For God sent not/.test(brings()) && !says() : /Next goes on through the chapter:/.test(says()) && /John 3:17/.test(says()) && /For God sent not/.test(says()));
    ok(`and marks the verse on screen (${all('#phBible .ph-b-v').map(e => e.className.replace(/ph-b-v-read|ph-b-v/g, '').trim() + e.querySelector('i').textContent).join('|')})`, all('#phBible .ph-b-v.live').length === 1 && /16/.test(q('#phBible .ph-b-v.live i').textContent));
    await UI.set('de'); await wait(60); ok('in the page’s language, with the app’s reference as it is', four ? /17/.test(brings()) && q('.mobilebar .pn-nn').textContent.trim() === 'Weiter' : /Kapitel/.test(says()) && /John 3:17/.test(says()) && !/Next/.test(says())); await UI.set('en'); await wait(60);
    await p.live({ ...REMOTE.parts.live.live, slide: 36 }, { next: { kind: 'end', of: 'item' } });
    ok('at the chapter’s end it says that Next changes nothing', four ? !says() && !brings() && document.body.classList.contains('pn-nonext') : /This is the end: Next changes nothing\./.test(says()) && !/chapter/.test(says()));      // the four-place view: the key is dim and names nothing
    await p.live({ ...REMOTE.parts.live.live, song: 'John 3:16-18', slide: 1, slides: 2 }, next('John 3:17-18', 'John 3:16-18'));
    ok('a passage on slides of its own is not called the chapter', four ? /John 3:17-18/.test(brings()) : /^Next: John 3:17-18/.test(says()) && !/chapter/.test(says()));
    await p.live({ ...REMOTE.parts.live.live, song: 'John 3:16-18', slide: 1, slides: 1 }, { next: { kind: 'end', of: 'item' } });
    ok('nor is one on a single slide, whose end it is at once', four ? !says() && !brings() && document.body.classList.contains('pn-nonext') : /changes nothing/.test(says()) && !/chapter/.test(says()));
    const hills = playlist().items.find(x => x.song && byId(DOC.songs, x.song).title === 'Morning Hills'), open = state.openItem; state.openItem = hills.id; remoteOpen('opened');
    await p.up(next('John 3:17')); ok('with an item lined up, Next still goes on through the chapter first', four ? /17/.test(brings()) : /through the chapter: John 3:17/.test(says()));
    await p.live({ ...REMOTE.parts.live.live, slide: 36 }, { next: { kind: 'end', of: 'item' } }); ok('and at its end brings that item', four ? /^Morning Hills/.test(brings()) : /^Next: Morning Hills/.test(says()));
    state.openItem = open; REMOTE.lined = false; remoteOpen('');
    await p.up({ next: null }); ok('and what the app doesn’t know isn’t said', !says());
  }));
  await run('All slides leads to what is on the screens', () => phNew() ? undefined : phoneBible(async p => {      // the key of the old first place; in the view of four places an item's slides are under it
    const open = async () => { click(phHome); await wait(); const i = REMOTE.sent.length; click('#phRemote .phr-item'); await wait(80); return sentSince(i).filter(x => !/^slides /.test(x)).join('|'); };
    const says = () => q('#phRemote .phr-item > span').textContent.trim(); ok('with a song on the screens the key says All slides', says() === 'All slides'); await p.up(); click(phHome); await wait(); ok('and with a passage from outside the service All verses', says() === 'All verses');
    for (const l of ['de', 'es', 'ru', 'uk']) { await UI.set(l); await wait(60); ok(`in the page’s language too (${l})`, says().length > 4 && !/verses/.test(says())); } await UI.set('en'); await wait(60);
    { p.answer = p.chapter; await p.up({}, 18); await open(); await wait(60); const on = q('#phBible .ph-b-v.live'), r = on && box(on), foot = box('#phBFoot'); ok('it opens at the verse on the screens', !!on && r.top >= box(p.list()).top - 1 && r.bottom <= foot.top + 1); p.answer = args => B_FOUND(args[2]); await p.up(); }
    ok('a passage that isn’t in the service opens on the Bible page, at its chapter, and nothing is shown', await open() === 'bible text John 3' && document.body.dataset.ph === 'bible' && all('#phBible .ph-b-v').length === 2);
    await p.up({}); await p.live({ ...REMOTE.parts.live.live, song: 'Johannes 3,36-4,2' });
    ok('one over two chapters opens the first, named as it is on the screens', await open() === 'bible text Johannes 3' && document.body.dataset.ph === 'bible');
    await p.live({ ...REMOTE.parts.live.live, song: '1. Mose 1' }); ok('a chapter alone is named whole', await open() === 'bible text 1. Mose 1');
    await p.up({ live_item: 4 }); ok('one that is in the service opens the Service’s slides', await open() === '' && document.body.dataset.ph === 'slides');
    await p.live(REMOTE_FIXTURE.snapshot.parts.live.live, REMOTE_FIXTURE.snapshot.parts.live); ok('and so does a song', await open() === '' && document.body.dataset.ph === 'slides');
    await p.live(null); ok('and nothing on the screens', await open() === '' && document.body.dataset.ph === 'slides');
  }));
  await run('The phone’s search box finds a reference', () => phoneBible(async p => {
    click(phHome); await wait(); const find = q('#find'), i = REMOTE.sent.length;
    const type = async t => { find.focus(); find.value = t; find.dispatchEvent(new Event('input', { bubbles: true })); await wait(60); }, row = () => q('#found [data-a="phBFind"]');
    await type('Romans 8:28');      // a book the page's sample doesn't have: the app judges it
    ok('a reference has a row of its own, first, with the text typed', !!row() && row() === q('#found [data-a]') && /Romans 8:28/.test(row().textContent) && sentSince(i).length === 0);
    const chap = c => phNew() ? `|bible text ${c}` : '';      // read after the passage, in the view of four places
    if (row()) click(row()); await wait(80);
    ok('it opens the Bible page and looks it up, and shows nothing', document.body.dataset.ph === 'bible' && sentSince(i).join('|') === 'bible text Romans 8:28' + chap('Romans 8') && find.value === '' && all('#phBible .ph-b-v').length === 2);
    const enter = async t => { click(phHome); await wait(); await type(t); const n = REMOTE.sent.length; find.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })); await wait(80); return sentSince(n).join('|'); };
    ok('Enter does the same', await enter('John 3:16') === 'bible text John 3:16' + chap('John 3') && document.body.dataset.ph === 'bible');
    ok('in the app’s other languages too', await enter('1. Korinther 13,4-7') === 'bible text 1. Korinther 13,4-7' + chap('1. Korinther 13') && await enter('От Иоанна 3:16') === 'bible text От Иоанна 3:16' + chap('От Иоанна 3'));
    await type('Psalm 23'); ok('a chapter alone has the row as well', !!row());
    await type('245'); ok('a number is a song’s, not a passage', !row());
    await type('harbour'); ok('nor are plain words', !row() && !!q('#found [data-a^="findSong:"]'));
    find.value = ''; renderFind(); find.blur(); await wait();
  }));
  // The Bible at a computer's width: the same look-ups, mark and Show, on a page of its own (bible-remote.js). The app is played
  // here: John 3 has 20 verses, any other chapter two; `answer` and `shown` can stand in for one reply, as in phoneBible.
  const deskBible = async f => {
    if (document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches) return;      // the wide page only
    state.phBR = null; Object.assign(brNow, { clicked: null, showed: null, chapter: null, hist: null, histWhy: '', histFor: null, drawn: null });      // first: without the page's part it stops here, with nothing replaced
    const orig = window.remoteSend, live = REMOTE.parts.live, run = (book, sep, from, to) => B_FOUND(`${book} 3${sep}${from}${to > from ? '-' + to : ''}`, Array.from({ length: to - from + 1 }, (_, n) => B_VERSE(from + n)));
    const text = ref => { let m; return (m = /^(.+) 3([:,])(\d+)(?:-(\d+))?$/.exec(ref)) ? run(m[1], m[2], +m[3], +(m[4] || m[3])) : (m = /^(John|Johannes) 3$/.exec(ref)) ? run(m[1], m[1] === 'John' ? ':' : ',', 1, 20) : B_FOUND(`${ref}:1-2`, [B_VERSE(1, `${ref}:1`), B_VERSE(2, `${ref}:2`)]); };
    const p = { text, history: [], hits: [] };
    window.remoteSend = (args, quiet, at, ask, parts) => { const adds = args[0] === 'playlist' && args[1] === 'passage'; if (p.step && ['next', 'previous'].includes(args[0])) { REMOTE.sent.push(args); remotePressed(); return Promise.resolve(p.step(args)).then(r => { if (!r.ok && !quiet) refuse(r.text); return r; }); }
      if (args[0] !== 'bible' && !adds) return orig(args, quiet, at, ask, parts); REMOTE.sent.push(args); if (!quiet && typeof remotePressed === 'function') remotePressed();
      if (adds) { p.expect = parts; return Promise.resolve((p.added || (() => ({ ok: true, text: 'Put John 3:16-17 at place 7 in Sunday Morning.' })))(args)); }
      if (args[1] === 'text') return Promise.resolve((p.answer || (a => text(a[2])))(args));
      if (args[1] === 'history') return Promise.resolve({ ok: true, text: '', data: p.history });
      if (args[1] === 'search') return Promise.resolve(p.hits.length ? { ok: true, text: '', data: p.hits } : { ok: false, text: 'No verse holds those words.' });
      return Promise.resolve((p.shown || (() => ({ ok: true, text: '' })))(args)).then(r => { if (!r.ok && !quiet) refuse(r.text); return r; }); };
    p.type = async t => { const el = q('#bRef'); el.value = t; el.dispatchEvent(new Event('input', { bubbles: true })); await wait(); };
    p.enter = async () => { q('#bRef').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })); await wait(80); };
    p.look = async t => { await p.type(t); await p.enter(); };
    p.ring = () => all('#brBody .cued').map(e => (e.querySelector('.v, .strip .n') || {}).textContent).join();      // the verse ringed, by its number
    p.onScreen = () => all('#brBody .live').map(e => (e.querySelector('.v, .strip .n') || {}).textContent).join();
    p.on = () => all('#brBody .inrange').map(e => e.dataset.a.slice(8)).join();
    // A press and its click, as a hand makes them: `moved` drags, `held` holds it down so long, `bare` is a click no pointer made
    // (and once the list has stood for a moment, unless `soon`)
    p.verse = async (v, o = {}) => { if (!o.soon && !o.left) await until(() => Date.now() - (brNow.relisted || 0) > 500); const el = q(o.left ? `#left [data-a="brPick:${v - 1}"]` : `#brBody [data-a="brVerse:${v - 1}"]`), at = { bubbles: true, cancelable: true, button: 0, clientX: 300, clientY: 20 * v, ...o };
      if (!o.bare) { el.dispatchEvent(new PointerEvent('pointerdown', at)); if (o.moved) el.dispatchEvent(new PointerEvent('pointermove', { ...at, clientX: 300 + o.moved })); if (o.held) await wait(o.held); (el.isConnected ? el : document.body).dispatchEvent(new PointerEvent('pointerup', at)); }
      if (el.isConnected) el.dispatchEvent(new MouseEvent('click', { ...at, detail: o.bare ? 0 : 1 })); await wait(o.after == null ? 80 : o.after); };
    p.fresh = () => wait(650);      // past a double-click, and past a Show's own moment
    p.clicks = async how => { const { slide_click, ...rest } = REMOTE.parts.app; remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { app: how ? { ...rest, slide_click: how } : rest } }); await wait(); };
    p.live = async (on, more) => { remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...live, live_item: null, next_item: null, next: null, ...more, live: on } } }); await wait(60); };
    p.up = (v, more) => p.live({ ...live.live, id: null, item: null, number: null, kind: 'passage', song: 'John 3:1-20', slide: v, slides: 20, words: B_VERSE(v).words }, more);
    const app = REMOTE.parts.app, was = [DOC.settings.bibleBooks, B().side, B().view, B().lists]; [DOC.settings.bibleBooks, B().side, B().view, B().lists] = ['keypad', 'books', 'page', true];
    state.openItem = HK(); remoteOpen('opened');
    try { await p.clicks('one'); click('mode:bible'); await wait(); await f(p); }
    finally { window.remoteSend = orig; remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { app } }); [DOC.settings.bibleBooks, B().side, B().view, B().lists] = was; state.phBR = null; remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live } }); A.mode(['show']); await wait(); }
  };
  const shown = i => sentSince(i).filter(x => /--show/.test(x));
  await run('The wide page’s Bible: a reference is looked up, and nothing goes up by itself', () => deskBible(async p => {
    const i = REMOTE.sent.length; await p.type('John 3:16-17');
    ok('typing sends nothing, and there is nothing to show yet', sentSince(i).length === 0 && !q('#slides [data-a="phBShow"]') && q('[data-a="brAdd"]').disabled);
    ok('a key that can’t be pressed looks so', +getComputedStyle(q('[data-a="brAdd"]')).opacity < .6);
    await p.enter();
    ok('Enter looks it up, then the chapter it stands in, each once and with bible text', sentSince(i).join('|') === 'bible text John 3:16-17|bible text John 3');
    ok('the whole chapter is there to read, with the passage picked out', all('#brBody .verse').length === 20 && p.on() === '15,16' && /Also 16/.test(q('#brBody').textContent) && /For 16/.test(q('#brBody').textContent));
    ok('a verse’s own reference isn’t repeated under its number', !/John 3:16John|Johannes 3:16/.test(all('#brBody .verse')[15].textContent));
    ok('its translations are named, to read', /LUT1912 \+ KJV/.test(q('#brHead .bi-title').textContent) && !q('#slides [data-a^="menu:bnBible"], #slides [data-c^="bibleRow"]'));
    ok('its first verse has the ring, and there is no Show key', p.ring() === '16' && !q('#slides [data-a="phBShow"]') && shown(i).length === 0);
    ok('the passage is named above', /John 3:16-17/.test(q('#brHead .bi-title').textContent));
    const j = REMOTE.sent.length; key('Enter'); await wait();
    ok('Enter puts it up with the mark it came with, once', sentSince(j).join('|') === 'bible John 3:16-17 --show --expect mark:John 3:16-17');
    ok('and its ring is gone', !p.ring());
    ok('the page never touched the computer’s own Bible page', sentSince(i).filter(x => /^bible/.test(x)).every(x => /^bible (text|search|history) |^bible history$|--show --expect /.test(x)));
    await p.type('John 3:18'); ok('there is no ring while another reference is typed', !p.ring() && !!q('[data-a="phBAgain"]'));
    { const k = REMOTE.sent.length; A.phBShow([]); runKeyAction('showSelected'); key('Enter'); ok('and no key can show the old one', sentSince(k).length === 0); }
    click('phBAgain'); await wait(); ok('Open Again brings it back', !!p.ring() && q('#bRef').value === 'John 3:16-17');
    await p.fresh(); const k = REMOTE.sent.length; runKeyAction('showSelected'); await wait(); ok('the key Show Selected does what Enter does', sentSince(k).join('|') === 'bible John 3:16-17 --show --expect mark:John 3:16-17');
    ok('nothing half-drawn', seams(document.body).length === 0);
  }));
  const putsUp = n => `bible John 3:${n} --show --expect mark:John 3:${n}`, asked = n => `bible text John 3:${n}`;
  await run('The wide page’s Bible: a click on a verse puts it up, as at the computer', () => deskBible(async p => {
    await p.look('John 3:16'); let i = REMOTE.sent.length; await p.verse(18);
    ok('one click looks the verse up and shows it by its own mark, once, without reading the chapter again', sentSince(i).join('|') === `${asked(18)}|${putsUp(18)}` && p.on() === '17' && /John 3:18/.test(q('#brHead .bi-title').textContent));
    ok('it isn’t marked as on screen before the app says so', !all('#brBody .live').length); await p.fresh();
    i = REMOTE.sent.length; await p.verse(18); ok('the verse open already goes up by the mark it has', sentSince(i).join('|') === putsUp(18)); await p.fresh();
    i = REMOTE.sent.length; await p.verse(19, { after: 0 }); await p.verse(19); ok('a double-click is one show', shown(i).join('|') === putsUp(19)); await p.fresh();
    // the list drawn anew just before the press: the verse that has come under the pointer is picked, never shown
    { const one = x => x[2] === 'Romans 8:1' ? B_FOUND(x[2], [B_VERSE(1, x[2])]) : p.text(x[2]); await p.look('John 3:16'); await p.fresh(); p.answer = one; await p.look('Romans 8'); i = REMOTE.sent.length; await p.verse(1, { soon: true });
      ok(`a press just after other verses were drawn only picks (${sentSince(i).join('|')})`, !shown(i).length && phBR().found.ref === 'Romans 8:1' && p.ring() === '1'); i = REMOTE.sent.length; await p.verse(1); ok(`and the next shows it (${sentSince(i).join('|')})`, shown(i).join('|') === 'bible Romans 8:1 --show --expect mark:Romans 8:1'); p.answer = null; await p.fresh();
      await p.look('John 3:16'); await p.look('John 3:2'); await p.fresh(); const t = brNow.relisted, top = $('slides').scrollTop; i = REMOTE.sent.length; for (const v of [2, 3, 4]) { await p.verse(v, { soon: true, after: 40 }); await p.up(v); }
      ok(`verse after verse in view, each press shows its own at once (${shown(i).join('|')})`, shown(i).join('|') === [2, 3, 4].map(v => `bible John 3:${v} --show --expect mark:John 3:${v}`).join('|') && brNow.relisted === t && $('slides').scrollTop === top); await p.live(null); await p.fresh(); }
    // the same verses, moved by the page: to the passage looked up in them
    { await p.look('John 3:1'); await p.fresh(); const top = $('slides').scrollTop; await p.look('John 3:20'); const moved = $('slides').scrollTop - top; i = REMOTE.sent.length; await p.verse(15, { soon: true });
      ok(`a press just after the page has scrolled to a passage only picks (${moved}, ${sentSince(i).join('|')})`, moved > 1 && !shown(i).length); i = REMOTE.sent.length; await p.verse(15); ok('and the next shows it', shown(i).join('|') === putsUp(15) || shown(i).join('|') === 'bible John 3:15 --show --expect mark:John 3:15'); await p.fresh(); }
    // the same verses, drawn again where something else stood: found words, or another page
    { await p.look('John 3:2'); await p.fresh(); p.hits = [{ verse: 'John 3:2', bible: 'kjv', words: 'For 2' }]; await p.look('for words'); i = REMOTE.sent.length; click('#brBody [data-a="phBHit:0"]'); await wait(80); await p.verse(1, { soon: true }); p.hits = [];
      ok(`the second click on words found shows no verse of the chapter that has come there (${sentSince(i).join('|')})`, !shown(i).length); i = REMOTE.sent.length; await p.verse(1); ok('and the next click does', shown(i).join('|') === putsUp(1)); await p.fresh();
      await p.look('John 3:1'); await p.fresh(); click('mode:show'); await wait(); click('mode:bible'); await wait(40); i = REMOTE.sent.length; await p.verse(2, { soon: true }); ok(`nor does a press as the Bible page opens (${sentSince(i).join('|')})`, !shown(i).length); i = REMOTE.sent.length; await p.verse(2); ok('and the next one does', shown(i).join('|') === putsUp(2)); await p.fresh(); }
    { let give; await p.look('John 3:16'); p.answer = () => new Promise(f => { give = f; }); await p.type('Romans 8'); q('#bRef').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })); await wait(); p.answer = x => x[2] === 'Romans 8:1' ? B_FOUND(x[2], [B_VERSE(1, x[2])]) : p.text(x[2]); const el = q('#brBody [data-a="brVerse:0"]'), at = { bubbles: true, cancelable: true, button: 0, clientX: 300, clientY: 20 };
      i = REMOTE.sent.length; el.dispatchEvent(new PointerEvent('pointerdown', at)); give(p.text('Romans 8')); await wait(60); el.dispatchEvent(new PointerEvent('pointerup', at)); el.dispatchEvent(new MouseEvent('click', { ...at, detail: 1 })); await wait(80);
      ok(`a passage that comes in under the pointer isn’t shown in place of the verse read there (${sentSince(i).join('|')})`, !sentSince(i).length && phBR().found.ref === 'Romans 8'); i = REMOTE.sent.length; await p.verse(1, { soon: true }); ok(`nor by the second click of a double-click (${sentSince(i).join('|')})`, !shown(i).length); await wait(60); ok('and it is listed once the pointer is up', all('#brBody [data-a^="brVerse:"]').length === 2); i = REMOTE.sent.length; await p.verse(1); ok(`the next click shows the verse listed now (${sentSince(i).join('|')})`, shown(i).join('|') === 'bible Romans 8:1 --show --expect mark:Romans 8:1'); p.answer = null; await p.fresh(); await p.look('John 3:16'); }
    // on a tablet: a finger that only stops the page as it runs on from a swipe, then the same tap once it has come to rest
    { const swipe = async rest => { q('#brBody .verse').dispatchEvent(new Event('touchmove', { bubbles: true })); $('slides').dispatchEvent(new Event('scroll')); await wait(rest); };
      await p.fresh(); await swipe(40); i = REMOTE.sent.length; await p.verse(12, { pointerType: 'touch' }); ok('a finger that only stops the page as it scrolls shows nothing', !shown(i).length); await p.fresh();
      await swipe(260); i = REMOTE.sent.length; await p.verse(12, { pointerType: 'touch' }); ok('once it has come to rest the same tap shows the verse', shown(i).join('|') === putsUp(12)); await p.fresh(); }
    // a finger's click comes a moment after it lifts: what the app says during the press isn't drawn until then
    { await p.look('John 3:2'); await p.fresh(); await until(() => Date.now() - brNow.relisted > 500); const at = { bubbles: true, cancelable: true, button: 0, pointerType: 'touch', clientX: 300, clientY: 60 }, key = v => q(`#brBody [data-a="brVerse:${v - 1}"]`);
      const el = key(3); i = REMOTE.sent.length; el.dispatchEvent(new PointerEvent('pointerdown', at)); await p.up(1); el.dispatchEvent(new PointerEvent('pointerup', at)); await wait(40); const stood = el.isConnected; key(3).dispatchEvent(new MouseEvent('click', { ...at, detail: 1 })); await wait(80);
      ok(`a verse tapped as news comes goes up, and isn’t only marked (${stood} · ${sentSince(i).join('|')})`, stood && shown(i).join('|') === putsUp(3)); ok(`and the news is drawn then (${p.onScreen()})`, p.onScreen() === '1'); await p.fresh();
      key(3).dispatchEvent(new PointerEvent('pointerdown', at)); await p.up(2); key(3).dispatchEvent(new PointerEvent('pointerup', at)); await wait(600); ok(`after a long press, which gives no click, it is drawn too (${p.onScreen()})`, p.onScreen() === '2'); await p.live(null); await p.fresh(); 
      { let give; p.answer = x => x[2] === 'John 3' ? new Promise(f => { give = f; }) : p.text(x[2]); brNow.chapter = null; await p.look('John 3:2'); await until(() => !!give); await p.fresh(); const one = q('#brBody [data-a^="brVerse:"]'), n = all('#brBody [data-a^="brVerse:"]').length, j = REMOTE.sent.length;
        one.dispatchEvent(new PointerEvent('pointerdown', at)); give(p.text('John 3')); await wait(60); one.dispatchEvent(new PointerEvent('pointerup', at)); one.dispatchEvent(new MouseEvent('click', { ...at, detail: 1 })); await wait(80); p.answer = null; ok(`its chapter comes round a verse as it is tapped: that verse goes up (${n} · ${sentSince(j).join('|')})`, n === 1 && shown(j).join('|') === putsUp(2)); await p.fresh(); } }
    await p.look('Johannes 3,16'); i = REMOTE.sent.length; await p.verse(17); ok('in the language and form it was typed in', sentSince(i).join('|') === 'bible text Johannes 3,17|bible Johannes 3,17 --show --expect mark:Johannes 3,17'); await p.fresh();
    click('bibleView:slides'); await wait(80); await p.look('John 3:16'); i = REMOTE.sent.length; await p.verse(20); ok('a slide clicked too', sentSince(i).join('|') === `${asked(20)}|${putsUp(20)}`);
  }));
  await run('The wide page’s Bible: with Show a slide with set to A Double-Click', () => deskBible(async p => {
    await p.clicks('double'); await p.look('John 3:16'); let i = REMOTE.sent.length; const song = REMOTE.parts.live.live;
    await p.verse(18); ok('the first click only rings the verse', sentSince(i).join('|') === asked(18) && p.ring() === '18'); await p.fresh();
    i = REMOTE.sent.length; await p.verse(18); ok('the second puts it up, also when it comes late, by the mark it has', sentSince(i).join('|') === putsUp(18)); await p.fresh();
    i = REMOTE.sent.length; await p.verse(19); await p.verse(19); ok('a quick double-click puts it up, once', sentSince(i).join('|') === `${asked(19)}|${putsUp(19)}`); await p.verse(19); ok('and a third click right after does nothing', shown(i).length === 1); await p.fresh();
    { let give; p.answer = () => new Promise(f => { give = f; }); i = REMOTE.sent.length; await p.verse(17); await p.verse(17); ok('before the look-up is answered it waits for its mark', !shown(i).length); p.answer = null; give(p.text('John 3:17')); await wait(80); ok('and goes up with it, asked for once', sentSince(i).join('|') === `${asked(17)}|${putsUp(17)}`); await p.fresh(); }
    i = REMOTE.sent.length; await p.verse(12); await p.verse(14); await p.verse(12); ok('another verse clicked takes the ring, and the first begins again', !shown(i).length && p.ring() === '12'); await p.fresh();
    i = REMOTE.sent.length; await p.verse(12); await p.verse(14, { clientY: 240 }); ok('nor does the second click of a double-click show a verse that has come under it', shown(i).join('|') === putsUp(12)); await p.fresh();
    await p.look('John 3:19'); ok('a verse looked up has the ring', p.ring() === '19'); i = REMOTE.sent.length; await p.verse(19); ok('but it hasn’t been clicked: the first click on it shows nothing', !shown(i).length && p.ring() === '19'); await p.verse(19); ok('the second does', shown(i).join('|') === putsUp(19)); await p.fresh();
    await p.up(16); i = REMOTE.sent.length; await p.verse(17); ok('with this passage on screen the first click only rings too', !shown(i).length && p.ring() === '17' && p.onScreen() === '16');
    { const ring = q('#brBody .cued'), on = q('#brBody .live'), look = e => getComputedStyle(e); ok('the ring and the verse on screen look different, each on its own verse', ring !== on && look(ring).boxShadow !== 'none' && look(on).boxShadow === 'none' && look(ring).backgroundColor !== look(on).backgroundColor); await p.fresh(); }
    await p.verse(17); ok('and the second puts it up', shown(i).join('|') === putsUp(17)); await p.up(17); ok('up, it has no ring any more', !p.ring() && p.onScreen() === '17'); await p.fresh();
    i = REMOTE.sent.length; await p.verse(17); ok('the first click on the verse on screen rings it, like any other', !shown(i).length && p.ring() === '17' && p.onScreen() === '17'); await p.fresh(); await p.verse(17); ok('and the second shows it again', shown(i).join('|') === putsUp(17) && !p.ring()); await p.fresh();
    await p.look('John 3:17'); ok('looked up, it has the ring as well, and still looks on screen', p.ring() === '17' && p.onScreen() === '17' && getComputedStyle(q('#brBody .live.cued')).boxShadow !== 'none'); await p.verse(18); i = REMOTE.sent.length; await p.verse(17); ok('a click on it takes the ring from another', !shown(i).length && p.ring() === '17'); await p.fresh();
    await p.live(song); for (const [name, o] of [['a drag', { moved: 40 }], ['a press held', { held: 900 }], ['a click no pointer made', { bare: true }]]) { i = REMOTE.sent.length; await p.verse(15, o); await p.fresh(); await p.verse(15); ok(`${name} isn’t the first click`, !shown(i).length && p.ring() === '15'); await p.fresh(); await p.look('John 3:16'); }
    i = REMOTE.sent.length; window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus')); await p.verse(15); await p.fresh(); await p.verse(15); ok('nor is the one that brings the window to the front', !shown(i).length); await p.fresh();
    i = REMOTE.sent.length; await p.verse(18); await p.verse(18, { moved: 40 }); ok('and a drag isn’t the second', !shown(i).length); await p.fresh();
    click('bibleView:slides'); await wait(80); i = REMOTE.sent.length; await p.verse(20); ok('as slides too', !shown(i).length && p.ring() === '20'); await p.verse(20); ok('and up at the second', shown(i).join('|') === putsUp(20)); click('bibleView:page'); await p.fresh();
    await p.clicks(null); i = REMOTE.sent.length; await p.verse(18); ok('not told which it is, one click only rings', !shown(i).length && p.ring() === '18');
  }));
  await run('The wide page’s Bible: Enter puts the ringed verse up, and Space goes on in what is on screen', () => deskBible(async p => {
    const song = REMOTE.parts.live.live; p.step = () => ({ ok: true, text: '' });      // the stand-in's own Next would take the passage off the screens
    for (const how of ['one', 'double']) { await p.clicks(how); await p.live(null); await p.look('John 3:16'); await p.up(16); await p.look('John 3:18'); ok(`${how}: a verse looked up has the ring beside the one on screen`, p.ring() === '18' && p.onScreen() === '16');
      let i = REMOTE.sent.length; REMOTE.lastStep = 0; key('ArrowRight'); await wait(60); ok(`${how}: → goes on in what is on screen, and leaves the ring`, sentSince(i).join('|') === 'next --going-on' && p.ring() === '18'); await stepped();
      i = REMOTE.sent.length; REMOTE.lastStep = 0; key('ArrowLeft'); await wait(60); ok(`${how}: and ← goes back in it`, sentSince(i).join('|') === 'previous --going-on'); await stepped();
      i = REMOTE.sent.length; REMOTE.lastStep = 0; p.shown = () => { p.up(18); return { ok: true, text: '' }; }; key(' '); await wait(60); ok(`${how}: Space goes on in what is on screen too, and leaves the ring for Enter`, sentSince(i).join('|') === 'next --going-on' && p.ring() === '18' && p.onScreen() === '16'); await stepped();
      i = REMOTE.sent.length; REMOTE.lastStep = 0; key('PageDown'); await wait(60); ok(`${how}: and so does a clicker`, sentSince(i).join('|') === 'next --going-on' && p.ring() === '18'); await stepped();
      await p.live(null); i = REMOTE.sent.length; REMOTE.lastStep = 0; await hold(' ', 5); ok(`${how}: with nothing on screen Space puts it up, once however long it is held`, sentSince(i).join('|') === putsUp(18) && !p.ring() && p.onScreen() === '18'); await stepped();
      i = REMOTE.sent.length; REMOTE.lastStep = 0; key(' '); await wait(60); ok(`${how}: pressed again, with no ring, it is Next`, sentSince(i).join('|') === 'next --going-on'); await stepped();
      i = REMOTE.sent.length; key('Enter'); await wait(60); ok(`${how}: with no ring Enter does nothing`, !sentSince(i).length);
      await p.look('John 3:19'); i = REMOTE.sent.length; p.shown = () => { p.up(19); return { ok: true, text: '' }; }; await hold('Enter', 5); ok(`${how}: Enter puts it up, once however long it is held`, sentSince(i).join('|') === putsUp(19)); await stepped(); p.shown = null; }
    // a song goes on with a reading ringed and waiting for Enter
    { await p.live(song); await p.look('John 3:16'); const i = REMOTE.sent.length; REMOTE.lastStep = 0; key('PageDown'); await wait(60); ok(`a song on screen goes on, with a verse looked up and ringed (${sentSince(i).join('|')})`, /^next( [^|]*)? --going-on$/.test(sentSince(i).join('|')) && p.ring() === '16'); await stepped(); }
    // Enter while the verse clicked is still looked up waits for it, as the second click does
    { let give; p.answer = () => new Promise(f => { give = f; }); const i = REMOTE.sent.length; await p.clicks('double'); await p.verse(12); runKeyAction('showSelected'); await wait(20); ok('Enter before the look-up is answered waits', !shown(i).length); p.answer = null; give(p.text('John 3:12')); await wait(80); ok('and puts that verse up, asked for once', sentSince(i).join('|') === `${asked(12)}|${putsUp(12)}`); await p.fresh();
      p.answer = () => new Promise(f => { give = f; }); await p.type('John 3:11'); const k = REMOTE.sent.length; await p.enter(); runKeyAction('showSelected'); p.answer = null; give(p.text('John 3:11')); await wait(80); ok('a reference typed is never put up by an Enter before it could be read', !shown(k).length && p.ring() === '11'); }
    await p.look('John 3:14'); const at = v => q(`#brBody [data-a="brVerse:${v - 1}"]`), enter = v => { const e = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }); at(v).dispatchEvent(e); return e.defaultPrevented; };
    let i = REMOTE.sent.length; ok('Enter with the keyboard on another verse is that verse’s own click', !enter(12) && !shown(i).length); enter(14); await wait(60); ok('and on the ringed one puts it up', shown(i).join('|') === putsUp(14)); await p.fresh();
    await p.look('John 3:17'); await p.up(17); ok('the ringed verse come on screen from anywhere loses its ring', !p.ring() && p.onScreen() === '17');
    await p.live(null); ok('with nothing on screen the passage open has the ring again', p.ring() === '17');
    await p.look('John 3:16'); i = REMOTE.sent.length; q('#bRef').focus(); q('#bRef').dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true, cancelable: true })); await wait(60); ok('Space while typing is a space, never the screens', !sentSince(i).length); q('#bRef').blur();
  }));
  // The app says no to a press that would start something: --going-on
  const NOTHING_ON = { ok: false, code: 'nothing_done', text: 'Nothing is on screen to go on from, so nothing was put on screen.' };
  const WAYS = [['Space', () => key(' '), 'next'], ['Previous', () => A.step([-1]), 'previous']];
  await run('The wide page’s Bible: a press never starts the service’s song', () => deskBible(async p => {
    for (const [name, press, word] of WAYS) {
      let give; const waits = () => { p.shown = () => new Promise(f => { give = f; }); }, start = async () => { p.step = null; await p.live(null); await p.look('John 3:16'); await p.fresh(); waits(); const i = REMOTE.sent.length; key('Enter'); await wait(); REMOTE.lastStep = 0; press(); await wait(60); return i; };
      let i = await start(); give({ ok: true, text: '' }); await wait(800); ok(`${name} behind a Show whose passage doesn’t come on screen isn’t sent (${sentSince(i).join('|')})`, sentSince(i).join('|') === putsUp(16) && !REMOTE.stepping);
      i = await start(); await wait(700); give({ ok: true, text: '' }); await wait(700); await p.up(16); await wait(100); ok(`${name}: nor when the passage comes late`, sentSince(i).join('|') === putsUp(16));
      i = REMOTE.sent.length; REMOTE.lastStep = 0; press(); await wait(60); ok(`${name}: pressed then, it goes on in the passage`, sentSince(i).join('|') === `${word} --going-on`); await stepped(); await p.up(16);
      // cleared elsewhere, and this page hasn't heard of it yet: the app has the last word
      p.step = () => NOTHING_ON; let r0 = refusals; i = REMOTE.sent.length; REMOTE.lastStep = 0; press(); await wait(700); ok(`${name} after a clear this page hasn’t heard of: refused by the app, said once, and nothing else sent`, sentSince(i).join('|') === `${word} --going-on` && refusals === r0 + 1 && q('#hint').textContent.includes(NOTHING_ON.text));
      { let done; p.step = () => new Promise(f => { done = f; }); i = REMOTE.sent.length; REMOTE.lastStep = 0; press(); await wait(20); REMOTE.lastStep = 0; press(); await wait(20); await p.live(null); done({ ok: true, text: '' }); await wait(700); ok(`${name} waiting while the screen is cleared is dropped when its turn comes`, sentSince(i).join('|') === `${word} --going-on`); }
      // let go after a change to Service, it is still the Bible page's press
      { await p.up(16); await p.fresh(); let done; const first = new Promise(f => { done = f; }); let n = 0; p.step = () => n++ ? { ok: true, text: '' } : first; i = REMOTE.sent.length; REMOTE.lastStep = 0; press(); await wait(20); REMOTE.lastStep = 0; press(); await wait(20); A.mode(['show']); await wait(20); done({ ok: true, text: '' }); await wait(700); ok(`${name} let go after a change to Service still only goes on (${sentSince(i).join('|')})`, sentSince(i).length === 2 && sentSince(i).every(x => x.startsWith(word) && x.endsWith('--going-on')));
        n = 0; let end; const again = new Promise(f => { end = f; }); p.step = () => again; await stepped(); A.mode(['bible']); await wait(60); i = REMOTE.sent.length; REMOTE.lastStep = 0; press(); await wait(20); REMOTE.lastStep = 0; press(); await wait(20); A.mode(['show']); await p.live(null); end({ ok: true, text: '' }); await wait(700); ok(`${name}: and with the screens cleared it starts nothing`, sentSince(i).filter(x => /^(next|previous|go) ?/.test(x)).length === 1); A.mode(['bible']); await wait(60); }
      // an app from before the word
      await p.up(16); p.step = () => ({ ok: false, code: 'refused_here', text: `The remote page can’t use the command ${word} --going-on.` }); r0 = refusals; i = REMOTE.sent.length; REMOTE.lastStep = 0; press(); await wait(700); ok(`${name}: an app that doesn’t know --going-on is named as older, and gets no bare ${word}`, sentSince(i).join('|') === `${word} --going-on` && refusals === r0 + 1 && /older than this page/.test(q('#hint').textContent)); p.step = p.shown = null; }
  }));
  await run('The wide page’s Bible: the verse that goes up is in view, clear of the fade at the foot and of what stays at the top', () => deskBible(async p => {
    await p.look('John 3:16'); const box = q('#slides'), song = REMOTE.parts.live.live, row = v => q(`#brBody [data-a="brVerse:${v - 1}"]`).getBoundingClientRect(), over = v => Math.round(row(v).bottom - (box.getBoundingClientRect().bottom - 44));
    const place = async (v, by) => { await p.live(song); box.scrollTop += over(v) - by; await wait(700); return Math.abs(over(v) - by) <= 1 ? box.scrollTop : NaN; };      // the verse's foot `by` px below where it is clear, and nothing scrolling any more
    let at = await place(14, 30); await p.up(14); await wait(80); ok(`it comes clear, and no further (${over(14)}, from ${at} to ${box.scrollTop})`, Math.abs(over(14)) <= 1 && Math.abs(box.scrollTop - at - 30) <= 1);
    at = await place(13, -40); await p.up(13); await wait(80); ok('one already clear doesn’t move the page', box.scrollTop === at);
    at = await place(14, 30); box.dispatchEvent(new WheelEvent('wheel', { deltaY: 2, bubbles: true })); box.scrollTop += 2; await wait(50); await p.up(14); await wait(80); ok('nor does one while the operator scrolls', Math.abs(box.scrollTop - at - 2) <= 1);
    await wait(700); await p.live({ ...REMOTE.parts.live.live, build: 1 }); await wait(80); ok('nor afterwards, when nothing else goes up', Math.abs(box.scrollTop - at - 2) <= 1);
    const under = v => Math.round(row(v).top - q('#slides .bn-top').getBoundingClientRect().bottom), high = async (v, by) => { await p.live(song); box.scrollTop += under(v) + by; await wait(700); return Math.abs(under(v) + by) <= 1 ? box.scrollTop : NaN; };      // the verse's head `by` px above what stays at the top
    { const from = await place(14, 30); await p.up(14); await wait(80); const i = REMOTE.sent.length; await p.verse(12, { soon: true }); ok(`a press just after the page moved for the verse on screen only picks (${box.scrollTop - from}, ${sentSince(i).join('|')})`, box.scrollTop - from > 1 && !shown(i).length); await p.verse(12); ok('and the next shows it', shown(i).join('|') === 'bible John 3:12 --show --expect mark:John 3:12'); await p.fresh(); }
    for (const [says, v, by] of [['partly under the top', 8, 20], ['above the view, as after Previous', 6, 300]]) { at = await high(v, by); await p.up(v); await wait(80); ok(`one ${says} comes down clear of it, and no further (${under(v)}, from ${at} to ${box.scrollTop})`, at > 0 && under(v) >= 0 && under(v) <= 12); }
    at = await high(8, 20); box.dispatchEvent(new WheelEvent('wheel', { deltaY: 2, bubbles: true })); box.scrollTop += 2; await wait(50); await p.up(8); await wait(80); ok('but not while the operator scrolls', Math.abs(box.scrollTop - at - 2) <= 1); await wait(700);
    await place(14, 30); await p.verse(14, { after: 0 }); await p.up(14, { next: { kind: 'slide', title: 'John 3:1-20', group: 'John 3:15', words: 'For 15 / John 3:15' } }); await wait(80); ok(`one clicked there is whole too, with the line of what is next above it (${over(14)})`, !!q('#brSays .br-next') && over(14) <= 1);
  }));
  await run('The wide page’s Bible: a finger is given more room than a mouse', () => deskBible(async p => {
    await p.look('John 3:16'); await p.fresh(); for (const [how, o] of [['drawn anew', {}], ['still', { anew: false }]]) { const i = REMOTE.sent.length; await iphone(q('#brBody [data-a="brVerse:11"]'), o); ok(`a finger’s tap with the page ${how} (${sentSince(i).join('|')})`, shown(i).join('|') === putsUp(12)); await p.fresh(); }
    const finger = { pointerType: 'touch' }; let i = REMOTE.sent.length; await p.verse(12, { pointerType: 'mouse', moved: 10 }); ok('a mouse moved 10 px drags', !shown(i).length); await p.fresh();
    for (const pointerType of ['touch', 'pen']) { i = REMOTE.sent.length; await p.verse(18, { pointerType, moved: 10 }); ok(`a tap that wobbles as much shows (${pointerType})`, shown(i).join('|') === putsUp(18)); await p.fresh(); }
    i = REMOTE.sent.length; await p.verse(12, { ...finger, moved: 30 }); ok('one that slides 30 px doesn’t', !shown(i).length); await p.fresh();
    await p.clicks('double'); i = REMOTE.sent.length; await p.verse(19, finger); ok('with a double-click set, the first tap rings', !shown(i).length && p.ring() === '19'); await p.fresh(); await p.verse(19, { ...finger, moved: 10 }); ok('and the second puts it up, wobble and all', shown(i).join('|') === putsUp(19)); await p.fresh();
    i = REMOTE.sent.length; await p.verse(17, finger); await p.verse(17, { ...finger, moved: 30 }); ok('one that slides isn’t the second', !shown(i).length);
  }));
  await run('The wide page’s Bible: only a plain click on a verse shows it', () => deskBible(async p => {
    await p.look('John 3:16'); const bad = [], none = async (name, f) => { const i = REMOTE.sent.length; await f(); await wait(60); if (shown(i).length) bad.push(name); await p.fresh(); };
    let i = REMOTE.sent.length; await p.verse(18, { shiftKey: true }); ok('Shift takes the verses from the one open to it, and shows nothing', sentSince(i).join('|') === 'bible text John 3:16-18' && p.on() === '15,16,17'); await p.fresh();
    await none('⌘-click', () => p.verse(12, { metaKey: true })); await none('Control-click', () => p.verse(12, { ctrlKey: true }));
    await none('a drag', () => p.verse(12, { moved: 40 })); await none('a press held', () => p.verse(12, { held: 900 })); await none('a click no pointer made', () => p.verse(12, { bare: true }));
    await none('the click that brings the window to the front', () => { window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus')); return p.verse(12); });
    await none('the same, where the news of it comes after the press', () => { window.dispatchEvent(new Event('blur')); return p.verse(12).then(() => window.dispatchEvent(new Event('focus'))); });
    await none('the click that closes a menu', () => { openMenu([{ t: 'A line', app: 'show', f: () => {} }], 10, 10); return p.verse(12); }); ok('and the menu is closed', !state.menu);
    await none('a click with words selected', () => { const had = window.getSelection; window.getSelection = () => ({ isCollapsed: false, toString: () => 'For God' }); return p.verse(12).finally(() => { window.getSelection = had; }); });
    ok(`none of these shows anything (${bad.join(', ')})`, !bad.length);
    i = REMOTE.sent.length; await p.verse(16, { left: true }); await p.verse(16, { left: true }); ok('the verse keys on the left pick, as they did', shown(i).length === 0 && p.on() === '15' && all('#left .br-verses .bk').length === 20 && q('#left .br-verses .bk.on').textContent === '16');
    i = REMOTE.sent.length; await p.verse(14, { left: true, shiftKey: true }); ok('backwards too, with Shift', sentSince(i).join('|') === 'bible text John 3:14-16' && !shown(i).length); await p.fresh();
    i = REMOTE.sent.length; await p.verse(12); ok('and a plain click after all these does show', shown(i).join('|') === putsUp(12));
  }));
  await run('The wide page’s Bible: a verse clicked goes up only as it was read', () => deskBible(async p => {
    await p.look('John 3:16'); const wrong = () => { const f = p.text('John 3:18'); f.data.slides[0].words = 'Other 18 / words / Johannes 3:18 / John 3:18'; f.data.mark = 'other'; return f; };
    p.answer = wrong; let i = REMOTE.sent.length; await p.verse(18);
    ok('words that have changed meanwhile are not put up unread', sentSince(i)[0] === asked(18) && !shown(i).length); ok('the page says so, shows them, and has no ring for a moment', /has changed/.test(q('#brSays').textContent) && /John 3:18/.test(q('#brHead .bi-title').textContent) && !p.ring());
    ok('then they have it', await until(() => !!p.ring())); p.answer = null; await p.look('John 3:16'); await p.fresh();
    { const cut = p.text('John 3:19'), [en, ru, ...refs] = 'For 19 long enough / Also 19 lang genug / Johannes 3:19 / John 3:19'.split(' / '), [a, b] = en.split(' long '), [c, d] = ru.split(' lang ');      // read whole with its chapter, and in two slides once the app has measured it
      cut.data.slides = [`${a} long / ${c} lang / ${refs.join(' / ')}`, `${b} / ${d} / ${refs.join(' / ')}`].map(words => ({ group: 'John 3:19', words }));
      p.answer = x => { if (x[2] === 'John 3:19') return cut; const f = p.text(x[2]); f.data.slides.forEach(sl => { if (sl.group === 'John 3:19') sl.words = [en, ru, ...refs].join(' / '); }); return f; };
      brNow.chapter = null; await p.look('John 3:16'); i = REMOTE.sent.length; await p.verse(19); ok('a verse cut into two slides meanwhile still has its words, and goes up', shown(i).join('|') === putsUp(19) && !/has changed/.test(q('#brSays').textContent)); p.answer = null; await p.fresh(); brNow.chapter = null; await p.look('John 3:16'); }
    let give; const slow = () => { p.answer = () => new Promise(f => { give = f; }); }, late = async (name, f) => { slow(); const k = REMOTE.sent.length; await p.verse(18); await f(); p.answer = null; give(p.text('John 3:18')); await wait(120); ok(name, !shown(k).length); if (state.mode !== 'bible') { click('mode:bible'); await wait(); } await p.look('John 3:16'); await p.fresh(); };
    await late('Clear pressed before the answer: nothing goes up after it', async () => { clear('all'); await wait(); });
    await late('nor over another reference typed meanwhile', () => p.type('John 3:2'));
    await late('nor when another verse was asked for meanwhile', () => p.verse(14, { left: true }));
    await late('nor when the page was left meanwhile', async () => { A.mode(['show']); await wait(); });
    p.answer = () => ({ ok: false, text: 'There is no verse like that.' }); i = REMOTE.sent.length; await p.verse(18); ok('a look-up that fails shows nothing, and says why', !shown(i).length && /no verse like that/.test(q('#brSays').textContent)); p.answer = null; await p.fresh();
    p.shown = () => ({ ok: false, text: 'The Bible page at the computer has changed.', code: 'changed' }); await p.look('John 3:16'); i = REMOTE.sent.length; await p.verse(18); ok('refused by the app it is looked up again, and not shown again', sentSince(i).join('|') === `${asked(18)}|${putsUp(18)}|${asked(18)}`);
  }));
  // A Next pressed while something is on its way to the screens (Show, or a verse clicked and still looked up)
  await run('The wide page’s Bible: a Next waits for the answer to Show', () => deskBible(async p => {
    let give; const wide = async (name, start, first) => { await p.live(null); await p.look('John 3:16'); await p.fresh(); p.shown = () => new Promise(f => { give = f; });
      let i = REMOTE.sent.length; await start(); REMOTE.lastStep = 0; key(' '); await wait(60); ok(`${name}: a Next behind it isn’t sent yet`, sentSince(i).join('|') === first);
      give({ ok: false, text: 'Not now.' }); await wait(700); ok(`${name}: refused, it never is`, sentSince(i).join('|') === first && !REMOTE.stepping); await p.fresh();
      await p.look('John 3:16'); i = REMOTE.sent.length; await start(); REMOTE.lastStep = 0; key('ArrowRight'); await wait(60); give({ ok: true, text: '' }); await p.up(16); await wait(60);
      ok(`${name}: once it is up, the Next goes on from there`, sentSince(i).join('|') === `${first}|next --going-on`); await stepped(); await p.fresh(); };
    await wide('Enter', async () => { key('Enter'); await wait(); }, putsUp(16));
    await wide('a verse clicked', () => p.verse(16, { after: 0 }), putsUp(16));
    p.shown = null; await p.live(null); await p.look('John 3:16'); await p.fresh(); let answer; p.answer = () => new Promise(f => { answer = f; }); let i = REMOTE.sent.length; await p.verse(18); REMOTE.lastStep = 0; key(' '); await wait(60);
    ok('nor is one pressed while the verse is still looked up', sentSince(i).join('|') === asked(18)); p.answer = null; answer(p.text('John 3:18')); await wait(40); await p.up(18); await wait(60); ok('it comes after the verse', sentSince(i).join('|') === `${asked(18)}|${putsUp(18)}|next --going-on`); await stepped();
  }));
  await run('The wide page’s Bible: Space held puts the passage up and stays there', () => deskBible(async p => {
    for (const [k, name] of [[' ', 'Space'], ['PageDown', 'Page Down']]) { await p.live(null); await p.look('John 3:16'); await p.fresh(); let i = REMOTE.sent.length; p.shown = () => { p.up(16); return { ok: true, text: '' }; };
      await hold(k, 9); ok(`${name}: its repeats don’t run on through the chapter (${sentSince(i).join('|')})`, sentSince(i).join('|') === putsUp(16)); await p.fresh();
      i = REMOTE.sent.length; REMOTE.lastStep = 0; key(k); await wait(60); ok(`${name}: let go and pressed again it is Next`, sentSince(i).join('|') === 'next --going-on'); await stepped(); }
  }));
  await run('The wide page’s Bible: Next is dim while it only says how to put a passage up', () => deskBible(async p => {
    const next = () => q('#transport .nextbtn'), look = () => getComputedStyle(next()).backgroundColor; await p.up(16); await p.look('John 3:16'); const bright = look();
    await p.live(null); ok('with nothing on screen', look() !== bright && !next().disabled); A.mode(['show']); await wait(60); ok('not in Service, where it starts the open item', look() === bright); click('mode:bible'); await wait(60); ok('dim again here', look() !== bright);
    await p.up(16); ok('and bright once a passage is up', look() === bright);
  }));
  await run('The wide page’s Bible: what the app refuses, or reads otherwise now', () => deskBible(async p => {
    await p.look('John 3:16'); p.shown = () => ({ ok: false, text: 'The Bible page at the computer has changed.', code: 'changed' }); p.answer = () => ({ ...p.text('John 3:17') });
    let i = REMOTE.sent.length; key('Enter'); await wait(80);
    ok('refused because the words name another passage now: it is looked up again, not shown', sentSince(i)[0] === 'bible John 3:16 --show --expect mark:John 3:16' && sentSince(i)[1] === 'bible text John 3:16' && shown(i).length === 1);
    ok('the page says why, and gives it no ring for a moment', /has changed/.test(q('#brSays').textContent) && !p.ring() && /John 3:17/.test(q('#brHead .bi-title').textContent));
    ok('then it has it', await until(() => !!p.ring()));
    p.answer = null; await p.look('John 3:16'); p.shown = () => ({ ok: false, text: 'This role may not do that.' }); const r0 = refusals; i = REMOTE.sent.length; key('Enter'); await wait(60);
    ok('refused for another reason, it is said, and no verse is marked as on screen', refusals === r0 + 1 && sentSince(i).length === 1 && !all('#brBody .live').length);
    p.answer = () => ({ ok: false, text: 'There is no book like that.' }); await p.look('Jhn 99');
    ok('a look-up that fails says why, and leaves the passage open', /There is no book like that/.test(q('#brSays').textContent) && all('#brBody .verse').length === 20 && !p.ring());
  }));
  await run('The wide page’s Bible: the chapter being read never holds anything up', () => deskBible(async p => {
    let give; p.answer = a => a[2] === 'John 3' ? new Promise(r => { give = r; }) : p.text(a[2]); await p.look('John 3:16');
    ok('before the chapter comes, the passage is there with its ring', !!p.ring() && all('#brBody .verse').length === 1);
    const i = REMOTE.sent.length; await p.look('John 3:18'); ok('another passage waits its turn', sentSince(i).length === 0);
    p.answer = null; give(p.text('John 3')); await wait(80);
    ok('and comes next, with the chapter round it', sentSince(i)[0] === 'bible text John 3:18' && all('#brBody .verse').length === 20 && p.on() === '17');
  }));
  await run('The wide page’s Bible: words are searched for', () => deskBible(async p => {
    p.hits = [{ verse: 'John 3:16', chapter: 'John 3', words: 'For God so loved the world', bible: 'KJV' }, { verse: '1 John 4:9', chapter: '1 John 4', words: 'the love of God', bible: 'KJV' }];
    let i = REMOTE.sent.length; await p.look('love of God');
    ok('words that are no reference are sent as bible search', sentSince(i).join('|') === 'bible search love of God');
    ok('the verses found are listed, and nothing can be shown from them', all('#brBody .bi-hit').length === 2 && /2 verses/.test(q('#brHead .bi-title').textContent) && !p.ring());
    i = REMOTE.sent.length; click('phBHit:0'); await wait(80); ok('one clicked is looked up', sentSince(i)[0] === 'bible text John 3:16' && !!p.ring() && !q('#brBody .bi-hit') && shown(i).length === 0);
    { await p.fresh(); await p.look('love of God'); const el = q('#brBody [data-a="phBHit:0"]'), at = { bubbles: true, cancelable: true, button: 0, detail: 1 }, m = phBR(); i = REMOTE.sent.length; el.dispatchEvent(new PointerEvent('pointerdown', at)); m.hits = { ...m.hits, verses: [...m.hits.verses].reverse() }; brDraw();
      el.dispatchEvent(new PointerEvent('pointerup', at)); el.dispatchEvent(new MouseEvent('click', at)); await wait(80); ok(`and the one pressed, when the list has another order by then (${sentSince(i)[0]})`, sentSince(i)[0] === 'bible text John 3:16'); }
    p.hits = []; await p.look('xyzzy'); ok('none found is said, in the app’s words', /No verse holds those words/.test(q('#brSays').textContent) && all('#brBody .verse').length === 20);
    i = REMOTE.sent.length; await p.look('Romans'); ok('a book’s name alone is that book, not words', sentSince(i)[0] === 'bible text Romans 1');
  }));
  await run('The wide page’s Bible: books and chapters', () => deskBible(async p => {
    ok('all 66 books are there before anything is looked up', all('#left .bookgrid .bk').length === 66 && !q('#left .chgrid'));
    let i = REMOTE.sent.length; click(all('#left .bookgrid .bk')[44]); await wait(80); ok('a book opens its first chapter', sentSince(i)[0] === 'bible text Romans 1' && all('#left .chgrid')[0].children.length === 16 && q('#left .bookgrid .on').title === 'Romans');
    i = REMOTE.sent.length; click('#left [data-a="brChapter:8"]'); await wait(80); ok('a chapter key opens that chapter', sentSince(i)[0] === 'bible text Romans 8' && q('#left [data-a="brChapter:8"]').classList.contains('on'));
    click('brBooks:lists'); await wait(); ok('the same as lists, with the book and chapter picked', all('#left .bkl-books .bkl-row').length === 66 && q('#left .bkl-books .on').textContent === 'Romans' && all('#left .bkl-nums')[0].querySelectorAll('.bkl-row').length === 16);
    await p.look('Johannes 3,16'); i = REMOTE.sent.length; ok('the books are named in the language of the passage', q('#left .bkl-books .on').textContent === 'Johannes');
    click(all('#left .bkl-books .bkl-row')[44]); await wait(80); ok('and asked for in it', sentSince(i)[0] === 'bible text Römer 1' && shown(i).length === 0);
    click('bibleLists'); await wait(); ok('Hide puts the column away, and Books brings it back', document.body.classList.contains('no-left') && !!q('#brKeys [data-a="bibleLists"]')); click('#brKeys [data-a="bibleLists"]'); await wait(); ok('back', !document.body.classList.contains('no-left'));
  }));
  await run('The wide page’s Bible: the history', () => deskBible(async p => {
    let i = REMOTE.sent.length; click('brSide:history'); await wait(60); ok('opened, it is read; empty, it says what comes there', sentSince(i).join('|') === 'bible history' && /newest first/.test(q('#left').textContent));
    p.history = [{ passage: 'John 3:16', at: '2020-01-05T10:42:05' }, { passage: 'Psalm 23:1-6', at: '2020-01-05T10:40:00' }]; i = REMOTE.sent.length; await p.up(16);
    ok('a passage going on screen has it read again', sentSince(i).join('|') === 'bible history' && all('#left [data-a^="brHist:"]').length === 2 && /John 3:16/.test(all('#left [data-a^="brHist:"]')[0].textContent));
    i = REMOTE.sent.length; click('brHist:0'); await wait(80); ok('one clicked is looked up, not shown', sentSince(i)[0] === 'bible text John 3:16' && shown(i).length === 0 && !!p.ring());
    ok('no key is offered for what the app has no command for', !q('#left [data-a="bibleHistClear"]'));
  }));
  await run('The wide page’s Bible: a passage goes into a playlist', () => deskBible(async p => {
    await p.look('John 3:16-17'); let i = REMOTE.sent.length, notes = NOTES.length; click('brAdd'); await wait(80);
    ok('Add to Playlist asks what the words name, then adds to the playlist in front', sentSince(i).join('|') === 'bible text John 3:16-17|playlist passage John 3:16-17');
    ok('counting on that playlist being the one shown here', JSON.stringify(p.expect && p.expect.parts) === '["playlist"]');
    ok('and says what the app says it did', NOTES.length === notes + 1 && NOTES[0].text === 'Put John 3:16-17 at place 7 in Sunday Morning.');
    const other = DOC.playlists.find(x => !x.front); if (other) { i = REMOTE.sent.length; M.brAdd().find(x => x.t.includes(other.name)).f(); await wait(80); ok('or to another, by its name: a number may be another’s by now', sentSince(i)[1] === `playlist passage John 3:16-17 in ${other.name}` && JSON.stringify(p.expect.parts) === '["playlists"]');
      const name = other.name; other.name = '2'; other.orderRev = 'abc123'; i = REMOTE.sent.length; M.brAdd().find(x => x.t.includes('“2”')).f(); await wait(80); other.name = name; ok('one whose name is a number goes by its place, with the order it was read in', sentSince(i)[1] === `playlist passage John 3:16-17 in ${other.num} --rev abc123`); }
    p.added = () => ({ ok: false, text: 'This role may not change playlists.' }); const r0 = refusals; notes = NOTES.length; click('brAdd'); await wait(80); ok('a role that may not is told so, and nothing claims it was added', refusals === r0 + 1 && NOTES.length === notes);
    p.answer = () => p.text('John 3:18'); i = REMOTE.sent.length; click('brAdd'); await wait(80);
    ok('words that name another passage by now add nothing: that one is shown to read', !sentSince(i).some(x => /^playlist/.test(x)) && /John 3:18/.test(q('#brHead .bi-title').textContent) && /reads differently/.test(q('#brSays').textContent));
  }));
  await run('The wide page’s Bible: what is on screen, and what Next does', () => deskBible(async p => {
    await p.look('John 3:16'); ok('a song on screen marks no verse', !all('#brBody .live').length);
    await p.up(16, { next: { kind: 'slide', title: 'John 3:1-20', group: 'John 3:17', words: 'For 17' } });
    ok('the verse on screen is marked, from what the app says', all('#brBody .live').length === 1 && q('#brBody .live').dataset.a === 'brVerse:15' && /Next goes on through the chapter:/.test(q('#brSays').textContent));
    { const parts = ['#slides .br-head', '#brHead .bi-title', '#brSays .br-next', '#brBody .verse.live'].map(box), next = q('#brSays .br-next');
      ok('the keys, the passage, what Next does and the verse on screen lie under each other, none over another', parts.every((b, k) => b && (!k || b.top >= parts[k - 1].bottom - 1)) && next.scrollHeight <= next.clientHeight + 1);
      ok('the ring it had is gone, now that it is up', !p.ring()); }
    const field = q('#bRef'); await p.up(17, { next: { kind: 'slide', title: 'John 3:1-20', group: 'John 3:18', words: 'For 18' } });
    ok('it moves with the app, and the field stays the same under a finger', q('#brBody .live').dataset.a === 'brVerse:16' && q('#bRef') === field);
    click('bibleView:slides'); await wait(80); ok('as slides too, the same verses and marks', all('#brBody .slide').length === 20 && q('#brBody .slide.live').dataset.a === 'brVerse:16' && p.on() === '15');
    await stepped(); REMOTE.lastStep = 0; const k = REMOTE.sent.length; key('ArrowDown'); await wait(); ok('with a verse on screen, ↓ is Next', /^next/.test(sentSince(k)[0] || '')); await stepped();
    await p.live(null); const j = REMOTE.sent.length; key('ArrowDown'); key('Home'); key('End'); await wait(); ok('with nothing on screen, the arrows, Home and End put nothing up', sentSince(j).length === 0);
    key('r'); await wait(); ok('a letter starts a reference', document.activeElement === q('#bRef') && q('#bRef').value === 'r'); q('#bRef').blur();
  }));
  // The Service's open item is a song in all of these (deskBible, phoneBible): a key that acts on it from the Bible sends next, previous or go
  const press = async (k, sent = []) => { await stepped(); REMOTE.lastStep = 0; const i = REMOTE.sent.length; key(k); await wait(60); sent.push(...sentSince(i)); return sentSince(i).join('|'); };
  await run('The wide page’s Bible: with nothing on screen, no key puts the service’s song up', () => deskBible(async p => {
    await p.live(null); const none = []; let r0 = refusals;
    for (const k of [' ', 'PageDown', 'ArrowRight', 'ArrowLeft', 'PageUp', 'ArrowDown', 'ArrowUp', 'Enter', 'Home', 'End']) await press(k, none);
    ok(`before anything is looked up, none sends anything (${none.join(', ')})`, !none.length); ok('and Next says to click a verse', refusals > r0 && /then click a verse to put it on screen/.test(q('#hint').textContent)); ok('as the empty page does', /Click a verse to put it on screen/.test(q('#brBody').textContent) && !/Show/.test(q('#brBody').textContent));
    await p.clicks('double'); ok('and otherwise where it takes two', /click it again to put it on screen/.test(q('#brBody').textContent)); await stepped(); A.step([1]); await wait(60); ok('Next too', /click a verse twice/.test(q('#hint').textContent)); await p.clicks('one');
    await p.look('John 3:16-17'); const show = 'bible John 3:16-17 --show --expect mark:John 3:16-17', still = [];
    for (const k of ['ArrowRight', 'ArrowLeft', 'PageUp', 'ArrowDown', 'ArrowUp']) await press(k, still);
    ok(`with a passage open, the arrows and Page Up put nothing up (${still.join(', ')})`, !still.length);
    { const i = REMOTE.sent.length; REMOTE.lastStep = 0; r0 = refusals; A.step([1]); A.step([-1]); await wait(60); ok('nor do the Next and Previous keys on the page, and Next says so', !sentSince(i).length && refusals === r0 + 1); }
    for (const [k, name] of [['Enter', 'Enter'], [' ', 'Space'], ['PageDown', 'Page Down']]) { const sent = await press(k); ok(`${name} puts the passage up with its mark (${sent})`, sent === show); await wait(600); }
    { const i = REMOTE.sent.length; document.body.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', repeat: true, bubbles: true, cancelable: true })); await wait(60); ok('a held Space puts nothing up', !sentSince(i).length); }
    await p.type('John 3:18'); ok('and while another reference is typed it puts nothing up', await press(' ') === '');
    click('phBAgain'); await wait(); { const i = REMOTE.sent.length; await stepped(); REMOTE.lastStep = 0; key('Enter'); key(' '); await wait(60); const s = sentSince(i); await p.up(16); ok('a Next pressed right after Enter goes on from the passage', s[0] === show && s.length === 1 && await until(() => sentSince(i)[1] === 'next --going-on')); await stepped(); await wait(600); }
    state.picked = { deck: HK(), set: [0] }; key('Delete'); await wait(); ok('Delete leaves the slide picked in Service alone', !state.sheet); if (state.sheet) closeSheet(); state.picked = { deck: null, set: [] };
  }));
  await run('The wide page’s Bible: a look-up that fails leaves the keyboard in the field', () => deskBible(async p => {
    const field = q('#bRef'), inField = () => document.activeElement === field;
    field.focus(); await p.look('John 3:16'); ok('found, the keyboard is the show’s again', !inField());
    p.answer = () => ({ ok: false, text: 'There is no book like that.' }); field.focus(); await p.look('Jhn 3:61'); ok('not found, it stays, to be put right', inField() && field.value === 'Jhn 3:61');
    p.answer = null; p.hits = []; await p.look('xyzzy'); ok('and so when no verse has the words', inField());
    let give; p.answer = () => new Promise(f => { give = f; }); await p.look('John 3:17'); ok('and until the answer comes', inField()); await p.type('John 3:18'); give(p.text('John 3:17')); await wait(80); ok('what is typed meanwhile keeps it', inField() && field.value === 'John 3:18'); field.blur();
  }));
  await run('The wide page’s Bible: the Buttons role has no Add to Playlist', () => deskBible(async p => {
    await p.look('John 3:16'); const had = document.body.classList.contains('role-buttons'), shows = () => getComputedStyle(q('[data-a="brAdd"]')).display !== 'none';
    document.body.classList.remove('role-buttons'); const others = shows(); document.body.classList.add('role-buttons'); ok('it is there for others and not for it', others && !shows()); document.body.classList.toggle('role-buttons', had);
  }));
  await run('The phone’s Bible with a keyboard: no key acts on the service behind it', () => phoneBible(async p => {
    await p.look('John 3:16'); const open = state.openItem, still = [];
    for (const k of ['Enter', 'v', 'c', '1', '2', 'ArrowDown', 'ArrowUp', 'Home', 'End']) await press(k, still);
    ok(`with a song on screen, Enter, letters, ↑, ↓, Home and End do nothing (${still.join(', ')})`, !still.length && state.openItem === open);
    await p.live(null); const none = []; for (const k of ['Enter', 'v', 'ArrowDown', 'ArrowUp', 'ArrowRight', 'ArrowLeft', 'PageUp']) await press(k, none);
    if (phNew()) ok(`with nothing on screen Enter and letters do nothing, and the arrows are Next and Previous as on every place (${none.join(', ')})`, none.every(x => /^(next|previous)\b/.test(x)) && state.openItem === open);
    else ok(`nor with nothing on screen, nor do the arrows and Page Up (${none.join(', ')})`, !none.length && state.openItem === open);
    if (phNew()) return;      // one verse has no Show key there (a tap on the verse shows it), and Next is never held back
    p.shown = () => ({ ok: true, text: '' }); ok('Space puts the passage up, as Show does with its mark', await press(' ') === 'bible John 3:16 --show --expect mark:John 3:16'); await wait(600);
    { const i = REMOTE.sent.length, r0 = refusals; REMOTE.lastStep = 0; A.step([1]); await wait(60); ok('the Next key says to press Show', !sentSince(i).length && refusals === r0 + 1); }
    state.picked = { deck: HK(), set: [0] }; key('Delete'); await wait(); ok('Delete asks nothing', !state.sheet); if (state.sheet) closeSheet(); state.picked = { deck: null, set: [] };
  }));
  await run('The wide page’s Bible in the page’s language', () => deskBible(async p => {
    for (const l of ['de', 'es', 'ru', 'uk']) { for (const how of ['one', 'double']) { await p.clicks(how); await UI.set(l); await wait(60); ok(`the empty page is in it (${l}, ${how})`, !/Type a book|Click a verse|puts up the verse|does too/.test(q('#brBody').textContent) && q('#brBody').textContent.length > 120); } } await UI.set('en'); await p.clicks('one');
    await p.look('John 3:16'); const words = { de: ['Bücher', 'Verlauf', 'Seite', 'Kapitel'], es: ['Libros', 'Historial', 'Página', 'capítulo'], ru: ['Книги', 'История', 'Страница', 'глава'], uk: ['Книги', 'Історія', 'Сторінка', 'розділ'] };
    for (const l of ['de', 'es', 'ru', 'uk']) { await UI.set(l); await wait(60); const says = q('#slides .bn-top').textContent + q('#left').textContent;
      ok(`its words are in it (${l})`, words[l].every(w => says.includes(w)) && !/Look Up|Add to Playlist|Books|History|Lists|for a passage/.test(says)); ok(`and the app’s references as they are (${l})`, /John 3:16/.test(q('#brHead .bi-title').textContent));
      const top = box('#slides .br-head'); ok(`no key is cut off or over another (${l})`, all('#brKeys > .btn, #brKeys > .seg, #slides .bi-look, #brHead .bi-title > :not(.sp)').every((e, n, list) => { const b = box(e); return b.right <= top.right + 1 && list.every(o => o === e || box(o).right <= b.left + 1 || box(o).left >= b.right - 1 || box(o).bottom <= b.top + 1 || box(o).top >= b.bottom - 1); })); }
    await UI.set('en'); await wait(60);
  }));
  await run('The wide page’s Bible: a window made narrow goes on in the phone’s, with the same passage', () => deskBible(async p => {
    // A page can't make its own window narrow, so its answer to the phone's width is given here, and the news of it as a browser sends it
    await p.look('John 3:16-17'); const i = REMOTE.sent.length, media = window.matchMedia, wide = document.body.classList.contains('ph2'), tab = document.body.dataset.ph;
    window.matchMedia = x => x === PH_QUERY ? { matches: true } : media.call(window, x); document.body.classList.add('ph2');
    try {
      PH_NARROW.dispatchEvent(new Event('change')); await wait(60);
      ok('the phone’s Bible page is there, and nothing is asked again', document.body.dataset.ph === 'bible' && state.mode === 'show' && sentSince(i).length === 0);
      ok('with the passage in its field and its two verses', q('#phBRef').value === 'John 3:16-17' && all('#phBible .ph-b-v').length === 2 && !q('#phBible [data-a="phBAgain"]'));
      if (!phNew()) click('#phBible [data-a="phBShow"]'); await wait(); if (!phNew()) ok('and Show there sends the same mark', sentSince(i).join('|') === 'bible John 3:16-17 --show --expect mark:John 3:16-17');
    } finally { window.matchMedia = media; document.body.classList.toggle('ph2', wide); }
    PH_NARROW.dispatchEvent(new Event('change')); await wait(60); ok('wide again, the wide page is there with it', state.mode === 'bible' && !!q('#bRef') && q('#bRef').value === 'John 3:16-17' && all('#brBody .verse').length === 20 && !q('#slides [data-a="phBShow"]')); document.body.dataset.ph = tab;
  }));
  await run('The wide page’s search box finds a reference', () => deskBible(async p => {
    A.mode(['show']); await wait(); const find = q('#find'), i = REMOTE.sent.length; find.focus(); find.value = 'Romans 8:28'; find.dispatchEvent(new Event('input', { bubbles: true })); await wait(60);
    ok('it has a row of its own, first', q('#found [data-a]') === q('#found [data-a="phBFind"]') && sentSince(i).length === 0);
    find.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })); await wait(80);
    ok('Enter opens the Bible page and looks it up, and shows nothing', state.mode === 'bible' && sentSince(i)[0] === 'bible text Romans 8:28' && shown(i).length === 0 && find.value === '');
  }));
  await run('A search result clicked with a mouse', async () => {
    const find = q('#find'), was = { item: state.openItem, tab: document.body.dataset.ph }; A.src(['pl', DOC.playlists.find(p => p.front).id]); if (phApp()) click(phHome); await wait();
    try { find.focus(); find.value = 'harbour'; find.dispatchEvent(new Event('input', { bubbles: true })); await wait(); state.openItem = null;
      const row = q('#found [data-a^="findSong:"]'), say = type => row.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerType: 'mouse' }));
      say('pointerdown'); find.blur(); await wait(120); ok('the row stays under the mouse while it is pressed', row.isConnected && !q('#found').hidden);
      say('pointerup'); if (row.isConnected) click(row); await wait(60); ok('and opens the song', state.openItem === HK() && q('#found').hidden && find.value === ''); if (phNew()) { A.pnBack(); await wait(40); }      /* the box is on Service's list, not on the song's page */
      find.focus(); find.value = 'harbour'; find.dispatchEvent(new Event('input', { bubbles: true })); const r2 = q('#found [data-a^="findSong:"]'); r2.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); find.blur(); await wait(60); document.body.dispatchEvent(new PointerEvent('pointerup', { bubbles: true })); await wait(60);
      ok('let go elsewhere, the list is drawn again as before', q('#found').classList.contains('resting') && !r2.isConnected);
      // with a finger the box loses the keyboard after the finger has lifted, just before the click
      find.focus(); renderFind(); const r3 = q('#found [data-a^="findSong:"]'), finger = { bubbles: true, cancelable: true, pointerType: 'touch' }; state.openItem = null; r3.dispatchEvent(new PointerEvent('pointerdown', finger)); r3.dispatchEvent(new PointerEvent('pointerup', finger)); find.blur(); await wait(40); const stood = r3.isConnected; if (stood) r3.dispatchEvent(new MouseEvent('click', { ...finger, detail: 1 })); await wait(60);
      ok(`tapped with a finger it opens the song too (${stood})`, stood && state.openItem === HK() && find.value === '');
    } finally { find.value = ''; renderFind(); find.blur(); state.openItem = was.item; state.cue = null; if (phApp()) click('phTab:' + was.tab); render(); await wait(); }
  });
  await run('A long list of songs', async () => {
    const box = document.createElement('div'), row = (title, tag) => { const b = document.createElement('button'), t = document.createElement('span'), tt = document.createElement('span'); b.className = 'rowbtn'; t.className = 't'; tt.className = 'tt'; tt.textContent = title; t.append(tt); if (tag) { const g = document.createElement('i'); g.className = 'sh-slot'; g.textContent = tag; t.append(g); } b.append(t); return b; };
    const long = 'A song with a title far too long for the two lines a row of this list has for it, however wide the list may be drawn here, and so it is cut';
    box.style.width = '260px'; box.append(...Array.from({ length: 2000 }, (_, n) => row(`Song number ${n + 1}`)), row(long), row('Short', 'changed'));
    document.body.append(box);
    try { const t = performance.now(); fitTitles(box); void box.offsetHeight; const took = performance.now() - t, two = box.children[2000], tag = box.children[2001];
      ok(`2,000 titles are fitted at once (${Math.round(took)} ms)`, took < 1500 && [...box.querySelectorAll('.ln')].length >= 2002);
      ok('a long one still takes two lines and is whole in its tooltip', two.querySelectorAll('.ln').length === 2 && /…$/.test(two.querySelector('.tt').textContent) && two.title === long);
      ok('and a tag still follows a short one', tag.querySelector('.tt .sh-slot').textContent === 'changed' && tag.querySelector('.tt').dataset.full === 'Short');
      fitTitles(box); ok('fitted again it stays the same', two.title === long && tag.querySelectorAll('.sh-slot').length === 1);
    } finally { box.remove(); }
  });
  await run('What the search finds hangs under its field, above the keyboard', async () => {
    const find = q('#find'), found = q('#found'), real = Object.getOwnPropertyDescriptor(window, 'visualViewport'), type = async t => { find.value = t; find.dispatchEvent(new Event('input', { bubbles: true })); await wait(); };
    const keyboard = async (keys, pan = 0) => { Object.defineProperty(window, 'visualViewport', { configurable: true, value: { offsetTop: pan, height: innerHeight - keys } }); dispatchEvent(new Event('resize')); await wait(60); };
    const at = (e, x) => { const b = box(e), t = document.elementFromPoint(x === undefined ? b.left + b.width / 2 : b.left + x, b.top + b.height / 2); return !!t && e.contains(t); };
    try {
      if (state.mode !== 'show') A.mode(['show']); if (phApp()) click('phTab:playlist'); await wait(); find.focus(); await type('a');
      if (!phNew()) { await keyboard(300); return ok('on a wide page a keyboard changes nothing', !document.body.classList.contains('pn-tight') && getComputedStyle(found).position !== 'fixed' && box(found).top >= box(find).bottom); }
      for (const [says, keys] of [['with no keyboard', 0], ['with a keyboard', 336], ['with one that leaves little', innerHeight - 250]]) {
        await keyboard(keys); const end = innerHeight - keys, back = q('.ph-back-svc'), rows = all('#found button');
        ok(`the field is in sight, with what is typed (${says})`, find.value === 'a' && box(find).top >= 0 && box(find).bottom <= end && at(find));
        ok(`what was found is right under it and ends above the keyboard (${says}: ${Math.round(box(found).top - box(find).bottom)}, ${Math.round(end - box(found).bottom)})`, Math.abs(box(found).top - box(find).bottom - 6) < 1 && box(found).bottom <= end && box(found).height >= 100);
        ok(`the way back lies on neither (${says})`, box(back).height > 0 && box(back).right <= box(find).left && box(back).bottom <= box(found).top && at(back));
        const reached = rows.filter(r => { r.scrollIntoView({ block: 'nearest' }); return box(r).top >= box(find).bottom && box(r).bottom <= end && at(r, 20) && at(r); }); ok(`and each row can be reached (${says}: ${reached.length} of ${rows.length})`, rows.length > 2 && reached.length === rows.length); found.scrollTop = 0; }
      ok('the strip has given its room to the search', !q('#pnTop').offsetHeight); await type(''); find.blur(); await wait(60);
      ok('and is there again after it', q('#pnTop').offsetHeight > 0 && !document.body.classList.contains('pn-tight'));
    } finally { if (real) Object.defineProperty(window, 'visualViewport', real); else delete window.visualViewport; find.value = ''; renderFind(); find.blur(); dispatchEvent(new Event('resize')); await wait(60); if (phApp()) click(phHome); await wait(); }
  });
  await run('Find a Song, on the phone’s Service page', async () => { if (phNew()) return;      // the view of four places has the Find box on every place instead
    const find = q('#find'), left = $('left'), key = () => q('#left [data-a="phFind"]'), back = () => q('.ph-back-svc button'), seen = e => !!e && e.getClientRects().length > 0, front = DOC.playlists.find(p => p.front).id;
    if (!phApp()) return ok('a wide page has the search box in its top row, with its words, and no second key', !seen(key()) && seen(find) && find.placeholder.length > 10);
    const type = async t => { find.value = t; find.dispatchEvent(new Event('input', { bubbles: true })); await wait(); }, at = () => JSON.stringify([state.src, state.openItem, document.body.dataset.ph, left.scrollTop]);
    try {
      A.src(['pl', front]); click('phTab:playlist'); await wait();
      const k = box(key()); ok('it is a key with words, right under the playlist’s name and over the list', seen(key()) && key().textContent.trim() === 'Find a Song' && k.height >= 44 && k.top >= box('#left .plbtn').bottom && k.bottom <= box('#left .item').top && box('.ph-svc [data-a="phTab:media"]').top > box('#left .item').bottom);
      for (const l of ['de', 'es', 'ru', 'uk']) { await UI.set(l); await wait(60); ok(`in the page’s language, whole on its line (${l})`, !/Find/.test(key().textContent) && key().scrollWidth <= key().clientWidth && box(key()).height < 60);
        click(key()); await wait(); const b = box(back()), f = box('.findwrap'); ok(`the way back and the box are beside each other (${l})`, seen(back()) && b.left >= 0 && b.right <= f.left && f.right <= innerWidth && f.width >= 160); click(back()); await wait(); } await UI.set('en'); await wait(60);
      left.style.maxHeight = '300px'; left.scrollTop = 40; await wait(); const was = at(), i = REMOTE.sent.length; ok('(the list is scrolled)', left.scrollTop > 0);
      click(key()); ok('it opens the search with the keyboard up, within the tap', document.activeElement === find); await wait();
      ok('and the way back says Service', seen(back()) && back().textContent.trim() === 'Service' && box(back()).height >= 44);
      { const e = new MouseEvent('mousedown', { bubbles: true, cancelable: true }); back().dispatchEvent(e); ok('pressed, it doesn’t go with the keyboard', e.defaultPrevented); }
      click(back()); await wait(); ok('Back leaves the search where it was opened, and sends nothing', document.activeElement !== find && at() === was && !seen(back()) && !sentSince(i).length);
      click(key()); await type('harbour'); ok('what is typed is looked for', !q('#found').hidden && !!q('#found [data-a^="findSong:"]')); find.blur(); await wait(60); back().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); ok('with words in it and the keyboard put away the way back is there still', seen(back())); document.body.dispatchEvent(new PointerEvent('pointerup', { bubbles: true })); click(back()); await wait(); ok('and Back takes the words away', find.value === '' && q('#found').hidden && at() === was);
      // a song that isn’t in the service opens in All Songs: Back is the service again
      const id = '00000000-0000-4000-8000-000000000077'; click(key()); REMOTE.find = { songs: [{ id, num: 7, title: 'Moon over Water', at: 0 }] }; const up = REMOTE.parts.live; A.findLib([id, 0]); await wait(80);
      ok('a song found opens on its slides, and shows nothing', document.body.dataset.ph === 'slides' && state.src.type === 'lib' && REMOTE.parts.live === up); click(back()); await wait(60);
      ok('and Back from it is the service, at the same place', at() === was);
      click(key()); A.findLib([id, 0]); await wait(80); A.src(['lib', 'all']); click('phTab:playlist'); await wait(); ok('a list chosen meanwhile stays', state.src.type === 'lib'); A.src(['pl', front]); await wait();
      A.phEdit(); await wait(); ok('while items are reordered the key isn’t there', !state.phEdit || !seen(key())); if (state.phEdit) A.phEdit(); await wait();
      state.srcMenu = true; render(); await wait(); ok('nor between the playlist’s name and the list of playlists', !seen(key())); state.srcMenu = false; render(); await wait(); ok('and it is back after', seen(key()));
    } finally { left.style.maxHeight = ''; REMOTE.find = null; REMOTE.library = REMOTE.found = null; find.value = ''; renderFind(); find.blur(); state.cue = null; A.src(['pl', front]); state.openItem = HK(); remoteOpen('opened'); click(phHome); render(); await wait(); }
  });
  await run('The search box finds songs of the whole library', async () => {
    const find = q('#find'), orig = window.remoteSend, asked = [], was = { src: { ...state.src }, item: state.openItem, song: state.openSong, tab: document.body.dataset.ph }, onPhone = phApp();
    const id = n => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`, hit = (n, song, title, slides = []) => ({ id: id(n), number: n, song, title, slides }), none = { ok: false, code: 'refused', text: 'No song has that in its title or words.' };
    window.remoteSend = (args, ...more) => { if (args[0] !== 'search') return args[0] === 'songs' && many ? Promise.resolve(many) : orig(args, ...more); REMOTE.sent.push(args); return new Promise(done => asked.push({ words: args[3], limit: args.slice(1, 3).join(' '), done })); };
    const type = t => { find.focus(); find.value = t; find.dispatchEvent(new Event('input', { bubbles: true })); }, last = () => asked[asked.length - 1], libs = () => all('#found [data-a^="findLib:"]'), says = () => q('#found').textContent;
    let many = null; const harbour = DOC.songs.find(s => s.title === 'Harbour Lights' && s.notInLibrary);
    try {
      if (state.mode !== 'show') A.mode(['show']); REMOTE.library = REMOTE.found = null; A.src(['pl', DOC.playlists.find(p => p.front).id]); if (onPhone) click(phHome); await wait();
      for (const t of ['w', 'wo', 'won', 'wond']) { type(t); await wait(40); }
      ok('until the app has looked it doesn’t say that nothing was found', !/Nothing found/.test(says()) && !!q('#found .none') && !asked.length);
      ok('the app is asked once, when typing rests, for no more than are shown', await until(() => asked.length === 1) && last().words === 'wond' && last().limit === '--limit 6');
      type('wonder'); await wait(500); ok('one question at a time', asked.length === 1);
      asked[0].done({ ok: true, data: [hit(1, 'Old Answer', true)] }); ok('then what is typed now is asked', await until(() => asked.length === 2) && last().words === 'wonder');
      ok('and a late answer to what was typed before isn’t shown', !/Old Answer/.test(says()));
      last().done({ ok: true, data: [hit(2, 'Second by Its Words', false, [3, 4]), hit(3, 'Wonder of the Morning', true), ...Array.from({ length: 6000 }, (_, n) => hit(10 + n, `Song ${n}`, false, [1])), { id: 'a,b', song: 'Bad', title: true, slides: [] }] }); await wait(60);
      ok('its songs are listed as the app puts them, and never more than a few', libs().length === 6 && /Second by Its Words/.test(libs()[0].textContent) && /Wonder of the Morning/.test(libs()[1].textContent) && !/Bad/.test(says()));
      many = { ok: true, data: Array.from({ length: 6000 }, (_, n) => ({ id: id(n + 1), number: n + 1, title: n === 2 ? 'Wonder of the Morning' : `Song number ${n + 1}` })) };
      const i = REMOTE.sent.length, up = REMOTE.parts.live; if (libs()[1]) click(libs()[1]); await wait(200);
      const open = () => songById(state.openSong) || {};
      if (phNew()) { ok('one opens as its own page, and the Service lists what it listed', !state.sheet && /Wonder of the Morning/.test(q('#left .pn-ph').textContent) && state.src.type === 'pl' && find.value === '' && q('#found').hidden); A.pnBack(); }
      else ok('one opens in All Songs, with the whole list beside it', state.src.type === 'lib' && state.src.id === 'all' && open().title === 'Wonder of the Morning' && await until(() => librarySongs().length >= 6000) && open().title === 'Wonder of the Morning' && find.value === '' && q('#found').hidden);
      ok('and nothing is put on the screens', REMOTE.parts.live === up && sentSince(i).every(x => /^(slides|songs)\b/.test(x)) && (!onPhone || (phNew() ? document.body.dataset.ph !== 'slides' : document.body.dataset.ph === 'slides')));
      A.src(['pl', DOC.playlists.find(p => p.front).id]); many = null; REMOTE.library = REMOTE.found = null; await wait();
      if (harbour && harbour.appId) { type('zq'); await until(() => last().words === 'zq'); last().done({ ok: true, data: [{ ...hit(1, 'Harbour Lights', true), id: harbour.appId }] }); await wait(60); if (libs()[0]) click(libs()[0]); await wait(80);
        ok('a song of the service opens there', state.src.type === 'pl' && state.openItem === HK()); if (phNew() && state.pnPage) A.pnBack(); }
      type('zzz'); await until(() => last().words === 'zzz'); last().done({ ok: false, busy: true, text: 'x' }); await wait(60); const n = asked.length;
      ok('not asked for being busy, it is asked again, and nothing is said to be missing', !/Nothing found/.test(says()) && await until(() => asked.length === n + 1, 2000) && last().words === 'zzz');
      const heard = () => q('#foundSay').textContent, looking = heard();
      last().done(none); await wait(60); const k = q('#found [data-a="findAll"]');
      ok('a screen reader hears that it is looked for, and that nothing was found', looking === 'Looking…' && heard() === 'Nothing found' && q('#foundSay').getAttribute('role') === 'status');
      ok('found nowhere: it says so, with All Songs under it', /Nothing found/.test(says()) && !!k && /All Songs/.test(k.textContent) && k.offsetHeight >= (onPhone ? 44 : 20) && k.scrollWidth <= k.clientWidth + 1);
      { const keys = DOC.settings.keyDoes, i = REMOTE.sent.length, press = key => find.dispatchEvent(new KeyboardEvent('keydown', { key, code: key, bubbles: true, cancelable: true })); DOC.settings.keyDoes = { ...keys, F5: 'showSelected' };
        try { press('F5'); press('Enter'); await wait(80); ok('neither Enter nor Show Selected takes that key for a result', state.src.type === 'pl' && !q('#found').hidden && !sentSince(i).some(x => /^(go|songs)\b/.test(x))); } finally { DOC.settings.keyDoes = keys; } }
      { const press = key => find.dispatchEvent(new KeyboardEvent('keydown', { key, code: key, bubbles: true, cancelable: true })), front = DOC.playlists.find(p => p.front).id, i = REMOTE.sent.length, up = REMOTE.parts.live, xylo = { ok: true, data: [hit(7, 'Xylo over Water', true)] };
        type('xylo'); ok('(no song open here has the word)', !libs().length && !q('#found [data-a^="findSong:"]')); press('Enter'); await until(() => last().words === 'xylo'); const still = !q('#found').hidden; last().done(xylo); await wait(120);
        ok('Return before the answer opens the first one as it comes, and shows nothing', still && find.value === '' && (phNew() ? /Xylo over Water/.test((q('#left .pn-ph') || {}).textContent) : (songById(state.openSong) || {}).title === 'Xylo over Water') && REMOTE.parts.live === up && !sentSince(i).some(x => /^(go|show|select)\b/.test(x)));
        if (phNew() && state.pnPage) A.pnBack(); A.src(['pl', front]); REMOTE.library = REMOTE.found = null; if (onPhone) click(phHome); await wait();
        type('xyl'); press('Enter'); type('xyle'); await until(() => last().words === 'xyle'); last().done(xylo); await wait(120);
        ok('but not once something else is typed', find.value === 'xyle' && !q('#found').hidden && state.src.type === 'pl');
        type('zzz'); await until(() => last().words === 'zzz'); last().done(none); await wait(60); }
      const j = REMOTE.sent.length, k2 = q('#found [data-a="findAll"]'); if (k2) click(k2); await wait(150);
      ok('which opens All Songs and shows nothing', state.src.type === 'lib' && state.src.id === 'all' && find.value === '' && q('#found').hidden && (!onPhone || document.body.dataset.ph === 'playlist') && sentSince(j).every(x => /^(slides|songs)\b/.test(x)));
      const m = asked.length; type('John 3:16'); await wait(450); ok('a Bible verse is not looked for among the songs, nor is one letter', asked.length === m && (type('a'), await wait(450), asked.length === m));
    } finally { window.remoteSend = orig; for (const a of asked) a.done(none); find.value = ''; renderFind(); find.blur(); REMOTE.found = REMOTE.library = null; A.src([was.src.type, was.src.id]); state.openItem = was.item; state.openSong = was.song; if (onPhone) click('phTab:' + was.tab); render(); await wait(60); }
  });
  await run('The app’s values are checked where they come in', async () => {
    const v = REMOTE.version;
    remoteTake({ type: 'change', version: v + 1, parts: { timers: [{ id: 'a,b', name: 'Bad', kind: { type: 'countdown', seconds: 60 }, running: false, counted_ms: 0, started_at: null }, ...REMOTE.parts.timers],
      notices: [{ id: '5,outside:keep', kind: 'ask', text: 'Odd', actions: [{ id: 'outside:reload', label: 'Reload' }] }, { id: 7, kind: 'ask', text: 'Fine', actions: [{ id: 'outside:reload', label: 'Reload' }, { id: 'rm -rf', label: 'Odd' }] }] } });
    ok('an id an action could split is dropped, and an answer the app doesn’t offer is never shown', !DOC.timers.some(t => t.name === 'Bad') && remoteAsks().length === 1 && remoteAsks()[0].actions.length === 1);
    remoteTake({ type: 'change', version: v + 2, parts: { notices: [] } });
  });
  await run('Nothing of the sample', async () => {
    const theirs = JSON.stringify(window.REMOTE_FIXTURE), left = SAMPLE_NAMES.filter(x => x && x.length > 3 && !theirs.includes(x)), seen = new Set();
    ok('the sample’s translation screens are gone, so there is no Translation tab until the app sends its own', !document.querySelector('[data-a="tab:VoxLive"]') && !DOC.voxlive.connected);
    for (const t of ['Timers', 'Messages', 'Props', 'Macros', 'Stage', 'Audio']) { click(`tab:${t}`); const text = document.body.innerText; for (const x of left) if (text.includes(x)) seen.add(`${x} (${t})`); }
    click('tab:Timers');
    ok(`none of the sample’s names shows anywhere${seen.size ? ': ' + [...seen].join(', ') : ''}`, left.length > 10 && !seen.size);
  });
  await run('What can’t be done from here', async () => {
    const before = JSON.stringify(DOC.playlists); mutate(() => { DOC.playlists[0].name = 'Changed'; });
    ok('a change to songs or playlists is refused, and says where it is done', JSON.stringify(DOC.playlists) === before && /at the computer/.test(q('#hint').textContent));
    const r = await remoteSend(['menu', 'Quit']);
    ok('a refusal comes back in the app’s own words, as the cue', !r.ok && q('#hint').textContent === 'Choosing from the menu bar is done at the computer, not from the remote page.');
  });
  await run('A key works, or isn’t there', async () => {
    const m0 = DOC.media[0], harb = byId(DOC.songs, HARB().song), line = (items, name) => items.find(i => i && i.t === name), names = items => items.filter(i => i.t).map(i => i.t);
    const had = JSON.stringify([DOC.playlists, DOC.media]), macros0 = REMOTE.parts.macros || [];
    let i = REMOTE.sent.length; line(M.song([harb.id]), 'Play on Announcements Layer').f();
    ok('Play on Announcements Layer sends the presentation to it, by its id', sentSince(i).join('|') === `announce ${harb.appId || harb.num}` && !state.ann);
    i = REMOTE.sent.length; line(M.media([m0.id]), 'Play on Announcements Layer').f();
    ok('and a picture or video', sentSince(i).join('|') === `announce media ${REMOTE.mediaById ? m0.id : m0.num || m0.name}` && !state.ann);
    state.annLast = m0.id; i = REMOTE.sent.length; A.media([m0.id]); state.annLast = null;
    ok('a tap on a picture is a tap, whatever played on the announcements layer', sentSince(i).join('|') === `media show ${REMOTE.mediaById ? m0.id : m0.num || m0.name}`);
    const live = REMOTE.parts.live;
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...live, announcements: m0.name, layers: { ...(live.layers || {}), announcements: true } } } }); await wait(20);
    ok('what plays on it is named, with no row of keys the app says nothing for', !!state.ann && annName() === m0.name && !q('[data-a^="annVideo:"]'));
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live } }); await wait(20);
    const n0 = NOTES.length, r0 = refusals; slideOp(HK(), 0, 'copy'); slideOp(HK(), 0, 'style');
    ok('nothing says it was copied', NOTES.length === n0 && refusals === r0 + 2 && !state.clip);
    ok('a slide has no ⋯ whose every line is done at the computer', !q('#slides .slide [data-a^="menu:slide"]') && !M.slide([HK(), 0]).length);
    { const was = REMOTE.parts.versions; remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { versions: { versions: [{ id: 'v1', name: 'Easter' }], on: { id: 'v1', keep: false } } } });
      i = REMOTE.sent.length; line(M.version(), 'Keep It Until Switched Back').f(); ok('a theme version is kept by the app', sentSince(i).join('|') === 'version keep on' && state.version.keep === false);
      remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { versions: was || null } }); }
    ok('Transitions holds what the app takes, with no tick of the sample’s', names(M.transAll()).join('|') === 'Goes On to the Next Song|Stays on the Last Slide');
    ok('a rule or a heading with nothing under it goes', JSON.stringify(remoteLines([{ sep: true }, { head: 'A' }, { t: 'x' }, { sep: true }, { head: 'B' }, { t: 'y', app: 'show' }, { sep: true }, { t: 'z', sub: [{ t: 'zz' }] }, null, { sep: true }])) === JSON.stringify([{ head: 'B' }, { t: 'y', app: 'show' }]));
    ok('the song’s bar has no key for what can’t be kept from here', !q('#slides [data-a^="songInfo:"], #slides [data-a^="songNotes:"], #slides [data-a^="songArr:"], #slides [data-a^="menu:arr"]'));
    // the tabs: no form that can't be saved, no entry the app didn't send
    for (const [tab, card] of [['Timers', 'timerOpen'], ['Messages', 'messageOpen'], ['Props', 'propOpen']]) { click(`tab:${tab}`); await wait(10);
      ok(`${tab}: a card opens no settings to fill in, and has no ⋯`, !q(`#tabbody [data-a^="${card}:"]`) && !q('#tabbody .tm-fold') && !q('#tabbody .lv-more') && !q('#tabbody .lv-h .iconbtn')); }
    click('tab:Messages'); ok('a saved message claims no look', !/Band/.test(q('#tabbody').textContent));
    click('tab:Macros'); remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { macros: [{ name: 'Lights down', steps: [] }, { name: 'Lights up', steps: [] }] } });
    ok('a macro wears no colour the app didn’t send', DOC.macros.length === 2 && DOC.macros.every(m => m.color === '#808080')); remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { macros: macros0 } });
    click('tab:Audio'); ok('Audio says no time left for a track whose length isn’t sent', q('#aLeft').textContent === (REMOTE.parts.audio.length_ms ? q('#aLeft').textContent : '--:--')); ok('Audio offers no playlist made up here, and no track to rename', !q('#tabbody [data-c="audioPl"]') && !q('#tabbody .lv-plrow') && !q('#tabbody .lv-more') && !q('#tabbody [data-a="audio:add"]'));
    click('tab:Timers');
    { const box = document.createElement('div'); put(box, inputDeep({ m: { name: 'Camera' }, x: { kind: 'ndi', id: 'STUDIO (Camera)', from: 'STUDIO', live: true, fmt: '' } }));
      ok('a video input on screen shows no figures the app didn’t send', /STUDIO/.test(box.textContent) && !/dropped|Mbit|kHz|a second/.test(box.textContent)); }
    ok('and none of it changed the page’s copy', JSON.stringify([DOC.playlists, DOC.media]) === had);
  });
  // One way for every change (remoteChange). The app is played by hand: what it answers, and that nothing here changes before.
  await run('A change goes one way', async () => {
    const sock = REMOTE.socket, real = sock.send.bind(sock), got = [], hint = () => (q('#hint') || {}).textContent || '';
    sock.send = text => { const m = JSON.parse(text); if (m.type !== 'command' || m.args[0] !== 'trial') return real(text); got.push(m); };
    const reply = async (n, r) => { remoteTake({ type: 'reply', id: got[n].id, reply: r }); await wait(5); };
    try {
      const v = REMOTE.version; let one = remoteChange(['trial', 'one'], ['playlists']);
      ok('it says which state it counts on, and when it was pressed', got.length === 1 && got[0].expect.version === v && got[0].expect.epoch === REMOTE.epoch && got[0].expect.parts.join() === 'playlists' && (REMOTE.clock === null || Number.isInteger(got[0].sent)));
      let r0 = refusals; const two = await remoteChange(['trial', 'two']);
      ok('another pressed before the answer isn’t sent, and says why', got.length === 1 && two.busy && refusals === r0 + 1 && hint() === NO_ANSWER_SAID);
      const moved = 'That changed since this page last showed it. Look again, then try.', n0 = NOTES.length; r0 = refusals;
      await reply(0, { ok: false, code: 'changed', text: moved, data: { moved: ['playlists'] } });
      ok('changed by somebody else meanwhile: the app’s own words say so, once', !(await one).ok && refusals === r0 + 1 && hint() === moved && NOTES.length === n0);
      const asked = 'Delete the choir’s list? 3 people use it.', ask = { ok: false, text: asked, data: { ask: { question: asked, yes: 'Delete It', token: 'tok7' } } }; r0 = refusals;
      one = remoteChange(['trial', 'three'], ['playlists']); const v3 = got[1].expect.version; await reply(1, ask);
      ok('the app’s question is this page’s sheet, with the app’s own yes, and not a refusal', !!state.sheet && q('#sheet .ui-sh b').textContent === 'Delete the choir’s list?' && /3 people use it/.test(q('#sheet .ui-sb').textContent) && q('#sheet .btn.primary').textContent === 'Delete It' && refusals === r0);
      REMOTE.version++; click(q('#sheet .btn.primary')); await wait(5);
      ok('the yes sends the same again with the app’s token, counting on the same state as the question', got.length === 3 && got[2].args.join(' ') === 'trial three' && got[2].ask === 'tok7' && got[2].expect.version === v3 && !state.sheet);
      await reply(2, { ok: true, text: 'Deleted the choir’s list.' }); ok('and its answer is the change’s', (await one).ok && NOTES.length === n0);
      one = remoteChange(['trial', 'four']); await reply(3, ask); closeSheet(); const no = await one;
      ok('a question closed or cancelled sends nothing more', no.no === true && got.length === 4 && !got[3].expect);
      one = remoteChangeSaid(['trial', 'five']); await reply(4, { ok: true, text: 'Added River to Friday.' }); await one;
      ok('what can’t be seen here is told in the notices, in the app’s words, once it is done', NOTES.length === n0 + 1 && NOTES[0].text === 'Added River to Friday.');
      one = remoteChange(['trial', 'six']); const v6 = got.length; await reply(5, { ok: true, text: '', warnings: [{ text: 'Not saved over its file.' }] }); await one;
      ok('a change that went through with something to see to says it', v6 === 6 && hint() === 'Not saved over its file.');
      NOTES.shift(); renderNote();
    } finally { delete sock.send; if (state.sheet) closeSheet(); }
  });
  await run('The playlists', async () => {
    const was = { playlist: REMOTE.parts.playlist, playlists: REMOTE.parts.playlists, bin: REMOTE.parts.bin, live: REMOTE.parts.live }, P = was.playlist, uid = n => P.items[n - 1].uid, key = n => 'ru' + uid(n), rev = '00aa00aa00aa00aa';
    const change = parts => remoteTake({ type: 'change', version: REMOTE.version + 1, parts }), sock = REMOTE.socket, real = sock.send.bind(sock), got = [], hint = () => (q('#hint') || {}).textContent || '';
    const pls = more => [...was.playlists.map(p => ({ ...p, order_rev: rev })), { front: false, items: 2, name: 'Friday to Sunday, at 7', number: 3, rev: 'f1', order_rev: rev }, ...(more || [])];
    let undo = () => {}, answer = null;      // what the app says next; without one, that it is done, after sending what it changed
    sock.send = text => { const m = JSON.parse(text); if (m.type !== 'command' || m.args[0] !== 'playlist' || m.args.length < 3 || m.args[1] === 'open') return real(text); got.push(m); if (answer !== 'wait') remoteTake({ type: 'reply', id: m.id, reply: answer || { ok: true, text: `Done: ${m.args.join(' ')}` } }); };
    const line = (items, name) => items.find(i => i && i.t && i.t.startsWith(name)), sent = async f => { const i = got.length; f(); await wait(20); return got.slice(i); }, words = ms => ms.map(m => m.args.join(' ')).join(' | '), counts = m => m.expect ? m.expect.parts.join() : '';
    const button = name => all('#sheet button').find(b => b.textContent.trim() === name), type = v => { $('askVal').value = v; click(button('OK')); }, on = () => JSON.stringify([state.live, state.on && state.on.title, state.mediaOn]);
    const made = () => JSON.stringify(DOC.playlists.map(p => [p.name, p.items.map(i => i.id)])), other = () => DOC.playlists.find(p => p.name === 'Friday to Sunday, at 7'), n0 = NOTES.length;
    try {
      change({ playlists: pls() }); await until(() => !!REMOTE.library || (remoteFetchSongs(), false)); const page0 = made(), shown = on(); let s;
      // moving: a place counted in the playlist as this page shows it
      s = await sent(() => line(M.item([key(3)]), 'Move Up').f()); ok('Move Up sends the item, by its own id, to the place before', words(s) === `playlist move ${uid(3)} to 2` && counts(s[0]) === 'playlist');
      s = await sent(() => line(M.item([key(3)]), 'Move Down').f()); ok('Move Down to the one after', words(s) === `playlist move ${uid(3)} to 4`);
      { const menu = M.item([key(3)]), now = L => change({ playlist: { ...P, rev: 'e6', items: L.map((i, k) => ({ ...i, item: k + 1 })) } }), I = P.items;      // changed at the computer while the menu is open
        now([I[2], I[0], I[1], ...I.slice(3)].reverse()); s = await sent(() => line(menu, 'Move Up').f()); ok('Move Up is one up from where the item is when it is pressed, not from where it was as the menu opened', words(s) === `playlist move ${uid(3)} to 5`);
        const r0 = refusals; now([I[2], I[0], I[1], ...I.slice(3)]); s = await sent(() => line(menu, 'Move Up').f()); now(I.filter(i => i !== I[2])); s.push(...await sent(() => line(menu, 'Move Down').f())); ok('at the top by then, or gone, it stays and that is said', !s.length && refusals === r0 + 2 && /changed since/.test(hint())); change({ playlist: P }); }
      ok('the first goes no higher and the last no lower', line(M.item([key(1)]), 'Move Up').dim && line(M.item([key(6)]), 'Move Down').dim);
      state.itemPick = [key(2), key(3)]; s = await sent(() => line(M.item([key(2)]), 'Move 2 Down').f()); ok('two picked move together', words(s) === `playlist move #${uid(2)} #${uid(3)} to 3`);
      state.itemPick = [key(2), key(5)]; ok('two with others between them aren’t pushed together by one press', !line(M.item([key(2)]), 'Move 2')); state.itemPick = [];
      // dragging
      const list = state.src.id, drop = (from, to, after) => listDrop({ what: 'moveItem', to, after }, { args: [from], list });
      s = await sent(() => drop(key(2), key(5), true)); ok('an item dragged down lands where the line showed', words(s) === `playlist move ${uid(2)} to 5`);
      s = await sent(() => drop(key(5), key(2), false)); ok('and up', words(s) === `playlist move ${uid(5)} to 2`);
      s = await sent(() => listDrop({ what: 'mediaAfterItem', to: key(2) }, { args: [DOC.media[0].id], list })); ok('a picture dropped on an item goes in after it', words(s) === `playlist media ${REMOTE.mediaById ? DOC.media[0].id : DOC.media[0].num} at 3` && counts(s[0]) === 'playlist');
      { const row = q(`#left [data-drag="item:${key(5)}"]`), tile = q(`#slides [data-drag="slide:${HK()},1"]`), from = el => ({ ...dragOf(el), el }); if (row && tile) {
        dragging = from(q(`#left [data-drag="item:${key(2)}"]`)); const a = dropFor(row, { clientY: 0 }); dragging = from(q(`#slides [data-drag="slide:${HK()},0"]`)); const b = dropFor(tile, {}); dragging = null;
        ok('an item can be dropped among the items, and a slide nowhere: its order isn’t changed from here', !!a && a.what === 'moveItem' && b === null); } }
      // the playlist changes at the computer during a drag: by the page's own drag and drop, as a hand does it
      { const drag = async (from, onto, meanwhile) => { render(); const a = q(from), b = q(onto), r = b.getBoundingClientRect(), ev = (type, el, o) => el.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: r.left + 4, clientY: r.bottom - 1, ...o }));
          const i = got.length, r0 = refusals; ev('dragstart', a); const held = !!dragging; if (meanwhile) change(meanwhile); ev('dragover', b); ev('drop', b); ev('dragend', a); await wait(30); const out = { held, sent: got.slice(i), refused: refusals - r0, why: hint() }; change({ playlists: pls(), playlist: P }); await wait(30); return out; };
        const row = n => `#left [data-drag="item:${key(n)}"]`, clip = `[data-drag="media:${DOC.media[0].id}"]`, no = r => r.held && !r.sent.length && r.refused === 1 && /changed since/.test(r.why), without = n => ({ playlist: { ...P, rev: 'e5', items: P.items.filter(i => i.uid !== uid(n)).map((i, k) => ({ ...i, item: k + 1 })) } });
        const other = { playlists: pls().map(p => ({ ...p, front: p.number === 3 })), playlist: { ...P, name: 'Friday to Sunday, at 7', rev: 'f1', items: P.items.slice(0, 2) } };
        if (!phApp()) { let r = await drag(row(2), row(5)); ok('nothing changed meanwhile: the drop sends its move', r.held && words(r.sent) === `playlist move ${uid(2)} to 5` && !r.refused);
          ok('the item it is dropped on was taken out meanwhile: nothing is sent, and it says so', no(await drag(row(2), row(5), without(5))));
          ok('nor when the dragged one was', no(await drag(row(2), row(5), without(2))));
          ok('nor when another playlist is in front', no(await drag(row(1), row(2), other)));
          r = await drag(clip, row(2)); ok('a picture dragged from the bin goes in after the item', r.held && words(r.sent) === `playlist media ${REMOTE.mediaById ? DOC.media[0].id : DOC.media[0].num} at 3`);
          ok('not when the item has gone', no(await drag(clip, row(2), without(2)))); ok('and never into another playlist put in front meanwhile', no(await drag(clip, row(2), other))); ok('nor onto a placeholder that has gone', no(await drag(clip, row(6), without(6)))); }
        for (const what of ['findToItem', 'findInSlot']) { const r0 = refusals; await wait(20); s = await sent(() => listDrop({ what, to: 'ruGone' }, { args: ['song', HARB().song], list })); ok(`a found song dropped where nothing is any more goes nowhere (${what})`, !s.length && refusals === r0 + 1 && /changed since/.test(hint())); } }
      // adding, right after the open item
      state.openItem = key(2); ok('Add to Playlist offers what the app takes from here', M.addItem().filter(i => i.t).map(i => i.t).filter(x => x !== 'A media playlist').join('|') === 'A song…|A header…|A placeholder…|A picture or video');
      line(M.addItem(), 'A song').f(); await until(() => !!state.sheet); ok('a song is picked from the whole library', all('#pickList .rowbtn').length === REMOTE.library.songs.length && REMOTE.library.songs.length > 1 && !/0 slides/.test(q('#sheet').textContent));
      { const f = q('#sheet .search'); f.value = 'harb'; f.dispatchEvent(new Event('input', { bubbles: true })); ok('a song that is in the playlist says so', /In this playlist/.test(q('#pickList').textContent)); ok('narrowed by what is typed', all('#pickList .rowbtn').length === 1 && /Harbour Lights/.test(q('#pickList').textContent)); }
      s = await sent(() => click(q('#pickList .rowbtn'))); ok('and goes in right after the open item', words(s) === `playlist add ${P.items[1].id} at 3` && counts(s[0]) === 'playlist' && !state.sheet);
      // the library changes at the computer while a song is being chosen, or while the new playlist it goes into is named
      { const lib = REMOTE.parts.library, newer = async r => { change({ library: { ...lib, rev: r } }); await wait(20); await until(() => !REMOTE.waiting.size); }; line(M.addItem(), 'A song').f(); await until(() => !!state.sheet); const old = all('#pickList .rowbtn')[0].dataset.a; await newer('ab01ab01ab01ab01');
        s = await sent(() => A.pickSongRow([old.split(':')[1]])); ok('a song chosen as the library changed is still that song', words(s) === `playlist add ${REMOTE.library.songs[0].id} at 3`);
        const id = libKey(REMOTE.library.songs[0].id); line(line(M.song([id]), 'Add to Playlist').sub, 'New Playlist').f(); await newer('ab02ab02ab02ab02'); s = await sent(() => type('Easter')); ok('and one waiting for its new playlist’s name', words(s) === `playlist new Easter | playlist add ${REMOTE.library.songs[0].id} to Easter`);
        line(line(M.song([HARB().song, frontPl().id, HK()]), 'Add to Playlist').sub, 'New Playlist').f(); await newer('ab03ab03ab03ab03'); s = await sent(() => type('Easter')); ok('or one from the playlist itself', words(s) === `playlist new Easter | playlist add ${P.items[1].id} to Easter`);
        s = await sent(() => addItem({ kind: 'song', song: 'sgaaaaaaaa-0000-4000-8000-00000000dead' + 'rx' })); ok('one that has left the library is said to have changed, not to be done at the computer', !s.length && /changed since/.test(hint())); if (state.sheet) closeSheet(); change({ library: lib }); state.openItem = key(2); }
      line(M.addItem(), 'A header').f(); s = await sent(() => type('Offering, at 5')); ok('a header is one name, whatever is in it', s.length === 1 && s[0].args.length === 5 && s[0].args[2] === 'Offering, at 5' && words(s) === 'playlist header Offering, at 5 at 3' && !state.sheet);
      line(M.addItem(), 'A placeholder').f(); s = await sent(() => type('Sermon')); ok('a placeholder', words(s) === 'playlist placeholder Sermon at 3');
      s = await sent(() => line(line(M.addItem(), 'A picture or video').sub, DOC.media[0].name).f()); ok('a picture', words(s) === `playlist media ${REMOTE.mediaById ? DOC.media[0].id : DOC.media[0].num} at 3`);
      s = await sent(() => line(M.media([DOC.media[0].id]), 'Add to Playlist').f()); ok('and the same from the picture’s own menu', words(s) === `playlist media ${REMOTE.mediaById ? DOC.media[0].id : DOC.media[0].num} at 3`);
      line(M.addItem(), 'A header').f(); change({ playlists: pls().map(p => ({ ...p, front: p.number === 3 })), playlist: { ...P, name: 'Friday to Sunday, at 7', items: [], rev: 'f1' } });
      s = await sent(() => type('Late')); ok('another playlist put in front meanwhile: it still goes into the one it was meant for', words(s) === 'playlist header Late in Sunday Morning' && counts(s[0]) === 'playlists');
      change({ playlists: pls(), playlist: P }); state.openItem = key(2);
      // a placeholder
      A.fillSlot([key(6)]); await until(() => !!state.sheet); s = await sent(() => click(all('#pickList .rowbtn').find(b => /Morning Hills/.test(b.textContent)))); ok('a placeholder is filled by its own id', words(s) === `playlist fill ${uid(6)} with ${P.items[2].id}` && counts(s[0]) === 'playlist');
      s = await sent(() => listDrop({ what: 'mediaInSlot', id: key(6) }, { args: [DOC.media[0].id], list })); ok('with a picture too', words(s) === `playlist fill ${uid(6)} with media ${REMOTE.mediaById ? DOC.media[0].id : DOC.media[0].num}`);
      // taking out asks, since this page has no Undo
      s = await sent(() => line(M.item([key(3)]), 'Remove from Playlist').f()); ok('Remove asks first, naming the item, and says where it can be put back', !s.length && !!state.sheet && /Morning Hills/.test(q('#sheet').textContent) && /Undo at the computer/.test(q('#sheet').textContent));
      s = await sent(() => click(button('Cancel'))); ok('Cancel sends nothing', !s.length && !state.sheet);
      removeItems([key(3), key(4)]); s = await sent(() => click(button('Remove'))); ok('Remove takes out what was named, by each one’s id', words(s) === `playlist remove #${uid(3)} #${uid(4)}` && counts(s[0]) === 'playlist');
      { removeItems([key(3)]); const v = REMOTE.version; change({ playlists: pls().map(p => p.front ? { ...p, items: 5, rev: 'f4' } : p), playlist: { ...P, items: P.items.filter(i => i.uid !== uid(4)).map((i, n) => ({ ...i, item: n + 1 })), rev: 'f4' } }); s = await sent(() => click(button('Remove'))); ok('changed by somebody else while it was asked, it is counted on as it was, so the app refuses', s.length === 1 && s[0].expect.version === v); change({ playlists: pls(), playlist: P }); state.openItem = key(2); }
      // another playlist
      s = await sent(() => line(line(M.song([HARB().song, frontPl().id, HK()]), 'Add to Playlist').sub, 'Friday').f()); ok('a song goes into another playlist by that one’s name, as one word', s.length === 1 && s[0].args.length === 5 && words(s) === `playlist add ${P.items[1].id} to Friday to Sunday, at 7` && counts(s[0]) === 'playlists');
      ok('and the app’s word of it is in the notices', NOTES.length > n0 && /^Done: playlist add/.test(NOTES[0].text));
      // many songs at once: the app takes ten such commands a second, and says so
      { const say = sock.send; let taken = 0, no = 0; const at = [];
        sock.send = text => { const m = JSON.parse(text); if (m.type !== 'command' || m.args[1] !== 'add') return say(text); const now = Date.now(); while (at.length && now - at[0] >= 1000) at.shift(); got.push(m);
          const full = at.length >= 10; if (full) { no++; REMOTE.stepAgain = 7; } else { at.push(now); taken++; }
          remoteTake({ type: 'reply', id: m.id, reply: full ? { ok: false, code: 'rate_limited', text: 'Too many commands at once; slow down.' } : { ok: true, text: 'Added.' } }); };
        const many = Array.from({ length: 25 }, (_, n) => `many-${n + 1}`), i = got.length, r0 = refusals, to = other().id; let end = null; remoteSongsInto(() => remoteList(to), many).then(r => { end = r; });
        await until(() => !!end || taken === 25, 8000); await wait(60); const went = got.slice(i).map(m => m.args[2]);
        ok(`25 songs all go in, though the app takes ten a second (${taken} taken, ${no} sent again)`, taken === 25 && !!end && end.ok && no > 0); ok('each in its turn, the refused one again and none twice', went.filter((x, n) => x !== went[n - 1]).join() === many.join() && got.length - i === 25 + no); ok('and nothing is said of it', refusals === r0); ok('a song sent again, or the next one, is no press: a Next that waits still does', REMOTE.stepAgain === 7); REMOTE.stepAgain = 0;
        sock.send = text => { const m = JSON.parse(text); if (m.type !== 'command' || m.args[1] !== 'add') return say(text); got.push(m); remoteTake({ type: 'reply', id: m.id, reply: { ok: false, code: 'not_found', text: 'No such song.' } }); };
        s = await sent(() => { remoteSongsInto(() => remoteList(to), many); }); ok('refused for anything else, it stops there and says why', s.length === 1 && refusals === r0 + 1); sock.send = say; }
      line(line(M.song([HARB().song, frontPl().id, HK()]), 'Add to Playlist').sub, 'New Playlist').f(); s = await sent(() => type('Easter')); ok('a new playlist with the song in it', words(s) === `playlist new Easter | playlist add ${P.items[1].id} to Easter`);
      { playlistDelete(frontPl().id); ok('the open one says that another opens in its place, and where it can be put back', /another playlist opens.*Undo at the computer/.test(q('#sheet .ui-sb').textContent)); closeSheet();
        const you = REMOTE.you; REMOTE.you = { ...(you || {}), room_box: true }; playlistDelete(frontPl().id); ok('not at a Room box, where nobody is at the computer', !!state.sheet && !/Undo/.test(q('#sheet').textContent)); closeSheet(); REMOTE.you = you; }
      // new, rename, delete
      A.newPlaylist(); s = await sent(() => type('Christmas')); ok('New Playlist makes it and puts nothing in front', words(s) === 'playlist new Christmas' && !state.sheet && playlist().name === 'Sunday Morning');
      answer = { ok: false, text: 'There is already a playlist called Friday.' }; A.newPlaylist(); s = await sent(() => type('Friday')); ok('one the app refuses keeps the sheet and what was typed, with the app’s words', !!state.sheet && $('askVal').value === 'Friday' && hint() === answer.text); closeSheet(); answer = null;
      line(M.pl([other().id]), 'Rename').f(); ok('Rename opens a sheet with the name', !!state.sheet && $('askVal').value === 'Friday to Sunday, at 7'); s = await sent(() => type('Youth to Friday')); ok('and sends the old name and the new, each one word', s.length === 1 && s[0].args.length === 5 && words(s) === 'playlist rename Friday to Sunday, at 7 to Youth to Friday' && counts(s[0]) === 'playlists' && made() === page0);
      s = await sent(() => line(M.pl([other().id]), 'Delete Playlist').f()); ok('Delete Playlist asks first, by its name', !s.length && /Friday to Sunday, at 7/.test(q('#sheet .ui-sh').textContent)); s = await sent(() => click(button('Delete'))); ok('and then deletes it', words(s) === 'playlist delete Friday to Sunday, at 7' && counts(s[0]) === 'playlists');
      { line(M.pl([other().id]), 'Delete Playlist').f(); const v = REMOTE.version; change({ playlists: pls().map(p => p.number === 3 ? { ...p, items: 5, rev: 'f2' } : p) }); s = await sent(() => click(button('Delete'))); ok('added to by somebody else while it was asked, it is counted on as it was, so the app refuses', s.length === 1 && s[0].expect.version === v); change({ playlists: pls() }); }
      change({ playlists: pls([{ front: false, items: 0, name: 'Sunday morning', number: 4, rev: 'e1', order_rev: rev }]) });
      line(M.pl([DOC.playlists[3].id]), 'Delete Playlist').f(); s = await sent(() => click(button('Delete'))); ok('two of one name: the number, with the order it was read in', words(s) === `playlist delete 4 --rev ${rev}`); change({ playlists: pls() });
      // two whose names are the same to the letter (a rename at the computer allows it)
      { const twin = (number, items, order_rev = rev) => ({ front: false, items, name: 'Friday', number, rev: `t${items}`, order_rev }), rev2 = '00bb00bb00bb00bb', base = pls().slice(0, 2), two = (a, b, r) => change({ playlists: [...base.map(p => ({ ...p, order_rev: r || rev })), twin(3, a, r), twin(4, b, r)] }), ids = () => DOC.playlists.slice(2).map(p => p.id);
        two(2, 9); const [a, b] = ids(); ok('two playlists of one name are two on the page', a !== b);
        line(M.pl([b]), 'Delete Playlist').f(); const says = q('#sheet .ui-sb').textContent; s = await sent(() => click(button('Delete')));
        ok('Delete on the second deletes the second', words(s) === `playlist delete 4 --rev ${rev}`); ok('and the question said which of the two it is', /number 4 in the list; items in it: 9\./.test(says));
        line(M.pl([b]), 'Rename').f(); s = await sent(() => type('Youth')); ok('Rename renames the second', words(s) === `playlist rename 4 to Youth --rev ${rev}`);
        s = await sent(() => line(M.song([HARB().song, frontPl().id, HK()]), 'Add to Playlist').sub.filter(i => i.t && i.t.startsWith('Friday'))[1].f()); ok('and a song goes into the second, whose line has its place in the list', line(M.song([HARB().song, frontPl().id, HK()]), 'Add to Playlist').sub.filter(i => i.t && i.t.startsWith('Friday')).map(i => i.t).join() === 'Friday · 3,Friday · 4' && words(s) === `playlist add ${P.items[1].id} to 4 --rev ${rev}`);
        // the two change places while a menu is open, and while the question is
        const menu = M.pl([b]); two(9, 2, rev2); s = await sent(() => line(menu, 'Delete Playlist').f()); ok('a menu opened before the order changed deletes neither, and says so', !s.length && !state.sheet && /changed since/.test(hint()));
        s = await sent(() => { line(menu, 'Rename').f(); type('Youth'); }); ok('and what it renames is refused: the number goes with the order it was counted in', words(s) === `playlist rename 4 to Youth --rev ${rev}`); if (state.sheet) closeSheet();
        two(2, 9); line(M.pl([ids()[1]]), 'Delete Playlist').f(); two(9, 2, rev2); s = await sent(() => click(button('Delete'))); ok('nor does a question opened before it', words(s) === `playlist delete 4 --rev ${rev}` && s[0].expect.version < REMOTE.version);
        two(2, 9); const gone = ids()[1]; change({ playlists: [...base.map(p => ({ ...p, order_rev: rev2 })), twin(3, 2, rev2)] }); s = await sent(() => songsInto(gone, [HARB().song])); ok('one of the two deleted meanwhile: the other never gets its song', words(s) === `playlist add ${P.items[1].id} to 4 --rev ${rev}`);
        change({ playlists: pls() }); }
      // somebody else changed it
      const moved = 'That changed since this page last showed it. Look again, then try.'; answer = { ok: false, code: 'changed', text: moved, data: { moved: ['playlist'] } };
      s = await sent(() => line(M.item([key(3)]), 'Move Up').f()); ok('moved by somebody else meanwhile, the app’s words say so and the page stays as the app has it', hint() === moved && made() === page0); answer = null;
      ok('nothing here changed the page’s copy, or what the congregation sees', made() === page0 && on() === shown);
      // who may
      asRole('room', () => { ok('a phone in a room may rename a playlist, and isn’t offered to delete it', pageRole() === 'room' && !line(M.pl([other().id]), 'Delete') && !!line(M.pl([other().id]), 'Rename')); });
      { const you = REMOTE.you, has = box => { REMOTE.you = { ...(you || {}), room_box: box }; try { return asRole('room', () => !!line(M.media([DOC.media[0].id]), 'Delete')); } finally { REMOTE.you = you; } };
        ok('it is offered to delete a picture at a Room box, where the app takes that from it, and not at an ordinary computer', has(true) && !has(false) && !!line(M.media([DOC.media[0].id]), 'Delete')); }
      asRole('buttons', () => { ok('a page of buttons has no playlist menus', pageRole() === 'buttons' && !['pl', 'item', 'song', 'addItem'].some(remoteHasMenu)); });
      s = await sent(async () => { const back = { ...REMOTE.you }; asRole('buttons', () => { moveItems([key(3)], 1); fillItem(key(6), { song: HARB().song }); playlistDelete(other().id); removeItems([key(3)]); }); REMOTE.you = back; }); ok('and sends none of it', !s.length && !state.sheet);
      // the connection goes while the app has a change and hasn't answered
      { answer = 'wait'; A.newPlaylist(); s = await sent(() => type('Harvest')); ok('while the app hasn’t answered, the sheet stays', words(s) === 'playlist new Harvest' && !!state.sheet && REMOTE.changing === true); const i = REMOTE.sent.length; sock.close(1006); await wait(20);
        ok('lost before the answer: the sheet stays with what was typed, nothing says it was made, and why is said', !!state.sheet && $('askVal').value === 'Harvest' && /Not connected/.test(hint()) && !REMOTE.changing && !NOTES.some(x => /Harvest/.test(x.text)));
        await until(() => REMOTE.status === 'on' && !!REMOTE.socket, 4000); await wait(60); ok('connected again, it isn’t sent a second time by itself, and a change can be made', !REMOTE.sent.slice(i).some(a => /playlist new/.test(a.join(' '))) && !REMOTE.changing); closeSheet(); answer = null;
        const again = REMOTE.socket, send = again.send.bind(again); again.send = text => { const m = JSON.parse(text); if (m.type !== 'command' || m.args[0] !== 'playlist' || m.args.length < 3 || m.args[1] === 'open') return send(text); got.push(m); remoteTake({ type: 'reply', id: m.id, reply: { ok: true, text: 'Done.' } }); }; undo = () => { delete again.send; }; change({ playlists: pls(), playlist: P }); state.openItem = key(2);
        s = await sent(() => line(M.item([key(3)]), 'Move Up').f()); ok('and the next one goes', words(s) === `playlist move ${uid(3)} to 2`); }
      if (phApp()) { click('phTab:playlist'); await wait(80); await until(() => !!q('.ph-svc [data-a="phEdit"]')); const k = q('.ph-svc [data-a="phEdit"]'); ok('the phone has Reorder or Remove', !!k && k.getClientRects().length > 0); click(k); await wait(30);
        ok('its rows are the playlist’s items, with no Undo it can’t keep', all('#phEdit .ph-ed-row').length === 6 && !q('#phEdit [data-a="phEditUndo"]'));
        ok('its keys are named, each on its row and none cut off', all('#phEdit .ph-ed-row').every(r => { const b = [...r.querySelectorAll('button')], box = r.getBoundingClientRect(); return b.map(x => x.textContent.replace(/[^A-Za-z]/g, '')).join() === 'Up,Down,Remove' && b.every(x => x.scrollWidth <= x.clientWidth && x.getBoundingClientRect().right <= box.right && x.getBoundingClientRect().height >= 44); }));
        for (const l of ['es', 'ru', 'uk', 'de']) { await UI.set(l); await wait(40); await until(() => all('#phEdit .ph-ed-row').length > 1); const b = all('#phEdit .ph-ed-row')[1].querySelectorAll('button'); ok(`and in ${l}`, ![...b].some(x => /Up|Down|Remove/.test(x.textContent) || x.scrollWidth > x.clientWidth)); } await UI.set('en'); await wait(30);
        // (The list is drawn anew with each change, and its panel comes back before the browser paints: a busy computer does that late.)
        const panel = () => until(() => !!q('#phEdit [data-a="phEdit"]')); await panel();
        // what a phone's page has for the playlists is this list and nothing more: the notes of a version say no more than that
        { const shown = s => all(s).filter(e => e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden').length; click('#phEdit [data-a="phEdit"]'); await wait(30); const srcMenu = state.srcMenu; state.srcMenu = true; render(); await wait(30);
          ok('no ⋯, no New and no Add to playlist at a phone’s width', !shown('#left .sh-dots') && !shown('#left .sh-rowmore') && !shown('#left [data-a="newPlaylist"]') && !shown('#left [data-a="newSong"]') && !shown('#left .sh-add')); state.srcMenu = srcMenu; render(); await until(() => !!q('.ph-svc [data-a="phEdit"]')); click(q('.ph-svc [data-a="phEdit"]')); await wait(30); }
        s = await sent(() => click(`phMove:${key(3)},-1`)); ok('Up moves an item up', words(s) === `playlist move ${uid(3)} to 2` && !q('#phEdit [data-a="phEditUndo"]'));
        s = await sent(() => click(`phRemove:${key(3)}`)); ok('Remove asks', !s.length && !!state.sheet); s = await sent(() => click(button('Remove'))); ok('and takes it out', words(s) === `playlist remove ${uid(3)}`);
        change({ playlist: { ...P, items: P.items.filter(i => i.uid !== uid(3)).map((i, n) => ({ ...i, item: n + 1 })), rev: 'f3' } }); await wait(80); await until(() => all('#phEdit .ph-ed-row').length === 5); ok('and the page follows the app', all('#phEdit .ph-ed-row').length === 5);
        change({ playlist: P }); await wait(60); await panel(); click('#phEdit [data-a="phEdit"]'); click(phHome); await wait(30); }
      else { { const srcMenu = state.srcMenu; state.srcMenu = true; render(); const k = q('#left [data-a="newPlaylist"] .ph-word'); ok('New Playlist’s key has its word beside the plus', !!k && k.textContent === 'New' && k.getClientRects().length > 0 && k.getBoundingClientRect().right <= k.closest('button').getBoundingClientRect().right); state.srcMenu = srcMenu; render(); }
        ok('the computer’s page has New Playlist and each playlist’s ⋯', !!q('#left [data-a="newPlaylist"]') && all('#left .sh-dots[data-a^="menu:pl,"]').length === DOC.playlists.length);
        state.itemPick = [key(4)]; document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Delete', bubbles: true, cancelable: true })); ok('the Delete key asks too', !!state.sheet && /John 3:16/.test(q('#sheet').textContent)); closeSheet(); state.itemPick = []; }
    } finally { delete sock.send; undo(); dragging = null; if (state.sheet) closeSheet(); NOTES.splice(0, NOTES.length - n0); renderNote(); change(was); state.openItem = HK(); render(); await wait(60); }
  });
  // What a Room box takes from its phone (you.room_box), and an ordinary computer doesn't. The app is played by hand.
  await run('At a Room box', async () => {
    const you = REMOTE.you, sock = REMOTE.socket, real = sock.send.bind(sock), got = [], hint = () => (q('#hint') || {}).textContent || '', src0 = state.src, open0 = state.openItem, libs0 = DOC.libraries, song = byId(DOC.songs, HARB().song), id = song.appId;
    const mine = a => ['themes', 'video level', 'song', 'audio playlist', 'audio playlists', 'library add'].some(x => a.join(' ').startsWith(x)) , said = {};      // a command's start → the answer; a function is asked each time
    sock.send = text => { const m = JSON.parse(text); if (m.type !== 'command' || !mine(m.args) || m.args[0] === 'songs') return real(text); got.push(m); const line = m.args.join(' '), k = Object.keys(said).filter(x => line.startsWith(x)).sort((a, b) => b.length - a.length)[0];
      const r = k ? said[k] : { ok: true, text: `Done: ${line}` }; if (r) setTimeout(() => remoteTake({ type: 'reply', id: m.id, reply: r }), 1); };
    const since = async (f, ms = 60) => { const i = got.length; await f(); await wait(ms); return got.slice(i).map(m => m.args.join(' ')); }, box = (on, more) => { REMOTE.you = { ...(you || {}), room_box: on, ...more }; render(); };
    const A1 = 'aaaaaaaa-0000-4000-8000-0000000000a1', A2 = 'aaaaaaaa-0000-4000-8000-0000000000a2', NEW = 'aaaaaaaa-0000-4000-8000-0000000000a3', button = name => all('#sheet button').find(b => b.textContent.trim() === name), n0 = NOTES.length;
    said['themes'] = { ok: true, text: '', data: { themes: [{ id: A1, name: 'Evening' }, { id: A2, name: 'Morning' }] } };
    said[`song info ${id}`] = null; const info = { ok: true, text: '', data: { theme: 'Morning', transition: { kind: 'Dissolve', seconds: .7 }, loops: false } };
    try {
      // an ordinary computer
      box(false); const lv = DOC.settings.sound.video.level; let r0 = refusals, s = await since(() => A.newSong([])); ok('at an ordinary computer, New says it is done there and asks for nothing', !s.length && !state.sheet && refusals === r0 + 1 && hint() === REASON.edit);
      r0 = refusals; s = await since(() => A.audioNew([])); ok('and so does a new audio playlist', !s.length && !state.sheet && refusals === r0 + 1);
      r0 = refusals; s = await since(() => TYPED.soundLevel('40', null), 400); ok('and the level videos play at, whose slider goes back', !s.length && refusals === r0 + 1 && /at the computer/.test(hint()) && DOC.settings.sound.video.level === lv);
      { const src1 = state.src; state.srcMenu = true; state.src = { type: 'lib', id: 'all' }; const has = k => !!q(`#left [data-a="${k}"]`), look = () => { render(); return [has('newSong'), has('newLibrary'), has('importFolder'), has('freeSongbooks')].join(); };
        ok('there, no key offers a new presentation, a new library, a folder or a songbook', look() === 'false,false,false,false'); box(true); ok('at a box New is there', look() === 'true,false,false,false'); state.openSong = null; const o = asRole('buttons', look); ok('and for a page of buttons it isn’t', o === 'false,false,false,false'); box(false); state.srcMenu = false; state.src = src1; render(); }
      ok('a song’s menu there has no theme, transition or loop', !M.song([song.id]).some(i => ['Theme', 'Transition', 'Loop to First Slide'].includes(i.t)));
      // a box
      said['video level'] = { ok: true, text: '', data: { level: 65 } }; box(true); s = await since(() => remoteLevel()); ok('at a box the level is read', s.join() === 'video level' && DOC.settings.sound.video.level === 65);
      s = await since(() => { for (const v of ['60', '50', '40']) TYPED.soundLevel(v, null); }, 500); ok('the slider sends where it stops, once', s.length === 1 && /^video level 40$/.test(s[0]));
      said['video level 90'] = { ok: false, text: 'The level is kept by the mixer.' }; r0 = refusals; s = await since(() => TYPED.soundLevel('90', null), 500); ok('refused, it goes back and says why', s[0] === 'video level 90' && refusals === r0 + 1 && hint() === 'The level is kept by the mixer.' && DOC.settings.sound.video.level === 65 && s[1] === 'video level');
      // (a phone's page has no headings over its lists, so no key there)
      { const tab = document.body.dataset.ph, was = state.tab; if (phApp()) click('phTab:live'); await wait(60); click('tab:Audio'); await wait(60); const seen = () => { const k = q('[data-a="audioNew"]'); return !!k && k.getClientRects().length > 0; };
        ok('at a box a new audio playlist’s key is there on a tablet or computer, and not at a phone’s width', seen() === !phApp()); box(false); await wait(60); ok('and not at an ordinary computer', !seen()); box(true); click(`tab:${was}`); if (phApp() && tab) click(`phTab:${tab}`); await wait(60); }
      // a song's look
      let items; s = await since(() => { items = M.song([song.id]); }); const ln = name => items.find(i => i.t === name); ok('a song’s theme, transition and loop wait, grey, until the app says how they are', s.join() === `song info ${id}` && ['Theme', 'Transition', 'Loop to First Slide'].every(x => ln(x) && ln(x).dim));
      said[`song info ${id}`] = info; await since(() => { items = M.song([song.id]); }); ok('and are then ticked as the app has them', !ln('Theme').dim && ln('Theme').sub.map(i => i.t + (i.on ? '*' : '')).join() === 'The songs theme,Evening,Morning*' && ln('Transition').sub.filter(i => i.on).map(i => i.t).join() === 'Dissolve' && !ln('Loop to First Slide').on);
      s = await since(() => ln('Theme').sub[1].f()); ok('a theme goes by its id', s.join() === `song theme ${id} ${A1}`); s = await since(() => ln('Theme').sub[0].f()); ok('the songs’ theme is main', s.join() === `song theme ${id} main`);
      s = await since(() => ln('Transition').sub.find(i => i.t === 'Fade Black').f()); ok('another transition keeps the seconds', s.join() === `song transition ${id} fade black 0.7`); s = await since(() => ln('Transition').sub[0].f()); ok('and the usual one clears it', s.join() === `song transition ${id} none`);
      s = await since(() => ln('Loop to First Slide').f()); ok('the loop goes on', s.join() === `song loop ${id} on`); said[`song info ${id}`] = { ...info, data: { ...info.data, loops: true, theme: 'Main' } }; await since(() => { items = M.song([song.id]); }); s = await since(() => ln('Loop to First Slide').f()); ok('and off, when it is on', ln('Loop to First Slide').on && s.join() === `song loop ${id} off` && ln('Theme').sub[0].on);
      // a new song
      state.src = { type: 'pl', id: frontPl().id }; state.openItem = HK(); render(); const place = playlist().items.findIndex(i => i.id === HK()) + 2, name = playlist().name;
      await since(() => A.newSong([])); ok('New Song opens with the app’s themes', !!state.sheet && [...q('#sheet .np-theme').options].map(o => o.textContent).join() === 'Main Theme,Evening,Morning');
      const fill = (title, words) => { $('npName').value = title; $('npWords').value = words; $('npWords').dispatchEvent(new Event('input', { bubbles: true })); $('npAuthor').value = 'A. Writer'; $('npCcli').value = '1234'; };
      fill('New Dawn', '[Verse 1]\nThe dawn, at 5'); said['song new'] = { ok: false, text: 'There is no room on the disk.' }; r0 = refusals; s = await since(() => click(button('Create')));
      ok('refused, the sheet stays with what was typed', s.join() === `song new New Dawn --words [Verse 1]\nThe dawn, at 5 --playlist ${name} at ${place}` && !!state.sheet && $('npWords').value.includes('The dawn') && hint() === 'There is no room on the disk.' && !button('Create').disabled);
      said['song new'] = { ok: true, text: 'Made New Dawn.', data: { id: NEW } }; s = await since(() => click(button('Create'))); ok('made, it goes in right after the open item, and its author and number follow', !state.sheet && s[1] === `song info ${NEW} author=A. Writer ccli=1234` && s.length === 2);
      // another playlist put in front at the computer while the sheet is open
      { const parts = { playlist: REMOTE.parts.playlist, playlists: REMOTE.parts.playlists }, change = p => remoteTake({ type: 'change', version: REMOTE.version + 1, parts: p }), open = state.openItem; await since(() => A.newSong([])); change({ playlists: [...parts.playlists.map(p => ({ ...p, front: false, items: 3 })), { front: true, items: 0, name: 'Friday', number: 9, rev: 'f1' }], playlist: { ...parts.playlist, name: 'Friday', items: [], rev: 'f1' } }); click('npStart:blank'); $('npName').value = 'Notices';
        s = await since(() => click(button('Create'))); ok('made after another playlist was put in front, it goes into the one it was started in', playlist().name === 'Friday' && s[0] === `song new Notices --blank --playlist ${name}`); change(parts); state.openItem = open; }
      DOC.libraries = [...DOC.libraries, { id: 'lbHymns', name: 'Hymns', songs: [] }]; state.src = { type: 'lib', id: 'lbHymns' };
      await since(() => A.newSong([])); const sheetSays = () => [q('#sheet .ui-sh b').textContent, $('npName').value].join(); ok('it is called New Song, and so is what it makes', sheetSays() === 'New Song,New Song'); click('npStart:blank'); ok('blank slides make it New Slides, the name offered too', sheetSays() === 'New Slides,New Slides'); $('npName').value = 'Hymn'; click('npStart:words'); ok('a name typed stays', sheetSays() === 'New Song,Hymn'); click('npStart:blank'); $('npName').value = 'Notices'; s = await since(() => click(button('Create'))); ok('from a library’s list, blank slides are made and join that library', s.join(' | ') === `song new Notices --blank | library add ${NEW} to Hymns`);
      state.src = src0; DOC.libraries = libs0;
      // a new audio playlist
      said['audio playlists'] = { ok: true, text: '', data: ['Playlist (3 tracks)', 'Before the service (1 tracks)'] }; await since(() => A.audioNew([])); ok('a new audio playlist offers a name that is free', !!state.sheet && $('askVal').value === 'Playlist 2');
      s = await since(() => click(button('OK'))); ok('and is made by it', s.join() === 'audio playlist new Playlist 2');
      // buttons only
r0 = refusals; s = await since(() => asRole('buttons', () => { const is = pageRole() === 'buttons'; A.newSong([]); A.audioNew([]); TYPED.soundLevel('30', null); remoteLevel(); remoteChange(['song', 'loop', id, 'on']); ok('a page of buttons is one here', is); }), 500); ok('and gets none of it', !s.length && refusals === r0 + 4 && !state.sheet);
    } finally { delete sock.send; REMOTE.you = you; DOC.libraries = libs0; if (state.sheet) closeSheet(); state.src = src0; state.openItem = open0; NOTES.splice(0, NOTES.length - n0); renderNote(); render(); }
  });
  await run('New words are in the app’s languages', async () => {
    const box = REMOTE.you, themes = REMOTE.themes; REMOTE.you = { ...(box || {}), room_box: true }; REMOTE.themes = []; const el = document.createElement('button'); el.className = 'sh-add'; const plain = document.createElement('button'); document.body.append(el, plain);
    const seen = () => { const out = []; const w = document.createTreeWalker($('sheet'), NodeFilter.SHOW_TEXT); for (let n = w.nextNode(); n; n = w.nextNode()) if (n.nodeValue.trim() && !n.parentElement.closest('textarea, .rm-content')) out.push(n.nodeValue.trim()); for (const e of all('#sheet [title]')) out.push(e.title); for (const e of all('#sheet input[placeholder]')) out.push(e.placeholder); return out; };
    const sheets = { new: () => A.newPlaylist(), rename: () => renameAt('', 'Friday', () => false, 'Rename playlist', 'Name', APP_KEEPS), header: () => ask('New header', 'Name', '', () => false, APP_KEEPS), place: () => ask('New placeholder', 'What it keeps a place for', '', () => false, APP_KEEPS), song: () => remoteWrapped.newSong() };
    const remoteWrapped = { newSong: () => { state.sheet = null; openNewSong(); } }, openNewSong = () => { const sock = REMOTE.socket, real = sock.send.bind(sock); sock.send = text => { const m = JSON.parse(text); if (m.args && m.args[0] === 'themes') return remoteTake({ type: 'reply', id: m.id, reply: { ok: true, text: '', data: { themes: [] } } }); real(text); }; A.newSong([]); setTimeout(() => { delete sock.send; }, 20); };
    try { for (const [name, open] of Object.entries(sheets)) { open(); await wait(40); const en = seen(); for (const l of ['es', 'ru', 'uk', 'de']) { await UI.set(l); await wait(40); const now = seen(), same = en.filter((w, i) => now[i] === w && !/^(OK|Name|Text)$/.test(w)); ok(`in ${l}, the ${name} sheet has no English left${same.length ? ': ' + same.join(' | ') : ''}`, en.length > 2 && !same.length); } await UI.set('en'); await wait(20); closeSheet(); }
      { const said = ['That changed since this page last showed it. Look again, then try.', 'Undo at the computer puts this back.', 'Another playlist has the same name. This one is number 4 in the list; items in it: 9.', 'The usual look', 'Show the screens in', 'Keep It Until Switched Back', 'Pick a song on the left to see its slides.', 'In this playlist'], e = document.createElement('p'); document.body.append(e);
        for (const l of ['es', 'ru', 'uk', 'de']) { const left = []; for (const w of said) { await UI.set('en'); e.textContent = w; await UI.set(l); await wait(20); if (e.textContent === w || (/number 4/.test(w) && !/4.*9/.test(e.textContent))) left.push(w); } ok(`in ${l}, what the page says of a change isn’t English${left.length ? ': ' + left.join(' | ') : ''}`, !left.length); } e.remove(); }
      el.textContent = 'New'; plain.textContent = 'New'; await UI.set('de'); await wait(40); { const k = document.createElement('button'), up = document.createElement('i'); k.dataset.a = 'newPlaylist'; document.body.append(k, up); await UI.set('en'); k.textContent = 'New'; up.textContent = 'Up'; await UI.set('de'); await wait(40); ok('nor is New Playlist’s key, and a timer that counts up isn’t the phone’s Up', k.textContent === 'Neu' && up.textContent !== 'Hoch'); k.remove(); up.remove(); }
      ok('“New” over the songs isn’t “New timer”', el.textContent === 'Neu' && plain.textContent === 'Neuer Timer');
    } finally { await UI.set('en'); el.remove(); plain.remove(); if (state.sheet) closeSheet(); REMOTE.you = box; REMOTE.themes = themes; render(); await wait(30); }
  });
  await run('Disconnected', async () => {
    REMOTE.socket.close(4000); await wait(60);
    ok('disconnected at the computer, it stays so and says how to connect again', REMOTE.status === 'stopped' && !REMOTE.socket && q('#connBtn span').textContent === 'Connect');
    await wait(700); ok('and doesn’t reconnect by itself', !REMOTE.socket);
    M.link().find(i => i.t === 'Connect Again').f(); ok('Connect Again connects, resuming where it was', await until(() => REMOTE.status === 'on'));
  });
  await run('A video, a media playlist and a network source, as the app sends them', async () => {
    const vid = 'aaaaaaaa-0000-4000-8000-000000000001', ndi = 'aaaaaaaa-0000-4000-8000-000000000002', was = { bin: REMOTE.parts.bin, media: REMOTE.parts.media };
    const bin = { ...was.bin, items: [...was.bin.items, { id: vid, kind: 'video', name: 'Welcome.mp4', number: 2, fit: 'fill', loop: false }, { id: ndi, kind: 'ndi', name: 'Camera 1', number: 3, fit: 'fill' }] };
    const none = { announcements: null, media_playlist: null, showing: null, video: null };
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { bin, media: { ...none, showing: { id: vid }, video: { playing: false, position_ms: 20000, duration_ms: 120000, starts_at: 10, ends_at: 90, end_action: 'clear', loop: false, mute: false, volume: 80 } } } });
    await until(() => !!q('#vSeek'));
    ok('a video’s end action is the handle’s words', !!q('.vd-handle .vd-then') && q('.vd-handle .vd-then').textContent === 'Then clears');
    const seek = q('#vSeek'); ok('its start and end points are the groove’s hatching', !!seek && Math.abs(parseFloat(seek.style.getPropertyValue('--in')) - 10 / 120 * 100) < 0.01 && Math.abs(parseFloat(seek.style.getPropertyValue('--out')) - 75) < 0.01);
    ok('and the time left counts to the end point', !!q('#vLeft') && q('#vLeft').textContent === '-1:10');
    { const live = REMOTE.parts.live, line = async goes_on => { remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...live, live: null, live_item: null }, media: { ...none, showing: { id: vid }, video: { playing: false, position_ms: 20000, duration_ms: 120000, starts_at: 10, ends_at: 90, end_action: 'next', goes_on, loop: false, mute: false, volume: 80 } } } }); await wait(20); return q('#lvNext').textContent; };
      ok('a video set to go on at its end says so', / then the next item$/.test(await line(true)));
      ok('and with its own item open, that it is only taken off', / then clears$/.test(await line(false)));
      remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live } }); }
    let i = REMOTE.sent.length; click('video:play'); ok('Play goes to the app', sentSince(i).includes('video play'));
    if (!q('.vd-handle.open')) click('vidFold');
    { const you = REMOTE.you, tab = document.body.dataset.ph, seen = () => all('[data-i="soundLevel"]').some(e => e.getClientRects().length > 0); if (phApp()) click('phTab:' + (phNew() ? 'media' : 'slides')); REMOTE.you = { ...(you || {}), room_box: true }; render(); await until(seen, 1000); ok(`at a Room box the volume a video plays at is there, at this width (${document.body.dataset.ph}, ${JSON.stringify(typeof phFilm === 'function' && phFilm())})`, seen()); REMOTE.you = you; render(); if (phApp() && tab) click(`phTab:${tab}`); await wait(60); }
    i = REMOTE.sent.length; click('vidEnd:loop'); click('vidMark:in'); click('vidMark:out'); click('video:back10'); click('video:fwd1'); await wait(40);
    { const sent = sentSince(i); ok('the handle’s rows go to the app: the end action, the points and the jumps', ['video end loop', 'video starts-at here', 'video ends-at here', 'video seek 10', 'video seek 21'].every(x => sent.includes(x)) && !byId(DOC.media, vid).end.includes('loop')); }
    { const lvl = DOC.settings.sound.video.level, r0 = refusals, e = q('[data-i="soundLevel"]'); e.value = 5; e.dispatchEvent(new Event('input', { bubbles: true }));
      ok('the videos’ volume says it is set at the computer, and stays', DOC.settings.sound.video.level === lvl && refusals === r0 + 1); }
    click('vidFold');
    const pic = was.bin.items[0].id;
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { media: { ...none, showing: { id: pic }, media_playlist: { id: 'mp1', name: 'Loop', step: 0, since: serverNow(), advance_at: serverNow() + 65000 } } } });
    ok('a media playlist’s picture shows how long it has left', await until(() => !!q('#mediaCountdown') && /^1:0[45]$/.test(q('#mediaCountdown').textContent) && !q('#mediaCountdown').closest('.lv-line').hidden));
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { media: { ...none, showing: { id: ndi }, ndi_muted: false } } });
    ok('a network source on screen has its Sound key', await until(() => !!q('#pgCtx [data-a="video:mute"], .pg-ctx [data-a="video:mute"]')));
    i = REMOTE.sent.length; click('.pg-ctx [data-a="video:mute"]'); ok('which goes to the app as the video’s mute', sentSince(i).includes('video mute on'));
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { bin: was.bin, media: was.media } }); await wait(60);
    ok('and nothing is left of them after', !state.mediaOn && !q('#vSeek') && !q('#mediaCountdown'));
  });
  await run('AirPlay is a video input', async () => {
    const wasBin = REMOTE.parts.bin, wasInputs = REMOTE.parts.inputs, wasAsks = REMOTE.parts.notices, how = 'On the iPhone: Control Center, Screen Mirroring, Youth Hall';
    const change = parts => remoteTake({ type: 'change', version: REMOTE.version + 1, parts });
    const air = more => ({ ndi: 'none', sources: [{ id: 'in0air', source: 'AirPlay', name: 'AirPlay', computer: '', airplay: true }], airplay: { on: true, how, device: null, ...more } });
    const tile = q => document.querySelector('.clip[data-a="media:airtile"]' + (q ? ' ' + q : '')), text = () => tile().textContent;
    try {
      change({ inputs: air({ on: false }) }); let i = REMOTE.sent.length; A.addInput([]); await wait(20);
      ok('it is offered beside the others, without NDI too, and is no NDI source', all('#sheet .ndi-card').length === 1 && /AirPlay.*iPhone, iPad or Mac screen/.test(q('#sheet .ndi-card').textContent) && !NDI_SOURCES.length);
      click('inputPick:in0air'); ok('and a click adds its tile', sentSince(i).includes('media input add in0air') && !state.sheet);
      change({ bin: { ...wasBin, items: [...((wasBin || {}).items || []), { id: 'airtile', number: 92, name: 'AirPlay', kind: 'picture', poster: null, input: { id: 'in0air', name: 'AirPlay', computer: '' } }] } });
      ok('switched off, the tile says so', /AirPlay is off/.test(text()) && !tile('.ap-how') && tile().classList.contains('ndi-off'));
      change({ inputs: air({}) }); ok('on, it says how to show a screen', tile('.ap-how').textContent === how && /Waiting for a device/.test(text()));
      change({ inputs: air({ device: 'Anna’s <b>iPhone</b>' }) }); ok('and then whose screen it is, as plain text', /Anna’s <b>iPhone<\/b>/.test(text()) && !tile('b') && !tile('.ap-how') && !tile().classList.contains('ndi-off'));
      i = REMOTE.sent.length; click('media:airtile'); ok('a click shows it, like any other input', sentSince(i).some(x => /^media show /.test(x)));
      change({ notices: [{ id: 31, kind: 'ask', text: 'Anna’s iPhone wants to show its screen.', actions: [{ id: 'mirror:allow', label: 'Allow' }, { id: 'mirror:deny', label: 'Don’t Allow' }] }] });
      const asked = () => { const box = document.createElement('div'); put(box, html`${remoteAsks()[0].html || remoteAsks()[0].text}`); return box.textContent; };
      ok('at an ordinary computer a device that asks is let in there, and no button says otherwise', remoteAsks().length === 1 && !remoteAsks()[0].actions.length && /decided at the computer/.test(asked()));
      change({ inputs: air({ let_in: true }) }); ok('at a room’s own box a device that asks can be answered from here', remoteAsks().length === 1 && remoteAsks()[0].actions.map(x => x[0]).join('|') === 'Allow|Don’t Allow');
      const warns = () => /will show at once/.test(asked());
      ok('with nothing up that would show it, nothing more is said', !warns());
      change({ inputs: air({ let_in: true, at_once: true }) }); ok('with an AirPlay box on the screens it says before the tap that the picture shows at once, and its sound with it', warns() && /with its sound if the box has Sound on/.test(asked()));
      i = REMOTE.sent.length; A.remoteAnswer(['31', 'mirror:allow']); ok('and the answer goes to the app', sentSince(i).join('|') === 'notices answer 31 mirror:allow');
    } finally { change({ bin: wasBin, inputs: wasInputs || { ndi: 'looking', sources: [] }, notices: wasAsks || [] }); if (state.sheet) closeSheet(); }
  });
  // Nothing is invented (24 December): a source's tile, its card, and what is said of it while it is on screen show only what the
  // app sent. The first check is general: whatever is drawn there that moves, is lit, is a picture, or speaks of a picture, a
  // signal, a time, a format or a level is a claim, and with only names sent there may be none.
  await run('Nothing invented about a video input', async () => {
    const was = { bin: REMOTE.parts.bin, media: REMOTE.parts.media, inputs: REMOTE.parts.inputs, live: REMOTE.parts.live }, none = { announcements: null, media_playlist: null, showing: null, video: null }, tab = document.body.dataset.ph;
    const change = parts => remoteTake({ type: 'change', version: REMOTE.version + 1, parts }), NAMES = ['Chapel 1', 'Chapel 2', 'HALL-BOX'];
    const tiles = [{ id: 'nclip1', number: 81, name: 'Chapel 1', kind: 'input', poster: null, input: { id: 'nin1', name: 'Chapel 1', computer: 'HALL-BOX' } }, { id: 'nclip2', number: 82, name: 'Chapel 2', kind: 'input', poster: null, input: { id: 'nin2', name: 'Chapel 2', computer: 'HALL-BOX' } }];
    const found = n => ({ ndi: n ? 'found' : 'looking', sources: tiles.slice(0, n).map(t => ({ id: t.input.id, source: `HALL-BOX (${t.name})`, name: t.name, computer: 'HALL-BOX' })) });
    const media = more => change({ media: { ...none, showing: { id: 'nclip1', name: 'Chapel 1' }, ...more } }), tile = id => q(`.clip[data-a="media:${id}"]`);
    const places = () => [tile('nclip1'), tile('nclip2'), q('#pgFoot'), q('#phRemote'), ...all('#sheet .ndi-card')].filter(Boolean);
    const says = e => [e, ...e.querySelectorAll('*')].flatMap(x => [...[...x.childNodes].filter(c => c.nodeType === 3).map(c => c.data), ...['title', 'data-hint', 'aria-label'].map(k => x.getAttribute(k) || '')]).map(t => NAMES.reduce((t, n) => t.split(n).join(''), t).trim()).filter(Boolean);
    const CLAIM = /\b(live|pictures?|signal|sending|received|dropped|coming in|gone|loud|level|format)\b|\d:\d\d|\d+\s?%|\d+p\d*\b|\bfps\b|Hz\b|Mbit/i;
    const claims = () => [...new Set(places().flatMap(e => [
      ...says(e).filter(t => CLAIM.test(t)),
      ...[...e.querySelectorAll('.lamp.run, .ndi-b i')].filter(x => !x.closest('.vd-snd')).map(() => 'a lit lamp'),      // the Sound key's is the app's own ndi_muted
      ...[...e.querySelectorAll('.pic, .ndi-pic')].filter(x => x.querySelector('img') || getComputedStyle(x).backgroundImage !== 'none').map(() => 'a picture'),
      ...e.getAnimations({ subtree: true }).filter(x => x.animationName).map(x => 'moves: ' + x.animationName)]))];
    const nothing = (what, c = claims()) => ok(`${what}: it claims nothing${c.length ? ` (it does: ${c.join('; ')})` : ''}`, !c.length);
    const line = () => (q('#pgFoot .in-say') || {}).textContent || '', badge = () => tile('nclip1').querySelector('.ndi-b').textContent.trim(), handle = () => q('#pgFoot .vd-handle b').textContent, lit = () => !!q('#pgFoot .in-lamp.run'), big = () => q('#pgFoot .readout .big').textContent.trim();
    try {
      if (phApp()) A.phTab(['media']);
      change({ live: { ...was.live, live: null, live_item: null }, bin: { ...was.bin, by_id: true, items: [...((was.bin || {}).items || []), ...tiles] }, inputs: found(2) }); await wait(60);
      nothing('names sent, nothing of them on screen'); ok('its tile and its name are there, marked NDI', /Chapel 1/.test(tile('nclip1').textContent) && badge() === 'NDI');
      A.addInput([]); await wait(60); ok('the window that chooses one lists both by name', all('#sheet .ndi-card').length === 2 && all('#sheet .ndi-card').every((c, n) => c.textContent.includes(tiles[n].name) && /NDI/.test(c.textContent)));
      nothing('in the window that chooses one'); closeSheet();
      media({ ndi_muted: false }); await wait(60); if (!state.inOpen) A.inFold(); await wait(60);
      nothing('on screen, from an app that doesn’t send whether it has a picture'); ok('and is still named, with its Sound key', /Chapel 1/.test(q('#pgFoot').textContent) && !!q('#pgFoot .in-row .vd-snd'));
      { const drawn = () => places().map(e => e.outerHTML).join(''), one = drawn(); await wait(1300); ok('nothing in it counts by itself', drawn() === one); }
      change({ inputs: found(0) }); await wait(60); nothing('while the app still looks for sources'); change({ inputs: found(2) });
      let i = REMOTE.sent.length; click('#pgFoot .in-row .vd-snd'); ok('its Sound key is the app’s own', sentSince(i).includes('video mute on') && q('#pgFoot .in-row .vd-snd').classList.contains('act'));
      media({ ndi_muted: true }); await wait(30); ok('and goes dark when the app says so', !!q('#pgFoot .in-row .vd-snd') && !q('#pgFoot .in-row .vd-snd').classList.contains('act') && !q('#pgFoot .vd-snd .lamp.run'));

      media({ ndi_muted: false, input: { id: 'nclip1', state: 'waiting', since: null, volume: 40 } }); await wait(60);
      ok('waiting: said under the preview and on its tile, with no lamp and no time', line() === 'Waiting for a picture from Chapel 1' && badge() === 'Waiting for a picture' && !lit() && handle() === 'Waiting' && !/\d/.test(big()));
      A.inFold(); await wait(60);
      if (phNew()) phFilmDraw(); ok('and in sight, where the tap was', all('#pgFoot .in-say, #pnFilm .in-say').some(e => e.getClientRects().length > 0) && tile('nclip1').querySelector('.ndi-b').getClientRects().length > 0);
      A.inFold(); await wait(60);
      ok('its volume is the one the app sent', q('#pgFoot .in-deep #soundPct').textContent === '40%');
      media({ ndi_muted: false, input: { id: 'nclip1', state: 'none', since: null, volume: 40 } }); await wait(60);
      ok('no picture: said in both places, with no lamp and no time', line() === 'No picture from Chapel 1' && badge() === 'No picture' && !lit() && handle() === 'No picture' && !/\d/.test(big()));
      media({ ndi_muted: false, input: { id: 'nclip1', state: 'showing', since: serverNow() - 65000, volume: 40 } }); await wait(60);
      ok('showing: the line goes, the lamp is lit, and its time is the app’s', !line() && lit() && handle() === 'Live' && /^1:0[5-7]$/.test(big()) && badge() === 'NDI' && !!tile('nclip1').querySelector('.ndi-b i'));
      ok('no picture is made up for it even then', !q('.ndi-fig') && !q('.ndi-mov') && !q('.in-meter'));
      { const one = big(); ok('the time goes on', await until(() => big() !== one && /^1:0/.test(big()), 2500)); }
      { const c = says(tile('nclip2')).filter(t => CLAIM.test(t)); ok('the other tile says nothing of itself', !c.length && !tile('nclip2').querySelector('.ndi-b i')); }
      media({ ndi_muted: false, input: { id: 'nclip1', state: 'none', since: null, volume: 40 } }); await wait(60);
      ok('one that sent a picture and stopped is without one again', line() === 'No picture from Chapel 1' && !lit() && !/\d/.test(big()));
      media({ ndi_muted: false, input: { id: 'nclip2', state: 'showing', since: serverNow(), volume: 40 } }); await wait(60); nothing('told of another item only');
      // a camera at the computer, which the app never lists among its sources: named, and nothing said of it, whatever NDI does here
      const cam = kind => ({ id: 'ncam', number: 83, name: 'Chapel 1', kind: 'input', poster: null, input: { id: 'nincam', name: 'Chapel 1', computer: '', ...(kind ? { kind } : {}) } });
      for (const kind of ['device', '']) for (const inputs of [{ ndi: 'none', sources: [] }, found(1)]) {
        change({ bin: { ...was.bin, by_id: true, items: [...((was.bin || {}).items || []), cam(kind)] }, inputs, media: { ...none, showing: { id: 'ncam', name: 'Chapel 1' }, ndi_muted: false } }); await wait(60);
        const t = tile('ncam'), c = [...says(t), ...says(q('#pgFoot'))].filter(x => CLAIM.test(x) || /NDI|installed/.test(x));
        ok(`a camera at the computer (${kind || 'an app that doesn’t say so'}, NDI ${inputs.ndi}): its name and kind, no more${c.length ? ` (it says: ${c.join('; ')})` : ''}`, !c.length && t.querySelector('.ndi-b').textContent.trim() === 'Video input' && !t.querySelector('.ndi-b i') && !t.classList.contains('ndi-off') && /Chapel 1/.test(t.textContent)); }
      change({ bin: { ...was.bin, by_id: true, items: [...((was.bin || {}).items || []), cam('device')] }, media: { ...none, showing: { id: 'ncam', name: 'Chapel 1' }, ndi_muted: false, input: { id: 'ncam', state: 'showing', since: serverNow(), volume: 40 } } }); await wait(60);
      const cam2 = lit() && handle() === 'Live' && !/NDI/.test(tile('ncam').textContent + q('#pgFoot').textContent) && !!tile('ncam').querySelector('.ndi-b i');
      // a network source whose name has no computer, gone from the network: named so, and the page still draws
      for (const inputs of [{ ndi: 'none', sources: [] }, found(1)]) { change({ bin: { ...was.bin, by_id: true, items: [...((was.bin || {}).items || []), cam('network')] }, inputs, media: { ...none, showing: { id: 'ncam', name: 'Chapel 1' }, ndi_muted: false } }); await wait(60);
        ok(`a network source with no computer’s name that isn’t there (NDI ${inputs.ndi}) is said not to be, on its tile`, tile('ncam').querySelector('.ndi-b').textContent.trim() === (inputs.ndi === 'none' ? 'NDI not installed' : 'Not sending') && /Chapel 1/.test(q('#pgFoot').textContent)); }
      ok('a camera showing is Live and still no NDI source', cam2);
    } finally { if (state.inOpen) A.inFold(); if (state.sheet) closeSheet(); change({ bin: was.bin, media: was.media, inputs: was.inputs || { ndi: 'looking', sources: [] }, live: was.live }); if (phApp() && tab) A.phTab([tab]); await wait(60); }
  });
  await run('No name of a video input is cut', async () => {
    const was = { bin: REMOTE.parts.bin, inputs: REMOTE.parts.inputs, media: REMOTE.parts.media }, tab = document.body.dataset.ph, low = new CSSStyleSheet(), lower = on => { document.adoptedStyleSheets = [...document.adoptedStyleSheets.filter(x => x !== low), ...(on ? [low] : [])]; }, change = parts => remoteTake({ type: 'change', version: REMOTE.version + 1, parts });
    const L = [['SFT - CHURCH LIVESTREAM (#00 (A406250812044))', 'SFT - CHURCH LIVESTREAM'], ['MINI-SERVER.RMV (RMV - ATEM Program)', 'MINI-SERVER.RMV'], ['Camera 1', 'HALL-BOX']].map(([name, computer], n) => ({ id: 'lin' + n, source: name, name, computer }));
    const cut = es => es.filter(e => e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX !== 'visible' || e.scrollHeight > e.clientHeight + 1 && getComputedStyle(e).overflowY !== 'visible' || e.getBoundingClientRect().right > e.closest('.ndi-card, .clip').getBoundingClientRect().right + 1).map(e => e.textContent);
    try {
      change({ inputs: { ndi: 'found', sources: L }, bin: { ...was.bin, items: [...((was.bin || {}).items || []), { id: 'lshort1', number: 84, name: 'home', kind: 'image', poster: null }, { id: 'lclip', number: 85, name: L[0].name, kind: 'input', poster: null, input: { ...L[0], kind: 'network' } }, { id: 'lshort2', number: 86, name: 'home', kind: 'image', poster: null }] } });
      if (phApp()) A.phTab(['media']); A.addInput([]); await wait(60);
      const grid = q('#sheet .ndi-grid'), cards = () => all('#sheet .ndi-card'), names = () => all('#sheet .ndi-nm b, #sheet .ndi-sub');
      for (const w of ['', ...(phApp() ? ['280px', '320px'] : [])]) { grid.style.width = w; const c = cut(names()); ok(`every input’s name and place is whole${w ? ` in a list ${w} wide` : ''}${c.length ? ` (cut: ${c.join('; ')})` : ''}`, cards().length === 3 && !c.length); }
      grid.style.width = '';
      if (phApp()) {
        const g = grid.getBoundingClientRect(); ok('on a phone each has a row of its own, the list’s whole width, high enough for a finger', cards().every((e, n) => { const r = e.getBoundingClientRect(); return Math.abs(r.width - g.width) < 2 && r.height >= 48 && (!n || r.top >= cards()[n - 1].getBoundingClientRect().bottom); }));
        ok('the line under a name starts where the name does', cards().every(e => Math.abs(e.querySelector('.ndi-nm b').getBoundingClientRect().left - e.querySelector('.ndi-sub').getBoundingClientRect().left) < 1));
        { const s = q('#sheet .ui-sheet'); s.style.maxHeight = '300px'; ok('and on a phone held sideways the list ends above the line and the key under it', q('#sheet .ui-sb').getBoundingClientRect().bottom <= q('#sheet .ui-sf').getBoundingClientRect().top + 1); s.style.maxHeight = ''; }
        ok('with no room kept for a picture that isn’t sent, and nothing to scroll sideways', all('#sheet .ndi-pic').every(e => e.getBoundingClientRect().height < 40) && all('#sheet, #sheet *').every(e => e.scrollWidth <= e.clientWidth + 1 || getComputedStyle(e).overflowX === 'visible')); }
      // what the open list says of the one on the media layer follows the app, and the list stays where it was
      low.replaceSync('#sheet .ndi-sheet .ui-sb { min-height: 0 !important; height: 90px; }'); lower(true); cards()[2].focus({ preventScroll: true }); q('#sheet .ui-sb').scrollTop = 40;
      const says = async up => { change({ media: { ...was.media, showing: { id: 'lclip' }, video: null, input: { id: 'lclip', state: up } } }); await wait(60); return ((cards()[0] || document).querySelector('.ndi-known') || { textContent: '' }).textContent; };
      { const s = [await says('waiting'), await says('showing'), await says('none')], top = q('#sheet .ui-sb').scrollTop; ok(`the open list follows whether the input has a picture (${s.join(' | ')})`, /Waiting for a picture/.test(s[0]) && s[1] === '' && /No picture/.test(s[2]));
        ok(`and stays scrolled where it was, with the same row in focus (${top})`, top === 40 && document.activeElement === cards()[2]); }
      lower(false); change({ media: was.media, inputs: { ndi: 'found', sources: [{ ...L[0], name: 'Stage' }] } }); await UI.set('ru'); await wait(60);
      ok('an input’s name is its own in every language', q('#sheet .ndi-nm b').textContent === 'Stage'); await UI.set('en'); change({ inputs: { ndi: 'found', sources: L } }); await wait(60);
      closeSheet(); await wait(60);
      if (phApp()) { const at = e => e.getBoundingClientRect(), long = q('.clip[data-a="media:lclip"]'), by = ['lshort1', 'lshort2'].map(id => q(`.clip[data-a="media:${id}"]`)).find(e => e && Math.abs(at(e).top - at(long).top) < 1);
        ok('the picture beside a long name starts at the same height as its own', !!by && at(long.querySelector('.nm')).height > at(by.querySelector('.nm')).height + 8 && Math.abs(at(long.querySelector('.pic')).top - at(by.querySelector('.pic')).top) < 1); }
      if (phApp()) { const bad = []; for (const up of ['waiting', 'none', 'showing']) { await says(up); const e = q(up === 'showing' ? '#pgFoot .in-name' : '#pgFoot .in-say'), box = q('#pgFoot > .pg-ctx').getBoundingClientRect(); e.style.flex = '0 0 156px'; const r = e.getBoundingClientRect();      // as wide as the bar leaves it on a phone 320 wide
          if (!e.textContent || e.scrollHeight > e.clientHeight + 1 || e.scrollWidth > e.clientWidth + 1 || r.top < box.top || r.bottom > box.bottom) bad.push(`${up}: ${e.textContent}`); e.style.flex = ''; }
        ok(`the bar at the bottom has the whole name too${bad.length ? ` (cut: ${bad.join('; ')})` : ''}`, !bad.length); change({ media: was.media }); await wait(60); }
      if (phApp()) { const c = cut([q('.clip[data-a="media:lclip"] .nm')]); ok(`nor is its tile’s name on a phone${c.length ? ` (cut: ${c.join('; ')})` : ''}`, !c.length); }
    } finally { if (state.sheet) closeSheet(); lower(false); await UI.set('en'); change({ bin: was.bin, media: was.media, inputs: was.inputs || { ndi: 'looking', sources: [] } }); if (phApp() && tab) A.phTab([tab]); await wait(60); }
  });
  await run('What the app’s test of the page found (14 December)', async () => {
    const was = { bin: REMOTE.parts.bin, media: REMOTE.parts.media, messages: REMOTE.parts.messages, live: REMOTE.parts.live }, none = { announcements: null, media_playlist: null, showing: null, video: null };
    // 1. the typed message, as the app keeps it: marked quick, under a name in the app's language
    click('tab:Messages'); if (q('[data-a="msgTo:screens"]')) click('msgTo:screens');
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { messages: [{ name: 'Быстрое сообщение', text: 'Lights on, north lot', showing: true, leaves_after: null, quick: true }, { name: 'Parking', text: 'Move your car', showing: false, leaves_after: null, quick: false }], live: { ...was.live, message: 'Быстрое сообщение' } } }); await wait(60);
    const off = q('[data-a="messageQuick:clear"]');
    ok('the typed message on screen is the plate’s own: its words in the field, Take off ready, and not among the saved', !!off && !off.disabled && q('#quickMsg').value === 'Lights on, north lot' && all('#tabbody .tm-card').length === 1 && !/Быстрое/.test(q('#tabbody').textContent));
    let i = REMOTE.sent.length; if (off) click(off); ok('and Take off takes it off at the app', sentSince(i).includes('message hide Быстрое сообщение'));
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { messages: [{ name: 'Quick message', text: 'Old app', showing: true, leaves_after: null }], live: { ...was.live, message: 'Quick message' } } }); await wait(60);
    ok('an app that doesn’t mark it is read by the message’s English name', !!quickMsg() && state.message === quickMsg().id && !all('#tabbody .tm-card').length);
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { messages: was.messages, live: was.live } }); click('tab:Timers'); await wait(40);
    // 2 and 3. a looping video paused at its end point, and the slider between the points
    const vid = 'aaaaaaaa-0000-4000-8000-000000000001', bin = { ...was.bin, items: [...was.bin.items, { id: vid, kind: 'video', name: 'Welcome.mp4', number: 2, fit: 'fill', loop: true }] };
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { bin, media: { ...none, showing: { id: vid }, video: { playing: false, position_ms: 12000, duration_ms: 16000, starts_at: 4, ends_at: 12, end_action: 'loop', loop: true, mute: false, volume: 80 } } } });
    await until(() => !!q('#vSeek'));
    ok('a looping video paused at its end point is at its end point', state.video.pos === 12 && +q('#vSeek').value === 12);
    if (!q('.vd-handle.open')) click('vidFold');
    i = REMOTE.sent.length; click('video:back1'); await wait(30); ok('and a jump back starts from there', sentSince(i).includes('video seek 11'));
    const drag = async v => { const e = q('#vSeek'); e.value = v; e.dispatchEvent(new Event('input', { bubbles: true })); const at = +q('#vSeek').value; await wait(320); return at; };      // where the handle stands as it is let go; the app's answer moves it after
    i = REMOTE.sent.length; const hi = await drag(16), lo = await drag(0);
    { const sent = sentSince(i); ok('the slider stays between the video’s points, as the jumps do', hi === 12 && lo === 4 && sent.includes('video seek 12') && sent.includes('video seek 4') && !sent.includes('video seek 16') && !sent.includes('video seek 0')); }
    click('vidFold'); remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { bin: was.bin, media: was.media } }); await wait(60);
    // 4. every menu's every line: none opens the device's file chooser or changes this page's own copy
    const made = () => JSON.stringify([DOC.songs.map(x => x.id), DOC.playlists.map(p => [p.name, p.items.length]), DOC.libraries.map(l => [l.name, l.songs.length]), DOC.media.length, DOC.messages.length, DOC.timers.length, DOC.props.length, DOC.macros.length]);
    let choosers = 0; const realClick = HTMLInputElement.prototype.click; HTMLInputElement.prototype.click = function () { if (this.type === 'file') { choosers++; return; } return realClick.call(this); };
    const bad = []; let lines = 0, threw = 0, skipped = 0; const doc0 = made(), walk = (items, at) => { for (const it of items || []) { if (!it) continue; if (it.sub) walk(it.sub, at); if (typeof it.f !== 'function') continue; lines++;
      const c0 = choosers; try { it.f(); } catch (_) { threw++; /* a line that needs what a click gives it */ } if (state.sheet) closeSheet(); if (choosers !== c0 || made() !== doc0) bad.push(`${at} › ${it.t}`); } };
    // each menu as the page opens it: with what its key or its right-click names (a song, a slide, a picture), tab by tab; the rest with nothing
    const calls = new Map(), note = (kind, args) => { if (M[kind]) calls.set(kind + ':' + args.join(','), [kind, args]); };
    const gather = () => { for (const e of all('[data-a^="menu:"]')) { const [kind, ...args] = e.dataset.a.slice(5).split(','); note(kind, args); } for (const e of all('[data-m]')) { const [kind, ...rest] = e.dataset.m.split(':'); note(kind, rest.join(':').split(',')); } };
    gather(); for (const t of all('#tabs button[data-a^="tab:"]').map(b => b.dataset.a)) { click(t); await wait(30); gather(); } click('tab:Timers');
    const opened = new Set([...calls.values()].map(c => c[0]));
    for (const name of Object.keys(M)) if (!opened.has(name) && name !== 'link') calls.set(name + ':', [name, []]);
    for (const [kind, args] of calls.values()) { let items = null; try { items = M[kind](args); } catch (_) { skipped++; continue; } if (Array.isArray(items)) walk(items, kind); else skipped++; }
    window.REMOTE_MENUWALK = `${lines} lines run, ${threw} threw, ${skipped} of ${calls.size} menus not opened (they need something this state doesn’t have)`;
    HTMLInputElement.prototype.click = realClick; await wait(80); if (state.sheet) closeSheet();
    ok(`no menu line run (${window.REMOTE_MENUWALK}) opens a file chooser or makes something here${bad.length ? ': ' + bad.slice(0, 8).join(', ') : ''}`, lines > 20 && !bad.length);
    // 4b. sheets that could only end in the sentence say it at once; Export claims nothing; signing out still asks
    { const hintNow = () => (q('#hint') || {}).textContent || '', n0 = NOTES.length; $('hint') && ($('hint').textContent = '');
      A.newLibrary(); ok('New Library says its sentence at once, with no sheet to fill in first', !state.sheet && hintNow() === REASON.edit);
      $('hint').textContent = ''; pickSong('A song for something the app can’t keep', () => {}); ok('nor is a song asked for in vain', !state.sheet && hintNow() === REASON.edit);
      $('hint').textContent = ''; exportSheet('Service', []); ok('Export says it is done at the computer, and no notice claims a pack was made', !state.sheet && /Exporting is done at the computer/.test(hintNow()) && NOTES.length === n0);
      $('hint').textContent = ''; mutate(() => {}); toast('Added 2 songs'); ok('a notice that would follow a refused change is not shown', NOTES.length === n0); await wait(10);
      M.link().find(i => i && i.t && i.t.startsWith('Sign Out')).f(); ok('Sign Out of This Device still asks first', !!state.sheet && /Sign out of this device/.test(q('#sheet .ui-sh b').textContent)); closeSheet(); }
    { const r0 = refusals, c0 = choosers; A.importDo(['songs']); ok('Import › Song Files… says at once that it is done at the computer', refusals === r0 + 1 && choosers === c0 && /at the computer/.test(q('#hint').textContent)); }
    { const r0 = refusals, i0 = REMOTE.sent.length; A.importDo(['folder']); const one = q('#hint').textContent; A.importFolder([]); ok('importing a folder says the same sentence from the menu and from Add songs', refusals === r0 + 2 && one === q('#hint').textContent && /folder/.test(one));
      A.freeSongbooks([]); await wait(30); ok('Free Songbooks says its own sentence and the page stays on the show', refusals === r0 + 3 && state.mode === 'show' && /songbooks/i.test(q('#hint').textContent) && REMOTE.sent.length === i0); }
    click('tab:Messages'); if (q('[data-a="msgTo:screens"]')) click('msgTo:screens'); q('#quickMsg').value = 'Half typed'; q('#quickMsg').dispatchEvent(new Event('input', { bubbles: true }));
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...REMOTE.parts.live } } }); await wait(60);
    ok('words half typed for the screens outlast a change from the app', !!q('#quickMsg') && q('#quickMsg').value === 'Half typed'); q('#quickMsg').value = ''; q('#quickMsg').dispatchEvent(new Event('input', { bubbles: true })); click('tab:Timers');
    // 5. the app started again: its slides are read again, not kept
    await until(() => REMOTE.slides.size > 0); const kept = REMOTE.slides.size, snap = window.REMOTE_FIXTURE.snapshot;
    remoteTake({ ...snap, epoch: snap.epoch, version: REMOTE.version + 1 }); const same = REMOTE.slides.size;
    remoteTake({ ...snap, epoch: 'startedAgain01', version: 1 }); const after = REMOTE.slides.size, bare = DOC.songs.length > 0 && DOC.songs.every(s => !s.slides.length);
    ok('a new start of the app drops the slides read before; the same one keeps them', kept > 0 && same === kept && after === 0);
    ok('nor do they stand there meanwhile', bare);
    ok('and they are read again', await until(() => REMOTE.slides.size > 0 && decks().some(d => d.song && d.song.loaded)));
    // 6. without the app
    REMOTE.hold = true; REMOTE.socket.close(1006); await wait(60);
    const band = q('#rmAway'), dim = e => !!e && getComputedStyle(e).filter.includes('grayscale');
    ok('without the app the page says so in words, and what it knew goes grey', !!band && !band.hidden && /Not connected to SoftPresenter/.test(band.textContent) && document.body.classList.contains('rm-away') && dim(q('#outAudience')) && (dim(q('.program')) || dim(q('.program > .monitor')) || dim(q('.pn-top > .monitor'))));      // the phone greys the preview's parts, not their parent (a filter there would move the fixed preview)
    { const t0 = serverNow(); REMOTE.parts.media = { ...none, showing: null, video: { playing: true, started_at: t0 - 1000, duration_ms: 60000, loop: false } }; remoteTimes(); const p0 = state.video.pos; await wait(1150); remoteTick(); ok('and nothing counts on', state.video.pos === p0); REMOTE.parts.media = was.media; }
    REMOTE.hold = false; remoteConnect(); ok('connected again, the line and the grey are gone', await until(() => REMOTE.status === 'on' && q('#rmAway').hidden && !document.body.classList.contains('rm-away')));
    REMOTE.socket.close(4000); await wait(60); ok('disconnected at the computer, the line has its Connect Again key', !q('#rmAway').hidden && !q('#rmAway [data-a="remoteAgain"]').hidden);
    click('remoteAgain'); ok('which connects', await until(() => REMOTE.status === 'on' && q('#rmAway').hidden));
  });
  await run('Next follows what is on screen, wherever it was put there from (20 December)', async () => {
    // The owner's rule (25 November): Next always moves what the audience sees; opening an item only lines it up; putting one
    // of its slides on screen makes Next move it from then on. The sample has its song on screen as the playlist's first song,
    // so a page that opened the first song whatever was up passed every check above; here another item is on screen. The app
    // is played by hand: Next, Previous, go and Clear are answered here, and what the app would show then comes as its change.
    const F = window.REMOTE_FIXTURE, snap0 = F.snapshot, P0 = JSON.parse(JSON.stringify(snap0.parts));
    const items = [...P0.playlist.items, { ...P0.playlist.items[1], item: 7, uid: 'a1b2c3d4-0000-4000-8000-0000000000a7' }];      // Harbour Lights twice
    const pl = (list, rev, live) => ({ ...P0.playlist, rev, items: list, live_item: live }), pls = rev => (P0.playlists || []).map(p => p.front ? { ...p, rev } : p);      // both parts carry the front playlist's rev
    const uid = n => items.find(i => i.item === n).uid, kid = n => 'ru' + uid(n), first = n => { const id = deckByKey(kid(n)).slides[0].id; return /^[0-9a-f-]{36}$/.test(id) ? '#' + id : 1; };
    const liveOf = (n, slide, list) => { const i = n && list.find(x => x.item === n);
      return { ...P0.live, continuous: true, live_item: i ? n : null, live: i ? { ...P0.live.live, id: i.id || null, song: i.title, kind: i.kind, number: i.number || null, slide, slides: 2, words: `${i.title} ${slide}` } : null }; };
    let list = items, rev = 'f1'; const smooth = state.smooth; state.smooth = false;      // a glide still running from an item opened here would move the slides after
    const show = (n, slide = 1) => remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: liveOf(n, slide, list), playlist: pl(list, rev, n || null), playlists: pls(rev) } });
    const take = (gone, n, slide = 1) => { list = list.filter(i => !gone.includes(i.uid)).map((i, at) => ({ ...i, item: at + 1 })); rev = rev + 'x';      // taken out at the computer: the rest renumbered
      const at = n && list.find(i => i.uid === n); remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: liveOf(at ? at.item : null, slide, list), playlist: pl(list, rev, at ? at.item : null), playlists: pls(rev) } }); };
    const said = [], waiting = [];
    const hold = () => { const sock = REMOTE.socket, send = sock.send.bind(sock);
      sock.send = text => { const m = JSON.parse(text); if (m.type === 'command' && ['next', 'previous', 'go', 'clear'].includes(m.args[0])) { said.push(m.args.join(' ')); waiting.push(m.id); return; } send(text); }; };
    const answer = () => { while (waiting.length) remoteTake({ type: 'reply', id: waiting.shift(), reply: { ok: true, text: '' } }); };
    const press = async (dir = 1) => { const i = said.length; REMOTE.lastStep = 0; step(dir); await wait(5); return said.slice(i).join(' | '); };
    const settle = async (n, slide) => { answer(); await wait(5); show(n, slide); await wait(5); };      // the app's reply, then its change
    const joinWith = async n => { emptyDoc(); remoteTake({ ...snap0, version: REMOTE.version + 1, parts: { ...P0, playlist: pl(list, rev, n), playlists: pls(rev), live: liveOf(n, 1, list) } }); render(); await until(() => !REMOTE.waiting.size); };      // the page's first reads answered, or a press is refused as busy
    hold(); answer();
    // Morning Hills and the second Harbour Lights with slides too (the sample reads only the first song's)
    await joinWith(null); { const two = byId(DOC.songs, playlist().items.find(i => i.uid === uid(2)).song).slides; for (const n of [3, 7]) REMOTE.slides.set(playlist().items.find(i => i.uid === uid(n)).song, { slides: clone(two) }); }

    await joinWith(null);
    ok('connecting with nothing on screen opens the first song, as before', state.openItem === kid(2));
    await joinWith(3);
    ok('connecting with a later item on screen opens that item, not the first song', state.openItem === kid(3));
    ok('and its first Next is aimed at it', await press() === `next --aim ${uid(3)}`); await settle(3, 2);

    show(2, 2);
    ok('the show moved elsewhere (another page, the computer, sp): the open item follows it', state.openItem === kid(2));
    ok('Next at the end of a song, Continuous on, is aimed at it', await press() === `next --aim ${uid(2)}`); await settle(3, 1);      // the app goes on into Morning Hills
    ok('the song Continuous went on into is open', state.openItem === kid(3));
    ok('so the next Next goes on in it, never back to the song before', await press() === `next --aim ${uid(3)}`); await settle(3, 2);
    ok('Previous likewise', await press(-1) === `previous --aim ${uid(3)}`); await settle(3, 1);

    show(2, 2); let s1 = await press(), s2 = await press();
    ok('a Next pressed before the app has answered the one before waits for it', s1 === `next --aim ${uid(2)}` && s2 === '');
    answer(); await wait(5); show(3, 1); await wait(20);
    ok('and goes once it has, aimed at what is on screen then', said[said.length - 1] === `next --aim ${uid(3)}`); await settle(3, 2);
    // one that waits is dropped by whatever is pressed after it: sent later, it would move past the slide tapped, or put words up after a Clear
    { show(2, 1); await press(); await press(); let i = said.length; go(kid(3), 0); await wait(5); answer(); await wait(5); show(3, 1); await wait(20);
      ok('a slide tapped while a Next waits is where the show stays', said.slice(i).join(' | ') === `go --aim ${uid(3)} ${first(3)}`);
      answer(); show(2, 1); await wait(20); await press(); await press(); i = said.length; clear(); await wait(5); answer(); await wait(5); show(3, 1); await wait(20);
      ok('and after Clear nothing is put up by a Next that was waiting', said.slice(i).join(' | ') === 'clear all'); answer(); show(2, 1); await wait(20);
      await press(); await press(); i = said.length; A.openItem([kid(4)]); answer(); await wait(5); show(2, 2); await wait(20);
      ok('nor is an item opened meanwhile started by it: it is only lined up', said.length === i && state.openItem === kid(4)); A.openItem([kid(2)]); show(3, 2); await wait(20); }
    // a change that says nothing of the screen (a timer running) is not the step's own
    { show(2, 2); await press(); await press(); const i = said.length; answer(); await wait(5);
      remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { timers: REMOTE.parts.timers } }); await wait(20);
      ok('a timer’s change between the answer and the slide does not let a waiting Next go early', said.length === i);
      show(3, 1); await wait(20); ok('the slide’s own does', said.slice(i).join() === `next --aim ${uid(3)}`); await settle(3, 2); }
    // nor one of the live part that moves nothing (a message hidden at the computer, published before the step's own change)
    { show(2, 2); await press(); await press(); const i = said.length; answer(); await wait(5);
      remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...REMOTE.parts.live, message: null } } }); await wait(20);
      ok('a change of the live part that moves nothing on screen doesn’t let it go either: aimed at the song before, it would start it again', said.length === i);
      show(3, 1); await wait(20); ok('the step’s own change does', said.slice(i).join() === `next --aim ${uid(3)}`); await settle(3, 2); }

    { show(2, 2); const i = said.length; go(kid(3), 0); await wait(5);
      ok('a slide tapped is a go aimed at its item, and that item is open at once', said[i] === `go --aim ${uid(3)} ${first(3)}` && state.openItem === kid(3));
      ok('so a Next pressed before the app answers is aimed at it too', await press() === `next --aim ${uid(3)}`); await settle(3, 2); }

    { const no = async () => { remoteTake({ type: 'reply', id: waiting.pop(), reply: { ok: false, text: 'SoftPresenter is busy.' } }); await wait(5); };
      show(2, 1); go(kid(3), 0); await wait(5); await no();
      ok('a playlist’s slide the app doesn’t put up leaves its item not lined up: Next goes on in what is on screen', state.openItem === kid(2) && !REMOTE.lined && await press() === `next --aim ${uid(2)}`); await settle(2, 1);
      A.openItem([kid(7)]); go(kid(3), 0); await wait(5); await no(); ok('and an item lined up before it is lined up again', state.openItem === kid(7) && REMOTE.lined);
      go(kid(3), 0); await wait(5); A.openItem([kid(4)]); await no(); ok('but one opened since the tap stays', state.openItem === kid(4) && REMOTE.lined); A.openItem([kid(2)]); }

    show(2, 1); A.openItem([kid(4)]);
    ok('opening an item lines it up', state.openItem === kid(4));
    show(2, 2); ok('it stays lined up while the show runs on elsewhere', state.openItem === kid(4));
    ok('Next starts it', await press() === `next --aim ${uid(4)}`); await settle(4, 1);
    show(3, 1); ok('once it has been on screen, the open item follows the show again', state.openItem === kid(3));

    show(2, 1); A.openItem([kid(5)]);
    ok('a picture lined up: Next shows it', await press() === `next --aim ${uid(5)}`); answer(); await wait(5);
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { media: { ...(P0.media || {}), showing: { id: DOC.media[0].id } } } }); await wait(5);
    ok('once it is up, Next moves the slide on screen again, not the picture', state.openItem === kid(2) && await press() === `next --aim ${uid(2)}`); await settle(2, 2);
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { media: P0.media || {} } });
    show(2, 1); A.openItem([kid(5)]); await press(); answer(); await wait(5);      // a picture set to play on the Announcements layer
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { media: { ...(P0.media || {}), showing: null, announcements: { words: '', step: 1, item: DOC.media[0].id, since: 0, on_slide_screens: false } } } }); await wait(5);
    ok('one that plays on the Announcements layer is up too: Next moves the slide on screen again', state.openItem === kid(2) && await press() === `next --aim ${uid(2)}`); await settle(2, 2);
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { media: P0.media || {} } });

    show(7, 1); A.openItem([kid(3)]); take([uid(3)], uid(7));
    ok('the open item taken out at the computer: the item on screen opens in its place', state.openItem === kid(7));
    show(null); A.openItem([kid(4)]); take([uid(4)], null);
    ok('taken out with nothing of the playlist on screen: nothing is open, not the first song', state.openItem === null);
    ok('and Next is the computer’s own, aimed at nothing', await press() === 'next'); answer(); await stepped();
    A.openItem([kid(7)]); take([uid(7)], null);
    ok('a song the playlist has twice: its other copy is not opened for it', state.openItem === null);
    // another playlist put in front (at the computer, or from here): with nothing on screen its first song opens, as on connecting
    { const its = c => items.filter(i => i.kind !== 'song' || i.item !== 7).map((i, at) => ({ ...i, item: at + 1, uid: i.uid.slice(0, -2) + c + at })), list2 = its('b'), song2 = list2.find(i => i.kind === 'song');      // each playlist's items have ids of their own
      const parts = (name, on, l = name === 'Service' ? list2 : its('c')) => ({ live: on ? { ...liveOf(null, 1, l), live: { ...P0.live.live, id: null, song: 'John 3:16', kind: 'passage', number: null, slide: 1, slides: 2, words: 'For God so loved' } } : liveOf(null, 1, l),
        playlist: { ...P0.playlist, name, number: name === 'Service' ? 1 : 2, rev: 'g' + name.length, items: l, live_item: null }, playlists: (P0.playlists || []).map(p => ({ ...p, front: p.name === name })) });
      const change = parts => remoteTake({ type: 'change', version: REMOTE.version + 1, parts }), front = (name, on) => change(parts(name, on)), song3 = its('c').find(i => i.kind === 'song');
      front('Service'); ok('another playlist put in front with nothing on screen: its first song is open, so Next starts it', state.openItem === 'ru' + song2.uid && await press() === `next --aim ${song2.uid}`); answer(); await stepped();
      front('Sunday Morning', true); ok('put in front while a verse is on screen: its first song is open, but Next goes on in the verse', state.openItem === 'ru' + song3.uid && await press() === 'next'); answer(); await stepped();
      change({ live: liveOf(null) }); ok('and once that is cleared, Next starts the new playlist’s first song, never the old one’s again', await press() === `next --aim ${song3.uid}`); answer(); await stepped();
      // the app sends the new items at once, and the list of playlists up to a second later
      const { playlists, ...first } = parts('Service'); change(first); ok('its items come before the list of playlists: its first song is open already', state.openItem === 'ru' + song2.uid && await press() === `next --aim ${song2.uid}`); answer(); await stepped();
      const last = list2.filter(i => i.kind === 'song').pop(); A.openItem(['ru' + last.uid]); change({ playlists }); ok('and the list coming later leaves an item lined up since', state.openItem === 'ru' + last.uid && REMOTE.lined);
      change({ playlist: { ...first.playlist, name: 'Evening' }, playlists: playlists.map(p => p.front ? { ...p, name: 'Evening' } : p) }); ok('a playlist renamed at the computer keeps the item lined up', state.openItem === 'ru' + last.uid && REMOTE.lined);
      emptyDoc(); remoteTake({ ...snap0, version: REMOTE.version + 1, parts: { ...P0, ...parts('Sunday Morning', true) } }); await until(() => !REMOTE.waiting.size);
      ok('connecting while something else is on screen: Next goes on in it', await press() === 'next'); answer(); await stepped();
      change({ live: liveOf(null) }); ok('and once that is cleared nothing is open: Next is the computer’s own, never the playlist’s first song', state.openItem === null && await press() === 'next'); answer(); await stepped();
      // the app can't start a header: aimed at one, Next would go on in the old playlist's song
      const head = items.find(i => i.kind === 'header'), pic = items.find(i => i.kind === 'media'), bare = (name, l) => { const p = parts(name); p.playlist.items = l.map((i, at) => ({ ...i, item: at + 1, uid: i.uid.slice(0, -2) + 'd' + at })); return p; };
      change(bare('Service', [head, pic])); ok('a playlist with no songs put in front opens its first picture, not the header above it', state.openItem === 'ru' + pic.uid.slice(0, -2) + 'd1');
      change(bare('Sunday Morning', [head])); ok('and one of headers only opens nothing', state.openItem === null); }

    list = items; rev = 'f2'; show(7, 1);
    ok('put back: the item on screen is open', state.openItem === kid(7));
    await until(() => !REMOTE.waiting.size); await wait();      // a song above that still comes to have its slides keeps what is in sight in place, by scrolling
    { const box = $('slides'), tab = state.phTab, src = JSON.stringify(state.src); if (box) box.scrollTop = 60; const top = box ? box.scrollTop : 0;
      state.itemPick = [kid(4)]; setCue(kid(2), 1); const cue = JSON.stringify(state.cue);
      show(2, 1); await wait(30);
      ok('following moves no scroll (past the two pixels of the open item’s mark), tab or view, and keeps the picks and the cue', state.openItem === kid(2) && (!box || Math.abs(box.scrollTop - top) <= 2) && state.phTab === tab && JSON.stringify(state.src) === src && JSON.stringify(state.itemPick) === JSON.stringify([kid(4)]) && JSON.stringify(state.cue) === cue);
      state.cue = null; state.itemPick = []; render(); }

    { const i = said.length; key('Enter'); await wait(5);
      ok('Enter puts the open item on from its first slide: the one on screen, followed', said[i] === `go --aim ${uid(2)} ${first(2)}`); await settle(2, 1); }
    const pad = q('.phr-next'); if (pad) { const i = said.length; REMOTE.lastStep = 0; click(pad); await wait(5);
      ok('the phone’s Next pad is aimed at it too', said[i] === `next --aim ${uid(2)}`); await settle(2, 2); }

    // the pad names no slide here (the app decides what Next does), so it can't name a wrong one; it stays a key that can be pressed
    const padBare = async () => { await wait(20); const p = q('.phr-next'); return !p || (p.querySelector('.cap').textContent === 'Next' && !p.querySelector('.phr-words').textContent && !p.disabled); };
    { const got = []; show(3, 2); got.push(await padBare()); A.openItem([kid(4)]); got.push(await padBare()); A.openItem([kid(3)]);      // followed; another lined up
      take([uid(3)], null); got.push(state.openItem === null && await padBare()); list = items; rev = 'f3'; show(2, 1);      // nothing open
      ok('the phone’s Next pad names no slide it might not show: followed, lined up, with nothing open', got.every(Boolean)); }

    // something the playlist doesn't have is on screen: a song of the library, a verse of the Bible page
    { const outside = (slide = 1) => remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...liveOf(null, 1, list), live: { ...P0.live.live, id: null, song: 'John 3:16', kind: 'passage', number: null, slide, slides: 2, words: 'For God so loved' } } } });
      show(2, 1); outside();
      ok('something from outside the playlist on screen: the open item keeps its place in the list', state.openItem === kid(2));
      ok('and Next is sent with no aim: it does what the computer’s Next does there', await press() === 'next'); answer(); await wait(5); outside(2); await wait(5);
      ok('Previous likewise', await press(-1) === 'previous'); answer(); await wait(5); outside(1); await wait(5);
      A.openItem([kid(3)]); ok('an item opened meanwhile is what comes after it: Next is aimed at that', await press() === `next --aim ${uid(3)}`); answer(); await wait(5); outside(2); await wait(5);
      ok('it stays lined up while the other goes on', state.openItem === kid(3) && await press() === `next --aim ${uid(3)}`); await settle(3, 1);
      show(2, 1); outside(); show(2, 2); ok('back in the playlist, Next moves the item on screen again', await press() === `next --aim ${uid(2)}`); await settle(2, 2);
      // a slide of a library's song put on screen from here
      const lib = async () => { allSongs(); await until(() => !!REMOTE.library && !!decks()[0] && !!decks()[0].slides.length); const i = said.length; go(decks()[0].key, 0); await wait(5); return said[i]; };
      show(2, 1); ok('a library’s slide tapped is a go for its song, and a Next at once after it is not aimed at the item before', /^go [0-9a-f-]{36} (#[0-9a-f-]{36}|1)$/.test(await lib() || '') && await press() === 'next'); answer(); await wait(5); outside(2); await wait(5); click(`src:pl,${frontPl().id}`);
      ok('nor does the pad at the end of something from outside the playlist', REMOTE.away === true && await padBare());
      show(2, 1); await lib(); remoteTake({ type: 'reply', id: waiting.pop(), reply: { ok: false, text: 'SoftPresenter is busy.' } }); await wait(5);
      ok('a library’s slide the app doesn’t put up (refused, or busy) leaves Next aimed at the item on screen', !REMOTE.away && await press() === `next --aim ${uid(2)}`); await settle(2, 2); click(`src:pl,${frontPl().id}`);
      show(2, 1); A.openItem([kid(3)]); await lib(); const kept = state.openItem === kid(3); answer(); await wait(5); outside();
      ok('and an item lined up before it stays lined up: Next is aimed at that', kept && state.openItem === kid(3) && await press() === `next --aim ${uid(3)}`); await settle(3, 1); click(`src:pl,${frontPl().id}`);
      // the find box
      show(2, 1); A.findSong([frontPl().items.find(i => i.id === kid(3)).song]); show(2, 2); ok('a song found in the playlist is lined up as one opened', state.openItem === kid(3)); A.openItem([kid(2)]); }

    show(7, 1); allSongs(); await until(() => !!REMOTE.library);
    ok('with All Songs listed, Next is still aimed at the playlist’s open item, never at the computer’s', await press() === `next --aim ${uid(7)}`); await settle(7, 2);
    click(`src:pl,${frontPl().id}`);
    ok('and back to the playlist, its open item is the one it had, not its first song', state.src.type === 'pl' && state.openItem === kid(7));

    A.openItem([kid(3)]); show(2, 1);
    F.snapshot = { ...snap0, parts: { ...P0, playlist: pl(list, rev, 2), playlists: pls(rev), live: liveOf(2, 1, list) } };
    REMOTE.socket.close(1006); await until(() => REMOTE.status === 'on' && !!REMOTE.socket, 4000); hold();
    ok('a short reconnect keeps an item lined up here', state.openItem === kid(3));
    // a page that resumes is sent a change with what it missed, not a snapshot
    const back = async message => { F.snapshot = message; REMOTE.socket.close(1006); await until(() => REMOTE.status === 'on' && !!REMOTE.socket, 4000); await wait(30); hold(); };
    await back({ type: 'change', version: REMOTE.version + 1, parts: { live: liveOf(7, 1, list), playlist: pl(list, rev, 7), playlists: pls(rev) } });
    ok('but not when the show went to another item meanwhile: it may have been up already, and Next would start it again', state.openItem === kid(7) && await press() === `next --aim ${uid(7)}`); await settle(7, 2);
    A.openItem([kid(3)]); await back({ type: 'change', version: REMOTE.version, parts: {} }); show(2, 1);
    ok('with nothing missed, it is kept, also when the show goes elsewhere later', state.openItem === kid(3));
    show(2, 1); A.openItem([kid(3)]); await back({ type: 'change', version: REMOTE.version + 1, parts: { live: liveOf(7, 1, list), playlist: pl(list, rev, 7), playlists: pls(rev) } });
    ok('nor when it went to the same song’s other place in the playlist meanwhile', state.openItem === kid(7)); show(2, 1);
    A.openItem([kid(2)]); F.snapshot = { ...snap0, parts: { ...P0, playlist: pl(list, rev, 7), playlists: pls(rev), live: liveOf(7, 1, list) } };
    REMOTE.socket.close(1006); await until(() => REMOTE.status === 'on' && !!REMOTE.socket, 4000); hold();
    ok('and one that reconnects after the show moved on opens what is on screen now', state.openItem === kid(7));

    // Moved on by another page and cleared, all while this one was away: nothing on screen says where the show was.
    const cleared = last => ({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...liveOf(null, 1, list), last_item: last }, playlist: pl(list, rev, null), playlists: pls(rev) } });
    const upAt = n => remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...liveOf(n, 1, list), last_item: n }, playlist: pl(list, rev, n), playlists: pls(rev) } });
    upAt(2); await back(cleared(3));
    ok('back after the show went on and was cleared, Next goes on from the item last on screen, never back', state.openItem === kid(3) && await press() === `next --aim ${uid(3)}`); await settle(3, 2);
    upAt(2); A.openItem([kid(4)]); await back(cleared(3));
    ok('also with another lined up here before: it may have been up already', state.openItem === kid(3));
    upAt(2); await back(cleared(2)); ok('cleared with nothing else shown, it stays on its item', state.openItem === kid(2));
    A.openItem([kid(4)]); remoteTake(cleared(2)); ok('and one lined up here after the clear stays lined up', state.openItem === kid(4) && REMOTE.lined); upAt(2);

    // A picture opened at the computer and up: with no slide on, its Next goes on from there, and so does this page's.
    const picture = DOC.media[0].id, media = up => ({ ...(P0.media || {}), showing: up ? { id: picture } : null }), over = (n, up) => remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { ...cleared(n).parts, media: media(up) } });
    A.openItem([kid(2)]); over(5, true);
    ok('the words cleared over a picture opened at the computer: Next goes on from the picture, not in the last song shown', state.openItem === kid(5) && await press() === `next --aim ${uid(5)}`); answer(); await stepped();
    over(2, true); ok('another item opened at the computer meanwhile leaves it there: the picture is still up', state.openItem === kid(5));
    over(2, false); upAt(3); over(3, false); ok('taken off, the item last on screen is where Next goes on', state.openItem === kid(3));
    A.openItem([kid(5)]); remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { ...cleared(2).parts, media: { ...media(false), announcements: { item: picture } } } });
    ok('one on the Announcements layer isn’t gone on from: the item last on screen is', state.openItem === kid(2));
    A.openItem([kid(4)]); over(5, true); ok('one lined up here stays lined up when a picture goes up', state.openItem === kid(4) && REMOTE.lined);
    remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { media: P0.media || {} } }); upAt(2);

    const fresh = parts => { emptyDoc(); remoteTake({ ...snap0, version: REMOTE.version + 1, parts: { ...P0, ...parts } }); render(); };
    fresh(cleared(3).parts); await until(() => !REMOTE.waiting.size); answer();
    ok('a page opened in mid-service with the screen clear goes on from the item last on screen, not from the first song', state.openItem === kid(3));
    const lined = (last, next) => { const { live, ...rest } = cleared(last).parts; return { live: { ...live, next_item: next }, ...rest }; };
    fresh(lined(7, 2)); await until(() => !REMOTE.waiting.size); answer();
    ok('with another item lined up at the computer, from that one, as Next does there', state.openItem === kid(2) && !REMOTE.lined && await press() === `next --aim ${uid(2)}`); answer(); await stepped();
    fresh(cleared(null).parts); await until(() => !REMOTE.waiting.size); answer(); ok('and before anything has been shown, from the first song', state.openItem === kid(2)); upAt(2);

    state.smooth = smooth; F.snapshot = snap0; answer(); REMOTE.socket.close(1006); await until(() => REMOTE.status === 'on' && !!REMOTE.socket, 4000); await wait(60);
  });
  await run('A slide whose things come by clicks', async () => {
    const was = REMOTE.parts.live, tell = async parts => { remoteTake({ type: 'change', version: REMOTE.version + 1, parts }); await wait(120); };
    const song = byId(DOC.songs, HARB().song), at = song.slides[0], had = at.steps, item = +HARB().num, tab = state.phTab, view = DOC.settings.view;
    const up = (build, more) => tell({ live: { ...was, live: { ...(was.live || {}), song: 'Harbour Lights', id: song.appId, slide: 1, slides: song.slides.length, kind: 'song' }, live_item: item, words_hidden: false, build, builds: 3, thumb: '/thumb/7f6a1c2e-0000-4000-8000-000000000001/usual/0123456789abcdef000' + build + '.jpg', next: build < 3 ? { kind: 'build' } : { kind: 'slide', title: 'Harbour Lights', group: 'Chorus', words: 'Steady' }, ...more } });
    const key = () => all('[data-a="showAll"]').find(e => e.getClientRects().length), tag = () => (all('.pn-st, .sh-b.steps').find(e => e.getClientRects().length) || { textContent: '' }).textContent, brings = () => q('#pnNext').textContent;
    try {
      at.steps = 3; state.phFrom = null; DOC.settings.view = 'grid'; await up(0);      // the slides as pictures: Table and Easy have no tags
      if (phNew()) click('phTab:playlist'); A.openItem([HK()]); render(); await wait(150);
      ok(`its tag says at which step it is (${tag()})`, tag() === '0 of 3');
      ok('the slide that is up has the picture of its step', state.on.slide.img.endsWith('0000.jpg') && stepSays().of === 3);
      if (phNew()) ok(`Next says the step it brings (${brings()})`, brings() === 'Step 1 of 3');
      ok('Show All is there, large enough for a finger on a phone', !!key() && (!phNew() || box(key()).height >= 44));
      if (phNew()) ok('and stands far from Next', innerHeight < 600 || box(key()).bottom + 100 < box(q('.mobilebar .nextbtn')).top);
      const i = REMOTE.sent.length; click(key()); await wait(60); ok(`it asks the app for all of the slide (${sentSince(i).join('|')})`, sentSince(i).includes('show-all'));
      await up(2); ok('the tag and Next go along', tag() === '2 of 3' && (!phNew() || brings() === 'Step 3 of 3') && !!key());
      for (const [l, says] of [['de', 'Schritt 3/3'], ['es', 'Paso 3 de 3'], ['ru', 'Шаг 3 из 3'], ['uk', 'Крок 3 із 3']]) { await UI.set(l); if (phNew()) phNextDraw(); await wait(60); ok(`in the page’s language too (${l}: ${tag()} · ${key().textContent})`, !/ of /.test(tag()) && key().textContent !== 'Show All' && (!phNew() || brings() === says) && key().scrollWidth <= key().clientWidth + 1); }
      ok('Russian counts as it speaks', (UI.set('ru'), ['1 step', '3 steps', '7 steps', '11 steps', '21 steps'].map(UI.say).join() === '1 шаг,3 шага,7 шагов,11 шагов,21 шаг')); await UI.set('en'); await wait(60);
      await up(3); ok('with all of it there Show All goes, and Next names the next slide', !key() && tag() === '3 of 3' && (!phNew() || /^Chorus/.test(brings())));
      if (phNew()) { await up(3, { next: { kind: 'build' } }); ok(`while something of the last step waits, Next names that step (${brings()})`, brings() === 'Step 3 of 3'); }
      await tell({ live: { ...was, live: null, live_item: null, build: 0, builds: 0, thumb: null, next: null } }); ok(`off the screens it says how many it has (${tag()})`, tag() === '3 steps' && !key());
    } finally { at.steps = had; DOC.settings.view = view; await UI.set('en'); await tell({ live: was }); if (phNew()) { A.pnBack(); click('phTab:' + tab); } await wait(80); }
  });
  await run('A slide with no section name', async () => {
    const on = state.on, line = () => q('.readout .l1').textContent, slide = { ...on.slide, group: '' };
    state.on = { ...on, group: 'Verse 1', title: 'Sermon' }; render(); ok('with one, the line under the preview says it before the title', line() === 'Verse 1 · Sermon');
    state.on = { ...on, slide, group: '', title: 'Sermon' }; render(); ok('without one, the title stands alone, with no dot before it', line() === 'Sermon');
    state.on = on; render();
  });
  await run('The phone: long words fit their keys in every language', async () => {
    if (!(document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches)) return;      // the phone view only
    // a name is cut when its words run past the key it is on (German, Spanish, Russian and Ukrainian are longer than English)
    const cut = () => all('#phLive .layer .nm, #phLive .ph-open .nm, .ph-nav button').filter(e => e.getClientRects().length).filter(e => {
      const b = (e.closest('button') || e).getBoundingClientRect(), r = document.createRange(); r.selectNodeContents(e); const t = r.getBoundingClientRect();
      return t.width > 0 && (t.right > b.right + 1 || t.left < b.left - 1 || e.scrollWidth > e.clientWidth + 1); }).map(e => e.textContent.trim());
    click('phTab:live'); await wait(60);
    for (const l of ['de', 'es', 'ru', 'uk']) { UI.set(l); await wait(60); const bad = cut(); ok(`in ${l}, every name on the Screen tab and in the tabs is whole` + (bad.length ? ` (cut: ${bad.join(', ')})` : ''), !bad.length); }
    UI.set('en'); await wait(30); click(phHome); await wait(30);
  });
  await run('The phone: Slide, Media and Announcements are rows with a Clear key, like Messages', async () => { if (phNew()) return;      // those rows are Details there, checked with More
    if (!(document.body.classList.contains('ph2') && matchMedia(PH_QUERY).matches)) return;      // the phone view only
    const i = REMOTE.sent.length; click('phTab:live'); await wait(60);
    ok('opening the Screen tab sends nothing', REMOTE.sent.length === i);
    const shown = () => all('#phLive .ph-layers .layer').filter(e => e.getClientRects().length), box = q('#phLive .ph-layers'); let rows = shown();
    ok('there are three of them, each as wide as the column', rows.length === 3 && !!box && rows.every(r => r.getBoundingClientRect().width > box.getBoundingClientRect().width - 2));
    ok('each says Clear on its key, as the Messages row does', rows.length === 3 && rows.every(r => { const k = r.querySelector('.ph-act'); return !!k && k.textContent.trim() === 'Clear'; }));
    const spoken = keys => keys.map(k => (k.getAttribute('aria-labelledby') || '').split(' ').map(id => ((id && document.getElementById(id)) || {}).textContent || '').join(' ')).join();      // what a screen reader calls each key
    ok('and is called by its row’s name too, for a screen reader', spoken(rows.map(r => r.querySelector('.ph-act'))) === 'Clear Slide,Clear Media,Clear Announcements');
    { const had = [state.message, state.propsOn, state.audio.playing]; state.message = state.message || 'one'; state.propsOn = ['one']; state.audio.playing = true; phLiveDraw();
      const said = spoken(all('#phLive .ph-clr')); [state.message, state.propsOn, state.audio.playing] = had; phLiveDraw();
      ok('and so are the Clear keys of Messages, Props and Audio while they are on', said === 'Clear Messages,Clear Props,Clear Audio'); }
    rows = shown(); ok('drawn again, the three rows are there', rows.length === 3 && rows.every(r => r.isConnected));
    const off = rows.filter(r => !r.classList.contains('on')), lit = rows.find(r => r.classList.contains('on'));
    ok('one with nothing on screen is dimmed, and can still be tapped', off.length > 0 && off.every(r => { const k = r.querySelector('.ph-act'); return !k.disabled && !!k.dataset.a && +getComputedStyle(k).opacity < 1; }));
    const light = c => { const [r, g, b] = (c.match(/[\d.]+/g) || []).map(Number); return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255; };      // rough, enough to tell bright from grey
    ok('and its name is still easy to read', off.every(r => { const nm = r.querySelector('.nm'), st = getComputedStyle(nm); return +getComputedStyle(r).opacity === 1 && +st.opacity === 1 && light(st.color) > 0.6; }));
    ok('every row is at least 44 px high', rows.every(r => r.getBoundingClientRect().height >= 44 && r.querySelector('.ph-act').getBoundingClientRect().height >= 44));
    if (lit) { const key = lit.querySelector('.ph-act'), k = (key.dataset.a || '').split(':')[1], i = REMOTE.sent.length; click(lit.querySelector('.nm')); click(lit); await wait(60);
      ok('a tap on a lit row’s name, or beside its key, clears nothing', REMOTE.sent.length === i);
      const j = REMOTE.sent.length; click(key); await wait(60);
      ok('its Clear key sends the same clear as before', REMOTE.sent.slice(j).some(a => a[0] === 'clear' && a[1] === k)); }
    else ok('the sample has something on screen', false);
    click(phHome); await wait(30);
  });
  await run('Hide the Words and Show Again', async () => {
    // Whatever key they are on: the app is asked, and the page's own picture waits for it
    const sock = REMOTE.socket, was = state.on, last = state.lastOff, shows = JSON.stringify(state.on || null); let i = REMOTE.sent.length, stopped = 0;
    const press = { preventDefault: () => { stopped++; } };
    ok('the app is asked, once each, and the key does nothing else', runKeyAction('hideWords', press) === true && runKeyAction('showAgain', press) === true && sentSince(i).join() === 'words hide,words show' && stopped === 2);
    ok('the page’s picture is not changed by the press', state.on === was && JSON.stringify(state.on || null) === shows && state.lastOff === last);
    const no = 'Nothing is on screen.'; sock.send = text => { const m = JSON.parse(text); sock.emit(JSON.stringify({ type: 'reply', id: m.id, reply: { ok: false, text: no } })); };
    try { const r0 = refusals; runKeyAction('hideWords'); await until(() => refusals > r0);
      ok('a refusal is said in the app’s own words, and the picture stays', refusals === r0 + 1 && q('#hint').textContent.includes(no) && state.on === was && JSON.stringify(state.on || null) === shows); }
    finally { delete sock.send; }
    // Done: once the app says the words are hidden, the page stops showing them, until they are back
    const live = REMOTE.parts.live, drawn = () => { const box = document.createElement('div'); put(box, screenHTML(null)); return box.querySelector('.lv-slide'); };
    const tell = async more => { remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...live, ...more } } }); await wait(60); };
    try { await tell({ words_hidden: false }); const line = slideWords(state.on.slide).trim().split('\n')[0], before = drawn();
      ok('with the words on screen the page shows the app’s picture of the slide', !!line && !state.on.hidden && !!before.querySelector('.sl-img') && before.textContent.includes(line));
      await tell({ words_hidden: true }); const after = drawn();
      ok('once they are hidden, neither that picture nor the words are drawn', state.on.hidden === true && !!after && !after.querySelector('.sl-img') && !after.textContent.includes(line));
      await tell({ words_hidden: false }); ok('and shown again, both are back', !state.on.hidden && !!drawn().querySelector('.sl-img') && drawn().textContent.includes(line)); }
    finally { await tell({}); }
    ok('hiding the words is never held back by a press not answered yet, as a Clear isn’t; showing them is', takesOff(['words', 'hide']) && !takesOff(['words', 'show']));
    i = REMOTE.sent.length; runKeyAction('clearAll'); ok('the other keys go on as before', sentSince(i).join() === 'clear all');
  });
  await run('The slide face', async () => {
    const FACES = ['400 normal', '700 normal', '400 italic', '700 italic'];      // the slide face's four files, each fetched (a refusal by the page's policy rejects)
  const facesLoaded = () => Promise.all(FACES.map(f => { const [w, st] = f.split(' '); return document.fonts.load(`${st === 'italic' ? 'italic ' : ''}${w} 40px "SoftPresenter Sans"`).then(r => r.length === 1, () => false); }));
    const got = await facesLoaded(); ok('its four files load from beside the page, under the app’s policy', got.every(Boolean));
  });
  await run('A press on a network that went silent', async () => {
    // A phone's Wi-Fi can go silent with nobody told: what is pressed then comes to the computer when it is back, up to a minute later.
    // The app refuses what says it was pressed too long ago. Here: each press says so, on the app's clock, and the page notices the silence.
    if (REMOTE.status !== 'on') { REMOTE.hold = false; remoteConnect(); } await until(() => REMOTE.status === 'on' && !REMOTE.waiting.size); await stepped();
    const sock = REMOTE.socket, real = sock.send.bind(sock), got = []; let silent = true;
    sock.send = text => { const m = JSON.parse(text); if (m.type !== 'command' || !['next', 'clear', 'audience', 'songs', 'message'].includes(m.args[0])) return real(text); got.push(m); if (!silent) remoteTake({ type: 'reply', id: m.id, reply: { ok: true, text: '', data: { at_end: true } } }); };
    const answer = m => remoteTake({ type: 'reply', id: m.id, reply: { ok: true, text: '', data: { at_end: true } } }), press = async () => { const i = got.length; REMOTE.lastStep = 0; step(1); await wait(5); return got[i]; };
    const beat = now => remoteTake({ type: 'beat', now }), near = (a, b) => Math.abs(a - b) < 400, HOUR = 3600000, now0 = Date.now();
    REMOTE.clock = null; silent = false;
    ok('before the app has said its time, a press says none', !('sent' in await press()));
    beat(Date.now() - 2 * HOUR); ok('a press says when it was pressed, on the app’s clock, whatever this one’s says', near((await press()).sent, Date.now() - 2 * HOUR));
    REMOTE.heard -= 60000; beat(Date.now() - 2 * HOUR - 20000); ok('a beat held up for 20 seconds on its way doesn’t make the next press look old', near((await press()).sent, Date.now() - 2 * HOUR));
    beat(Date.now() - 5 * HOUR); ok('the computer’s clock set back is followed', near((await press()).sent, Date.now() - 5 * HOUR));
    remoteTake({ type: 'reply', id: -1, now: Date.now() + HOUR, reply: { ok: false, text: 'x', data: { late: true } } });
    ok('and one set forward, from the refusal of the press before: the next one is right', near((await press()).sent, Date.now() + HOUR));
    { remoteSend(['songs'], true); await wait(5); ok('what only reads says no time', !('sent' in got[got.length - 1])); }

    silent = true; const first = await press(); await wait(500); const t2 = Date.now(), none = await press();
    ok('a Next pressed before the answer waits here', !!first && !none && REMOTE.stepAgain === 1 && q('#rmAway').hidden);
    await wait(1000); answer(first); await wait(20); const second = got[got.length - 1];
    ok('once sent, it says when it was pressed, not when it was sent', second !== first && near(second.sent, t2 + HOUR));
    answer(second); await wait(20);

    const slow = await press(); await press(); const n0 = got.length; const at = REMOTE.stepAgainAt; REMOTE.stepAgainAt = at - 3100; answer(slow); await wait(20);
    ok('one that waited longer than the app takes a press for is dropped', at > now0 && got.length === n0 && !REMOTE.stepAgain);

    const lost = await press(); await press(); await wait(5200); ok('five seconds without an answer, as long as a video input may take: nothing is said yet', q('#rmAway').hidden);
    await wait(1100); const band = q('#rmAway');
    ok('after six the page says that it waits for the app, and goes grey', !band.hidden && /Waiting for SoftPresenter/.test(band.textContent) && document.body.classList.contains('rm-away') && REMOTE.status === 'on');
    const n1 = got.length, r1 = refusals; await press(); A.out(['audience']); await wait(20);
    ok('and takes no more presses: Next and the screens’ keys are refused, none sent or kept', got.length === n1 && !REMOTE.stepAgain && refusals === r1 + 2 && REMOTE.waiting.size === 1);
    { const at = got.length, off = k => got.slice(at).filter(m => m.args.join(' ') === 'clear ' + k && near(m.sent, Date.now() + HOUR)).length;
      A.clear(['all']); A.clear(['slide']); A.clear(['media']); A.clear(['announcements']); runKeyAction('clearAll'); runKeyAction('clearSlide'); await wait(20);
      ok('but Clear All, Clear Slide, Clear Media and the rest are sent, from the page and the keyboard, however many wait', off('all') === 2 && off('slide') === 2 && off('media') === 1 && off('announcements') === 1 && refusals === r1 + 2 && !band.hidden);
      const s0 = state.message, i = got.length; state.message = DOC.messages[0].id; A.message([DOC.messages[0].id]); state.message = s0; await wait(5); ok('and so is a message’s Hide', got.length === i + 1 && got[i].args.join(' ') === `message hide ${DOC.messages[0].appId || DOC.messages[0].name}`);
      for (const m of got.slice(at)) answer(m); await wait(20); }
    beat(Date.now()); await wait(5); ok('a beat doesn’t end it: the app is there, but the press may still be waiting in it', !band.hidden);
    answer(lost); await wait(20); ok('its answer does, and the press kept before is not sent after it', band.hidden && !document.body.classList.contains('rm-away') && !got.slice(n1).some(m => m.args[0] === 'next'));
    silent = false; ok('and Next goes again', !!await press()); silent = true;

    // dead: the browser says so only when the network is back
    const gone = await press(), dead = remoteSend(['clear', 'all']); let closed = 0; sock.close = () => { closed++; }; const r2 = refusals; REMOTE.lastBeat = Date.now() - 31000; remoteWatch(); await wait(20);
    ok('with no beat for 30 seconds the page says at once that it isn’t connected, not when the browser says it is closed', closed === 1 && REMOTE.socket !== sock && !band.hidden && /Not connected/.test(band.textContent) && refusals === r2 + 2 && !(await dead).ok);
    ok('and it connects again without waiting for that', await until(() => REMOTE.status === 'on' && REMOTE.socket && REMOTE.socket !== sock && band.hidden));
    const v = REMOTE.version; sock.dispatchEvent(new MessageEvent('message', { data: JSON.stringify({ type: 'change', version: 9999, parts: {} }) })); sock.dispatchEvent(new CloseEvent('close', { code: 1006 })); await wait(20);
    ok('what still comes from the old connection is not listened to', !!gone && REMOTE.version === v && REMOTE.status === 'on');
    { const s = REMOTE.socket; let shut = 0; Object.defineProperty(s, 'readyState', { get: () => 0 }); s.close = () => { shut++; }; REMOTE.status = 'lost'; REMOTE.since = Date.now() - 11000; remoteWatch();
      ok('a connection that doesn’t open for ten seconds is asked for again', shut === 1 && await until(() => REMOTE.status === 'on' && REMOTE.socket !== s)); }
    const hellos = [], sendF = FixtureSocket.prototype.send; FixtureSocket.prototype.send = function (text) { const m = JSON.parse(text); if (m.type === 'hello') hellos.push(m.page); return sendF.call(this, text); };
    // Disconnect at the computer while the network was silent: said only on the connection let go of, after the page has connected again
    { const old = REMOTE.socket; old.close = () => {}; REMOTE.lastBeat = Date.now() - 31000; remoteWatch(); await until(() => REMOTE.status === 'on' && REMOTE.socket !== old); const since = REMOTE.socket;
      old.dispatchEvent(new CloseEvent('close', { code: 4000 })); await wait(700);
      ok('disconnected at the computer meanwhile, the page stays disconnected, its new connection too', REMOTE.status === 'stopped' && !REMOTE.socket && since.readyState === 3 && !q('#rmAway [data-a="remoteAgain"]').hidden);
      click('remoteAgain'); ok('until Connect Again', await until(() => REMOTE.status === 'on' && q('#rmAway').hidden)); }
    REMOTE.socket.close(1006); await until(() => REMOTE.status === 'on' && hellos.length === 3); FixtureSocket.prototype.send = sendF;
    ok('connecting by itself it says the same name, by which the app tells it that it was disconnected; after Connect Again another', hellos.length === 3 && hellos.every(p => /^\w{8,64}$/.test(p)) && hellos[0] !== hellos[1] && hellos[1] === hellos[2]);
    await until(() => !REMOTE.waiting.size);
  });
  await run('Back after the phone’s lock', async () => {
    // The page's timers stand still while a phone is locked, and nobody tells it that its connection died meanwhile.
    if (REMOTE.status !== 'on') { REMOTE.hold = false; remoteConnect(); } await until(() => REMOTE.status === 'on' && !REMOTE.waiting.size);
    const Real = FixtureSocket, made = []; let net = 'up';      // up: a new connection opens; refused: it is closed before it opens; silent: nothing is ever heard of it
    FixtureSocket = class extends Real {
      constructor() { super(); made.push(this); if (net === 'up') return; const how = net; let st = 0; this.shutOut = true;
        Object.defineProperty(this, 'readyState', { get: () => st, set: v => { if (v === 3) st = 3; } }); if (how === 'refused') setTimeout(() => this.close(1006), 5); }
      dispatchEvent(e) { return this.shutOut && e.type === 'open' ? true : super.dispatchEvent(e); } };
    const wake = (type = 'visibilitychange') => type === 'visibilitychange' ? document.dispatchEvent(new Event(type)) : type === 'pageshow' ? window.dispatchEvent(new PageTransitionEvent(type, { persisted: true })) : window.dispatchEvent(new Event(type));
    const dead = () => { const ws = REMOTE.socket; ws.send = () => {}; ws.emit = () => {}; return ws; }, back = ws => REMOTE.status === 'on' && !!REMOTE.socket && REMOTE.socket !== ws;
    const one = () => made.filter(x => x.readyState !== 3).length <= 1, took = async (f, ms) => { const t = Date.now(); return await until(f, ms) ? Date.now() - t : Infinity; };
    try {
      { const ws = REMOTE.socket, sends = []; ws.send = text => { sends.push(JSON.parse(text)); return Real.prototype.send.call(ws, text); };
        for (let n = 0; n < 5; n++) wake(); await wait(1800); wake('online'); await wait(100); delete ws.send;
        const asked = sends.filter(m => m.type === 'beat');
        ok('a connection that lives is asked once each time, with something that changes nothing, and kept', asked.length === 2 && asked.every(m => m.id > 0) && REMOTE.socket === ws && !made.length && REMOTE.status === 'on'); }
      for (const type of ['visibilitychange', 'online', 'pageshow']) { await until(() => !REMOTE.waiting.size); await wait(100); const ws = dead(); REMOTE.lastBeat = Date.now(); wake(type); const t = await took(() => back(ws), 2600);
        ok(`a connection that died is noticed in a second and a half (${type})`, t > 1200 && t < 2300 && ws.readyState === 3 && one()); await until(() => back(ws)); }      // one noticed late is red here, and not in what comes after
      { // the app stands still: the connection answers, a Next sent does not
        await until(() => !REMOTE.waiting.size); await wait(100); const ws = REMOTE.socket; let said = null; ws.send = text => { if (JSON.parse(text).type === 'beat') Real.prototype.send.call(ws, text); };
        remoteSend(['next'], true).then(r => { said = r; }); wake(); await wait(3300);
        ok('an app that stands still keeps its phones, and a Next sent isn’t said to have failed', REMOTE.socket === ws && !made.some(x => x.shutOut) && said === null && REMOTE.status === 'on');
        delete ws.send; for (const [id, done] of REMOTE.waiting) { done({ ok: true, text: 'Done.' }); REMOTE.waiting.delete(id); } }
      { // what was on its way before the lock is read on waking, from a connection that has died since
        const ws = dead(); wake(); await wait(300); ws.dispatchEvent(new MessageEvent('message', { data: JSON.stringify({ type: 'beat', now: Date.now() }) }));
        await wait(1500); const kept = REMOTE.socket === ws; ok('something else heard buys a second and a half more, not a living connection', kept && await until(() => back(ws), 2600)); }
      { const ws = dead(), was = Object.getOwnPropertyDescriptor(document, 'visibilityState'), n = made.length; Object.defineProperty(document, 'visibilityState', { value: 'hidden', configurable: true });
        try { wake(); await wait(1800); ok('going out of sight asks nothing and drops nothing', REMOTE.socket === ws && made.length === n); } finally { if (was) Object.defineProperty(document, 'visibilityState', was); else delete document.visibilityState; }
        REMOTE.retry = 8000; REMOTE.since = Date.now() - 60000; ws.close(1006); await wait(100); wake();
        ok('waiting eight seconds for its next try, it tries at once', await took(() => back(ws), 1000) < 400 && made.length === n + 1 && one()); }
      { net = 'refused'; REMOTE.since = Date.now() - 60000; REMOTE.socket.close(1006); const n = made.length; for (let k = 0; k < 60; k++) { wake(); await wait(50); }
        ok('shown and hidden quickly it tries no more than once a second', made.length - n >= 2 && made.length - n <= 5 && one());
        net = 'up'; await until(() => REMOTE.status === 'on', 9000); }
      { net = 'silent'; REMOTE.since = Date.now() - 60000; const n = made.length, ws = REMOTE.socket; REMOTE.retry = 8000; ws.close(1006); wake(); await wait(100); const first = REMOTE.socket;
        await wait(2300); ok('a try that hangs after waking is given up in two seconds, and the next one sent', made.length === n + 2 && first.readyState === 3 && one());
        await wait(2000); const third = REMOTE.socket; await wait(2300);
        ok('the third has its usual time, for a slow network', made.length === n + 3 && REMOTE.socket === third && third.readyState === 0);
        net = 'up'; third.close(1006); await until(() => REMOTE.status === 'on', 9000); }
      { // a room phone asks whether it is still known before it tries again: that goes first
        const ws = REMOTE.socket, n = made.length; REMOTE.socket = null; REMOTE.status = 'lost'; let stopped = 0; REMOTE.asking = { since: Date.now(), stop: { abort: () => { stopped++; } } };
        wake(); await wait(100); const young = stopped; REMOTE.asking.since -= 60000; wake(); await wait(100);
        ok('a room phone’s own question goes before a try, and one left from before the lock is given up', made.length === n && young === 0 && stopped === 1);
        REMOTE.asking = null; REMOTE.socket = ws; REMOTE.status = 'on'; renderTop(); }
      { const n = made.length; REMOTE.socket.close(4000); await wait(50); wake(); await wait(1200); ok('disconnected at the computer, it stays so', made.length === n && REMOTE.status === 'stopped'); click('remoteAgain'); await until(() => REMOTE.status === 'on'); }
    } finally { FixtureSocket = Real; net = 'up'; if (REMOTE.status !== 'on') { REMOTE.status = 'connecting'; if (!REMOTE.socket) remoteConnect(); await until(() => REMOTE.status === 'on', 9000); } }
    await until(() => !REMOTE.waiting.size);
  });
  await run('Pictures, videos and video inputs from this device', async () => {
    const X = window.XMLHttpRequest, pick = window.pickFiles, wasBin = REMOTE.parts.bin, wasInputs = REMOTE.parts.inputs, posts = [];
    const change = parts => remoteTake({ type: 'change', version: REMOTE.version + 1, parts });
    let answers = [], hold = null, sentWhole = null;
    window.XMLHttpRequest = class { constructor() { this.upload = {}; this.headers = {}; } open(m, path) { this.path = path; } setRequestHeader(k, v) { this.headers[k] = v; }
      send(body) { posts.push({ path: this.path, headers: this.headers, body }); const done = () => { this.responseText = JSON.stringify(answers.shift()); this.onload(); };
        if (this.path.endsWith('?check')) setTimeout(done, 5); else { this.upload.onprogress({ loaded: 50, total: 100 }); hold = done; sentWhole = () => this.upload.onload(); } } };
    window.pickFiles = (accept, done) => done([new File([new Uint8Array(200)], 'Sunday sky.png'), new File([new Uint8Array(9)], 'Notes.pdf')]);
    try {
      answers = [{ ok: true, text: '' }, { ok: false, text: 'Notes.pdf is not a picture.' }, { ok: true, text: 'Added Sunday sky.png to the media bin.' }];
      const r0 = refusals; A.addMedia([]);
      ok('a file is asked about first, by its name, its size and its first bytes alone', await until(() => posts.length === 2) && posts[0].path === '/api/media/upload?check' && posts[0].headers['X-SP-Name'] === 'Sunday%20sky.png' && posts[0].headers['X-SP-Size'] === '200' && posts[0].body.length === 64);
      ok('then sent whole, with a tile that says how much has gone', posts[1].path === '/api/media/upload' && posts[1].body.size === 200 && all('.bin .clip').some(e => e.disabled && /50%/.test(e.textContent) && /Sunday sky/.test(e.textContent)));
      const answer = hold; sentWhole(); ok('the next is asked about while the app still reads the first', await until(() => posts.length === 3 && refusals === r0 + 1) && REMOTE.uploads.length === 1);
      answer(); ok('one the app refuses is said, and never sent', posts[2].path.endsWith('?check') && !REMOTE.uploads.length && !all('.bin .clip').some(e => /50%/.test(e.textContent)));
    } finally { window.XMLHttpRequest = X; window.pickFiles = pick; }
    const items = ((wasBin || {}).items || []), sky = { id: 'sentsky', number: 90, name: 'Sky.png', kind: 'picture', poster: null, loop: true, fit: 'fill', sent: true }, cam = { id: 'camtile', number: 91, name: 'Camera 1', kind: 'input', poster: null, input: { id: 'in01', name: 'Camera 1', computer: 'STREAM-PC' } };
    change({ bin: { ...wasBin, by_id: true, items: [...items, sky, cam] }, inputs: { ndi: 'found', sources: [{ id: 'in02', source: 'STREAM-PC (Camera 2)', name: 'Camera 2', computer: 'STREAM-PC' }] } });
    ok('an input’s tile the app doesn’t find now says it isn’t sending', !!q('.clip[data-a="media:camtile"].ndi-off'));
    const del = id => M.media([id]).find(x => x && x.t === 'Delete…').f();
    // Delete asks the app, which answers with its question (what still uses it, and whether its file goes) and a token; the yes sends that back
    const sock = REMOTE.socket, real = sock.send.bind(sock), got = [], asked = 'Delete “Sky.png” from the media bin? Still used: 2 songs. It was sent from the phone remote, so its file is deleted too. This can’t be undone.';
    sock.send = text => { const m = JSON.parse(text); if (m.type !== 'command' || m.args[1] !== 'delete') return real(text); got.push(m); };
    try {
      del('sentsky'); ok('Delete asks the app, by the item’s id, with no yes of its own', got.length === 1 && got[0].args.join(' ') === 'media delete sentsky' && !got[0].ask && !state.sheet);
      remoteTake({ type: 'reply', id: got[0].id, reply: { ok: false, text: asked, data: { ask: { question: asked, yes: 'Delete', token: 'tok1' } } } });
      ok('and shows its question once, with where it is still used', await until(() => !!state.sheet) && /Still used: 2 songs/.test(q('#sheet').textContent) && /file is deleted too/.test(q('#sheet').textContent));
      click([...q('#sheet').querySelectorAll('button')].find(b => b.textContent === 'Delete'));
      ok('the yes sends it again with the app’s token, changing nothing here', await until(() => got.length === 2) && got[1].ask === 'tok1' && DOC.media.some(m => m.id === 'sentsky'));
      remoteTake({ type: 'reply', id: got[1].id, reply: { ok: true, text: 'Deleted Sky.png from the media bin, and its file from this computer.' } });
      await wait(5); const r0 = refusals; del('sentsky'); remoteTake({ type: 'reply', id: got[2].id, reply: { ok: false, text: '“Sky.png” is on the screens now. Take it off first, then delete it.' } });
      ok('one on the screens is refused in the app’s words, with no question', await until(() => refusals === r0 + 1) && !state.sheet);
    } finally { delete sock.send; }
    let i = REMOTE.sent.length;
    A.addInput([]); await wait(20);
    ok('Add Video Input asks the app to look, and shows what is on the network, never a camera of the app’s computer', sentSince(i).includes('inputs') && all('#sheet .ndi-card').length === 1 && /Camera 2/.test(q('#sheet .ndi-card').textContent) && !/capture card/.test(q('#sheet').textContent));
    click('inputPick:in02'); ok('and a click adds it by the app’s id for it', sentSince(i).includes('media input add in02') && !state.sheet);
    change({ inputs: { ndi: 'found', sources: [] } }); A.addInput([]); ok('with none it says only what a page can add', /sending over NDI shows here/.test(q('#sheet').textContent) && !/capture card/.test(q('#sheet').textContent)); closeSheet();
    change({ bin: wasBin, inputs: wasInputs || { ndi: 'looking', sources: [] } });
  });
  await run('A file found bad after its answer', async () => {
    // Past 20 seconds the answer says it is still being read; one that turns out unreadable is in the box's notices, which come to every page
    const was = REMOTE.parts.notices, bad = 'Sunday.mp4: this video couldn’t be read.', change = notices => remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { notices } });
    change([...(was || []), { id: 990001, kind: 'trouble', text: bad, time: Math.floor(Date.now() / 1000), seen: false }]);
    ok('it is in the page’s notices, unseen, by its name and with why', await until(() => NOTES.some(n => n.text === bad && n.kind === 'trouble' && !n.seen)));
    A.notesOpen(); ok('and the list shows it', await until(() => q('#notesPanel') && q('#notesPanel').textContent.includes(bad))); A.notesOpen();
    change(was || []);
  });
  await run('The main computer takes the room', async () => {
    const was = REMOTE.you, live = REMOTE.parts.live, led = on => remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live: { ...live, room: { connected: on, following: true, main: 'Hall Mac' } } } });
    const here = location.pathname + location.search + location.hash, band = q('#rmAway'), said = 'The main computer is in control of this room.';
    try {
      led(true); await wait(20); ok('a page signed in with the password, which still acts, is told nothing', band.hidden);
      REMOTE.you = { ...(was || {}), role: 'room', room: 'Hall' }; history.replaceState(null, '', here + (here.includes('?') ? '&' : '?') + 'role=room&room=Hall'); led(true); await until(() => !band.hidden);      // the sample page takes its role from its address, the served one from the app
      ok('the room phone is told that the main computer has the room, with nothing grey and no key', !band.hidden && band.querySelector('span').textContent === said && !document.body.classList.contains('rm-away') && q('#rmAway [data-a="remoteAgain"]').hidden);
      led(false); await until(() => band.hidden); ok('until the main has gone', band.hidden);
    } finally { REMOTE.you = was; history.replaceState(null, '', here); remoteTake({ type: 'change', version: REMOTE.version + 1, parts: { live } }); }
  });
  const pre = document.createElement('pre'); pre.id = 'remotetest';
  pre.style.cssText = 'position: fixed; inset: 0; z-index: 99999; margin: 0; padding: 20px; overflow: auto; background: #111; color: #eee; white-space: pre-wrap; font: 14px/1.5 monospace';      // over the page, to be read
  pre.textContent = `REMOTETEST ${ONLY.length ? 'ONLY-SOME ' : ''}checks=${n} fails=${fails.length} errors=${ERRORS.length} refused=${REFUSED.length} ${fails.concat(ERRORS, REFUSED).join(' | ')}`;
  document.body.appendChild(pre);
  fetch('/checked', { method: 'POST', body: pre.textContent }).catch(() => {});      // to checks.py, when it is the one that opened the page
})();
