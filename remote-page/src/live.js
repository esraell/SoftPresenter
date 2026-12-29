// The right column: what is on screen, the layers and their clears, and the live tools. It is the same in every mode.
'use strict';

const stageScreens = () => DOC.screens.filter(s => s.kind === 'Stage');
// The preview shows the audience picture or the stage picture; from its small menu it can show any one screen as that screen draws it.
const monScreen = () => state.monScreen && byId(DOC.screens, state.monScreen) || null;
function monitorHTML() {
  const one = monScreen();
  if (one) { const off = one.disconnected ? 'Not connected' : !one.on ? 'This screen is off' : !(one.kind === 'Stage' ? state.stage : state.audience) ? (one.kind === 'Stage' ? 'The stage screens are off' : 'The audience screens are off') : '';
    return html`${one.kind === 'Stage' ? stageHTML(one.layout) : screenHTML(one)}${off ? html`<div class="off">${off}</div>` : ''}`; }
  if (state.monitor === 'Stage') { const sc = stageScreens()[0]; return html`${stageHTML(sc && sc.layout)}${state.stage ? '' : html`<div class="off">The stage screens are off</div>`}`; }
  return html`${screenHTML(null)}${state.audience ? '' : html`<div class="off">The audience screens are off</div>`}`;
}
// The preview is redrawn only when its picture really changes, so a transition, a build, a ticker or a video keeps moving in it.
// The new picture is made apart and compared with the last one as it was made (before fitAll sized its words).
let monLast = null, monStamp = 0, monBuild = 0;
function renderMonitor() {
  const box = $('monLayers'); if (!box) return;
  const pic = put(document.createElement('div'), monitorHTML());
  if (!monLast || !pic.isEqualNode(monLast)) { monLast = pic.cloneNode(true); box.replaceChildren(...pic.childNodes); fitAll(box); }
  syncVideo();
  const on = state.on; if (state.monitor !== 'Audience' || !on) { monBuild = state.build; return; }
  if (on.stamp !== monStamp) {        // a slide just went up: its transition, and the builds that come with it
    monStamp = on.stamp; monBuild = state.build;
    const tr = on.tr, sl = box.querySelector('.lv-slide');
    if (sl && tr && tr.kind !== 'Cut') { const d = { Left: [1, 0], Right: [-1, 0], Up: [0, 1], Down: [0, -1] }[tr.dir] || [1, 0];
      sl.style.setProperty('--t', (tr.time || .5) + 's'); sl.style.setProperty('--dx', d[0]); sl.style.setProperty('--dy', d[1]); sl.classList.add('tr', 'tr-' + tr.kind.toLowerCase().replace(/ /g, '-')); }
    box.querySelectorAll('[data-bd]').forEach(el => { const [kind, from, delay] = el.dataset.bd.split(','); el.style.animationDelay = delay + 's'; el.classList.add('bd', 'bd-' + kind, 'from-' + from); });
  } else if (state.build !== monBuild) {      // a click build
    const el = state.build > monBuild && box.querySelector(`[data-bdstep="${state.build - 1}"]`);
    if (el) { const [kind, from] = el.dataset.bdk.split(','); el.classList.add('bd', 'bd-' + kind, 'from-' + from); }
    monBuild = state.build;
  }
}
// A video added from a real file plays in the preview; the controls drive it.
function syncVideo() {
  const el = $('monVideo'), m = videoOn(), real = m && m.url && state.monitor === 'Audience' && (!monScreen() || monScreen().layers.includes('media'));
  el.hidden = !real;
  if (!real) { if (!el.paused) el.pause(); return; }
  if (el.dataset.id !== m.id) { el.dataset.id = m.id; el.src = m.url; el.currentTime = state.video.pos || 0; }
  el.loop = state.video.loop && !state.mediaPl; el.muted = state.video.mute; el.volume = DOC.settings.sound.video.level / 100;
  if (Math.abs(el.currentTime - state.video.pos) > 1.5) el.currentTime = state.video.pos;
  if (state.video.playing && el.paused) el.play().catch(() => {}); if (!state.video.playing && !el.paused) el.pause();
}

