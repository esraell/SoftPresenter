// Settings: a page of its own behind the gear. The on-screen column stays.
'use strict';

VIEWS.settings = { left: renderSettingsLeft, centre: renderSettings };
// Regrouped by what the operator came to do (the owner, 25 November: "when i open the general tab it says, this is too much";
// "yes lets regroup"). The room: what shows and sounds. On screen: how slides look and behave. Connect: other services,
// assistants and phones. Advanced: the rest, out of everyone else's way. General and Integrations' long lists are gone.
const GROUPS = [['The room', ['Screens', 'AirPlay', 'Sound']], ['On screen', ['Slides', 'Groups', 'Language']], ['Connect', ['Integrations', 'AI assistants', 'Phone remote']], ['Advanced', ['Keys', 'Command line', 'Song files', 'About', 'Coverage']]];
const SECTIONS = GROUPS.flatMap(g => g[1]), SEC_WAS = { General: 'Slides', 'Web control': 'Phone remote', 'Phone Screens': 'AirPlay' };
const UI_LANG_OWN = { en: 'English', de: 'Deutsch', es: 'Español', ru: 'Русский', uk: 'Українська' };      // the app's order
// What a row says at its end, so a problem shows before anything is opened: [words, lit]
const secState = x => { const st = DOC.settings;
  if (x === 'Screens') { const n = DOC.screens.filter(goingOut).length; return [`${n} of ${DOC.screens.length} on`, n > 0]; }
  if (x === 'AirPlay') return [mirrorSet().on ? 'On' : 'Off', mirrorSet().on];
  if (x === 'Slides') return [st.transition.kind, false];
  if (x === 'Language') return [UI_LANG_OWN[st.uiLang] || 'Auto', false];
  if (x === 'Integrations') { const n = [...INTEGRATIONS, ...DEVICES].filter(i => integState(i).tone === 'on').length; return [`${n} connected`, n > 0]; }
  if (x === 'AI assistants') return [{ off: 'Off', prep: 'Can prepare', run: 'Runs screens' }[mcpLevel()], mcpLevel() !== 'off'];
  if (x === 'Phone remote') { const r = rmSet(); const n = r.pages.filter(g => !deckDevs().some(d => d.name === g.name)).length; return [st.remote ? `${n} ${n === 1 ? 'person' : 'people'}` : 'Off', !!st.remote]; }      // people at pages; a Stream Deck isn't one
  return null; };
// Phone remote, as the app has it (remote.rs, redrawn 26 November): one password; devices remembered until forgotten; the pages
// open now. The words are the app's own (remote.*), so its tables already carry them. Times are minutes ago, for the sample.
const rmSet0 = () => DOC.settings.rm || (DOC.settings.rm = { password: true, short: false, wrong: 0, port: '4316', name: 'church-mac.local', ip: '192.168.1.20',
  fingerprint: '3F:A2:91:0C:7E:55:D4:18:B6:2A:E0:73:9C:41:F8:06:5B:C3:27:9A:D1:64:0E:BF:82:4C:13:F5:A7:68:2D:90',
  pages: [{ id: 1, name: 'Safari on an iPhone', ip: '192.168.1.31', since: 3 }, { id: 2, name: 'Chrome on a Mac', ip: '192.168.1.44', since: 26 }],
  devices: [{ id: 'k3f9', name: 'Safari on an iPhone', first: '24 Nov 2026', last: 3, ip: '192.168.1.31' }, { id: 'p7a2', name: 'Chrome on a Mac', first: '25 Nov 2026', last: 26, ip: '192.168.1.44' }, { id: 'w1c8', name: 'Safari on an iPad', first: '20 Nov 2026', last: 60 * 24 * 2, ip: '192.168.1.52' }] });
// Stream Deck and Companion pair with a code and are remembered in the same list as the pages (one list, shown in two places:
// Settings › Phone remote, and the Stream Deck and Companion card). kind: 'paired' for those; role: 'show' runs the show only
// (the app's Buttons role), 'all' is what a signed-in page has. A page has no kind and may do everything.
const rmSet = () => { const r = rmSet0(); if (!r.deck) { r.deck = true; r.devices.push({ id: 'c5d1', kind: 'paired', role: 'show', name: 'Companion on studio-pc', first: '27 Nov 2026', last: 2, ip: '192.168.1.60' },
  { id: 's8e4', kind: 'paired', role: 'all', name: 'Stream Deck plugin on a Mac', first: '27 Nov 2026', last: 0, ip: '127.0.0.1' });
    r.pages.push({ id: 3, name: 'Companion on studio-pc', ip: '192.168.1.60', since: 2 }); } return r; };      // a paired device connects as a page does, so it shows under Connected now
const DECK_ROLE = { show: 'Runs the show', all: 'Everything' };
const deckDevs = () => rmSet().devices.filter(d => d.kind === 'paired');
const rmAgo = m => m < 1 ? 'just now' : m < 60 ? `${m} min ago` : m < 60 * 24 ? `${Math.floor(m / 60)} h ago` : `${Math.floor(m / 1440)} days ago`;
const KEYS = [['Space  →', 'Next slide'], ['←', 'Previous slide'], ['↑  ↓', 'The item above or below in the playlist; in Bible, the verse before or after'], ['Home  End', 'First or last slide of the song'], ['Esc', 'Clear all'], ['F2 F3 F4 F5 F6', 'Clear the slide, media, props, audio, message'],
  ['A letter', 'The slide with that hot key, or the group it stands for'], ['/', 'Find a song, a line or a verse'], ['⌘B', 'The Bible page, ready for a reference'], ['⌘Z  ⇧⌘Z', 'Undo and redo'], ['⌘C ⌘X ⌘V', 'Copy, cut and paste slides, or objects in Edit'],
  ['Delete', 'Delete the picked slides, or the picked object in Edit'], ['Arrows', 'Nudge the picked object, in Edit (Shift for one pixel)'], ['T', 'A new text box, in Edit']];

// The fixed keys on Settings › Keys, in the ? list's groups; the rows the table above took (next, previous, the clears) are not here
const KEYS_FIXED = [['Running the slides', [KEYS[2], KEYS[6]]], ['Going places', [KEYS[7], KEYS[8]]],
  ['The live tools', [['⌥1 … ⌥7', 'Open Timers, Messages, Props, Macros, Stage, Audio, VoxLive'], ['then 1 … 9', 'Start that timer, show that message or prop, run that macro, switch the stage to that layout, play that track'], ['⇧⌘M  then 1 … 9', 'Show that picture or video'], ['⇧⌘1  ⇧⌘2', 'Audience screens, stage screens, on or off'], ['⌘O', 'The menu for the slide on screen']]],
  ['Menus and windows', [['↑  ↓', 'Move'], ['→  ←', 'Open a group of choices; go back'], ['Enter', 'Choose'], ['Esc', 'Close']]],
  ['Changing things', KEYS.slice(9)]];
function renderSettingsLeft() {
  put('left', html`<div class="sect"><div class="sect-h"><span class="cap">Settings</span></div>
    ${GROUPS.map(([g, xs]) => html`<div class="st-navg"><span class="cap">${g}</span>${xs.map(x => { const sa = secState(x);
      return html`<button class="rowbtn ${x === state.section ? 'on' : ''}" data-a="section:${x}"><span class="st-ni" aria-hidden="true">${ST_ICON[x] || ''}</span><span class="t">${x}</span>${sa ? html`${sa[1] ? html`<i class="led lit"></i>` : ''}<span class="st-rd mono">${sa[0]}</span>` : ''}</button>`; })}</div>`)}
    <button class="btn sh-add" data-a="report" style="margin-top:14px">Report or Request…</button></div>`);
}
A.section = ([s]) => { state.section = SEC_WAS[s] || s; state.integ = null; render(); };
// why: a reason the row does nothing now; the row is greyed and the reason takes the note's place
const stLine = (label, ctl, note = '', why = '') => html`<div class="${why ? 'sline dis' : 'sline'}"><div><b>${label}</b>${why || note ? html`<span>${why || note}</span>` : ''}</div><div class="ctl">${ctl}</div></div>`;
// A choice among a few, shown: a flat key with its light (lit when chosen), a small picture, a name and a line
const pick = (on, a, pic, name, sub = '') => html`<button class="st-pick ${on ? 'on' : ''}" role="radio" aria-checked="${on ? 'true' : 'false'}" data-a="${a}"><i class="led"></i>${pic}<span class="n">${name}</span>${sub ? html`<span class="s">${sub}</span>` : ''}</button>`;
const APP_VERSION = '0.9.0-dev.16';
const isPrerelease = () => /-/.test(APP_VERSION);      // a version with a pre-release part (-dev.16); a release shows no note      // a development build shows its whole number
// Anonymous reports (the app, 25 November; PRIVACY.md): on unless turned off, but off to start with where the computer's region
// is the EU, the EEA or the UK (?demo=reportseu). The choice, once made, is kept. "See what's sent" shows the next report whole.
const reportsSet = () => DOC.settings.reports || (DOC.settings.reports = { on: !state.reportsEU, startsOff: !!state.reportsEU, id: 'a3f91c07-5d2e-4b6a-9c18-7e40d2b6f1aa' });
const reportsSample = () => JSON.stringify({ id: reportsSet().id, app: APP_VERSION, system: WINDOWS ? 'Windows 11 (26100)' : 'macOS 15.1', computer: { processor: WINDOWS ? 'Intel Core i5-12400' : 'Apple M2', cores: 8, memory_gb: 16, graphics: WINDOWS ? 'Intel UHD Graphics 730' : 'Apple M2', displays: [{ size: '2560x1440', scale: 2, hz: 60 }, { size: '1920x1080', scale: 1, hz: 60 }] },
  screens: { set_up: DOC.screens.length, on: DOC.screens.filter(goingOut).length, to: ['display', 'ndi'] }, language: DOC.settings.uiLang && DOC.settings.uiLang !== 'auto' ? DOC.settings.uiLang : 'en',
  minutes: [{ cpu_pct: 3.1, memory_mb: 412, window_ms: 4.2, screens_ms: 2.8, keys: 14, clicks: 9, on_screen: ['song', 'video_1080p30'] }], events: [{ code: 'slow_frame', ms: 41 }, { code: 'display_plugged_in' }], used: { view_bible: 7, view_edit: 2 }, log: [], crash: null }, null, 2);
const reportsSee = () => html`<details class="st-fold" data-keep="reportsSee" ${{ open: !!state.reportsSee }}><summary data-a="reportsSee">See what’s sent</summary><p class="sc-note">The next report, as it stands now. This is all of it: nothing else is sent with it.</p>
  <div class="st-coderow"><pre class="mono">${reportsSample()}</pre><button class="btn sm" data-a="reportsCopy">${keepWidth(state.reportsCopied ? 1 : 0, ['Copy', 'Copied'])}</button></div></details>`;
A.reportsOn = () => { const sheet = state.sheet; mutate(() => { const r = reportsSet(); r.on = !r.on; }); if (sheet && state.su) suOpen(); };
A.reportsSee = () => { state.reportsSee = !state.reportsSee; };
A.reportsCopy = () => { if (navigator.clipboard) navigator.clipboard.writeText(reportsSample()).catch(() => {}); state.reportsCopied = true; if (state.su && state.sheet) suOpen(); else render(); };
A.reportsReset = () => { mutate(() => { reportsSet().id = 'xxxxxxxx-xxxx-4xxx-8xxx-xxxxxxxxxxxx'.replace(/x/g, () => Math.floor(Math.random() * 16).toString(16)); }); };
// ───── Installing and updating: what the person sees (the app's design, 26 November) ─────
// One state, read by the Updates row, the notices and the demos. Updates never open a window over the show: whatever
// restarts SoftPresenter (Update and Restart, Go Back, Install, Move) is greyed while anything is on screen, and the two
// sheets that offer a proper install are never opened then.
//   phase: idle | checking | downloading (pct) | preparing | ready | installing | updated | wentback | back | failed (why) | apt
//   place: installed | folder (Windows, a copy that isn't installed) | outside (a Mac, not in Applications) | admin (a Mac, no right to write)
const UPD_NEW = '0.9.0-dev.17', UPD_APT = 'sudo apt update && sudo apt install softpresenter';
const updClock = () => { const d = new Date(); return `${d.getHours() % 12 || 12}:${String(d.getMinutes()).padStart(2, '0')}`; };
const updSet = () => DOC.settings.updates || (DOC.settings.updates = { keep: true, atQuit: true });      // both on: the owner's open question 3
const updSt = () => state.upd || (state.upd = { phase: 'idle', pct: 0, why: 'network', at: updClock(), place: 'installed', said: {} });
// Anything on a screen or playing: what the monitor's ON SCREEN counts (a slide, media, props, a message, audio, announcements),
// and a test pattern, live captions or a mirrored phone besides
const updLive = () => anythingOn() || (!!state.test && state.test !== 'off') || !!state.vox || !!state.mirrorDevice;
// once updated, this copy is the new version and the one before it is kept
const updV = () => ({ cur: updSt().phase === 'updated' ? UPD_NEW : APP_VERSION, prev: APP_VERSION });
// Every state the row can be in, for this system: its sentence (t), the line under it (m), its key and what the key does.
// The row draws them all, one seen, so its height is the tallest's and its key the widest's, whatever happens.
function updViews() { const u = updSt(), v = updV(), N = UPD_NEW, C = v.cur, live = updLive();
  const when = u.at ? `Checked at ${u.at}` : 'Not checked yet', wait = live ? { off: true, under: 'Something is on screen' } : {};
  const V = {
    idle: { t: `SoftPresenter ${C} is the newest.`, m: when, key: 'Check Now', a: 'updCheck' },
    // after Cancel the row says so and stays: "is the newest" would be untrue while a newer version exists (the app's port)
    cancelled: { t: 'The update was cancelled.', m: 'What was downloaded has been deleted.', key: 'Check Now', a: 'updCheck' },
    off: { t: 'Updates are checked only when you ask.', m: when, key: 'Check Now', a: 'updCheck' },
    checking: { t: 'Checking…', key: 'Check Now', a: 'updCheck', off: true },
    downloading: { t: `Downloading ${N}… ${u.pct}%`, m: `${Math.round(UPD_MB * u.pct / 100)} of ${UPD_MB} MB. Nothing changes until it is ready.`, bar: u.pct, key: 'Cancel', a: 'updCancel' },
    preparing: { t: `Getting ${N} ready…`, m: live ? 'Waiting until nothing is on screen.' : '' },
    ready: { t: `${N} is ready. ${updSet().atQuit ? 'It goes in when you quit, or now.' : 'It goes in when you choose Update and Restart.'}`, key: 'Update and Restart', a: 'updNow', amber: true, ...wait },      // no second line: What's new still opens this version's notes (the app's port)
    installing: { t: `Updating to ${N}…` },
    updated: { t: `Updated to ${N}.`, m: `${v.prev} is kept until the next update, in case something is wrong.`, key: `Go Back to ${v.prev}`, a: 'updBack', ...wait },
    wentback: { t: `The update to ${N} didn’t start properly. This is ${C} again.`, m: `${N} won’t be tried again. The next version will.`, key: 'Report a Problem', a: 'updReport' },
    back: { t: `This is ${C} again.`, m: `${N} won’t be offered again. The next version will.`, key: 'Report a Problem', a: 'updReport' },
    'failed-network': { t: `${N} couldn’t be downloaded: there is no internet connection.`, m: updSet().keep ? 'SoftPresenter tries again by itself.' : '', key: 'Try Again', a: 'updCheck' },
    // a copy built from the public source finds a newer release but can't download or install it yet (the app, 28 November); this
    // state goes away when such copies can update themselves
    'found-public': { t: `SoftPresenter ${N} is out.`, m: 'This copy can’t update itself yet.', key: 'Open the Download Page', a: 'updPage', amber: true },
    'failed-blocked': { t: `${N} couldn’t be downloaded: this network checks secure connections and blocked it.`, m: 'Try another network, or get it from the download page: softpresenter.com.', key: 'Try Again', a: 'updCheck' },
    'failed-signature': { t: `${N} was refused: it isn’t signed by SoftPresenter.`, m: 'Nothing was changed.', key: 'Try Again', a: 'updCheck' },
    'failed-file': { t: `${N} was refused: the download was damaged.`, m: 'Nothing was changed.', key: 'Try Again', a: 'updCheck' },
  };
  if (WINDOWS) V['cant-install'] = { t: 'Install SoftPresenter on this PC to get updates.', m: 'This copy runs from the Desktop, so it can’t update itself.', key: 'Install on This PC', a: 'updOffer', ...wait };
  if (APPLE) { V['cant-move'] = { t: 'Move SoftPresenter to Applications to get updates.', m: 'This copy isn’t in the Applications folder, so it can’t update itself.', key: 'Move to Applications', a: 'updOffer', ...wait };
    V['cant-admin'] = { t: 'Updates need an administrator on this Mac.', m: 'Ask one to update it, or move it to your own Applications folder.' }; }
  if (LINUX) V.apt = { t: `Version ${N} is available. It comes with your system’s updates.`, m: UPD_APT, mono: true, key: u.copied ? 'Copied' : 'Copy the Command', keys: ['Copy the Command', 'Copied'], a: 'updCopy' };
  return V; }
const UPD_PLACE = { folder: 'cant-install', outside: 'cant-move', admin: 'cant-admin' };
// (a state another system has, asked for here by a demo, shows as up to date)
const updNow = () => { const u = updSt(), id = UPD_PLACE[u.place] || (u.phase === 'failed' ? `failed-${u.why}` : u.phase === 'idle' && !updSet().keep ? 'off' : u.phase); return updViews()[id] ? id : 'idle'; };
const UPD_MB = 54;      // the download's size, as its release says
function updRow() { const V = updViews(), now = updNow(), ids = Object.keys(V), w = V[now], keys = [...new Set(ids.flatMap(i => V[i].keys || [V[i].key]).filter(Boolean))];
  return html`<div class="sline up-row" data-up="${now}"><div><b>Updates</b><span class="up-stack">${ids.map(i => html`<span class="${i === now ? 'now' : 'alt'}"><span class="up-t">${V[i].t}</span><span class="up-m ${V[i].mono ? 'mono' : ''}">${V[i].m || ''}</span></span>`)}</span>${w.bar != null ? html`<progress class="ni-rowbar" max="100" value="${w.bar}" aria-label="Downloading"></progress>` : ''}</div>
    <div class="ctl up-ctl"><button class="btn ${w.primary ? 'primary' : ''} ${w.amber ? 'ni-amber' : ''} ${w.key ? '' : 'up-none'}" data-a="${w.a || 'updCheck'}" ${{ disabled: !w.key || !!w.off }}>${keepWidth(keys.indexOf(w.key), keys)}</button><span class="up-under">${w.under || ''}</span></div></div>`; }
// What the Notices list is told, each thing once: ready, updated, went back, a refusal (never "no network"), can't update here
function updTell() { const u = updSt(), V = updViews(), now = updNow(), w = V[now], once = (k, f) => { if (!u.said[k]) { u.said[k] = true; f(); } };
  if (now === 'ready') once(`ready ${UPD_NEW}`, () => toast(`Version ${UPD_NEW} is ready.`));
  if (now === 'updated') once(`updated ${UPD_NEW}`, () => toast(`Updated to ${UPD_NEW}.`, { action: ['What’s New', 'updNotes'] }));
  if (now === 'wentback') once(`wentback ${UPD_NEW}`, () => trouble(w.t, { action: ['Report a Problem', 'updReport'] }));
  if (now === 'failed-signature' || now === 'failed-file') once(`${now} ${UPD_NEW}`, () => trouble(`${w.t} ${w.m}`));
  if (now.startsWith('cant-') || now === 'apt') once(now, () => toast(now === 'cant-admin' ? `${w.t} ${w.m}` : w.t, w.key ? { action: [w.keys ? w.keys[0] : w.key, w.a] } : {})); }
// "Updating to <new>…" fills the window from Update and Restart until the window closes
function updCover() { let c = $('upCover'); if (updSt().phase !== 'installing') { if (c) c.remove(); return; }
  if (!c) { c = document.createElement('div'); c.id = 'upCover'; c.className = 'up-cover'; c.setAttribute('role', 'status'); document.body.appendChild(c); }
  put(c, html`<div><span class="su-mark" aria-hidden="true"></span><b>Updating to ${UPD_NEW}…</b><span>SoftPresenter opens again in a moment.</span></div>`); }
function updGo(phase, more = {}) { Object.assign(updSt(), { phase }, more); updTell(); updCover(); if (state.mode === 'settings') render(); }
let updT = 0;
// Here the answer is a moment's wait; ?demo=updnewer answers with a newer version and runs on to Ready
const updAnswer = () => { updSt().at = updClock(); if (!state.updNewer) return updGo('idle'); if (LINUX) return updGo('apt'); updGo('downloading', { pct: 0 }); updRun(); };
const updRun = () => { clearTimeout(updT); updT = setTimeout(() => { const u = updSt();
  if (u.phase === 'downloading') { if (u.pct < 100) updGo('downloading', { pct: Math.min(100, u.pct + 14) }); else updGo('preparing'); return updRun(); }
  if (u.phase === 'preparing') { if (updLive()) return updRun(); updGo('ready'); } }, 350); };      // getting ready waits until nothing is on screen
A.updCancel = () => { clearTimeout(updT); updGo('cancelled'); };
A.updPage = () => toast('The download page opens in your browser.');
A.updCheck = () => { updGo('checking'); clearTimeout(updT); updT = setTimeout(updAnswer, 500); };
A.updNow = () => { if (updLive()) return refuse('Something is on screen'); updGo('installing'); clearTimeout(updT); updT = setTimeout(() => updGo('updated'), 1800); };
A.updBack = () => { if (updLive()) return refuse('Something is on screen'); const p = updV().prev;
  confirmDo(`Go back to ${p}?`, `SoftPresenter closes and opens again as ${p}. Your songs, Bibles and settings stay as they are.`, 'Go Back and Restart', () => updGo('back')); };
A.updReport = () => toast('A new issue opens on GitHub, with the version filled in');
// What's new (the owner, 26 November: "can it be a popup and a changelog display of whats new in this verison and have it formated
// nicely"): a window over the app with one version's changes, read from the changelog: its date, then New, Better and Fixed
// (the changelog's Added, Changed, Fixed), each change a short name in ink and one plain sentence. It shows the version that
// is coming while one is downloading or ready, else the one running. Never opens by itself.
const UPD_CHANGES = {
  '0.9.0-dev.17': { date: '27 November 2026', lead: 'Keys you can set yourself, and a home for people coming from SoftProjector.', parts: [
    ['New', [['Every key can be set', 'Settings › Keys lists what each key does. Change any of them, or add a key of your own, a clicker’s buttons included.'],
      ['Keys like SoftProjector', 'One switch gives Esc, F2 and F5 the jobs they have in SoftProjector.'],
      ['The end of a song', 'Three stars under a song’s last slide, if you want them. Settings › Slides.']]],
    ['Better', [['Setup is shorter', 'Five steps, your languages first, so the songbooks and Bibles offered are yours.'],
      ['Search stays open', 'After dragging a song into the playlist, the search is still there for the next one.']]],
    ['Fixed', [['Buttons keep their size', 'A button whose words change no longer pushes its neighbours.'],
      ['The last song', 'The last item of a playlist can now be scrolled to the top.']]]] },
  '0.9.0-dev.16': { date: '26 November 2026', lead: 'SoftProjector Bibles come across, and SoftPresenter can find your songs.', parts: [
    ['New', [['SoftProjector Bibles', 'Drop a .spb file on the Bibles window, or choose Install from File….'],
      ['Find songs', 'Settings › Song files looks in Documents, Downloads, the Desktop and SoftProjector’s folder, and brings in only what you tick.']]],
    ['Better', [['Video on Windows', 'SoftPresenter fetches what it needs to play video by itself, once.']]],
    ['Fixed', [['Smoother fades', 'Slides fade evenly on a second screen.'], ['NDI', 'An NDI screen no longer stalls when the window is hidden.']]]] },
  '0.9.0-dev.15': { date: '25 November 2026', lead: 'Settings in four groups, and Russian and Ukrainian throughout.', parts: [
    ['New', [['Russian and Ukrainian', 'The whole app in either, chosen in Settings › Language.'], ['Anonymous reports', 'How the app runs and what goes wrong, never your songs. Off with one switch in Settings › About.']]],
    ['Better', [['Settings regrouped', 'The room, On screen, Connect and Advanced, with the page you need first.']]]] },
  // an older version, written before the changelog had New / Better / Fixed: one part, "Changes", its lines with no name
  '0.9.0-dev.14': { date: '24 November 2026', lead: '', parts: [
    ['Changes', [['', 'Remote Control: a page on your phone that moves the slides, with a password you set.'], ['', 'A song with many slides opens at once.']]]] } };
const UPD_PART = { New: 'new', Better: 'better', Fixed: 'fixed', Changes: 'plain' };
// The window scrolls on into the versions before (the owner: "be able to then scroll and see what the past versions were"):
// each under its own heading, newest first, the one running marked. A line at the foot says there is more below until the end.
const updParts = c => c.parts.map(([part, xs]) => html`<section class="wn-part wn-${UPD_PART[part]}"><h3 class="wn-h"><i class="wn-tag ${UPD_PART[part]}">${part}</i><span class="wn-n mono">${xs.length}</span></h3>
      <ul class="wn-list">${xs.map(([name, line]) => html`<li>${name ? html`<b>${name}</b>` : ''}<span>${line}</span></li>`)}</ul></section>`);