let mediaCountdownTimer;
function paintMediaCountdown() {
  clearTimeout(mediaCountdownTimer);
  const readout = $('mediaCountdown');
  if (!readout || typeof REMOTE === 'undefined') return;
  const advanceAt = REMOTE.parts.media?.media_playlist?.advance_at;
  const left = advanceAt == null ? 0 : advanceAt - serverNow();
  const seconds = Math.ceil(left / 1000);
  (readout.closest('.lv-line') || readout).hidden = seconds <= 0;
  if (seconds <= 0) return;
  readout.textContent = mmss(seconds);
  mediaCountdownTimer = setTimeout(paintMediaCountdown, left - (seconds - 1) * 1000);
}
function renderRight() {
  document.body.style.setProperty('--lamp', lampTime() + 's');      // before any key is switched, so this change runs at this pace
  const on = anythingOn(), s = state.on, rv = rowVideo(), v = rv ? rv.v : state.video, vm = rv && rv.m, vk = rv ? rv.key : 'video', m = state.mediaOn && mediaById(state.mediaOn), ri = !vm && m && m.input ? { m, x: inputRow(m) } : null;      /* ri: a video input on screen (a camera over NDI, a capture card) */
  // In the Edit view the column is the inspector alone, from the top (the owner, 25 November: "Remove it entirely"; the app, e4713a6)
  document.querySelector('.right').classList.toggle('editing', state.mode === 'edit' || state.mode === 'themes');
  document.querySelector('.right').classList.toggle('inspnew', state.inspNew !== false);
  $('program').className = 'program' + (on ? ' on' : '');
  const mp = state.mediaPl && byId(DOC.mediaPlaylists, state.mediaPl.id);
  const countdown = m && typeof REMOTE !== 'undefined' && REMOTE.on && REMOTE.parts.media?.media_playlist?.advance_at != null;      // a media playlist's item has a time to go (the app's)
  const videoCountdown = countdown && vk === 'video' && vm;
  put('pgHead', html`<div class="pg-h"><i class="dot"></i>${seg(['Audience', 'Stage'], state.monitor, 'monitor')}${DOC.screens.length > 2 ? html`<button class="iconbtn lv-monpick ${monScreen() ? 'lit' : ''}" data-a="menu:monPick" title="Look at one screen" aria-label="Look at one screen"><span class="sc-chev">${I.chev}</span></button>` : ''}<span class="state">${on ? 'ON SCREEN' : 'CLEAR'}</span></div>`);
  renderMonitor();
  /* The readout while media is on screen by itself (approved 11 December; the owner: "how can we utilize the number
     thing above and the naming space above that all? becuse it is empty while any media plays"). The big figure, which is the
     slide's number when a slide is on, becomes the one number that matters for the media: a video's time left, a live input's
     time on screen, a media playlist's place. Its line of words goes where a slide's "Next:" line goes, so the
     words sit exactly where they do under a slide, and the figure has no word beside it (the owner: "it should alling like when
     any slide is up", "the live text i think is unessisary"). A picture has no number. */
  const ro = !state.ndiMedia || s || !m || (state.ann && annName()) ? null
    : mp ? { big: html`${two(state.mediaPl.n + 1)}<small>/${two(mp.items.length)}</small>`, l2: `Media playlist${vm ? '' : ' · changes by itself'}` }
    : vm ? { big: html`<span id="roBig">${mmss(Math.max(0, vidEndAt(vm) - v.pos))}</span>`, l2: `${mmss(vidEndAt(vm) - (vm.in || 0))} long · ${({ stop: 'then stops', clear: 'then clears', loop: 'loops', next: v.goesOn === false ? 'then clears' : 'then the next item' })[vidEnd(vm, v)]}` }
    : ri ? { big: ri.x.live && inputSince() != null ? html`<span id="roBig">${mmss(inputSecs())}</span>` : html`--`, l2: ri.x.live ? ri.x.fmt : ri.x.gone || (onApp() ? '' : 'Nothing is coming in') }
    : { big: html`--<small>/--</small>`, l2: m.scaling || '' };
  const steps = s ? stepSays() : null;
  put('pgFoot', html`<div class="readout ${state.ndiMedia ? 'ro-fix' : ''}" ${s ? { 'data-a': 'goLiveSlide', title: 'Go to the slide on screen', role: 'button', tabindex: '0' } : {}}><span class="big">${ro ? ro.big : html`${s ? two(s.n) : '--'}<small>/${s ? two(s.total) : '--'}</small>`}</span>
      <span class="txtline"><span class="l1">${s ? html`${s.group ? html`<b>${s.group}</b> · ` : ''}${s.title}` : state.ann && annName() ? html`<b>Announcements</b> · ${annName()}` : state.mediaOn && mediaById(state.mediaOn) ? html`<b>${mp ? mp.name : mediaById(state.mediaOn).video ? 'Video' : mediaById(state.mediaOn).input ? 'Video input' : 'Picture'}</b> · ${mediaLabel(mediaById(state.mediaOn))}` : backdrop() && state.monitor !== 'Stage' ? html`<b>Backdrop</b> · ${bareName(backdrop().name)}` : html`<span class="say" data-say>Nothing on screen</span>`}</span><span class="l2">${[s && s.hidden ? 'Words hidden' : '', monScreen() ? 'Looking at ' + monScreen().name : '', steps ? `Step ${steps.at} of ${steps.of}` : ''].filter(Boolean).map((w, i) => html`${i ? ' · ' : ''}<span ${/^Looking at /.test(w) ? {} : { 'data-say': '' }}>${w}</span>`)}${state.advanceLeft ? html`${monScreen() || steps ? ' · ' : ''}next in <span id="lvAdv">${state.advanceLeft}</span>s` : ''}</span><span class="l3" id="lvNext">${(nx => nx ? `Next: ${nx}` : ro ? ro.l2 : '')(nextWhat())}</span></span>${steps && steps.at < steps.of ? html`<button class="ro-all" data-a="showAll" title="Show the slide as after its last step">Show All</button>` : ''}</div>
    <div class="pg-ctx">${vm ? html`<div class="lv-vid"><button class="vk big" data-a="${vk}:play" data-ref="${vm.id}" title="${v.playing ? 'Pause' : 'Play'}" aria-label="${v.playing ? 'Pause' : 'Play'}">${v.playing ? I.pause : I.play}</button>${state.vidLook === 'a' ? '' : html`<button class="vk" data-a="${vk}:restart" data-ref="${vm.id}" title="Start over">${I.prev}</button>`}${state.vidLook === 'a' ? '' : html`<button class="vk" data-a="${vk}:fwd" data-ref="${vm.id}" title="Forward 10 seconds">${I.fwd}</button>`}
        <span class="tm" id="vGone" hidden>${mmss(v.pos)}</span><input type="range" id="vSeek" data-i="vseek" min="0" max="${vm.length}" value="${v.pos}" style="--p:${vm.length ? v.pos / vm.length * 100 : 0}%;--in:${vm.length ? (vm.in || 0) / vm.length * 100 : 0}%;--out:${vm.length ? vidEndAt(vm) / vm.length * 100 : 100}%" aria-label="Place in the video"><span class="tm" id="vLeft" ${{ hidden: !!videoCountdown }}>-${mmss(Math.max(0, vidEndAt(vm) - v.pos))}</span>${videoCountdown ? html`<span class="tm" id="mediaCountdown" hidden></span>` : ''}
        ${state.vidLook === 'a' ? '' : html`<button class="vk ${v.loop ? 'act' : ''}" data-a="${vk}:loop" data-ref="${vm.id}" title="Loop">${I.loop}</button>`}${state.vidLook === 'a' ? html`<button class="vk wide vd-snd ${v.mute ? '' : 'act'}" data-a="${vk}:mute" data-ref="${vm.id}" title="The video's sound, on or off"><i class="lamp ${v.mute ? '' : 'run'}"></i>Sound</button>` : html`<button class="vk ${v.mute ? '' : 'act'}" data-a="${vk}:mute" data-ref="${vm.id}" title="Sound">${v.mute ? I.mute : I.sound}</button>`}${mp ? html`<button class="vk wide" data-a="clear:media" title="Stop the media playlist ${mp.name}">Stop</button>` : ''}${state.vidLook === 'a' && state.vidMore !== 2 ? html`<button class="vk wide vd-more ${state.vidOpen ? 'act' : ''}" data-a="vidFold" title="More control of the video" aria-expanded="${!!state.vidOpen}">${state.vidMore === 1 ? 'Controls' : 'More'}<span class="sc-chev">${I.chev}</span></button>` : ''}</div>`
      : ri ? html`<div class="lv-vid in-row"><span class="in-say" role="status">${inputSays(ri.x)}</span>${inputSays(ri.x) ? '' : html`<span class="in-name rm-content">${ri.x.name}</span>`}${onApp() && typeof state.ndiMuted !== 'boolean' ? '' : html`
          <button class="vk wide vd-snd ${inputMuted(ri.m) ? '' : 'act'}" data-a="${onApp() ? 'video:mute' : 'inMute'}" data-ref="${ri.m.id}" title="This input’s sound, on or off"><i class="lamp ${inputMuted(ri.m) ? '' : 'run'}"></i>Sound</button>`}</div>`
      : mp ? html`<div class="lv-line"><span>Playing <b>${mp.name}</b> · ${state.mediaPl.n + 1} of ${mp.items.length}</span><button class="vk wide" data-a="clear:media">Stop</button></div>`
      : state.test !== 'off' ? html`<div class="lv-line"><span>Test pattern: <b>${({ bars: 'Colour bars', grid: 'Grid', white: 'White' })[state.test]}</b></span><button class="vk wide" data-a="test:off">Off</button></div>`
      : typeof state.ndiMuted === 'boolean' ? html`<div class="lv-vid"><button class="vk wide vd-snd ${state.ndiMuted ? '' : 'act'}" data-a="video:mute" data-ref="${state.mediaOn}" title="This input’s sound, on or off"><i class="lamp ${state.ndiMuted ? '' : 'run'}"></i>Sound</button>${mp ? html`<button class="vk wide" data-a="clear:media">Stop</button>` : ''}</div>`      /* a network source from the app: its sound key, as a video input's */
      : state.identify ? html`<div class="lv-line"><span>Identifying the screens: <b>the room sees it</b></span><button class="vk wide" data-a="identify" title="Take each screen’s name and colour off it">Stop</button></div>` : ''}
      ${countdown && !videoCountdown ? html`<div class="lv-line" hidden><span class="rm-content">${m.name}</span><span class="tm" id="mediaCountdown"></span></div>` : ''}</div>${rv && state.vidLook === 'a' && state.vidMore === 2 ? html`<button class="vd-handle ${state.vidOpen ? 'open' : ''}" data-a="vidFold" aria-expanded="${!!state.vidOpen}"><i class="lamp ${rv.v.playing ? 'run' : ''}"></i><b>Video</b>${state.mediaPl ? '' : html`<span class="vd-then">${({ stop: 'Then stops', clear: 'Then clears', loop: 'Loops', next: 'Then next' })[vidEnd(rv.m, rv.v)]}</span>`}<span>${state.vidOpen ? 'Hide' : 'Controls'}</span><span class="sc-chev">${I.chev}</span></button>` : ''}${ri && state.vidLook === 'a' ? html`<button class="vd-handle ${state.inOpen ? 'open' : ''}" data-a="inFold" aria-expanded="${!!state.inOpen}"><i class="lamp in-lamp ${ri.x.live ? 'run' : ''}"></i><b>${ri.x.up === 'waiting' ? 'Waiting' : ri.x.up === 'none' ? 'No picture' : ri.x.live ? 'Live' : onApp() ? 'Video input' : ri.x.gone ? 'Gone' : 'No signal'}</b>${(t => t ? html`<span class="vd-then">${t}</span>` : html`<span class="sp"></span>`)([ri.x.plug, ri.x.from.replace(' · ', ', ')].filter(t => t && t !== 'Video input').join(' · '))}<span>${state.inOpen ? 'Hide' : 'Stats'}</span><span class="sc-chev">${I.chev}</span></button>` : ''}${!rv && !ri && state.vidLook === 'a' && state.vidMore === 2 ? html`<div class="vd-room"></div>` : ''}${ri && state.vidLook === 'a' && state.inOpen ? inputDeep(ri) : ''}${rv && state.vidLook === 'a' && state.vidOpen ? vidDeep(rv, 'pre') : ''}`);      // Identify can be stopped from anywhere
  paintMediaCountdown();

  // in the order the screens stack them, from the back (the app, 58a7d95); audio is heard, not seen, so it comes last
  { const e = $('lvNext'); if (e) e.title = e.scrollWidth > e.clientWidth ? e.textContent : ''; }      // the whole line on hover, only when it is cut
  const keys = [['media', 'Media'], ['slide', 'Slide'], ['announcements', 'Announce'], ['props', 'Props'], ['messages', 'Messages'], ['audio', 'Audio']];
  // The keys are drawn once and then only switched (their classes), never drawn again: a key that is replaced cannot fade,
  // spring back or keep the pointer's press, and these light and go dark gradually.
  { const box = $('layers'), have = box.querySelectorAll('.layer');
    if (have.length === keys.length && box.querySelector('.clearall')) { keys.forEach(([k], n) => { const b = have[n], lit = layerOn(k); b.classList.toggle('on', lit); const say = lit ? 'Clear it' : 'Nothing showing'; if (b.hasAttribute('title')) b.title = say; else b.dataset.hint = say; });
      box.querySelector('.clearall').classList.toggle('idle', !(on || state.stageMsg)); }
    else put('layers', keys.map(([k, nm]) => html`<button class="layer ${layerOn(k) ? 'on' : ''}" data-a="clear:${k}" title="${layerOn(k) ? 'Clear it' : 'Nothing showing'}"><i class="led"></i><span class="nm">${nm}</span></button>`),
      html`<button class="clearall ${on || state.stageMsg ? '' : 'idle'}" data-a="clear:all">Clear All</button>`); }
  // Next, Previous and the bar on a narrow screen too: with a mouse, a key replaced while it is held gets no click at all
  if (!$('transport').firstElementChild) put('transport', html`<button class="tbtn" data-a="step:-1">${I.prev} Previous</button><button class="tbtn nextbtn" data-a="step:1">Next ${I.next}</button>`);
  { const bar = $('mobilebar'), phone = document.body.classList.contains('ph2'), here = phNavOf(state.phTab || PH_HOME);      // on the phone Clear All is on the Screen tab (phLiveDraw), not between the two keys a thumb hits most
    if (!bar.firstElementChild) put(bar, html`<div class="ph-nav" role="tablist">${PH_TABS.map(([k, nm]) => html`<button role="tab" data-a="phTab:${k}">${nm}</button>`)}</div><button class="tbtn" data-a="step:-1">${I.prev} Prev</button><button class="tbtn clr" data-a="clear:all">Clear All</button><button class="tbtn nextbtn" data-a="step:1"><span class="pn-nn">Next ${I.next}</span><span class="pn-nw" id="pnNext"></span></button>`);
    PH_TABS.forEach(([k], n) => { const t = bar.firstElementChild.children[n]; t.classList.toggle('on', k === here); t.setAttribute('aria-selected', String(k === here)); });
    bar.querySelector('.clr').classList.toggle('idle', !(on || state.stageMsg)); }

  if (typeof phLiveDraw === 'function') phLiveDraw();
  if (typeof phRemoteDraw === 'function') requestAnimationFrame(() => { try { phRemoteDraw(); } catch (e) { console.error(e); } });
  if (state.mode === 'edit' || state.mode === 'themes') return renderInspector();
  if (state.vidLook === 'b') { if (rv && !state.vidTabWas) { state.vidTabWas = state.tab || 'Timers'; state.tab = 'Video'; } if (!rv && state.vidTabWas) { if (state.tab === 'Video') state.tab = state.vidTabWas; state.vidTabWas = null; } }      /* the Video tab opens by itself, and gives the tab back when the video is taken off */
  const tabs = ['Timers', 'Messages', 'Props', 'Macros', 'Stage', 'Audio', ...(voxReady() ? ['VoxLive'] : []), ...(state.vidLook === 'b' && rv ? ['Video'] : [])];
  if (!tabs.includes(state.tab)) state.tab = 'Timers';
  const dots = { Timers: DOC.timers.some(t => t.run), Messages: !!state.message || !!state.stageMsg, Props: state.propsOn.length > 0, Audio: state.audio.playing, VoxLive: !!state.vox, Video: !!(rv && rv.v.playing) };
  // The tab row with a picture for each tab, and VoxLive's tab named for what it does (the owner, 9 December: "change it from
  // voxlive into translation", "add some icons by each thing like timer"). Looks to choose from, ?tabs=a|b|c, and d (c with no pictures); without
  // the flag the row is as it was. The tab's own name (tab:VoxLive) is unchanged, only what is written on it.
  const look = state.tabLook, nm = t => look ? tabName(t) : t;
  $('tabs').className = 'tabs lv-tabs' + (look ? ' tl tl-' + (look === 'd' ? 'c tl-noi' : look) : '') + (state.tabLit ? ' tl-lit tl-lit-' + state.tabLit : '') + (state.tabLit === 'c' ? ' tl-small' : '');
  { const box = $('tabs'), have = [...box.querySelectorAll('button')];      // the same: switched, not drawn again, once they are the right keys
    const drawn = `${look}/${state.tabLit}`;      // …and drawn in this look: the first drawing comes before the look is known
    if (state.tabLit && box.dataset.look === drawn && have.length === tabs.length && have.every((b, n) => b.dataset.a === 'tab:' + tabs[n])) have.forEach((b, n) => { b.classList.toggle('on', tabs[n] === state.tab); const i = b.querySelector('i'); if (i) i.classList.toggle('lit', !!dots[tabs[n]]); });
    else { put('tabs', tabs.map((t, n) => html`<button class="${t === state.tab ? 'on' : ''}" data-a="tab:${t}" title="${nm(t)} (${keyText('⌥' + (n + 1))}, then 1 to 9 for what is in it)">${look ? html`${look === 'd' ? '' : html`<span class="ti">${TAB_ICON[t]}</span>`}<span class="tn">${nm(t)}</span>` : t}${state.tabLit ? html`<i class="${dots[t] ? 'lit' : ''}"></i>` : dots[t] ? html`<i></i>` : ''}<kbd class="kh">${keyText('⌥' + (n + 1))}</kbd></button>`));; box.dataset.look = drawn; } }
  keyFit();
  if (state.keepCards) return;
  put('tabbody', TAB[state.tab]());
  fitAll($('tabbody'));
  tabCut();
}
A.monitor = ([w]) => { state.monitor = w; state.monScreen = null; renderRight(); };
M.monPick = () => { const pick = sc => ({ t: sc.name + (sc.disconnected ? ' · not connected' : !sc.on ? ' · off' : ''), on: state.monScreen === sc.id, f: () => { state.monScreen = sc.id; state.monitor = sc.kind === 'Stage' ? 'Stage' : 'Audience'; renderRight(); } });
  const au = DOC.screens.filter(s => s.kind !== 'Stage'), sg = stageScreens();
  return [{ head: 'Audience' }, { t: 'What the room sees', on: !state.monScreen && state.monitor === 'Audience', f: () => A.monitor(['Audience']) }, ...au.map(pick), { sep: true }, { head: 'Stage' }, ...(sg.length > 1 ? [{ t: 'The first stage screen', on: !state.monScreen && state.monitor === 'Stage', f: () => A.monitor(['Stage']) }] : []), ...sg.map(pick)]; };