A.updNotes = () => { const coming = ['downloading', 'preparing', 'ready', 'apt'].includes(updNow()), all = Object.keys(UPD_CHANGES), ver = UPD_CHANGES[coming ? UPD_NEW : updV().cur] ? (coming ? UPD_NEW : updV().cur) : all[0],
    c = UPD_CHANGES[ver], n = c.parts.reduce((t, [, xs]) => t + xs.length, 0), past = all.slice(all.indexOf(ver) + 1);
  openSheet({ key: 'whatsnew', title: `What’s new in ${ver}`, cls: 'wn', body: html`
    <p class="wn-date cap">${coming ? 'Coming' : 'Released'} ${c.date} · ${n} changes</p><p class="wn-lead">${c.lead}</p>
    ${updParts(c)}
    ${past.length ? html`<h3 class="wn-past cap">Earlier versions</h3>` : ''}
    ${past.map(v => { const p = UPD_CHANGES[v]; return html`<section class="wn-ver"><h3 class="wn-vh"><b>${v}</b>${v === updV().cur ? html`<i class="wn-here">On this computer</i>` : ''}<span class="cap">${p.date}</span></h3>${p.lead ? html`<p class="wn-vlead">${p.lead}</p>` : ''}${updParts(p)}</section>`; })}
    ${past.length ? html`<p class="wn-end cap">The first version listed here</p>` : ''}`,
    note: past.length ? html`<span class="wn-more">Scroll for earlier versions</span>` : '', buttons: [{ t: 'Done', primary: true }] });
  const sb = $('sheet').querySelector('.ui-sb'), more = $('sheet').querySelector('.wn-more');      // the foot's line goes once the end is in view
  if (sb && more) { const see = () => { more.style.visibility = sb.scrollTop + sb.clientHeight >= sb.scrollHeight - 8 ? 'hidden' : 'visible'; }; sb.addEventListener('scroll', see); see(); } };
A.updCopy = () => { if (navigator.clipboard) navigator.clipboard.writeText(UPD_APT).catch(() => {}); updSt().copied = true; render(); };
A.updKeep = () => { if (state.updDev) return; mutate(() => { const s = updSet(); s.keep = !s.keep; }); };
A.updAtQuit = () => { const s = updSet(); if (state.updDev || !s.keep || LINUX) return; mutate(() => { s.atQuit = !s.atQuit; }); };
// A copy that isn't installed offers the proper place, at start and from its Updates row: one sheet, never over anything live.
// Not Now (or closing it) leaves the copy as it is; its Updates row then says what to do, and the Notices list says so once.
function updOffer() { const u = updSt(); if (updLive() || u.place !== (WINDOWS ? 'folder' : APPLE ? 'outside' : '')) return false;
  const later = () => { if (u.place !== 'installed') updGo(u.phase); };
  if (u.place === 'folder') openSheet({ title: 'Install SoftPresenter on this PC', cls: 'up-sheet', shut: later,
    body: html`<p class="ui-p">SoftPresenter is running from the Desktop. Installing puts it in its proper place, adds it to the Start menu, and lets it update itself in seconds.</p>
      <p class="ui-p">Your songs, Bibles and settings don’t move.</p><p class="ui-p">Windows will ask about the network one more time. Choose Allow.</p>
      <label class="ui-chk"><input type="checkbox" id="upDesk" ${{ checked: u.desk !== false }}> Keep an icon on the Desktop</label>`,
    buttons: [{ t: 'Not Now' }, { t: 'Install', primary: true, f: () => { u.desk = $('upDesk').checked; u.place = 'installed'; toast('SoftPresenter is installed. You can open it from the Start menu.'); updGo('idle'); } }] });
  else openSheet({ title: 'Move SoftPresenter to the Applications folder?', cls: 'up-sheet', shut: later, body: html`<p class="ui-p">It can then keep itself up to date.</p>`,
    buttons: [{ t: 'Not Now' }, { t: 'Move', primary: true, f: () => { u.place = 'installed'; updGo('idle'); } }] });
  return true; }
A.updOffer = () => { if (!updOffer() && updLive() && updSt().place !== 'installed') refuse('Something is on screen'); };      // an old notice's key on a copy since installed does nothing
A.setPick = ([k, v]) => mutate(() => { DOC.settings[k] = v; });
A.transPick = ([k]) => mutate(() => { const t = DOC.settings.transition; DOC.settings.transition = { ...t, kind: k, time: t.time || .5 }; });
const onoff = (on, a) => html`<button class="btn ${on ? 'onkey' : ''}" data-a="${a}">${sw(on, 'On', 'Off')}</button>`;

function renderSettings() {
  const sec = state.section, st = DOC.settings;
  $('media').hidden = true; $('foot').hidden = true; $('slides').className = 'settings';
  let body = '';
  const card = (title, sub, inner, extra = '') => html`<section class="st-card"><div class="st-ch"><b>${title}</b><span class="sub">${sub}</span><span class="sp"></span>${extra}</div>${inner}</section>`;
  if (sec === 'Screens') {
    // One Screens page (the owner, 21 November), as cards by purpose (his pick, 22 November, of three looks put side by
    // side). Each screen is a card: its live picture, its colour, a status that says why, one switch. A card opens its setup
    // as three questions (what it is for, where it goes, how the words look); the rest is under Fine-tune.
    const outN = DOC.screens.filter(goingOut).length, bad = DOC.screens.filter(x => scrState(x).tone === 'warn').length;
    const top = html`<p class="sc-sum">${outN} of ${DOC.screens.length} going out${bad ? html` · <b>${bad} need${bad === 1 ? 's' : ''} attention</b>` : ''}</p>
      <div class="sc-check"><button class="btn ${state.identify ? 'onkey' : ''}" data-a="identify" title="Each screen shows its name and colour. The room and the stream see it.">${sw(state.identify, 'Stop identifying', 'Identify')}</button><i class="rule"></i>
        <span class="cap">Test pattern</span>${seg([['off', 'Off'], ['bars', 'Colour bars'], ['grid', 'Grid'], ['white', 'White']], state.test, 'test')}<span class="sub">Everyone watching sees these</span></div>`;
    body = scrCardsHTML(top);      // what plays at start is a macro now: Macros › “Run when SoftPresenter opens” (the owner, 22 November)
  }
  if (sec === 'Slides') { const eg = DOC.songs.find(s => copyrightLine(s) && s.info && (s.info.author || s.info.ccli)) || DOC.songs[0], at = st.copyrightAt, tr = st.transition;
    // What the room sees with every song, shown: the copyright line drawn on a slide, the transition as keys with a picture
    const strip = k => html`<span class="st-where" aria-hidden="true">${[0, 1, 2].map(i => html`<i class="${k === 'every' || (k === 'first' && i === 0) || (k === 'last' && i === 2) ? 'has' : ''}"></i>`)}</span>`;
    const three = TRANSITIONS.slice(0, 3), other = !three.includes(tr.kind);
    body = [card('Copyright line', 'Where the small line under a song’s words shows', html`<div class="st-show">
        <div class="st-slide" role="img" aria-label="A slide, with the copyright line where it shows"><div class="w">${String(slideWords(eg.slides[0]) || eg.title).split('\n').slice(0, 2).map(l => html`<span>${l}</span>`)}</div>${at === 'none' ? '' : html`<div class="c">${copyrightLine(eg) || 'Fill in a song’s details to see its line'}</div>`}</div>
        <div class="st-side"><div class="st-picks c4" role="radiogroup" aria-label="Where the copyright line shows">${[['first', 'First slide'], ['last', 'Last slide'], ['every', 'Every slide'], ['none', 'Nowhere']].map(([k, n]) => pick(k === at, `setPick:copyrightAt,${k}`, strip(k), n))}</div>
          <label class="st-ccli"><span>Your church’s CCLI licence</span><input class="field mono" data-c="setVal:ccliLicence" value="${st.ccliLicence ?? ''}"></label></div></div>`),
    // The end of a song: SoftProjector's "*    *    *" under the words of a song's last slide as sung, on the audience screens and
    // the preview only (not the stage, the thumbnails, Bible passages or pictures). The small slide shows it; off, its place stays
    card('End of a song', 'What the room sees under a song’s last slide', html`<div class="st-show">
        <div class="st-slide st-end" role="img" aria-label="${st.endMark ? 'A song’s last slide, with * * * under its words' : 'A song’s last slide, with nothing under its words'}"><div class="w">${String(slideWords(eg.slides[eg.slides.length - 1]) || eg.title).split('\n').slice(0, 2).map(l => html`<span>${l}</span>`)}<i class="e ${st.endMark ? 'on' : ''}" aria-hidden="true" style="${endMarkOf(themeFor()).color ? 'color:' + endMarkOf(themeFor()).color : ''}">${endMarkText(endMarkOf(themeFor()))}</i></div></div>
        <div class="st-side">${stLine('Mark the end of a song', onoff(!!st.endMark, 'endMark'), 'A mark under the words of a song’s last slide as sung, on the audience screens')}
          <div class="st-endmore"><button class="btn" data-a="endLook">Change how it looks…</button><span class="em-note">Its mark, size, colour and place belong to the theme (${themeFor().name}).</span></div></div></div>`),
    card('Between slides', 'How one slide gives way to the next', html`
      <div class="st-picks c4" role="radiogroup" aria-label="Transition for all slides">${three.map(k => pick(k === tr.kind, `transPick:${k}`, html`<span class="st-tr ${k.toLowerCase()}" aria-hidden="true"><i></i><i></i></span>`, k, k === 'Cut' ? 'At once' : k === tr.kind ? tr.time + ' s' : ''))}
        ${pick(other, 'transSheet', html`<span class="st-tr more" aria-hidden="true">${I.dots || '⋯'}</span>`, other ? tr.kind : 'More…', other ? tr.time + ' s' : 'Every kind, its time and direction')}</div>
      ${stLine('Carry on to the next item', onoff(st.continuous, 'continuous'), 'Next at the end of a song opens the one after it')}`, html`<span class="sub">A song or a slide can have its own</span>`),
    card('In your window', 'How your windows are laid out for you. The room never sees this', html`
      ${stLine('Slides are shown as', seg([['grid', 'Grid'], ['easy', 'Words only'], ['table', 'Table']], st.view, 'view'))}
      ${stLine('Interface size', seg([['auto', 'Automatic'], ['80', '80%'], ['90', '90%'], ['100', '100%'], ['125', '125%'], ['150', '150%'], ['175', '175%']], st.uiSize || 'auto', 'uiSize'), uiSizeLine(st.uiSize || 'auto'))}`)]; }
  if (sec === 'Language') { const cur = st.uiLang || 'auto', auto = UI_LANG_OWN[(navigator.language || 'en').slice(0, 2)] || 'English';
    // The app's own words (designed 23 November). Each language is named in itself; the remote page follows this choice.
    body = card('Language', 'The words of SoftPresenter itself: buttons, menus and messages. Changes at once', html`
      <div class="st-picks c6" role="radiogroup" aria-label="Language">${pick(cur === 'auto', 'setPick:uiLang,auto', FLAGS.auto, 'This computer’s', auto)}${Object.entries(UI_LANG_OWN).map(([k, n]) => pick(cur === k, `setPick:uiLang,${k}`, FLAGS[k], n))}</div>
      <p class="sc-note">Songs and Bibles keep their own languages: Set up SoftPresenter › Languages. The Bible page has its own reading language (Аа).</p>`); }
  if (sec === 'Song files') body = [findSongsCard(card), card('Song files', 'Songs are plain files that can be changed outside the app', html`
      ${stLine('Read them again', html`<button class="btn" data-a="say:Every changed song and theme was read again">Reload songs</button>`, 'Brings in songs and themes changed outside the app')}
      ${stLine('When a song was changed elsewhere', html`<button class="btn" data-a="outsideDemo">Show what happens</button>`, 'A bar offers Reload or Keep mine; nothing is swapped unasked')}`)];
  if (sec === 'Groups') { const used = name => DOC.songs.reduce((n, s) => n + s.slides.filter(sl => sl.group === name).length, 0);
    body = card('Groups', 'A song’s parts: their names, colours and jump keys', html`<div class="st-groups"><span class="cap"></span><span class="cap">Name</span><span class="cap">Key</span><span class="cap">Used on</span><span></span>
      ${DOC.groups.map((g, n) => html`<button class="swt" style="background:${g.color}" data-a="menu:groupColour,${n}" title="Colour"></button>
        <input class="st-in" data-c="groupName:${n}" value="${g.name}" aria-label="Name">
        <button class="st-key mono" data-a="groupEdit:${n},key" title="Change its key">${g.key || '—'}</button>
        <span class="sub">${used(g.name) ? used(g.name) + ' slide' + (used(g.name) === 1 ? '' : 's') : 'not used'}</span>
        <button class="iconbtn" data-a="groupDel:${n}" title="Delete this group" aria-label="Delete">${I.x}</button>`)}</div>`,
      html`<button class="btn" data-a="groupAdd">${I.plus} Add a group</button>`); }
  if (sec === 'Keys') body = [card('On the buttons', 'Key tags', stLine('Show keys on buttons', onoffKeys(), 'A small tag beside each button with its key')), card('Running the show', 'What each key does', keyTable(),
      html`<button class="btn ${state.keyCapture ? 'onkey' : ''}" data-a="keyAdd" title="Any key on the keyboard, or a clicker’s button, can be given something to do" aria-pressed="${state.keyCapture ? 'true' : 'false'}">${keepWidth(state.keyCapture ? 1 : 0, [html`${I.plus} Add a Key…`, 'Press a key…'])}</button><button class="btn" data-a="keysReset" ${{ disabled: !keysChanged().length }} title="${keysChanged().length ? `Every key back to the ${keyLayoutName()} layout; added keys go` : `Every key is as the ${keyLayoutName()} layout has it`}">Reset to Defaults</button>`),
    // Each row under its group's name, as the ? list has them (the keys review, 27 November): "Move", "Choose" and "Close"
    // read as general keys once the list is flat; under MENUS AND WINDOWS they say where they work. The names are the list's own.
    card('Always the same', 'Fixed keys · press ? anywhere for the whole list', KEYS_FIXED.map(([group, rows]) => html`<div class="st-kgroup"><span class="cap">${group}</span>${rows.map(([k, what]) => stLine(what, k.split(/\s{2,}| (?=[⌘⇧F])/).map(x => html`<span class="st-key mono">${keyText(x)}</span>`)))}</div>`),
      html`<button class="btn" data-a="keysSheet">Every key</button>`),
    card('Groups', 'A group’s key jumps to it; change them in Groups', html`<div class="st-keygrid">${DOC.groups.filter(g => g.key).map(g => html`<span><span class="st-key mono">${g.key}</span>${g.name}</span>`)}</div>`)];
  if (sec === 'Command line') {
    // The command line: the sp command, for scripts and AI agents. As built (24 November, 7557fd8) the card shows sp's
    // state and the result of a press inline, with no notice; the app installs sp by itself at its first start from an
    // installed place (?demo=spready shows that notice). States: ?sp=missing, here, notfound, elsewhere, gone.
    const sp = cliState(), path = WINDOWS ? '%LOCALAPPDATA%\\SoftPresenter\\bin\\sp.cmd' : '~/.local/bin/sp';
    const spLine = { missing: 'sp isn’t installed yet. Install puts it where a terminal finds it.',
      here: WINDOWS ? `sp is installed (${path}). In a Command Prompt, type: sp status (in PowerShell: softpresenter status)` : `sp is installed (${path}). In a terminal, type: sp status`,
      notfound: `sp is installed (${path}), but a terminal doesn’t look in its folder yet. Install sets that up.`,
      elsewhere: 'sp opens another copy of SoftPresenter (/Applications/SoftPresenter 2.app). Use This Copy points it here.',
      gone: 'sp opens a copy of SoftPresenter that has moved or been deleted. Use This Copy points it here.' }[sp];
    const spBtns = html`${sp === 'missing' || sp === 'notfound' ? html`<button class="btn" data-a="cliDo:install" title="Puts sp (and softpresenter) where a terminal finds it">Install</button>` : ''}${sp === 'elsewhere' || sp === 'gone' ? html`<button class="btn" data-a="cliDo:use">Use This Copy</button>` : ''}${sp !== 'missing' ? html`<button class="btn ${sp === 'here' ? 'quiet' : ''}" data-a="cliDo:remove" title="Takes sp and softpresenter away again, with anything SoftPresenter added for them">Remove</button>` : ''}`;
    const cli = card('Command line', 'The sp command controls SoftPresenter from a terminal or a script.', html`
      ${stLine('The sp command', spBtns, spLine)}${state.cliSaid ? html`<p class="sc-note">${state.cliSaid}</p>` : ''}`);
    body = cli; }
  if (sec === 'Integrations') { const v = DOC.voxlive, it = [...INTEGRATIONS, ...DEVICES].find(x => x.id === state.integ && !x.soon);
    // Other services, each the same card (the owner, 25 November: "the integration cards should be the same and that goes
    // for voxlive"): its logo, name, one line, a light with its state, one key. A card opens that service's own page, in
    // the same order for all: logo and state, what it brings, the account, then More options. A new service is a new card.
    // Two parts (automation, 26 November): Services, reached over the internet or the network; Devices, the gear a church
    // already has. A card is only the connection; what it does is chosen in the Add action menus.
    if (!it) { const icard = x => { const sa = integState(x);
        return html`<button class="st-icard ${x.soon ? 'soon' : ''}" data-a="integ:${x.id}" ${{ disabled: !!x.soon }}><span class="itop">${integLogo(x)}<span class="tx"><b>${x.name}</b><span>${x.what}</span></span></span>
          <span class="ifoot"><i class="led ${sa.tone}"></i><span class="st-rd mono">${sa.text}</span><span class="btn">${x.soon ? 'Soon' : sa.tone === 'off' && x.id !== 'wla' && x.id !== 'ndi' ? 'Connect' : 'Open'}</span></span></button>`; };
      body = html`<p class="sc-sum">Connect what your church already uses. What each one does is chosen in the Add action menus of macros, slides and media.</p>
        <span class="cap st-igrp">Services</span><div class="st-integ">${INTEGRATIONS.map(icard)}</div>
        <span class="cap st-igrp">Devices</span><div class="st-integ">${DEVICES.map(icard)}
          <button class="st-icard more" data-a="integAsk"><b>Don’t see what your church uses?</b><span>Tell us which app or device, and what it should do.</span><span class="btn">Request an Integration…</span></button></div>`; }
    else { const sa = integState(it);
      const head = html`<button class="st-back" data-a="integ:">${I.back || '‹'} Integrations</button>
        <div class="st-ihead">${integLogo(it, 'big')}<div class="tx"><h3>${it.name}</h3><span><i class="led ${sa.tone}"></i><span class="st-rd mono">${sa.text}</span>${it.what}</span></div></div>`;
      body = [head, ...integPage(it, card)]; } }
  if (sec === 'AI assistants') { const lv = mcpLevel(), said = state.mcpSaid;
    // AI assistants (the app's MCP, 25 November), simplified at the owner's ask the same day: "make it simple, like a click to
    // copy, and have claude chatgpt grok and gemini and the copy will copy the how to connect mcp and explaination to the agent".
    // The two switches read as one choice of three; each assistant's key copies a message to paste into it.
    const scr = c => html`<i class="scr ${c}"></i>`, lines = html`<i class="ln"></i>`;
    body = [card('How much it may do', 'Nothing works until you choose', html`
      <div class="st-picks c3 tall" role="radiogroup" aria-label="How much an assistant may do">
        ${pick(lv === 'off', 'mcpLevel:off', html`<span class="st-lv" aria-hidden="true">${scr('')}</span>`, 'Off', 'Nothing can connect')}
        ${pick(lv === 'prep', 'mcpLevel:prep', html`<span class="st-lv" aria-hidden="true">${lines}${scr('')}</span>`, 'Prepare', 'Songs, Bible and playlists. The screens stay as they are')}
        ${pick(lv === 'run', 'mcpLevel:run', html`<span class="st-lv" aria-hidden="true">${lines}<b>→</b>${scr('lit')}</span>`, 'Prepare and run the screens', 'It asks you first, every time')}</div>
      <div class="st-cando"><div><span class="cap">With Prepare it can</span><ul>${['Find and read your songs', 'Look up and search the Bible', 'Make songs and playlists, and add to a playlist'].map(x => html`<li class="yes">${x}</li>`)}</ul></div>
        <div><span class="cap">It can never</span><ul>${['Delete anything, or open files and web pages', 'Change Settings, keys or the phone remote', 'Quit SoftPresenter'].map(x => html`<li class="no">${x}</li>`)}</ul></div></div>`),
    card('Connect one', 'Add it on this computer, or copy a message to paste in', html`
      <div class="st-ai">${AI_ASSISTANTS.map(a => { const added = !!(mcpSet().added || {})[a.id], copied = said && said.id === a.id && said.copied;
        return html`<div class="st-aicard"><span class="itop">${integLogo(a)}<span class="tx"><b>${a.name}</b><span>${added ? html`<i class="led on"></i>Added to ${a.found}` : a.found ? `${a.found} found` : `For ${a.where}`}</span></span></span>
          <span class="keys">${a.found ? html`<button class="btn ${added ? 'quiet' : ''}" data-a="mcpAdd:${a.id}" title="${added ? `Takes SoftPresenter out of ${a.found} again` : `Adds SoftPresenter to ${a.found} on this computer`}">${keepWidth(added ? 1 : 0, ['Add', 'Remove'])}</button>` : ''}<button class="btn" data-a="mcpCopy:${a.id}" title="Copies a message to paste into ${a.name}: how to connect, and how to use SoftPresenter">${keepWidth(copied ? 1 : 0, ['Copy setup', html`<i class="led on"></i>Copied`])}</button></span></div>`; })}</div>
      <p class="st-said ${said ? '' : 'idle'}">${said ? html`<i class="led"></i>${said.text}` : ''}<span class="sp"></span><span>ChatGPT in a browser and the Grok and Gemini apps only reach servers on the internet, so they can’t connect here.</span></p>
      <details class="st-fold"><summary>Other apps</summary>${AI_OTHER.map(a => { const added = !!(mcpSet().added || {})[a.id];
        return stLine(a.name, html`<button class="btn ${added ? 'quiet' : ''}" data-a="mcpAdd:${a.id}">${keepWidth(added ? 1 : 0, ['Add', 'Remove'])}</button>`, added ? `Added to ${a.found}` : `${a.found} found`); })}</details>
      <details class="st-fold" ${{ open: !!(said && said.copied) }}><summary>What gets copied</summary><pre class="mono">${mcpSetup(said ? said.id : 'claude')}</pre></details>`)]; }
  if (sec === 'Sound') { const so = st.sound, dev = id => SOUND_OUT.find(d => d.id === id) || SOUND_OUT[0], main = dev(so.main), au = state.audio, vd = state.video;
    // the outputs this computer has: which is the main one, how many channels, whether it is there
    const outs = SOUND_OUT.map(o => html`<div class="st-out ${o.gone ? 'gone' : ''} ${o.id === so.main ? 'main' : ''}"><i class="st-led ${o.gone ? '' : 'ok'}"></i><div class="nm"><b>${o.name}</b><span>${o.gone ? 'Not connected' : `${o.ch} channels · 48 kHz`}</span></div>
        ${o.id === so.main ? html`<span class="st-tag">Main</span>` : html`<button class="btn sm" data-a="soundMain:${o.id}" ${{ disabled: !!o.gone }}>Make main</button>`}<button class="btn sm" data-a="soundTest:out,${o.id}" ${{ disabled: !!o.gone }} title="Play a short tone there">Test</button></div>`);
    // one strip per source: where it goes, which channels, how loud, muted or not
    const strip = (who, name, note, level, muted, playing) => { const chosen = dev(so[who].to), gone = so[who].to !== 'main' && chosen.gone, d = so[who].to === 'main' || gone ? main : chosen;
      return html`<div class="st-strip"><div class="src"><i class="st-led ${playing ? 'sig' : ''}" title="${playing ? 'Playing now' : 'Silent'}"></i><div><b>${name}</b><span>${note}</span></div></div>
        <div class="to"><select class="sel" data-c="sound:${who},to" aria-label="${name} goes to">${options([['main', `Main · ${main.name}`], ...SOUND_OUT.filter(o => o.id !== so.main).map(o => [o.id, o.name + (o.gone ? ' (not connected)' : '')])], so[who].to)}</select>${gone ? html`<span class="st-warn">Not connected: playing on the main output</span>` : ''}</div>
        <select class="sel" data-c="sound:${who},pair" aria-label="Channels" ${{ disabled: !(d.ch > 2) }} title="${d.ch > 2 ? 'Which pair of its channels' : 'This output has one pair of channels'}">${options(Array.from({ length: Math.max(1, d.ch / 2) }, (_, i) => [i, `${i * 2 + 1}–${i * 2 + 2}`]), Math.min(so[who].pair, d.ch / 2 - 1))}</select>
        <input type="range" class="st-range" min="0" max="100" value="${level}" data-i="${who === 'music' ? 'volume' : 'soundLevel'}" aria-label="${name} level" style="--p:${level}%"><span class="mono st-pct" id="${who === 'music' ? 'soundPctM' : 'soundPct'}">${level}%</span>
        <button class="iconbtn ${muted ? 'lit' : ''}" data-a="soundMute:${who}" title="${muted ? 'Sound back on' : 'Mute'}" aria-label="Mute">${muted ? I.mute : I.sound}</button>
        <button class="btn sm" data-a="soundTest:${who}" title="Play a short tone where this goes">Test</button></div>`; };
    body = [card('Outputs', 'What this computer can play through', html`<div class="st-outs">${outs}</div>`, html`<span class="st-fresh" title="The app plays all sound through the computer’s own output today. This is the design for choosing where it goes."><b>New</b> a design, not in the app yet</span>`),
    card('Routing', 'Where each kind of sound goes', html`<div class="st-route"><div class="st-strip head"><span>Source</span><span>Goes to</span><span>Channels</span><span>Level</span><span></span><span></span><span></span></div>
        ${strip('music', 'Music', 'Tracks in the Audio tab', au.volume, !!au.muted, au.playing)}${strip('video', 'Video sound', 'A video on the screens', so.video.level, !!vd.mute, !!videoOn() && vd.playing)}</div>`),
    card('Stream', 'What an NDI screen carries with its picture', html`
      ${stLine('Music', onoff(so.stream.music, 'soundStream:music'), 'Off keeps walk-in music out of the stream, where it may not be licensed')}
      ${stLine('Video sound', onoff(so.stream.video, 'soundStream:video'))}`)]; }
  // AirPlay (was "Phone Screens" until the owner's rename, 26 November; as built, 24 November, 4f817ca…3ef5d9d; the owner: "someone airplay to softpresenter, can we build that", and
  // say it is "unofficial and maybe unstable or unsupported"): an iPhone, iPad or Mac shows its screen in a box on a slide
  if (sec === 'AirPlay') { const m = mirrorSet();
    body = [card('AirPlay', 'An iPhone, iPad or Mac screen on a slide', html`
      ${stLine('Show an iPhone, iPad or Mac screen', onoff(m.on, 'mirrorOn'))}
      <p class="sc-note">Unofficial: works with Screen Mirroring (AirPlay) from an iPhone, iPad or Mac, but isn’t made or supported by Apple, and an Apple update may stop it working.</p>
      ${m.on ? html`
        ${stLine('The name devices see', html`<input class="field" id="mirrorName" value="${m.name}" aria-label="The name devices see"><button class="btn" data-a="mirrorName">Use</button>`)}
        <p class="sc-note">Listening on ports 7100 and 7101 (TCP), and a few UDP ports beside them; a firewall must let them in.</p>
        ${stLine('Ask me each time', onoff(m.ask, 'mirrorAskSet'), 'When a device wants to show its screen, SoftPresenter asks you in the notices before taking its picture')}
        ${m.ask ? '' : html`<p class="sc-note warn">Anyone on this network can connect without being asked. Their screen still shows only where you put a box and take the slide live.</p>`}
        ${stLine('Connected now', state.mirrorDevice ? html`<span class="sub">${state.mirrorDevice}</span><button class="btn" data-a="mirror:stop">Stop</button>` : html`<span class="sub">Nobody</span>`)}
        <p class="sc-note">On the iPhone or iPad, open Control Centre, tap Screen Mirroring and choose ${m.name}. The screen then shows in an AirPlay box on the slide that is on screen, and nowhere else.</p>
        <p class="sc-note">The device and this computer must be on the same network. A guest Wi-Fi that keeps devices apart won’t let the device find this computer.</p>
        <p class="sc-note">Whatever is on the device’s screen is shown, messages that arrive too. There is no sound yet, and films from streaming apps may show black.</p>` : ''}`)];
  }
  // About (24 November: the Mac menu bar keeps only what a Mac user expects, so what it gave up has a home here, the one way in
  // on Windows and Linux): the version, what's new, help, reporting a problem and the licences.
  if (sec === 'About') { const v = updV(), s = updSet(), soon = ['downloading', 'preparing', 'ready', 'apt'].includes(updNow());
    // Updates first (the owner, 25 November: "would be nice to have a check for updates"; a development build shows its whole
    // number, "-dev.16"). Since 26 November the row carries the whole of updating, at one height (updRow), and a card under
    // this one holds its two switches.
    body = [card('SoftPresenter', `Version ${v.cur} · free and open source, GPL-3.0-or-later`, html`
      ${updRow()}
      ${isPrerelease() ? stLine(`This is a pre-release (${v.cur})`, '', 'Things may still change: the core of how SoftPresenter works and looks will stay, and bugs will be fixed in the versions that come next. Check Now, above, tells you when one is out.') : ''}
      ${stLine('What’s new', html`<button class="btn" data-a="updNotes">What’s new</button>`, keepWidth(soon ? 1 : 0, ['The changes in this version', `The changes in ${UPD_NEW}, before you update`], 'up-left'))}`),
    // A development build keeps both on, greyed, so its testers never fall behind (?demo=upddev); with checking off there is
    // nothing to install, so the second greys with why (SoftPresenter2, 26 November). Each line keeps two lines' room.
    card('Automatic updates', 'How new versions arrive', (dev => html`<div class="up-auto">
      ${stLine('Keep SoftPresenter up to date', onoff(dev || s.keep, 'updKeep'), 'Checks for a newer version a few times a day and downloads it by itself. Only this version’s number is sent.', dev ? 'A development build keeps both on, so its testers always have the newest.' : '')}
      ${stLine('Install when I quit', onoff(dev || (s.atQuit && s.keep), 'updAtQuit'), 'A version that is ready goes in when you quit, so the next start is the new one. Off: only when you choose Update and Restart.', LINUX ? 'On Linux, new versions come with your system’s updates.' : dev ? 'A development build keeps both on, so its testers always have the newest.' : !s.keep ? 'Nothing is downloaded while checking is off.' : '')}</div>`)(!!state.updDev)),
    // Help, problems and licences in a card of their own (26 November), so everything about updating fits above them at 1100 × 700
    card('Help and licences', 'The guide, reporting a problem, the licences', html`
      ${stLine('Help', html`<button class="btn" data-a="say:The guide opens in the browser">Open the guide</button>`, 'How to set up the screens, run a service and more, on the web')}
      ${stLine('Something wrong, or an idea?', html`<button class="btn" data-a="report">Report or Request…</button>`, 'Tell us what isn’t working or what you’d like, with this computer’s details if you choose')}
      ${stLine('First-time setup', html`<button class="btn" data-a="setup">Set up SoftPresenter…</button>`, 'Go through the setup again; your answers are filled in. Also in the Help menu')}
      ${stLine('Licences', html`<button class="btn" data-a="say:The licences open">Licences…</button>`, 'SoftPresenter’s and those of the parts it carries')}`),
    (r => card('Anonymous reports', 'How the app runs, never what you show', html`
      ${stLine('Send anonymous reports', onoff(r.on, 'reportsOn'), `SoftPresenter ${r.on ? 'sends' : 'can send'} anonymous reports of how it runs and what goes wrong: the kind of computer, speeds, crashes. Never your songs, Bible text, file names or anything about you.`)}
      ${stLine('Anonymous id', html`<span class="st-key mono" style="text-transform:none">${r.id.slice(0, 8)}…</span><button class="btn" data-a="reportsReset">Reset my anonymous id</button>`, 'A random number that says which reports came from the same install, never whose it is')}
      ${stLine('Privacy', html`<button class="btn" data-a="say:The privacy page opens in the browser">Privacy…</button>`, 'What is sent, what never is, where it goes and how long it is kept')}
      ${reportsSee()}`))(reportsSet())]; }
  if (sec === 'Phone remote') { const r = rmSet(), on = !!st.remote, addr = `https://${r.name}:${r.port}`, pairs = r.fingerprint.split(':'), changing = !r.password || state.rmChange;
    body = [card('Remote Control', '', html`
      ${stLine('Turn on Remote Control', onoff(on, 'rmOn'), r.local ? 'Run the show from a program on this computer, such as the Stream Deck app. Phones, tablets and other computers can’t connect while Who can connect is This Computer Only.' : 'Run the show from another computer, a tablet or a phone on the church’s network: open the address below in its browser and sign in with the password. Each device is remembered until you forget it here.', r.password || on ? '' : 'Set a password first')}
      ${on ? stLine('Open', html`<span class="st-key mono st-rmaddr">${r.local ? `https://127.0.0.1:${r.port}` : addr}</span><button class="btn" data-a="say:Address copied">Copy</button>`, r.local ? 'Only this computer can open it. Phones, tablets and other computers can’t.' : `By address: https://${r.ip}:${r.port}. The browser warns again if the computer’s address changes; the name above doesn’t.`) : ''}
      ${stLine('Who can connect', html`<button class="btn ${r.local ? '' : 'onkey'}" data-a="rmLocal:0">The Network</button><button class="btn ${r.local ? 'onkey' : ''}" data-a="rmLocal:1">This Computer Only</button>`, r.local ? 'Only programs on this computer, such as the Stream Deck app. For a church whose only remote is a Stream Deck plugged into this computer.' : 'Any phone, tablet or computer on the church’s network, with the password or a pairing code.')}
      <details class="st-fold st-rmmore"><summary>Port and certificate</summary>
        ${stLine('Port', html`<input class="field st-rmport" id="rmPort" value="${r.port}" inputmode="numeric" aria-label="Port"><button class="btn" data-a="rmPort">Use</button>`, 'A port is a number from 1024 to 65535.')}
        ${stLine('Key fingerprint (SHA-256)', '', 'The browser warns the first time, as nobody but this computer vouches for its certificate. Check that the key fingerprint is this one before going on (docs/remote-api.md says how). A certificate made again keeps the key, so this stays the same.')}
        <div class="st-rmfp mono">${pairs.slice(0, 16).join(':')}<br>${pairs.slice(16).join(':')}</div>
        ${stLine('Make a New Certificate', html`<button class="btn" data-a="rmNewCert">Make a New Certificate</button>`, 'A new key too: devices see a new fingerprint and a warning again')}
      </details>`),
    card('Password', r.password ? 'Set' : 'Not set yet', html`
      ${r.password && r.short ? html`<p class="st-rmwarn">The saved password is shorter than 10 characters, which is too easy to guess. Set a new one.</p>` : ''}
      ${changing ? html`
        ${stLine(r.password ? 'New password' : 'Password', html`<input class="field" id="rmPw" type="password" autocomplete="new-password" aria-label="${r.password ? 'New password' : 'Password'}">`, r.password ? 'A new password forgets every device: each signs in again with it.' : 'Set a password before switching Remote Control on: at least 10 letters, figures or signs.')}
        ${stLine('Again', html`<input class="field" id="rmPw2" type="password" autocomplete="new-password" aria-label="Again">`)}
        <div class="st-rmacts">${r.password ? html`<button class="btn" data-a="rmChange">Cancel</button>` : ''}<button class="btn primary" data-a="rmSetPw">${keepWidth(r.password ? 1 : 0, ['Set Password', 'Change Password'])}</button></div>`
      : stLine('Password', html`<button class="btn" data-a="rmChange">Change Password…</button>`, 'A new password forgets every device: each signs in again with it.')}
      ${r.wrong ? html`<p class="${r.wrong >= 3 ? 'st-rmwarn' : 'st-rmnote'}">${r.wrong === 1 ? 'A wrong password was tried in the last hour.' : `${r.wrong} wrong passwords were tried in the last hour.`}</p>` : ''}`),
    card('Connected now', on && r.pages.length ? 'Disconnect closes its connection; the device stays remembered' : '', on && r.pages.length ? r.pages.map(g => stLine(g.name, html`<button class="btn" data-a="rmDrop:${g.id}">Disconnect</button>`, `${g.ip} · since ${rmAgo(g.since)}`))
      : html`<p class="st-rmnote">${on ? 'No device is connected.' : 'Remote Control is off.'}</p>`),
    card('Devices remembered', r.devices.length ? 'A forgotten device signs in or pairs again' : '', r.devices.length ? r.devices.map(d => stLine(d.name, html`<button class="btn" data-a="rmForget:${d.id}">Forget</button>`, `${DECK_ROLE[d.role || 'all']} · first seen ${d.first} · last seen ${rmAgo(d.last)} · ${d.ip}`))
      : html`<p class="st-rmnote">None yet: a device is remembered when it signs in.</p>`, r.devices.length > 1 ? html`<button class="btn sm" data-a="rmForgetAll">Forget All</button>` : '')]; }
  if (sec === 'Coverage') body = coverageHTML();
  put('slides', html`<div class="reader-h"><h1>${sec}</h1></div>${body}`);
}
A.say = args => toast(args.join(','));
// Interface size, as the app has it (master 7d65570): Automatic leaves a window up to 1440 × 900 points as it is and draws a bigger one
// larger in proportion, by the side with least room, in 5% steps, at most 125% (the owner on the iMac, 26 November: "the scaling is a
// bit too much"; master 6234894); a fixed size never grows past what keeps the layout at
// its least size (1100 × 700). It is the app window's: the web page only shows the choice, it doesn't zoom.
function uiSizeNow(v, w = innerWidth, h = innerHeight) { const step = x => Math.floor(x * 20 + 1e-9) * 5, room = step(Math.min(w / 1100, h / 700));
  return v === 'auto' ? Math.max(100, Math.min(125, step(Math.min(w / 1440, h / 900)))) : Math.min(+v, Math.max(100, room)); }
function uiSizeLine(v) { const now = uiSizeNow(v);
  return v !== 'auto' && now < +v ? `Now ${now}%, as large as the main window has room for` : `How large the buttons and words are in your windows. Now ${now}%`; }      // the app's settings.size.* lines
A.uiSize = ([v]) => mutate(() => { DOC.settings.uiSize = v; });      // the whole sentence, commas and all
A.setFlag = ([k]) => mutate(() => { DOC.settings[k] = !DOC.settings[k]; });
C.setVal = (v, [k]) => mutate(() => { DOC.settings[k] = v; });
// AirPlay: off until switched on; Ask me each time on unless changed; the name devices see
const mirrorSet = () => DOC.settings.mirror || (DOC.settings.mirror = { on: false, ask: true, name: 'SoftPresenter — Church Mac' });
A.mirrorOn = () => mutate(() => { const m = mirrorSet(); m.on = !m.on; if (!m.on) { state.mirrorDevice = null; state.mirrorAsk = null; } });
A.mirrorAskSet = () => mutate(() => { const m = mirrorSet(); m.ask = !m.ask; });
// The answers to a device that asks, and Stop
A.mirror = ([what]) => { const name = state.mirrorAsk || state.mirrorDevice;
  if (what === 'allow' && state.mirrorAsk) { state.mirrorAsk = null; state.mirrorDevice = name; toast(`${name} is showing its screen.`); }
  else if (what === 'deny' && state.mirrorAsk) { state.mirrorAsk = null; toast(`${name} was not let in.`); }      // and not asked about again for a minute
  else if (what === 'stop' && state.mirrorDevice) { state.mirrorDevice = null; toast(`${name} stopped showing its screen.`); }
  render(); };
A.mirrorName = () => { const v = ($('mirrorName') || {}).value || ''; if (!v.trim()) return refuse('Devices need a name to find this computer by'); mutate(() => { mirrorSet().name = v.trim(); }); };
// The menu that chooses the app's own words, on the Language card and in the setup's first step (as built, 24 November):
// the computer's language first, named in that language, then English, Español, Русский, Українська, each written in itself.
// Integrations: one entry per service; a new service is a new entry. `soon`: shown greyed until it works.
const INTEGRATIONS = [{ id: 'wla', name: 'Worship Leader App', what: 'Free songbooks, one for each language' }, { id: 'vox', name: 'VoxLive', what: 'Live translation captions on a screen' },
  { id: 'canva', name: 'Canva Sync', what: 'The announcements video, fresh from your Canva presentation' }, { id: 'timely', name: 'TimelyChurch', what: 'Service plans and set lists from your church planner' },
  { id: 'ndi', name: 'NDI', mark: 'NDI', what: 'Send a screen over the network, and bring a camera into a slide' },
  { id: 'ha', name: 'Home Assistant', mark: 'HA', what: 'The church’s lights and the rest of its building, from a step' }];
// The service pages (redrawn 26 November from the app's integrations.rs and songbooks.rs; the owner: "when clicking into the
// integration app thingy, the ui is not as the settings is"). The same order on each: what it does in a line under the head,
// then what the service shows first (screens, the sync, the services), then the presentation or connection, then the account.
// Every sentence is the app's own integrations.* line; each hover tip there is a visible line here.
const canvaSt = () => DOC.settings.canvaSync || (DOC.settings.canvaSync = { hint: 'OC-AZq3', redirect: 'http://127.0.0.1:47812/canva', design: 'https://www.canva.com/design/DAG4kR7xQ2s/view',
  pages: 7, divider: 4, updated: 'Sunday 30 November, 8:12 AM', file: 'Announcements 2026-11-30 0812.mp4', syncing: null, oldScript: false, refused: null });
// TimelyChurch's sample state, as the app's card stands (timelychurch/view.rs). `on`: connected. Not connected: `pairing`
// (a code is being exchanged), `wait` (TimelyChurch asked to wait before another code: the time it said), `said` (why the
// last Connect didn't connect), `gone` (disconnected in TimelyChurch). Connected: `trouble` (out of reach), `paused` (why
// TimelyChurch turned the requests down for now), `unread` (the kept connection couldn't be read: 'locked', read again
// by itself; 'denied', a Mac's question answered Deny; 'asked', only Check Now reads it again), `reading` (being read
// again), and a service's `held` (its playlist waits until its song is off screen).
const timelySt = () => DOC.settings.timely || (DOC.settings.timely = { on: false, church: 'Grace Fellowship', checked: '2:07 PM', waiting: 1, trouble: false, paused: '', unread: '', reading: false,
  pairing: false, wait: '', said: '', gone: false,
  services: [{ name: 'Sunday Morning', when: 'Sunday 30 November', songs: 5, row: 'in_step' }, { name: 'Prayer Meeting', when: 'Wednesday 3 December', songs: 3, row: 'changed' },
    { name: 'Sunday Evening', when: 'Sunday 7 December', songs: 6, row: 'newer' }] });
const TIMELY_CODE = [8, 12];      // how many characters a pairing code has; one that isn't is never sent
const timelyFits = c => { const n = [...String(c || '').trim()].length; return n >= TIMELY_CODE[0] && n <= TIMELY_CODE[1]; };
const TIMELY_WAIT = at => `TimelyChurch asked SoftPresenter to wait before another pairing code is tried. Try again after ${at}.`;
const TIMELY_UNREAD = { locked: ['The connection kept on this computer couldn’t be read: The Keychain could not be read: User interaction is not allowed.', 'SoftPresenter reads it again by itself in a while, when nothing is on screen. Check Now reads it again at once. Disconnect forgets the connection on this computer'],
  denied: ['macOS asked whether SoftPresenter may use the TimelyChurch connection kept in the Keychain, and the answer was Deny.', 'Check Now has macOS ask again: choose Always Allow there, and the services come in as before. Disconnect forgets the connection on this computer'],
  asked: ['The connection kept on this computer couldn’t be read: the keyring is locked.', 'Check Now reads it again, and so does the next start. Disconnect forgets the connection on this computer'] };
// Devices: coming, one card each, so a church sees its gear is planned for (spec 2026-11-26, slices 3–6)
const DEVICES = [{ id: 'midi', name: 'MIDI', mark: 'MI', what: 'Cues in and out, and playback rigs', soon: true }, { id: 'deck', name: 'Stream Deck and Companion', mark: 'SD', what: 'Buttons your volunteers already use' },
  { id: 'osc', name: 'OSC', mark: 'OSC', what: 'Lighting desks, mixers and show control', soon: true }, { id: 'dmx', name: 'Lighting', mark: 'DMX', what: 'DMX over Art-Net and sACN', soon: true }];
// Home Assistant: the address, a long-lived token kept in the computer's secure store, and what it found
const haSt = () => DOC.settings.ha || (DOC.settings.ha = { on: false, addr: 'http://homeassistant.local:8123', version: '2026.11.3', unreachable: false, refused: null,
  found: { scenes: ['Sanctuary dim', 'Sanctuary full', 'Worship', 'Preaching', 'All lights off'], scripts: ['Lights up slowly', 'Baptism'], lights: ['House lights', 'Stage wash', 'Pulpit spot', 'Choir lights'] } });
const haLocal = a => /^http:\/\/((10|127)\.\d+\.\d+\.\d+|192\.168\.\d+\.\d+|172\.(1[6-9]|2\d|3[01])\.\d+\.\d+|[a-z0-9-]+(\.[a-z0-9-]+)*\.local)(:\d+)?\/?$/i.test(a);
// Worship Leader App's page (redrawn 26 November from the app's songbooks.rs settings_page, the owner wanting every
// integration page to look like Settings): its line under the head with the site's key, then what's on this computer, then
// what's recommended (the church's languages), then the other languages folded; offline, a first card says so with Try Again.
// The two switches and the update line are the prototype's from the catalog design (23 November); the app has them elsewhere
// or not yet.
function wlaPage(card) { const st = catState(), have = catHave(), langs = CAT_LANGS.filter(l => CATALOG.langs[l].songs);
  const church = DOC.settings.langs && DOC.settings.langs.length ? DOC.settings.langs : ['en'];
  const here = langs.filter(l => have[l] || st.dl[l]), rec = langs.filter(l => !here.includes(l) && church.includes(l)), others = langs.filter(l => !here.includes(l) && !church.includes(l));
  const row = l => { const L = CATALOG.langs[l], got = have[l], dl = st.dl[l];
    return stLine(L.name, dl ? '' : got ? html`<button class="btn" data-a="say:Checking ${L.en} songs for changes">Update Now</button><button class="btn" data-a="catDrop:${l}">Remove</button>`
        : st.offline ? '' : html`<button class="btn ${church.includes(l) ? 'primary' : ''}" data-a="catGet:${l}">Download</button>`,
      dl ? `Downloading · ${dl.pct}%` : got ? `On this computer · ${fmtN(L.songs)} songs · checked ${suAgo(got.at)}` : `${L.mb.replace(' MB', '')} MB to download`); };
  return [integLead(html`Free songs from Worship Leader App, a songbook for each language. They are kept on this computer, apart from your own songs, and join your library only when you use one. Removing a songbook leaves the songs already in your library. <button class="btn sm st-isite" data-a="catSite">${CATALOG.site.replace(/^https?:\/\//, '')} ↗</button>`),
    st.offline ? card('Can’t reach it', 'Downloads wait until it’s back', html`<p class="st-iwarn">Worship Leader App can’t be reached: this computer may not be connected to the internet.</p><div class="st-rmacts"><button class="btn" data-a="wlaRetry">Try Again</button></div>`)
      : st.looking ? html`<p class="st-inote">Looking for the songbooks at Worship Leader App…</p>` : '',
    here.length ? card('On this computer', `${here.length} ${here.length === 1 ? 'songbook' : 'songbooks'}`, here.map(row)) : '',
    rec.length ? card('Recommended', 'Your church’s languages', rec.map(row)) : '',
    others.length ? card('Other languages', `${others.length} more`, html`<details class="st-fold" ${{ open: !!state.wlaOthers }}><summary data-a="wlaOthers">Other languages…</summary>${others.map(row)}</details>`) : '',
    card('Choices', 'How their songs come in', html`
      ${stLine('Second language', onoff(DOC.settings.catLinked !== false, 'catLinkedSet'), 'A song’s version in your second language comes along below it, group by group, when it has one')}
      ${stLine('Name it in the copyright line', onoff(!!DOC.settings.catCredit, 'catCreditSet'), `Adds “Songs: ${CATALOG.name}” where the copyright line shows, on the audience’s screens. Off unless you choose it`)}
      <p class="st-inote">Songs you haven’t changed are brought up to date about once a month, never while something is on screen. A song you changed is never overwritten: its details say when a newer version is there.</p>`)];
}
A.wlaRetry = () => { catState().offline = false; render(); };
A.wlaOthers = () => { state.wlaOthers = !state.wlaOthers; };
// Find Songs on This Computer (the owner, 26 November: "search computer for existing songs … show maybe the song books and
// just library and the name of it and how much in there and then how many duplicates it found and not gonna import them").
// Nothing comes in until the operator ticks and imports; a song word for word the same under the same title is never imported.
const FIND_PLACES = ['Documents', 'Downloads', 'Desktop', 'SoftProjector’s folder'];
const FIND_SAMPLE = [
  { id: 'f1', name: 'Песнь Возрождения 3300', kind: 'Library', from: 'from SoftProjector', songs: 3301, here: 13 },      // the owner: SoftProjector finds show as libraries
  { id: 'f2', name: 'Youth Songs', kind: 'Library', from: 'Documents › Worship', songs: 214, here: 16 },
  { id: 'f3', name: 'Christmas 2025', kind: 'Song files', from: 'Downloads', songs: 32, here: 0 },
  { id: 'f4', name: 'Hymns', kind: 'Song files', from: 'Desktop', songs: 48, here: 48 },
  { id: 'f5', name: 'spData.sqlite', kind: 'Library', from: 'from SoftProjector · Downloads › old laptop', songs: 0, here: 0, why: 'the file is cut short or damaged' }];
const fsState = () => state.find || (state.find = { phase: 'idle', rows: [], picked: {}, at: 0, extra: [] });
const fsNew = r => Math.max(0, r.songs - r.here);
// One found songbook, library or folder: its tick box, name, kind and where, and what is new. In the first-run setup (first)
// nothing is in the library yet, so it shows the songs only; `act` is the tick box's action (Settings' or the setup's).
const fsRow = (r, f, { first = false, act = 'fsPick' } = {}) => { const none = !r.why && !fsNew(r), on = !!f.picked[r.id] && !none && !r.why;
  return html`<label class="st-frow ${none || r.why ? 'dim' : ''}"><input type="checkbox" data-c="${act}:${r.id}" ${{ checked: on, disabled: none || !!r.why || f.phase !== 'results' }} aria-label="Bring in ${r.name}">
    <span class="tx"><b>${r.name}</b><span>${r.kind} · ${r.from}${r.why || first ? '' : ` · ${fmtN(r.songs)} ${r.songs === 1 ? 'song' : 'songs'}`}</span></span>
    <span class="ct ${r.why ? 'warn' : ''}" ${{ title: r.why ? `Couldn’t be read: ${r.why}` : null }}>${r.why ? `Couldn’t be read: ${r.why}` : first ? `${fmtN(r.songs)} ${r.songs === 1 ? 'song' : 'songs'}` : none ? 'Everything here is already in your library' : r.here ? `${fmtN(fsNew(r))} new · ${fmtN(r.here)} already here` : `${fmtN(fsNew(r))} new`}</span></label>`; };
function findSongsCard(card) { const f = fsState(), rows = f.rows, picked = rows.filter(r => f.picked[r.id] && !r.why && fsNew(r));
  const total = picked.reduce((n, r) => n + fsNew(r), 0), kinds = n => `${n} ${n === 1 ? 'songbook or library' : 'songbooks and libraries'}`;
  const row = r => fsRow(r, f);
  const places = html`<span class="st-hachips">${[...FIND_PLACES, ...f.extra].map(n => html`<span class="pill">${n}</span>`)}</span>`;
  const head = { idle: 'Songbooks, libraries and song files', searching: 'Looking…', none: 'Nothing found', results: kinds(rows.length) + ' found', importing: 'Bringing them in…', done: 'Done' }[f.phase];
  let inner;
  // Idle: one line (the owner, 26 November: the card was "kinda messy", "get rid of where it looks"): what it does, where it
  // looks said in the sentence under it, and its two keys. A folder added with Choose a Folder… joins the sentence.
  const where = (ps => ps.length > 1 ? ps.slice(0, -1).join(', ') + ' and ' + ps[ps.length - 1] : ps[0])([...FIND_PLACES.map(n => n === 'Desktop' ? 'the Desktop' : n), ...f.extra]);
  if (f.phase === 'idle') inner = stLine('Look for songs you already have', html`<button class="btn" data-a="fsAnother" title="Look in one more folder as well">Choose a Folder…</button><button class="btn primary st-ffind" data-a="fsFind">Find</button>`,
    html`<span class="st-fwhere">Looks in ${where}. Nothing comes in until you choose.</span>`);
  else if (f.phase === 'searching') inner = html`<div class="st-fprog"><span>Looking in ${f.where}… ${rows.length ? kinds(rows.length) + ' found' : ''}</span><button class="btn" data-a="fsStop">Stop</button></div>${rows.map(row)}`;
  else if (f.phase === 'none') inner = html`<p class="st-inote">No songbooks, libraries or song files were found in ${[...FIND_PLACES, ...f.extra].join(', ')}.</p>
    <div class="st-rmacts"><button class="btn" data-a="fsAnother">Search Another Folder…</button><button class="btn" data-a="fsFind">Find Again</button></div>`;
  else if (f.phase === 'results') inner = html`${rows.map(row)}
    <div class="st-rmacts st-ffoot"><span class="st-inote">${total ? `${fmtN(total)} new ${total === 1 ? 'song comes' : 'songs come'} in, each songbook or library as a library of its own name.` : 'Tick what to bring in.'} Songs already here stay out.</span><button class="btn" data-a="fsFind">Find Again</button><button class="btn primary" data-a="fsImport" ${{ disabled: !total }}>Import New Songs</button></div>`;
  else if (f.phase === 'importing') inner = html`<div class="st-fprog"><span>Bringing in ${fmtN(f.total)} songs… ${f.pct}%</span></div><div class="st-fbar"><i style="width:${f.pct}%"></i></div>${rows.filter(r => f.picked[r.id] && !r.why && fsNew(r)).map(row)}`;
  else inner = html`<p class="st-inote"><b>${fmtN(f.total)} songs came in</b>: ${f.done.map(r => `${r.name} (${fmtN(fsNew(r))})`).join(', ')}. ${f.skipped ? `${fmtN(f.skipped)} already in your library were left out.` : ''}</p>
    <div class="st-rmacts"><button class="btn" data-a="fsFind">Find Again</button></div>`;
  return card('Find songs on this computer', head, inner); }
A.fsFind = () => { const f = fsState(); Object.assign(f, { phase: 'searching', rows: [], picked: {}, where: 'Documents' }); render(); const all = state.findNone ? [] : FIND_SAMPLE.slice(); const where = ['Documents', 'Downloads', 'Desktop', 'SoftProjector’s folder', ...f.extra];
  let k = 0; const tick = () => { if (f.phase !== 'searching') return; f.where = where[Math.min(k, where.length - 1)]; if (all[k]) { f.rows.push(all[k]); if (!all[k].why && fsNew(all[k])) f.picked[all[k].id] = true; }
    k++; if (k > Math.max(all.length, where.length)) { f.phase = f.rows.length ? 'results' : 'none'; } render(); if (f.phase === 'searching') setTimeout(tick, 380); }; setTimeout(tick, 380); };
A.fsStop = () => { const f = fsState(); f.phase = f.rows.length ? 'results' : 'none'; render(); };
A.fsAnother = () => ask('Look in one more folder', 'Folder', '', v => { fsState().extra.push(v); render(); }, { placeholder: 'A folder, as the computer names it' });
C.fsPick = (v, [id]) => { fsState().picked[id] = !!v; render(); };
A.fsImport = () => { const f = fsState(), sel = f.rows.filter(r => f.picked[r.id] && !r.why && fsNew(r)); if (!sel.length) return;
  Object.assign(f, { phase: 'importing', pct: 0, total: sel.reduce((n, r) => n + fsNew(r), 0), skipped: sel.reduce((n, r) => n + r.here, 0), done: sel }); render();
  const tick = () => { f.pct = Math.min(100, f.pct + 20); if (f.pct >= 100) { f.phase = 'done'; toast(`${fmtN(f.total)} songs came in from ${sel.length} ${sel.length === 1 ? 'songbook' : 'songbooks and libraries'}`); } render(); if (f.phase === 'importing') setTimeout(tick, 300); }; setTimeout(tick, 300); };
const TIMELY_ROW = { in_step: 'Up to date', changed: 'Changed here', newer: 'Changed here; newer in TimelyChurch', removed: 'Removed in TimelyChurch', held: 'Waiting for its song' };
const integSaid = t => t ? html`<p class="st-isaid">${t}</p>` : '';      // something said calmly: nothing to take care of, only to know
const integLead = t => html`<p class="st-ilead">${t}</p>`;
const integWarn = t => t ? html`<p class="st-iwarn">${t}</p>` : '';
// NDI's own card (the owner, 28 November: "have it download ndi but then also do a check for updates for ndi", "have it
// 'install update'", and "should be on mac and windows too not just linux"). One row at one height, the same on every system:
// the version installed, Check for Updates, and Install Update when a newer one may be out. On Linux the app downloads NDI
// into its own folder and shows NDI's licence to accept. On a Mac and Windows it downloads NDI's own installer and opens it:
// NDI's window may ask for the computer's password; SoftPresenter never does. NDI publishes no list of versions, so the row
// says a newer one "may be available", never its number.
const ndiUp = () => state.ndiUp || (state.ndiUp = { phase: 'idle', pct: 0, v: '6.1.1', at: '' });
const NDI_HELD = 'NDI’s installer resets this computer’s network settings. Install it when nothing is on screen.';
const ndiHeld = () => ndiVia() && updLive();
function ndiRow() { const n = ndiUp(), none = ndiState() === 'none', held = ndiHeld();
  const V = { none: { t: 'NDI isn’t installed on this computer.', m: ndiVia() ? 'SoftPresenter downloads NDI’s own installer and opens it.' : 'SoftPresenter downloads it and keeps it in its own folder.', key: 'Install NDI', a: 'ndiIn:open' },
    idle: { t: `NDI ${n.v} is installed.`, m: n.updated ? `Updated at ${n.at}.` : n.at ? `Checked at ${n.at}. No newer NDI was found.` : 'Not checked yet', key: 'Check for Updates', a: 'ndiUp:check' },
    checking: { t: 'Checking…', key: 'Check for Updates', off: true },
    // An update happens in the row itself, with no window (the owner, 28 November: "instead of a popup … a download bar show and a
    // percentage, and then once installed it would switch view to installed"). The window is for the first install, where NDI's
    // licence is read and accepted; an update whose licence differs from the one accepted opens the window at its Licence step.
    newer: { t: `A newer NDI may be available. You have ${n.v}.`, key: 'Install Update', a: 'ndiUp:update' },
    updating: { t: `Updating NDI… ${n.pct}%`, m: `${Math.round(NDI_MB * n.pct / 100)} of ${NDI_MB} MB`, bar: n.pct, key: 'Cancel', a: 'ndiUp:cancel' },
    downloaded: { t: 'The NDI update is downloaded.', m: held ? 'NDI’s installer resets this computer’s network settings. Install it when nothing is on screen.' : 'Install opens NDI’s installer. It resets this computer’s network settings.', key: 'Install', a: 'ndiUp:install', ...(held ? { off: true, under: 'Something is on screen' } : {}) },
    finishing: ndiVia() ? { t: 'NDI’s installer is open. Follow its steps.', m: 'Windows asks for an administrator’s permission.', key: 'Cancel', off: true } : { t: 'Installing NDI…', key: 'Cancel', off: true },
    upfailed: { t: `NDI couldn’t be updated: ${NDI_WHY[n.why] || NDI_WHY.network}.`, m: `NDI ${n.v} is still installed.`, key: 'Try Again', a: 'ndiUp:update' },
    busy: { t: 'NDI is being installed…', m: 'Its window is open.', key: 'Show…', a: 'ndiIn:show' } };
  if (held) for (const k of ['none', 'newer', 'upfailed']) Object.assign(V[k], { m: NDI_HELD, off: true, under: 'Something is on screen' });
  const now = state.ndiIn && state.ndiIn.phase !== 'about' && state.ndiIn.phase !== 'done' ? 'busy' : none && n.phase === 'idle' ? 'none' : n.phase, w = V[now] || V.idle, ids = Object.keys(V), keys = [...new Set(ids.map(i => V[i].key))];
  return html`<div class="sline up-row ${now === 'newer' ? 'ni-newer' : ''}" data-ndi="${now}"><div><b>NDI</b><span class="up-stack">${ids.map(i => html`<span class="${i === now ? 'now' : 'alt'}"><span class="up-t">${V[i].t}</span><span class="up-m">${V[i].m || ''}</span></span>`)}</span>${w.bar != null ? html`<progress class="ni-rowbar" max="100" value="${w.bar}" aria-label="Downloading"></progress>` : ''}</div>
    <div class="ctl up-ctl"><button class="btn ${now === 'newer' || now === 'upfailed' || now === 'downloaded' ? 'ni-amber' : ''}" data-a="${w.a || 'ndiUp:check'}" ${{ disabled: !!w.off }}>${keepWidth(keys.indexOf(w.key), keys)}</button><span class="up-under">${w.under || ''}</span></div></div>`; }
let ndiUpT = 0;
// the last step of an update: on Windows NDI's installer opens here, so it happens only on the operator's click or straight after
// the download they started, never by itself when the screens clear (the security review, 28 November)
const ndiUpFinish = () => { const n = ndiUp(); n.phase = 'finishing'; render(); clearTimeout(ndiUpT); ndiUpT = setTimeout(() => { state.ndiNewer = false; Object.assign(n, { phase: 'idle', v: NDI_NEW, at: updClock(), updated: true }); render(); toast(`NDI is updated to ${NDI_NEW}. Screens sent over NDI use it from the next start.`); }, 1100); };
A.ndiUp = ([what]) => { const n = ndiUp(), go = (phase, more = {}) => { Object.assign(n, { phase }, more); if (state.mode === 'settings') render(); }, clock = () => { const d = new Date(); return `${d.getHours() % 12 || 12}:${String(d.getMinutes()).padStart(2, '0')}`; };
  clearTimeout(ndiUpT);
  if (what === 'check') { go('checking', { updated: false }); ndiUpT = setTimeout(() => go(state.ndiNewer ? 'newer' : 'idle', { at: clock() }), 500); }
  if (what === 'update') { if (state.ndiLicenceChanged) { state.ndiIn = null; ndiIn(); return ndiInSheet(); }      // a changed licence is read and accepted first, in the window
    go('updating', { pct: 0 }); const fail = state.ndiFail, run = () => { ndiUpT = setTimeout(() => { if (n.phase !== 'updating') return;
      if (fail && n.pct >= 34) { state.ndiFail = null; return go('upfailed', { why: fail }); }
      if (n.pct < 100) { go('updating', { pct: Math.min(100, n.pct + 9) }); return run(); }
      if (ndiHeld()) return go('downloaded');      // Windows, something on screen: it waits for a click, and never opens by itself
      ndiUpFinish(); }, 260); }; run(); }
  if (what === 'install') { if (ndiHeld()) return refuse('Something is on screen'); ndiUpFinish(); }
  if (what === 'cancel') { go(state.ndiNewer ? 'newer' : 'idle'); toast('The update was cancelled. What was downloaded has been deleted.'); }
  if (what === 'remove') confirmDo('Remove NDI?', ndiVia() ? 'This runs NDI’s own uninstaller, which takes NDI off this PC for every program. Windows asks for an administrator’s permission.' : 'This deletes the NDI that SoftPresenter downloaded. Screens sent over NDI stop the next time SoftPresenter starts.', 'Remove', () => { state.ndiInstalled = false; state.ndi = 'none'; go('idle'); toast('NDI was removed. Restart SoftPresenter to stop using it.'); }); };

// Installing NDI, first time or an update (designed 28 November; the owner: "when first installing ndi it will ask to accept
// eula and that whole view too needs to be designed correctly"). One window at one size, the same steps and words on a Mac,
// Windows and Linux: what NDI is; the download with its bar; NDI's own licence to read and accept; then the install. Only
// the last step differs: on Linux SoftPresenter unpacks NDI into its own folder; on a Mac and Windows NDI's own installer
// opens and does it. Closed part way (Esc), it carries on: the card's row says so and its key shows the window again. Cancel
// deletes what was downloaded. Each failure says why in plain words, with Try Again.
const NDI_NEW = '6.2.0';      // (NDI_MB, the download's size, is with the older download code below)
const ndiIn = () => state.ndiIn || (state.ndiIn = { phase: 'about', pct: 0, why: '', seen: false });
const NDI_WHY = { network: 'there is no internet connection', blocked: 'this network checks secure connections and blocked it', disk: 'this computer’s disk is full', file: 'the download wasn’t what NDI usually sends', closed: 'NDI’s installer was closed before it finished' };
let ndiInT = 0;
const ndiVia = () => WINDOWS || !!state.ndiInstaller;      // NDI's own installer does the installing (Windows)
function ndiInSheet() { const n = ndiIn(), up = ndiState() !== 'none', ph = n.phase, own = !ndiVia(), steps = own ? ['Download', 'Licence', 'Install'] : ['Download', 'Install'], last = steps.length - 1, at = { about: -1, downloading: 0, licence: 1, installing: last, installer: last, done: last + 1, failed: Math.min(n.failedAt ?? 0, last) }[ph];
  const bar = html`<div class="ni-steps" aria-hidden="true">${steps.map((t, i) => html`<span class="${i < at ? 'done' : i === at ? 'on' : ''}"><i>${i < at ? I.check : i + 1}</i>${t}</span>`)}</div>`;
  const body = { about: html`<p class="ni-lead">NDI sends video over your network: a screen to a live stream, or a camera into a slide.</p>
      <ul class="ni-facts"><li>It is free, and made by NDI, not by SoftPresenter.</li><li>The download is about ${NDI_MB} MB, from NDI’s own server.</li><li>${own ? 'You accept NDI’s licence before anything is installed.' : 'NDI’s installer shows you NDI’s licence before it installs anything.'}</li><li>${own ? 'SoftPresenter keeps NDI in its own folder, and can remove it again.' : 'NDI’s own installer does the installing. Windows asks for an administrator’s permission; SoftPresenter never asks for a password.'}</li></ul>${ndiHeld() ? html`<p class="ni-sub ni-held">${NDI_HELD}</p>` : ''}`,
    downloading: html`<p class="ni-lead">Downloading NDI… ${n.pct}%</p><progress class="up-bar ni-bar" max="100" value="${n.pct}" aria-label="Downloading"></progress><p class="ni-sub mono">${Math.round(NDI_MB * n.pct / 100)} of ${NDI_MB} MB</p>`,
    // Linux has NDI's licence text (it comes in the download) and shows it whole. A Mac's download carries none, so the step
    // names the licence and links to NDI's own page for it; Accept is the same.
    licence: LINUX ? html`<p class="ni-lead">NDI’s licence</p><p class="ni-sub">These are NDI’s own words, as NDI ships them. Nothing is installed until you accept.</p>
      <div class="ni-lic" tabindex="0" role="document" aria-label="NDI’s licence" data-keep="ndiLic"><p><b>NDI® SDK License Agreement</b></p>${[1, 2, 3, 4, 5, 6, 7, 8].map(k => html`<p>§ ${k}. (NDI’s licence shows here word for word, read from the download. This sample stands in for it.)</p>`)}<p>End of the licence.</p></div>`
      : html`<p class="ni-lead">NDI’s licence</p><p class="ni-sub">NDI is NDI’s own software, not SoftPresenter’s. By installing it you accept NDI’s licence. Nothing is installed until you accept.</p>
      <div class="ni-licbox"><span>NDI’s licence is on NDI’s own site.</span><button class="btn" data-a="say:NDI’s licence opens in your browser, on ndi.video">Read NDI’s Licence ↗</button></div>`,
    installing: html`<p class="ni-lead">Installing NDI…</p><progress class="up-bar ni-bar" aria-label="Installing"></progress><p class="ni-sub">This takes a few seconds.</p>`,
    installer: html`<p class="ni-lead">NDI’s installer is open. Follow its steps.</p><p class="ni-sub">It shows you NDI’s licence, and Windows asks for an administrator’s permission. SoftPresenter never asks for a password. This window goes on by itself when NDI’s installer finishes.</p>`,
    // done: a tick, what is installed, and the two things it is for, each with where to do it
    done: html`<div class="ni-done"><span class="ni-tick" aria-hidden="true">${I.check}</span><p class="ni-lead">NDI ${n.wasUpdate ? ndiUp().v : ndiUp().v} is installed.</p><p class="ni-sub">${n.wasUpdate ? 'Screens sent over NDI use it the next time SoftPresenter starts.' : 'It is ready to use now.'}</p></div>
      <ul class="ni-next"><li><b>Send a screen over your network</b><span>Settings › Screens: choose NDI for where a screen goes.</span></li><li><b>Show a camera in a slide</b><span>Edit: add an NDI Source box to a slide.</span></li></ul>`,
    failed: html`<p class="ni-lead care">NDI ${n.why === 'closed' ? 'wasn’t installed' : n.why === 'disk' ? 'couldn’t be saved' : 'couldn’t be downloaded'}: ${NDI_WHY[n.why] || NDI_WHY.network}.</p><p class="ni-sub">${n.why === 'blocked' ? 'Try another network, such as a phone’s hotspot.' : n.why === 'closed' ? 'Nothing was changed. Try Again opens NDI’s installer again.' : 'Nothing was installed.'}</p>` }[ph];
  const cancel = { t: 'Cancel', f: () => { clearTimeout(ndiInT); state.ndiIn = null; if (ph !== 'about') toast('NDI wasn’t installed. What was downloaded has been deleted.'); return ndiInLeave(); } };
  const buttons = { about: [cancel, { t: 'Download', primary: true, keep: true, off: ndiHeld(), why: 'Something is on screen', f: () => ndiInGo('downloading', { pct: 0 }) }], downloading: [cancel],
    licence: [cancel, { t: 'Accept', primary: true, keep: true, f: () => ndiInGo('installing') }], installing: [], installer: [{ ...cancel, t: 'Stop Waiting' }],
    done: [{ t: 'Done', primary: true, f: () => { state.ndiIn = null; return ndiInLeave(); } }], failed: [{ ...cancel, t: 'Close' }, { t: 'Try Again', primary: true, keep: true, f: () => ndiInGo(n.why === 'closed' ? 'installer' : 'downloading', { pct: 0 }) }] }[ph];
  openSheet({ key: 'ndiInstall', title: up || n.wasUpdate ? 'Update NDI' : 'Install NDI', cls: 'ni', body: html`${bar}<div class="ni-body" data-ni="${ph}">${body}</div>`, buttons }); }
const ndiInShow = () => { if (state.sheet && state.sheet.key === 'ndiInstall') ndiInSheet(); else if (state.mode === 'settings') render(); };
function ndiInGo(phase, more = {}) { const n = ndiIn(); if (phase === 'failed') more.failedAt = { downloading: 0, licence: 1, installing: 2, installer: 2 }[n.phase] ?? 0; Object.assign(n, { phase }, more); clearTimeout(ndiInT); ndiInShow();
  const fail = state.ndiFail;      // a demo's failure, at the step it belongs to
  if (phase === 'downloading') { const run = () => { ndiInT = setTimeout(() => { if (n.phase !== 'downloading') return; if (fail && fail !== 'closed' && n.pct >= 34) { state.ndiFail = null; return ndiInGo('failed', { why: fail }); } if (n.pct < 100) { n.pct = Math.min(100, n.pct + 11); ndiInShow(); return run(); } ndiInGo(ndiVia() ? 'installer' : 'licence'); }, 280); }; run(); }
  if (phase === 'installing') ndiInT = setTimeout(() => ndiInDone(), 1400);
  if (phase === 'installer') ndiInT = setTimeout(() => { if (fail === 'closed') { state.ndiFail = null; return ndiInGo('failed', { why: 'closed' }); } ndiInDone(); }, 2200); }
function ndiInDone() { const n = ndiIn(), was = ndiState() !== 'none'; state.ndi = 'found'; state.ndiInstalled = true; state.ndiNewer = false; const d = new Date(); Object.assign(ndiUp(), { phase: 'idle', v: was ? NDI_NEW : ndiUp().v, at: `${d.getHours() % 12 || 12}:${String(d.getMinutes()).padStart(2, '0')}` }); n.wasUpdate = was; ndiInGo('done'); render(); }
// Opened from the setup, the window goes back to the setup's step when it is left
const ndiInLeave = () => { if (state.ndiBack) { state.ndiBack = false; suOpen(); return false; } render(); };
A.ndiIn = ([what]) => { if (what === 'open') { clearTimeout(ndiInT); state.ndiIn = null; ndiIn(); state.ndiBack = !!(state.sheet && /^su\b/.test(state.sheet.cls || '')); } ndiInSheet(); };
// Stream Deck and Companion (the owner's choices, 27 November: "App side, Companion, Elgato"; "Choose at pairing"; "A code shown
// in the app"; and on 26 November "they have streamdeck and their volunteers rely on that"). This card only connects: the
// buttons are set up in Companion or the Stream Deck app. Pairing never uses the Remote Control password.
const DECK_SECS = 120, DECK_DEMO_PAIRS_AT = 8; let deckT = 0;
const deckP = () => state.deckPair || (state.deckPair = { phase: 'code', code: '482 913', left: DECK_SECS, edit: false, name: rmSet().local ? 'Stream Deck plugin on a Mac' : 'Companion on studio-pc' });
const deckClock = n => `${Math.floor(n / 60)}:${String(n % 60).padStart(2, '0')}`;
const deckStop = () => { clearTimeout(deckT); deckT = 0; };
const deckTick = () => { deckStop(); deckT = setTimeout(() => { const p = state.deckPair; if (!p || p.phase !== 'code') return; p.left -= 1;
  if (p.left <= 0) p.phase = 'expired';
  else if (p.left === DECK_SECS - DECK_DEMO_PAIRS_AT) deckDone();      // the prototype's stand-in for a device typing the code
  if (state.sheet && state.sheet.key === 'deckPair') deckSheet(); if (p.phase === 'code') deckTick(); }, 1000); };
const deckDone = () => { const p = deckP(), r = rmSet(); p.phase = 'paired'; r.devices.push({ id: 'n' + (r.devices.length + 1) + 'x7', kind: 'paired', role: p.edit ? 'all' : 'show', name: p.name, first: 'today', last: 0, ip: r.local ? '127.0.0.1' : '192.168.1.60' }); };
function deckSheet() { const p = deckP(), r = rmSet(), pairs = r.fingerprint.split(':'), ph = p.phase;
  const fresh = { t: 'New Code', primary: true, keep: true, f: () => { state.deckPair = null; deckP(); deckTick(); deckSheet(); return false; } };
  const body = {
    // the code and its time left in fixed-width figures, so nothing moves each second; the switch's two lines are the same length
    code: html`<div class="dp-code"><span class="dp-digits mono" aria-label="Pairing code">${p.code}</span><span class="dp-left mono">Valid for ${deckClock(p.left)}, for one device</span></div>
      <div class="dp-row"><div><b>Also allow editing</b><span>${p.edit ? 'On: it can do everything the phone remote can, editing and deleting included.' : 'Off: it runs the show. It can’t edit or delete songs, playlists, themes, screens or settings.'}</span></div>${onoff(p.edit, 'deckEdit')}</div>
      <span class="cap dp-cap">It must show this key fingerprint</span><div class="st-rmfp mono dp-fp">${pairs.slice(0, 16).join(':')}<br>${pairs.slice(16).join(':')}</div>
      <ul class="dp-steps">${r.local ? html`<li><b>Stream Deck app</b><span>On this computer: drag a SoftPresenter key onto the deck, then type the code in its settings.</span></li><li><b>Companion</b><span>On another computer it can’t pair while Remote Control listens on this computer only.</span></li>`
        : html`<li><b>Companion</b><span>Add a connection, search for SoftPresenter, pick this computer, type the code.</span></li><li><b>Stream Deck app</b><span>Drag a SoftPresenter key onto the deck, then type the code in its settings.</span></li>`}</ul>`,
    paired: html`<div class="ni-done"><span class="ni-tick" aria-hidden="true">${I.check}</span><p class="ni-lead">Paired: ${p.name}</p><p class="ni-sub">${p.edit ? 'It can do everything, editing included.' : 'It runs the show. It can’t edit or delete anything.'}</p></div>
      <ul class="ni-next"><li><b>Set up its buttons</b><span>In Companion or the Stream Deck app, pick from SoftPresenter’s actions and macros.</span></li><li><b>Forget it any time</b><span>Settings › Integrations › Stream Deck and Companion.</span></li></ul>`,
    expired: html`<p class="ni-lead care">The code ran out.</p><p class="ni-sub">Nothing was paired. A code is good for 2 minutes and for one device.</p>`,
    closed: html`<p class="ni-lead care">Pairing closed after five wrong codes.</p><p class="ni-sub">Nothing was paired. If nobody here was typing a code, someone on the network was guessing it: check who is on the network before pairing again.</p>` }[ph];
  const buttons = { code: [{ t: 'Cancel' }], paired: [{ t: 'Done', primary: true }], expired: [{ t: 'Close' }, fresh], closed: [{ t: 'Close' }, fresh] }[ph];
  openSheet({ key: 'deckPair', title: 'Pair a Device', cls: 'ni dp', body: html`<div class="dp-body" data-dp="${ph}">${body}</div>`, buttons, shut: () => { deckStop(); state.deckPair = null; if (state.mode === 'settings') render(); } }); }
A.deckPair = () => { if (!DOC.settings.remote) return refuse('Remote Control is off'); state.deckPair = null; deckP(); deckTick(); deckSheet(); };
A.deckEdit = () => { const p = deckP(); if (p.phase !== 'code') return; p.edit = !p.edit; deckSheet(); };
// Request an Integration (the owner, 28 November: "the card beside that says 'more to come' can we put in so people can request
// integrations, and then have a popup with the necessary info for them to fill out of what they want and also how we can
// contact them if so"). What is typed stays until it is sent, however the window is left. No contact details: asked who would write back, he said
// "nobody writes back, it just shows in an update", so none are collected.
const ASK_WHY = { network: 'there is no internet connection', server: 'the server didn’t answer' }; let askT = 0;
// Report a Problem or Ask for Something (the owner, 28 November: "for non technical people i think in the app settings, we should
// remove or hide the 'setup softpresenter' and instead put a 'report/request feature' button … a popup will show and they can
// fill it out to what they need, also with that it will grab log of their machine and whatnot so we know to what system they
// mean"). It grows from Request an Integration: one window, three kinds, the same three fields under each kind's own words, so
// choosing a kind moves nothing. Nobody writes back; no name, no email.
const ASK_KINDS = { problem: { t: 'Something Isn’t Working', a: 'What isn’t working, in a few words', b: 'What happens, and what should happen instead?', c: 'What were you doing just before?', ph: 'For example: the video froze on the second song' },
  idea: { t: 'An Idea', a: 'The idea, in a few words', b: 'What should SoftPresenter do?', c: 'How would your church use it?', ph: 'For example: a countdown that starts by itself at 9:55' },
  connect: { t: 'Connect an App or Device', a: 'App, service or device', b: 'What should it do in SoftPresenter?', c: 'How does your church use it?', ph: 'For example: bring this week’s set list in as a playlist' } };
const askSt = () => state.integAsk || (state.integAsk = { phase: 'form', kind: 'problem', app: '', what: '', how: '', incl: true, see: false, why: null });
const askRead = () => { const a = askSt(); for (const k of ['app', 'what', 'how']) { const el = $('ask-' + k); if (el) a[k] = el.value; } return a; };
function askSheet() { const a = askSt(), ph = a.phase, busy = ph === 'sending', os = APPLE ? 'macOS' : WINDOWS ? 'Windows' : 'Linux', off = { disabled: busy }, K = ASK_KINDS[a.kind] || ASK_KINDS.problem;
  const kinds = html`<div class="seg ra-kinds" role="radiogroup" aria-label="What it is">${Object.entries(ASK_KINDS).map(([k, v]) => html`<button class="${a.kind === k ? 'on' : ''}" role="radio" aria-checked="${a.kind === k ? 'true' : 'false'}" data-a="askKind:${k}" ${off}>${v.t}</button>`)}</div>`;
  const fields = html`<label class="ra-f"><span>${K.a}</span><input class="field" id="ask-app" value="${a.app}" maxlength="80" ${off}></label>
      <label class="ra-f"><span>${K.b}</span><textarea class="field ra-t" id="ask-what" rows="3" placeholder="${K.ph}" maxlength="600" ${off}>${a.what}</textarea></label>
      <label class="ra-f"><span>${K.c} <i>Optional</i></span><textarea class="field ra-t" id="ask-how" rows="2" maxlength="600" ${off}>${a.how}</textarea></label>`;
  // what goes with it, shown whole in the fields' place (the same height), so the window keeps its size
  const sent = html`<p class="ra-note">This is all that goes with what you typed. It is cleaned as the anonymous reports are: no song words, no Bible text, no file names.</p><pre class="mono ra-sent" tabindex="0">${`Version: ${APP_VERSION} (a1b2c3d, development)\nSystem: ${os} 15.1, arm64\nProcessor: Apple M2, 8 cores\nMemory: 16 GB\nGraphics: Apple M2, Metal\nDisplays: 1920 × 1080 at 2×, 60 Hz (main); 1920 × 1080 at 1×, 60 Hz\nScreens: 2, 2 on (a display; NDI)\nNDI: yes · DeckLink: no · FFmpeg: yes\nLanguage: English\nRunning for: 2 h 14 min\n\nThe log’s last lines that pass the cleaning (19):\nshow  slide 3 went on screen\nvideo  opened in 0.4 s\nvideo  dropped 3 frames\nshow  cleared all\n…`}</pre>`;
  const form = html`${kinds}${a.see ? sent : fields}
      <div class="ra-incl"><label class="ra-tick"><input type="checkbox" id="ask-incl" data-c="askIncl" ${{ checked: a.incl, disabled: busy }}><span>Include this computer’s details and its recent log</span></label><button class="btn sm" data-a="askSee" ${{ disabled: busy || !a.incl }}>${keepWidth(a.see ? 1 : 0, ['See What’s Sent', 'Back to the Form'])}</button></div>
      <p class="ra-note">${a.incl ? 'They tell us which system you mean.' : `Only what you typed is sent, with SoftPresenter ${APP_VERSION} and ${os}.`} No name, no email. Nobody writes back: fixes and new things show in What’s new.</p>
      <p class="ra-say ${ph === 'failed' ? 'care' : ''}" aria-live="polite">${busy ? 'Sending…' : ph === 'failed' ? `It couldn’t be sent: ${ASK_WHY[a.why] || ASK_WHY.network}. What you typed is kept.` : ''}</p>`;
  const body = ph === 'sent' ? html`<div class="ni-done"><span class="ni-tick" aria-hidden="true">${I.check}</span><p class="ni-lead">Sent. Thank you.</p><p class="ni-sub">We read every one. ${a.kind === 'problem' ? 'When it’s fixed, What’s new will say so.' : 'If it’s built, What’s new will say so.'}</p></div>
      <ul class="ni-next"><li><b>What happens next</b><span>${a.kind === 'problem' ? 'Problems that stop a service come first.' : 'Requests are weighed together: the more churches ask for one, the sooner it comes.'}</span></li></ul>` : form;
  const send = { t: ph === 'failed' ? 'Try Again' : 'Send', primary: true, keep: true, f: () => { askGo(); return false; } };
  const buttons = ph === 'sent' ? [{ t: 'Done', primary: true }] : busy ? [] : [{ t: 'Open an Issue on GitHub ↗', f: () => { askRead(); toast('GitHub opens in your browser, with a new issue'); return false; }, keep: true }, { t: 'Cancel', f: () => { askRead(); } }, send];
  openSheet({ key: 'integAsk', title: 'Report a Problem or Ask for Something', cls: 'ni ra', body: html`<div class="ra-body" data-ra="${ph}" data-kind="${a.kind}">${body}</div>`, buttons, shut: () => { clearTimeout(askT); const x = state.integAsk; if (x && (x.phase === 'sent')) state.integAsk = null; else if (x) { askRead(); x.see = false; if (x.phase === 'sending') x.phase = 'form'; } } }); }
const askGo = () => { const a = askRead(); if (a.see) { a.see = false; askSheet(); } if (!a.app.trim() || !a.what.trim()) return refuse(a.kind === 'connect' ? 'Say which app or device, and what it should do' : 'Say what it is in a few words, and a little more below');
  a.phase = 'sending'; askSheet(); clearTimeout(askT); askT = setTimeout(() => { if (!state.integAsk || a.phase !== 'sending') return;
    if (state.integAskFail) { a.phase = 'failed'; a.why = state.integAskFail; state.integAskFail = null; } else a.phase = 'sent';
    if (state.sheet && state.sheet.key === 'integAsk') askSheet(); }, 1100); };
A.askKind = ([k]) => { const a = askRead(); if (a.phase !== 'form' && a.phase !== 'failed') return; a.kind = k; askSheet(); };
A.askSee = () => { const a = askRead(); a.see = !a.see; askSheet(); };
C.askIncl = v => { const a = askRead(); a.incl = !!($('ask-incl') || {}).checked; if (!a.incl) a.see = false; askSheet(); };
// the Integrations card opens it at Connect an App or Device; Settings' key opens it at Something Isn't Working
A.integAsk = () => { const a = askSt(); if (a.phase === 'sent') state.integAsk = null; askSt().kind = 'connect'; askSheet(); };
A.report = () => { const a = askSt(); if (a.phase === 'sent') state.integAsk = null; if (!askSt().app && !askSt().what) askSt().kind = 'problem'; askSheet(); };
function integPage(it, card) {
  if (it.id === 'deck') { const r = rmSet(), on = !!DOC.settings.remote, devs = deckDevs();
    return [integLead('Run the show from the buttons your volunteers already use. The buttons are set up in Companion or the Stream Deck app; here you only pair them.'),
      card('Paired devices', devs.length ? 'What each may do is chosen when it is paired' : '', html`${on ? '' : html`<div class="dp-off">${stLine('Remote Control is off', html`<button class="btn" data-a="section:Phone remote">Phone Remote</button>`,
          r.password ? 'Stream Deck and Companion connect through it. Until it is on, paired devices can’t connect and no new one can pair.' : 'Stream Deck and Companion connect through it. It needs its password set first, then switching on. Pairing never uses that password.')}</div>`}${devs.length ? devs.map(d => stLine(d.name, html`<button class="btn" data-a="rmForget:${d.id}">Forget</button>`, `${DECK_ROLE[d.role]} · last seen ${rmAgo(d.last)} · ${d.ip}`)) : html`<p class="st-rmnote">None yet.</p>`}
        ${stLine('Pair a device', html`<button class="btn ${devs.length || !on ? '' : 'primary'}" data-a="deckPair" ${{ disabled: !on }}>Pair a Device…</button>`, devs.length ? 'Shows a one-time code to type into Companion or the Stream Deck app. To change what a device may do, forget it and pair it again.' : 'Shows a one-time code to type into Companion or the Stream Deck app', on ? '' : 'Remote Control is off')}`),
      html`${r.local ? html`<p class="sc-note">Remote Control listens on this computer only (Settings › Phone remote), so only a Stream Deck plugged into this computer can connect. A Companion on another computer can’t.</p>` : ''}
        <p class="sc-note">Anyone who can open Companion can press its buttons, so set Companion’s own admin password.</p>`].filter(Boolean); }
  if (it.id === 'ndi') return [card('NDI', 'Video over the network: screens out, cameras in', html`${ndiRow()}
      ${stLine('Where it’s used', html`<button class="btn" data-a="section:Screens">Screens</button>`, 'A screen’s “Where does it go?” can be NDI. In Edit, an NDI Source box shows a camera or another computer in a slide.')}
      ${ndiState() === 'none' ? '' : stLine('Remove NDI', html`<button class="btn quiet" data-a="ndiUp:remove">Remove…</button>`, ndiVia() ? 'Runs NDI’s own uninstaller. Windows asks for an administrator’s permission.' : 'Deletes the NDI that SoftPresenter downloaded')}
      <p class="sc-note">NDI® is a registered trademark of Vizrt NDI AB.</p>`)];
  if (it.id === 'wla') return wlaPage(card);
  if (it.id === 'ha') { const h = haSt(), f = h.found;
    const about = integLead('Home Assistant runs the lights and the rest of the building in many churches. Connected, SoftPresenter can turn on a scene, run a script, or set a light, as a step in a macro, on a slide, or when a video or picture starts or ends. The show never waits for it: if Home Assistant is slow or away, the video plays on and a notice says the step didn’t work.');
    const plain = haLocal(h.addr) ? html`<p class="st-inote">This address isn’t encrypted: fine on the church’s own network, where it stays. An address outside it needs https://.</p>` : '';
    if (!h.on) return [about, card('Connect', 'With a token made in Home Assistant', html`${integWarn(h.refused)}
      ${stLine('Address', html`<input class="field st-clink" id="haAddr" value="${h.addr}" placeholder="http://homeassistant.local:8123" aria-label="Address">`, 'Its address on the church’s network, as you open it in a browser')}
      ${stLine('Access token', html`<input class="field st-clink" id="haToken" type="password" aria-label="Access token">`, 'In Home Assistant, open your profile, then Security, and make a long-lived access token. It is kept in this computer’s secure store, never in a file or the log.')}
      ${plain}<div class="st-rmacts"><span class="st-inote">Tries the address and the token, then reads the scenes, scripts and lights</span><button class="btn primary" data-a="haConnect">Connect</button></div>`)];
    const chips = l => html`<span class="st-hachips">${l.map(n => html`<span class="pill">${n}</span>`)}</span>`;
    return [about,
      h.unreachable ? card('Can’t reach it', 'The steps that use it do nothing until it’s back', html`<p class="st-iwarn">Home Assistant can’t be reached at ${h.addr}. Check that it’s on and on the same network as this computer.</p>
        <div class="st-rmacts"><button class="btn" data-a="haRetry">Try Again</button></div>`) : '',
      card('What it found', `${f.scenes.length + f.scripts.length + f.lights.length} to choose from in the Add action menus`, html`
        ${stLine(`Scenes · ${f.scenes.length}`, chips(f.scenes))}${stLine(`Scripts · ${f.scripts.length}`, chips(f.scripts))}${stLine(`Lights · ${f.lights.length}`, chips(f.lights))}
        <p class="st-inote">Read from Home Assistant when a menu opens, and again in the background. A name changed there changes here.</p>`),
      card('Connection', h.unreachable ? 'Can’t reach it' : `Home Assistant ${h.version}`, html`
        ${stLine(`Connected to ${h.addr}`, html`<button class="btn" data-a="haRetry">Test Again</button><button class="btn" data-a="haDisconnect">Disconnect</button>`, 'Disconnect forgets the token on this computer; the steps that use Home Assistant stay, dimmed, until it is connected again')}${plain}`)];
  }
  if (it.id === 'vox') { const v = DOC.voxlive;
    const about = integLead('VoxLive translates the sermon as it is preached, and shows it as captions on its screens. Connected, SoftPresenter shows your church’s VoxLive screens as the slides of a VoxLive item (under LIBRARY, and in playlists) and in the VoxLive tab beside the screens: one click puts the captions on screen in place of a verse, and a click on the verse brings it back.');
    const connect = card('Connect', 'With a key made in VoxLive', html`${integWarn(v.refused)}
      ${stLine('Key', html`<input class="field" id="voxKey" type="password" placeholder="Paste the key made in VoxLive" aria-label="Key"><button class="btn primary" data-a="voxConnect">Connect</button>`,
        APPLE ? 'In VoxLive, open Settings › API keys and make a key with the screens permissions (read and write). Paste it here. It is kept in this Mac’s Keychain and sent only to VoxLive.'
        : WINDOWS ? 'In VoxLive, open Settings › API keys and make a key with the screens permissions (read and write). Paste it here. It is kept in Windows’ Credential Manager and sent only to VoxLive.'
        : 'In VoxLive, open Settings › API keys and make a key with the screens permissions (read and write). Paste it here. It is kept in this computer’s keyring and sent only to VoxLive.')}`);
    if (!v.connected) return [about, connect];
    return [about, card('Your VoxLive screens', `${v.screens.length} ${v.screens.length === 1 ? 'screen' : 'screens'}`, html`
        ${v.screens.length ? v.screens.map(sc => stLine(sc.name, html`<button class="btn" data-a="voxLook:${sc.id}">Change Look ›</button>`, `${sc.mode === 'Scripture' ? 'Scripture' : 'Captions'} · ${sc.lang} · Change how this screen looks, here; it is saved to VoxLive`))
          : html`<p class="st-inote">No screens yet. Make one in VoxLive (Screens), then Find Screens Again.</p>`}
        <p class="st-inote">A screen’s live display is opened only on your real screens, where it shows the captions (and can start that language’s translation); previews use its free test pattern.</p>`),
      card('Connection', 'The key, kept on this computer', html`${integWarn(v.trouble)}
        ${stLine('Key', html`<span class="st-key mono" style="text-transform:none">${v.key}…</span><button class="btn" data-a="voxRefresh">Find Screens Again</button><button class="btn" data-a="voxDisconnect">Disconnect</button>`,
          'Disconnect forgets the key on this computer (it stays in VoxLive until you revoke it there)')}`)];
  }
  if (it.id === 'canva') { const c = canvaSt(), on = !!DOC.settings.canva;
    const about = integLead('Keeps the announcements video fresh from your church’s Canva presentation. The pages above a divider page are exported as a 1080p video into the library’s Media › Canva Sync folder, which the media playlist Announcements follows, so the video joins the media bin by itself. Nothing happens while SoftPresenter is closed.');
    if (!on) return [about, card('Connect', 'Canva Sync uses an integration your church makes in Canva', html`${integWarn(c.refused)}
        <p class="st-inote">${APPLE ? 'Make an integration of your church’s own in Canva’s developer portal (canva.com/developers, Your integrations). Under Scopes tick design:content:read; under Authentication add the redirect URL below; then copy its client ID and make a secret. The secret and the sign-in are kept in this Mac’s Keychain and sent only to Canva.'
          : WINDOWS ? 'Make an integration of your church’s own in Canva’s developer portal (canva.com/developers, Your integrations). Under Scopes tick design:content:read; under Authentication add the redirect URL below; then copy its client ID and make a secret. The secret and the sign-in are kept in Windows’ Credential Manager and sent only to Canva.'
          : 'Make an integration of your church’s own in Canva’s developer portal (canva.com/developers, Your integrations). Under Scopes tick design:content:read; under Authentication add the redirect URL below; then copy its client ID and make a secret. The secret and the sign-in are kept in this computer’s keyring and sent only to Canva.'}</p>
        ${stLine('Redirect URL', html`<span class="st-key mono" style="text-transform:none">${c.redirect}</span><button class="btn" data-a="say:Redirect URL copied">Copy</button>`)}
        ${stLine('Client ID', html`<input class="field" id="canvaId" aria-label="Client ID">`)}
        ${stLine('Client secret', html`<input class="field" id="canvaSecret" type="password" aria-label="Client secret">`)}
        <div class="st-rmacts">${c.syncing === 'signin' ? html`<span class="st-inote">Waiting for the sign-in in the browser…</span><button class="btn" data-a="canvaStop">Stop</button>` : html`<span class="st-inote">Opens Canva’s sign-in in your browser</span><button class="btn primary" data-a="canvaSignIn">Sign In with Canva</button>`}</div>`),
      APPLE && c.oldScript ? card('The old sync script', 'Found on this Mac', html`<p class="st-inote">This Mac has the sign-in of the old Canva sync script. SoftPresenter can take it over: it reads it from there itself, keeps it in the Keychain, and takes the script’s token file away. Then switch the old script off.</p>
        <div class="st-rmacts"><button class="btn" data-a="canvaSet:1">Use the Sign-in from the Old Sync Script</button></div>`) : ''];
    const pages = Array.from({ length: c.pages }, (_, k) => k + 1);
    const divLine = !c.divider ? 'No divider page chosen yet: read the pages and click it.' : c.divider === 2 ? `Divider: page ${c.divider}. Page 1 goes in the video; drag old slides below it in Canva.` : `Divider: page ${c.divider}. Pages 1–${c.divider - 1} go in the video; drag old slides below it in Canva.`;
    return [about,
      card('Sync', c.divider ? 'The announcements video' : 'Choose the design first', html`
        ${stLine(c.syncing ? (c.syncing === 'export' ? 'Downloading… 64%' : 'Reading the design’s pages…') : `Last updated ${c.updated}`, c.syncing
          ? html`<button class="btn" data-a="canvaStop">Stop</button>` : html`<button class="btn primary" data-a="canvaSync" ${{ disabled: !c.divider }}>Sync Now</button>`,
          c.syncing ? 'Stop: the video in the media bin stays as it was' : c.file)}
        <p class="st-inote">To fetch a fresh video each time SoftPresenter opens, make a macro with the step Sync from Canva and tick Run When SoftPresenter Opens. A new video replaces the old one; one playing takes the new one over at the end of its pass, so the loop carries on.</p>`),
      card('The presentation', 'Its link and its divider page', html`
        ${stLine('Link', html`<input class="field st-clink" id="canvaLink" placeholder="${c.design || 'https://www.canva.com/design/…'}" aria-label="The presentation’s link"><button class="btn" data-a="canvaRead">${keepWidth(c.pages ? 1 : 0, ['Read Pages', 'Read Pages Again'])}</button>`, 'Paste the presentation’s link (in Canva, Share › Copy link), then choose its divider page.')}
        ${c.pages ? html`<div class="st-pages" role="list">${pages.map(n => html`<button class="st-pg ${n === c.divider ? 'div' : c.divider && n < c.divider ? 'in' : ''}" data-a="canvaDivider:${n}" role="listitem" aria-label="Make page ${n} the divider"><span class="pic"></span><span class="nm">${n === c.divider ? `${n} · divider` : n}</span></button>`)}</div>
          <p class="st-inote"><b>${divLine}</b> Click the divider page. Canva can’t tell SoftPresenter which slides are hidden, so the divider says where the video stops.</p>` : ''}`),
      card('Where it goes', 'In the library and the media bin', html`<p class="st-inote">Media › Canva Sync in the library, followed by the media playlist Announcements (made when the divider is chosen). One video is kept there, named with its day and time so volunteers can read it.</p>`),
      card('Account', 'Signed in', stLine('Signed in', html`<button class="btn" data-a="canvaDisconnect">Disconnect</button>`, `integration ${c.hint} · Disconnect forgets the sign-in on this computer (it stays in Canva until you take it back there)`))];
  }
  const t = timelySt();
  const about = integLead('Your church’s upcoming setlists and service plans in TimelyChurch become playlists here, and their songs join the library with their translations, kept up to date during the week. A song or playlist you change here is never overwritten: TimelyChurch’s newer version is only offered. SoftPresenter tells TimelyChurch which songs were shown in each service, for your church’s song use report.');
  // Not connected. One place for what there is to say, over everything else: a wait before another code calmly (there is
  // nothing to do but wait), the rest in amber. How long a code is stands under the field's name before anything is
  // typed, and Connect is greyed until what is typed is that long (and through a wait), so a slip is put right in the
  // field and never sent.
  if (!t.on && !t.unread) { const typed = ($('timelyCode') || {}).value || '', ready = timelyFits(typed) && !t.pairing && !t.wait;
    return [about, card('Connect to TimelyChurch', 'With a pairing code', html`
      ${t.wait ? integSaid(TIMELY_WAIT(t.wait)) : integWarn(t.gone ? 'This computer was disconnected from TimelyChurch.' : t.said)}
      <p class="st-inote">In TimelyChurch, an administrator opens Worship › Setlists › Devices and makes a pairing code in the Presentation apps card. Type the code here. The connection is kept in this computer’s secure store and used only with TimelyChurch.</p>
      ${stLine('Pairing code', html`<input class="field" id="timelyCode" data-i="timelyCode" value="${typed}" autocomplete="off" autocapitalize="characters" spellcheck="false" aria-label="Pairing code">`, `${TIMELY_CODE[0]} to ${TIMELY_CODE[1]} characters. It works once, within 15 minutes of being made`)}
      <div class="st-rmacts">${t.pairing ? html`<span class="st-rmlead">Connecting…</span>` : ''}<button class="btn primary" id="timelyGo" data-a="timelyConnect" ${{ disabled: !ready }}>Connect</button></div>`)]; }
  // The connection is kept, but the computer's store for secrets wouldn't give it: why, that it is kept, what reads it
  // again. Amber, with Check Now lit, only where it waits for the person; read again by itself, it is said calmly.
  if (t.unread) { const [why, hint] = TIMELY_UNREAD[t.unread], waits = t.unread !== 'locked';
    return [about, card('Connection', 'Not read yet', html`
      ${waits ? integWarn(why) : integSaid(why)}
      ${stLine(t.reading ? 'Reading it again…' : 'The connection is kept', html`<button class="btn ${waits ? 'primary' : ''}" data-a="timelyRead" ${{ disabled: t.reading }}>Check Now</button><button class="btn" data-a="timelyDisconnect">Disconnect</button>`, hint)}`)]; }
  // Connected. A playlist TimelyChurch changed while its song is on screen says only that it waits, calmly, and one
  // line under the rows says what for. Paused, the row names the church without "Connected to" and says under it that
  // the connection is kept and what asks again, in place of the usual line about the keys.
  const held = t.services.some(sv => sv.held), when = `last checked ${t.checked}`;
  return [about,
    card('Upcoming services', t.services.length ? `${t.services.length} in TimelyChurch` : '', t.services.length ? html`${t.services.map(sv => { const row = sv.held ? 'held' : sv.row; return stLine(sv.name, html`<span class="st-trow ${row}">${TIMELY_ROW[row]}</span>`, `${sv.when} · ${sv.songs} ${sv.songs === 1 ? 'song' : 'songs'}`); })}
        ${held ? html`<p class="st-inote">TimelyChurch changed a playlist whose song is on screen. It is brought up to date as soon as that song is off screen.</p>` : ''}`
      : html`<p class="st-inote">No upcoming services in TimelyChurch.</p>`),
    card('Connection', t.paused ? 'Paused' : t.trouble ? 'Can’t reach it' : 'Connected', html`
      ${integWarn(t.paused || (t.trouble ? 'TimelyChurch can’t be reached. SoftPresenter keeps trying. Check this computer’s internet connection.' : ''))}
      ${stLine(t.paused ? `${t.church} · ${when}` : `Connected to ${t.church} · ${when}`, html`<button class="btn" data-a="say:Asking TimelyChurch for changes">Check Now</button><button class="btn" data-a="timelyDisconnect">Disconnect</button>`,
        t.paused ? 'The connection is kept. SoftPresenter asks TimelyChurch again by itself, about every 15 minutes, and carries on as soon as it answers. Check Now asks at once.' : 'Check Now asks TimelyChurch for changes now (it is asked every few minutes anyway). Disconnect forgets the connection on this computer; the songs and playlists it made stay')}
      ${t.waiting ? html`<p class="st-inote">${t.waiting === 1 ? '1 song shown is waiting to be told to TimelyChurch.' : `${t.waiting} songs shown are waiting to be told to TimelyChurch.`}</p>` : ''}`)];
}
A.haConnect = () => { const a = (($('haAddr') || {}).value || '').trim(), t = (($('haToken') || {}).value || '').trim(), h = haSt();
  if (!/^https?:\/\//i.test(a)) return refuse('An address starts with http:// or https://');
  if (/^http:\/\//i.test(a) && !haLocal(a)) return refuse('An address outside the church’s network needs https://');
  if (t.length < 20) { h.refused = 'Home Assistant refused that token. Make a new long-lived access token and paste all of it.'; return render(); }
  mutate(() => { Object.assign(h, { on: true, addr: a, refused: null, unreachable: false }); }); toast(`Connected to Home Assistant ${h.version}`); };
A.haRetry = () => mutate(() => { haSt().unreachable = false; });
A.haDisconnect = () => confirmDo('Disconnect Home Assistant?', 'The token is forgotten on this computer. Steps that use Home Assistant stay, dimmed, and work again once it is connected.', 'Disconnect', () => mutate(() => { haSt().on = false; }));
A.voxRefresh = () => toast('Finding the VoxLive screens again');
A.canvaSignIn = () => { const id = ($('canvaId') || {}).value || '', sec = ($('canvaSecret') || {}).value || ''; if (!id.trim() || !sec.trim()) return refuse('Fill in the client ID and the secret first'); canvaSt().syncing = 'signin'; render(); setTimeout(() => { canvaSt().syncing = null; mutate(() => { DOC.settings.canva = true; }); }, 900); };
A.canvaStop = () => { canvaSt().syncing = null; render(); };
A.canvaSync = () => { const c = canvaSt(); if (!c.divider) return refuse('No divider page chosen yet: read the pages and click it.'); c.syncing = 'export'; render(); setTimeout(() => { c.syncing = null; render(); toast('Canva Sync: a new announcements video is in the media bin'); }, 1200); };
A.canvaRead = () => { const c = canvaSt(); c.pages = c.pages || 7; render(); };
A.canvaDivider = ([n]) => mutate(() => { canvaSt().divider = +n; });
A.canvaDisconnect = () => confirmDo('Disconnect Canva Sync?', 'The sign-in is forgotten on this computer; it stays in Canva until you take it back there.', 'Disconnect', () => mutate(() => { DOC.settings.canva = false; }));
A.timelyConnect = () => { const t = timelySt(), c = ($('timelyCode') || {}).value || ''; if (!timelyFits(c) || t.pairing || t.wait) return;      // greyed: never sent
  Object.assign(t, { pairing: true, said: '', gone: false }); $('timelyCode').value = ''; render();      // the code isn't kept once it is sent
  setTimeout(() => { t.pairing = false; mutate(() => { t.on = true; }); toast(`Connected to TimelyChurch: ${t.church}. Its upcoming services come in as playlists.`); }, 900); };
A.timelyRead = () => { const t = timelySt(); t.reading = true; render(); setTimeout(() => { Object.assign(t, { reading: false, unread: '', on: true }); render(); }, 900); };
A.timelyDisconnect = () => confirmDo('Disconnect TimelyChurch?', 'This computer stops following TimelyChurch and forgets its connection. The songs and playlists it made stay as they are.', 'Disconnect', () => mutate(() => { Object.assign(timelySt(), { on: false, unread: '', paused: '', trouble: false, reading: false }); }));
const integState = x => { if (x.soon) return { tone: 'soon', text: 'Coming' };
  if (x.id === 'ndi') { const n = ndiUp(); return ndiState() === 'none' ? { tone: 'off', text: 'Not installed' } : n.phase === 'newer' ? { tone: 'warn', text: 'Update may be out' } : { tone: 'on', text: `Installed · ${n.v}` }; }
  if (x.id === 'deck') { const n = deckDevs().length; return !n ? { tone: 'off', text: 'Not paired' } : !DOC.settings.remote ? { tone: 'warn', text: 'Remote Control is off' } : { tone: 'on', text: `${n} paired` }; }
  if (x.id === 'ha') { const h = haSt(); return !h.on ? { tone: 'off', text: 'Not connected' } : h.unreachable ? { tone: 'warn', text: 'Can’t reach it' } : { tone: 'on', text: 'Connected' }; }
  if (x.id === 'wla') { const n = Object.keys(catHave()).length; return Object.keys(catState().dl).length ? { tone: 'off', text: 'Downloading…' } : n ? { tone: 'on', text: `${n} songbook${n === 1 ? '' : 's'}` } : { tone: 'off', text: 'Not downloaded' }; }      // the app's state_words
  if (x.id === 'vox') return DOC.voxlive.connected ? { tone: 'on', text: `Connected · ${DOC.voxlive.screens.length} screens` } : { tone: 'off', text: 'Not connected' };
  if (x.id === 'timely') { const t = timelySt();      // the app's timelychurch_state
    return t.unread ? { tone: t.unread === 'locked' ? 'off' : 'warn', text: 'Not read yet' } : t.on ? (t.paused ? { tone: 'warn', text: 'Paused' } : t.trouble ? { tone: 'warn', text: 'Can’t reach it' } : { tone: 'on', text: 'Connected' })
      : t.pairing ? { tone: 'off', text: 'Connecting…' } : t.gone ? { tone: 'bad', text: 'Disconnected' } : { tone: 'off', text: 'Not connected' }; }
  return DOC.settings.canva ? (canvaSt().divider ? { tone: 'on', text: 'Connected' } : { tone: 'on', text: 'Connected: choose the design' }) : { tone: 'off', text: 'Not connected' }; };
// A service's logo: its own mark when logos.js has one (each used under that company's terms), else its initials
const integLogo = (x, size = '') => html`<span class="st-logo ${size}" aria-hidden="true">${typeof LOGOS === 'object' && LOGOS[x.id] ? LOGOS[x.id] : x.mark || x.name.split(/\s+/).map(w => w[0]).join('').slice(0, 2)}</span>`;
A.integ = ([id]) => { state.integ = id || null; render(); };
A.canvaSet = ([on]) => mutate(() => { DOC.settings.canva = !!on; });
// AI assistants (the app's MCP, crates/sp-app/src/mcp): the app keeps two switches (allowed, and changing the screens, which
// goes off with the first); here they read as one choice of three.
const mcpSet = () => DOC.settings.mcp || (DOC.settings.mcp = { allow: false, screens: false });
const mcpLevel = () => { const m = mcpSet(); return !m.allow ? 'off' : m.screens ? 'run' : 'prep'; };
A.mcpLevel = ([l]) => { state.mcpSaid = null; mutate(() => { const m = mcpSet(); m.allow = l !== 'off'; m.screens = l === 'run'; }); };
// The program an assistant starts (the installed sp on a Mac and Linux, the program itself on Windows, where sp is a batch
// file), written as a shell takes it, as pane.rs does
const mcpProgram = () => WINDOWS ? 'C:\\Program Files\\SoftPresenter\\SoftPresenter.exe' : '/Users/you/.local/bin/sp';
const shellWord = p => /^[A-Za-z0-9\/._\\:-]+$/.test(p) ? p : WINDOWS ? `"${p}"` : `'${p.replace(/'/g, `'\\''`)}'`;
const mcpDesktop = p => `{\n  "mcpServers": {\n    "softpresenter": {\n      "command": ${JSON.stringify(p)},\n      "args": ["mcp"]\n    }\n  }\n}`;
// Only the versions that run on this computer can start a local program; the websites can't. `add`: that assistant's own way
// to add a local server (Claude's is the app's; the other three are to be checked against each company's own pages).
const AI_ASSISTANTS = [{ id: 'claude', name: 'Claude', where: 'the desktop app or Claude Code', found: 'Claude Desktop and Claude Code', add: w => `In Claude Code, run:  claude mcp add --scope user softpresenter -- ${w} mcp\nIn Claude Desktop, which can't run that, tell me to add this to claude_desktop_config.json and open Claude Desktop again:\n${mcpDesktop(mcpProgram())}` },
  { id: 'chatgpt', name: 'ChatGPT', where: 'the desktop app or Codex', found: 'Codex', add: w => `Run:  codex mcp add softpresenter -- ${w} mcp\nThe ChatGPT desktop app, the Codex CLI and its IDE extension share that configuration.` },
  { id: 'grok', name: 'Grok', where: 'Grok Build', found: '', add: w => `In Grok Build, run:  grok mcp add -s user softpresenter -- ${w} mcp` },
  { id: 'gemini', name: 'Gemini', where: 'Antigravity', found: 'Antigravity', add: () => `In Antigravity (which took Gemini CLI's place), add this under mcpServers in ~/.gemini/config/mcp_config.json, leaving the rest of the file as it is:\n${mcpDesktop(mcpProgram())}` }];
// Other apps the app can add itself to, under More (the app's backend, 25 November): not among the owner's four
const AI_OTHER = [{ id: 'cursor', name: 'Cursor', found: 'Cursor' }, { id: 'vscode', name: 'VS Code / GitHub Copilot', found: 'VS Code' }];
// What one click copies: how to connect, then how to use it, written to the assistant
const mcpSetup = id => { const a = AI_ASSISTANTS.find(x => x.id === id) || AI_ASSISTANTS[0], w = shellWord(mcpProgram());
  return `Connect to SoftPresenter, the church presentation app running on this computer. It has an MCP server.

To connect
${a.add(w)}
If that doesn't match your version: it is a local MCP server over stdio. The command is ${w} and its one argument is mcp.

How to use it
- Its tools find and read songs, look up and search the Bible, list and make songs and playlists, and add to a playlist. Use them to get a service ready with me.
- Changing what is on the screens (showing a song, an item or a passage, next, previous, clear, a message) works only when I have allowed it in SoftPresenter's Settings. Ask me first, every time, and say the words that will go up.
- You can't delete anything, change its settings, open files or web pages, or quit it. If a tool is refused, tell me what it said.
- Start by asking it what is on screen and which playlist is open.`; };
// Add: the app writes SoftPresenter into that company's apps on this computer (their own configuration, kept a copy of), and
// Remove takes it out again (the app session's `sp mcp connect|disconnect`)
A.mcpAdd = ([id]) => { const a = AI_ASSISTANTS.concat(AI_OTHER).find(x => x.id === id); if (!a || !a.found) return; const m = mcpSet(); m.added = m.added || {};
  const on = !m.added[id]; mutate(() => { m.added[id] = on; });
  state.mcpSaid = { id, text: on ? `Added to ${a.found}. Open ${a.found.includes(' and ') ? 'them' : 'it'} again to see SoftPresenter.${mcpLevel() === 'off' ? ' It can connect once you choose Prepare.' : ''}` : `Removed from ${a.found}.` }; render(); };
A.mcpCopy = ([id]) => { const a = AI_ASSISTANTS.find(x => x.id === id); if (!a) return;
  if (navigator.clipboard) navigator.clipboard.writeText(mcpSetup(id)).catch(() => {});
  state.mcpSaid = { id, copied: true, text: `Copied. Paste it into ${a.name}.${mcpLevel() === 'off' ? ' It can connect once you choose Prepare.' : ''}` }; render(); };
// The sp command's state for the Command line card (?sp= shows one), and what a press there says, inline
const cliState = () => state.cli || new URLSearchParams(location.search).get('sp') || 'here';
A.cliDo = ([what]) => { const shell = WINDOWS ? null : '~/.zshrc', folder = WINDOWS ? '%LOCALAPPDATA%\\SoftPresenter\\bin' : '~/.local/bin';
  if (what === 'remove') { state.cli = 'missing'; state.cliSaid = WINDOWS ? 'Removed sp and softpresenter, and took their folder off your PATH.' : `Removed sp and softpresenter, and the line SoftPresenter added to ${shell}.`; }
  else { state.cli = 'here'; state.cliSaid = what === 'use' ? null      // the state line then says where sp is
    : WINDOWS ? `Installed in ${folder}, which is on your PATH. Open a new Command Prompt and type: sp status (in PowerShell: softpresenter status)` : `Installed in ${folder}, and SoftPresenter added a line for it to ${shell}. Open a new terminal window and type: sp status`; }
  render(); };
const uiLangMenu = () => { const own = UI_LANG_OWN;
  const choices = [['auto', `The computer’s language (${own[(navigator.language || 'en').slice(0, 2)] || 'English'})`], ...Object.entries(own)];
  return html`<select class="sel" data-c="setVal:uiLang">${options(choices, DOC.settings.uiLang || 'auto')}</select>`; };
// Sound: the outputs this computer has (a sample), and where music and video sound are sent
const SOUND_OUT = [{ id: 'default', name: 'Built-in output', ch: 2 }, { id: 'usb', name: 'USB audio interface', ch: 4 }, { id: 'hdmi', name: 'HP 27f (HDMI)', ch: 2 }, { id: 'tv', name: '3DTV', ch: 2, gone: true }];
C.sound = (v, [who, key]) => mutate(() => { const so = DOC.settings.sound; if (who === 'main') so.main = v; else { so[who][key] = key === 'pair' ? +v : v; if (key === 'to') so[who].pair = 0; } });
A.soundStream = ([k]) => mutate(() => { const s = DOC.settings.sound.stream; s[k] = !s[k]; });
A.soundMain = ([id]) => mutate(() => { const so = DOC.settings.sound; so.main = id; for (const k of ['music', 'video']) if (so[k].to === id) { so[k].to = 'main'; so[k].pair = 0; } });
A.soundMute = ([who]) => { if (who === 'music') { state.audio.muted = !state.audio.muted; syncAudio(); } else { state.video.mute = !state.video.mute; syncVideo(); } render(); };
A.soundTest = ([who, id]) => { const so = DOC.settings.sound, pick = who === 'out' ? id : so[who].to === 'main' ? so.main : so[who].to, d = SOUND_OUT.find(o => o.id === pick), use = d.gone ? SOUND_OUT.find(o => o.id === so.main) : d, pair = who === 'out' ? 0 : Math.min(so[who].pair, use.ch / 2 - 1);
  toast(`A test tone plays on ${use.name}${use.ch > 2 ? `, channels ${pair * 2 + 1}–${pair * 2 + 2}` : ''}`); };
// Phone remote's actions, as the app's Request (Switch, Port, Password, Disconnect, Forget, ForgetAll, NewCertificate)
A.rmOn = () => { const r = rmSet(); if (!r.password && !DOC.settings.remote) return refuse('Set a password first'); mutate(() => { DOC.settings.remote = !DOC.settings.remote; }); };
A.rmChange = () => { state.rmChange = !state.rmChange; render(); };
A.rmSetPw = () => { const a = ($('rmPw') || {}).value || '', b = ($('rmPw2') || {}).value || '';
  if (a !== b) return refuse('The two passwords differ.');
  if ([...a].length < 10) return refuse('A password needs at least 10 letters, figures or signs.');
  const r = rmSet(), had = r.password; state.rmChange = false;
  mutate(() => { r.password = true; r.short = false; r.wrong = 0; if (had) { r.devices = []; r.pages = []; } });
  toast(had ? 'Password changed: every device signs in again with it.' : 'Password set.'); };
A.rmPort = () => { const v = (($('rmPort') || {}).value || '').trim(), n = +v;
  if (!/^\d+$/.test(v) || n < 1024 || n > 65535) return refuse('A port is a number from 1024 to 65535.'); mutate(() => { rmSet().port = String(n); }); };
A.rmDrop = ([id]) => mutate(() => { const r = rmSet(); r.pages = r.pages.filter(g => String(g.id) !== id); });
A.rmForget = ([id]) => mutate(() => { const r = rmSet(), d = r.devices.find(x => x.id === id); r.devices = r.devices.filter(x => x.id !== id); if (d) r.pages = r.pages.filter(g => g.name !== d.name); });
A.rmLocal = ([v]) => { const r = rmSet(), to = v === '1'; if (!!r.local === to) return; const go = () => mutate(() => { r.local = to; if (to) r.pages = []; });
  if (to && DOC.settings.remote && r.pages.length) return confirmDo('Listen on this computer only?', `${r.pages.length === 1 ? 'The device connected now is' : `The ${r.pages.length} devices connected now are`} disconnected, and a Companion on another computer can’t connect until this is set back.`, 'This Computer Only', go); go(); };
A.rmForgetAll = () => mutate(() => { const r = rmSet(); r.devices = []; r.pages = []; });
A.rmNewCert = () => toast('A new certificate and key: devices see a new fingerprint and a warning again.');

/* screens */
// Sample hardware. DeckLink outputs carry the names given in Desktop Video Setup (an unnamed one reads like "DeckLink Duo (3)");
// outputs the card's present profile can't use aren't offered. `def` is the card's own default format, when one is set there.
// Which formats can key comes from the card, format by format: one keys when the card offers 8-bit BGRA there (alpha travels
// only in BGRA) and says it can key. The sample is the church's Duo 2 as Desktop Video 16.3 lists it (22 November).
const DECKLINK = { Lyrics: { conn: 'SDI 3+4', def: '1080i59.94' }, Bible: { conn: 'SDI 1+2', def: null } };
const isDeckLink = to => to in DECKLINK;
const FORMATS = ['1080i50', '1080i59.94', '1080p23.98', '1080p24', '1080p25', '1080p29.97', '1080p30', '1080p50', '1080p59.94', '1080p60'];
const YUV_ONLY = ['1080p50', '1080p59.94', '1080p60'], noKeying = f => YUV_ONLY.includes(f);      // offered in YUV only, so no alpha to key with
// where a DeckLink output's format came from, in the app's words (master 441b0c2)
const formatFrom = x => { const def = (DECKLINK[x.to] || {}).def; return x.formatFrom === 'card' ? `${x.format}, as Desktop Video Setup has it.` : x.formatFrom === 'chosen' ? `${x.format}, set in SoftPresenter${def ? `: Desktop Video Setup has ${def}` : ''}.` : `${x.format}, the usual HD format: Desktop Video Setup sets none.`; };
const DISPLAYS = [{ name: 'This display', main: true, size: '2560 × 1440' }, { name: 'HP 27f', size: '1920 × 1080' }, { name: 'Stage TV', size: '1920 × 1080' }, { name: '3DTV', size: '1920 × 1080', gone: true }];
// Each screen keeps a colour of its own (Identify shows it); a new screen takes the first one free. Never red: red means live.
const IDENT = [['#4285f4', 'Blue'], ['#34c56b', 'Green'], ['#f4a000', 'Orange'], ['#9b59b6', 'Purple'], ['#4fc3f7', 'Light blue'], ['#ffd54f', 'Yellow'], ['#5c6bc0', 'Indigo'], ['#c8a27a', 'Tan']];
const ALL_LAYERS = ['slide', 'media', 'props', 'messages', 'announcements'], LAYER_NAMES = { slide: 'Slides', media: 'Media', props: 'Props', messages: 'Messages', announcements: 'Announcements' };
const kindOn = x => x.kind === 'Audience' ? state.audience : state.stage;
// Placing runs down this order and the first screen that asks for a display, NDI name or DeckLink output has it: audience
// screens first, as listed, then stage screens. So the order shown is the real order.
const order = () => [...DOC.screens.filter(x => x.kind === 'Audience'), ...DOC.screens.filter(x => x.kind === 'Stage')];
const ndiOf = x => (x.ndiName || '').trim();
const sameOut = (a, b) => !!a.to && a.to === b.to && a.to !== 'A window' && (a.to !== 'NDI' || (!!ndiOf(a) && ndiOf(a) === ndiOf(b)));
const takenBy = x => { for (const y of order()) { if (y === x) return null; if (y.on && sameOut(y, x)) return y; } return null; };
const goingOut = x => !!x.to && x.on && kindOn(x) && !x.disconnected && !takenBy(x) && !(x.to === 'NDI' && !ndiOf(x));
const onNet = x => x.to === 'NDI' || isDeckLink(x.to);
const outKind = x => x.to === 'NDI' ? 'NDI' : isDeckLink(x.to) ? 'a DeckLink output' : 'a display or window';
const keySources = x => DOC.screens.filter(y => y.kind === 'Audience' && y.id !== x.id && !y.keyOf);
const dispOf = x => x.to && x.to.startsWith('Display: ') ? x.to.slice(9) : null;
// What a screen is doing, in a few words for its row (t) and in full for its settings (long), with the one fix that helps.
// tone: ok (going out), off (switched off, by choice), warn (trouble: amber, never the grey of Off). where: which heading it belongs to.
function scrState(x) {
  const aud = x.kind === 'Audience', D = dispOf(x), off = (t, long) => ({ tone: 'off', t, long }), ok = t => ({ tone: 'ok', t }), warn = (t, long, fix, where = 'out') => ({ tone: 'warn', t, long, fix, where });
  if (!x.to) return x.on ? warn('Choose where it goes', 'Choose where it goes: a display, a window, NDI or a DeckLink output.') : off('Not set up yet', 'Choose what it is for and where it goes.');
  if (!x.on) return off(onNet(x) ? 'Off · sending black' : 'Switched off',      // the app's words (master 8696098)
 onNet(x) ? 'Switched off. It keeps sending black, so a stream or switcher keeps it as a source.' : 'Switched off. It keeps where it goes, ready for when it is switched on.');
  if (!kindOn(x)) return off(`All ${aud ? 'audience' : 'stage'} screens are off`, `All ${aud ? 'audience' : 'stage'} screens are switched off${onNet(x) ? '; this one sends black meanwhile' : ''}.`);
  if (x.disconnected) return warn(`${D} isn’t plugged in`, `“${D}” isn’t plugged in. This screen shows nothing until it is back, then goes back to it by itself; it never moves to another display.`, ['Use a window for now', `scrSet:${x.id},to,A window`]);
  const t = takenBy(x), what = x.to === 'NDI' ? `the NDI name “${ndiOf(x)}”` : D || x.to;
  if (t) return warn(`${t.name} has ${x.to === 'NDI' ? 'that NDI name' : what}`, `“${t.name}” already uses ${what}, and the first screen in the list has it, so this shows nothing.`, [`Take it from ${t.name}`, `scrTake:${x.id}`]);
  if (x.to === 'NDI' && !ndiOf(x)) return warn('Needs an NDI name', 'Give the NDI output a name, so receivers can find it.');
  if (aud && x.keyOf) { const f = byId(DOC.screens, x.keyOf);
    if (!f) return warn('Its fill has gone: black', 'The screen it was the key of has been removed, so it shows black.', null, 'pic');
    if (f.kind !== 'Audience') return warn(`${f.name} is a stage screen: black`, `“${f.name}” is a stage screen, which has no key, so this shows black.`, null, 'pic');
    if (!goingOut(f)) return warn(`${f.name} isn’t going out: black`, `“${f.name}” isn’t going out, so this shows black.`, null, 'pic');
    if (onNet(f) !== onNet(x)) return warn(`${f.name} is on ${outKind(f)}: black`, `“${f.name}” is on ${outKind(f)}. A key goes out beside its fill on two displays or windows, or on two NDI or DeckLink outputs, so this shows black.`, null, 'pic');
    if (f.bgMode !== 'clear') return warn(`${f.name} is solid: all white`, `“${f.name}” is solid, so its key is all white.`, [`Make ${f.name} see-through`, `scrPick:${f.id},bgMode=clear`], 'pic');
  }
  const keyer = isDeckLink(x.to) ? x.keyer || 'off' : 'off';
  if (keyer !== 'off' && noKeying(x.format)) return warn(`Can’t key at ${x.format}`, `${x.to} can’t key at ${x.format}: the card sends that format as YUV only. Choose a format under “Can key”.`, ['Use 1080i59.94', `scrPick:${x.id},format=1080i59.94`], 'pic');
  if (x.to === 'NDI') return ok(`On NDI · ${x.receivers ? `${x.receivers} watching` : 'nobody watching'}`);
  if (isDeckLink(x.to)) return ok(`Playing at ${x.format}${keyer === 'fill' ? ', fill and key' : keyer === 'over' ? ', over the card’s input' : ''}`);
  if (D) return ok(`Filling ${D}`);
  return ok('In a window');
}
const scrPic = x => html`${x.kind === 'Audience' ? screenHTML(x) : stageHTML(x.layout)}${x.disconnected && x.on ? html`<div class="off">NOT PLUGGED IN</div>` : !goingOut(x) ? html`<div class="off">OFF</div>` : ''}`;
const scrNote = (s, where, plain) => s.tone === 'warn' && s.where === where ? html`<p class="sc-note warn">${s.long}${s.fix ? html`<button class="btn sm" data-a="${s.fix[1]}">${s.fix[0]}</button>` : ''}</p>` : plain ? html`<p class="sc-note">${plain}</p>` : '';
// Fine-tune: the rest of an audience screen's settings, under three fixed headings. A row that does nothing in a state is
// greyed with the reason, not hidden, so nothing jumps.
function scrFineHTML(x) {
  const s = scrState(x), clear = x.bgMode === 'clear' && !x.keyOf, key = !!x.keyOf, f = key && byId(DOC.screens, x.keyOf);
  const sec = (title, body, extra = '', dim = '') => html`<div class="sc-sec ${dim ? 'dim' : ''}"><div class="sc-sh"><span class="cap">${title}</span>${dim ? html`<span class="sub">${dim}</span>` : ''}<span class="sp"></span>${extra}</div>${body}</div>`;
  const mode = key ? 'key' : x.bgMode === 'clear' ? 'clear' : 'solid', k = isDeckLink(x.to) ? x.keyer || 'off' : 'off';
  const why = mode === 'key' ? `Shows the key of “${f ? f.name : 'a screen that has gone'}”: white where it is solid, black where it is clear, made from the very picture it shows, so the two never differ.`
    : mode === 'clear' ? `Clear wherever nothing is drawn, so a switcher or streaming software can lay the words over a camera. The media and the themes’ backgrounds are left out; the words, props, messages and announcements stay.${onNet(x) ? (x.to === 'NDI' ? ' Over NDI the clear parts go with the picture.' : '') : ' A display can’t be clear, so here it shows them on black; another screen can be its key.'}`
    : 'As usual: the background fills the picture.';
  const noKey = !keySources(x).length && !key ? (DOC.screens.some(y => y.kind === 'Audience' && y.id !== x.id) ? 'The other audience screens are keys themselves' : 'There is no other audience screen for this one to show the key of') : '';
  const keyed = isDeckLink(x.to) && k !== 'off';      // a keyed DeckLink screen is see-through by its keyer: no Background or Soft edges here
  const pic = sec('Picture', keyed ? [scrNote(s, 'pic', why)] : [stLine('Background', [seg([['solid', 'Solid'], ['clear', 'See-through'], ['key', 'A key']].map(([v, t]) => [`${x.id},${v}`, t]), `${x.id},${mode}`, 'scrPic', { [`${x.id},key`]: noKey ? { disabled: true, title: noKey } : null }),
        key ? html`<select class="sel" data-c="scr:${x.id},keyOf" aria-label="The key of">${options([...(f ? [] : [['', 'of a screen that has gone']]), ...keySources(x).map(y => [y.id, 'of ' + y.name])], x.keyOf)}</select>` : ''], 'Solid: a full picture, as usual. See-through: clear wherever nothing is drawn, for lower thirds over a camera: a video switcher or streaming app lays the words over its camera picture.'),
      stLine('Soft edges', scrSwitch(x, 'alpha', [['straight', 'Straight'], ['premultiplied', 'Premultiplied']], 'straight'), 'How a see-through edge is sent: try the other if the words’ edges look dark', mode === 'clear' ? '' : 'Only for a see-through screen'),
      scrNote(s, 'pic', why)]);
  const allShown = x.layers.length === 5 && (x.colour || '#000000') === '#000000' && !(x.edges || []).some(Number), E = Array.isArray(x.edges) ? x.edges : [0, 0, 0, 0];
  // VoxLive captions, per screen (the owner, 28 November: a livestream output must not carry the captions). Shown only while
  // VoxLive is connected and has screens. On unless switched off; both lines fit one line, so the switch moves nothing.
  const voxRow = DOC.voxlive && DOC.voxlive.connected && DOC.voxlive.screens.length ? stLine('VoxLive captions', onoff(x.vox !== false, `scrVox:${x.id}`),
    x.vox !== false ? 'On: this screen shows the captions while VoxLive is live.' : 'Off: while captions are live elsewhere, this screen shows nothing in place of the slide.') : '';
  const shows = sec('What it shows', [stLine('Layers', ALL_LAYERS.map(l => html`<button class="tg ${x.layers.includes(l) ? 'act' : ''} ${l === 'media' && clear ? 'na' : ''}" data-a="scrLayer:${x.id},${l}" ${{ title: l === 'media' && clear ? 'Not drawn on a see-through screen' : null }}>${LAYER_NAMES[l]}</button>`), 'A lobby screen might show only media and announcements'), voxRow],
    html`<button class="btn sm" data-a="scrAll:${x.id}" ${{ disabled: allShown || key }} title="Every layer, black, nothing covered. Keeps the theme, the background and the key.">Show everything</button>`, key ? 'Not used by a key screen' : '');
  const fit = sec('Fit to the screen', [stLine('Colour', html`<input class="sc-colour" type="color" data-c="scr:${x.id},colour" value="${x.colour || '#000000'}" aria-label="Colour">`, 'Shown where nothing is drawn: around the slide, and when the screen is clear', clear ? 'Clear on a see-through screen' : ''),
    stLine('Cover edges', html`<div class="sc-edges">${['Left', 'Top', 'Right', 'Bottom'].map((n, i) => html`<input class="num e${i}" type="number" min="0" max="540" data-c="scr:${x.id},edge${i}" value="${E[i]}" aria-label="${n}" title="${n}">`)}<div class="sc-ebox"><i style="border-width:${E[1] / 1080 * 40}px ${E[2] / 1920 * 72}px ${E[3] / 1080 * 40}px ${E[0] / 1920 * 72}px"></i></div></div>`, `In the slide’s pixels (it is 1920 × 1080), for a screen that cuts its edges off${clear ? '; cut clear on a see-through screen' : ''}`)], '', key ? 'Not used by a key screen' : '');
  return html`<div class="sc-more">${pic}${shows}${fit}</div>`;
}
// Under a screen's setup: its order, its colour, and Remove (what it is for sets audience or stage)
function scrFootHTML(x) {
  const same = DOC.screens.filter(y => y.kind === x.kind), at = same.indexOf(x);
  const only = x.kind === 'Audience' && DOC.screens.filter(y => y.kind === 'Audience').length === 1;
  return html`<div class="sc-foot"><button class="btn sm" data-a="scrMove:${x.id},-1" ${{ disabled: at === 0 }}>Move up</button><button class="btn sm" data-a="scrMove:${x.id},1" ${{ disabled: at === same.length - 1 }}>Move down</button><button class="btn sm" data-a="menu:scrColour,${x.id}"><i class="sc-chip" style="background:${x.tint}"></i>Colour ▾</button><span class="sp"></span><button class="btn sm" data-a="scrRemove:${x.id}" ${{ disabled: only, title: only ? 'There is always one audience screen' : null }}>Remove…</button></div>`;
}
// Under "Where does it go?": what that output does, or the trouble with its fix
function scrDestNote(x) {
  const s = scrState(x), D = dispOf(x);
  const help = !x.to ? 'Choose a display, a window, NDI or a DeckLink output.'
    : D ? `Fills ${D}. If it is unplugged, this screen waits for it and never moves to another display.`
    : x.to === 'A window' ? 'An ordinary window, 960 × 540, for trying things out or for capturing in other software.'
    : x.to === 'NDI' ? (ndiState() === 'none' ? '' : `Other computers on the network can show this screen, at 1920 × 1080. NDI® is a registered trademark of Vizrt NDI AB.${s.tone === 'ok' ? ` Now: ${s.t.replace('On NDI · ', '')}.` : ''}${WINDOWS ? ' The first time, Windows Defender Firewall asks whether to allow SoftPresenter: choose Allow for private networks.' : ''}`)
    : `Played out of the DeckLink card’s ${DECKLINK[x.to].conn}, in the format chosen here. A new slide fades in as it does on the other screens.`;      // the dissolve reaches NDI and DeckLink (the app, 170123b)
  return html`${scrNote(s, 'out', help)}${x.to === 'NDI' ? ndiGet() : ''}`;
}
// NDI on a computer without it (as built, 24 November). A Mac and Windows point to NDI Tools. Linux has no NDI Tools, so the
// app downloads NDI's runtime from NDI's own server, shows NDI's licence from inside the download, and installs only after
// Accept, into its own data folder; nothing is accepted for anyone.
const NDI_MB = 68;
function ndiGet() {      // under a screen sent over NDI: when NDI isn't here, one key into the same Install NDI window as Settings › Integrations › NDI
  if (ndiState() !== 'none') return '';
  return html`<p class="sc-note">NDI isn’t installed on this computer, so this screen can’t be sent yet. <button class="btn sm" data-a="ndiIn:open">Install NDI…</button></p>`;
}
let ndiTick = 0;
A.ndiDl = ([what]) => {
  clearInterval(ndiTick);
  if (what === 'start') { state.ndiDl = { got: 0 }; ndiTick = setInterval(() => { const d = state.ndiDl; if (!d || d.got == null) return clearInterval(ndiTick);
    d.got = Math.min(NDI_MB, d.got + 12); if (d.got >= NDI_MB) { clearInterval(ndiTick); setTimeout(() => { if (state.ndiDl && state.ndiDl.got != null) { state.ndiDl = 'licence'; render(); } }, 400); } render(); }, 250); }
  else if (what === 'cancel') state.ndiDl = null;      // the download is deleted
  else if (what === 'accept') { state.ndiDl = null; state.ndi = 'found'; state.ndiInstalled = true; toast('NDI is ready: screens sent over NDI start now.'); }
  else if (what === 'remove') { state.ndiInstalled = false; state.ndi = 'none'; toast('NDI was removed. Restart SoftPresenter to stop using it.'); }
  render();
};
const nextTint = () => (IDENT.find(([c]) => !DOC.screens.some(x => x.tint === c)) || IDENT[DOC.screens.length % IDENT.length])[0];
// A new screen starts switched off, going nowhere, and opens ready to set up: adding one never changes what anyone sees.
A.scrAdd = ([kind]) => mutate(() => { const n = DOC.screens.filter(x => x.kind === kind).length + 1, base = { id: newId('scr'), kind, to: null, on: false, purpose: '', tint: nextTint() };
  DOC.screens.push(kind === 'Audience' ? { ...base, name: `Screen ${n}`, theme: null, layers: [...ALL_LAYERS], colour: '#000000', edges: [0, 0, 0, 0], bgMode: 'solid' } : { ...base, name: `Stage screen ${n}`, layout: DOC.stageLayouts[0].id });
  state.scrOpen = base.id; });
A.scrOn = ([id]) => mutate(() => { const x = byId(DOC.screens, id); x.on = !x.on; });
A.scrTake = ([id]) => { const x = byId(DOC.screens, id), t = takenBy(x); if (!t) return;      // it blanks a screen people may be watching, so it asks, as Remove does
  const what = x.to === 'NDI' ? 'the NDI name' : dispOf(x) || x.to;
  confirmDo(`Take ${what} from ${t.name}?`, `${t.name} stops showing at once and is switched off, keeping its settings. ${x.name} goes out in its place.`, 'Take it', () => mutate(() => { t.on = false; })); };
A.scrRemove = ([id]) => { const x = byId(DOC.screens, id);
  if (x.kind === 'Audience' && DOC.screens.filter(y => y.kind === 'Audience').length === 1) return refuse('There is always one audience screen. Switch it off to show nothing.');
  confirmDo(`Remove the screen “${x.name}”?`, 'Nothing more is sent to it, and its settings go. This can’t be undone.', 'Remove', () => mutate(() => { DOC.screens.splice(DOC.screens.indexOf(x), 1); if (state.scrOpen === id) state.scrOpen = null; })); };
A.scrMove = ([id, d]) => mutate(() => { const L = DOC.screens, x = byId(L, id), same = L.filter(y => y.kind === x.kind), y = same[same.indexOf(x) + +d]; if (!y) return; const a = L.indexOf(x), b = L.indexOf(y); [L[a], L[b]] = [L[b], L[a]]; });
A.scrPic = ([id, mode]) => { const x = byId(DOC.screens, id);
  if (mode === 'key') { const f = keySources(x)[0]; if (!f) return refuse('There is no other audience screen for this one to be the key of'); return mutate(() => { x.keyOf = x.keyOf || f.id; }); }
  mutate(() => { x.keyOf = ''; x.bgMode = mode; }); };
A.scrAll = ([id]) => mutate(() => { const x = byId(DOC.screens, id); x.layers = [...ALL_LAYERS]; x.colour = '#000000'; x.edges = [0, 0, 0, 0]; });
M.scrRow = ([id]) => { const x = byId(DOC.screens, id), same = DOC.screens.filter(y => y.kind === x.kind), i = same.indexOf(x);
  return [{ head: x.name }, { t: 'Move up', dim: i === 0, f: () => i > 0 && A.scrMove([id, -1]) }, { t: 'Move down', dim: i === same.length - 1, f: () => i < same.length - 1 && A.scrMove([id, 1]) },
    { t: 'Colour', sub: M.scrColour([id]) },
    { sep: true }, { t: 'Remove…', dim: x.kind === 'Audience' && same.length === 1, f: () => A.scrRemove([id]) }]; };
M.scrColour = ([id]) => { const x = byId(DOC.screens, id); return IDENT.map(([c, n]) => ({ t: n, on: x.tint === c, f: () => mutate(() => { x.tint = c; }) })); };
A.identify = () => { state.identify = !state.identify; render();  };
M.testPattern = () => [['bars', 'Colour bars'], ['grid', 'Grid'], ['white', 'White'], ['off', 'Off']].map(([k, n]) => ({ t: n, on: state.test === k, f: () => { state.test = k; render(); } }));
// Choosing where a screen goes. What it had for NDI or DeckLink is kept, for coming back; a DeckLink output starts at the
// card's own format unless one was chosen here.
function scrSetTo(x, v) { x.to = v; x.disconnected = !!(DISPLAYS.find(d => 'Display: ' + d.name === v) || {}).gone;
  if (v === 'NDI' && !ndiOf(x)) x.ndiName = 'SoftPresenter ' + x.name;
  if (isDeckLink(v) && x.formatFrom !== 'chosen') { const d = DECKLINK[v].def; x.format = d || '1080i59.94'; x.formatFrom = d ? 'card' : 'usual'; } }
C.scr = (v, [id, prop]) => mutate(() => { const x = byId(DOC.screens, id);
  if (/^edge\d$/.test(prop)) { x.edges = Array.isArray(x.edges) ? [...x.edges] : [0, 0, 0, 0]; x.edges[+prop[4]] = Math.max(0, Math.min(540, Math.round(+v) || 0)); return; }
  if (prop === 'name') { v = v.trim(); const twin = DOC.screens.find(y => y !== x && y.name.toLowerCase() === v.toLowerCase());      // names are how `sp` finds a screen, so each is used once
    if (!v || twin) { refuse(twin ? `Another screen is called “${twin.name}”` : 'A screen needs a name'); return render(); } }
  x[prop] = prop === 'theme' ? v || null : v;
  if (prop === 'format') x.formatFrom = 'chosen';
  if (prop === 'rate' && v === '29.97') delete x.rate;      // the usual rate isn't kept
  if (prop === 'to') scrSetTo(x, v); });
// a switch for one of a screen's settings: its buttons carry "id,prop=value"
const scrSwitch = (x, prop, list, def) => seg(list.map(([v, t]) => [`${x.id},${prop}=${v}`, t]), `${x.id},${prop}=${x[prop] || def}`, 'scrPick');
A.scrPick = ([id, pv]) => mutate(() => { const [prop, v] = pv.split('='); byId(DOC.screens, id)[prop] = v; if (prop === 'format') byId(DOC.screens, id).formatFrom = 'chosen'; });
A.scrSet = ([id, prop, ...v]) => mutate(() => { const sc = byId(DOC.screens, id); if (prop === 'to') scrSetTo(sc, v.join(',')); else sc[prop] = v.join(','); });
A.scrVox = ([id]) => mutate(() => { const x = byId(DOC.screens, id); x.vox = x.vox === false; });
A.scrLayer = ([id, l]) => mutate(() => { const L = byId(DOC.screens, id).layers; L.includes(l) ? L.splice(L.indexOf(l), 1) : L.push(l); });
M.groupColour = ([n]) => ['#4285f4', '#cc4eb4', '#f4a000', '#34a86e', '#9b59b6', '#00acc1', '#78909c', '#8d6e63'].map(c => ({ t: c, on: DOC.groups[+n].color === c, f: () => mutate(() => { DOC.groups[+n].color = c; }) }));
A.groupEdit = ([n, prop]) => { const g = DOC.groups[+n]; ask(prop === 'key' ? `Key for ${g.name}` : 'Rename group', prop === 'key' ? 'A letter' : 'Name', g[prop], v => mutate(() => { const old = g.name; g[prop] = prop === 'key' ? v.slice(0, 1).toUpperCase() : v;
  if (prop === 'name') DOC.songs.forEach(s => { s.slides.forEach(sl => { if (sl.group === old) sl.group = v; }); s.arrangements.forEach(a => { a.groups = a.groups.map(x => x === old ? v : x); }); }); }), { allowEmpty: prop === 'key' }); };
function renameGroup(n, v) { const g = DOC.groups[n], old = g.name; g.name = v; DOC.songs.forEach(s => { s.slides.forEach(sl => { if (sl.group === old) sl.group = v; }); s.arrangements.forEach(a => { a.groups = a.groups.map(x => x === old ? v : x); }); }); }
C.groupName = (v, [n]) => { v = v.trim(); if (!v) return render(); mutate(() => renameGroup(+n, v)); };
A.groupDel = ([n]) => mutate(() => { DOC.groups.splice(+n, 1); });
A.groupAdd = () => ask('New group', 'Name', '', v => mutate(() => { DOC.groups.push({ name: v, color: '#8d6e63', key: '' }); }), { placeholder: 'Interlude' });

/* VoxLive */
A.voxDisconnect = () => confirmDo('Disconnect VoxLive?', 'The key is forgotten on this computer; it stays in VoxLive until you revoke it there. This can’t be undone.', 'Disconnect', () => { DOC.voxlive.connected = false; if (state.src.type === 'vox') state.src = { type: 'pl', id: DOC.playlists[0].id }; state.vox = null; render(); });
A.voxConnect = () => { const k = $('voxKey').value.trim(); if (k.length < 8) return trouble('VoxLive refused that key'); DOC.voxlive.connected = true; DOC.voxlive.key = k.slice(0, 12); render();  };
A.voxLook = ([id]) => { const sc = byId(DOC.voxlive.screens, id), l = state.sheet && state.sheet.vox === id ? state.sheet.look : clone(sc.look);
  openSheet({ title: `${sc.name} · look`, wide: true, body: html`<div class="bi-opts"><div>
      ${field('Text size', html`<input type="range" min="32" max="96" value="${l.size}" data-c="voxSet:size" style="width:100%">`)}
      ${field('Colour', html`<span class="ctl">${['#ffffff', '#ffc400', '#7ad7ff', '#34c56b'].map(c => html`<button class="swt ${l.colour === c ? 'on' : ''}" style="background:${c}" data-a="voxSetA:colour,${c}"></button>`)}</span>`)}
      ${field('Lines', html`<select class="sel" data-c="voxSet:lines">${options([1, 2, 3, 4], l.lines)}</select>`)}
      <label class="ui-check"><input type="checkbox" data-c="voxSet:background" ${{ checked: !!l.background }}> A band behind the words</label></div>
    <div class="bi-prev"><span class="cap">Preview · VoxLive’s free test mode</span><div class="thumb"><div class="bg" style="background:#04121c"></div><div class="lv-voxprev" style="font-size:${l.size / 19.2}cqw;color:${l.colour};${l.background ? 'background:rgba(0,0,0,.7)' : ''}">${Array.from({ length: l.lines }, (_, n) => [n ? BR : '', `Sample caption line ${n + 1}`])}</div></div></div></div>`,
    note: 'Nothing reaches the projector or starts a translation while adjusting',
    buttons: [{ t: 'Revert' }, { t: 'Save to VoxLive', primary: true, f: () => { sc.look = clone(state.sheet.look); toast(`${sc.name} changed wherever it is showing`); } }] });
  state.sheet.vox = id; state.sheet.look = l; };
C.voxSet = (v, [k], el) => { state.sheet.look[k] = el.type === 'checkbox' ? el.checked : +v; A.voxLook([state.sheet.vox]); };
A.voxSetA = ([k, v]) => { state.sheet.look[k] = v; A.voxLook([state.sheet.vox]); };

/* the first-start setup: setup.js */
A.outsideDemo = () => { state.changedOutside = DOC.songs[1].id; state.mode = 'show'; render(); };

/* Settings › Keys: what each show key does, the first piece of the keys-and-triggers table (when this happens → do this).
   A fixed set of keys, each with one action from a fixed list; two keys may do the same thing (Esc and F1 both clear
   everything at first), and a key may do nothing. Keys come in two styles, SoftPresenter's and SoftProjector's: a style is
   only a set of defaults for the same table. Choosing one sets every row; a row changed after says the style's action as
   its default, and Reset to Defaults goes back to the style. Nothing on the page changes size when a choice changes: the
   switch and the chooser have one width, the note of a changed row has its place on every row, and Reset to Defaults is
   always there, greyed when there is nothing to reset. */
const KEY_DO = [['Clear', [['clearAll', 'Clear All'], ['hideWords', 'Hide the Words'], ['clearSlide', 'Clear Slide'], ['clearMedia', 'Clear Media'], ['clearProps', 'Clear Props'], ['clearAudio', 'Clear Audio'], ['clearMessages', 'Clear Messages']]],
  ['Slides', [['showSelected', 'Show Selected'], ['showAgain', 'Show Again'], ['next', 'Next Slide'], ['previous', 'Previous Slide'], ['first', 'First Slide'], ['last', 'Last Slide']]],
  ['Playlist and views', [['addToPlaylist', 'Add to Playlist'], ['removeFromPlaylist', 'Remove from Playlist'], ['goBible', 'Go to Bible'], ['goService', 'Go to Service']]], [null, [['nothing', 'Nothing']]]];
const keyDoName = a => KEY_DO.flatMap(([, xs]) => xs).find(([x]) => x === a)?.[1] || a;
// The two layouts mirror the defaults in the app.
const KEY_STYLES = {
  softpresenter: clone(DOC.settings.keyDoes),
  softprojector: { ...clone(DOC.settings.keyDoes), Escape: 'clearSlide', F1: 'clearAll', F2: 'addToPlaylist', F3: 'removeFromPlaylist', F4: 'showAgain', F5: 'showSelected', F6: 'goBible', F7: 'goService', F8: 'nothing', Period: 'clearSlide' } };
const keyStyle = () => KEY_STYLES[DOC.settings.keyStyle] ? DOC.settings.keyStyle : 'softpresenter';
// The keys every layout lists, in this order, the same rows in both layouts so switching moves nothing: the F keys only off a
// Mac, where they are the system's (brightness, sound, Mission Control); Page Down and Page Up are a clicker's forward and back,
// and . is the blank-screen button most clickers send. Any other key joins with Add a Key (the owner, 26 November: "we need to
// include every key and make things easy to map"); on a Mac that is also how an F key comes in.
const F_KEYS = ['F1', 'F2', 'F3', 'F4', 'F5', 'F6', 'F7', 'F8', 'F9', 'F10', 'F11', 'F12'], isFKey = k => F_KEYS.includes(k);
const keyBase = () => ['Escape', ...(APPLE ? [] : F_KEYS), ' ', 'ArrowRight', 'ArrowLeft', 'PageDown', 'PageUp', 'Home', 'End', 'Period'];
const keysAdded = () => (DOC.settings.keysAdded || (DOC.settings.keysAdded = [])).filter(k => !keyBase().includes(k));
const keyRows = () => [...[...keysAdded()].reverse(), ...keyBase()];      // the church's own keys first, the newest at the top, beside Add a Key
// What a row starts as: the layout's own; a key that was added starts at Nothing (an F key added on a Mac, at the layout's)
const keyDefault = k => keyBase().includes(k) || isFKey(k) ? KEY_STYLES[keyStyle()][k] : 'nothing';
const keysDoing = a => keyRows().filter(k => DOC.settings.keyDoes[k] === a);
const keysChanged = () => [...keyBase().filter(k => DOC.settings.keyDoes[k] !== keyDefault(k)), ...keysAdded()];
// A key by its place on the keyboard (a clicker sends places, and a Russian layout types ю where . is), named as its cap reads
const KEY_PLACES = { Period: '.', Comma: ',', Semicolon: ';', Quote: '’', BracketLeft: '[', BracketRight: ']', Backslash: '\\', Minus: '-', Equal: '=', Backquote: '`', IntlBackslash: '§',
  NumpadAdd: 'Num +', NumpadSubtract: 'Num -', NumpadMultiply: 'Num *', NumpadDivide: 'Num /', NumpadDecimal: 'Num .', NumpadEnter: 'Num Enter' };
const keyLabel = k => ({ ' ': 'Space', ArrowRight: '→', ArrowLeft: '←', ArrowUp: '↑', ArrowDown: '↓', Escape: 'Esc', PageDown: 'Page Down', PageUp: 'Page Up' })[k] || KEY_PLACES[k] || (/^Numpad\d$/.test(k) ? 'Num ' + k.slice(6) : k.length === 1 ? k.toUpperCase() : k);
const keyLayoutName = () => keyStyle() === 'softprojector' ? 'SoftProjector' : 'Standard';
// What an added row says of itself: a letter takes over from the group it jumped to; letters and digits still type in Bible
const keyAddedNote = k => { if (!/^[a-z0-9]$/.test(k)) return 'Added'; const g = DOC.groups.find(x => x.key === k.toUpperCase());
  return g ? `Added · no longer jumps to ${g.name}` : 'Added · in Bible it still types'; };
// What each style is, in a line that has its place whichever is chosen
// How a slide goes on screen by the mouse (the owner, 28 November: "double-click as the default if they select 'Coming from
// SoftProjector'; if not, then one click"). It follows the key layout until chosen here; then it is the operator's own.
// Double: a click on another item's slide only picks it (grey outline; Enter or a double-click shows it); within the item
// already on screen, one click shows. Not acted out in the prototype: its slides still go on with one click.
const clickMode = () => DOC.settings.clickMode || (keyStyle() === 'softprojector' ? 'double' : 'one');
A.clickMode = ([v]) => mutate(() => { DOC.settings.clickMode = v; });
const keyStyleLine = () => keyStyle() === 'softprojector'
  ? (APPLE ? 'Esc and the full stop clear the slide.' : 'Esc and the full stop clear the slide. F5 shows, F2 adds to the playlist, and F1 clears all.')
  : (APPLE ? 'Esc clears everything; the layer keys under the preview clear one layer each.' : 'Esc and F1 clear everything; F2 to F6 clear one layer each.');
const keyTable = () => { const K = DOC.settings.keyDoes, none = ['next', 'previous', 'first', 'last'].filter(a => !keysDoing(a).length).map(keyDoName);
  return html`<div class="st-kt" role="table" aria-label="What each key does">
    <div class="st-kt-style"><span class="cap">Key layout</span><div class="seg st-kt-seg" role="radiogroup" aria-label="Key layout">${[['softpresenter', 'Standard'], ['softprojector', 'Like SoftProjector']].map(([v, n]) => html`<button class="${keyStyle() === v ? 'on' : ''}" role="radio" aria-checked="${keyStyle() === v ? 'true' : 'false'}" data-a="keyStyle:${v}">${n}</button>`)}</div><span class="st-kt-sline">${keyStyleLine()}</span></div>
    <div class="st-kt-style"><span class="cap">Show a slide with</span><div class="seg st-kt-seg" role="radiogroup" aria-label="Show a slide with">${[['one', 'One Click'], ['double', 'A Double-Click']].map(([v, n]) => html`<button class="${clickMode() === v ? 'on' : ''}" role="radio" aria-checked="${clickMode() === v ? 'true' : 'false'}" data-a="clickMode:${v}">${n}</button>`)}</div><span class="st-kt-sline">${clickMode() === 'double' ? 'As in SoftProjector. Within the item already on screen, one click still shows; on the Bible page it always takes two.' : 'A click on any slide puts it on screen.'}</span></div>
    <div class="st-kt-r st-kt-h" role="row"><span class="cap" role="columnheader">Key</span><span class="cap" role="columnheader">Does</span><span class="st-kt-say" role="status">${state.keySay || ''}</span></div>
    ${keyRows().map(k => { const base = keyBase().includes(k), was = base && K[k] !== keyDefault(k);
      return html`<div class="st-kt-r ${was ? 'was' : ''} ${base ? '' : 'added'} ${state.keyFlash === k ? 'flash' : ''}" role="row" data-key="${k === ' ' ? 'Space' : k}"><span role="cell"><span class="st-key mono">${keyText(keyLabel(k))}</span></span>
        <span role="cell"><select class="sel st-kt-sel" data-c="keyDoes:${k === ' ' ? 'Space' : k}" aria-label="What ${keyLabel(k)} does">${KEY_DO.map(([g, xs]) => { const o = xs.map(([a, n]) => html`<option value="${a}" ${{ selected: K[k] === a }}>${n}</option>`); return g ? html`<optgroup label="${g}">${o}</optgroup>` : o; })}</select></span>
        <span class="st-kt-end" role="cell"><span class="st-kt-was">${base ? (was ? `Default: ${keyDoName(keyDefault(k))}` : '') : keyAddedNote(k)}</span>${base ? '' : html`<button class="iconbtn st-kt-x" data-a="keyRemove:${k}" title="Take ${keyLabel(k)} out of the list" aria-label="Remove ${keyLabel(k)}">${I.x}</button>`}</span></div>`; })}
    <p class="st-kt-note">Whatever Esc does here, it closes an open menu, window or the find box first.${APPLE ? ' The F keys are the Mac’s own (brightness, sound): Add a Key brings one in.' : ''}<span class="st-kt-none">${none.length ? `No key does ${none.join(' or ')} now.` : ''}</span></p></div>`; };
A.endMark = () => mutate(() => { DOC.settings.endMark = !DOC.settings.endMark; });
C.keyDoes = (v, [k]) => { mutate(() => { DOC.settings.keyDoes[k === 'Space' ? ' ' : k] = v; });      // the page draws again: the chooser keeps the keyboard, for going down the rows
  const g = document.querySelector(`[data-c="keyDoes:${k}"]`); if (g) g.focus({ preventScroll: true }); };
// Choosing a style sets every row to it, single changes and all; Reset to Defaults goes back to the style chosen
// (keys that were added are the church's own: a layout leaves them as they are; Reset takes them out)
const setKeyStyle = st => { const mine = Object.fromEntries(keysAdded().map(k => [k, DOC.settings.keyDoes[k]])); DOC.settings.keyStyle = st; DOC.settings.keyDoes = { ...clone(KEY_STYLES[st]), ...mine }; };
A.keyStyle = ([st]) => { if (st === keyStyle()) return;      // the lit side does nothing, even with rows changed: Reset to Defaults is the named way (as the app has it)
  mutate(() => setKeyStyle(st)); const g = document.querySelector(`[data-a="keyStyle:${st}"]`); if (g) g.focus({ preventScroll: true }); };
A.keysReset = () => { state.keySay = ''; mutate(() => { DOC.settings.keyDoes = clone(KEY_STYLES[keyStyle()]); DOC.settings.keysAdded = []; }); };
// Add a Key: the key itself listens, reading "Press a key…" in the same width. The next key pressed by itself joins the list
// with its chooser open to the keyboard; one already listed is shown instead; one the app keeps says why. Esc, or a click
// anywhere else, stops listening.
const KEY_FIXED = { Enter: 'Enter always puts the picked slide on screen', Tab: 'Tab always moves between buttons', ArrowUp: '↑ always goes to the item above', ArrowDown: '↓ always goes to the item below',
  '/': '/ always opens the find box', Backspace: 'Delete always deletes what is picked', Delete: 'Delete always deletes what is picked' };
const keyIdOf = e => { const c = e.code || ''; return /^Key[A-Z]$/.test(c) ? c.slice(3).toLowerCase() : /^Digit[0-9]$/.test(c) ? c.slice(5) : c === 'Slash' ? '/' : KEY_PLACES[c] || /^Numpad\d$/.test(c) ? c : e.key; };
const keyShow = k => { const r = document.querySelector(`.st-kt-r[data-key="${k === ' ' ? 'Space' : k}"]`); if (!r) return; r.scrollIntoView({ block: 'nearest' }); const s = r.querySelector('select'); if (s) s.focus({ preventScroll: true });
  clearTimeout(keyShow.t); keyShow.t = setTimeout(() => { state.keyFlash = null; const f = document.querySelector('.st-kt-r.flash'); if (f) f.classList.remove('flash'); }, 1200); };
A.keyAdd = () => { state.keyCapture = !state.keyCapture; state.keySay = ''; render(); if (document.activeElement) document.activeElement.blur(); };
function keyCaptured(e) {
  const k = keyIdOf(e); if (['Shift', 'Control', 'Alt', 'Meta', 'CapsLock', 'Fn', 'NumLock', 'Dead', 'Unidentified', 'Process'].includes(e.key)) return;      // a modifier by itself: still listening
  if (k === 'Escape') { state.keyCapture = false; state.keySay = ''; return render(); }
  if (e.metaKey || e.ctrlKey || e.altKey) { state.keySay = `Keys held with ${APPLE ? '⌘, ⌃ or ⌥' : 'Ctrl or Alt'} are the menus’. Press a key by itself.`; return render(); }
  if (KEY_FIXED[k]) { state.keySay = `${k === '/' && e.shiftKey ? '? always opens the list of keys' : KEY_FIXED[k]}. Press another.`; return render(); }      // ? is ⇧/
  state.keyCapture = false;
  if (keyRows().includes(k)) { state.keySay = `${keyLabel(k)} is in the list already.`; state.keyFlash = k; render(); return keyShow(k); }
  state.keySay = ''; state.keyFlash = k;
  mutate(() => { DOC.settings.keysAdded = [...keysAdded(), k]; DOC.settings.keyDoes[k] = keyDefault(k) || 'nothing'; }); keyShow(k);
}
A.keyRemove = ([k]) => { state.keySay = ''; mutate(() => { DOC.settings.keysAdded = keysAdded().filter(x => x !== k); delete DOC.settings.keyDoes[k]; }); };
document.addEventListener('pointerdown', e => { if (state.keyCapture && !(e.target.closest && e.target.closest('[data-a="keyAdd"]'))) { state.keyCapture = false; state.keySay = ''; setTimeout(render, 0); } }, true);

/* ───────── the Screens page: cards by purpose ───────── */
// What a screen is for. Choosing one sets the technical settings for it; Fine-tune changes them one by one.
const PURPOSES = [['room', 'Room', 'What the congregation watches: everything, full screen'], ['stream', 'Stream over the camera', 'The words alone, see-through, for streaming software to lay over a camera'],
  ['switcher', 'Switcher, fill and key', 'The words and their shape for a video switcher, over DeckLink'], ['lobby', 'Lobby', 'Pictures, videos and announcements; no song words'], ['stage', 'Stage', 'For the people on stage: the words now, the next slide, the time']];
// A screen keeps what it is for once chosen. One saved before purposes existed is read from its settings, once, by the app.
const purposeOf = x => x.purpose !== undefined ? x.purpose : (x.kind === 'Stage' ? 'stage' : !x.layers.includes('slide') ? 'lobby' : x.keyOf || (isDeckLink(x.to) && (x.keyer || 'off') !== 'off') ? 'switcher' : x.bgMode === 'clear' ? 'stream' : 'room');
const purposeName = p => (PURPOSES.find(x => x[0] === p) || [, 'Not set up yet'])[1];      // a new screen's purpose is '' until one is chosen
function applyPurpose(x, p) {
  x.purpose = p;
  if (p === 'stage') { x.kind = 'Stage'; x.keyer = 'off'; x.layout = x.layout || DOC.stageLayouts[0].id; return; }      // a stage screen is never keyed
  x.kind = 'Audience'; x.colour = x.colour || '#000000'; x.edges = x.edges || [0, 0, 0, 0]; x.keyOf = ''; x.theme = x.theme === undefined ? null : x.theme;
  if (p === 'room') { x.bgMode = 'solid'; x.layers = [...ALL_LAYERS]; x.keyer = 'off'; }
  if (p === 'stream') { x.bgMode = 'clear'; x.layers = ['slide', 'props', 'messages']; x.keyer = 'off'; const lt = DOC.themes.find(t => /lower/i.test(t.name)); if (lt && !x.theme) x.theme = lt.id; }
  if (p === 'switcher') { x.bgMode = 'clear'; x.alpha = 'premultiplied'; x.layers = ['slide', 'props', 'messages']; x.keyer = 'fill'; if (!isDeckLink(x.to)) { x.to = Object.keys(DECKLINK)[0]; x.format = DECKLINK[x.to].def || '1080i59.94'; x.formatFrom = DECKLINK[x.to].def ? 'card' : 'usual'; x.disconnected = false; } }
  if (p === 'lobby') { x.bgMode = 'solid'; x.layers = ['media', 'announcements']; x.keyer = 'off'; }
}
A.scrPurpose = ([id, p]) => mutate(() => applyPurpose(byId(DOC.screens, id), p));
// What Fine-tune has changed from the settings its purpose gives, in a few words ("see-through", "no media"), so a card
// never claims "Room" for a screen that is no longer set up as one.
const PRESET = { room: { bg: 'solid', layers: ALL_LAYERS, keyer: 'off' }, stream: { bg: 'clear', layers: ['slide', 'props', 'messages'], keyer: 'off' },
  switcher: { bg: 'clear', layers: ['slide', 'props', 'messages'], keyer: 'fill' }, lobby: { bg: 'solid', layers: ['media', 'announcements'], keyer: 'off' } };
function purposeDiff(x) {
  const p = PRESET[purposeOf(x)]; if (!p || x.kind !== 'Audience') return [];
  const out = [], names = L => L.map(l => LAYER_NAMES[l].toLowerCase()).join(', '), keyScreen = purposeOf(x) === 'switcher' && x.keyOf;
  if (x.keyOf && !keyScreen) { const f = byId(DOC.screens, x.keyOf); out.push(`a key of ${f ? f.name : 'a screen that has gone'}`); }
  if (!x.keyOf && (x.bgMode || 'solid') !== p.bg) out.push(x.bgMode === 'clear' ? 'see-through' : 'solid');
  const less = p.layers.filter(l => !x.layers.includes(l)), more = x.layers.filter(l => !p.layers.includes(l));
  if (less.length) out.push('no ' + names(less)); if (more.length) out.push('with ' + names(more));
  if (isDeckLink(x.to) && !keyScreen && (x.keyer || 'off') !== p.keyer) out.push(x.keyer === 'fill' ? 'fill and key' : x.keyer === 'over' ? 'keyed over the card’s input' : 'keyer off');
  return out;
}
// The technical line a card shows with Details on: where it goes, in full, then how it draws.
function scrTech(x) {
  const D = dispOf(x), k = x.keyer || 'off', E = Array.isArray(x.edges) ? x.edges : [0, 0, 0, 0], th = x.theme && byId(DOC.themes, x.theme);
  const out = !x.to ? 'Nowhere yet' : D ? `${D} · ${(DISPLAYS.find(d => d.name === D) || {}).size || ''}` : x.to === 'A window' ? 'A window · 960 × 540'
    : x.to === 'NDI' ? `NDI “${ndiOf(x) || 'no name'}” · 1920 × 1080` : `${x.to} · ${DECKLINK[x.to].conn} · ${x.format}${k === 'fill' ? ' · fill and key' : k === 'over' ? ' · over the card’s input' : ''}`;
  if (x.kind !== 'Audience') return [out, `Layout: ${(byId(DOC.stageLayouts, x.layout) || DOC.stageLayouts[0]).name}`];
  const f = x.keyOf && byId(DOC.screens, x.keyOf), L = ALL_LAYERS.filter(l => x.layers.includes(l));
  const look = [x.keyOf ? `Key of ${f ? f.name : 'a screen that has gone'}` : x.bgMode === 'clear' ? `See-through, ${x.alpha || 'straight'}` : 'Solid',
    (th ? th.name : 'Main theme') + ((vs => vs.length ? ` (+ ${vs.join(', ')})` : '')(DOC.versions.filter(v => (th || themeFor(null)).templates.some(tp => tp.version === v.id)).map(v => v.name))), L.length === 5 ? 'every layer' : L.length ? L.map(l => LAYER_NAMES[l].toLowerCase()).join(', ') : 'no layers',
    E.some(Number) ? `edges ${E.join('·')}` : '', x.bgMode !== 'clear' && !x.keyOf && (x.colour || '#000000') !== '#000000' ? `colour ${x.colour}` : ''].filter(Boolean).join(' · ');
  return [out, look];
}
A.scrDetails = () => { DOC.settings.scrDetails = !DOC.settings.scrDetails; render(); };      // remembered, like the other views
A.scrOpen = ([id]) => { state.scrOpen = id || null; render(); };
// small drawings of each purpose, for its tile
const PURPOSE_PIC = { room: html`<i class="pp-l1"></i><i class="pp-l2"></i>`, stream: html`<i class="pp-chk"></i><i class="pp-band"><i></i></i>`,
  switcher: html`<span class="pp-half"><i class="pp-l1"></i></span><span class="pp-half key"><i class="pp-bar"></i></span>`, lobby: html`<i class="pp-photo"></i><i class="pp-card"></i>`, stage: html`<i class="pp-big"></i><i class="pp-next"></i><i class="pp-clock">10:42</i>` };
const DEST_ICON = { display: svg('M1.5 2.5h10v6.500h-10zM4.500 11h4M6.500 9v2', 1.2), window: svg('M1.500 2.500h10v8h-10zM1.500 4.800h10', 1.2), ndi: svg('M3 9.500a5 5 0 0 1 7 0M1.500 7.500a7.500 7.500 0 0 1 10 0M6.500 11h.01', 1.3),
  decklink: svg('M1.500 4h10v5h-10zM4 6.500h.01M6.500 6.500h.01M9 6.500h.01', 1.3), auto: svg('M6.500 1.500v2M6.500 9.500v2M1.500 6.500h2M9.500 6.500h2M3 3l1.400 1.400M8.600 8.600L10 10M3 10l1.400-1.400M8.600 4.400L10 3', 1.2) };
// where a screen can go, as tiles: each display the computer sees (never the one SoftPresenter's window is on), a window, NDI, each DeckLink output
// A DeckLink audience screen's keyer, first after its output (as built, 24 November, e81bed3: the owner found the old rows
// confusing, and the church's lower thirds came out see-through). The choice sets the rest: keyed is see-through with
// premultiplied edges, Off is solid. A line under it says what the chosen one does.
const KEYER_ABOUT = { off: 'No keying: the picture goes out whole, as a display shows it.',
  fill: 'Two cables to a switcher’s keyer: the picture on this connector, its key on the one paired with it. Only the words are keyed: the media and the themes’ backgrounds are left out.',
  over: 'The card lays the picture over the video coming into it. Only the words are keyed: the media and the themes’ backgrounds are left out.' };
function keyerRows(x) {
  const k = x.keyer || 'off';
  return html`${stLine('Keyer', seg([['off', 'Off'], ['fill', 'Fill and key'], ['over', 'Over the card’s input']].map(([v, t]) => [`${x.id},${v}`, t]), `${x.id},${k}`, 'scrKeyer'), KEYER_ABOUT[k], k === 'off' && noKeying(x.format) ? `Not at ${x.format}: the card sends it as YUV only` : '')}
    ${k !== 'off' ? stLine('Soft edges', scrSwitch(x, 'alpha', [['premultiplied', 'Premultiplied (usual)'], ['straight', 'Straight']], 'premultiplied'), 'How a see-through edge is sent: try Straight if the words’ edges look dark') : ''}`;
}
// The format, after the keyer; when Desktop Video Setup has another playable format, a button to take it
function formatRow(x) {
  const setup = DECKLINK[x.to].def, other = setup && setup !== x.format && FORMATS.includes(setup);
  return html`${stLine('Format', html`<select class="sel" data-c="scr:${x.id},format"><optgroup label="Can key">${options(FORMATS.filter(v => !noKeying(v)), x.format)}</optgroup><optgroup label="No keying: sent as YUV only">${options(FORMATS.filter(noKeying), x.format)}</optgroup></select>${other ? html`<button class="btn sm" data-a="scrPick:${x.id},format=${setup}">Use ${setup}</button>` : ''}`, formatFrom(x))}
    ${other ? html`<p class="sc-note warn">Desktop Video Setup has ${setup}. A switcher usually needs every input in its own format.</p>` : ''}`;
}
A.scrKeyer = ([id, v]) => mutate(() => { const x = byId(DOC.screens, id); if (x.kind !== 'Audience') return;
  x.keyer = v; x.keyOf = '';
  if (v === 'off') x.bgMode = 'solid'; else { x.bgMode = 'clear'; x.alpha = 'premultiplied'; } });      // either keyed choice starts at premultiplied
// An NDI screen's frame rate (as built, 24 November, 01bf142): 29.97 unless chosen, and kept only when it isn't 29.97
const NDI_RATES = ['29.97', '30', '59.94', '60', '25', '50'];
const NDI_RATE_HINT = 'How many pictures a second this screen sends. Choose the rate the equipment that shows it plays at: 29.97 or 59.94 for most video equipment where the mains are 60 Hz, 25 or 50 where they are 50 Hz. At another rate the picture pauses for a moment every few seconds.';
function destTiles(x) {
  const used = to => { const y = order().find(o => o.on && o.to === to); return y && y !== x ? `Used by ${y.name}` : ''; };
  const t = (to, icon, name, sub) => html`<button class="sc-dest ${x.to === to ? 'on' : ''}" data-a="scrSet:${x.id},to,${to}"><span class="ico">${DEST_ICON[icon]}</span><b>${name}</b><span>${sub}</span></button>`;
  return html`<div class="sc-dests">${DISPLAYS.filter(d => !d.main && (!d.gone || x.to === 'Display: ' + d.name)).map(d => t('Display: ' + d.name, 'display', d.name, d.gone ? 'Not plugged in' : used('Display: ' + d.name) || d.size))}
    ${t('A window', 'window', 'A window', '960 × 540')}${t('NDI', 'ndi', 'NDI', 'Over the network')}${Object.entries(DECKLINK).map(([n, d]) => t(n, 'decklink', n, used(n) || `DeckLink ${d.conn}`))}</div>
    ${x.to === 'NDI' ? stLine('NDI name', html`<input class="field" data-c="scr:${x.id},ndiName" value="${x.ndiName || ''}" aria-label="NDI name">`, 'What receivers see it as') : ''}
    ${x.to === 'NDI' ? stLine('Frame rate', html`<select class="sel" data-c="scr:${x.id},rate" aria-label="Frame rate" title="${NDI_RATE_HINT}">${options(NDI_RATES.map(r => [r, r]), x.rate || '29.97')}</select>`, 'Pictures a second, as the equipment that shows it plays') : ''}
    ${isDeckLink(x.to) && x.kind === 'Audience' ? keyerRows(x) : ''}
    ${isDeckLink(x.to) ? formatRow(x) : ''}`;
}
const scrStatus = x => { const s = scrState(x); return html`<span class="sc-st ${s.tone}"><i></i><span>${s.t}</span></span>${s.fix ? html`<button class="btn sm sc-fix" data-a="${s.fix[1]}" title="${s.fix[0]}">${s.fix[0].startsWith('Take it') ? 'Take it' : s.fix[0]}</button>` : ''}`; };
const destName = x => dispOf(x) || (!x.to ? 'Nowhere yet' : x.to === 'NDI' ? `NDI “${ndiOf(x) || 'no name'}”` : x.to);

// Every screen a big card; a card opens its setup as three numbered questions
function scrCardsHTML(top) {
  const x = state.scrOpen && byId(DOC.screens, state.scrOpen);
  if (x) { const aud = x.kind === 'Audience', p = purposeOf(x);
    return html`<div class="sc1-setup"><div class="sc1-back"><button class="btn sm" data-a="scrOpen:">‹ All screens</button><span class="sp"></span>${onoff(x.on, `scrOn:${x.id}`)}</div>
      <div class="sc1-head"><div class="thumb ${goingOut(x) ? 'live' : ''}">${scrPic(x)}</div><div class="sc1-hd"><div class="sc-nm"><i class="sc-chip" style="background:${x.tint}"></i><input data-c="scr:${x.id},name" value="${x.name}" aria-label="Name"></div>${scrStatus(x)}</div></div>
      <div class="sc1-q"><h3><span class="n">1</span>What is it for?</h3><div class="sc-purps">${PURPOSES.map(([k, n, d]) => html`<button class="sc-purp ${p === k ? 'on' : ''}" data-a="scrPurpose:${x.id},${k}"><span class="pp pp-${k}">${PURPOSE_PIC[k]}</span><b>${n}</b><span>${d}</span></button>`)}</div>${purposeDiff(x).length ? html`<p class="sc-note sc-chgnote">Fine-tune has changed ${purposeName(p)}’s settings: ${purposeDiff(x).join(', ')}.<button class="btn sm" data-a="scrPurpose:${x.id},${p}">Put ${purposeName(p)}’s settings back</button></p>` : ''}</div>
      <div class="sc1-q"><h3><span class="n">2</span>Where does it go?</h3>${destTiles(x)}${scrDestNote(x)}</div>
      <div class="sc1-q"><h3><span class="n">3</span>${aud ? 'How the words look' : 'What the stage sees'}</h3>${aud ? stLine('Theme', html`<select class="sel" data-c="scr:${x.id},theme" ${{ disabled: !!x.keyOf }}>${options([['', 'The main theme'], ...DOC.themes.map(t => [t.id, t.name])], x.theme || '')}</select>`, 'The same words, laid out by this theme on this screen')
        : html`<div class="sc-lays">${DOC.stageLayouts.map(l => html`<button class="sc-lay ${x.layout === l.id ? 'on' : ''}" data-a="scrSet:${x.id},layout,${l.id}"><div class="thumb">${stageHTML(l.id)}</div><span>${x.layout === l.id ? I.check : ''}${l.name}</span></button>`)}</div>`}</div>
      ${aud ? html`<details class="sc1-fine" ${{ open: !!state.scrFine }}><summary data-a="scrFine">Fine-tune <span class="sub">layers, see-through, key, colour, edges</span></summary>${scrFineHTML(x)}</details>` : ''}${scrFootHTML(x)}</div>`; }
  const card = x => { const s = scrState(x); return html`<div class="sc1-card ${goingOut(x) ? 'on' : ''}" data-scr="${x.id}" data-m="scrRow:${x.id}"><button class="sc1-open" data-a="scrOpen:${x.id}" aria-label="Set up ${x.name}"><div class="thumb">${scrPic(x)}</div>${x.kind === 'Audience' && order()[0] === x ? html`<span class="sc-tag sc1-main" title="The first audience screen. A stage layout’s Screen Picture shows this one unless it names another.">Main</span>` : ''}</button>
    <div class="sc1-meta"><div class="sc1-t"><i class="sc-chip" style="background:${x.tint}"></i><b>${x.name}</b><span class="sp"></span>${onoff(x.on, `scrOn:${x.id}`)}</div>
      <span class="sc-st ${s.tone}"><i></i><span>${s.t}</span></span><span class="sc1-what">${purposeName(purposeOf(x))}${purposeDiff(x).length ? html` <i class="sc-chg" title="Fine-tune has changed it: ${purposeDiff(x).join(', ')}">changed</i>` : ''} · ${destName(x)}</span>${DOC.settings.scrDetails ? html`<span class="sc1-tech">${scrTech(x).map(l => html`<span>${l}</span>`)}</span>` : ''}${s.fix ? html`<button class="btn sm sc-fix" data-a="${s.fix[1]}">${s.fix[0].startsWith('Take it') ? 'Take it' : s.fix[0]}</button>` : ''}</div></div>`; };
  return html`${top}<div class="sc1-allsw"><span class="sub">All audience screens</span>${onoff(state.audience, 'out:audience')}<span class="sub">All stage screens</span>${onoff(state.stage, 'out:stage')}<span class="sp"></span><span class="sub" title="A technical line on every card: the output in full, its format and keyer, see-through or key, theme, layers, edges">Details</span>${onoff(DOC.settings.scrDetails, 'scrDetails')}</div>
    <div class="sc1-grid">${order().map(card)}<button class="sc1-add" data-a="scrAddAsk"><span>${I.plus}</span><b>Add a screen</b><span class="sub">Choose what it is for and where it goes</span></button></div>${state.bdOld ? '' : backdropCard()}`;
}
A.scrFine = (_, el, ev) => { if (ev) ev.preventDefault(); state.scrFine = !state.scrFine; render(); };
A.scrAddAsk = () => A.scrAdd(['Audience']);      // what it is for (stage included) is the setup's first question

// ---- The end mark's look: one small window, opened from Settings › Slides (the main theme's) and from a theme in Edit › Themes.
// A change applies at once and shows on the small last slide at the left. (Drawn 27 November for the owner's "be able to edit it".)
const endLookBody = th => { const em = endMarkOf(th), eg = DOC.songs.find(s => s.slides && s.slides.length) || { slides: [], title: '' };
  const lines = String(slideWords(eg.slides[eg.slides.length - 1]) || eg.title).split('\n').slice(0, 2);
  const pick = (on, a, face, title = '') => html`<button class="em-chip ${on ? 'on' : ''}" data-a="${a}" aria-pressed="${on}" title="${title}">${face}</button>`;
  return html`<div class="em">
    <div class="st-slide em-slide ${em.at}" role="img" aria-label="A song’s last slide with the mark"><div class="w">${lines.map(l => html`<span>${l}</span>`)}<i class="e ${em.at === 'under' ? 'on' : ''}" style="font-size:${(em.size / 80 * 12).toFixed(1)}px;${em.color ? 'color:' + em.color : ''}">${endMarkText(em)}</i></div>${em.at === 'bottom' ? html`<i class="e low" style="font-size:${(em.size / 80 * 12).toFixed(1)}px;${em.color ? 'color:' + em.color : ''}">${endMarkText(em)}</i>` : ''}</div>
    <div class="em-rows">
      <div class="em-row"><span class="cap">Mark</span><div class="em-chips" role="radiogroup" aria-label="The mark">${END_MARKS.map(m => pick(em.mark === m, `endLookSet:${th.id},mark,${m}`, html`<span>${m}  ${m}  ${m}</span>`, `${m}   ${m}   ${m}`))}</div></div>
      <div class="em-row"><span class="cap">Size</span><div class="em-size"><button class="btn sq" data-a="endLookSize:${th.id},-10" title="Smaller" ${em.size <= 40 ? 'disabled' : ''}>A−</button><span class="em-pct">${em.size}%</span><button class="btn sq" data-a="endLookSize:${th.id},10" title="Bigger" ${em.size >= 160 ? 'disabled' : ''}>A+</button><span class="sub">of the words’ size</span></div></div>
      <div class="em-row"><span class="cap">Colour</span><div class="em-col">${pick(!em.color, `endLookSet:${th.id},color,`, 'Same as the words')}${SWATCHES.map(c => html`<button class="swt ${em.color === c ? 'on' : ''}" style="background:${c}" data-a="endLookSet:${th.id},color,${c}" title="${c}"></button>`)}</div></div>
      <div class="em-row"><span class="cap">Place</span><div class="em-chips">${pick(em.at === 'under', `endLookSet:${th.id},at,under`, 'Under the last line')}${pick(em.at === 'bottom', `endLookSet:${th.id},at,bottom`, 'Bottom of the screen')}</div></div>
      <div class="em-row ${em.at === 'bottom' ? 'dim' : ''}" ${{ title: em.at === 'bottom' ? 'At the bottom of the screen there is one mark' : null }}><span class="cap">Under</span><div class="em-chips">${pick((em.under || 'each') === 'each', `endLookSet:${th.id},under,each`, 'Each language')}${pick(em.under === 'last', `endLookSet:${th.id},under,last`, 'The last words only')}</div></div>
      <p class="em-note">${DOC.settings.endMark ? 'On a full last slide the mark moves down, as far as the screen allows. If there is still no room, the words are made a little smaller for it, or the mark is.' : 'The mark is switched off in Settings › Slides. Its look is kept for when it is on.'}</p>
    </div></div>`; };
A.endLook = ([id] = []) => { const th = themeFor(null, id); openSheet({ key: 'endLook', title: `The end of a song · ${th.name}`, wide: true, cls: 'em-sheet', body: endLookBody(th), buttons: [{ t: 'Done', primary: true }] }); };
A.endLookSet = ([id, prop, v]) => { mutate(() => { const th = themeFor(null, id); th.endMark = { ...endMarkOf(th), [prop]: v || '' }; }); A.endLook([id]); };
A.endLookSize = ([id, by]) => { mutate(() => { const th = themeFor(null, id), em = endMarkOf(th); th.endMark = { ...em, size: Math.max(40, Math.min(160, em.size + +by)) }; }); A.endLook([id]); };