// The lamps that speak for the screens (the layer keys, Clear All, the lamp and the ring of the preview) change at the pace
// of the transition in use, so the desk does what the screen does (the owner, 9 December): Cut, at once; a dissolve of
// 0.4 s, over 0.4 s; of 1 s, over 1 s. Never slower than LAMP_MAX: past that a lamp half-lit for seconds would leave the
// operator unsure whether a key press was taken. The words (ON SCREEN, CLEAR) change at once, whatever the transition.
const LAMP_MAX = 2;
const lampTime = () => { const t = (state.on && state.on.tr) || (state.lastOff && state.lastOff.tr) || DOC.settings.transition || {}; return !t.kind || t.kind === 'Cut' ? 0 : Math.max(0, Math.min(LAMP_MAX, +t.time || 0)); };
// Names that do not fit their key (another language: "Temporizadores", "Сообщения"). The tab keys keep their four-and-three
// while every name fits; when one does not, the keys take the width their words need and wrap as they fall (three and
// four, say), never cutting a name. A layer key's name shrinks a little, to 8.5 pt at the least. Run after every drawing
// and whenever the words change (the language tool swaps them after the drawing).
const keyFit = () => { const tabs = $('tabs'); if (!tabs || !tabs.classList.contains('tl-small')) return;
  const cut = () => [...tabs.querySelectorAll('button')].some(b => { const t = b.querySelector('.tn'), i = b.querySelector('i'); if (!t) return false; const r = document.createRange(); r.selectNodeContents(t); const a = r.getBoundingClientRect(), k = b.getBoundingClientRect(); return a.left < k.left + 3 || a.right > (i ? i.getBoundingClientRect().left - 2 : k.right - 3); });
  tabs.classList.remove('tl-free'); if (cut()) tabs.classList.add('tl-free');
  document.querySelectorAll('#layers .layer .nm').forEach(n => { n.style.fontSize = ''; let s = parseFloat(getComputedStyle(n).fontSize); while (n.scrollWidth > n.clientWidth + 0.5 && s > 8.5) { s -= 0.5; n.style.fontSize = s + 'px'; } }); };
{ let due = 0; const later = () => { if (!due) due = requestAnimationFrame(() => { due = 0; keyFit(); }); }; addEventListener('resize', later);
  addEventListener('DOMContentLoaded', () => { for (const id of ['tabs', 'layers']) { const e = $(id); if (e) new MutationObserver(later).observe(e, { childList: true, characterData: true, subtree: true }); } later(); }); }
// Where the cards go on above or below what shows, the list says so: its heading stays put and the cards pass under it, and at
// the foot they fade out over the last 26 pt rather than being sliced through. The classes say which ends have more.
const tabCut = () => { const b = $('tabbody'); if (!b) return; if (!b.dataset.cut) { b.dataset.cut = '1'; b.addEventListener('scroll', tabCut, { passive: true }); addEventListener('resize', tabCut); }
  b.classList.toggle('nohead', !(b.firstElementChild && b.firstElementChild.matches('.lv-h')));      // no heading to pass under: the top fades as the foot does
  b.classList.toggle('more-above', b.scrollTop > 1); b.classList.toggle('more-below', b.scrollTop + b.clientHeight < b.scrollHeight - 1); };
A.tab = ([t]) => { const order = ['Timers', 'Messages', 'Props', 'Macros', 'Stage', 'Audio', 'VoxLive', 'Video'], was = order.indexOf(state.tab), now = order.indexOf(t), same = t === state.tab;
  state.tab = t; renderRight();
  // how what is under the tabs changes (?page=fade|slide|rise, to choose from): started by the click alone, over in 0.15 s,
  // and never in the way of the next click; not at all when the computer is set to reduce motion
  const b = $('tabbody'); if (!state.pageAnim || same || !b || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  b.classList.remove('pg-fade', 'pg-slide', 'pg-rise'); b.style.setProperty('--from', (now > was ? 14 : -14) + 'px'); void b.offsetWidth; b.classList.add('pg-' + state.pageAnim); };
const tabName = t => t === 'VoxLive' ? 'Translation' : t;
const TAB_ICON = { Timers: svg('M6.500 3.300a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM6.500 5.300v2l1.400 1M5.200 1.500h2.600', 1.2), Messages: svg('M2 2.500h9v6.500H6.200L3.700 11.200V9H2z', 1.2), Props: I.layers,
  Macros: svg('M7.300 1.500L3 7.300h3.200l-.600 4.200 4.400-5.800H6.800z', 1.2), Stage: I.monitor, Audio: I.note,
  VoxLive: svg('M1.500 3.500h5M4 2v1.500M5.600 3.500c-.400 2-1.800 3.600-3.800 4.600M2.600 5.200c.600 1.200 1.700 2.200 3 2.800M6.800 11.500l2.300-5.500 2.300 5.500M7.600 9.800h3', 1.2) };
A.clear = ([k]) => clear(k);
A.step = ([d]) => step(+d);
// Everything of the slide on screen at once, as after its last step
A.showAll = () => { const s = stepSays(); if (!s) return; state.build = s.of; renderMonitor(); };
A.test = ([k]) => { state.test = k; render(); };
A.toScreens = () => { state.mode = 'settings'; state.section = 'Screens'; render(); };      // where Option-Command-1, “Set up screens…” and the Screens menu now land
A.annVideo = ([what]) => { const r = rowVideo(); if (r && r.key === 'annVideo') videoDo(r.v, r.m, what); renderRight(); };      // a video announcement's own player
let TAB_VIDEO;
const vidEndAt = m => m.out || m.length;
const videoDo = (v, m, what) => { const lo = m.in || 0, hi = vidEndAt(m), to = d => { v.pos = Math.max(lo, Math.min(hi, v.pos + d)); };
  if (what === 'play') { if (!v.playing && v.pos >= hi) v.pos = lo; v.playing = !v.playing; }
  if (what === 'restart') v.pos = lo; if (what === 'fwd') to(10); if (what === 'back10') to(-10); if (what === 'fwd1') to(1); if (what === 'back1') to(-1);
  if (what === 'loop') { v.loop = !v.loop; m.end = v.loop ? 'loop' : 'stop'; } if (what === 'mute') v.mute = !v.mute; };
A.video = ([what]) => { const v = state.video, m = videoOn(); if (!m) return; videoDo(v, m, what); syncVideo(); renderRight(); };

// Deeper control of the playing video, three versions to choose from (?video=a|b|c; the owner, 9 December: "i will decide in
// the web desing versions you make"). All three add: the time left turns amber in the last 30 s and orange in the last 10;
// what happens at the end (Stop on the last picture, Clear the screen, Loop, go to the Next item); steps of 1 and 10 s both ways;
// the video's volume; and where it starts and ends (set from the place it is at).
//   a: more rows under the preview, only while a video plays (what is under them moves down)
//   b: a Video tab that opens by itself while a video plays; the row under the preview stays as it is
//   c: the row stays as it is; the settings are in the media's own menu
const VID_ENDS = [['stop', 'Stop', 'Stay on the last picture'], ['clear', 'Clear', 'Take the video off the screen'], ['loop', 'Loop', 'Start again from the beginning'], ['next', 'Next', 'Go to the next item']];
const vidEnd = (m, v) => m.end || (v.loop ? 'loop' : 'stop');
A.vidEnd = ([e]) => { const r = rowVideo(); if (!r) return; mutate(() => { r.m.end = e; }); r.v.loop = e === 'loop'; syncVideo(); renderRight(); };
A.vidFold = () => { state.vidOpen = !state.vidOpen; renderRight(); };      /* the operator folds the deeper rows away or out; it stays as left */
A.vidMark = ([w]) => { const r = rowVideo(); if (!r) return; mutate(() => { const m = r.m, at = Math.round(r.v.pos); if (w === 'in') m.in = at >= vidEndAt(m) ? 0 : at; if (w === 'out') m.out = at <= (m.in || 0) ? 0 : at; if (w === 'none') { m.in = 0; m.out = 0; } }); renderRight(); };
const vidDeep = (r, where) => { const { m, v, key } = r, end = state.mediaPl ? null : vidEnd(m, v), lvl = DOC.settings.sound.video.level, big = where === 'tab';
  return html`<div class="vd vd-${where}">
    ${!big && state.vidMore === 2 ? html`<div class="vd-row vd-file"><span class="cap">File</span><b title="${m.name}">${m.name}</b></div>` : html`<div class="vd-name"><i class="lamp ${v.playing ? 'run' : ''}"></i><b>${m.name}</b><span class="cap">${v.playing ? 'Playing' : v.pos >= vidEndAt(m) ? 'Ended' : 'Paused'}</span></div>`}
    ${!big && state.vidMore === 2 ? html`<div class="vd-row vd-line"><span class="cap">Gone</span><b class="mono" id="vGoneD">${mmss(Math.max(0, v.pos - (m.in || 0)))}</b><span class="cap vd-r">Length</span><b class="mono">${mmss(vidEndAt(m) - (m.in || 0))}</b></div>` : html`<div class="vd-clock"><span class="vd-t"><small>Gone</small><b class="mono" id="vGoneD">${mmss(Math.max(0, v.pos - (m.in || 0)))}</b></span><span class="vd-t vd-main"><small>Left</small><b class="mono" id="vLeftD">-${mmss(vidEndAt(m) - v.pos)}</b></span><span class="vd-t"><small>Length</small><b class="mono">${mmss(vidEndAt(m) - (m.in || 0))}</b></span></div>`}
    ${big ? html`<div class="vd-row vd-keys"><button class="vk wide" data-a="${key}:restart" data-ref="${m.id}">Start over</button><button class="vk big wide" data-a="${key}:play" data-ref="${m.id}">${v.playing ? I.pause : I.play}<span>${v.playing ? 'Pause' : 'Play'}</span></button><button class="vk wide ${v.mute ? '' : 'act'}" data-a="${key}:mute" data-ref="${m.id}">Sound ${v.mute ? 'off' : 'on'}</button></div>` : ''}
    ${end ? html`<div class="vd-row"><span class="cap">At the end</span><span class="vd-seg">${VID_ENDS.map(([e, name, why]) => html`<button class="vk wide ${end === e ? 'act' : ''}" data-a="vidEnd:${e}" data-ref="${m.id}" title="${why}">${name}</button>`)}</span></div>` : ''}
    <div class="vd-row vd-keys vd-steps"><span class="cap">Jump</span>${!big && state.vidMore === 2 ? html`<button class="vk wide vd-so" data-a="${key}:restart" data-ref="${m.id}" title="Back to where the video starts">Start</button>` : ''}<button class="vk wide" data-a="${key}:back10" data-ref="${m.id}">−10 s</button><button class="vk wide" data-a="${key}:back1" data-ref="${m.id}">−1 s</button><button class="vk wide" data-a="${key}:fwd1" data-ref="${m.id}">+1 s</button><button class="vk wide" data-a="${key}:fwd" data-ref="${m.id}">+10 s</button></div>
    <div class="vd-row">${big || state.vidMore === 2 ? html`<span class="cap">Volume</span>` : html`<button class="vk wide vd-snd ${v.mute ? '' : 'act'}" data-a="${key}:mute" data-ref="${m.id}" title="The video's sound, on or off"><i class="lamp ${v.mute ? '' : 'run'}"></i>Sound</button>`}<input type="range" class="${v.mute ? 'off' : ''}" data-i="soundLevel" min="0" max="100" value="${lvl}" style="--p:${lvl}%" aria-label="The video's volume"><span class="mono vd-pct" id="soundPct">${lvl}%</span></div>
    <div class="vd-row vd-trim"><span class="vd-pt"><small>Starts at</small><b class="mono">${mmss(m.in || 0)}</b></span><button class="vk wide" data-a="vidMark:in" data-ref="${m.id}" title="Start the video from where it is now, every time">Start here</button><span class="vd-pt"><small>Ends at</small><b class="mono">${mmss(vidEndAt(m))}</b></span><button class="vk wide" data-a="vidMark:out" data-ref="${m.id}" title="End the video where it is now, every time">End here</button>${m.in || m.out ? html`<button class="vk wide vd-x" data-a="vidMark:none" data-ref="${m.id}" title="The whole video again" aria-label="The whole video again">${I.x || '×'}</button>` : ''}</div>
  </div>`; };
/* A video input on screen (the owner, 11 December: "can it display something in the video preview below section? ... for ndi
   or video input i think it be better to have stats display so if needed they can click dropdown and see stats"). The same
   two fixed rows a playing video has: a row with why it has no picture, when the app says it has none, and a SOUND key; and a handle that says LIVE with
   the red lamp and opens what is known about the feed. Nothing to play, pause or seek: it is live. How loud its sound is, the
   app doesn't send, so no meter is drawn (24 December: the one here moved by itself). */
const INPUT_FPS = f => +((f || '').split('p')[1] || 0), INPUT_SIZE = f => ({ 1080: '1920 × 1080', 720: '1280 × 720', 2160: '3840 × 2160' })[(f || '').split('p')[0]] || '';
// since when it has had a picture: the app's word, on the app's clock, on a page that runs it; null when that isn't known
const inputSince = () => onApp() ? (state.inputNow && Number.isFinite(state.inputNow.since) ? state.inputNow.since : null) : state.inputAt || Date.now();
const inputSecs = () => { const at = inputSince(); return at == null ? 0 : Math.max(0, Math.floor(((onApp() ? serverNow() : Date.now()) - at) / 1000)); };
const inputRow = m => { const x = inputOf(m); return onApp() ? { ...x, live: x.up === 'showing' } : x; };      // a device showing its screen by AirPlay is named by the app; its picture is there when the app says so
const inputMuted = m => onApp() ? state.ndiMuted === true : !!m.mute;
const inputFrames = x => `${Math.round(inputSecs() * INPUT_FPS(x.fmt)).toLocaleString('en-US')} received · 0 dropped`;
A.inFold = () => { state.inOpen = !state.inOpen; renderRight(); };
A.inMute = () => { const m = state.mediaOn && mediaById(state.mediaOn); if (m) mutate(() => { m.mute = !m.mute; }); };
// (what the app doesn't send of a feed, its size, speed and losses, a page that runs the app doesn't show)
const inputDeep = ({ m, x }) => { const lvl = !onApp() ? DOC.settings.sound.video.level : x.up && Number.isFinite(state.inputNow.volume) ? state.inputNow.volume : null, row = (cap, val, id) => html`<div class="vd-row in-stat"><span class="cap">${cap}</span><b class="mono" ${id ? { id } : null}>${val}</b></div>`;
  return html`<div class="vd vd-pre in-deep">
    ${row('Source', onApp() ? [x.from, x.name].filter(Boolean).join(' · ') : x.kind === 'ndi' ? x.id : `${x.from.replace(' · ', ', ')} (${x.plug})`)}
    ${onApp() ? (x.gone ? row('Signal', x.gone) : '') : html`${row('Signal', x.live ? `${INPUT_SIZE(x.fmt)} · ${INPUT_FPS(x.fmt)} a second` : x.gone || 'No signal: nothing is plugged in, or the camera is off')}
    ${x.live ? html`${row('On screen', mmss(inputSecs()), 'inTime')}${row('Pictures', inputFrames(x), 'inFrames')}
      ${x.kind === 'ndi' ? row('Network', '38 ms behind · 92 Mbit a second') : row('Colour', '10-bit 4:2:2')}
      ${row('Sound', '2 channels · 48 kHz')}` : ''}`}
    ${lvl == null ? '' : html`<div class="vd-row"><span class="cap">Volume</span><input type="range" class="${inputMuted(m) ? 'off' : ''}" data-i="soundLevel" min="0" max="100" value="${lvl}" style="--p:${lvl}%" aria-label="This input’s volume"><span class="mono vd-pct" id="soundPct">${lvl}%</span></div>`}
  </div>`; };
TAB_VIDEO = () => { const r = rowVideo(); return html`<div class="lv-h"><span class="cap">Video</span></div>${r ? html`<div class="card vd-plate">${vidDeep(r, 'tab')}</div>` : html`<div class="empty">No video is playing.</div>`}`; };

/* ───────── the tabs ───────── */
const TAB = {}; TAB.Video = () => TAB_VIDEO();
// On a page that runs the app nothing is offered that is done at the computer: no + (but for an audio playlist, which a Room box
// takes: it says where it is done elsewhere), no ⋯ with nothing in it, and a card whose settings can't be kept doesn't open.
const head = (label, action, extra = '') => html`<div class="lv-h"><span class="cap">${label}</span>${extra}${onApp() && !(action === 'audioNew' && atBox()) ? '' : html`<button class="iconbtn" data-a="${action}" title="New">${I.plus}</button>`}</div>`;
const cardOpens = (a, open) => onApp() ? {} : { 'data-a': a, role: 'button', tabindex: '0', 'aria-expanded': String(open) };
const more = (kind, id) => !hasMenu(kind) ? '' : html`<button class="iconbtn lv-more" data-a="menu:${kind},${id}" aria-label="More">${I.more}</button>`;

// The computer's clock decides how a time of day is shown and read: 24-hour (19:15) or 12-hour (7:15 PM). ?clock=12 or
// ?clock=24 shows either on any computer. A time is kept as 24-hour HH:MM whichever way it is shown.
const clock12 = () => { const c = new URLSearchParams(location.search).get('clock'); return c ? c === '12' : !!new Intl.DateTimeFormat(undefined, { hour: 'numeric' }).resolvedOptions().hour12; };
const tmShow = at => { const [h, m] = String(at || '11:00').split(':').map(Number); return clock12() ? `${h % 12 || 12}:${two(m)} ${h < 12 ? 'AM' : 'PM'}` : `${two(h)}:${two(m)}`; };
const timerSays = t => t.kind === 'down' ? `Counts down from ${fmt(t.start).replace(/^00:/, '')}` : t.kind === 'to' ? t.description || `Counts down to ${tmShow(t.at)}` : 'Counts up';
// A click on a timer's card opens its settings under it, and a second click folds them away (the app, dev.33; the owner again,
// 9 December: "clicking on the plate should bring the drop down to edit the timer"). The card's own keys (Reset, Start, ⋯)
// do only their own thing. One timer open at a time. The rows are the app's own (live_tabs.rs, timer_settings): Name, Counts,
// then Length, or Time, or From and Stops at, then Runs over. No Done key (the owner, 9 December: a click on the card folds them away). What is typed is kept as it is typed; there is no Save.
const tmSecs = v => String(v).split(':').map(x => parseInt(x, 10) || 0).reduce((a, x) => a * 60 + x, 0);
const timerHome = t => t.kind === 'down' ? t.start || 0 : t.kind === 'to' ? secondsTo(t.at || '11:00') : t.from || 0;
// The heading and its + stay (the owner tried the tab without them, with an add card at the end, and put them back: "it looks better").
TAB.Timers = () => html`${head('Timers', 'timerEdit')}${DOC.timers.map(t => { const open = state.timerOpen === t.id, set = k => `timerSet:${t.id},${k}`;
  const row = (cap, inner, hint) => html`<label class="tm-row" title="${hint}"><span class="cap">${cap}</span>${inner}</label>`;
  return html`<div class="card tm-card ${t.run ? 'run' : ''} ${open ? 'open' : ''} ${t.over ? 'over' : ''}" ${cardOpens(`timerOpen:${t.id}`, open)}><div class="t" title="${timerSays(t)}"><b>${t.name}</b></div>
  <span class="time mono" data-time="${t.id}">${fmt(t.left)}</span><button class="iconbtn" data-a="timer:reset,${t.id}" aria-label="Reset">${I.reset}</button><button class="iconbtn" data-a="timer:run,${t.id}" aria-label="Start or stop">${t.run ? I.pause : I.play}</button>${more('timer', t.id)}</div>${open ? html`<div class="tm-fold ${state.timerAnim === t.id ? 'unfold' : ''}">
    ${row('Name', html`<input class="field" data-c="${set('name')}" value="${t.name}">`, 'This timer’s name, as messages and the stage use it.')}
    <div class="tm-row" title="How this timer counts: down from a time, down to a time of day, or up."><span class="cap">Counts</span><button class="field tm-pick" data-a="menu:timerKind,${t.id}" aria-haspopup="menu"><span>${TIMER_KINDS.find(k => k[0] === t.kind)[1]}</span>${I.chev}</button></div>
    ${t.kind === 'down' ? row('Length', html`<input class="field mono" data-c="${set('start')}" value="${fmt(t.start || 0)}" placeholder="00:05:00">`, 'How long it counts down for: hours, minutes and seconds.')
      : t.kind === 'to' ? html`<div class="tm-row" title="The time of day it counts down to."><span class="cap">Time</span><span class="tm-time"><input class="field mono" data-c="${set('at')}" value="${tmShow(t.at)}" placeholder="${tmShow('11:00')}" aria-label="Time"><button class="tm-clock" data-a="timerClock:${t.id}" aria-label="Choose the time" aria-haspopup="dialog">${I.addLinked}</button></span></div>`
      : html`${row('From', html`<input class="field mono" data-c="${set('from')}" value="${fmt(t.from || 0)}" placeholder="00:00:00">`, 'The time it starts counting up from.')}${row('Stops at', html`<input class="field mono" data-c="${set('end')}" value="${t.end == null ? '' : fmt(t.end)}" placeholder="Never">`, 'The time it stops at. Empty, it never stops.')}`}
    <div class="tm-row tm-over" title="Go on counting past the end, so a running-over shows."><span class="tm-what"><b>Runs over</b><small>Counts on past the end</small></span><span class="tm-rock" role="group" aria-label="Runs over"><button class="${t.over ? '' : 'on'}" data-a="timerOver:${t.id},off" aria-pressed="${!t.over}">Off</button><button class="${t.over ? 'on' : ''}" data-a="timerOver:${t.id},on" aria-pressed="${!!t.over}"><i></i>On</button></span></div></div>` : ''}`; })}`;
A.timerOpen = ([id]) => { const opening = state.timerOpen !== id; state.timerOpen = opening ? id : null; state.timerAnim = opening ? id : null; renderRight(); state.timerAnim = null; };
A.timerOver = ([id, to]) => mutate(() => { const t = byId(DOC.timers, id); t.over = to ? to === 'on' : !t.over; });
// A time of day, typed any sensible way (10:30, 1030, 10.30, 7 pm, 7:15pm), kept as 24-hour HH:MM; nonsense is not taken.
const tmAt = v => { const m = /^\s*(\d{1,2})(?:[:.]?(\d{2}))?\s*([ap])?\.?m?\.?\s*$/i.exec(String(v)); if (!m) return null; let h = +m[1]; const mi = +(m[2] || 0);
  if (m[3]) { if (h < 1 || h > 12) return null; h = h % 12 + (/p/i.test(m[3]) ? 12 : 0); } return h > 23 || mi > 59 ? null : `${two(h)}:${two(mi)}`; };
// The time's own pad, in place of the system's time picker (the owner, 9 December: "that dropdown needs to be customized to
// look good"): a small plate under the field with the hour and the minute each in a window, and a key above and below each
// to step it (the minute by five). Every step is kept at once. A click elsewhere or Escape puts it away.
const tmPadEl = () => document.getElementById('tmpad') || (() => { const e = document.createElement('div'); e.id = 'tmpad'; e.hidden = true; e.setAttribute('role', 'dialog'); e.setAttribute('aria-label', 'Time'); document.body.appendChild(e); return e; })();
const tmPadDraw = () => { const e = tmPadEl(), t = byId(DOC.timers, state.timerPad); if (!t || state.timerOpen !== t.id || t.kind !== 'to') { state.timerPad = null; e.hidden = true; return; }
  const [h, m] = (t.at || '11:00').split(':'), tw = clock12(), col = (part, v, what) => html`<span class="tp-col"><button class="tp-key" data-a="timerPad:${part},1" aria-label="${what} up">${I.chev}</button><span class="tp-num mono">${v}</span><button class="tp-key" data-a="timerPad:${part},-1" aria-label="${what} down">${I.chev}</button><span class="cap">${what}</span></span>`;
  // on a 12-hour clock the hour reads 1 to 12, and AM and PM are two keys, the one in use held down
  put(e, col('h', tw ? String(+h % 12 || 12) : h, 'Hour'), html`<span class="tp-sep mono">:</span>`, col('m', m, 'Minute'),
    tw ? html`<span class="tp-ap" role="group" aria-label="AM or PM"><button class="${+h < 12 ? 'on' : ''}" data-a="timerPad:ap,am" aria-pressed="${+h < 12}">AM</button><button class="${+h >= 12 ? 'on' : ''}" data-a="timerPad:ap,pm" aria-pressed="${+h >= 12}">PM</button></span>` : '');
  const f = document.querySelector('.tm-time'); if (!f) { state.timerPad = null; e.hidden = true; return; }
  e.hidden = false; const r = f.getBoundingClientRect(), w = e.offsetWidth, ht = e.offsetHeight;
  e.style.left = Math.max(8, Math.min(innerWidth - w - 8, r.right - w)) + 'px'; e.style.top = (r.bottom + 6 + ht > innerHeight - 8 ? r.top - ht - 6 : r.bottom + 6) + 'px'; };
A.timerClock = ([id]) => { state.timerPad = state.timerPad === id ? null : id; tmPadDraw(); };
A.timerPad = ([part, d]) => { const t = byId(DOC.timers, state.timerPad); if (!t) return; let [h, m] = (t.at || '11:00').split(':').map(Number);
  if (part === 'ap') h = h % 12 + (d === 'pm' ? 12 : 0); else if (part === 'h') h = (h + +d + 24) % 24; else { m = +d > 0 ? Math.floor(m / 5) * 5 + 5 : Math.ceil(m / 5) * 5 - 5; if (m >= 60) { m = 0; h = (h + 1) % 24; } if (m < 0) { m = 55; h = (h + 23) % 24; } }
  C.timerSet(`${two(h)}:${two(m)}`, [t.id, 'at']); tmPadDraw(); };
document.addEventListener('mousedown', e => { if (state.timerPad && !e.target.closest('#tmpad, .tm-clock')) { state.timerPad = null; tmPadEl().hidden = true; } }, true);
document.addEventListener('keydown', e => { if (e.key === 'Escape' && state.timerPad) { state.timerPad = null; tmPadEl().hidden = true; } }, true);
// Every choice in the column is made the same way as Counts: a field with a chevron that opens the app's own menu under it,
// the one in use ticked. The system's drop-down is not used anywhere in the column (the owner, 9 December).
const PICKS = {};
const lvPick = (name, label, list, now) => { const opts = list.map(x => Array.isArray(x) ? x : [x, x]); PICKS[name] = { opts, now };
  const cur = opts.find(o => String(o[0]) === String(now)) || opts[0]; return html`<button class="field tm-pick lv-pick" data-a="menu:lvPick,${name}" data-pick="${name}" data-v="${cur ? cur[0] : ''}" aria-label="${label}" aria-haspopup="menu"><span>${cur ? cur[1] : ''}</span>${I.chev}</button>`; };
M.lvPick = ([name]) => PICKS[name].opts.map(([v, t]) => ({ t: String(t), on: String(v) === String(PICKS[name].now), f: () => { C[name](String(v)); renderRight(); } }));
// Counts is the app's own menu, not the system's drop-down (the owner, 9 December): it opens under its field, ticks the kind in use.
const TIMER_KINDS = [['down', 'Down from a length'], ['to', 'Down to a time of day'], ['up', 'Up']];
M.timerKind = ([id]) => TIMER_KINDS.map(([v, name]) => ({ t: name, on: byId(DOC.timers, id).kind === v, f: () => C.timerSet(v, [id, 'kind']) }));
C.timerSet = (v, [id, key]) => mutate(() => { const t = byId(DOC.timers, id); if (!t) return;
  if (key === 'name') { if (v.trim()) t.name = v.trim(); return; }
  if (key === 'kind') { if (t.kind === v) return; t.kind = v; if (v === 'down' && !t.start) t.start = 300; if (v === 'to' && !t.at) t.at = '11:00'; t.run = false; t.left = timerHome(t); return; }      // a new kind starts from its beginning, stopped, as the app resets it
  if (key === 'at') t.at = tmAt(v) || t.at || '11:00'; else if (key === 'end') t.end = v.trim() ? tmSecs(v) : null; else t[key] = tmSecs(v);
  if (!t.run && key !== 'end') t.left = timerHome(t); });
// Start, Pause and Reset change their own card where it stands: the key that was pressed is still the same key when it comes
// back up (so it springs back, and does not blink), its mark changes, and the card's lamp and readout light or go dark
// gradually. The rest of the column is brought up to date around it; only the cards are not drawn again.
A.timer = ([what, id], el) => { const t = byId(DOC.timers, id); if (what === 'run') t.run = !t.run; else { t.left = timerHome(t); t.run = false; }
  const card = el && el.closest && el.closest('.tm-card'), go = card && card.querySelector('[data-a^="timer:run"]'), time = card && card.querySelector('.time');
  if (!card || !go || !time) return renderRight();
  card.classList.toggle('run', !!t.run); put(go, t.run ? I.pause : I.play); time.textContent = fmt(t.left);
  state.keepCards = true; renderRight(); state.keepCards = false; };
const secondsTo = at => { const [h, m] = at.split(':').map(Number), now = new Date(), then = new Date(now); then.setHours(h, m, 0, 0); return Math.max(0, Math.round((then - now) / 1000)); };
// + and ⋯ › Edit… open the same fold; the window that used to ask for a timer's name and length is gone (the owner, 9 December:
// "that edit popup shoudnt exist, it should be the dropdown, that should be the edit"). A new timer is made at once, named
// Timer, Timer 2, … as the app names it, counting down from five minutes, with its fold open and its name ready to type over.
A.timerEdit = ([id]) => { if (id) return A.timerOpen([id]);
  const taken = n => DOC.timers.some(t => t.name === n); let name = 'Timer'; for (let n = 2; taken(name); n++) name = `Timer ${n}`;
  const t = { id: newId('tm'), name, kind: 'down', start: 300, left: 300, run: false };
  mutate(() => { DOC.timers.push(t); }); state.timerOpen = t.id; state.timerAnim = t.id; renderRight(); state.timerAnim = null;
  const f = document.querySelector('.tm-fold input'); if (f) { f.focus(); f.select(); } };
// ⋯ on a card holds only what is done to the whole item and is not on the card or in its fold: Duplicate and Delete, plus at
// most one thing that belongs nowhere else (the owner, 9 December: "some have too much things and it makes it complext").
M.timer = ([id]) => { const t = byId(DOC.timers, id); return [{ t: 'Duplicate', f: () => mutate(() => { DOC.timers.push({ ...clone(t), id: newId('tm'), name: t.name + ' copy', run: false }); }) },
  { t: 'Delete', f: () => mutate(() => { DOC.timers = DOC.timers.filter(t => t.id !== id); if (state.timerOpen === id) state.timerOpen = null; }) }]; };

// Messages. First a plate to type a message and show it, there and then (the owner, 9 December: "dont we the operatiors just
// want to type the message?"). Under it the saved ones, for the few that come back every week; a click on a saved card folds
// its settings out below it, as a timer's do ("it should dropdown to edit the text, there should be no popup for edit").
const MSG_LOOKS = ['Band', 'Box', 'Lower third'];
const quickMsg = () => DOC.messages.find(m => m.quick);
// What the message field shows, for the screens ('quick') and the stage: the words typed and not taken yet, else those that are up, else those the app took
// last, so that they can be sent again once they are off. Typed words count as taken when the app says yes to them, or says that they are up.
const msgField = (to, up) => state[to + 'Draft'] || up || state[to + 'Sent'] || '';
const msgTaken = (to, text) => { if (text && state[to + 'Draft'] === text) { state[to + 'Draft'] = ''; state[to + 'Sent'] = text; } };
const msgCard = (says, text, key) => html`<div class="card tm-card shown lv-stage-up"><div class="t"><b data-say>${says}</b><span>${text}</span></div>${key || ''}</div>`;
// The words that are up, while others stand in the field
const msgOver = () => { const st = state.msgTo === 'stage', m = quickMsg(), up = st ? state.stageMsg : m && state.message === m.id ? m.text : ''; return up && msgField(st ? 'stage' : 'quick', up).trim() !== up.trim() ? msgCard(st ? 'On stage' : 'On screen', up) : ''; };
const msgTyped = (to, v) => { state[to + 'Draft'] = v; state[to + 'Sent'] = ''; const box = $('msgOver'), over = msgOver(); if (box) { box.hidden = !over; put(box, over); } };
TAB.Messages = () => { const qm = quickMsg(), qOn = !!qm && state.message === qm.id, saved = DOC.messages.filter(m => !m.quick);
  const row = (cap, inner, hint) => html`<label class="tm-row" title="${hint}"><span class="cap">${cap}</span>${inner}</label>`;
  const card = m => { const open = state.msgOpen === m.id, set = k => `messageSet:${m.id},${k}`;
    return html`<div class="card ${state.tabLook ? 'tm-card' : ''} ${state.message === m.id ? 'shown' : ''} ${open ? 'open' : ''}" ${state.tabLook ? cardOpens(`messageOpen:${m.id}`, open) : {}}><div class="t"><b>${m.name}</b><span>${m.text}${messageNoTimer(m) ? html` · <i class="say" data-say>There is no such timer</i>` : ''}${m.leaves ? html` · <i class="say" data-say>${'leaves after ' + m.leaves + 's'}</i>` : ''}${m.look ? html` · <i class="say" data-say>${m.look}</i>` : ''}</span></div>
  <button class="btn" data-a="message:${m.id}">${sw(state.message === m.id, 'Hide', 'Show')}</button>${more('message', m.id)}</div>${open ? html`<div class="tm-fold ${state.msgAnim === m.id ? 'unfold' : ''}">
    ${row('Name', html`<input class="field" data-c="${set('name')}" value="${m.name}">`, 'This message’s name, in the list and in macros.')}
    ${row('Words', html`<input class="field" data-c="${set('text')}" value="${m.text}">`, 'What the screens say. {Clock} is the time; {Timer: Name} is a timer.')}
    <div class="tm-row" title="How the message is drawn on the screens."><span class="cap">Look</span><button class="field tm-pick" data-a="menu:messageLook,${m.id}" aria-haspopup="menu"><span>${m.look}</span>${I.chev}</button></div>
    <div class="tm-row tm-over" title="Take the message off by itself after some seconds. Off, it stays until you hide it."><span class="tm-what"><b>Leaves by itself</b><small>${m.leaves ? 'After these seconds' : 'Stays until you hide it'}</small></span>${m.leaves ? html`<input class="field mono lv-secs" data-c="${set('leaves')}" value="${m.leaves}" aria-label="Seconds">` : ''}<span class="tm-rock" role="group" aria-label="Leaves by itself"><button class="${m.leaves ? '' : 'on'}" data-a="messageLeaves:${m.id},off" aria-pressed="${!m.leaves}">Off</button><button class="${m.leaves ? 'on' : ''}" data-a="messageLeaves:${m.id},on" aria-pressed="${!!m.leaves}"><i></i>On</button></span></div></div>` : ''}`; };
  if (!state.tabLook) return html`${head('Messages', 'messageEdit')}${saved.map(card)}`;
  // one plate, two places it can go: the screens, or the stage. Each keeps its own message, and both can be up together;
  // the lamp on each of the two keys says which is up.
  const st = state.msgTo === 'stage', on = st ? !!state.stageMsg : qOn, anyStage = stageScreens().length > 0;
  return html`<div class="card lv-smsg ${on ? 'shown' : ''}"><div class="lv-smsg-h"><span class="cap">Message</span><span class="lv-smsg-on">${on ? (st ? 'On stage' : 'On screen') : ''}</span></div>
      ${anyStage ? html`<div class="tm-rock lv-to" role="group" aria-label="Where the message goes"><button class="${st ? '' : 'on'} ${qOn ? 'lit' : ''}" data-a="msgTo:screens" aria-pressed="${!st}"><i></i>Screens</button><button class="${st ? 'on' : ''} ${state.stageMsg ? 'lit' : ''}" data-a="msgTo:stage" aria-pressed="${st}"><i></i>Stage</button></div>` : ''}
      ${st ? html`<input class="field" id="stageMsg" placeholder="A note for the people on stage" value="${msgField('stage', state.stageMsg)}" data-i="stageDraft" data-enter="stageMsg:show">` : html`<input class="field" id="quickMsg" placeholder="Type a message for the screens" value="${msgField('quick', qOn && qm.text)}" data-i="quickDraft" data-enter="messageQuick:show"><small class="lv-none" id="quickNone" ${{ hidden: !messageNoTimer({ text: msgField('quick', qOn && qm.text) }) }}>There is no such timer</small>`}
      <div class="lv-smsg-k"><button class="btn" data-a="${st ? 'stageMsg' : 'messageQuick'}:show">${sw(on, 'Change it', 'Show')}</button><button class="btn" data-a="${st ? 'stageMsg' : 'messageQuick'}:clear" ${{ disabled: !on }}>Take off</button></div></div>
    <div id="msgOver" ${{ hidden: !msgOver() }}>${msgOver()}</div>
    ${state.stageMsg && !st ? msgCard('On stage', state.stageMsg, html`<button class="btn" data-a="stageMsg:clear">Take off</button>`) : ''}
    ${head('Saved', 'messageEdit')}${saved.map(card)}`; };
A.message = ([id]) => { if (state.message === id) { state.message = null; render(); } else showMessage(id); };
// the typed message: shown as it stands in the field, kept only until the next one is typed
A.messageQuick = ([what]) => { const f = $('quickMsg'), text = f ? f.value.trim() : ''; let m = quickMsg();
  if (what === 'clear') { if (m && state.message === m.id) state.message = null; state.quickDraft = ''; return render(); }
  if (!text) return; if (!m) { m = { id: newId('msg'), name: 'Typed message', text, leaves: 0, look: 'Band', quick: true }; DOC.messages.push(m); } else m.text = text;
  state.quickDraft = ''; showMessage(m.id); };
A.msgTo = ([to]) => { state.msgTo = to; renderRight(); const f = $(to === 'stage' ? 'stageMsg' : 'quickMsg'); if (f) f.focus(); };
A.messageOpen = ([id]) => { const opening = state.msgOpen !== id; state.msgOpen = opening ? id : null; state.msgAnim = opening ? id : null; renderRight(); state.msgAnim = null; };
C.messageSet = (v, [id, key]) => mutate(() => { const m = byId(DOC.messages, id); if (!m) return;
  if (key === 'name') m.name = v.trim() || m.name; if (key === 'text') m.text = v; if (key === 'leaves') m.leaves = Math.max(1, Math.round(+v) || m.leaves || 15); });
A.messageLeaves = ([id, to]) => mutate(() => { const m = byId(DOC.messages, id); m.leaves = to === 'on' ? m.leaves || 15 : 0; });
M.messageLook = ([id]) => MSG_LOOKS.map(l => ({ t: l, on: byId(DOC.messages, id).look === l, f: () => mutate(() => { byId(DOC.messages, id).look = l; }) }));
// + makes a message at once and opens its settings with the name ready to type over; with an id it opens that one's settings
A.messageEdit = ([id]) => { if (id) return A.messageOpen([id]);
  const taken = n => DOC.messages.some(m => m.name === n); let name = 'Message'; for (let n = 2; taken(name); n++) name = `Message ${n}`;
  const m = { id: newId('msg'), name, text: '', leaves: 0, look: 'Band' }; mutate(() => { DOC.messages.push(m); }); state.msgOpen = m.id; state.msgAnim = m.id; renderRight(); state.msgAnim = null;
  const f = document.querySelector('.tm-fold input'); if (f) { f.focus(); f.select(); } };
M.message = ([id]) => { const m = byId(DOC.messages, id); return [{ t: 'Duplicate', f: () => mutate(() => { DOC.messages.push({ ...clone(m), id: newId('msg'), name: m.name + ' copy' }); }) },
  { t: 'Delete', f: () => mutate(() => { DOC.messages = DOC.messages.filter(x => x.id !== id); if (state.message === id) state.message = null; }) }]; };

TAB.Props = () => html`${head('Props', 'propNew')}${DOC.props.map(p => { const open = state.propOpen === p.id, on = state.propsOn.includes(p.id);
  return html`<div class="card ${state.tabLook ? 'tm-card' : ''} ${on ? 'shown' : ''} ${open ? 'open' : ''}" ${state.tabLook ? cardOpens(`propOpen:${p.id}`, open) : {}}><div class="lv-pthumb thumb">${slideHTML({ objects: p.objects }, { raw: true })}</div><div class="t"><b>${p.name}</b><span data-say>${p.clears ? `Clears itself after ${p.clears}s` : 'Stays until taken off'}</span></div>
  <button class="btn" data-a="prop:${p.id}">${sw(on, 'Hide', 'Show')}</button>${more('prop', p.id)}</div>${open ? html`<div class="tm-fold ${state.propAnim === p.id ? 'unfold' : ''}">
    <label class="tm-row" title="This prop’s name, in the list and in macros."><span class="cap">Name</span><input class="field" data-c="propSet:${p.id},name" value="${p.name}"></label>
    <div class="tm-row" title="A prop is drawn like a slide, in the editor."><span class="cap">Design</span><button class="btn lv-foldkey" data-a="propEdit:${p.id}">Open in the editor</button></div>
    <div class="tm-row" title="Make the prop from a picture in the media, without the editor."><span class="cap">Picture</span><button class="field tm-pick" data-a="menu:propPic,${p.id}" aria-haspopup="menu"><span>${(p.objects.length === 1 && p.objects[0].kind === 'image' && (byId(DOC.media, p.objects[0].media) || {}).name) || 'Made in the editor'}</span>${I.chev}</button></div>
    <div class="tm-row tm-over" title="Take the prop off by itself after some seconds. Off, it stays until you hide it."><span class="tm-what"><b>Clears itself</b><small>${p.clears ? 'After these seconds' : 'Stays until you hide it'}</small></span>${p.clears ? html`<input class="field mono lv-secs" data-c="propSet:${p.id},clears" value="${p.clears}" aria-label="Seconds">` : ''}<span class="tm-rock" role="group" aria-label="Clears itself"><button class="${p.clears ? '' : 'on'}" data-a="propClears:${p.id},off" aria-pressed="${!p.clears}">Off</button><button class="${p.clears ? 'on' : ''}" data-a="propClears:${p.id},on" aria-pressed="${!!p.clears}"><i></i>On</button></span></div></div>` : ''}`; })}`;
A.propOpen = ([id]) => { const opening = state.propOpen !== id; state.propOpen = opening ? id : null; state.propAnim = opening ? id : null; renderRight(); state.propAnim = null; };
C.propSet = (v, [id, key]) => mutate(() => { const p = byId(DOC.props, id); if (!p) return; if (key === 'name') p.name = v.trim() || p.name; if (key === 'clears') p.clears = Math.max(1, Math.round(+v) || p.clears || 30); });
A.propClears = ([id, to]) => mutate(() => { const p = byId(DOC.props, id); p.clears = to === 'on' ? p.clears || 30 : 0; });
M.propPic = ([id]) => { const p = byId(DOC.props, id), pics = DOC.media.filter(m => !m.video && !m.deck); return pics.length ? pics.map(m => ({ t: m.name, on: p.objects.length === 1 && p.objects[0].media === m.id, f: () => mutate(() => { p.objects = [obj('image', m.name, { media: m.id, frame: { x: 1420, y: 60, w: 440, h: 248 } })]; }) })) : [{ t: 'No pictures yet', dim: true, f: () => {} }]; };
A.prop = ([id]) => { const p = byId(DOC.props, id); state.propsOn.includes(id) ? state.propsOn.splice(state.propsOn.indexOf(id), 1) : state.propsOn.push(id); p.left = p.clears || 0; render(); };
A.propNew = () => { const name = freshName(DOC.props, 'Prop'), p = { id: newId('prop'), name, clears: 0, objects: [obj('text', 'Text', { text: name, frame: { x: 120, y: 860, w: 900, h: 140 }, style: { size: 60, align: 'left' } })] };
  mutate(() => { DOC.props.push(p); }); state.propOpen = p.id; state.propAnim = p.id; renderRight(); state.propAnim = null; nameReady('.tm-fold input'); };
A.propEdit = ([id]) => editOther('prop', id);
M.prop = ([id]) => { const p = byId(DOC.props, id); return [{ t: 'Edit in the Editor', f: () => editOther('prop', id) },
  { t: 'Duplicate', f: () => mutate(() => { DOC.props.push({ ...clone(p), id: newId('prop'), name: p.name + ' copy' }); }) },
  { t: 'Delete', f: () => mutate(() => { DOC.props = DOC.props.filter(x => x.id !== id); state.propsOn = state.propsOn.filter(x => x !== id); }) }]; };

const macroChoices = () => [...['all', 'slide', 'media', 'props', 'messages', 'audio', 'announcements'].map(w => ({ do: 'clear', what: w })), ...DOC.messages.map(x => ({ do: 'message', what: 'show', name: x.name })), { do: 'message', what: 'hide' },
  ...DOC.props.flatMap(p => [{ do: 'prop', what: 'show', name: p.name }, { do: 'prop', what: 'hide', name: p.name }]), ...DOC.timers.flatMap(t => ['start', 'stop', 'reset'].map(w => ({ do: 'timer', what: w, name: t.name }))),
  { do: 'audience', on: true }, { do: 'audience', on: false }, ...DOC.songs.map(s => ({ do: 'song', id: s.id })), ...DOC.media.map(x => ({ do: 'media', id: x.id })), ...DOC.songs.map(s => ({ do: 'ann', id: s.id })), ...DOC.versions.flatMap(v => [{ do: 'version', id: v.id }, { do: 'version', id: v.id, keep: true }]), { do: 'version', id: null }];
// A macros file that couldn't be read is left alone and this part is read-only until the next start (spec 9ed371d): nothing
// is lost, nothing is saved over it, and the list says so in place of the macros
const brokenFile = k => !!(DOC.settings.broken && DOC.settings.broken[k]);
const brokenCard = (title, file, line) => html`<div class="lv-broken"><b>${title}</b><span>${file} couldn’t be read, so it is left as it was: nothing in it is lost.</span><span>${line}</span><button class="btn sm" data-a="say:The file is shown in its folder">Show the File</button></div>`;
A.macroBroken = () => refuse('Macros can’t be added until SoftPresenter starts again: its macros file couldn’t be read');
TAB.Macros = () => brokenFile('macros') ? html`${head('Macros', 'macroBroken')}${brokenCard('Your macros couldn’t be read', 'macros.json', 'Until SoftPresenter starts again, macros can’t be run, added or changed here.')}` : html`${head('Macros', 'macroNew')}${DOC.macros.map(m => { const open = state.macroOpen === m.id, steps = m.appSteps ? m.appSteps.map(t => ({ text: t })) : m.steps.map(s => ({ text: stepText(s), gone: stepGone(s), why: stepWhy(s), unknown: s.do === 'unknown' }));
  return html`<div class="lv-macro ${open ? 'open' : ''}" style="--c:${m.color}"><div class="lv-macro-h" ${state.tabLook ? { 'data-a': `macroOpen:${m.id}`, role: 'button', tabindex: '0', 'aria-expanded': String(open) } : {}}><div class="t"><b>${m.name}</b><span>${`${steps.length} step${steps.length === 1 ? '' : 's'}`}${m.atStart ? html` · <i class="say">when SoftPresenter opens</i>` : ''}</span></div>
      <button class="btn lv-run" data-a="macro:${m.id}" title="Run this macro now">${I.play} Run</button>${state.tabLook ? '' : html`<button class="iconbtn" data-a="macroOpen:${m.id}" title="Its steps" aria-label="Steps"><span class="sc-chev">${I.chev}</span></button>`}${more('macro', m.id)}</div>
    ${!open ? '' : html`<div class="lv-steps">${state.tabLook && !m.appSteps ? html`<div class="lv-macname"><input class="field" data-c="macroName:${m.id}" value="${m.name}" aria-label="Name" title="This macro’s name"><button class="lv-swatch" data-a="menu:macroColour,${m.id}" aria-label="Colour" title="This macro’s colour" aria-haspopup="menu"><i style="background:${m.color}"></i></button></div>` : ''}${state.tabLook ? '' : html`<div class="lv-atstart"><span><b>Run when SoftPresenter opens</b><span class="sub">Audience screens off here takes effect before any screen draws, so the audience screens never flash on</span></span>${state.tabLook ? html`<span class="tm-rock" role="group" aria-label="Run when SoftPresenter opens"><button class="${m.atStart ? '' : 'on'}" data-a="macroAtStart:${m.id},off" aria-pressed="${!m.atStart}">Off</button><button class="${m.atStart ? 'on' : ''}" data-a="macroAtStart:${m.id},on" aria-pressed="${!!m.atStart}"><i></i>On</button></span>` : onoff(m.atStart, `macroAtStart:${m.id}`)}</div>`}${steps.length ? steps.map((s, n) => m.appSteps ? html`<div class="lv-step"><span class="mono sub">${n + 1}</span><span class="t">${s.text}</span></div>` : html`<div class="lv-step" draggable="true" data-drag="step:${m.id},${n}"><span class="mono sub">${n + 1}</span>${s.unknown ? html`<span class="t lv-stept gone lv-stepnew"><span class="lv-steptx"><span>${s.text}</span><span class="lv-stepwhy">${s.why}</span></span></span>` : html`<button class="t lv-stept ${s.gone ? 'gone' : ''}" data-a="menu:stepPick,${m.id},${n}" data-m="stepPick:${m.id},${n}" title="Change what this step does · drag to move it"><span class="lv-steptx"><span>${s.text}</span>${s.why ? html`<span class="lv-stepwhy">${s.why}</span>` : ''}</span>${I.chev}</button>`}<button class="iconbtn" data-a="macroStepDel:${m.id},${n}" aria-label="Remove">${I.x}</button></div>`) : html`<p class="ui-p sub">No steps yet</p>`}
      ${m.appSteps ? html`<p class="ui-p sub">Steps are changed in the app</p>` : html`<button class="btn sm lv-stepadd" data-a="menu:stepAdd,${m.id}">${I.plus} Add a step</button>`}</div>`}</div>`; })}`;
A.macro = ([id]) => { const m = byId(DOC.macros, id); m.steps.forEach(runStep); render();  };
A.macroAtStart = ([id, to]) => mutate(() => { const m = byId(DOC.macros, id); m.atStart = to ? to === 'on' : !m.atStart; });      // any number can; they run in list order
A.macroOpen = ([id]) => { state.macroOpen = state.macroOpen === id ? null : id; renderRight(); };
// + makes the thing at once, with a name of its own, opens it and puts the name ready to type over. Nothing asks in a window
// (the owner, 9 December: "the popups should be removed and transfered into a better way").
const freshName = (list, base, key = 'name') => { let n = base; for (let k = 2; list.some(x => x[key] === n); k++) n = `${base} ${k}`; return n; };
const nameReady = sel => { const f = document.querySelector(sel); if (f) { f.focus(); f.select(); } };
A.macroNew = () => { const m = { id: newId('mac'), name: freshName(DOC.macros, 'Macro'), color: SWATCHES[4], atStart: false, steps: [] }; mutate(() => { DOC.macros.push(m); }); state.macroOpen = m.id; renderRight(); nameReady('.lv-macro.open .lv-macname input'); };
const macroSheet = id => { state.tab = 'Macros'; state.macroOpen = id; renderRight(); };
C.macroStepAdd = (v, [id]) => { if (v === '') return; const c = macroChoices()[+v]; mutate(() => { byId(DOC.macros, id).steps.push(c); }); };
// Steps are changed after they are added (the step's own menu, the same choices as Add, in groups) and dragged to reorder
// Title Case, as the app's menus; an empty group stays, with a note, so a volunteer learns what a macro can do
const STEP_GROUPS = [['clear', 'Clear', ''], ['message', 'Messages', 'No messages yet'], ['prop', 'Props', 'No props yet'], ['timer', 'Timers', 'No timers yet'], ['audience', 'Audience Screens', ''], ['song', 'Go to a Song', 'No songs yet'], ['media', 'Show a Picture or Video', 'No pictures or videos yet'], ['ann', 'Announcements', 'No songs yet'], ['version', 'Theme Version', 'No theme has a version yet']];
const sameStep = (a, b) => !!a && !!b && JSON.stringify(a) === JSON.stringify(b);
const stepMenuBase = (f, now) => STEP_GROUPS.map(([k, name, none]) => { const cs = macroChoices().filter(c => c.do === k); return { t: name, on: !!now && now.do === k, sub: cs.length ? cs.map(c => ({ t: stepText(c), on: sameStep(c, now), f: () => f(c) })) : [{ t: none, dim: true, f: () => {} }] }; });
// The Add action menus grow by what is connected (automation, 26 November): Run Macro always; Home Assistant only while it is
// connected, listing the church's own scenes, scripts and lights by name; a light is On… (brightness and fade) or Off
const stepMenu = (f, now) => { const h = haSt(), on = s => !!now && now.do === 'ha' && now.kind === s;
  return [...stepMenuBase(f, now),
    h.on && { t: 'Home Assistant', on: !!now && now.do === 'ha', sub: [
      { t: 'Scenes', on: on('scene'), sub: h.found.scenes.map(n => ({ t: n, on: on('scene') && now.name === n, f: () => f({ do: 'ha', kind: 'scene', name: n }) })) },
      { t: 'Scripts', on: on('script'), sub: h.found.scripts.map(n => ({ t: n, on: on('script') && now.name === n, f: () => f({ do: 'ha', kind: 'script', name: n }) })) },
      { t: 'Lights', on: on('light'), sub: h.found.lights.map(n => ({ t: n, on: on('light') && now.name === n, sub: [
        { t: 'On…', f: () => haLightSheet(n, now && now.kind === 'light' && now.name === n ? now : null, f) }, { t: 'Off', f: () => f({ do: 'ha', kind: 'light', name: n, on: false }) }] })) }] },
    { t: 'Run Macro', on: !!now && now.do === 'run', sub: DOC.macros.length ? DOC.macros.map(m => ({ t: m.name, on: !!now && now.do === 'run' && now.id === m.id, f: () => f({ do: 'run', id: m.id }) })) : [{ t: 'No macros yet', dim: true }] }]; };
// A light turned on: how bright, and how long it takes to get there
function haLightSheet(name, now, f) {
  openSheet({ title: `“${name}” on`, body: html`<label class="ui-f"><span class="cap">Brightness</span><span class="lv-halvl"><input type="range" id="haLevel" min="1" max="100" value="${now ? now.level : 100}" aria-label="Brightness"><output class="mono">${now ? now.level : 100}%</output></span></label>
      <label class="ui-f"><span class="cap">Fade</span><select class="sel" id="haFade" aria-label="Fade">${options([[0, 'At once'], [1, '1 second'], [2, '2 seconds'], [3, '3 seconds'], [5, '5 seconds'], [10, '10 seconds']], now ? now.fade : 2)}</select></label>`,
    note: 'Home Assistant takes the light there; the show never waits for it',
    buttons: [{ t: 'Cancel' }, { t: now ? 'Change' : 'Add', primary: true, keep: true, f: () => { const st = { do: 'ha', kind: 'light', name, on: true, level: +$('haLevel').value, fade: +$('haFade').value }; closeSheet(); f(st); } }] });
  const r = $('haLevel'); if (r) r.oninput = () => { r.nextElementSibling.textContent = r.value + '%'; };
}
M.stepPick = ([mid, n]) => { const m = byId(DOC.macros, mid); return [{ head: 'Change this step to' }, ...stepMenu(c => mutate(() => { m.steps[+n] = clone(c); }), m.steps[+n])]; };
M.stepAdd = ([mid]) => [{ head: 'Add a step' }, ...stepMenu(c => mutate(() => { byId(DOC.macros, mid).steps.push(clone(c)); }))];
A.macroStepDel = ([id, n]) => mutate(() => { byId(DOC.macros, id).steps.splice(+n, 1); });
A.macroStepMove = ([id, n, by]) => mutate(() => { const st = byId(DOC.macros, id).steps, x = st.splice(+n, 1)[0]; st.splice(+n + +by, 0, x); });
C.macroName = (v, [id]) => mutate(() => { const m = byId(DOC.macros, id); m.name = v.trim() || m.name; });
// colours are shown and named, never given as codes (the owner, 9 December: "humans cant read hex codes")
const COLOUR_NAMES = { '#ffffff': 'White', '#000000': 'Black', '#d2cec6': 'Grey', '#ff4a1a': 'Orange', '#ffc400': 'Yellow', '#34c56b': 'Green', '#4285f4': 'Blue', '#cc4eb4': 'Pink' };
M.macroColour = ([id]) => { const m = byId(DOC.macros, id); return SWATCHES.slice(2).map(c => ({ t: html`<span class="mi-col"><i style="background:${c}"></i>${COLOUR_NAMES[c] || 'Colour'}</span>`, on: m.color === c, f: () => mutate(() => { m.color = c; }) })); };
M.macro = ([id]) => { const m = byId(DOC.macros, id); return [{ t: 'Run When SoftPresenter Opens', on: m.atStart, f: () => mutate(() => { m.atStart = !m.atStart; }) },
  { t: 'Duplicate', f: () => mutate(() => { DOC.macros.push({ ...clone(m), id: newId('mac'), name: m.name + ' copy', atStart: false }); }) },
  { t: 'Delete', f: () => mutate(() => { DOC.macros = DOC.macros.filter(x => x.id !== id); }) }]; };

// Stage: what the stage sees, then every layout as a tile to click (one click switches), then the message for the people on stage.
TAB.Stage = () => { const all = stageScreens();
  if (!all.length) return html`<div class="lv-h"><span class="cap">Stage</span></div><p class="ui-p sub">No stage screens yet.</p><button class="btn" data-a="toScreens">Set up screens…</button>`;
  const sel = stageSel(), targets = sel === 'all' ? all : all.filter(s => s.id === sel), shown = targets[0], live = state.stage && shown.on, same = targets.every(s => s.layout === shown.layout);
  // The Stage tab chooses what the stage sees, nothing else. A message for the stage is typed in the Messages tab (the owner, 9 December).
  return html`${all.length > 1 ? html`<div class="lv-h"><span class="cap">${state.tabLook ? 'Stage' : 'Which stage screen'}</span>${lvPick('stageSel', 'Which stage screen', [['all', 'All stage screens'], ...all.map(s => [s.id, s.name])], sel)}</div>` : ''}
    ${live ? '' : html`<div class="lv-stoff">${state.stage ? 'This stage screen is switched off' : 'The stage screens are off'} · the layout still changes, ready for when it is on</div>`}
    <div class="lv-h lv-layh"><span class="cap">${all.length > 1 ? 'Layout' : state.tabLook ? 'Stage' : shown.name + ' · layout'}</span><button class="btn sm" data-a="editLayouts">Edit layouts…</button></div>
    <div class="lv-lays lv-stage">${DOC.stageLayouts.map(lay => { const on = same && shown.layout === lay.id; return html`<button class="lv-lay ${on ? 'on' : ''}" data-a="stageLay:${lay.id}" title="Switch the stage to ${lay.name}"><span class="thumb">${stageHTML(lay.id)}</span><span class="nm">${state.tabLook ? html`<i class="lamp"></i>` : on ? I.check : ''}<span>${lay.name}</span></span></button>`; })}</div>
    ${state.tabLook ? '' : html`<span class="cap" style="margin-top:6px">Stage message${state.stageMsg ? ' · showing' : ''}</span><input class="field" id="stageMsg" placeholder="A note for the people on stage" value="${state.stageMsg}">
    <div style="display:flex;gap:6px"><button class="btn ${state.stageMsg ? '' : 'primary'}" data-a="stageMsg:show">${sw(state.stageMsg, 'Change it', 'Show on stage')}</button><button class="btn" data-a="stageMsg:clear" ${{ disabled: !state.stageMsg }}>Clear</button></div>`}`; };
// which stage screens the layout tiles act on: the one chosen, or all of them (the usual case) when nothing is chosen
const stageSel = () => { const all = stageScreens(); return state.stageSel && all.some(s => s.id === state.stageSel) ? state.stageSel : all.length > 1 ? 'all' : (all[0] || {}).id; };
A.stageLay = ([id]) => mutate(() => { const all = stageScreens(), sel = stageSel(); (sel === 'all' ? all : all.filter(s => s.id === sel)).forEach(s => { s.layout = id; });  });
C.stageSel = v => { state.stageSel = v === 'all' ? null : v; render(); };
C.stageLayout = (v, [id]) => mutate(() => { byId(DOC.screens, id).layout = v; });
A.stageMsg = ([what]) => { state.stageMsg = what === 'show' ? $('stageMsg').value : ''; state.stageDraft = ''; render(); toast(state.stageMsg ? 'The stage sees the message' : 'Stage message cleared'); };
A.editLayouts = () => editOther('layout', DOC.stageLayouts[0].id);

const audioPl = () => byId(DOC.audio, state.audio.pl) || DOC.audio[0];
// Audio: the player first (what is playing, where in it, the keys, the level), then the list it plays from.
// (the app sends the length of the track playing only: for another there is no time left to say)
const audioLeft = (tr, a) => onApp() && !(tr && tr.length) ? '--:--' : tr ? '−' + mmss(Math.max(0, tr.length - a.pos)) : '0:00';
TAB.Audio = () => { const a = state.audio, pl = audioPl(), tr = pl && pl.tracks[a.track], total = pl && pl.tracks.every(t => t.length) ? pl.tracks.reduce((n, t) => n + t.length, 0) : 0;
  const player = html`<div class="lv-audio ${a.playing ? 'playing' : ''}">
      <div class="lv-now"><span class="cap">${a.playing ? 'Playing' : tr ? 'Ready' : 'Nothing to play'}</span><b class="${tr ? 'lv-tname' : ''}">${tr ? tr.name : 'Add a track to this playlist'}</b>${tr && !tr.url && !(typeof REMOTE === 'object' && REMOTE.on) ? html`<span class="sub">A sample track: it runs, but makes no sound</span>` : ''}</div>
      <div class="lv-seek"><span class="tm mono" id="aGone">${mmss(a.pos)}</span><input type="range" id="aSeek" min="0" max="${tr ? tr.length : 0}" value="${a.pos}" data-i="seek" aria-label="Where in the track" ${{ disabled: !tr }} style="--p:${tr && tr.length ? a.pos / tr.length * 100 : 0}%"><span class="tm mono" id="aLeft">${audioLeft(tr, a)}</span></div>
      <div class="lv-keys"><button class="vk" data-a="audio:prev" title="Previous track">${I.prev}</button><button class="vk wide" data-a="audio:back" title="Back 15 seconds">−15</button><button class="vk big" data-a="audio:play" title="${a.playing ? 'Pause' : 'Play'}" aria-label="${a.playing ? 'Pause' : 'Play'}">${a.playing ? I.pause : I.play}</button>
        <button class="vk wide" data-a="audio:fwd" title="Forward 15 seconds">+15</button><button class="vk" data-a="audio:next" title="Next track">${I.next}</button></div>
      <div class="lv-vol"><button class="iconbtn ${a.muted ? 'lit' : ''}" data-a="audio:mute" title="${a.muted ? 'Sound back on' : 'Mute'}" aria-label="Mute">${a.muted ? I.mute : I.sound}</button><input type="range" min="0" max="100" value="${a.volume}" data-i="volume" aria-label="Volume" style="--p:${a.volume}%"><span class="tm mono" id="aVol">${a.muted ? 'Muted' : a.volume + '%'}</span></div>
      <div class="lv-opts"><button class="btn sm ${a.through ? 'onkey' : ''}" data-a="audio:through" title="When a track ends, go on to the next">Play through</button><button class="btn sm ${a.shuffle ? 'onkey' : ''}" data-a="audio:shuffle" title="Play the tracks in a random order">Shuffle</button><button class="btn sm ${a.loop ? 'onkey' : ''}" data-a="audio:loop" title="Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)">Loop</button></div>
      <div class="lv-opts"><span class="cap">Crossfade</span>${lvPick('crossfade', 'Crossfade', [0, 1, 3, 5, 10].map(n => [n, n ? `${n} s` : 'Off']), a.crossfade)}</div></div>`;
  const list = pl ? html`<div class="lv-h lv-listh"><span class="cap">${pl.tracks.length} track${pl.tracks.length === 1 ? '' : 's'}${total ? html` · ${mmss(total)}` : ''}</span>${onApp() ? '' : html`<button class="btn sm" data-a="audio:add">${I.plus} Add tracks</button>`}</div>${
      pl.tracks.length ? pl.tracks.map((t, n) => html`<div class="lv-track ${n === a.track ? 'cur' : ''} ${n === a.track && a.playing ? 'on' : ''}" draggable="true" data-drag="track:${pl.id},${n}" data-m="track:${n}"><button class="lv-tplay" data-a="audio:track,${n}" title="Play this track"><span class="mono n">${n === a.track && a.playing ? I.play : two(n + 1)}</span>${state.audioName === String(n) ? '' : html`<span class="t">${t.name}</span><span class="mono len">${t.length ? mmss(t.length) : ''}</span>`}</button>${state.audioName === String(n) ? html`<input class="field lv-namein lv-trackname" id="audioName" data-c="audioName" value="${t.name}" aria-label="Track name"><span class="mono len lv-renlen">${t.length ? mmss(t.length) : ''}</span>` : ''}${more('track', n)}</div>`)
        : html`<div class="sh-none">No tracks yet. Add music files from this computer.</div>`}` : '';
  // (on a page that runs the app the chooser isn't drawn: the app doesn't say which playlist is the one in use)
  // the heading is the name and + only, as on every tab (the owner, 9 December); which playlist plays is chosen in its own row above the tracks
  const which = html`${state.audioName === 'pl' && pl ? html`<input class="field lv-namein" id="audioName" data-c="audioName" value="${pl.name}" aria-label="Playlist name">` : lvPick('audioPl', 'Audio playlist', DOC.audio.map(p => [p.id, p.name]), pl && pl.id)}${pl ? more('audioPl', pl.id) : ''}`;
  return state.tabLook ? html`${head('Audio', 'audioNew')}${player}${onApp() ? '' : html`<div class="lv-h lv-plrow"><span class="cap">Playlist</span>${which}</div>`}${list}` : html`${head('Audio', 'audioNew', onApp() ? '' : which)}${player}${list}`; };
// A track has ended (the app, 9bc1cc6). Play through goes on to the next and stops after the last; with Loop it starts
// again from the first (shuffled: a fresh order each pass, never the same track twice across the wrap). Loop with Play
// through off plays this track again.
function audioEnded(a, pl) { a.pos = 0; const n = pl.tracks.length;
  if (!a.through) { if (!a.loop) a.playing = false; return; }
  a.played = (a.played || []).concat(a.track); let left = [...Array(n).keys()].filter(k => !a.played.includes(k));
  if (!left.length) { a.played = []; if (!a.loop) { a.playing = false; return; } left = [...Array(n).keys()].filter(k => n === 1 || k !== a.track); }
  a.track = a.shuffle ? left[Math.floor(Math.random() * left.length)] : left.includes(a.track + 1) ? a.track + 1 : left[0]; }
A.audio = ([what, n]) => { const a = state.audio, pl = audioPl(); if (!pl) return;
  const to = k => { a.track = (k + pl.tracks.length) % pl.tracks.length; a.pos = 0; };
  if (what === 'track') { to(+n); a.playing = true; } if (what === 'play') a.playing = !a.playing && pl.tracks.length > 0;
  if (what === 'next') to(a.track + 1); if (what === 'prev') { if (a.pos > 3) a.pos = 0; else to(a.track - 1); }      // Previous first goes back to the start of the track, as players do
  if (what === 'fwd' || what === 'back') a.pos = Math.max(0, Math.min((pl.tracks[a.track] || { length: 0 }).length, a.pos + (what === 'fwd' ? 15 : -15)));
  if (what === 'through' || what === 'shuffle' || what === 'loop' || what === 'mute') a[what === 'mute' ? 'muted' : what] = !a[what === 'mute' ? 'muted' : what];
  if (what === 'add') return pickFiles('audio/*', addAudioFiles);
  syncAudio(); render(); };
// a track's own menu, and the playlist's
function trackMove(pl, from, to) { const a = state.audio, cur = pl.tracks[a.track], t = pl.tracks.splice(from, 1)[0]; pl.tracks.splice(to, 0, t); a.track = Math.max(0, pl.tracks.indexOf(cur)); }
M.track = ([n]) => { const pl = audioPl(), a = state.audio; n = +n; return [
  { t: 'Rename', f: () => A.audioRename([String(n)]) },
  { t: 'Remove', f: () => mutate(() => { const cur = pl.tracks[a.track]; pl.tracks.splice(n, 1); if (n === a.track) { a.playing = false; a.pos = 0; a.track = Math.min(n, Math.max(0, pl.tracks.length - 1)); } else a.track = pl.tracks.indexOf(cur); syncAudio(); }) }]; };
M.audioPl = ([id]) => { const pl = byId(DOC.audio, id); return [
  { t: 'Rename', f: () => A.audioRename(['pl']) },
  { t: 'Delete…', dim: DOC.audio.length === 1, f: () => undoable(`Delete “${pl.name}”?`, 'Its tracks leave the list; the files stay on the computer.', 'Delete', () => mutate(() => { DOC.audio.splice(DOC.audio.indexOf(pl), 1); Object.assign(state.audio, { pl: DOC.audio[0].id, track: 0, pos: 0, playing: false }); syncAudio(); })) }]; };
A.audioNew = () => { const p = { id: newId('au'), name: freshName(DOC.audio, 'Playlist'), tracks: [] }; mutate(() => { DOC.audio.push(p); state.audio.pl = p.id; state.audio.track = 0; }); state.audioName = 'pl'; renderRight(); nameReady('#audioName'); };
// A playlist's or a track's name is typed where it stands: ⋯ › Rename turns the name into a field; Enter or leaving it keeps it, Escape leaves it as it was
A.audioRename = ([what]) => { state.audioName = what; renderRight(); nameReady('#audioName'); };
C.audioName = v => { const what = state.audioName; state.audioName = null; const pl = audioPl(), name = v.trim(); if (!what || !name) return renderRight();
  mutate(() => { if (what === 'pl') pl.name = name; else if (pl.tracks[+what]) pl.tracks[+what].name = name; }); };
document.addEventListener('keydown', e => { if (e.target.id !== 'audioName') return; if (e.key === 'Enter') { e.preventDefault(); e.target.blur(); } if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); state.audioName = null; renderRight(); } }, true);
C.audioPl = v => { Object.assign(state.audio, { pl: v, track: 0, pos: 0, playing: false }); render(); };
C.crossfade = v => { state.audio.crossfade = +v; };

TAB.VoxLive = () => html`<div class="lv-h"><span class="cap">${state.tabLook ? 'Translation' : 'VoxLive screens'}</span>${state.tabLook ? html`<span class="lv-by">from VoxLive</span>` : ''}</div>${DOC.voxlive.screens.map(v => html`<div class="card ${state.vox === v.id ? 'shown' : ''}"><div class="t"><b>${v.name}</b><span>${v.lang} · ${v.mode}</span></div>
  <button class="btn" data-a="vox:${v.id}">${sw(state.vox === v.id, 'On screen', 'Show')}</button></div>`)}<p class="ui-p sub">Live captions take the place of the slide. Click a verse or a slide to bring it back.</p>`;
A.vox = ([id]) => { if (state.vox === id) return clear('slide'); const n = DOC.voxlive.screens.findIndex(v => v.id === id); go('vox', n); };
