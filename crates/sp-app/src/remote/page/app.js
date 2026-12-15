'use strict';
// SoftPresenter Remote Control: the page, packed by bundle.py from the design prototype. Every word from the app goes in as text (dom.js).
window.SP_REMOTE = true;

/* ═════════ dom.js ═════════ */
'use strict';
// The page's one way to draw.
//
// html`…` keeps the page's own markup (the fixed text of the template, written here) apart from every value put
// into it. A value is only ever words (a text node) or part of an attribute's value (setAttribute); it is never read
// as markup, so a song title, a slide's words or a notice can't become an element, an attribute or a script,
// whatever they hold. There is no escaping step to get wrong, and no way to hand html a finished string: it takes
// template literals only.
//
// The fixed text of each template is read once by the small reader below and kept. Nothing here hands a string to
// the browser to read as markup, so the page runs under the remote server's policy (Trusted Types 'none', no inline
// script or style).
//
//   put(el, html`<b class="${cls}">${title}</b>`, more…)   replaces el's children
//   html`<button ${{ disabled: !can, title: why }}>…`       an object in a tag sets attributes (false or null: left out)
//   values may be words, numbers, html`…`, arrays of them, DOM nodes, or null / false / '' (nothing)

const { html, put, isHtml, seams } = (() => {
const HTML = Symbol('html');
const SVG_NS = 'http://www.w3.org/2000/svg';
const VOID = new Set(['area', 'base', 'br', 'col', 'embed', 'hr', 'img', 'input', 'link', 'meta', 'source', 'track', 'wbr']);
const ENTITIES = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ', thinsp: ' ', times: '×', middot: '·', hellip: '…',
  rarr: '→', larr: '←', uarr: '↑', darr: '↓', mdash: '—', ndash: '–', bull: '•', copy: '©', minus: '−', zwnj: '‌', shy: '­' };
const NAME = /^[a-zA-Z][a-zA-Z0-9-]*$/, ATTR = /^[a-zA-Z_:][-a-zA-Z0-9_:.]*$/;
const NEVER = /^(on|srcdoc$|formaction$|action$)/i;                       // no attribute that runs or posts anything
const URL_ATTR = /^(src|href|xlink:href|poster)$/i;
// A picture or link may point only at this page's own files, a blob this page made, or a #fragment: no backslash, space or
// control character (a browser reads "/\\host" as another computer), and the same origin once resolved.
const sameOrigin = v => { if (v[0] === '#') return true; if (/[\\\u0000- \u007f]/.test(v)) return false;
  try { const u = new URL(v, location.href); return u.protocol === 'blob:' ? new URL(u.pathname).origin === location.origin : u.origin === location.origin; } catch (_) { return false; } };

function html(strings, ...values) {
  if (!Array.isArray(strings) || !Array.isArray(strings.raw) || !Object.isFrozen(strings)) throw new TypeError('html`…` takes a template literal, never a string');
  return { [HTML]: true, strings, values, toString: asText };
}
const isHtml = x => !!x && x[HTML] === true;
// A piece is never turned into a string: that would hand markup around as words. Anything that tries says so at once.
function asText() { throw new TypeError('html: a piece was turned into a string; give it to put() or to another html`…` instead'); }

/* ───────── reading a template's fixed text, once ───────── */

const READ = new WeakMap();
function decode(s) {
  return s.indexOf('&') < 0 ? s : s.replace(/&(#x[0-9a-f]+|#[0-9]+|[a-z]+);/gi, (m, e) => {
    if (e[0] === '#') return String.fromCodePoint(e[1] === 'x' || e[1] === 'X' ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10));
    if (!(e in ENTITIES)) throw new SyntaxError(`html: unknown entity ${m}`);
    return ENTITIES[e];
  });
}
function read(strings) {
  let tree = READ.get(strings);
  if (tree) return tree;
  const root = { children: [] }, stack = [root], where = () => strings.join('${…}').slice(0, 160);
  let mode = 'text', buf = '', el = null, attr = null, quote = '';
  const top = () => stack[stack.length - 1];
  const words = () => { if (buf) top().children.push({ text: decode(buf) }); buf = ''; };
  const open = selfClosing => {
    if (!NAME.test(el.tag)) throw new SyntaxError(`html: bad tag <${el.tag}> in ${where()}`);
    top().children.push(el);
    if (!selfClosing && !VOID.has(el.tag.toLowerCase())) stack.push(el);
    el = null; mode = 'text';
  };
  const close = name => {
    for (let k = stack.length - 1; k > 0; k--) if (stack[k].tag.toLowerCase() === name.toLowerCase()) { stack.length = k; return; }
  };
  const named = name => {
    if (!ATTR.test(name) || NEVER.test(name)) throw new SyntaxError(`html: attribute “${name}” is not allowed, in ${where()}`);
    return name;
  };
  for (let i = 0; i < strings.length; i++) {
    const s = strings[i];
    for (let j = 0; j < s.length; j++) {
      const c = s[j];
      if (mode === 'text') {
        if (c !== '<') { buf += c; continue; }
        words();
        if (s.startsWith('<!--', j)) { const e = s.indexOf('-->', j); if (e < 0) throw new SyntaxError(`html: a comment must end in the same piece, in ${where()}`); j = e + 2; continue; }
        if (s[j + 1] === '/') { const e = s.indexOf('>', j); if (e < 0) throw new SyntaxError(`html: a closing tag must end in the same piece, in ${where()}`); close(s.slice(j + 2, e).trim()); j = e; continue; }
        mode = 'tagname'; continue;
      }
      if (mode === 'tagname') {
        if (/[\s/>]/.test(c)) { el = { tag: buf, attrs: [], children: [] }; buf = ''; mode = 'tag'; j--; continue; }
        buf += c; continue;
      }
      if (mode === 'tag') {
        if (/\s/.test(c)) continue;
        if (c === '>') { open(false); continue; }
        if (c === '/' && s[j + 1] === '>') { j++; open(true); continue; }
        mode = 'attrname'; buf = c; continue;
      }
      if (mode === 'attrname') {
        if (c === '=') { attr = { name: named(buf), parts: [] }; buf = ''; mode = 'beforevalue'; continue; }
        if (/[\s/>]/.test(c)) { el.attrs.push({ name: named(buf), parts: [] }); buf = ''; mode = 'tag'; j--; continue; }
        buf += c; continue;
      }
      if (mode === 'beforevalue') {
        if (c === '"' || c === "'") { quote = c; mode = 'value'; continue; }
        quote = ''; mode = 'value'; j--; continue;
      }
      if (mode === 'value') {
        if (quote ? c === quote : /[\s>]/.test(c)) {
          if (buf) attr.parts.push(decode(buf));
          buf = ''; el.attrs.push(attr); attr = null; mode = 'tag'; if (!quote) j--; continue;
        }
        buf += c; continue;
      }
    }
    if (i === strings.length - 1) break;
    // a value goes here: as words, inside a quoted attribute value, or (an object) among a tag's attributes
    if (mode === 'text') { words(); top().children.push({ slot: i }); }
    else if (mode === 'value' && quote) { if (buf) attr.parts.push(decode(buf)); buf = ''; attr.parts.push({ slot: i }); }
    else if (mode === 'tag') el.attrs.push({ spread: i });
    else throw new SyntaxError(`html: a value can’t go here (${mode === 'value' ? 'an attribute value needs quotes' : mode}), in ${where()}`);
  }
  if (mode !== 'text') throw new SyntaxError(`html: the template ends inside a tag, in ${where()}`);
  words();
  READ.set(strings, root);
  return root;
}

/* ───────── making the nodes ───────── */

function setAttr(el, name, value) {
  if (!ATTR.test(name) || NEVER.test(name)) throw new TypeError(`html: attribute “${name}” is not allowed`);
  if (name === 'style') { el.style.cssText = value; return; }           // through the style object, which the page's policy allows
  if (URL_ATTR.test(name) && value !== '' && !sameOrigin(value)) throw new TypeError(`html: “${name}” may only point at this page’s own files or a blob`);
  el.setAttribute(name, value);
}
function attrPart(v) {
  if (isHtml(v) || Array.isArray(v) || (v && typeof v === 'object')) throw new TypeError('html: only words and numbers go inside an attribute');
  return String(v);
}
function make(n, values, ns, out) {
  if (n.text !== undefined) { out.push(document.createTextNode(n.text)); return; }
  if (n.slot !== undefined) { nodes(values[n.slot], ns, out); return; }
  const myNs = n.tag === 'svg' ? SVG_NS : ns;
  const el = myNs ? document.createElementNS(myNs, n.tag) : document.createElement(n.tag);
  for (const a of n.attrs) {
    if (a.spread !== undefined) {
      const o = values[a.spread];
      if (o == null || o === false || o === '') continue;
      if (typeof o !== 'object' || Array.isArray(o) || isHtml(o)) throw new TypeError('html: only an object of attributes goes inside a tag');
      for (const k of Object.keys(o)) { const v = o[k]; if (v == null || v === false) continue; setAttr(el, k, v === true ? '' : attrPart(v)); }
      continue;
    }
    setAttr(el, a.name, a.parts.map(p => typeof p === 'string' ? p : attrPart(values[p.slot])).join(''));
  }
  const kids = [], kidNs = myNs === SVG_NS && n.tag !== 'foreignObject' ? SVG_NS : null;
  for (const c of n.children) make(c, values, kidNs, kids);
  if (kids.length) el.append(...kids);
  out.push(el);
}
function nodes(x, ns = null, out = []) {
  if (x == null || x === false || x === true || x === '') return out;
  if (typeof x === 'string' || typeof x === 'number') { out.push(document.createTextNode(String(x))); return out; }
  if (Array.isArray(x)) { for (const y of x) nodes(y, ns, out); return out; }
  if (isHtml(x)) { for (const n of read(x.strings).children) make(n, x.values, ns, out); return out; }
  if (x instanceof Node) { out.push(x); return out; }
  throw new TypeError('html: this can’t be drawn: ' + Object.prototype.toString.call(x));
}
// Replaces el's children with what is given.
function put(el, ...content) {
  if (typeof el === 'string') el = document.getElementById(el);
  el.replaceChildren(...nodes(content, el.namespaceURI === SVG_NS ? SVG_NS : null));
  if (typeof LANG_PASS === 'function') LANG_PASS(el);      // design aid only (langtool.js, never shipped): the words in another language, or stretched
  return el;
}

/* ───────── for the checks: seams a half-converted screen leaves ───────── */
// Words that look like markup, a stringified object, or an escape that was escaped twice.
function seams(root = document.body) {
  const bad = [], look = (s, where) => { const m = /<[a-z][a-z0-9]*[\s>]|\[object |&(amp|lt|gt|quot|#\d+);/i.exec(s); if (m) bad.push(`${where}: …${s.slice(Math.max(0, m.index - 30), m.index + 40)}…`); };
  const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
  for (let n = w.currentNode; n; n = w.nextNode()) {
    if (n.nodeType === 3) { if (!n.parentElement || !/^(SCRIPT|STYLE|TEXTAREA|PRE)$/.test(n.parentElement.tagName)) look(n.data, 'text'); continue; }
    for (const a of n.attributes) if (a.name !== 'style' && a.name !== 'value') look(a.value, `${n.tagName.toLowerCase()}[${a.name}]`);
  }
  return bad;
}

return { html, put, isHtml, seams };
})();

/* ═════════ data.js ═════════ */
// Sample data for the prototype. DOC is everything the app would save; nothing here is real church data.
'use strict';

let uid = 0;
const newId = p => (p || 'x') + (++uid);
const clone = x => JSON.parse(JSON.stringify(x));

// The slide face built into the app (SoftPresenter Sans, OFL: fonts/OFL.txt) comes first, as in the app's font list; then the computer's own fonts.
const DEF_FONT = 'SoftPresenter Sans';
const FONTS = { 'SoftPresenter Sans': "'SoftPresenter Sans', 'Helvetica Neue', Helvetica, Arial, sans-serif",
  Helvetica: "'Helvetica Neue', Helvetica, Arial, sans-serif", Arial: 'Arial, sans-serif', 'Avenir Next': "'Avenir Next', Avenir, 'Segoe UI', sans-serif", Futura: "Futura, 'Century Gothic', sans-serif", 'Gill Sans': "'Gill Sans', 'Gill Sans MT', sans-serif", Optima: 'Optima, Candara, sans-serif', Verdana: 'Verdana, sans-serif', 'Trebuchet MS': "'Trebuchet MS', sans-serif", Impact: 'Impact, sans-serif',
  Georgia: "Georgia, 'Times New Roman', serif", 'Linux Biolinum': "'Linux Biolinum', 'Linux Libertine', Georgia, serif", 'Times New Roman': "'Times New Roman', Times, serif", Palatino: "Palatino, 'Palatino Linotype', serif", Baskerville: 'Baskerville, Georgia, serif', Didot: 'Didot, Georgia, serif', 'Marker Felt': "'Marker Felt', 'Comic Sans MS', cursive", 'Courier New': "'Courier New', monospace", Menlo: 'Menlo, Consolas, monospace' };
const SWATCHES = ['#ffffff', '#000000', '#d2cec6', '#ff4a1a', '#ffc400', '#34c56b', '#4285f4', '#cc4eb4'];
const SHAPES = { rect: 'Rectangle', rounded: 'Rounded rectangle', ellipse: 'Ellipse', triangle: 'Triangle', rhombus: 'Rhombus', hexagon: 'Polygon', star: 'Star', arrow: 'Arrow' };
const TRANSITIONS = ['Cut', 'Dissolve', 'Fade', 'Fade Black', 'Fade White', 'Push', 'Move In', 'Reveal', 'Fly In', 'Zoom In', 'Door', 'Flip', 'Swap', 'Wipe', 'Split', 'Blinds', 'Iris', 'Clock', 'Checkerboard'];
const LABELS = ['Blank Slide', 'Instrumental', 'Repeat', 'Spoken Word'];
const LINKS = { clock: 'The clock', date: 'The date', timer: 'A timer', title: "The song's title", group: "The slide's group", label: "The slide's label", notes: "The slide's notes", next: "The next slide's words", current: 'The words on screen', stagemsg: 'The stage message', copyright: 'The copyright line' };
const DEF_STYLE = { font: DEF_FONT, size: 88, bold: true, italic: false, underline: false, strike: false, color: '#ffffff', align: 'center', valign: 'middle', stroke: false, strokeWidth: 6, shadow: true, spacing: 0, lineHeight: 1.25, caps: 'none', scaling: 'Text down', bullets: 'none', bg: null, scroll: 'none', shadowAngle: 315, shadowOffset: 10, shadowBlur: 15, shadowOpacity: .5, margin: 0 };

/* ───────── objects, slides, songs ───────── */
const obj = (kind, name, more) => ({ id: newId('o'), kind, name, opacity: 1, hidden: false, locked: false, ...more });
const words = (role, text) => obj('text', role === 'main' ? 'Main' : 'Translation', { role, text });
const box = (name, role, frame, style, text) => obj('text', name, { role, frame, style, text });
const slide = (group, pri, tr, more) => ({ id: newId('s'), group, label: '', notes: '', enabled: true, hotkey: '', advance: 0, transition: null, template: null, actions: [], media: null,
  objects: tr ? [words('main', pri), words('translation', tr)] : [words('main', pri)], ...more });
const song = (title, groups, more) => ({ id: newId('song'), title, info: { artist: '', author: '', publisher: '', year: '', ccli: '' }, theme: null, transition: null, loop: false, arrangements: [], arrangement: null,
  slides: groups.flatMap(([name, ...sl]) => sl.map(([pri, tr, extra]) => slide(name, pri, tr, extra))), ...more });

const light = song('Light Over the Hills', [
  ['Verse 1', ['Morning breaks across the bay\nAnd the hills are bright again', 'Утро встаёт над заливом\nИ холмы снова светлы'], ['Every shadow slips away\nAs the light comes in', 'Каждая тень уходит\nКогда приходит свет']],
  ['Chorus', ['Light over the hills, light over the sea\nWe sing together across the lands', 'Ми підносимо голоси й руки\nМи співаємо разом у кожнім краї']],
  ['Verse 2', ['Evening settles on the quiet sea\nAnd the lanterns glow', 'Вечер ложится на тихое море\nИ фонари горят'], ['Rest now, the day is done', '', { label: 'Instrumental' }]],
  ['Ending', ['One song, one heart', 'Одна песня, одно сердце']],
], { info: { artist: 'Sample Singers', author: 'A. Writer', publisher: 'Harbour Music', year: '2021', ccli: '1234567' } });
light.arrangements = [{ id: newId('arr'), name: 'As sung', groups: ['Verse 1', 'Chorus', 'Verse 2', 'Chorus', 'Ending'] }];
light.arrangement = light.arrangements[0].id;
const harbour = song('Harbour Lights', [
  ['Verse 1', ['When the night is long and the sea is wide\nYou are the light on the farther side', 'Когда ночь длинна и море широко\nТы свет на том берегу далеко']],
  ['Chorus', ['Bring us home, bring us home\nOver every wave we have known', 'Приведи нас домой, домой\nЧерез волны, что были с тобой']],
  ['Verse 2', ['Every storm we passed you were standing near\nEvery word of yours has kept us here', 'В каждой буре ты был рядом с нами\nТвоё слово держит нас годами']],
]);
// Two titles named by their first line, as many churches name hymns: long enough to take a second line in the list (the words are written for this sample).
const steady = song('Я построю дом на твёрдой земле', [
  ['Verse 1', ['I will build my house on steady ground\nWhere the rain may fall and the wind may sound', 'Я построю дом на твёрдой земле\nПусть идёт дождь, пусть ветер во мгле']],
  ['Chorus', ['You are my rock, you are my song\nYou are the place where I belong', 'Ты моя скала, ты песнь моя\nТы то место, где буду я']],
  ['Bridge', ['Steady, steady, steady ground', 'Твёрдая, твёрдая земля']],
]);
const evening = song('The Day Is Folding into Night', [
  ['Verse 1', ['The day is folding into night\nAnd every window holds a light', '']],
  ['Chorus', ['Keep us, keep us through the dark\nUntil the morning finds us', '']],
]);
const carol = song('Winter Carol', [
  ['Verse 1', ['Snow upon the rooftops, candles in the hall\nA quiet song is rising, a welcome for us all', '']],
  ['Chorus', ['Sing, sing the winter through\nThe longest night has light in view', '']],
]);
const notices = song('This Week', [
  ['Intro', ['Welcome!\nWe are glad you are here', '', { advance: 8 }]],
  ['Tag', ['Lunch together after the service\nEveryone is invited', '', { advance: 8 }]],
  ['Ending', ['Youth evening · Friday 7:00', '', { advance: 8 }]],
], { loop: true });

const MEDIA_BG = {
  graphite: 'radial-gradient(120% 100% at 50% 0%, #34343a 0%, #1b1b1f 45%, #0b0b0d 100%)',
  grid: 'linear-gradient(rgba(255,255,255,.06) 1px, transparent 1px) 0 0 / 100% 12.5%, linear-gradient(90deg, rgba(255,255,255,.06) 1px, transparent 1px) 0 0 / 7.03% 100%, #121214',
  ember: 'radial-gradient(90% 70% at 50% 118%, rgba(255,74,26,.55) 0%, rgba(255,74,26,.12) 45%, transparent 70%), #0c0c0e',
  drift: 'repeating-linear-gradient(115deg, rgba(255,255,255,.05) 0 2%, transparent 2% 7%), linear-gradient(180deg, #1d1d22, #0c0c0e)',
  count: 'radial-gradient(60% 60% at 50% 50%, #2a2a30 0%, #0c0c0e 70%)',
};

/* ───────── themes: a template's boxes say where each kind of words goes and how it looks ───────── */
// The built-in theme's words (the owner, 23 November): white over the second language in Stone (#d2cec6), both bold, a thin
// black outline (2 out from the letters) and a soft shadow straight down. Saved themes keep their own look.
const STONE = '#d2cec6';
// The shadow's opacity is 0.3: the app draws a shadow as six strokes of even strength, so 0.3 there looks like 0.6 in a
// browser's soft blur (the app's renders, master 0e002ec). The prototype keeps the app's number.
const WORDS_LOOK = { bold: true, stroke: true, strokeWidth: 2, shadow: true, shadowAngle: 270, shadowOffset: 4, shadowBlur: 18, shadowOpacity: .3 };
const twoLang = () => ({ id: newId('tpl'), name: 'Two languages', for: 'songs', objects: [
  box('Main', 'main', { x: 120, y: 170, w: 1680, h: 400 }, { size: 96, ...WORDS_LOOK }, 'The words of the song\nin the first language'),
  box('Translation', 'translation', { x: 120, y: 610, w: 1680, h: 330 }, { size: 64, color: STONE, ...WORDS_LOOK }, 'Слова песни\nна втором языке')] });
const oneLang = () => ({ id: newId('tpl'), name: 'One language', for: 'songs', objects: [
  box('Main', 'main', { x: 120, y: 240, w: 1680, h: 600 }, { size: 96, ...WORDS_LOOK }, 'The words of the song')] });
// The Bible template, as the owner's own app has it: the first translation's verse and reference on the top half, the second's below;
// Set in the app's slide face (as the app has it, 05b5ebe: every computer has it), white on black, verses to the left and middled,
// references bold to the right; verse type starts at 96 and comes down to fit.
const bibleTpl = () => ({ id: newId('tpl'), name: 'Bible', for: 'bible', objects: [
  box('Verse 1', 'verse1', { x: 65, y: 18, w: 1790, h: 378 }, { font: DEF_FONT, size: 96, bold: false, align: 'left', valign: 'middle', shadow: false, color: '#ffffff', lineHeight: 1.25 }, 'The first Bible’s verse'),
  box('Reference 1', 'ref1', { x: 65, y: 429, w: 1790, h: 110 }, { font: DEF_FONT, size: 44, bold: true, align: 'right', valign: 'middle', shadow: false, color: '#ffffff' }, 'От Иоанна 3:16'),
  box('Verse 2', 'verse2', { x: 65, y: 540, w: 1790, h: 378 }, { font: DEF_FONT, size: 96, bold: false, align: 'left', valign: 'middle', shadow: false, color: '#ffffff', lineHeight: 1.25 }, 'The second Bible’s verse'),
  box('Reference 2', 'ref2', { x: 65, y: 951, w: 1790, h: 110 }, { font: DEF_FONT, size: 44, bold: true, align: 'right', valign: 'middle', shadow: false, color: '#ffffff' }, 'John 3:16')] });
const lowerThird = { id: newId('theme'), name: 'Lower third', bg: '#000000', picture: null, templates: [
  { id: newId('tpl'), name: 'Words in a band', for: 'songs', objects: [
    obj('shape', 'Band', { shape: 'rect', fill: '#000000', opacity: .7, frame: { x: 0, y: 760, w: 1920, h: 320 } }),
    box('Main', 'main', { x: 120, y: 780, w: 1680, h: 170 }, { size: 58 }, 'The words of the song'),
    box('Translation', 'translation', { x: 120, y: 950, w: 1680, h: 110 }, { size: 40, color: STONE }, 'Слова песни')] },
  { id: newId('tpl'), name: 'Verse in a band', for: 'bible', objects: [
    obj('shape', 'Band', { shape: 'rect', fill: '#000000', opacity: .7, frame: { x: 0, y: 760, w: 1920, h: 320 } }),
    box('Verse 1', 'verse1', { x: 120, y: 780, w: 1680, h: 220 }, { font: 'Georgia', size: 40, bold: false, align: 'left', shadow: false }, 'The verse'),
    box('Reference 1', 'ref1', { x: 120, y: 1000, w: 1680, h: 60 }, { font: 'Georgia', size: 32, align: 'right', shadow: false }, 'John 3:16')] }] };
// A theme's versions: extra templates under a name shared across themes ("Offering"), used while that version is on.
// The sample: during the offering the room moves the words up and puts a giving band where the translation was; the stream
// keeps its band, narrower, with the code beside it. (The code is drawn as a pattern; in a real theme it is a picture.)
const VERSIONS = [{ id: 'ver-offering', name: 'Offering' }];
const givingCode = frame => obj('shape', 'Giving code (picture)', { shape: 'rect', fill: 'repeating-conic-gradient(#111 0 25%, #fff 0 50%) 0 0 / 25% 25%, #fff', frame });
const giveBand = () => [obj('shape', 'Band', { shape: 'rect', fill: '#000000', opacity: .78, frame: { x: 0, y: 770, w: 1920, h: 310 } }), givingCode({ x: 1560, y: 800, w: 240, h: 240 }),
  obj('text', 'Giving words', { frame: { x: 120, y: 820, w: 1380, h: 110 }, style: { size: 70, bold: true, align: 'left' }, text: 'Scan to give' }),
  obj('text', 'Giving words, second line', { frame: { x: 120, y: 930, w: 1380, h: 80 }, style: { size: 42, align: 'left', color: '#b9b9b2' }, text: 'or give at the welcome desk' })];
const offerTwo = () => ({ id: newId('tpl'), name: 'Two languages', for: 'songs', version: 'ver-offering', objects: [box('Main', 'main', { x: 120, y: 110, w: 1680, h: 560 }, { size: 96, ...WORDS_LOOK }, 'The words of the song'), ...giveBand()] });
const offerOne = () => ({ id: newId('tpl'), name: 'One language', for: 'songs', version: 'ver-offering', objects: [box('Main', 'main', { x: 120, y: 110, w: 1680, h: 560 }, { size: 96, ...WORDS_LOOK }, 'The words of the song'), ...giveBand()] });
lowerThird.templates.push({ id: newId('tpl'), name: 'Words in a band', for: 'songs', version: 'ver-offering', objects: [
  obj('shape', 'Band', { shape: 'rect', fill: '#000000', opacity: .7, frame: { x: 0, y: 760, w: 1920, h: 320 } }),
  box('Main', 'main', { x: 120, y: 790, w: 1360, h: 240 }, { size: 58 }, 'The words of the song'), givingCode({ x: 1590, y: 790, w: 200, h: 200 }),
  obj('text', 'Giving words', { frame: { x: 1520, y: 1000, w: 340, h: 50 }, style: { size: 30, align: 'center' }, text: 'Scan to give' })] });
const mainTheme = { id: newId('theme'), name: 'Built-in', bg: '#000000', picture: null, builtIn: true, templates: [twoLang(), oneLang(), bibleTpl(), offerTwo(), offerOne()] };

/* ───────── stage layouts: boxes that show live things ───────── */
const link = (name, linked, frame, style, more) => obj('text', name, { linked, frame, style, text: '', ...more });
const stageLayouts = [
  { id: newId('lay'), name: 'Words and Next', objects: [
    link('Timer', 'timer', { x: 60, y: 30, w: 900, h: 90 }, { size: 64, align: 'left', color: '#6ee08a', shadow: false }, { timer: 'Sermon' }),
    link('Clock', 'clock', { x: 1320, y: 30, w: 540, h: 90 }, { size: 64, align: 'right', shadow: false }),
    link('Words', 'current', { x: 60, y: 140, w: 1800, h: 520 }, { size: 96, shadow: false }),
    link('Next', 'next', { x: 60, y: 720, w: 1800, h: 320 }, { size: 56, color: '#ffc83a', shadow: false })] },
  { id: newId('lay'), name: 'Words Only', objects: [link('Words', 'current', { x: 60, y: 60, w: 1800, h: 960 }, { size: 120, shadow: false })] },
  { id: newId('lay'), name: 'Words and Notes', objects: [
    link('Words', 'current', { x: 60, y: 60, w: 1800, h: 560 }, { size: 96, shadow: false }),
    link('Notes', 'notes', { x: 60, y: 660, w: 1800, h: 360 }, { size: 52, color: '#9ad0ff', align: 'left', shadow: false })] },
  { id: newId('lay'), name: 'Clock and Timer', objects: [
    link('Clock', 'clock', { x: 160, y: 160, w: 1600, h: 380 }, { size: 300, shadow: false }),
    link('Timer', 'timer', { x: 160, y: 580, w: 1600, h: 300 }, { size: 200, color: '#6ee08a', shadow: false }, { timer: 'Sermon' })] },
];

// NDI sources found on the network (the sample; the app's finder lists the real ones). The app's own outputs show greyed, as
// picking one would show itself.
const NDI_SOURCES = [
  { id: 'STREAM-PC (Camera 1)', name: 'Camera 1', host: 'STREAM-PC' },
  { id: 'STREAM-PC (Pulpit)', name: 'Pulpit', host: 'STREAM-PC' },
  { id: 'LOBBY-MAC (Lobby screen)', name: 'Lobby screen', host: 'LOBBY-MAC' },
  { id: 'SOFTPRESENTER (Audience)', name: 'Audience', host: 'This computer', own: true },
];

const DOC = {
  songs: [light, harbour, steady, evening, carol, notices],
  libraries: [{ id: newId('lib'), name: 'Christmas', songs: [carol.id] }, { id: newId('lib'), name: 'Youth', songs: [steady.id, evening.id] }],
  playlists: [
    { id: newId('pl'), name: 'Sunday Morning', items: [
      { id: newId('it'), kind: 'media', media: 'm5' },
      { id: newId('it'), kind: 'header', name: 'Worship' },
      { id: newId('it'), kind: 'song', song: light.id },
      { id: newId('it'), kind: 'song', song: harbour.id },
      { id: newId('it'), kind: 'header', name: 'The Word' },
      { id: newId('it'), kind: 'passage', passage: { book: 'John', chapter: 3, from: 16, to: 18 } },
      { id: newId('it'), kind: 'placeholder', name: 'Sermon slides', song: null },
      { id: newId('it'), kind: 'song', song: steady.id },
      { id: newId('it'), kind: 'mediaPlaylist', mp: 'mp1' },
    ] },
    { id: newId('pl'), name: 'Wednesday Evening', items: [
      { id: newId('it'), kind: 'song', song: evening.id },
      { id: newId('it'), kind: 'passage', passage: { book: 'Psalm', chapter: 23, from: 1, to: 3 } },
      { id: newId('it'), kind: 'song', song: steady.id },
      { id: newId('it'), kind: 'song', song: 'gone', title: 'Old Hymn 41' },
    ] },
  ],
  backdrop: null,      // the picture that stands where black is (approved 13 December): { id, name, bg, poster, fit, keep }
  media: [
    { id: 'm1', name: 'Graphite.png', bg: MEDIA_BG.graphite, scaling: 'Scale to Fill' },
    { id: 'm2', name: 'Grid.png', bg: MEDIA_BG.grid, scaling: 'Scale to Fill' },
    { id: 'm3', name: 'Ember.png', bg: MEDIA_BG.ember, scaling: 'Scale to Fill' },
    { id: 'm4', name: 'Drift.mp4', bg: MEDIA_BG.drift, video: true, length: 94, loop: true, scaling: 'Scale to Fill' },
    { id: 'm5', name: 'Countdown.mp4', bg: MEDIA_BG.count, video: true, length: 300, loop: false, scaling: 'Scale to Fit' },
  ],
  mediaPlaylists: [{ id: 'mp1', name: 'Announcements', items: ['m2', 'm3', 'm4'], follow: null }],
  mediaTransition: { kind: 'Dissolve', time: .4 },
  themes: [mainTheme, lowerThird],
  versions: VERSIONS,
  mainTheme: mainTheme.id,
  stageLayouts,
  groups: [
    { name: 'Intro', color: '#9b59b6', key: 'I' }, { name: 'Verse 1', color: '#4285f4', key: 'A' }, { name: 'Verse 2', color: '#4285f4', key: 'S' }, { name: 'Verse 3', color: '#4285f4', key: 'D' },
    { name: 'Pre-chorus', color: '#34a86e', key: 'P' }, { name: 'Chorus', color: '#cc4eb4', key: 'C' }, { name: 'Bridge', color: '#f4a000', key: 'B' }, { name: 'Tag', color: '#78909c', key: 'T' }, { name: 'Ending', color: '#00acc1', key: 'E' },
  ],
  timers: [
    { id: newId('tm'), name: 'Sermon', kind: 'down', start: 1800, left: 1800, run: false },
    { id: newId('tm'), name: 'Service starts', kind: 'to', at: '10:30', left: 300, run: false },
    { id: newId('tm'), name: 'Since we began', kind: 'up', start: 0, left: 0, run: false },
  ],
  messages: [
    { id: newId('msg'), name: 'Phones', text: 'Please silence your phones', leaves: 0, look: 'Band' },
    { id: newId('msg'), name: 'Starting soon', text: 'Service begins in {timer:Service starts}', leaves: 0, look: 'Lower third' },
    { id: newId('msg'), name: 'Car lights', text: 'A car in the car park has its lights on', leaves: 20, look: 'Box' },
  ],
  props: [
    { id: newId('prop'), name: 'Church logo', clears: 0, objects: [obj('shape', 'Mark', { shape: 'rounded', fill: null, stroke: { w: 6, color: '#ffffff' }, frame: { x: 1600, y: 60, w: 250, h: 110 } }),
      obj('text', 'Name', { text: 'HARBOUR', frame: { x: 1600, y: 60, w: 250, h: 110 }, style: { size: 40, shadow: false } })] },
    { id: newId('prop'), name: 'Speaker name', clears: 30, objects: [obj('shape', 'Band', { shape: 'rect', fill: '#ff4a1a', frame: { x: 120, y: 860, w: 760, h: 120 } }),
      obj('text', 'Name', { text: 'Guest speaker', frame: { x: 150, y: 860, w: 700, h: 120 }, style: { size: 52, align: 'left', shadow: false } })] },
  ],
  macros: [
    { id: newId('mac'), name: 'Start of service', color: '#34c56b', atStart: false, steps: [{ do: 'clear', what: 'all' }, { do: 'audience', on: true }, { do: 'timer', what: 'start', name: 'Since we began' }, { do: 'media', id: 'm1' }] },
    { id: newId('mac'), name: 'Sermon', color: '#4285f4', atStart: false, steps: [{ do: 'clear', what: 'slide' }, { do: 'timer', what: 'start', name: 'Sermon' }, { do: 'prop', what: 'show', name: 'Speaker name' }] },
    { id: newId('mac'), name: 'End of service', color: '#ff4a1a', atStart: false, steps: [{ do: 'clear', what: 'all' }, { do: 'timer', what: 'stop', name: 'Sermon' }, { do: 'message', what: 'hide' }] },
  ],
  audio: [
    { id: newId('au'), name: 'Walk-in music', tracks: [{ name: 'Quiet Start', length: 214 }, { name: 'Open Doors', length: 187 }, { name: 'Gathering', length: 242 }] },
    { id: newId('au'), name: 'Walk-out music', tracks: [{ name: 'Go Well', length: 201 }] },
  ],
  screens: [
    { id: newId('scr'), kind: 'Audience', name: 'Main projector', purpose: 'room', to: 'Display: HP 27f', on: true, theme: null, layers: ['slide', 'media', 'props', 'messages', 'announcements'], colour: '#000000', edges: [0, 0, 0, 0], bgMode: 'solid', tint: '#4285f4' },
    { id: newId('scr'), kind: 'Audience', name: 'Stream', purpose: 'stream', to: 'NDI', ndiName: 'SoftPresenter Stream', receivers: 2, on: true, theme: lowerThird.id, layers: ['slide', 'props', 'messages'], colour: '#000000', edges: [0, 0, 0, 0], bgMode: 'clear', alpha: 'straight', tint: '#9b59b6' },
    { id: newId('scr'), kind: 'Audience', name: 'Lobby', purpose: 'lobby', to: 'Display: 3DTV', on: true, theme: null, layers: ['media', 'announcements'], colour: '#000000', edges: [58, 32, 58, 32], bgMode: 'solid', tint: '#f4a000', disconnected: true },
    { id: newId('scr'), kind: 'Stage', name: 'Confidence monitor', purpose: 'stage', to: 'Display: Stage TV', on: true, layout: stageLayouts[0].id, tint: '#34c56b' },
  ],
  settings: { sound: { main: 'default', music: { to: 'main', pair: 0 }, video: { to: 'main', pair: 0, level: 100 }, stream: { music: false, video: true } }, transition: { kind: 'Cut', time: .5, dir: 'Left' }, keyStyle: 'softpresenter', endMark: false, keyDoes: { Escape: 'clearAll', F1: 'clearAll', F2: 'clearSlide', F3: 'clearMedia', F4: 'clearProps', F5: 'clearAudio', F6: 'clearMessages', F7: 'nothing', F8: 'nothing', F9: 'nothing', F10: 'nothing', F11: 'nothing', F12: 'nothing', ' ': 'next', ArrowRight: 'next', ArrowLeft: 'previous', PageDown: 'next', PageUp: 'previous', Home: 'first', End: 'last', Period: 'clearAll' }, keysAdded: [], continuous: true, view: 'grid', size: 200, copyrightAt: 'first', ccliLicence: '0000000', remote: true },
  voxlive: { connected: true, key: 'vx_live_4f2a', screens: [
    { id: 'v1', name: 'Main captions', lang: 'Russian', mode: 'Captions', look: { size: 64, colour: '#ffffff', background: true, lines: 2 } },
    { id: 'v2', name: 'Scripture', lang: 'Ukrainian', mode: 'Scripture', look: { size: 52, colour: '#ffc400', background: false, lines: 3 } }] },
};

/* ───────── Bible reference data ───────── */
const BOOKS = [['GEN', 'Genesis', 50], ['EXO', 'Exodus', 40], ['LEV', 'Leviticus', 27], ['NUM', 'Numbers', 36], ['DEU', 'Deuteronomy', 34], ['JOS', 'Joshua', 24], ['JDG', 'Judges', 21], ['RUT', 'Ruth', 4], ['1SA', '1 Samuel', 31], ['2SA', '2 Samuel', 24], ['1KI', '1 Kings', 22], ['2KI', '2 Kings', 25], ['1CH', '1 Chronicles', 29], ['2CH', '2 Chronicles', 36], ['EZR', 'Ezra', 10], ['NEH', 'Nehemiah', 13], ['EST', 'Esther', 10], ['JOB', 'Job', 42], ['PSA', 'Psalm', 150], ['PRO', 'Proverbs', 31], ['ECC', 'Ecclesiastes', 12], ['SOL', 'Song of Solomon', 8], ['ISA', 'Isaiah', 66], ['JER', 'Jeremiah', 52], ['LAM', 'Lamentations', 5], ['EZE', 'Ezekiel', 48], ['DAN', 'Daniel', 12], ['HOS', 'Hosea', 14], ['JOE', 'Joel', 3], ['AMO', 'Amos', 9], ['OBA', 'Obadiah', 1], ['JON', 'Jonah', 4], ['MIC', 'Micah', 7], ['NAH', 'Nahum', 3], ['HAB', 'Habakkuk', 3], ['ZEP', 'Zephaniah', 3], ['HAG', 'Haggai', 2], ['ZEC', 'Zechariah', 14], ['MAL', 'Malachi', 4],
  ['MAT', 'Matthew', 28], ['MAR', 'Mark', 16], ['LUK', 'Luke', 24], ['JOH', 'John', 21], ['ACT', 'Acts', 28], ['ROM', 'Romans', 16], ['1CO', '1 Corinthians', 16], ['2CO', '2 Corinthians', 13], ['GAL', 'Galatians', 6], ['EPH', 'Ephesians', 6], ['PHI', 'Philippians', 4], ['COL', 'Colossians', 4], ['1TH', '1 Thessalonians', 5], ['2TH', '2 Thessalonians', 3], ['1TI', '1 Timothy', 6], ['2TI', '2 Timothy', 4], ['TIT', 'Titus', 3], ['PHM', 'Philemon', 1], ['HEB', 'Hebrews', 13], ['JAM', 'James', 5], ['1PE', '1 Peter', 5], ['2PE', '2 Peter', 3], ['1JO', '1 John', 5], ['2JO', '2 John', 1], ['3JO', '3 John', 1], ['JUD', 'Jude', 1], ['REV', 'Revelation', 22]]
  .map(([code, name, chapters]) => ({ code, name, chapters }));
// Other ways the sample books are typed, in English, Russian and Ukrainian. A Russian Psalm number is one less.
const BOOK_ALIASES = { jn: 'John', jhn: 'John', ps: 'Psalm', psa: 'Psalm', psalms: 'Psalm', gn: 'Genesis', rom: 'Romans', rm: 'Romans',
  'ин': 'John', 'иоанна': 'John', 'ів': 'John', 'івана': 'John', 'ин.': 'John', 'пс': 'Psalm*', 'псалом': 'Psalm*', 'быт': 'Genesis', 'бытие': 'Genesis', 'бут': 'Genesis', 'рим': 'Romans', 'римлянам': 'Romans' };
const BOOK_NAMES_RU = { Genesis: 'Бытие', Psalm: 'Псалом', John: 'От Иоанна', Romans: 'К Римлянам' };
// Russian (Synodal) names for all 66 books, full and short, in the order of BOOKS; what the operator reads when the Bible page is in Russian
const RU_FULL = ['Бытие', 'Исход', 'Левит', 'Числа', 'Второзаконие', 'Иисус Навин', 'Судьи', 'Руфь', '1 Царств', '2 Царств', '3 Царств', '4 Царств', '1 Паралипоменон', '2 Паралипоменон', 'Ездра', 'Неемия', 'Есфирь', 'Иов', 'Псалтирь', 'Притчи', 'Екклесиаст', 'Песнь песней', 'Исаия', 'Иеремия', 'Плач Иеремии', 'Иезекииль', 'Даниил', 'Осия', 'Иоиль', 'Амос', 'Авдий', 'Иона', 'Михей', 'Наум', 'Аввакум', 'Софония', 'Аггей', 'Захария', 'Малахия',
  'От Матфея', 'От Марка', 'От Луки', 'От Иоанна', 'Деяния', 'К Римлянам', '1 Коринфянам', '2 Коринфянам', 'К Галатам', 'К Ефесянам', 'К Филиппийцам', 'К Колоссянам', '1 Фессалоникийцам', '2 Фессалоникийцам', '1 Тимофею', '2 Тимофею', 'К Титу', 'К Филимону', 'К Евреям', 'Иакова', '1 Петра', '2 Петра', '1 Иоанна', '2 Иоанна', '3 Иоанна', 'Иуды', 'Откровение'];
const RU_SHORT = ['Быт', 'Исх', 'Лев', 'Чис', 'Втор', 'Нав', 'Суд', 'Руф', '1Цар', '2Цар', '3Цар', '4Цар', '1Пар', '2Пар', 'Езд', 'Неем', 'Есф', 'Иов', 'Пс', 'Прит', 'Еккл', 'Песн', 'Ис', 'Иер', 'Плач', 'Иез', 'Дан', 'Ос', 'Иоил', 'Ам', 'Авд', 'Ион', 'Мих', 'Наум', 'Авв', 'Соф', 'Агг', 'Зах', 'Мал',
  'Мф', 'Мк', 'Лк', 'Ин', 'Деян', 'Рим', '1Кор', '2Кор', 'Гал', 'Еф', 'Флп', 'Кол', '1Фес', '2Фес', '1Тим', '2Тим', 'Тит', 'Флм', 'Евр', 'Иак', '1Пет', '2Пет', '1Ин', '2Ин', '3Ин', 'Иуд', 'Откр'];
BOOKS.forEach((b, n) => { if (!BOOK_NAMES_RU[b.name]) BOOK_NAMES_RU[b.name] = RU_FULL[n]; });
const BIBLE_SAMPLE = 'Genesis 1, Psalm 23, John 1, John 3 and Romans 8';
const BIBLES_TO_DOWNLOAD = [['English', ['American Standard Version', "Young's Literal Translation", 'Geneva Bible', 'Darby Bible']], ['Deutsch', ['Luther 1912', 'Elberfelder 1905']], ['Français', ['Louis Segond', 'Darby (français)']],
  ['Español', ['Reina-Valera 1909', 'Versión Biblia Libre']], ['Português', ['Bíblia Livre']], ['Українська', ['Огієнка', 'Куліша']], ['Ἑλληνική', ['Robinson-Pierpont', 'SBL Greek New Testament']], ['עברית', ['Westminster Leningrad Codex']]];

/* ═════════ the Bible, until step 2 ═════════ */
const BIBLE_DATA = { bibles: { kjv: { name: 'King James Version', short: 'KJV', lang: 'en' }, syn: { name: 'Russian Synodal', short: 'RST', lang: 'ru' } }, text: { kjv: {}, syn: {} } };      // the Bible page waits for step 2 of the API

/* ═════════ the song catalog, until the app serves it ═════════ */
const CATALOG = { name: 'Worship Leader App', site: 'worshipleaderapp.com', langs: {}, songs: [] };      // the catalog comes with a later step of the API

/* ═════════ core.js ═════════ */
// Core: state, helpers, actions, menus and sheets, undo, drawing slides from objects and themes, and the show itself.
'use strict';

/* ───────── helpers ───────── */
const $ = id => document.getElementById(id);
const BR = html`<br>`;
const lines = s => html`${String(s == null ? '' : s).split('\n').map((l, n) => n ? [BR, l] : l)}`;
const two = n => String(n).padStart(2, '0');
const fmt = t => {
  const s = Math.abs(t);
  return (t < 0 ? '-' : '') + [Math.floor(s / 3600), Math.floor(s / 60) % 60, Math.floor(s % 60)].map(two).join(':');
};
const mmss = t => `${Math.floor(t / 60)}:${two(Math.floor(t % 60))}`;
const svg = (d, w = 1.4, s = 13) => html`<svg width="${s}" height="${s}" viewBox="0 0 13 13" fill="none" stroke="currentColor" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"><path d="${d}"/></svg>`;
// A label that swaps between two wordings keeps the width of the longer one, so nothing beside it moves when it changes.
const sw = (on, a, b) => html`<span class="ui-sw" data-w="${on ? b : a}">${on ? a : b}</span>`;
const I = {
  // what the editor adds (26 November): each kind drawn, so the row of them reads at a glance
  addText: svg('M3 3h7M6.500 3v7.500'), addShape: svg('M1.800 6.300h5v5h-5zM11.300 4.200a2.500 2.500 0 1 1-5 0 2.500 2.500 0 0 1 5 0z', 1.2),
  addPic: svg('M1.500 2.500h10v8h-10zM1.500 9l3-3 2.500 2.500L8.500 7l3 3M8.800 4.800h.01', 1.2), addWeb: svg('M6.500 1.500a5 5 0 1 0 0 10 5 5 0 0 0 0-10zM1.500 6.500h10M6.500 1.500c-1.700 1.600-1.700 8.400 0 10M6.500 1.500c1.700 1.600 1.700 8.400 0 10', 1.1),
  addNdi: svg('M6.500 6.500h.01M4.400 4.400a3 3 0 0 0 0 4.200M8.600 4.400a3 3 0 0 1 0 4.200M2.700 2.700a5.400 5.400 0 0 0 0 7.600M10.300 2.700a5.400 5.400 0 0 1 0 7.600', 1.2),
  addPhone: svg('M4 1.300h5v10.400H4zM6 9.900h1', 1.2), addLinked: svg('M6.500 1.500a5 5 0 1 0 0 10 5 5 0 0 0 0-10zM6.500 3.800v2.800l1.900 1.100', 1.2),
  addBox: svg('M1.800 2.800h9.400v7.400H1.800zM3.800 5.300h5.400M3.800 7.600h3.600', 1.2),
  undo: svg('M4.800 3L2.300 5.500 4.800 8M2.300 5.500h5.700a2.500 2.500 0 0 1 0 5H6.200', 1.4), redo: svg('M8.200 3l2.500 2.500L8.200 8M10.700 5.500H5a2.500 2.500 0 0 0 0 5h1.800', 1.4),
  note: svg('M5 10.300a1.700 1.700 0 1 1-1.700-1.700A1.700 1.700 0 0 1 5 10.300zM5 10.300V3.200l6-1.400v7.300M11 9a1.700 1.700 0 1 1-1.700-1.700A1.700 1.700 0 0 1 11 9z', 1.3),
  theme: svg('M6.500 2a4.500 4.500 0 1 0 0 9 4.500 4.500 0 0 0 0-9zM6.500 2v9M6.500 4.500h3.800M6.500 6.500h4.500M6.500 8.500h3.800', 1.2), template: svg('M2 3h9v7.500H2zM2 5.500h9M5.200 5.500v5', 1.2), layers: svg('M2 8.700l4.500 2 4.500-2M2 6l4.500 2 4.500-2-4.500-2z', 1.2), monitor: svg('M2 2.800h9v6H2zM4.800 11h3.400M6.500 8.800V11', 1.2),
  playlist: svg('M2 3.5h.01M2 6.5h.01M2 9.5h.01M4.800 3.500h6.200M4.800 6.500h6.200M4.800 9.500h6.200', 1.6), library: svg('M2.800 2.500v7.500M5.500 2.500v7.500M8 3.200l2.300 6.800M1.500 11h10', 1.5),
  list: svg('M2 3.5h9M2 6.5h9M2 9.5h9'), pen: svg('M2 11l.6-2.6L9 2l2 2-6.4 6.4z', 1.3), chev: svg('M3 5l3.5 3.5L10 5', 1.6), more: svg('M3 6.5h.01M6.5 6.5h.01M10 6.5h.01', 2.4),
  plus: svg('M6.5 2.5v8M2.5 6.5h8', 1.6), x: svg('M3 3l7 7M10 3l-7 7', 1.6), check: svg('M2.5 7l2.8 2.8L10.500 3.500', 1.8), back: svg('M8 2.5L4.5 6.500 8 10.500', 1.8),
  play: html`<svg width="12" height="12" viewBox="0 0 12 12" fill="currentColor"><path d="M3 1.5v9l7.5-4.5z"/></svg>`,
  pause: html`<svg width="12" height="12" viewBox="0 0 12 12" fill="currentColor"><rect x="2.5" y="2" width="2.5" height="8"/><rect x="7" y="2" width="2.5" height="8"/></svg>`,
  reset: svg('M2.5 6.5A4 4 0 1 0 6.5 2.5M8 1L6.5 2.5 8 4'), prev: svg('M8 2.5L4.5 6.5 8 10.500', 1.8), next: svg('M5 2.5l3.500 4-3.500 4', 1.8), fwd: svg('M10.5 6.5A4 4 0 1 1 6.5 2.5M5 1l1.5 1.5L5 4'),      // forward 10 seconds: a circle turning clockwise, open at the upper right, its head at the top pointing right; reset turns the other way (as built, 24 November)
  info: svg('M6.5 6v3.500M6.500 3.700h.01M6.500 1.500a5 5 0 1 0 0 10 5 5 0 0 0 0-10z'), words: svg('M2 3h9M2 6h9M2 9h5.500'), arr: svg('M2 4h6.500M2 9h6.500M9 2.500L11 4 9 5.500M9 7.500L11 9l-2 1.500'), notes: svg('M3 2h7v9H3zM5 4.500h3M5 6.500h3M5 8.500h2'),
  grid: svg('M2 2h3.700v3.700H2zM7.300 2H11v3.700H7.300zM2 7.300h3.700V11H2zM7.300 7.300H11V11H7.300z', 1.2), easy: svg('M2 3.500h9M2 6.500h9M2 9.500h9'), table: svg('M2 2.500h9v8H2zM2 5.500h9M5.500 2.500v8', 1.2),
  left: svg('M2 3h9M2 6.5h5.5M2 10h7.500'), center: svg('M2 3h9M3.800 6.500h5.400M2.800 10h7.400'), right: svg('M2 3h9M5.500 6.500H11M3.500 10H11'),
  top: svg('M2 2h9M6.500 11V5M4 7.500L6.500 5 9 7.500'), middle: svg('M2 6.500h9M6.500 1.500v3M6.500 11.500v-3'), bottom: svg('M2 11h9M6.500 2v6M4 5.500L6.500 8 9 5.500'),
  song: svg('M2 3h9v7.500H2zM4 5.500h5M4 7.800h3', 1.2), book: svg('M6.500 3.500C5 2.500 3.200 2.500 1.500 3v7.500c1.700-.500 3.500-.500 5 .500 1.500-1 3.300-1 5-.500V3c-1.700-.500-3.500-.500-5 .500zM6.500 3.500V11', 1.2),
  film: svg('M2 2.500h9v8H2zM4.200 2.500v8M8.800 2.500v8M2 6.500h2.200M8.800 6.500H11', 1.2), loop: svg('M3 5a3.500 3.500 0 0 1 6.500-1M10 8a3.500 3.500 0 0 1-6.500 1M9.500 2v2H7.500M3.500 11V9h2'), slot: svg('M2.500 2.500h8v8h-8z', 1.2),
  sound: svg('M2 5v3h2l3 2.500v-8L4 5zM9 4.500a3 3 0 0 1 0 4'), mute: svg('M2 5v3h2l3 2.500v-8L4 5zM9 5l2.500 3M11.500 5L9 8'),
  eye: svg('M1.500 6.500s2-3.500 5-3.500 5 3.500 5 3.500-2 3.500-5 3.500-5-3.500-5-3.500zM6.500 5a1.500 1.500 0 1 0 0 3 1.500 1.500 0 0 0 0-3z', 1.2), lock: svg('M3.500 6h6v5h-6zM4.800 6V4.300a1.700 1.700 0 0 1 3.400 0V6', 1.2),
};

let toastTimer;
/* ───────── notices: one system (the owner, 22 November: "we need to fix how any notice shows up") ─────────
   Where: one line in the top bar's middle, between the find box and the clock, so it never covers the previews, the slides
   or the media strip, and nothing moves when it comes or goes. One at a time; a newer one takes the place of the older.
   What earns one: trouble (amber dot), a refusal that says why nothing happened, and things that happen out of sight (added
   to another playlist, copied, a file read or written, the app's answers). Never a confirmation of what the operator just
   did and can see (undone, opened, removed: Undo is the way back).
   How long: information 4 s; trouble 8 s; one that needs an answer (a song changed outside) stays until answered. Every
   notice has an × that is always there; clicking an action answers it. */
// The owner chose this on 22 November ("i like that idea better it saves on real estate and has all messages in one place"):
// a status button in the top bar's middle, and the list it opens. Trouble and questions are counted in amber; what happens
// out of sight goes in the list with a quiet dot; a refusal is a brief cue at the place of action, never an entry.
const NOTES = []; let noteSeq = 0;      // the list, newest first
function toast(text, o = {}) { NOTES.unshift({ id: ++noteSeq, kind: o.kind || 'info', text, time: new Date(), seen: false, action: o.action || null }); if (NOTES.length > 40) NOTES.length = 40; renderNote(); }
const trouble = (text, o = {}) => toast(text, { ...o, kind: 'trouble' });
// A refusal (why nothing happened): a brief cue under what was clicked, or under the preview's readout when it was a key
let lastAct = { rect: null, at: 0 };
function refuse(text) {
  const near = Date.now() - lastAct.at < 600 && lastAct.rect, foot = document.querySelector('#pgFoot .txtline') || document.querySelector('#pgFoot');
  const r = near || (foot && foot.getBoundingClientRect()); let h = $('hint');
  if (!h) { h = document.createElement('div'); h.id = 'hint'; h.className = 'hint'; h.setAttribute('role', 'status'); document.body.appendChild(h); }
  h.textContent = text; h.classList.add('on');
  const w = Math.min(360, innerWidth - 20); h.style.maxWidth = w + 'px';
  if (r) { h.style.left = Math.max(10, Math.min(r.left, innerWidth - w - 10)) + 'px'; h.style.top = Math.min(r.bottom + 6, innerHeight - 50) + 'px'; }
  clearTimeout(h._t); h._t = setTimeout(() => h.classList.remove('on'), 2400);
}
// questions waiting for an answer: kept in place until answered (today, a song changed outside SoftPresenter)
const openAsks = () => { if (typeof REMOTE !== 'undefined' && REMOTE.on) return remoteAsks(); const s = state.changedOutside && songById(state.changedOutside);
  // a device that wants to show its screen (Ask me each time): nothing of its picture is taken before Allow
  const m = state.mirrorAsk ? [{ kind: 'ask', text: `${state.mirrorAsk} wants to show its screen.`, actions: [['Allow', 'mirror:allow'], ['Don’t Allow', 'mirror:deny']] }] : [];
  return [...m, ...(s ? [{ kind: 'ask', html: html`<b>${s.title}</b> was changed outside SoftPresenter. Read it again from its file, or keep SoftPresenter’s version and write it over the file?`, actions: [['Reload', 'outside:reload'], ['Keep mine', 'outside:keep']] }] : [])]; };
// what the slot shows
function renderNote() {
  const el = $('note'); if (!el) return;
    const asks = openAsks(), unseen = NOTES.filter(n => !n.seen), bad = asks.length + unseen.filter(n => n.kind === 'trouble').length, info = unseen.length - unseen.filter(n => n.kind === 'trouble').length;
    el.className = 'note nb';
    // In the dashboard look it is a key that says what it is, NOTICES, with a lamp, and it sits with the other keys at the right
    // of the bar (the owner, 9 December: "hard to understand what that button is at first glance and its just in an awkwared
    // stop"). The lamp is dark with nothing new, white with something new, orange with a number when something needs you.
    if (state.tabLook) { const home = document.querySelector('.top-right'); if (home && el.parentNode !== home) home.insertBefore(el, $('outAudience'));
      // The lamp's colour says what kind is waiting, the most pressing first: red, something went wrong; amber, a warning or a
      // question that needs an answer; blue, an update is ready; white, something new to read. Dark: nothing new.
      const has = k => unseen.some(n => n.kind === k), lvl = has('trouble') ? 'err' : asks.length || has('warn') ? 'warn' : has('update') ? 'upd' : unseen.length ? 'new' : '';
      const n = asks.length + unseen.filter(x => x.kind === 'trouble' || x.kind === 'warn').length, say = { err: 'Something went wrong: click to see', warn: asks.length ? 'A question is waiting: click to answer it' : 'A warning: click to see', upd: 'An update is ready', new: 'New notices', '': 'Notices' }[lvl];
      put(el, html`<button class="nbtn nkey ${lvl} ${state.notesOpen ? 'open' : ''}" data-a="notesOpen" aria-label="Notices${lvl ? ': ' + say : ''}" title="${say}"><i class="led"></i><span>Notices</span><b class="mono">${n ? (asks.length && n === asks.length ? '?' : n) : ''}</b></button>`); }      // the number's room is always kept, so the key never changes width
    else
    put(el, html`<button class="nbtn ${bad ? 'warn' : info ? 'new' : ''} ${state.notesOpen ? 'open' : ''}" data-a="notesOpen" aria-label="Notices${bad ? `: ${bad} need${bad === 1 ? 's' : ''} you` : info ? ': new' : ''}" title="${asks.length ? 'A question is waiting: click to answer it' : bad ? 'Something went wrong: click to see' : info ? 'New notices' : 'Notices'}">${svg('M3 4.500h7M3 7h7M3 9.500h4.500', 1.3)}${bad ? html`<b>${asks.length && !unseen.some(n => n.kind === 'trouble') ? '?' : bad}</b>` : info ? html`<i class="nd"></i>` : ''}</button>`);
    renderNotesPanel();
}
// The list: a panel under the button, newest first, every notice's full text, its time and its buttons; questions first.
// Opening it marks everything seen; Clear All empties it (a question stays until answered).
function renderNotesPanel() {      // times in the computer's 12- or 24-hour way, no AM/PM, like the clock
  let p = $('notesPanel'); if (!state.notesOpen) { if (p) p.remove(); return; }
  if (!p) { p = document.createElement('div'); p.id = 'notesPanel'; p.className = 'notes'; p.setAttribute('role', 'dialog'); p.setAttribute('aria-label', 'Notices'); document.body.appendChild(p); }
  const b = document.querySelector('.nbtn'), r = b && b.getBoundingClientRect(), w = 380; p.style.left = r ? Math.max(10, Math.min(r.left + r.width / 2 - w / 2, innerWidth - w - 10)) + 'px' : '50%'; p.style.top = r ? r.bottom + 8 + 'px' : '60px';
  const asks = openAsks(), hm = d => d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }).replace(/\s?[AaPp]\.?[Mm]\.?$/, ''), mark = k => html`<i class="nk ${k}">${k === 'ask' ? '?' : ''}</i>`;
  const row = n => html`<div class="nrow ${n.kind} ${n.seen ? 'seen' : ''}">${mark(n.kind)}<div class="nt"><p>${n.html || n.text}</p>${(n.actions || (n.action ? [n.action] : [])).length ? html`<div class="nacts">${(n.actions || [n.action]).map(([t, a], k) => html`<button class="btn sm ${k === 0 && n.kind === 'ask' ? 'primary' : ''}" data-a="${a}">${t}</button>`)}</div>` : ''}</div>${n.time ? html`<span class="ntime mono">${hm(n.time)}</span>` : ''}</div>`;
  put(p, html`<div class="nhead"><b>Notices</b><span class="sp"></span><button class="btn sm" data-a="notesClear" ${{ disabled: !NOTES.length }}>Clear All</button></div>
    <div class="nlist">${asks.map(row)}${NOTES.length ? NOTES.map(row) : asks.length ? '' : html`<p class="nnone">Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.</p>`}</div>`);
}
document.addEventListener('mousedown', e => { if (state.notesOpen && !e.target.closest('#notesPanel, .nbtn')) A.notesOpen(); });      // a click elsewhere closes it

/* ───────── state: what this browser is looking at, and what the screens hold ───────── */
const state = {
  mode: 'show',                               // show | bible | edit | themes | settings
  src: { type: 'pl', id: DOC.playlists[0].id }, srcMenu: false, filter: '',
  openItem: null, openSong: DOC.songs[1].id, picked: { deck: null, set: [] }, itemPick: [], itemAnchor: null, itemCursor: null, heldDeck: null, songPick: [], mediaPick: [], arrOpen: {},
  live: null,                                 // { deck, q, s }: where the show is
  on: null,                                   // what the screens hold: { slide, songId, kind, title, group, n, total }
  mediaOn: null, mediaPl: null, video: { playing: true, pos: 0, loop: true, mute: true },
  build: 0, cue: null, propsOn: [], message: null, messageLeft: 0, ann: null, vox: null, advanceLeft: 0,
  audio: { pl: null, track: 0, pos: 0, playing: false, volume: 80, through: true, shuffle: false, crossfade: 3 },
  audience: true, stage: true, monitor: 'Audience', tab: 'Timers', stageMsg: '', test: 'off', identify: false,
  bible: { ref: { book: 'John', chapter: 3, from: 16, to: 18 }, rows: [{ bible: 'syn', verse: 'verse1', ref: 'ref1' }, { bible: 'kjv', verse: 'verse2', ref: 'ref2' }],
    opts: { per: 'verse', numbers: false, name: false, refAt: 'every', theme: null }, view: 'page', lists: true, fold: true, side: 'books', history: [], installed: [], hint: [] },
  edit: { target: null, k: 0 }, sels: [], itab: 'Text', reflow: false, liveEdit: false, zoom: 'Fit', gridOn: false,
  themeSel: { theme: DOC.mainTheme, tpl: null },
  section: 'Screens', menu: null, sheet: null, clip: null, changedOutside: null,
};
state.openItem = DOC.playlists[0].items[3].id;

/* ───────── lookups ───────── */
const byId = (list, id) => list.find(x => x.id === id);
const songById = id => byId(DOC.songs, id);
const mediaById = id => byId(DOC.media, id);
const playlist = () => byId(DOC.playlists, state.src.id);
const groupColour = name => { const g = DOC.groups.find(x => x.name === name) || DOC.groups.find(x => name.toLowerCase().startsWith(x.name.toLowerCase().split(' ')[0])); return g ? g.color : '#808080'; };
const slideWords = (s, role) => (s.objects.find(o => o.role === (role || 'main')) || s.objects.find(o => o.kind === 'text' && !o.linked) || { text: '' }).text || '';
const allWords = s => s.objects.filter(o => o.kind === 'text').map(o => o.text).join('\n');

/* ───────── actions: every control names one, so there is one click handler ───────── */
const A = {}, C = {}, M = {};
function act(str, el, ev) {
  const n = str.indexOf(':'), name = n < 0 ? str : str.slice(0, n), args = n < 0 ? [] : str.slice(n + 1).split(',');
  if (!A[name]) return console.warn('No action called', name);
  return A[name](args, el, ev);
}

// A menu: [{ t: label, f: what it does, on: ticked, sub: [...], sep: true, dim: true }]
function openMenu(items, x, y) { state.menu = { stack: [items.filter(Boolean)], x, y }; renderMenu(); }
function closeMenu() { if (state.menu) { state.menu = null; renderMenu(); } }
function renderMenu() {
  const m = state.menu, el = $('menu');
  if (!m) { el.hidden = true; el.replaceChildren(); return; }
  const items = m.stack[m.stack.length - 1];
  el.hidden = false;
  put(el, m.stack.length > 1 ? html`<button class="ui-mi back" data-a="menuBack">${I.back} Back</button>` : '',
    items.map((it, n) => it.sep ? html`<i class="ui-sep"></i>` : it.head ? html`<span class="ui-mh">${it.head}</span>`
      : html`<button class="ui-mi ${it.dim ? 'dim' : ''}" data-a="menuPick:${n}"><span class="ck">${it.on ? I.check : ''}</span><span class="t">${it.t}</span>${it.sub ? html`<span class="go">${I.next}</span>` : it.k ? html`<kbd>${keyText(it.k)}</kbd>` : ''}</button>`));
  const w = 232, h = el.offsetHeight;
  el.style.left = Math.max(8, Math.min(m.x, innerWidth - w - 8)) + 'px';
  el.style.top = Math.max(8, Math.min(m.y, innerHeight - h - 8)) + 'px';
  const first = el.querySelector('.ui-mi:not(.dim):not(.back)'); if (first) first.focus({ preventScroll: true });      // so the arrows and Enter work in it at once
}
A.menuBack = () => { state.menu.stack.pop(); renderMenu(); };
A.menuPick = ([n]) => {
  const it = state.menu.stack[state.menu.stack.length - 1][+n];
  if (it.dim) return;
  if (it.sub) { state.menu.stack.push(it.sub.filter(Boolean)); return renderMenu(); }
  closeMenu(); if (it.f) it.f();
};
A.menu = ([kind, ...args], el) => { const r = el.getBoundingClientRect(); openMenu(M[kind](args), r.left, r.bottom + 4); };

// A sheet: a small window over the page. { title, body, buttons: [{ t, f, primary }], wide }
// sh.key: a sheet drawn again under the same key is the same sheet changed, so it keeps its scroll and focus
function openSheet(sh) { const again = !!(sh.key && state.sheet && state.sheet.key === sh.key); state.sheet = sh; renderSheet(again); if (again) return; const first = $('sheet').querySelector('input, textarea, select'); if (first) first.focus(); }
function closeSheet() { const was = state.sheet; state.sheet = null; state.capture = null; renderSheet(); if (was && was.shut) was.shut(); }      // shut: what a sheet does however it is left
function renderSheet(keep = false) {
  const s = state.sheet, el = $('sheet'), sb = keep && el.querySelector('.ui-sb'), at = sb ? sb.scrollTop : 0;
  const had = keep && el.contains(document.activeElement) ? document.activeElement : null, hk = had && (had.getAttribute('data-a') || had.getAttribute('data-c'));
  if (!s) { el.hidden = true; el.replaceChildren(); return; }
  el.hidden = false;
  setTimeout(() => fitAll(el), 0);
  put(el, html`<div class="ui-sheet ${s.wide ? 'wide' : ''} ${s.cls || ''}"><div class="ui-sh"><b>${s.title}</b><button class="iconbtn" data-a="sheetClose" aria-label="Close">${I.x}</button></div>
    <div class="ui-sb">${s.body}</div><div class="ui-sf">${s.note ? html`<span class="sub">${s.note}</span>` : html`<span></span>`}
      ${(s.buttons || [{ t: 'Done' }]).map((b, n) => html`<button class="btn ${b.primary ? 'primary' : ''}" data-a="sheetBtn:${n}" ${{ disabled: !!b.off, title: b.off && b.why ? b.why : null }}>${b.t}</button>`)}</div></div>`);      // off: greyed, with why as its hover
  if (at) el.querySelector('.ui-sb').scrollTop = at;
  if (hk) { const g = el.querySelector(`[data-a="${CSS.escape(hk)}"], [data-c="${CSS.escape(hk)}"]`); if (g) g.focus({ preventScroll: true }); }
}
A.sheetClose = () => closeSheet();
A.sheetBtn = ([n]) => { const b = (state.sheet.buttons || [{ t: 'Done' }])[+n]; if (b.f && b.f() === false) return; if (!b.keep) closeSheet(); };
function ask(title, label, value, done, more = {}) {
  openSheet({ title, body: html`<label class="ui-f"><span class="cap">${label}</span><input class="field" id="askVal" value="${value}" ${{ placeholder: more.placeholder || null }}></label>${more.extra || ''}`,
    note: more.note, buttons: [{ t: 'Cancel' }, { t: more.ok || 'OK', primary: true, f: () => { const v = $('askVal').value.trim(); if (!v && !more.allowEmpty) return false; done(v); } }] });
}
// Undo covers it, so it goes at once: no question and no notice. (Only what can't be undone asks, with confirmDo.)
const undoable = (_q, _w, _b, done) => done();
function confirmDo(title, text, ok, done) { openSheet({ title, body: html`<p class="ui-p">${text}</p>`, buttons: [{ t: 'Cancel' }, { t: ok, primary: true, f: done }] }); }
const field = (label, inner) => html`<label class="ui-f"><span class="cap">${label}</span>${inner}</label>`;
const options = (list, now) => html`${list.map(x => { const [v, t] = Array.isArray(x) ? x : [x, x]; return html`<option value="${v}" ${{ selected: String(v) === String(now) }}>${t}</option>`; })}`;
// more: { value: attributes for that one button }, such as a reason it is greyed
const seg = (list, now, action, more = {}) => html`<div class="seg">${list.map(x => { const [v, t] = Array.isArray(x) ? x : [x, x]; return html`<button class="${String(v) === String(now) ? 'on' : ''}" data-a="${action}:${v}" ${more[v] || null}>${t}</button>`; })}</div>`;

/* ───────── undo: every change to what is saved goes through mutate ───────── */
let undoStack = [], redoStack = [];
function restore(json) {      // timers and props that are counting keep counting: only what was edited goes back
  const d = JSON.parse(json), running = new Map([...DOC.timers, ...DOC.props].map(x => [x.id, x]));
  for (const k of Object.keys(DOC)) delete DOC[k]; Object.assign(DOC, d);
  for (const t of DOC.timers) { const was = running.get(t.id); if (was) { t.left = was.left; t.run = was.run; } }
  for (const p of DOC.props) { const was = running.get(p.id); if (was && was.left != null) p.left = was.left; }
}
function mutate(fn) {
  undoStack.push(JSON.stringify(DOC)); if (undoStack.length > 80) undoStack.shift(); redoStack = [];
  fn();
  if (state.mode === 'edit' && state.edit.target && state.edit.target.type === 'slide' && typeof catTouched === 'function') catTouched(songById(state.edit.target.songId));      // a song from the catalog, changed here, is never updated from it
  afterChange();
}
// After a change or an undo, anything this page was pointing at may be gone: point it somewhere that exists.
function fixState() {
  deckCache = null;
  if (state.monScreen && !byId(DOC.screens, state.monScreen)) state.monScreen = null;
  if (state.cue && !deckByKey(state.cue.deck)) state.cue = null;
  if (state.live && state.live.deck === 'bible-held' && !state.heldBible) state.live = null;
  if (!DOC.settings.sound) DOC.settings.sound = { main: 'default', music: { to: 'main', pair: 0 }, video: { to: 'main', pair: 0, level: 100 }, stream: { music: false, video: true } };
  if (state.src.type === 'pl' && !byId(DOC.playlists, state.src.id)) state.src = { type: 'pl', id: DOC.playlists[0].id };
  if (state.src.type === 'lib' && state.src.id !== 'all' && !byId(DOC.libraries, state.src.id)) state.src = { type: 'lib', id: 'all' };
  if (state.src.type === 'cat' && !catOn()) state.src = { type: 'lib', id: 'all' };
  if (state.src.type === 'vox') state.src = { type: 'pl', id: DOC.playlists[0].id };
  if (!songById(state.openSong)) state.openSong = (DOC.songs[0] || {}).id;
  if (state.mediaView && !byId(DOC.mediaPlaylists, state.mediaView)) state.mediaView = null;
  if (state.mediaOn && !mediaById(state.mediaOn)) state.mediaOn = null;
  state.songPick = state.songPick.filter(songById); state.mediaPick = state.mediaPick.filter(mediaById);
  if (state.message && !byId(DOC.messages, state.message)) state.message = null;
  state.propsOn = state.propsOn.filter(id => byId(DOC.props, id));
  if (state.ann && !(state.ann.song ? songById(state.ann.song) : annMedia())) state.ann = null;
  const t = state.edit.target;
  if (t && t.type === 'slide' && !songById(t.songId)) state.edit.target = { type: 'slide', songId: DOC.songs[0].id, k: 0 };
  if (t && t.type === 'prop' && !byId(DOC.props, t.id)) state.edit.target = { type: 'prop', id: (DOC.props[0] || {}).id };
  if (t && t.type === 'layout' && !byId(DOC.stageLayouts, t.id)) state.edit.target = { type: 'layout', id: DOC.stageLayouts[0].id };
  if (!byId(DOC.themes, state.themeSel.theme)) state.themeSel = { theme: DOC.mainTheme, tpl: null };
}
function afterChange() {   // the screens are left alone unless Live Edit is on
  fixState();
  if (state.live && state.layers_slide) {
    const d = deckByKey(state.live.deck);
    if (!d || !d.slides) { state.live = null; }
    else { state.live.q = Math.min(state.live.q, d.seq.length - 1); if (state.liveEdit) putUp(); }
  }
  render();
}
A.notesOpen = () => { state.notesOpen = !state.notesOpen; renderNote(); if (!state.notesOpen) { NOTES.forEach(n => { n.seen = true; }); renderNote(); } };      // seen once looked at, when the list closes
A.notesClear = () => { NOTES.length = 0; renderNote(); };
A.undo = () => { const u = undoStack.pop(); if (!u) return refuse('Nothing to undo'); redoStack.push(JSON.stringify(DOC)); restore(u); state.sels = []; afterChange();  };
A.redo = () => { const u = redoStack.pop(); if (!u) return refuse('Nothing to redo'); undoStack.push(JSON.stringify(DOC)); restore(u); state.sels = []; afterChange();  };

/* ───────── themes: a slide's box takes its place and look from the template unless it sets its own ───────── */
const themeFor = (song, themeId) => byId(DOC.themes, themeId || (song && song.theme) || DOC.mainTheme) || DOC.themes[0];
function templateFor(slide, song, kind, themeId, version) {
  const th = themeFor(song, themeId), fits = t => t.for === kind || t.for === 'both';
  const inVer = version && th.templates.filter(t => t.version === version && fits(t));      // a version wins over a slide's own template: changing the look is its point
  if (!(inVer && inVer.length) && slide.template) { const t = byId(th.templates, slide.template); if (t && !t.version) return t; }
  const fit = inVer && inVer.length ? inVer : th.templates.filter(t => !t.version && fits(t));
  if (kind === 'songs') { const two = slide.objects.some(o => o.role === 'translation' && o.text); return fit.find(t => t.objects.some(o => o.role === 'translation') === two) || fit[0] || th.templates[0]; }
  return fit[0] || th.templates[0];
}
const full = o => ({ ...o, frame: o.frame || { x: 460, y: 440, w: 1000, h: 200 }, style: o.kind === 'text' ? { ...DEF_STYLE, ...(o.style || {}) } : undefined });
function resolved(slide, ctx) {
  if (ctx.raw) return { bg: ctx.bg || '#000000', objects: slide.objects.map(full) };
  const th = themeFor(ctx.song, ctx.theme), tpl = templateFor(slide, ctx.song, ctx.kind || 'songs', ctx.theme, ctx.version);
  const boxes = tpl.objects.filter(o => o.role);
  // A template's shapes, pictures and videos go behind the words, except those it names in inFront (the app's in_front, dev.25):
  // those are drawn over the words, in their order
  const front = new Set(tpl.inFront || []), lay = o => ({ ...full(o), fromTheme: true });
  return { bg: th.bg, picture: th.picture,
    objects: [...tpl.objects.filter(o => !o.role && !front.has(o.id)).map(lay),
      ...slide.objects.filter(o => !(tpl.version && o.role && !boxes.some(x => x.role === o.role))).map(o => { const b = o.role && boxes.find(x => x.role === o.role);      // in a version, words with no box of theirs (the translation, say) are left off
        return { ...o, frame: o.frame || (b && b.frame) || { x: 120, y: 340, w: 1680, h: 400 }, style: o.kind === 'text' ? { ...DEF_STYLE, ...(b ? b.style : {}), ...(o.style || {}) } : undefined }; }),
      ...tpl.objects.filter(o => !o.role && front.has(o.id)).map(lay)] };
}

const CLIP = { triangle: 'polygon(50% 0,100% 100%,0 100%)', rhombus: 'polygon(50% 0,100% 50%,50% 100%,0 50%)', hexagon: 'polygon(25% 0,75% 0,100% 50%,75% 100%,25% 100%,0 50%)',
  star: 'polygon(50% 0,61% 35%,98% 35%,68% 57%,79% 91%,50% 70%,21% 91%,32% 57%,2% 35%,39% 35%)', arrow: 'polygon(0 30%,62% 30%,62% 0,100% 50%,62% 100%,62% 70%,0 70%)' };
const fillCSS = o => !o.gradient ? (o.fill || 'transparent') : o.gradient.kind === 'radial' ? `radial-gradient(circle, ${o.fill || '#000'}, ${o.gradient.to})` : `linear-gradient(${o.gradient.angle}deg, ${o.fill || '#000'}, ${o.gradient.to})`;

function linkedValue(o, ctx) {
  const now = new Date(), tm = DOC.timers.find(t => t.name === o.timer) || DOC.timers[0];
  switch (o.linked) {
    case 'clock': return now.toLocaleTimeString('en-GB').slice(0, 5);
    case 'date': return now.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' });
    case 'timer': return tm ? fmt(tm.left) : '';      // the time only, never the timer's name, as the app draws it
    case 'title': return ctx.title || (ctx.song ? ctx.song.title : 'Song title');
    case 'group': return ctx.slide ? ctx.slide.group || '' : '';
    case 'label': return ctx.slide ? ctx.slide.label || '' : '';
    case 'notes': return ctx.notes != null ? ctx.notes : ctx.slide ? ctx.slide.notes || '' : '';
    case 'next': return ctx.nextWords != null ? ctx.nextWords : 'The next slide’s words';
    case 'current': return ctx.currentWords != null ? ctx.currentWords : 'The words on screen';
    case 'stagemsg': return state.stageMsg;
    case 'copyright': return copyrightLine(ctx.song);
  }
  return '';
}
function copyrightLine(song) {
  if (!song) return '';
  const i = song.info || {}, parts = [];
  if (i.author) parts.push(i.author); if (i.year || i.publisher) parts.push(`© ${[i.year, i.publisher].filter(Boolean).join(' ')}`);
  if (i.ccli) parts.push(`CCLI Song # ${i.ccli}`); if (DOC.settings.ccliLicence) parts.push(`CCLI Licence # ${DOC.settings.ccliLicence}`);
  if (song.from && DOC.settings.catCredit && typeof CATALOG !== 'undefined') parts.push(`Songs: ${CATALOG.name}`);      // only if the church chooses it (Settings › Integrations)
  return parts.join(' · ');
}

// The app makes text that doesn't fit its box smaller until it does (and, if asked, bigger until it fills it).
// Here the real letters are measured after they are drawn.
function fitAll(root) {
  for (const el of root.querySelectorAll('.ob.text[data-fit]')) {
    const inner = el.firstElementChild; if (!el.clientHeight || inner.isContentEditable) continue;
    const [base, mode] = el.dataset.fit.split(','); let size = +base;
    const over = () => inner.scrollHeight > el.clientHeight + 1 || inner.scrollWidth > el.clientWidth + 1;
    el.style.fontSize = size + 'cqw';
    if (mode.includes('down')) for (let n = 0; n < 40 && over(); n++) { size *= .93; el.style.fontSize = size + 'cqw'; }
    if (mode.includes('up') && !over()) { for (let n = 0; n < 16 && !over(); n++) { size *= 1.07; el.style.fontSize = size + 'cqw'; } size /= 1.07; el.style.fontSize = size + 'cqw'; }
  }
  for (const m of root.querySelectorAll('.lv-end')) placeEndMark(m);
}
// The end of a song's mark, "*    *    *": under the lowest of the slide's own words, centred on their box, at 80% of the size of
// the largest words (an asterisk is a small mark; less is lost at the back of a room), in their colour and shadow, half a line
// of the largest words below them. It is a layer of its own beside the words,
// never inside their box, so the words keep their size and place. Where there is no room for it under the words (above the
// slide's bottom, or the copyright line when that shows), it isn't drawn: the words matter more.
// The end mark's look belongs to the theme (the owner, 27 November: "would be nice to be able to edit it, bigger, smaller"):
// which mark (SoftProjector's seven), its size against the words, its colour (the words' unless chosen), and its place.
const END_MARKS = ['*', '-', '°', '•', '●', '▪', '■'];
const endMarkOf = th => ({ mark: '*', size: 80, color: '', at: 'under', ...((th && th.endMark) || {}) });
const endMarkText = em => [em.mark, em.mark, em.mark].join('    ');
function placeEndMark(m) {
  const sl = m.parentElement, R = sl.getBoundingClientRect(); if (!R.height) return;
  const words = [...sl.querySelectorAll('.ob.text:not(.fromtheme)')].filter(o => o.firstElementChild && o.firstElementChild.textContent.trim());
  if (!words.length) { m.style.visibility = 'hidden'; return; }
  const bottom = o => o.firstElementChild.getBoundingClientRect().bottom, size = o => parseFloat(getComputedStyle(o).fontSize);
  const low = words.reduce((a, o) => bottom(o) > bottom(a) ? o : a), big = words.reduce((a, o) => size(o) > size(a) ? o : a), look = getComputedStyle(big.firstElementChild);
  const fs = size(big), box = low.getBoundingClientRect();
  const k = (+m.dataset.size || 80) / 100;
  m.style.fontSize = big.style.fontSize && big.style.fontSize.endsWith('cqw') ? parseFloat(big.style.fontSize) * k + 'cqw' : fs * k + 'px';
  m.style.color = m.dataset.color || look.color; m.style.textShadow = look.textShadow; m.style.fontFamily = look.fontFamily;
  const cp = sl.parentElement && sl.parentElement.querySelector('.lv-copy'), mh = m.getBoundingClientRect().height;
  const limit = (cp ? cp.getBoundingClientRect().top - R.top : R.height * .97) - mh, top = bottom(low) - R.top + fs * .5;
  if (top > limit) { m.style.visibility = 'hidden'; return; }
  const at = m.dataset.at === 'bottom' ? limit : top;      // at the bottom of the screen: as low as it may go (over the copyright line when that shows)
  m.style.top = at / R.height * 100 + '%'; m.style.left = (box.left + box.width / 2 - R.left) / R.width * 100 + '%'; m.style.visibility = 'visible';
}
// The clicks a slide's builds take: each object that comes on with a click (a paragraph at a time if asked), then each that goes off.
function buildSteps(slide) {
  const out = [];
  for (const o of slide.objects) { const b = o.build; if (b && b.in && b.in !== 'None' && /click/i.test(b.when || '')) { const units = b.byPara && o.kind === 'text' ? Math.max(1, (o.text || '').split('\n').length) : 1; for (let u = 0; u < units; u++) out.push({ id: o.id, phase: 'in' }); } }
  for (const o of slide.objects) if (o.build && o.build.out && o.build.out !== 'None') out.push({ id: o.id, phase: 'out' });
  return out;
}
/* ───────── words styled inside a box (the owner, 23 November) ───────── */
// A box's words are plain text (o.text); o.spans says where some of them differ from the box: { from, to, ...look }, offsets
// being this page's own string positions (the app's unit is turned into these where its data comes in). A span's look overrides
// the box's style, which overrides the theme. Alignment, spacing, bullets and the rest stay the box's.
const WORD_LOOK = ['font', 'size', 'bold', 'italic', 'underline', 'strike', 'color'];
// The words cut where any span starts or ends (and at extra cuts), each piece with the look its spans give it.
function runsOf(text, spans, cuts = []) {
  const at = new Set([0, text.length]), len = text.length;
  for (const n of [...cuts, ...(spans || []).flatMap(sp => [sp.from, sp.to])]) if (n > 0 && n < len) at.add(n);
  const edges = [...at].sort((a, b) => a - b), out = [];
  for (let k = 0; k + 1 < edges.length; k++) {
    const from = edges[k], to = edges[k + 1], look = {};
    for (const sp of spans || []) if (sp.from <= from && sp.to >= to) for (const p of WORD_LOOK) if (sp[p] !== undefined) look[p] = sp[p];
    out.push({ from, to, look: Object.fromEntries(WORD_LOOK.filter(p => p in look).map(p => [p, look[p]])) });
  }
  return out;
}
const sameLook = (a, b) => WORD_LOOK.every(p => a[p] === b[p]);
// Spans kept tidy: no overlaps, neighbours with the same look joined, and nothing that only repeats the box (a word set back to
// the box's look follows the box again).
function tidySpans(text, spans, box) {
  const out = [];
  for (const r of runsOf(text, spans)) {
    const look = {}; for (const p of WORD_LOOK) if (r.look[p] !== undefined && !(box && box[p] === r.look[p])) look[p] = r.look[p];
    if (!Object.keys(look).length) continue;
    const last = out[out.length - 1];
    if (last && last.to === r.from && sameLook(last, look)) last.to = r.to; else out.push({ from: r.from, to: r.to, ...look });
  }
  return out;
}
// Words retyped elsewhere (the words editor): spans over the unchanged start and end keep their words; the changed middle takes a
// span's look only from one that covered all of it.
function remapSpans(was, now, spans) {
  if (!spans || !spans.length || was === now) return spans;
  let pre = 0; while (pre < was.length && pre < now.length && was[pre] === now[pre]) pre++;
  let suf = 0; while (suf < was.length - pre && suf < now.length - pre && was[was.length - 1 - suf] === now[now.length - 1 - suf]) suf++;
  const d = now.length - was.length, oldEnd = was.length - suf;
  const start = x => x >= oldEnd ? x + d : x <= pre ? x : now.length - suf, end = x => x <= pre ? x : x >= oldEnd ? x + d : pre;      // words put in where a span starts or ends stay outside it
  return tidySpans(now, spans.map(sp => ({ ...sp, from: start(sp.from), to: end(sp.to) })).filter(sp => sp.to > sp.from));
}
// New words for a box (the words editor): its spans follow the words that stayed.
function setWords(o, text) { const sp = remapSpans(o.text || '', text, o.spans); o.text = text; if (sp && sp.length) o.spans = sp; else delete o.spans; }
const decoCSS = l => [l.underline && 'underline', l.strike && 'line-through'].filter(Boolean).join(' ') || 'none';
// One piece's look, against its box: the size as a share of the box's, so fitting the box to its words shrinks every piece alike.
const runCSS = (look, s) => { const l = { ...s, ...look };
  return `font-family:${FONTS[l.font] || FONTS[DEF_FONT]};font-size:${+(l.size / s.size).toFixed(4)}em;font-weight:${l.bold ? 700 : 400};font-style:${l.italic ? 'italic' : 'normal'};text-decoration:${decoCSS(l)};color:${l.color};`; };
// The words of a box drawn piece by piece. Each piece carries its look (data-look) so that what is typed can be read back with
// its styling; a bullet or number is drawn but not typed (data-pre). hl: the words picked while the inspector is being used.
function styledWords(text, o, s, paras, hl) {
  const out = [], pre = n => s.bullets === 'none' || !text ? '' : html`<span data-pre="" contenteditable="false">${s.bullets === 'numbers' ? `${n + 1}. ` : '• '}</span>`;
  let line = 0; out.push(pre(0));
  for (const r of runsOf(text, o.spans, hl ? [hl.from, hl.to] : [])) {
    const parts = text.slice(r.from, r.to).split('\n'), on = hl && r.from >= hl.from && r.to <= hl.to;
    for (let i = 0; i < parts.length; i++) {
      if (i) { line++; if (paras && line >= paras) return out; out.push(BR, pre(line)); }
      if (parts[i]) out.push(html`<span class="${on ? 'tsel' : ''}" data-look="${JSON.stringify(r.look)}" style="${runCSS(r.look, s)}">${parts[i]}</span>`);
    }
  }
  return out;
}
function objHTML(o, ctx, ed) {
  if (o.hidden && !ed) return '';
  const f = o.frame, picked = ed && state.sels.includes(o.id), solo = picked && state.sels.length === 1;
  const cls = `ob ${o.kind}${picked ? ' picked' : ''}${o.hidden ? ' ghost' : ''}${o.locked ? ' locked' : ''}${o.fromTheme ? ' fromtheme' : ''}`;
  const flip = (o.flipH || o.flipV || o.rotation) ? `transform:rotate(${o.rotation || 0}deg) scale(${o.flipH ? -1 : 1},${o.flipV ? -1 : 1});` : '';
  const place = `left:${f.x / 19.2}%;top:${f.y / 10.8}%;width:${f.w / 19.2}%;height:${f.h / 10.8}%;opacity:${o.opacity == null ? 1 : o.opacity};${flip}`;
  const handles = solo && !o.locked ? ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'].map(h => html`<i class="hd h-${h}" data-hd="${h}"></i>`) : '';
  const at = { 'data-ob': ed && !o.fromTheme ? o.id : null };
  const badge = ed && o.build && (o.build.in !== 'None' || o.build.out !== 'None') ? html`<i class="ed-badge">BUILD</i>` : '';
  const border = o.stroke && o.stroke.w ? `border:${o.stroke.w / 19.2}cqw solid ${o.stroke.color};` : '';
  const shadow = o.shadow ? 'filter:drop-shadow(0 .4cqw .8cqw rgba(0,0,0,.6));' : '';
  let bd = {}, paras = 0;
  if (ctx.play && o.build) {      // builds are played where the show is drawn
    const b = o.build, kind = (b.in || 'None').toLowerCase().replace(/ /g, '-'), from = (b.from || 'Left').toLowerCase(), steps = ctx.play.steps;
    const mine = steps.map((x, i) => x.id === o.id ? i : -1).filter(i => i >= 0), ins = mine.filter(i => steps[i].phase === 'in'), gone = mine.find(i => steps[i].phase === 'out');
    if (gone != null && gone < ctx.play.done) return '';
    if (ins.length) { const shown = ins.filter(i => i < ctx.play.done).length; if (!shown) return ''; if (b.byPara && o.kind === 'text') paras = shown; bd = { 'data-bdstep': ins[shown - 1], 'data-bdk': `${kind},${from}` }; }
    else if (b.in && b.in !== 'None') bd = { 'data-bd': `${kind},${from},${b.delay || 0}` };
  }
  if (o.kind === 'text') {
    const s = o.style, hl = ed && state.tsel && state.tsel.id === o.id && typeof wordsPicked === 'function' ? wordsPicked() : null;
    let text = o.linked ? linkedValue(o, ctx) : o.text || '';
    const pieces = !o.linked && ((o.spans && o.spans.length) || hl || (ed && s.bullets !== 'none'));      // words styled in the box, or being styled
    if (!pieces) {
      if (paras) text = text.split('\n').slice(0, paras).join('\n');
      if (s.bullets !== 'none' && text) text = text.split('\n').map((l, n) => (s.bullets === 'numbers' ? `${n + 1}. ` : '• ') + l).join('\n');
    }
    const look = `font-family:${FONTS[s.font] || FONTS[DEF_FONT]};font-size:${s.size / 19.2}cqw;font-weight:${s.bold ? 700 : 400};font-style:${s.italic ? 'italic' : 'normal'};text-decoration:${pieces ? 'none' : decoCSS(s)};`
      + `color:${s.color};text-align:${s.align};justify-content:${{ top: 'flex-start', middle: 'center', bottom: 'flex-end' }[s.valign]};letter-spacing:${s.spacing / 19.2}cqw;line-height:${s.lineHeight};`
      + `text-transform:${{ none: 'none', upper: 'uppercase', lower: 'lowercase', title: 'capitalize' }[s.caps]};`
      + (s.shadow ? `text-shadow:${(Math.cos(s.shadowAngle * Math.PI / 180) * s.shadowOffset / 19.2).toFixed(3)}cqw ${(-Math.sin(s.shadowAngle * Math.PI / 180) * s.shadowOffset / 19.2).toFixed(3)}cqw ${s.shadowBlur / 19.2}cqw rgba(0,0,0,${s.shadowOpacity});` : '') + (['T', 'R', 'B', 'L'].some(k => s['margin' + k] ?? s.margin) ? `padding:${['T', 'R', 'B', 'L'].map(k => (s['margin' + k] ?? s.margin ?? 0) / 19.2 + 'cqw').join(' ')};` : '') + (s.stroke ? `-webkit-text-stroke:${2 * s.strokeWidth / 19.2}cqw ${s.strokeColor || '#000'};paint-order:stroke fill;` : '')      // the app strokes twice the outline's width under the fill, so the outline shows its width outside the letters
      + ((o.fill || o.gradient) ? `background:${fillCSS(o)};` : '') + border;
    const words = pieces ? styledWords(text, o, s, paras, hl) : lines(text);
    const inner = s.bg ? html`<span class="tx-bg" style="background:${s.bg}">${words}</span>` : words;
    const fit = { 'data-fit': s.scroll === 'none' && /up|down/i.test(s.scaling) ? `${s.size / 19.2},${s.scaling.toLowerCase()}` : null };
    return html`<div class="${cls}${o.linked ? ' linked' : ''}${s.scroll !== 'none' ? ' ticker sc-' + s.scroll : ''}" ${at} ${bd} ${fit} style="${place}${look}"><div class="tx-in" ${{ 'data-tx': ed && !o.linked ? o.id : null }}>${inner}</div>${badge}${handles}</div>`;
  }
  let look;
  if (o.kind === 'image' || o.kind === 'video') { const m = mediaById(o.media); look = `background:${m ? m.bg : '#222'};`; }
  else if (o.kind === 'screen') { const scr = o.source === 'main' ? null : byId(DOC.screens, o.source);      // a live picture of an audience screen, on a stage layout
    return html`<div class="${cls} ob-screen" ${at} ${bd} style="${place}${shadow}"><div class="ob-scr">${screenHTML(scr)}</div><span class="ob-tag">⧉ ${scr ? scr.name : 'Audience screens'}</span>${badge}${handles}</div>`; }
  else if (o.kind === 'web') look = 'background:repeating-linear-gradient(45deg, rgba(255,255,255,.07) 0 6%, transparent 6% 12%), rgba(30,32,36,.62);border:.15cqw dashed rgba(255,255,255,.4);';      // solid: what is behind it in the layers is covered, as on the screens
  else if (o.kind === 'mirror') { const dev = mirrorSet().on && state.mirrorDevice;      // a device shows only where a box is, while its slide is live; it never puts itself on a screen
    if (!dev && !ed) return '';
    return html`<div class="${cls} ob-ndi ob-mirror ${dev ? '' : 'empty'}" ${at} ${bd} style="${place}${shadow}"><span class="ob-tag">📱 ${dev ? state.mirrorDevice : 'AirPlay'}</span>${badge}${handles}</div>`; }
  else if (o.kind === 'ndi') { const src = ndiSource(o.source), here = !!o.source && ndiHere(o.source);      // a picture coming in over NDI, as a web page comes in
    if (!here && !ed) return '';      // on the screens (after the app holds the last picture two seconds) and in the lists, a source that isn't sending isn't there
    const state_ = !o.source ? 'empty' : here ? '' : 'gone';      // no source chosen yet: a plain dashed box, as an empty web page's; one not sending: amber
    return html`<div class="${cls} ob-ndi ${state_}" ${at} ${bd} style="${place}${shadow}"><span class="ob-tag">NDI · ${!o.source ? 'choose a source' : src ? src.name : o.source}${!o.source || here ? '' : ndiState() === 'none' ? ' · NDI isn’t installed' : ' · not sending'}</span>${badge}${handles}</div>`; }
  else look = `background:${fillCSS(o)};${CLIP[o.shape] ? `clip-path:${CLIP[o.shape]};` : `border-radius:${o.shape === 'ellipse' ? '50%' : o.shape === 'rounded' ? '3cqw' : '0'};${border}`}`;
  const mark = o.kind === 'web' ? html`<span class="ob-tag">🌐 ${o.url || ''}</span>` : o.kind === 'video' ? html`<span class="ob-tag">▶ VIDEO</span>` : '';
  return html`<div class="${cls}" ${at} ${bd} style="${place}${look}${shadow}">${mark}${badge}${handles}</div>`;
}
// One slide as HTML: the theme's colour, the slide's own media, then its objects.
function slideHTML(slide, ctx = {}, ed = false) {
  if (slide.pending && !ed) return html`<div class="bg" style="background:#111"></div><div class="sl-words">${slide.label || 'A page'}…</div>`;      // a PDF's page still being drawn
  if (slide.img && !ed) return html`<div class="bg" style="background:#000"></div><div class="sl-words">${slideWords(slide)}</div><img class="sl-img" src="${slide.img}" alt="" draggable="false">`;      // the words show if the picture can't be had      // the app's own picture of it (Remote Control)
  const r = resolved(slide, ctx), m = slide.media && !ctx.noMedia ? mediaById(slide.media) : null;
  return html`${ctx.noBg ? '' : html`<div class="bg" style="background:${r.picture ? (mediaById(r.picture) || {}).bg || r.bg : r.bg}"></div>`}${m ? html`<div class="bg" style="background:${m.bg}"></div>` : ''}${r.objects.map(o => objHTML(o, { ...ctx, slide }, ed))}`;
}
const thumb = (slide, ctx) => html`<div class="thumb">${slide ? slideHTML(slide, ctx) : ''}</div>`;

/* ───────── Bible text and passages ───────── */
const bibleText = (bible, book, ch, v) => ((BIBLE_DATA.text[bible] || {})[book] || {})[ch] ? BIBLE_DATA.text[bible][book][ch][v] || '' : '';
const chapterVerses = (book, ch) => Object.keys((BIBLE_DATA.text.kjv[book] || {})[ch] || {}).map(Number);
function refTitle(p, bible) {
  const ru = bible && BIBLE_DATA.bibles[bible] && BIBLE_DATA.bibles[bible].lang === 'ru';
  const name = ru ? BOOK_NAMES_RU[p.book] || p.book : p.book, ch = ru && p.book === 'Psalm' ? p.chapter - 1 : p.chapter;
  return `${name} ${ch}:${p.from}${p.to && p.to !== p.from ? '-' + p.to : ''}`;
}
function passageSlides(p) {
  const b = state.bible, rows = b.rows.filter(r => r.bible !== 'none'), o = b.opts;
  if (!rows.length) return [];
  const vs = chapterVerses(p.book, p.chapter).filter(v => v >= p.from && v <= (p.to || p.from));
  const one = rows.length === 1;
  const make = (key, group, verses, refFor) => ({ id: `b-${p.book}-${p.chapter}-${key}`, group, label: '', notes: '', enabled: true, actions: [], media: null, advance: 0, bible: true, v: verses[0], template: o.tpl || null,
    objects: rows.flatMap((r, n) => {
      const name = o.name ? ` · ${BIBLE_DATA.bibles[r.bible].short}` : '';
      const text = verses.map(v => (o.numbers || verses.length > 1 ? v + ' ' : '') + bibleText(r.bible, p.book, p.chapter, v)).join(' ');
      const small = verses.length > 2 ? { size: 30 } : null;
      const t = { id: `${key}-${r.verse}`, kind: 'text', name: `Verse ${n + 1}`, role: r.verse, text, opacity: 1, ...(one ? { frame: { x: 130, y: 130, w: 1660, h: 660 }, style: { size: verses.length > 2 ? 38 : 60 } } : small ? { style: small } : {}) };
      const ref = refFor ? { id: `${key}-${r.ref}`, kind: 'text', name: `Reference ${n + 1}`, role: r.ref, text: refTitle(refFor, r.bible) + name, opacity: 1, ...(one ? { frame: { x: 130, y: 820, w: 1660, h: 100 }, style: { size: 46 } } : {}) } : null;
      return ref && r.ref !== 'none' ? [t, ref] : [t];
    }) });
  if (o.per === 'passage') return vs.length ? [make(`${p.from}-${p.to}`, refTitle(p), vs, o.refAt === 'none' ? null : p)] : [];
  return vs.map((v, n) => make(String(v), `${p.book} ${p.chapter}:${v}`, [v],
    o.refAt === 'every' ? { ...p, from: v, to: v } : o.refAt === 'passage-every' ? p : o.refAt === 'last' ? (n === vs.length - 1 ? p : null) : null));
}

/* ───────── decks: what the middle column lists, each a song, a passage or one tile ───────── */
function seqOf(song) {
  const on = song.slides.map((s, i) => s.enabled ? i : -1).filter(i => i >= 0);
  const a = song.arrangement && byId(song.arrangements, song.arrangement);
  return a ? a.groups.flatMap(g => on.filter(i => song.slides[i].group === g)) : on;
}
const songDeck = (s, key, item) => ({ key, kind: 'song', title: s.title, song: s, slides: s.slides, seq: seqOf(s), ctx: { song: s, kind: 'songs', version: item && item.version }, item });      // an item's tiles are drawn in the version it shows with
function itemDeck(it) {
  if (it.kind === 'song' || (it.kind === 'placeholder' && it.song)) { const s = songById(it.song); return s ? { ...songDeck(s, it.id, it), slot: it.kind === 'placeholder' ? it.name : null } : { key: it.id, kind: 'missing', title: it.title || 'A song that can’t be found', item: it }; }
  if (it.kind === 'passage') { const sl = passageSlides(it.passage); return { key: it.id, kind: 'passage', title: refTitle(it.passage), slides: sl, seq: sl.map((_, i) => i), ctx: { kind: 'bible', theme: state.bible.opts.theme, version: it.version }, item: it }; }
  if (it.kind === 'header') return { key: it.id, kind: 'header', title: it.name, item: it };
  if (it.kind === 'app') { const sl = wordsSlide(it.name, it.name); sl.id = 'app-' + it.id; return { key: it.id, kind: 'passage', app: true, title: it.name, slides: [sl], seq: [0], ctx: { raw: true, bg: '#000000' }, item: it }; }      // something only the real app can open, such as a saved Bible passage
  if (it.kind === 'media') { const m = mediaById(it.media); return { key: it.id, kind: 'media', title: m ? mediaLabel(m) : 'A picture or video that has gone', media: m, item: it }; }
  if (it.kind === 'mediaPlaylist') { const mp = byId(DOC.mediaPlaylists, it.mp); return { key: it.id, kind: 'mediaPlaylist', title: mp ? mp.name : 'A media playlist that has gone', mp, item: it }; }
  return { key: it.id, kind: 'placeholder', title: it.name, item: it };
}
function voxDeck() {
  const slides = DOC.voxlive.screens.map(v => ({ id: 'vox-' + v.id, group: v.name, label: `${v.lang} · ${v.mode}`, notes: '', enabled: true, actions: [], media: null, vox: v.id,
    objects: [{ id: 'voxt-' + v.id, kind: 'text', name: 'Test pattern', text: `VoxLive\n${v.name}`, frame: { x: 160, y: 300, w: 1600, h: 480 }, style: { size: 90, color: '#7ad7ff', shadow: false }, opacity: 1 }] }));
  return { key: 'vox', kind: 'vox', title: 'VoxLive', slides, seq: slides.map((_, i) => i), ctx: { raw: true, bg: '#04121c' } };
}
function bibleDeck() {
  const r = state.bible.ref, per = state.bible.opts.per === 'verse', vs = chapterVerses(r.book, r.chapter);
  const sl = passageSlides(per ? { ...r, from: vs[0], to: vs[vs.length - 1] } : r);
  return { key: 'bible', kind: 'passage', title: `${r.book} ${r.chapter}`, slides: sl, seq: sl.map((_, i) => i), ctx: { kind: 'bible', theme: state.bible.opts.theme } };
}
let deckCache = null;
function decks() {
  if (deckCache) return deckCache;
  if (state.src.type === 'lib') { const s = songById(state.openSong); return deckCache = s ? [songDeck(s, 'lib-' + s.id)] : []; }
  if (state.src.type === 'vox') return deckCache = [voxDeck()];
  if (state.src.type === 'cat') { const s = catSongs().find(x => x.id === state.openCat) || catSongs()[0]; if (s) state.openCat = s.id; return deckCache = s ? [songDeck(s, 'cat-' + s.id)] : []; }      // a catalog song, to look at
  return deckCache = playlist().items.map(itemDeck);
}
const deckByKey = key => key === 'bible' ? bibleDeck() : key === 'bible-held' ? state.heldBible : key === 'vox' ? voxDeck() : decks().find(d => d.key === key) || (state.heldDeck && state.heldDeck.key === key ? state.heldDeck : undefined);      // heldDeck: the song on screen after its item left the playlist
const liveSlideIndex = () => { const d = state.live && deckByKey(state.live.deck); return d && d.seq ? (state.live.q >= 0 ? d.seq[state.live.q] : state.live.s) : -1; };
const isLive = (key, s) => !!state.live && !!state.on && state.live.deck === key && liveSlideIndex() === s;

/* ───────── the show ───────── */
Object.defineProperty(state, 'layers_slide', { get: () => !!state.on });
const layerOn = k => ({ slide: !!state.on, media: !!state.mediaOn, props: state.propsOn.length > 0, messages: !!state.message, audio: state.audio.playing, announcements: !!state.ann })[k];
/* The backdrop (approved 13 December; the owner: "a photo that alwyas stays up even when media or clearall is hit, so that
   image is basicly the same as the "black" on the screen, its unphased by anything"). One picture under every layer, where
   black is. It is not a layer: nothing clears it, no lamp lights for it, and "anything on screen" stays false with only it
   up. It shows on an audience screen that shows media and is not see-through or a key (a keyed screen sends words over a
   camera; a picture under them would cover it). ?backdrop=old draws the page without it. */
const backdrop = () => state.bdOld ? null : DOC.backdrop || null;
const bdShows = scr => !scr || (scr.kind === 'Audience' && !scr.keyOf && scr.bgMode !== 'clear' && (!scr.layers || scr.layers.includes('media')));
const bdIs = m => !!backdrop() && !!m && backdrop().id === m.id;
const bdStyle = b => b.poster ? `background:#000 url('${b.poster}') center/${b.fit === 'fit' ? 'contain' : 'cover'} no-repeat` : `background:${b.bg}`;
const anythingOn = () => ['slide', 'media', 'props', 'messages', 'audio', 'announcements'].some(layerOn);
const videoOn = () => { const m = state.mediaOn && mediaById(state.mediaOn); return m && m.video ? m : null; };
// The announcements layer plays a song's slides in turn, or a picture or video from the media strip (as built, 24 November).
// Clicking what plays there (or last played there) again plays it there again, never as media.
const annMedia = () => state.ann && state.ann.media ? mediaById(state.ann.media) : null;
const annName = () => { const a = state.ann, s = a && a.song && songById(a.song), m = annMedia(); return s ? s.title : m ? mediaLabel(m) : ''; };
function playAnnMedia(id) { const m = mediaById(id); if (!m) return; state.ann = { media: id }; state.annLast = id; state.annOffSlides = false;
  state.annVideo = { pos: 0, playing: !!m.video, loop: !!m.loop, mute: false }; render(); }
// The one video row under the preview acts on the media video, or else on a video announcement
const rowVideo = () => { const m = videoOn(); if (m) return { m, v: state.video, key: 'video' }; const a = annMedia(); return a && a.video && state.annVideo ? { m: a, v: state.annVideo, key: 'annVideo' } : null; };
const lenText = t => t >= 3600 ? `${Math.floor(t / 3600)}:${two(Math.floor(t / 60) % 60)}:${two(Math.floor(t % 60))}` : mmss(t);      // a video's length on its tile
const transitionFor = (slide, song) => (slide && slide.transition) || (song && song.transition) || DOC.settings.transition;

function putUp() {
  const d = deckByKey(state.live.deck); if (!d || !d.slides) return;
  const s = liveSlideIndex(), slide = d.slides[s]; if (!slide) return;
  state.on = { slide: clone(slide), songId: d.song ? d.song.id : null, kind: d.ctx.kind, raw: d.ctx.raw, bg: d.ctx.bg, theme: d.ctx.theme, title: d.title, group: slide.group, n: state.live.q >= 0 ? state.live.q + 1 : s + 1, total: d.seq.length,
    tr: transitionFor(slide, d.song), stamp: Date.now() };
  state.lastOff = null;      // something new is up: Show Again has nothing to bring back
}
const screenIsStale = () => { if (!state.live || !state.on) return false; const d = deckByKey(state.live.deck), sl = d && d.slides && d.slides[liveSlideIndex()]; return !!sl && JSON.stringify(sl) !== JSON.stringify(state.on.slide); };

function go(key, q, s) {
  if (state.heldDeck && key !== state.heldDeck.key) state.heldDeck = null;
  // Theme versions: one switched on before anything is up waits for the next item; otherwise the next item ends it unless it
  // is kept; an item set to show with a version brings it, until the item after it.
  if (state.version) { if (state.version.from == null) state.version.from = key; else if (!state.version.keep && key !== state.version.from) state.version = null; }
  { const it = (deckByKey(key) || {}).item; if (it && it.version && byId(DOC.versions, it.version) && !(state.version && state.version.from === key)) state.version = { id: it.version, from: key, keep: !!it.versionKeep, item: true }; }
  if (state.ann) state.annOffSlides = true;      // the owner, 22 November: a slide going up takes the announcements off every screen that shows slides, until they are started again
  const d = deckByKey(key); if (!d || !d.slides || !d.slides.length) return;
  if (key !== 'bible-held') state.heldBible = null;      // the cue stays while what is on screen runs on; Enter takes it
  if (q == null) q = d.seq.indexOf(s);             // a slide switched off, or left out of the arrangement, can still be clicked
  state.live = { deck: key, q, s: q >= 0 ? d.seq[q] : s };
  if (state.cue && state.cue.deck === key && state.cue.q === q) state.cue = null;      // running into the cued slide uses it up
  state.vox = null; state.build = 0; putUp();
  const slide = d.slides[state.live.s];
  if (slide.vox) state.vox = slide.vox;
  if (slide.media) showMedia(slide.media, true);
  state.advanceLeft = slide.advance || 0;
  (slide.actions || []).forEach(runStep);
  if (key === 'bible') noteHistory();
  else if (key !== 'vox') state.openItem = key;
  render();
  followLive();
}
// Keep the slide that is on screen in view: clear of the title bar stuck at the top and of the fade above the shelf at the bottom.
// The readout under the preview takes the slides to the one on screen, opening its item (it was "Go to the Slide on Screen" in the Mac menu)
A.goLiveSlide = () => { const l = state.live; if (!l) return; if (state.mode !== 'show') state.mode = 'show'; if (decks().some(d => d.key === l.deck)) state.openItem = l.deck; render(); requestAnimationFrame(() => followLive('.live')); };
function followLive(sel = '.live') {
  const el = document.querySelector(`#slides ${sel}[data-a^="go"]`) || document.querySelector(`${sel}[data-a^="go"]`), how = 'auto';      // at once: an animated scroll can be cut short by the next key press and leave the slide out of view
  if (el && el.closest('#slides')) {
    const box = $('slides'), r = el.getBoundingClientRect(), b = box.getBoundingClientRect(), top = 60, bottom = 44;
    if (r.top < b.top + top) box.scrollTo({ top: box.scrollTop + r.top - b.top - top, behavior: how });
    else if (r.bottom > b.bottom - bottom) box.scrollTo({ top: box.scrollTop + r.bottom - b.bottom + bottom, behavior: how });
  } else if (el) el.scrollIntoView({ block: 'nearest', behavior: how });
  const row = document.querySelector('#left .item.live'); if (row) row.scrollIntoView({ block: 'nearest', behavior: how });      // and its row in the list on the left
}
// The item that is open on the left is where the keys are aimed. When it is not the one on screen (Up, Down or a click moved it),
// Next or Previous starts it from its first slide instead of carrying on in the song that is showing.
function aimed(dir = 1) {
  if (state.mode !== 'show' || !state.live) return null;
  const all = decks(), open = all.find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem));
  if (!open || open.key === state.live.deck) return null;
  // What was last shown came from outside the playlist (a verse from the Bible page, say). While it is still on screen, Next
  // keeps stepping through it; once it is cleared, Next starts the open item (the app, c1b3afe; the owner: "if you open a
  // song in playlist, next should be the song not bible verse since they clicked on song")
  // …and at the reading's last slide, Next goes on to the open item (the app, 34e61d7): Next moves what the audience sees;
  // opening an item only lines it up. Previous at its first slide still stays.
  if (!all.some(x => x.key === state.live.deck) && state.on) { const d = deckByKey(state.live.deck);
    if (!(dir > 0 && d && d.seq && state.live.q >= d.seq.length - 1 && state.build >= buildSteps(state.on.slide).length)) return null; }
  return (open.slides && open.seq.length) || (open.kind === 'media' && open.media) || (open.kind === 'mediaPlaylist' && open.mp) ? open : null;
}
// The cue: a slide or verse picked by the keyboard (a search, or Up and Down), ready to go on screen. It is never orange:
// nothing is on screen until Enter, Space or Right puts it there. Before then the arrows move it; afterwards they move what is live.
function setCue(key, q, s) {
  const d = deckByKey(key); if (!d || !d.slides || !d.seq.length) { state.cue = null; return; }
  if (q == null || q < 0) q = d.seq.indexOf(s); if (q < 0) q = 0; state.cue = { deck: key, q, s: d.seq[q] };
}
const cueIsLive = () => !!state.cue && !!state.live && !!state.on && state.live.deck === state.cue.deck && state.live.q === state.cue.q;
// a cue belongs to the view it was made in: a verse in Bible, a slide in Service
const cueHere = () => !!state.cue && !cueIsLive() && (state.mode === 'bible' ? state.cue.deck === 'bible' : state.mode === 'show' && state.cue.deck !== 'bible');
const isCued = (key, q, s) => !!state.cue && !cueIsLive() && state.cue.deck === key && (q >= 0 ? state.cue.q === q : state.cue.s === s);
function moveCue(dir) {
  const c = state.cue, d = c && deckByKey(c.deck); if (!d) return;
  const q = c.q + dir; if (q < 0 || q >= d.seq.length) return;      // at either end nothing moves and nothing is said (the owner: those notices are not needed)
  state.cue = { deck: c.deck, q, s: d.seq[q] }; render(); followLive('.cued');
}
function goCue() { const c = state.cue; state.cue = null; go(c.deck, c.q, c.s); }
// Something opened by the keyboard is cued at its first slide, unless it is the one on screen, which simply carries on.
function cueFirst(key) { const d = deckByKey(key); if (!d || !d.slides || !d.seq.length || (state.live && state.on && state.live.deck === key)) { state.cue = null; return; } setCue(key, 0); }
function step(dir) {
  // With nothing on screen, Space puts the cue on (the arrows only move it: see the key handler). With something on screen,
  // Space and the arrows keep running that, so a song can be finished; Enter takes the cue.
  if (cueHere()) { if (!state.on) return dir > 0 ? goCue() : moveCue(-1); }
  const aim = cueHere() ? null : aimed(dir);
  if (aim) return aim.slides ? go(aim.key, 0) : aim.kind === 'media' ? showMedia(aim.media.id) : playMediaPlaylist(aim.mp.id);
  let d = state.live && deckByKey(state.live.deck);
  if (!d || !d.slides) {
    if (state.mode === 'bible') { const bd = bibleDeck(), at = state.bible.opts.per === 'verse' ? Math.max(0, bd.slides.findIndex(sl => sl.v === state.bible.ref.from)) : 0; return go('bible', at); }
    const start = decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem) && x.slides) || decks().find(x => x.slides && x.slides.length);
    return start && go(start.key, 0);
  }
  if (state.on && !state.vox) {      // Next sets a slide's click builds going in order before it moves on; Previous takes them back
    const total = buildSteps(state.on.slide).length;
    if (dir > 0 && state.build < total) { state.build++; return renderMonitor(); }
    if (dir < 0 && state.build > 0) { state.build--; return renderMonitor(); }
  }
  const q = (state.live.q >= 0 ? state.live.q : d.seq.findIndex(i => i > state.live.s) - (dir > 0 ? 1 : 0)) + dir;
  if (q >= 0 && q < d.seq.length) return go(d.key, q);
  if (d.song && d.song.loop && dir > 0) return go(d.key, 0);
  // At an end, Next and Previous stay put and say nothing (the owner: those notices are not needed): the last verse of a passage,
  // a song from elsewhere, a library's song, Continuous off, or either end of the playlist.
  if (d.key.startsWith('bible') || (d === state.heldDeck && !decks().some(x => x.key === d.key)) || d.key === 'vox' || state.src.type !== 'pl' || !DOC.settings.continuous) return;
  const all = decks(), at = all.findIndex(x => x.key === d.key);
  for (let n = at + dir; n >= 0 && n < all.length; n += dir) if (all[n].slides && all[n].seq.length && (all[n].kind === 'song' || all[n].kind === 'passage')) return go(all[n].key, dir > 0 ? 0 : all[n].seq.length - 1);   // on through songs and passages; over media, placeholders and headers
}
// What Next would put on, for the line under the preview's counter (the app, 34e61d7; the owner may take the line out later).
// Empty when Next would show nothing new: a click build still to come, a slide picked and waiting for Enter, a reading's
// last verse with nothing lined up.
function nextWhat() {
  if (typeof REMOTE === 'object' && REMOTE.on) return '';      // the app decides what Next does; the page doesn't guess
  if (state.mode !== 'show' && state.mode !== 'bible') return '';
  if (cueHere() && !state.on) return '';
  if (state.on && !state.vox && state.build < buildSteps(state.on.slide).length) return '';
  const start = x => x.slides ? `${x.title}, slide 1` : x.kind === 'media' && x.media ? x.media.name : x.mp ? x.mp.name : '';
  /* A picture or video on screen by itself (the owner, 10 December): no "Next:", since nothing is waiting behind it. Only a
     media playlist, which moves on by its own timer, names what its timer brings. */
  if (!state.on && state.mediaOn && !(!state.mediaPl && (mediaById(state.mediaOn) || {}).end === 'next')) { const mp = state.mediaPl && byId(DOC.mediaPlaylists, state.mediaPl.id), nm = mp && mp.items.length > 1 && mediaById(mp.items[(state.mediaPl.n + 1) % mp.items.length]); return nm ? mediaLabel(nm) : ''; }
  const aim = cueHere() ? null : aimed(1); if (aim) return start(aim);
  const d = state.live && deckByKey(state.live.deck);
  if (!d || !d.slides) { if (state.mode === 'bible') return ''; const s = decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem) && x.slides) || decks().find(x => x.slides && x.slides.length); return s ? start(s) : ''; }
  const q = (state.live.q >= 0 ? state.live.q : d.seq.findIndex(i => i > state.live.s) - 1) + 1, name = k => (d.slides[d.seq[k]] || {}).group || `Slide ${k + 1}`;
  if (q >= 0 && q < d.seq.length) return name(q);
  if (d.song && d.song.loop) return name(0);
  if (d.key.startsWith('bible') || d.key === 'vox' || state.src.type !== 'pl' || !decks().some(x => x.key === d.key)) return '';
  if (!DOC.settings.continuous) return 'Nothing — Continuous is off';
  const all = decks(), at = all.findIndex(x => x.key === d.key);
  for (let n = at + 1; n < all.length; n++) if (all[n].slides && all[n].seq.length && (all[n].kind === 'song' || all[n].kind === 'passage')) return start(all[n]);
  return 'Nothing — end of the playlist';
}
function clear(layer) {
  for (const k of layer === 'all' ? ['slide', 'media', 'props', 'messages', 'audio', 'announcements'] : [layer]) {
    if (k === 'slide') { if (state.on) state.lastOff = { ...state.on, hidden: false }; state.on = null; state.vox = null; state.advanceLeft = 0; }      // Show Again can bring it back
    if (k === 'media') { mediaActsLeave(state.mediaOn, null); state.mediaOn = null; state.mediaPl = null; }
    if (k === 'props') state.propsOn = [];
    if (k === 'messages') state.message = null;
    if (layer === 'all') state.stageMsg = '';      // Clear All clears all: the message on the stage too (the owner, 9 December: "clear all should litterly clear all")
    if (k === 'audio') { state.audio.playing = false; if (typeof syncAudio === 'function') syncAudio(); }
    if (k === 'announcements') { state.ann = null; state.annOffSlides = false; }
  }
  render();
}
function showMedia(id, quiet) {
  const m = mediaById(id); if (!m) return;
  mediaActsLeave(state.mediaOn, m); if (state.mediaOn !== id) (m.starts || []).forEach(runStep);
  state.mediaOn = id; if (!quiet) state.mediaPl = null; if (m.input) state.inputAt = Date.now();
  Object.assign(state.video, { pos: 0, playing: true, loop: !!m.loop });
  if (!quiet) render();
}
// A media item's When it ends steps run when it leaves the screens that show the slides, however it leaves; skipped only when
// it is replaced directly by an item with When it ends steps of its own, so two tagged videos back to back don't flash the
// lights, and cleared or replaced by anything else they run, so the lights never stay down (spec 9ed371d, as amended)
function mediaActsLeave(was, next) { const w = was && mediaById(was); if (!w || (next && next.id === w.id) || (next && (next.ends || []).length)) return; (w.ends || []).forEach(runStep); }
function playMediaPlaylist(id) { const mp = byId(DOC.mediaPlaylists, id); if (!mp || !mp.items.length) return refuse('That playlist is empty'); state.mediaPl = { id, n: 0, left: 8 }; showMedia(mp.items[0], true); render(); }

// What a macro step or a slide's action does.
function runStep(st) {
  if (st.do === 'clear') { const keep = deckCache; clear(st.what); deckCache = keep; }
  if (st.do === 'audience') state.audience = st.on;
  if (st.do === 'timer') { const t = DOC.timers.find(x => x.name === st.name); if (t) { if (st.what === 'reset') { t.left = t.start || 0; t.run = false; } else t.run = st.what === 'start'; } }
  if (st.do === 'message') { if (st.what === 'hide') state.message = null; else { const m = DOC.messages.find(x => x.name === st.name); if (m) showMessage(m.id, true); } }
  if (st.do === 'prop') { const p = DOC.props.find(x => x.name === st.name); if (p) { state.propsOn = state.propsOn.filter(x => x !== p.id); if (st.what === 'show') state.propsOn.push(p.id); } }
  if (st.do === 'media') showMedia(st.id, true);
  if (st.do === 'ann') { const s = songById(st.id); if (s) { state.ann = { song: s.id, q: 0, left: s.slides[0].advance || 8 }; state.annOffSlides = false; } }
  if (st.do === 'version') versionUse(st.id && byId(DOC.versions, st.id) ? st.id : null, st.keep, true);
  if (st.do === 'song') { const d = decks().find(x => x.song && x.song.id === st.id); if (d) { state.openItem = d.key; } }
  if (st.do === 'ha' && haSt().on && !st.held) toast(stepText(st));      // the call goes off the window's thread; the show never waits for it
  if (st.do === 'run') { const m = byId(DOC.macros, st.id); if (m && (runStep.depth || 0) < 4) { runStep.depth = (runStep.depth || 0) + 1; m.steps.forEach(runStep); runStep.depth--; } }
}
// A step whose song, picture, message, prop, timer or version has gone reads in amber and says so
const stepGone = st => ({ song: () => !songById(st.id), ann: () => !songById(st.id), media: () => !mediaById(st.id), message: () => st.what !== 'hide' && !DOC.messages.some(x => x.name === st.name),
  prop: () => !DOC.props.some(x => x.name === st.name), timer: () => !DOC.timers.some(x => x.name === st.name), version: () => !!st.id && !byId(DOC.versions || [], st.id),
  ha: () => !haSt().on || !!st.held, run: () => !byId(DOC.macros, st.id), unknown: () => true })[st.do]?.() || false;
// Why a step reads dimmed, as a visible line under it (automation, 26 November): Home Assistant not connected, a step a newer
// version wrote (kept exactly as it is, doing nothing here), or what it names has gone
const stepWhy = st => !stepGone(st) ? '' : st.do === 'ha' && st.held ? 'Came in a song pack: choose it again to use it' : st.do === 'ha' ? 'Home Assistant isn’t connected' : st.do === 'unknown' ? 'Kept as it is; it does nothing in this version' : st.do === 'run' ? 'That macro has gone' : 'What this step names has gone';
const stepText = st => ({ clear: `Clear ${st.what === 'all' ? 'everything' : 'the ' + st.what}`, audience: `Audience screens ${st.on ? 'on' : 'off'}`, timer: `${{ start: 'Start', stop: 'Stop', reset: 'Reset' }[st.what]} timer “${st.name}”`,
  message: st.what === 'hide' ? 'Hide the message' : `Show message “${st.name}”`, prop: `${st.what === 'show' ? 'Show' : 'Hide'} prop “${st.name}”`, media: `Show ${(mediaById(st.id) || { name: 'a picture' }).name}`, song: songById(st.id) ? `Go to “${songById(st.id).title}”` : 'Go to: (a song no longer in the library)', ann: songById(st.id) ? `Play “${songById(st.id).title}” on the announcements layer` : 'Play on the announcements layer: (a song no longer in the library)', version: st.id ? `Use the ${versionName(st.id) || 'gone'} version${st.keep ? ' until switched back' : ''}` : 'Back to the usual look',
  ha: st.kind === 'scene' ? `Home Assistant: scene “${st.name}”` : st.kind === 'script' ? `Home Assistant: run “${st.name}”` : st.on ? `Home Assistant: “${st.name}” on at ${st.level}%${st.fade ? `, fading ${st.fade} s` : ''}` : `Home Assistant: “${st.name}” off`,
  run: `Run macro “${(byId(DOC.macros, st.id) || { name: 'a macro that has gone' }).name}”`, unknown: 'A step from a newer version of SoftPresenter' })[st.do];
function showMessage(id, quiet) { const m = byId(DOC.messages, id); state.message = id; state.messageLeft = m.leaves || 0; if (!quiet) render(); }
const messageText = m => m.text.replace(/\{clock\}/g, new Date().toLocaleTimeString('en-GB').slice(0, 5)).replace(/\{timer:([^}]+)\}/g, (_, n) => { const t = DOC.timers.find(x => x.name === n); return t ? fmt(t.left).replace(/^00:/, '') : '--:--'; });

// What a screen shows: its layers, in order, in its own theme.
function screenHTML(scr, inner) {
  if (scr && scr.keyOf && scr.kind === 'Audience' && !inner) { const f = byId(DOC.screens, scr.keyOf);      // a key: the fill's shape, white on black
    if (!f || f.kind !== 'Audience' || f.keyOf) return html`<div class="bg" style="background:#000"></div>`;
    if (f.bgMode !== 'clear') return html`<div class="bg" style="background:#fff"></div>`;
    return html`<div class="bg" style="background:#000"></div><div class="lv-keyed">${screenHTML(f, true)}</div>`; }
  const has = k => !scr || !scr.layers || scr.layers.includes(k), clear = scr && scr.bgMode === 'clear';      // see-through: no background, no media
  const theme = scr && scr.theme, on = state.on, m = !clear && state.mediaOn && mediaById(state.mediaOn);
  const h = [clear ? (inner ? '' : html`<div class="bg lv-clear"></div>`) : html`<div class="bg" style="background:${(scr && scr.colour) || '#000'}"></div>`];
  if (state.test !== 'off') return html`${h}<div class="bg lv-test ${state.test}"></div>`;
  if (backdrop() && !clear && bdShows(scr)) h.push(html`<div class="bg lv-bd" style="${bdStyle(backdrop())}"></div>`);
  if (m && has('media') && !(m.url && m.video && !scr)) h.push(html`<div class="bg" style="background:${m.bg}"></div>`);
  if (on && has('slide')) {
    const song = on.songId ? songById(on.songId) : null, ctx = { song, kind: on.kind, raw: on.raw, bg: on.bg, theme: theme || on.theme, noBg: true, noMedia: true, version: state.version && state.version.id };
    ctx.play = { steps: buildSteps(on.slide), done: state.build };
    // Hide the Words leaves the slide up without its words (its background and pictures stay); the end of a song's mark goes
    // under the words of a song's last slide as sung, when Settings › Slides asks for it (placed by placeEndMark once fitted)
    const shown = on.hidden ? { ...on.slide, objects: on.slide.objects.filter(o => o.kind !== 'text') } : on.slide;
    const end = DOC.settings.endMark && song && on.kind === 'songs' && on.n === on.total && !on.hidden && !on.slide.img;
    h.push(html`<div class="lv-slide">${state.vox ? html`<div class="lv-vox"><b>${(byId(DOC.voxlive.screens, state.vox) || {}).name || ''}</b><span>live captions appear here</span></div>` : html`${slideHTML(shown, ctx)}${end ? (em => html`<div class="lv-end" aria-hidden="true" data-size="${em.size}" data-color="${em.color}" data-at="${em.at}">${endMarkText(em)}</div>`)(endMarkOf(themeFor(song))) : ''}`}</div>`);
    const where = DOC.settings.copyrightAt, cr = song && (where === 'every' || (where === 'first' && on.n === 1) || (where === 'last' && on.n === on.total)) ? copyrightLine(song) : '';
    if (cr && !state.vox && !on.hidden) h.push(html`<div class="lv-copy">${cr}</div>`);
  }
  if (state.ann && has('announcements') && !(state.annOffSlides && has('slide'))) { const s = state.ann.song && songById(state.ann.song), am = annMedia();
    if (s) h.push(html`<div class="lv-ann">${slideHTML(s.slides[state.ann.q], { song: s, kind: 'songs', theme, noMedia: true })}</div>`);
    else if (am) h.push(html`<div class="lv-ann lv-annmedia" style="background:${am.bg}">${am.poster ? html`<img class="sl-img" src="${am.poster}" alt="">` : ''}</div>`); }
  if (has('props')) for (const id of state.propsOn) { const p = byId(DOC.props, id); if (p) h.push(slideHTML({ objects: p.objects }, { raw: true, noBg: true })); }
  if (state.message && has('messages')) { const msg = byId(DOC.messages, state.message); if (msg) h.push(html`<div class="lv-msg ${msg.look.toLowerCase().replace(' ', '-')}">${messageText(msg)}</div>`); }
  const E = scr && Array.isArray(scr.edges) ? scr.edges : null;      // covered edges, in the slide's pixels (1920 wide = 100cqw)
  if (E && E.some(Number)) h.push(html`<div class="lv-edges" style="border-width:${E[1] / 19.2}cqw ${E[2] / 19.2}cqw ${E[3] / 19.2}cqw ${E[0] / 19.2}cqw;border-color:${clear ? 'transparent' : scr.colour || '#000'}"></div>`);
  if (state.identify && scr) h.push(html`<div class="lv-ident" style="--c:${scr.tint}"><b>${scr.name}</b></div>`);
  return html`${h}`;
}
// What a stage layout's boxes need to know.
function stageCtx() {
  const on = state.on, d = state.live && deckByKey(state.live.deck), nq = state.live ? state.live.q + 1 : 0;
  const next = d && d.slides && d.seq[nq] != null ? slideWords(d.slides[d.seq[nq]]) : '';
  return { raw: true, bg: '#000000', currentWords: on ? allWords(on.slide) : '', nextWords: next, notes: on ? on.slide.notes : '', title: on ? on.title : '', slide: on ? on.slide : null, song: on && on.songId ? songById(on.songId) : null };
}
const stageHTML = layoutId => { const l = byId(DOC.stageLayouts, layoutId) || DOC.stageLayouts[0]; return html`${slideHTML({ objects: l.objects }, stageCtx())}${state.stageMsg ? html`<div class="lv-msg band">${state.stageMsg}</div>` : ''}`; };

// Bring an item to the top of the slides. Its bar sticks to the top once scrolled past, so the browser thinks a stuck bar is
// already in view and won't move; a marker just before each bar, which never sticks, says where the item really starts.
// An item just dropped into the playlist flashes in its row, in the key's highlight, for 1.2 seconds, and its row is brought
// into view in the list; the slides stay on what was open.
// Room under the last item so it can sit at the top of the slides, like any other (the owner, 26 November): as tall as the
// list's window less the last item. A faint line across its top says the list ends there.
function sizeTail() { const box = $('slides'), tail = box && box.querySelector('.sh-tail'); if (!tail) return; const marks = box.querySelectorAll('.sh-at'), last = marks[marks.length - 1]; if (!last) return;
  tail.style.height = '0px'; const used = tail.getBoundingClientRect().top - last.getBoundingClientRect().top; tail.style.height = Math.max(0, Math.floor(box.clientHeight - used - parseFloat(getComputedStyle(box).paddingBottom || 0))) + 'px'; }
function dropFlash(id) { state.dropped = id; clearTimeout(dropFlash.t); dropFlash.t = setTimeout(() => { state.dropped = null; const r = document.querySelector('#left .item.dropped'); if (r) r.classList.remove('dropped'); }, 1300);
  setTimeout(() => { const r = document.querySelector('#left .item.dropped'); if (r) r.scrollIntoView({ block: 'nearest' }); }, 0); }
function scrollToDeck(id, smooth) {
  const box = $('slides'), mark = $('at-' + id); if (!mark) return false;
  const top = mark.getBoundingClientRect().top - box.getBoundingClientRect().top + box.scrollTop;
  box.scrollTo({ top, behavior: smooth === false || state.smooth === false ? 'auto' : 'smooth' });
  return true;
}

/* ───────── render: each mode fills the left and the middle; the right column is always the same ───────── */
const VIEWS = {};
let drawing = false, lastMode = null, pointerHeld = false, pointerEl = null, fromField = false, renderWaiting = false, renderTimer = 0;
function flushRender() { if (renderWaiting) { renderWaiting = false; render(); } }
function render() {
  deckCache = null;
  if (typeof dragging !== 'undefined' && dragging) { renderWaiting = true; return; }      // a redraw would throw away the thing being dragged and end the drag; it waits for the drop
  if (fromField && pointerHeld) { renderWaiting = true; clearTimeout(renderTimer); renderTimer = setTimeout(flushRender, 250); return; }      // the button under the pointer must survive until its click
  drawing = true;      // a box being typed in, taken away by the redraw, loses its focus: that is not someone leaving it
  try { renderTop(); (VIEWS[state.mode] || VIEWS.show).left(); (VIEWS[state.mode] || VIEWS.show).centre(); renderRight(); } finally { drawing = false; }
  if (lastMode !== state.mode) { $('slides').scrollTop = 0; $('left').scrollTop = 0; lastMode = state.mode; }
  fitAll(document.body);
  if (state.retype) { const r = state.retype; state.retype = null; startTyping(r.id, r.from, r.to); }      // typing goes on where it was, after a style was set from the keyboard or a button
}
function renderTop() {
  $('brand').textContent = BRAND; put('navToggle', I.list);
  // the owner named the first view Service (23 November; the app e3d08de); inside it is still 'show'
  put('modes', [['show', 'Service', 'S'], ['bible', 'Bible', 'B'], ['edit', 'Edit', 'E']].map(([m, name, k]) => html`<button class="${state.mode === m || (m === 'edit' && state.mode === 'themes') ? 'on' : ''}" data-a="mode:${m}" title="${name} (${keyText('⌥' + k)})">${name}<kbd class="kh">${keyText('⌥' + k)}</kbd></button>`));
  $('gear').classList.toggle('on', state.mode === 'settings');
  document.body.classList.toggle('show-keys', !!DOC.settings.showKeys);      // key tags: a setting, not a held key
  document.body.classList.toggle('no-left', state.mode === 'bible' && !state.bible.lists);
  for (const [id, key] of [['outAudience', 'audience'], ['outStage', 'stage']]) { $(id).classList.toggle('on', state[key]); $(id).querySelector('b').textContent = state[key] ? 'ON' : 'OFF'; }
  renderNote();      // a song changed outside waits in the notice slot for an answer
}
const BRAND = 'SoftPresenter';
A.mode = ([m]) => { if (m !== state.mode) { state.cue = null; state.bibleAt = null; if (state.bible) state.bible.optsOpen = null; }
  if (m === 'settings') m = state.mode === 'settings' ? 'show' : 'settings';
  if (m === 'edit') return enterEdit();
  if (m === 'themes') { state.sels = []; state.reflow = false; }
  state.mode = m; render();
};
A.out = ([k]) => { state[k] = !state[k]; render(); };
A.outside = ([what]) => { if (state.notesOpen) NOTES.forEach(n => { n.seen = true; }); const s = songById(state.changedOutside); state.changedOutside = null; render(); toast(what === 'reload' ? `${s.title} was read again from its file` : `SoftPresenter's version of ${s.title} was written over the file`); };

// Renaming in place (as the app has it, 22 November): the name keeps exactly its look (face, weight, ink, capitals and spacing,
// on the same pixels). The only signs are a 1.5 px inner edge in faint, the selection in sel grey and the caret in the words'
// colour. Return or a click elsewhere keeps it; Escape puts it back. A long name opens scrolled to its end, and a cut-short or
// two-line name shows in full on one line while it is retyped.
function renameInPlace(el, now, done) {
  if (!el || !el.isConnected || !el.offsetParent) return false;
  const drag = el.closest('[draggable="true"]'); if (drag) drag.setAttribute('draggable', 'false');
  el.classList.add('renaming'); el.setAttribute('contenteditable', 'plaintext-only'); el.setAttribute('spellcheck', 'false'); el.textContent = now; el.focus();
  const r = document.createRange(); r.selectNodeContents(el); const sel = getSelection(); sel.removeAllRanges(); sel.addRange(r); el.scrollLeft = el.scrollWidth;
  let over = false;
  const finish = keep => { if (over) return; over = true; const v = el.textContent.replace(/\s+/g, ' ').trim();
    el.removeAttribute('contenteditable'); el.classList.remove('renaming'); if (drag) drag.setAttribute('draggable', 'true'); el.removeEventListener('keydown', key); el.removeEventListener('blur', blur);
    if (keep && v && v !== now) done(v); else { el.textContent = now; render(); } };
  const key = e => { e.stopPropagation(); if (e.key === 'Enter') { e.preventDefault(); finish(true); } else if (e.key === 'Escape') { e.preventDefault(); finish(false); } };
  const blur = () => finish(true);
  el.addEventListener('keydown', key); el.addEventListener('blur', blur);
  return true;
}
// rename where the name is shown when it is on view; otherwise a small sheet
// A key whose words can change (Copy → Copied, Add → Remove, a menu's choice) keeps the width of its longest wording, so
// clicking it never changes its size or moves what is beside it (the owner, 26 November). Every wording sits in one grid
// cell; only the current one is seen (class steady). With a cap (a class giving max-width), the longest names end in … instead.
const keepWidth = (now, all, cls = '') => { const n = Math.max(0, now); return html`<span class="steady ${cls}">${all.map((t, i) => html`<span class="${i === n ? 'now' : 'alt'}">${t}</span>`)}</span>`; };
const keepWidthOf = (now, all, cls) => { const list = all.includes(now) ? all : [...all, now]; return keepWidth(list.indexOf(now), list, cls); };
const renameAt = (el, now, done, title, label = 'Name') => { if (!renameInPlace(typeof el === 'string' ? document.querySelector(el) : el, now, done)) ask(title, label, now, done); };

// A media file's label in the media bin and in a playlist (the owner's README pictures, 23 November): its name without the
// extension (the VIDEO badge and the kind's mark say what it is), unless another file in the bin has the same name in another
// format, when both keep their extensions to be told apart. Menus, sheets and tooltips show the whole file name. A label still
// too long for its place ends in … on one line.
const bareName = n => n.replace(/\.[A-Za-z0-9]{1,5}$/, '');
const mediaLabel = m => DOC.media.some(o => o !== m && !o.deck && bareName(o.name).toLowerCase() === bareName(m.name).toLowerCase()) ? m.name : bareName(m.name);

// Keys as the computer names them (the owner, 23 November): the Mac's symbols (⌃ ⌥ ⇧ ⌘) on a Mac, an iPad or an iPhone; words
// elsewhere, in the usual order (Ctrl+Alt+Shift+). Every key is written once with the symbols and shown through keyText, in
// hover hints, menus, the key tags and both lists of keys. Clicks keep their words on every computer ("Shift-click").
// `?keys=pc` or `?keys=mac` shows the other way, for checking; `?os=linux` (or `?os=windows`) shows that system.
const OS_ASKED = new URLSearchParams(location.search).get('os');
const APPLE = OS_ASKED === 'linux' || OS_ASKED === 'windows' ? false : (k => k === 'pc' ? false : k === 'mac' ? true : /mac|iphone|ipad|ipod/i.test((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || navigator.userAgent))(new URLSearchParams(location.search).get('keys'));
// Windows on its own (what Install… of the sp command says after: PowerShell keeps sp for itself; the firewall asks before
// NDI goes out); ?keys=pc counts as Windows. Linux is the rest: no NDI Tools there, so the app downloads NDI itself.
const WINDOWS = !APPLE && OS_ASKED !== 'linux' && (OS_ASKED === 'windows' || new URLSearchParams(location.search).get('keys') === 'pc' || /win/i.test((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || navigator.userAgent));
const LINUX = !APPLE && !WINDOWS;
// In German a keyboard's keys are Strg and Umschalt (the app's German writes them so)
const keyWords = s => { const de = typeof UI === 'object' && UI.lang === 'de'; return String(s).replace(/[⌃⌥⇧⌘]+/g, m => [(m.includes('⌃') || m.includes('⌘')) && (de ? 'Strg' : 'Ctrl'), m.includes('⌥') && 'Alt', m.includes('⇧') && (de ? 'Umschalt' : 'Shift')].filter(Boolean).join('+') + '+'); };
const keyText = s => APPLE ? String(s) : keyWords(s);

// NDI: what the finder sees ('none' when the NDI runtime isn't installed on this computer), and whether a source is sending now
const ndiState = () => state.ndi || 'found';
const ndiSource = id => NDI_SOURCES.find(n => n.id === id);
const ndiHere = id => ndiState() === 'found' && !!ndiSource(id) && !(state.ndiLost || []).includes(id);

/* ───────── theme versions: one name, every screen that has it ───────── */
const versionName = id => (byId(DOC.versions || [], id) || { name: '' }).name;
const themesWith = id => DOC.themes.filter(t => t.templates.some(tp => tp.version === id));
function versionUse(id, keep, quiet) {
  state.version = id ? { id, from: state.live && state.on ? state.live.deck : null, keep: !!keep } : null;
  if (!quiet) { render(); void (id ? `The ${versionName(id)} version is on${themesWith(id).length < DOC.themes.length ? ` where a theme has it` : ''}` : 'Back to the usual look'); }
}
A.versionUse = ([id, keep]) => versionUse(id || null, keep === 'keep');
// The manual switch (the bar under the slides) and the item's own choice share one menu shape
M.version = () => [{ head: 'Show the screens in' }, { t: 'The usual look', on: !state.version, f: () => versionUse(null) },
  ...DOC.versions.map(v => ({ t: `The ${v.name} version`, on: !!state.version && state.version.id === v.id, f: () => versionUse(v.id, state.version && state.version.keep) })), { sep: true },
  { t: 'Keep It Until Switched Back', on: !!state.version && state.version.keep, dim: !state.version, f: () => { if (state.version) { state.version.keep = !state.version.keep; render(); } } },
  { t: 'Make or Change Versions…', f: () => { A.mode(['edit']); A.edKind(['themes']); } }];
M.itemVersion = ([id]) => { const it = itemById(id); return [{ head: 'When this item goes on screen, show it in' }, { t: 'The usual look', on: !it.version, f: () => mutate(() => { delete it.version; delete it.versionKeep; }) },
  ...DOC.versions.map(v => ({ t: `The ${v.name} version`, on: it.version === v.id, f: () => mutate(() => { it.version = v.id; }) })), { sep: true },
  { t: 'Keep It After This Item', on: !!it.versionKeep, dim: !it.version, f: () => it.version && mutate(() => { it.versionKeep = !it.versionKeep; }) },
  { t: 'It applies in this playlist only; the song itself doesn’t change', dim: true, f: () => {} }]; };      // the item's ⋯ menu takes all but the heading and this last note

/* ═════════ show.js ═════════ */
// Show: the library and playlists on the left, the slides in the middle, the media bin under them.
'use strict';

VIEWS.show = { left: renderShowLeft, centre: renderShowCentre };

/* ───────── left: where the songs come from, then what is in it ───────── */
const srcName = () => state.src.type === 'pl' ? playlist().name : state.src.type === 'vox' ? 'VoxLive' : state.src.type === 'cat' ? CATALOG.name : state.src.id === 'all' ? 'All Songs' : byId(DOC.libraries, state.src.id).name;
const librarySongs = () => state.src.id === 'all' ? DOC.songs.filter(s => !s.notInLibrary) : byId(DOC.libraries, state.src.id).songs.map(songById).filter(Boolean);
const voxReady = () => DOC.voxlive.connected && DOC.voxlive.screens.length > 0;

function renderShowLeft() {
  const f = state.filter.trim().toLowerCase(), hit = t => !f || t.toLowerCase().includes(f);
  const dots = (kind, id) => html`<button class="iconbtn sh-dots" data-a="menu:${kind},${id}" aria-label="More">${I.more}</button>`;
  const plural = (n, w) => `${n} ${w}${n === 1 ? '' : 's'}`;
  // One row of the chooser: a mark for what kind of thing it is, its name, what is in it, and a tick on the one that is open
  const src = (type, id, name, sub, menu = '') => { const on = state.src.type === type && state.src.id === id;
    return html`<div class="sh-src ${type} ${on ? 'on' : ''}"><button class="rowbtn" data-a="src:${type},${id}"><span class="sh-mark">${type === 'pl' ? I.playlist : type === 'cat' ? I.catalog : I.library}</span><span class="t">${name}</span><span class="meta mono" title="${sub}">${sub.split(' ')[0]}</span>${on ? html`<span class="sh-open">${I.check}</span>` : ''}</button>${menu}</div>`; };
  const panel = html`<div class="sh-panel ${state.srcMenu ? '' : 'closed'}">
    <div class="sect-h"><span class="cap">Playlists</span><span class="sh-what">a service, in order</span><button class="iconbtn" data-a="newPlaylist" title="New playlist">${I.plus}</button></div>
    ${DOC.playlists.map(p => src('pl', p.id, p.name, plural(p.items.filter(i => i.kind !== 'header').length, 'item'), dots('pl', p.id)))}
    <div class="sect-h sh-second"><span class="cap">Song libraries</span><span class="sh-what">every song you keep</span><button class="iconbtn" data-a="newLibrary" title="New library">${I.plus}</button></div>
    ${src('lib', 'all', 'All Songs', plural(DOC.songs.length, 'song'))}
    ${DOC.libraries.map(l => src('lib', l.id, l.name, plural(l.songs.length, 'song'), dots('lib', l.id)))}
    ${catOn() ? html`<div class="sect-h sh-second"><span class="cap">Song catalog</span><span class="sh-what">free songs to find</span></div>${src('cat', 'wla', CATALOG.name, `${fmtN(catCount())} songs`)}` : ''}
    ${state.getOld ? '' : html`<div class="sect-h sh-second"><span class="cap">Add songs</span></div>
    <div class="sh-get">${[['importFolder', 'Import Folder…', 'Folders become libraries', html`<path d="M1.75 12V4.4c0-.6.5-1.1 1.100-1.100h2.900l1.500 1.600h5.900c.6 0 1.100.5 1.100 1.100V12c0 .6-.5 1.100-1.100 1.100H2.850c-.6 0-1.100-.5-1.100-1.100z"/><path d="M8 7.200v3.600M6.300 9.200 8 10.900l1.700-1.700"/>`],
      ['freeSongbooks', 'Free Songbooks…', 'Shared by churches', html`<path d="M4.200 2.250h7.600c.6 0 1.100.5 1.100 1.100v9.300c0 .6-.5 1.100-1.100 1.100H4.600c-.8 0-1.500-.7-1.500-1.500V3.350c0-.6.5-1.100 1.100-1.100zM5.700 2.250v11.500"/><path d="M9.300 5.700v3.800M7.700 8l1.600 1.600L10.900 8"/>`]].map(([a, t, sub, d]) =>
      html`<button class="sh-getb" data-a="${a}"><span class="sh-mark"><svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">${d}</svg></span><span class="sh-nm"><span class="t">${t}</span><span class="meta">${sub}</span></span></button>`)}</div>`}</div>`;
  let rows = '', add = '';
  if (state.src.type === 'pl') {
    let n = 0; const ic = { passage: I.book, media: I.film, mediaPlaylist: I.loop, placeholder: I.slot };
    /* The list's kind pictures, drawn again (approved 10 December; the owner, 9 December: "i like the original better, but
       on original i would update the icons beside the thing like the vidoe icon and loop icon and so on") */
    if (state.listLook === 'i') { const g = b => html`<svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">${b}</svg>`, fr = html`<rect x="1.75" y="3.25" width="12.5" height="9.5" rx="2.2"/>`;
      Object.assign(ic, { media: g(html`${fr}<path d="M6.7 5.9v4.2l3.5-2.1z" fill="currentColor" stroke-width="1"/>`), picture: g(html`${fr}<circle cx="5.3" cy="6.4" r="1"/><path d="M2.3 11.4l3.2-2.8 2.1 1.8 2.5-2.7 3.5 3.5"/>`),
        mediaPlaylist: g(html`<path d="M2.6 7.4V6.5A2.5 2.5 0 0 1 5.1 4h7.3M10.6 2.2 12.5 4l-1.9 1.8M13.4 8.6v.9a2.5 2.5 0 0 1-2.5 2.5H3.6M5.4 13.8 3.5 12l1.9-1.8"/>`),
        passage: g(html`<path d="M8 4.4C6.6 3.4 4.4 3.1 2 3.5v8.3c2.4-.4 4.6-.1 6 .9 1.400-1 3.600-1.300 6-.9V3.500c-2.400-.4-4.600-.1-6 .9zM8 4.400v8.300"/>`),
        placeholder: g(html`<rect x="2.5" y="2.5" width="11" height="11" rx="2.4" stroke-dasharray="2.1 2.3"/><path d="M8 5.900v4.200M5.900 8h4.200"/>`) }); }
    rows = decks().map(d => {
      const pk = itemSel(), multi = pk.length > 1, rowCls = multi ? (pk.includes(d.key) ? (state.openItem === d.key ? 'on' : 'pickd') : state.openItem === d.key ? 'opn' : '') : state.openItem === d.key ? 'on' : '';
      if (d.kind === 'header') return hit(d.title) ? html`<button class="sh-hrow cap ${multi && pk.includes(d.key) ? 'pickd' : ''}" data-a="openItem:${d.key}" data-m="item:${d.key}" draggable="true" data-drag="item:${d.key}"><span class="hn">${d.title}</span><span class="sh-rowmore" data-a="menu:item,${d.key}" title="More">${I.more}</span></button>` : '';
      n++; if (!hit(d.title)) return '';
      const live = state.live && state.live.deck === d.key && !!state.on, ver = d.item && d.item.version && byId(DOC.versions, d.item.version);
      return html`<div class="item ${live ? 'live' : ''} ${state.dropped === d.key ? 'dropped' : ''} ${d.kind === 'missing' || (d.kind === 'media' && !d.media) ? 'gone' : ''}"><button class="rowbtn ${rowCls}" data-a="openItem:${d.key}" data-m="item:${d.key}" draggable="true" data-drag="item:${d.key}">
        <span class="num mono">${two(n)}${ver ? html`<i class="sh-vbadge ${verLive(d) ? 'on' : ''}" title="Shows with the ${ver.name} version">${I.theme}</i>` : ''}</span><span class="t"><span class="tt">${d.title}</span>${d.slot ? html`<i class="sh-slot">${d.slot}</i>` : ''}${d.kind === 'missing' ? html` <i class="sh-slot">missing</i>` : ''}</span>
        ${ic[d.kind] ? html`<span class="ico" title="${{ passage: 'A Bible passage', media: d.media && !d.media.video ? 'A picture' : 'A video', mediaPlaylist: 'A media playlist, played in turn', placeholder: 'An empty place' }[d.kind]}">${d.kind === 'media' && d.media && !d.media.video && ic.picture || ic[d.kind]}</span>` : ''}<span class="sh-rowmore" data-a="menu:item,${d.key}" title="More">${I.more}</span></button></div>`;
    });
    add = html`<button class="btn sh-add" data-a="menu:addItem">${I.plus} Add to playlist</button>`;
  } else if (state.src.type === 'lib') {
    const order = state.songOrder || 'listed', listed = librarySongs().filter(s => hit(s.title) || s.slides.some(sl => hit(allWords(sl))));
    if (order === 'az') listed.sort((a, b) => a.title.localeCompare(b.title, undefined, { sensitivity: 'base' })); if (order === 'slides') listed.sort((a, b) => b.slides.length - a.slides.length);
    const inLib = id => (DOC.libraries.find(l => l.songs.includes(id)) || {}).name;
    rows = listed.length ? listed.map(s =>
      html`<div class="item ${state.live && state.live.deck === 'lib-' + s.id && state.on ? 'live' : ''}"><button class="rowbtn ${state.openSong === s.id ? 'on' : ''} ${state.songPick.includes(s.id) ? 'pickd' : ''}" data-a="openSong:${s.id}" data-m="song:${s.id}" draggable="true" data-drag="song:${s.id}"><span class="ico">${I.song}</span><span class="t"><span class="tt">${s.title}</span>${state.changedOutside === s.id ? html`<i class="sh-slot sh-chg">changed</i>` : ''}${state.src.id === 'all' && inLib(s.id) ? html`<i class="sh-slot">${inLib(s.id)}</i>` : ''}</span><span class="meta mono">${s.slides.length || ''}</span><span class="sh-rowmore" data-a="menu:song,${s.id}" title="More">${I.more}</span></button></div>`)
      : html`<div class="sh-none">${f ? 'No songs match' : 'No songs here yet. Make one, import some, or drag songs onto this library’s name.'}</div>`;
    add = html`<div class="sh-order"><span class="cap">Order</span>${seg([['listed', 'As listed'], ['az', 'A–Z'], ['slides', 'Longest']], order, 'songOrder')}</div><button class="btn sh-add" data-a="newSong" title="New Presentation: from words, blank slides or files">${I.plus} New</button>`;
  } else if (state.src.type === 'cat') ({ rows, add } = catLeft(hit));
  else rows = html`<div class="sh-none">The church’s VoxLive screens, one slide each. Click one to put its live captions on the screens.</div>`;
  put('left', html`<div class="sect items"><div class="sect-h"><span class="cap">${state.src.type === 'pl' ? 'Playlist' : state.src.type === 'vox' ? 'Integration' : state.src.type === 'cat' ? 'Song catalog' : 'Library'}</span><button class="iconbtn" data-a="menu:importMenu" title="Import songs or slides">${svg('M6.500 2v6.500M4 6l2.500 2.500L9 6M2.500 10.500h8')}</button></div>
    <button class="plbtn ${state.srcMenu ? 'open' : ''}" data-a="srcMenu" title="Choose a library or playlist (${keyText('⌘P')})"><i class="sh-kind ${state.src.type === 'pl' ? 'pl' : state.src.type === 'cat' ? 'cat' : 'lib'}">${state.src.type === 'pl' ? I.playlist : state.src.type === 'cat' ? I.catalog : I.library}</i><span>${srcName()}</span><span class="chev">${I.chev}</span></button>${panel}${rows}</div>
    <div class="sh-foot">${add}<input class="search" placeholder="Filter" data-i="filter" value="${state.filter}"></div>`);
  fitTitles(document.getElementById('left'));
}
// A list row's title takes up to two lines, broken where the chosen row's heavier weight (600) breaks them, so a row keeps its
// height whether it is chosen or not. A title still too long ends in … on its second line and shows whole in the row's tooltip.
// A tag after the title (missing, changed, a library's name) never shortens it: it follows the last line where there is room,
// takes a line of its own under a one-line title, and otherwise is left to the tooltip. The app lays its rows out the same way.
const titleRuler = document.createElement('canvas').getContext('2d');
function twoLines(text, room) {
  const fits = s => titleRuler.measureText(s).width <= room;
  if (fits(text)) return { lines: [text], cut: false };
  let first = '';
  for (const w of text.split(' ')) { const more = first ? `${first} ${w}` : w; if (fits(more)) first = more; else break; }
  if (!first) { let n = 1; while (n < text.length && fits(text.slice(0, n + 1))) n++; first = text.slice(0, n); }      // one word longer than the line: cut by letters
  const rest = text.slice(first.length).trimStart();
  if (fits(rest)) return { lines: [first, rest], cut: false };
  let n = rest.length; while (n > 0 && !fits(`${rest.slice(0, n).trimEnd()}…`)) n--;
  return { lines: [first, `${rest.slice(0, n).trimEnd()}…`], cut: true };
}
const titleTags = new WeakMap();      // a title's tags, kept so that it can be laid out again when its room changes
function fitTitles(root) {
  for (const tt of root.querySelectorAll('.rowbtn .tt')) {
    const t = tt.parentElement, row = t.closest('.rowbtn');
    if (!tt.dataset.full) { tt.dataset.full = tt.textContent.replace(/\s+/g, ' ').trim(); titleTags.set(tt, [...t.querySelectorAll(':scope > .sh-slot')]); }
    const full = tt.dataset.full, tags = titleTags.get(tt);
    tt.textContent = full; t.append(...tags); t.classList.remove('two'); row.removeAttribute('title');      // as drawn, before it is fitted
    const room = t.clientWidth;
    if (room <= 0 || !full) continue;
    const cs = getComputedStyle(tt);
    titleRuler.font = `600 ${cs.fontSize} ${cs.fontFamily}`;
    const tail = tags.reduce((w, g) => w + g.getBoundingClientRect().width + parseFloat(getComputedStyle(g).marginLeft || 0), 0);
    const { lines, cut } = twoLines(full, room), lastFits = titleRuler.measureText(lines[lines.length - 1]).width + tail <= room;
    const line = text => { const ln = document.createElement('span'); ln.className = 'ln'; ln.textContent = text; return ln; };
    tt.replaceChildren(...lines.map(line));
    let left = [];
    if (tags.length && lastFits) tt.lastChild.append(...tags);
    else if (tags.length && lines.length === 1) { const own = line(''); own.classList.add('tags'); own.append(...tags); tt.append(own); }
    else if (tags.length) { left = tags.map(g => g.textContent); tags.forEach(g => g.remove()); }
    t.classList.toggle('two', tt.children.length > 1);
    if (cut || left.length) row.title = [full, ...left].join(' · ');
  }
}
// The room changes with the window (a tablet turned round, a window made narrower): the titles are fitted again, at most once a
// frame. Only their lines are redrawn, so a field being typed in keeps its place.
let refitting = 0;
addEventListener('resize', () => { if (!refitting) refitting = requestAnimationFrame(() => { refitting = 0; if (state.mode === 'show') { fitTitles(document.getElementById('left')); sizeTail(); } }); });
A.srcMenu = () => { state.srcMenu = !state.srcMenu; renderShowLeft(); };
/* The chooser's last part (drawn 13 December; the owner: "at the very bottom there are two buttons "import folder" "free
   songboooks", we need to make those buttons look good"). The app has them as two bare keys under the libraries: the one
   way in the window to File › Import Folder… and File › Free Songbooks… on Windows and Linux. Here they are their own part,
   "Add songs", as two keys in the chooser's own shape: a mark, the name, and a line saying what comes of it. */
A.importFolder = () => { state.srcMenu = false; renderShowLeft(); toast('The computer asks for a folder; each folder in it becomes a library'); };
A.freeSongbooks = () => { state.srcMenu = false; state.mode = 'settings'; state.setTab = 'integrations'; state.integ = 'wla'; render(); };
A.songOrder = ([o]) => { state.songOrder = o; renderShowLeft(); };
A.emptyAdd = ([what]) => { const it = M.addItem().find(x => x.t.startsWith({ song: 'A song', passage: 'A Bible', header: 'A header' }[what])); if (it) it.f(); };
A.src = ([type, id]) => {
  state.src = { type, id }; state.srcMenu = false; state.filter = ''; state.picked = { deck: null, set: [] };
  deckCache = null;
  if (type === 'pl') state.openItem = (decks().find(d => d.slides && d.slides.length) || {}).key || null;
  if (type === 'lib' && !librarySongs().some(s => s.id === state.openSong)) state.openSong = (librarySongs()[0] || {}).id || null;
  if (type === 'cat') { deckCache = null; state.openCat = (catSongs().find(s => s.id === state.openCat) || catSongs()[0] || {}).id || null; }
  render(); 
};
// Picking items the Finder way (as the app has it, 21 November): a click picks one and is the anchor; Shift-click takes the
// range from the anchor, in place of what was picked; ⌘-click adds or takes away one and moves the anchor. Shift-↑/↓ and ⌘A too.
const itemIds = () => playlist().items.map(i => i.id);
const itemSel = () => { if (state.src.type !== 'pl') return []; const ids = itemIds(), p = (state.itemPick || []).filter(id => ids.includes(id)); return p.length ? p : state.openItem && ids.includes(state.openItem) ? [state.openItem] : []; };
const itemRange = (a, b) => { const ids = itemIds(), i = ids.indexOf(a), j = ids.indexOf(b); return i < 0 || j < 0 ? [b] : ids.slice(Math.min(i, j), Math.max(i, j) + 1); };
A.openItem = ([id, how], _el, ev) => {      // opening an item only brings it into view; nothing changes on the screens
  if (ev && (ev.metaKey || ev.ctrlKey)) { const p = itemSel(); state.itemPick = p.includes(id) ? p.filter(x => x !== id) : [...p, id]; state.itemAnchor = id; return renderShowLeft(); }
  if (ev && ev.shiftKey) { state.itemPick = itemRange(state.itemAnchor || state.openItem || id, id); state.itemCursor = id; return renderShowLeft(); }
  state.itemPick = [id]; state.itemAnchor = state.itemCursor = id; state.mediaPick = [];
  state.openItem = id; if (how === 'key') cueFirst(id); document.body.classList.remove('nav-open'); render();
  scrollToDeck(id); const el = $('deck-' + id); if (el) { el.classList.add('opened'); setTimeout(() => el.classList.remove('opened'), 1400); }
};
A.openSong = ([id], el, ev) => {
  if (ev && (ev.metaKey || ev.ctrlKey)) { state.songPick.includes(id) ? state.songPick.splice(state.songPick.indexOf(id), 1) : state.songPick.push(id); return renderShowLeft(); }
  if (ev && ev.shiftKey) { const list = librarySongs().map(s => s.id), a = list.indexOf(state.openSong), b = list.indexOf(id); state.songPick = list.slice(Math.min(a, b), Math.max(a, b) + 1); return renderShowLeft(); }
  state.songPick = []; state.openSong = id; deckCache = null; if (el === 'key') cueFirst('lib-' + id); render();
};
A.newLibrary = () => ask('New library', 'Name', '', v => mutate(() => { const l = { id: newId('lib'), name: v, songs: [] }; DOC.libraries.push(l); state.src = { type: 'lib', id: l.id }; state.srcMenu = false; }), { placeholder: 'Christmas' });
A.newPlaylist = () => ask('New playlist', 'Name', '', v => mutate(() => { const p = { id: newId('pl'), name: v, items: [] }; DOC.playlists.push(p); state.src = { type: 'pl', id: p.id }; state.srcMenu = false; state.openItem = null; }), { placeholder: 'Sunday Morning' });
M.lib = ([id]) => { const l = byId(DOC.libraries, id); return [
  { t: 'Rename', f: () => renameAt(state.src.type === 'lib' && state.src.id === l.id ? '.plbtn > span' : `[data-a="src:lib,${l.id}"] .t`, l.name, v => mutate(() => { l.name = v; }), 'Rename library') },
  { sep: true }, { t: 'Delete Library', f: () => undoable(`Delete “${l.name}”?`, 'The songs stay in All Songs.', 'Delete', () => mutate(() => { DOC.libraries.splice(DOC.libraries.indexOf(l), 1); if (state.src.id === id) state.src = { type: 'lib', id: 'all' }; })) }]; };
M.pl = ([id]) => { const p = byId(DOC.playlists, id); return [
  { t: 'Rename', f: () => renameAt(state.src.type === 'pl' && state.src.id === p.id ? '.plbtn > span' : `[data-a="src:pl,${p.id}"] .t`, p.name, v => mutate(() => { p.name = v; }), 'Rename playlist') },
  { t: 'Duplicate', f: () => mutate(() => { const c = clone(p); c.id = newId('pl'); c.name += ' copy'; c.items.forEach(i => { i.id = newId('it'); }); DOC.playlists.push(c); }) },
  { t: 'Export…', f: () => exportSheet(p.name, p.items.filter(i => i.song).map(i => i.song)) },
  { sep: true }, { t: 'Delete Playlist', dim: DOC.playlists.length === 1, f: () => undoable(`Delete “${p.name}”?`, 'Its songs stay in the library.', 'Delete', () => mutate(() => { const k = DOC.playlists.indexOf(p); DOC.playlists.splice(k, 1); if (state.src.type === 'pl' && state.src.id === id) state.src = { type: 'pl', id: (DOC.playlists[k - 1] || DOC.playlists[k] || DOC.playlists[0]).id }; })) }]; };      // the one in front: the one before it opens, or the next if it was first

/* ───────── playlist items ───────── */
const itemById = id => byId(playlist().items, id);
// An item set to show with a version: a pill with the version's name on its row, lit (on screen) while it is the one up
const verLive = d => !!(d.item && d.item.version && state.version && state.version.id === d.item.version && state.version.from === d.key && state.on);
const verPill = d => d.item && d.item.version && byId(DOC.versions, d.item.version) ? html`<i class="sh-ver ${verLive(d) ? 'on' : ''}" title="Shows with the ${versionName(d.item.version)} version">${versionName(d.item.version)}</i>` : '';
// The easy way to set it: a version button among the song's (or passage's) title-bar tools, lit when one is set; one click
// opens the choice. Shown only when a theme has a version.
const verTool = d => !DOC.versions.length || !d.item ? '' : html`<button class="iconbtn ${d.item.version ? 'vset' : ''} ${verLive(d) ? 'vlive' : ''}" data-a="menu:itemVersion,${d.key}" title="${d.item.version ? `Shows with the ${versionName(d.item.version)} version${d.item.versionKeep ? ', kept after it' : ''}. Click to change` : 'Show this with a theme version, such as ' + DOC.versions[0].name}" aria-label="Theme version">${I.theme}</button>`;
function pickSong(title, done) {
  openSheet({ title, body: html`<div class="ui-list">${DOC.songs.map(s => html`<button class="rowbtn" data-a="pickSongRow:${s.id}"><span class="ico">${I.song}</span><span class="t">${s.title}</span><span class="meta mono">${state.src.type === 'pl' && playlist().items.some(x => x.song === s.id) ? 'In this playlist · ' : ''}${s.slides.length} slides</span></button>`)}</div>`, buttons: [{ t: 'Cancel' }] });
  state.sheet.done = done;
}
A.pickSongRow = ([id]) => { const done = state.sheet.done; closeSheet(); done(id); };
const addItem = it => mutate(() => { const items = playlist().items, at = items.findIndex(i => i.id === state.openItem); items.splice(at < 0 ? items.length : at + 1, 0, { id: newId('it'), ...it }); });
M.addItem = () => [
  { t: 'A song…', f: () => pickSong('Add a song', id => addItem({ kind: 'song', song: id })) },
  { t: 'A Bible passage…', f: () => { state.mode = 'bible'; render(); refuse('Look a passage up, then Add to playlist'); } },
  { t: 'A header…', f: () => ask('New header', 'Name', '', v => addItem({ kind: 'header', name: v }), { placeholder: 'Worship' }) },
  { t: 'A placeholder…', f: () => ask('New placeholder', 'What it keeps a place for', '', v => addItem({ kind: 'placeholder', name: v, song: null }), { placeholder: 'Sermon slides' }) },
  { t: 'A picture or video', sub: DOC.media.map(m => ({ t: m.name + (playlist().items.some(x => x.media === m.id) ? ' · in this playlist' : ''), f: () => addItem({ kind: 'media', media: m.id }) })) },
  { t: 'A media playlist', sub: DOC.mediaPlaylists.map(m => ({ t: m.name + (playlist().items.some(x => x.mp === m.id) ? ' · in this playlist' : ''), f: () => addItem({ kind: 'mediaPlaylist', mp: m.id }) })) }];
M.item = ([id]) => {
  const items = playlist().items, it = itemById(id), n = items.indexOf(it), s = it.song && songById(it.song);
  const pk = itemSel().includes(id) ? itemSel() : [id], sorted = items.filter(x => pk.includes(x.id));      // with several picked, the menu acts on all of them
  const move = by => mutate(() => { const L = playlist().items, order = by < 0 ? sorted : [...sorted].reverse();
    for (const x of order) { const i = L.indexOf(x), j = i + by; if (j < 0 || j >= L.length || pk.includes(L[j].id)) continue; L.splice(i, 1); L.splice(j, 0, x); } });
  const edgeUp = items.indexOf(sorted[0]) === 0, edgeDown = items.indexOf(sorted[sorted.length - 1]) === items.length - 1;
  return [
    s && { t: 'Add Slide', f: () => mutate(() => { const last = s.slides[s.slides.length - 1]; s.slides.push(slide(last ? last.group : 'Verse 1', 'New slide', '')); }) },
    s && { t: 'Song', sub: M.song([s.id, playlist().id, id]) },
    (it.kind === 'header' || it.kind === 'placeholder') && { t: 'Rename', f: () => renameAt(it.kind === 'header' ? `#left .sh-hrow[data-drag="item:${id}"] .hn` : `#left [data-drag="item:${id}"] .t`, it.name, v => mutate(() => { it.name = v; }), 'Rename') },
    it.kind === 'placeholder' && { t: 'Fill with Song…', f: () => A.fillSlot([id]) },
    it.kind === 'passage' && { t: 'Open on the Bible Page', f: () => { lookUp({ ...it.passage }); state.mode = 'bible'; render(); } },
    it.kind === 'placeholder' && it.song && { t: 'Empty It', f: () => mutate(() => { it.song = null; }) },
    // the owner: "clicking the three buttons and have a 'version' section in the dropdown": the versions right in the menu, one click
    ...(DOC.versions.length > 0 && (it.kind === 'song' || it.kind === 'passage' || (it.kind === 'placeholder' && it.song)) ? [{ head: 'Version' }, ...M.itemVersion([id]).slice(1, -1).filter(i => !i.sep), { sep: true }] : []),
    { t: pk.length > 1 ? `Move ${pk.length} Up` : 'Move Up', dim: edgeUp, f: () => !edgeUp && move(-1) }, { t: pk.length > 1 ? `Move ${pk.length} Down` : 'Move Down', dim: edgeDown, f: () => !edgeDown && move(1) },
    { sep: true }, (() => { const all = itemSel().includes(id) ? itemSel() : [id]; return { t: all.length > 1 ? `Remove ${all.length} Items from Playlist` : 'Remove from Playlist', f: () => removeItems(all) }; })(),
    s && { t: 'Delete Song from Library…', f: () => { const live = state.live && state.on && decks().some(d => d.key === state.live.deck && d.song === s);
      confirmDo(`Delete “${s.title}”?`, `${live ? 'It’s on the screens now; it comes off. ' : ''}It leaves every library; playlists keep its place and show it as missing. This can’t be undone.`, 'Delete', () => mutate(() => { DOC.songs.splice(DOC.songs.indexOf(s), 1); DOC.libraries.forEach(l => { l.songs = l.songs.filter(x => x !== s.id); }); if (live) clear('slide'); })); } }];
};
// Delete in a playlist (and the menu's Remove): the picked items go at once, never a song itself; what is on screen stays on
// screen; ⌘Z puts them back where they were, still picked. In a library Delete still asks.
function removeItems(ids) { const p = playlist(), gone = p.items.filter(i => ids.includes(i.id)); if (!gone.length) return;
  if (state.live && ids.includes(state.live.deck)) state.heldDeck = deckByKey(state.live.deck);      // it stays on screen, and Space and the arrows go on through it
  mutate(() => { p.items = p.items.filter(i => !ids.includes(i.id)); if (ids.includes(state.openItem)) state.openItem = null; }); state.itemPick = gone.map(i => i.id);
   }
A.fillSlot = ([id]) => pickSong('Choose a song', sid => { if (playlist().items.some(x => x.song === sid && x.id !== id)) return refuse(`${songById(sid).title} is already in ${playlist().name}.`); mutate(() => { itemById(id).song = sid; }); });

/* ───────── songs ───────── */
function parseSongText(text) {
  const drafts = []; let group = 'Verse 1', cur = null, inTr = false;
  for (const raw of text.replace(/\r/g, '').split('\n')) {
    const line = raw.trimEnd(), head = /^\[(.+)\]$/.exec(line.trim());
    if (head) { group = head[1].trim(); cur = null; continue; }
    if (!line.trim()) { cur = null; continue; }
    if (!cur) { cur = { group, pri: [], tr: [] }; drafts.push(cur); inTr = false; }
    if (line.trim() === '--') { inTr = true; continue; }
    (inTr ? cur.tr : cur.pri).push(line);
  }
  return drafts;
}
function slidesFromDrafts(drafts, old) {   // rebuilt slides keep their looks, labels and notes
  return drafts.map((d, n) => {
    const s = old && old[n] ? clone(old[n]) : old && old.length ? { ...clone(old[old.length - 1]), label: '', notes: '', hotkey: '', actions: [] } : slide(d.group, '', '');
    s.id = newId('s'); s.objects.forEach(o => { o.id = newId('o'); }); s.group = d.group;
    let main = s.objects.find(o => o.role === 'main'); if (!main) { main = words('main', ''); s.objects.unshift(main); }
    setWords(main, d.pri.join('\n'));
    const tr = s.objects.find(o => o.role === 'translation');
    if (d.tr.length) { if (tr) setWords(tr, d.tr.join('\n')); else s.objects.push(words('translation', d.tr.join('\n'))); } else if (tr) s.objects.splice(s.objects.indexOf(tr), 1);
    return s;
  });
}
function songText(s) {
  let out = '', last = null;
  s.slides.forEach((sl, k) => { if (k > 0) out += '\n'; if (sl.group !== last) out += `[${sl.group}]\n`; last = sl.group; const tr = slideWords(sl, 'translation'); out += slideWords(sl) + '\n' + (sl.objects.some(o => o.role === 'translation') && tr ? `--\n${tr}\n` : ''); });
  return out;
}
/* New Presentation, as the app's window (home/new_sheet.rs on int/dev35), in the dashboard's look. The owner, 11 December: "the app
   updated the command n feature, it nolonger imports as song its now multiple, and were now going form the perspective of
   presentation becuse song is not alwyas needed to be made". The app's parts, words and behaviour:
   - 600 pt wide. Name, filled with a name nothing has ("New Presentation", "New Presentation 2") and selected.
   - "Start with": three cards of one size, the one chosen ringed. Words / Blank slides / Files.
   - Under them a part of one fixed height (284 pt), so the window never changes size:
     Words: the words (seven rows), the line about the format, Theme; Author and CCLI song number only once there are words.
     Blank slides: Theme, Template (a switch while there are four or fewer, a menu otherwise; none with one template), a line.
     Files: Theme, two cards that each open the file window, a line. The name is then the file's unless one is typed; no Create.
   - Theme: Blank, a line, Main Theme (where it starts), then the themes.
   - Cancel and Create (96 pt), Create idle with no name. Enter in the name creates; Escape cancels. Command-N opens it.
   The look: the dark module, headings' type for the title and labels, dark wells, the cards as keys with a lamp, Create in orange. */
const NP_STARTS = [['words', 'Words', 'Type or paste them. They are split into slides and parts, as a song’s are', 'Start from words you type or paste.'],
  ['blank', 'Blank slides', 'An empty slide to lay out yourself', 'Start with one empty slide.'],
  ['files', 'Files', 'Pictures, a PDF or a presentation file: each one becomes a slide', 'Start from pictures, a PDF or a presentation file.']];
const npTemplates = theme => { if (theme === 'blank') return [];      // the Blank theme has no templates to pick: an empty slide is an empty slide
  const th = themeFor(null, theme || null); return (th ? th.templates : []).filter(t => t.for !== 'bible' && !t.version); };
const npThemeRow = n => html`<label class="cap" for="npTheme${n}">Theme</label><select class="sel np-theme" id="npTheme${n}" title="The theme the new presentation is drawn with."><option value="blank">Blank</option><hr><option value="" selected>Main Theme</option>${DOC.themes.map(t => html`<option value="${t.id}">${t.name}</option>`)}</select>`;
const npTemplateRow = () => { const p = state.newP, tp = npTemplates(p.theme), now = tp.some(t => t.id === p.template) ? p.template : tp[0] && tp[0].id;
  return tp.length < 2 ? '' : html`<span class="cap">Template</span>${tp.length <= 4 ? html`<div class="seg np-seg">${tp.map(t => html`<button class="${t.id === now ? 'on' : ''}" data-a="npTemplate:${t.id}" title="The template the new presentation’s first slide is drawn with.">${t.name}</button>`)}</div>` : html`<select class="sel" id="npTpl">${tp.map(t => html`<option value="${t.id}" ${{ selected: t.id === now }}>${t.name}</option>`)}</select>`}`; };
A.npTemplate = ([id]) => { state.newP.template = id; put('npTplRow', npTemplateRow()); };
A.npStart = ([k]) => { const p = state.newP; p.start = k;
  if (!p.themeSet) { p.theme = k === 'blank' ? 'blank' : ''; for (const o of document.querySelectorAll('#sheet .np-theme')) o.value = p.theme; put('npTplRow', npTemplateRow()); }      // until a theme is picked by hand: Blank for blank slides, Main Theme for words and files
  for (const c of document.querySelectorAll('#sheet .np-card')) { const on = c.dataset.a === `npStart:${k}`; c.classList.toggle('on', on); c.setAttribute('aria-pressed', on); }
  for (const e of document.querySelectorAll('#sheet [data-np]')) e.hidden = !e.dataset.np.split(' ').includes(k);
  const create = $('npCreate'); if (create) { create.hidden = k === 'files'; create.disabled = !$('npName').value.trim(); } if (k !== 'files') $('npName').focus(); };
A.npFiles = ([kind]) => { const p = state.newP, name = $('npFile').value.trim(); state.newFiles = { name: name || null, theme: p.theme || null }; closeSheet(); if (kind === 'pictures') A.importDo(['pictures']); else A.importPres(); };
A.newSong = () => { const taken = n => DOC.songs.some(x => x.title === n); let title = 'New Presentation'; for (let n = 2; taken(title); n++) title = `New Presentation ${n}`;
  const p = state.newP = { start: 'words', theme: '', template: null };
  const make = () => {
    const title = $('npName').value.trim(); if (!title || p.start === 'files') return false;
    const words = p.start === 'words' ? $('npWords').value : '', drafts = parseSongText(words), blank = p.theme === 'blank', theme = blank ? (DOC.themes.find(t => t.builtIn) || {}).id || null : p.theme || null;
    const tp = npTemplates(p.theme), tpl = tp.some(t => t.id === p.template) ? p.template : tp[0] ? tp[0].id : null;
    mutate(() => { const s = song(title, []); s.theme = theme; if (blank) s.blankTheme = true;
      if (p.start === 'blank') { s.slides = [slide('', '', '', { template: tpl, objects: [] })]; s.plain = true; }      // not a song: no words, no parts
      else { s.slides = drafts.length ? slidesFromDrafts(drafts) : [slide('Verse 1', '', '')]; if (words.trim()) { s.info.author = $('npAuthor').value.trim(); s.info.ccli = $('npCcli').value.trim(); } }
      DOC.songs.push(s);
      if (state.src.type === 'lib' && state.src.id !== 'all') byId(DOC.libraries, state.src.id).songs.push(s.id);
      if (state.src.type === 'pl') { const items = playlist().items, at = state.openItem ? items.indexOf(byId(items, state.openItem)) : -1, it = { id: newId('it'), kind: 'song', song: s.id }; items.splice(at < 0 ? items.length : at + 1, 0, it); state.openItem = it.id; } else state.openSong = s.id; });      // into the playlist listed, right after its open item
  };
  openSheet({ title: 'New Presentation', cls: 'dk-sheet np-sheet',
    body: html`<div class="np-rows"><label class="cap" for="npName">Name</label><span class="np-names"><input class="field" id="npName" data-np="words blank" value="${title}" title="The new presentation’s name."><input class="field" id="npFile" data-np="files" hidden placeholder="The file’s name, unless you type one here" title="A name for the presentation made from the files; without one it takes the file’s name."></span></div>
      <span class="cap np-sw">Start with</span>
      <div class="np-cards">${NP_STARTS.map(([k, t, line, hint]) => html`<button class="np-card ${k === 'words' ? 'on' : ''}" data-a="npStart:${k}" aria-pressed="${k === 'words'}" title="${hint}"><b><i class="lamp"></i>${t}</b><span>${line}</span></button>`)}</div>
      <div class="np-under">
        <div data-np="words"><textarea class="ui-ta" id="npWords" rows="7" title="The song’s words, if you have them: a blank line starts a new slide." placeholder="[Verse 1]&#10;The first slide's lines&#10;&#10;The next slide&#10;&#10;[Chorus]&#10;…"></textarea>
          <p class="np-note">A line in square brackets starts a group; a blank line starts a new slide; -- before a line starts its translation.</p>
          <div class="np-rows">${npThemeRow('W')}<label class="cap" for="npAuthor" data-nw hidden>Author</label><input class="field" id="npAuthor" data-nw hidden title="Who wrote the song, for its copyright line."><label class="cap" for="npCcli" data-nw hidden>CCLI song number</label><input class="field" id="npCcli" data-nw hidden inputmode="numeric" title="The song’s number in the CCLI catalogue, for its copyright line."></div></div>
        <div data-np="blank" hidden><div class="np-rows">${npThemeRow('B')}</div><div class="np-rows" id="npTplRow">${npTemplateRow()}</div>
          <p class="np-note">It starts with one slide. Add more, and what goes on them, in the Edit view.</p></div>
        <div data-np="files" hidden><div class="np-rows">${npThemeRow('F')}</div>
          <div class="np-cards two"><button class="np-card" data-a="npFiles:pictures" title="Choose pictures: together they become one presentation."><b>Pictures as slides</b><span>Pictures chosen together become one presentation, a slide each, in the order their names number them</span></button>
            <button class="np-card" data-a="npFiles:presentation" title="Choose a presentation file or a PDF to make slides from."><b>A presentation</b><span>A .pptx, .ppsx, .key, .odp, .ppt or .pps file, or a PDF</span></button></div>
          <p class="np-note">Either opens a window to choose the files in. A name typed above is used when one presentation is made.</p></div>
      </div>`,
    buttons: [{ t: 'Cancel' }, { t: 'Create', primary: true, f: make }] });
  const sh = $('sheet'), t = $('npName'), create = [...sh.querySelectorAll('.ui-sf .btn')].pop(); create.id = 'npCreate'; create.title = 'Make the presentation and open its slides.'; t.select();
  t.addEventListener('input', () => { create.disabled = !t.value.trim(); });
  t.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.isComposing && t.value.trim()) { e.preventDefault(); create.click(); } });
  $('npWords').addEventListener('input', () => { const has = !!$('npWords').value.trim(); for (const e of sh.querySelectorAll('[data-nw]')) e.hidden = !has; });
  for (const th of sh.querySelectorAll('.np-theme')) th.addEventListener('change', () => { p.theme = th.value; p.themeSet = true; for (const o of sh.querySelectorAll('.np-theme')) o.value = th.value; put('npTplRow', npTemplateRow()); });      // one theme, whichever start shows it
  for (const f of sh.querySelectorAll('input, select, textarea')) f.addEventListener('keydown', e => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeSheet(); } }); };      // Escape cancels from inside a field too, as in the app
A.songInfo = ([id]) => { const s = songById(id), i = s.info; openSheet({ title: `${s.title} · details`,
  body: html`${catInfo(s)}${[['artist', 'Artist'], ['author', 'Author'], ['publisher', 'Publisher'], ['year', 'Year'], ['ccli', 'CCLI Song #']].map(([k, l]) => field(l, html`<input class="field" id="si-${k}" value="${i[k] == null ? '' : i[k]}">`))}<p class="ui-p sub" style="margin-top:10px">${copyrightLine(s) || 'The copyright line is built from these'}</p>`,
  buttons: [{ t: 'Cancel' }, { t: 'Save', primary: true, f: () => mutate(() => { for (const k of Object.keys(i)) i[k] = $('si-' + k).value.trim(); }) }] }); };
A.songNotes = ([id]) => { const s = songById(id); openSheet({ title: `${s.title} · operator notes`, body: html`<textarea class="ui-ta" id="snText" placeholder="Notes for whoever runs the slides">${s.notes || ''}</textarea>`,
  buttons: [{ t: 'Cancel' }, { t: 'Save', primary: true, f: () => mutate(() => { s.notes = $('snText').value; }) }] }); };
A.songWords = ([id]) => { const d = decks().find(x => x.song && x.song.id === id); enterEdit(d ? d.key : null, 0, id); state.reflow = true; render(); };
A.songArr = ([id]) => { state.arrOpen[id] = !state.arrOpen[id]; render(); };
const usualTrans = () => { const t = DOC.settings.transition; return t.kind === 'Cut' ? 'Usual (Cut)' : `Usual (${t.kind}, ${t.time} s)`; };
const transitionSub = (now, set) => [{ t: usualTrans(), on: !now, f: () => set(null) }, ...TRANSITIONS.map(k => ({ t: k, on: now && now.kind === k, f: () => set({ kind: k, time: k === 'Cut' ? 0 : .7, dir: 'Left' }) }))];
// From a playlist's item, the song's menu leaves that playlist out of Add to Playlist (the owner: "there shouldnt be an option
// to add it to the playlist its already in"); from a library, every playlist is offered.
M.song = ([id, inPl, itemId]) => { const s = songById(id), pk = itemId && itemSel().includes(itemId) ? itemSel().map(x => (itemById(x) || {}).song).filter(Boolean) : [id]; return [
  DOC.playlists.every(p => p.id === inPl) ? { t: 'Add to New Playlist…', f: () => ask('New playlist', 'Name', '', v => { mutate(() => { DOC.playlists.push({ id: newId('pl'), name: v, items: pk.map(sid => ({ id: newId('it'), kind: 'song', song: sid })) }); }); toast(`Added ${pk.length > 1 ? pk.length + ' songs' : s.title} to ${v}.`); }, { placeholder: 'Sunday Evening' }) } :
  { t: 'Add to Playlist', sub: [...DOC.playlists.filter(p => p.id !== inPl).map(p => ({ t: p.name + (p.items.some(x => x.song === id) ? ' · in it already' : ''), f: () => { mutate(() => { pk.forEach(sid => p.items.push({ id: newId('it'), kind: 'song', song: sid })); }); toast(pk.length > 1 ? `Added ${pk.length} songs to ${p.name}.` : `Added ${s.title} to ${p.name}.`); } })), { sep: true },
    { t: 'New Playlist…', f: () => ask('New playlist', 'Name', '', v => mutate(() => { DOC.playlists.push({ id: newId('pl'), name: v, items: [{ id: newId('it'), kind: 'song', song: id }] }); toast(`Made ${v} with ${s.title} in it`); }), { placeholder: 'Sunday Evening' }) }] },
  { t: 'Libraries', sub: DOC.libraries.map(l => ({ t: l.name, on: l.songs.includes(id), f: () => mutate(() => { l.songs.includes(id) ? l.songs.splice(l.songs.indexOf(id), 1) : l.songs.push(id); }) })) },
  { sep: true },
  { t: 'Rename', f: () => { const d = decks().find(x => x.song && x.song.id === s.id && x.key === state.openItem) || decks().find(x => x.song && x.song.id === s.id);      // on its title bar, else its row in the list
    renameAt((d && document.querySelector(`[id="deck-${d.key}"] > b`)) || document.querySelector(`[data-a="openSong:${s.id}"] .t`), s.title, v => mutate(() => { s.title = v; }), 'Rename song', 'Title'); } },
  { t: 'Duplicate', f: () => mutate(() => { const c = clone(s); c.id = newId('song'); c.title += ' copy'; c.slides.forEach(sl => { sl.id = newId('s'); sl.objects.forEach(o => { o.id = newId('o'); }); });      // beside the original: in the song list, its libraries and this playlist
    DOC.songs.splice(DOC.songs.indexOf(s) + 1, 0, c); DOC.libraries.forEach(l => { const k = l.songs.indexOf(s.id); if (k >= 0) l.songs.splice(k + 1, 0, c.id); });
    if (itemId) { const L = playlist().items, k = L.findIndex(x => x.id === itemId); if (k >= 0) L.splice(k + 1, 0, { id: newId('it'), kind: 'song', song: c.id }); } }) },
  { t: 'Details…', f: () => A.songInfo([id]) }, { t: 'Words…', f: () => A.songWords([id]) },
  { t: 'Theme', sub: [{ t: 'The songs theme', on: !s.theme, f: () => mutate(() => { s.theme = null; }) }, ...DOC.themes.map(t => ({ t: t.name, on: s.theme === t.id, f: () => mutate(() => { s.theme = t.id; }) }))] },
  { t: 'Transition', sub: transitionSub(s.transition, v => mutate(() => { s.transition = v; })) },
  { t: 'Loop to First Slide', on: s.loop, f: () => mutate(() => { s.loop = !s.loop; }) },
  { t: 'Play on Announcements Layer', f: () => { state.ann = { song: id, q: 0, left: s.slides[0].advance || 8 }; state.annOffSlides = false; render();  } },
  { sep: true }, { t: 'Export…', f: () => exportSheet(s.title, [id]) },
  !inPl && { t: 'Delete…', f: () => confirmDo(`Delete “${s.title}”?`, 'It leaves every library. Playlists keep its place and show it as missing. This can’t be undone.', 'Delete', () => mutate(() => { DOC.songs.splice(DOC.songs.indexOf(s), 1); DOC.libraries.forEach(l => { l.songs = l.songs.filter(x => x !== id); }); if (state.openSong === id) state.openSong = (DOC.songs[0] || {}).id; })) }]; };

/* arrangements: the groups in the order they are sung */
const arrOf = s => s.arrangement && byId(s.arrangements, s.arrangement);
M.arrPick = ([id]) => { const s = songById(id), a = arrOf(s); return [
  { t: 'As written', on: !a, f: () => mutate(() => { s.arrangement = null; }) },
  ...s.arrangements.map(x => ({ t: x.name, on: a === x, f: () => mutate(() => { s.arrangement = x.id; }) })), { sep: true },
  { t: 'New Arrangement…', f: () => ask('New arrangement', 'Name', '', v => mutate(() => { const x = { id: newId('arr'), name: v, groups: [...new Set(s.slides.map(sl => sl.group))] }; s.arrangements.push(x); s.arrangement = x.id; }), { placeholder: 'As sung' }) },
  a && { t: 'Rename', f: () => renameAt(`.sh-arr[data-arr="${s.id}"] .sh-arrname`, a.name, v => mutate(() => { a.name = v; }), 'Rename arrangement') },
  a && { t: 'Delete', f: () => mutate(() => { s.arrangements.splice(s.arrangements.indexOf(a), 1); s.arrangement = null; }) }]; };
M.arrAdd = ([id]) => { const s = songById(id); return [...new Set(s.slides.map(sl => sl.group))].map(g => ({ t: g, f: () => mutate(() => { arrOf(s).groups.push(g); }) })); };
// A group sung several times running is one piece marked ×2, ×3…; underneath it is simply the group listed that many times.
const arrRuns = groups => groups.reduce((r, g, i) => { const last = r[r.length - 1]; if (last && last.g === g) last.count++; else r.push({ g, start: i, count: 1 }); return r; }, []);
function arrMove(groups, from, to, after) {       // the piece that starts at `from` goes just before, or just after, the piece that starts at `to`
  const runs = arrRuns(groups), a = runs.findIndex(r => r.start === from), target = runs.find(r => r.start === to); if (a < 0 || !target || runs[a] === target) return;
  const piece = runs.splice(a, 1)[0]; runs.splice(runs.indexOf(target) + (after ? 1 : 0), 0, piece); groups.splice(0, groups.length, ...runs.flatMap(r => Array(r.count).fill(r.g)));
}
M.arrChip = ([id, n]) => { const s = songById(id), g = arrOf(s).groups, runs = arrRuns(g), at = runs.findIndex(r => r.start === +n), run = runs[at]; if (!run) return [];
  const times = c => mutate(() => { g.splice(run.start, run.count, ...Array(c).fill(run.g)); });
  return [{ head: 'How many times' }, { t: 'Once', on: run.count === 1, f: () => times(1) }, ...[2, 3, 4].map(c => ({ t: '×' + c, on: run.count === c, f: () => times(c) })),
    { t: run.count > 4 ? `×${run.count} · change…` : 'More…', on: run.count > 4, f: () => ask('How many times', 'Times', String(Math.max(5, run.count)), v => { const c = Math.round(+v); if (c >= 1 && c <= 20) times(c); else refuse('A number from 1 to 20'); }) }, { sep: true },
    { t: 'Move Left', dim: at === 0, f: () => mutate(() => arrMove(g, run.start, runs[at - 1].start, false)) }, { t: 'Move Right', dim: at === runs.length - 1, f: () => mutate(() => arrMove(g, run.start, runs[at + 1].start, true)) },
    { t: 'Remove', dim: runs.length === 1, f: () => mutate(() => { g.splice(run.start, run.count); }) }]; };
A.arrGo = ([key, n]) => { const d = deckByKey(key), a = arrOf(d.song); let q = 0; for (let i = 0; i < +n; i++) q += d.song.slides.filter(sl => sl.enabled && sl.group === a.groups[i]).length; if (q < d.seq.length) go(key, q); };

/* ───────── slides: picking, the menu, and what it does ───────── */
function pickSlide(key, s, run) {
  const p = state.picked.deck === key ? state.picked : { deck: key, set: [], anchor: s };
  if (run && p.anchor != null) { const [a, b] = [Math.min(p.anchor, s), Math.max(p.anchor, s)]; p.set = []; for (let i = a; i <= b; i++) p.set.push(i); }
  else { p.set.includes(s) ? p.set.splice(p.set.indexOf(s), 1) : p.set.push(s); p.anchor = s; }
  state.picked = p; render();
}
const targets = (key, s) => state.picked.deck === key && state.picked.set.includes(s) ? [...state.picked.set].sort((a, b) => a - b) : [s];
A.goAt = ([key, q]) => { state.picked = { deck: null, set: [] }; state.cue = null; go(key, +q); };
A.go = ([key, s], el, ev) => { if (ev && (ev.metaKey || ev.ctrlKey || ev.shiftKey)) return pickSlide(key, +s, ev.shiftKey); state.picked = { deck: null, set: [] }; state.cue = null; go(key, null, +s); };      // a click puts that slide on and drops the cue
A.editSlide = ([key, s]) => { if (!key.startsWith('cat-')) return enterEdit(key, +s);      // a catalog song edited joins the library first
  let j; mutate(() => { j = catJoin(key.slice(8)); }); toast(`“${j.title}” is in your library now, to change as you like`); enterEdit(null, +s, j.id); };
function slideOp(key, s, what) {
  const d = deckByKey(key), song = d.song, idx = targets(key, s), sl = song.slides;
  if (what === 'copy' || what === 'cut') { state.clip = { type: 'slides', slides: idx.map(i => clone(sl[i])) }; if (what === 'copy') return toast(`${idx.length} slide${idx.length > 1 ? 's' : ''} copied`); }
  if (what === 'style') { const m = sl[s].objects.find(o => o.role === 'main'); state.clip = { type: 'style', style: clone((m && m.style) || {}), frame: m && m.frame ? clone(m.frame) : null }; return toast('Text style copied'); }
  mutate(() => {
    const fresh = x => { const c = clone(x); c.id = newId('s'); c.objects.forEach(o => { o.id = newId('o'); }); return c; };
    if (what === 'cut' || what === 'delete') [...idx].reverse().forEach(i => sl.splice(i, 1));
    if (what === 'paste' && state.clip && state.clip.type === 'slides') sl.splice(idx[idx.length - 1] + 1, 0, ...state.clip.slides.map(fresh));
    if (what === 'pastestyle' && state.clip && state.clip.type === 'style') idx.forEach(i => { const m = sl[i].objects.find(o => o.role === 'main'); if (m) { m.style = clone(state.clip.style); if (state.clip.frame) m.frame = clone(state.clip.frame); } });
    if (what === 'duplicate') sl.splice(idx[idx.length - 1] + 1, 0, ...idx.map(i => fresh(sl[i])));
    if (what === 'up' && idx[0] > 0) { const x = sl.splice(idx[0] - 1, 1)[0]; sl.splice(idx[idx.length - 1], 0, x); }
    if (what === 'down' && idx[idx.length - 1] < sl.length - 1) { const x = sl.splice(idx[idx.length - 1] + 1, 1)[0]; sl.splice(idx[0], 0, x); }
    if (!sl.length) sl.push(slide('Verse 1', '', ''));
    state.picked = { deck: null, set: [] };
  });
}
const setSlides = (key, s, fn) => mutate(() => targets(key, s).forEach(i => fn(deckByKey(key).song.slides[i])));
M.slide = ([key, s]) => {
  s = +s; const d = deckByKey(key), sl = d.slides[s];
  if (!d.song) return [{ t: 'Show', f: () => go(key, null, s) }, d.kind === 'passage' && { t: 'Open on the Bible Page', f: () => { const it = d.item; if (it) state.bible.ref = { ...it.passage }; state.mode = 'bible'; render(); } }];
  const n = targets(key, s).length, th = themeFor(d.song);
  const stepChoices = [...['all', 'slide', 'media', 'props', 'messages', 'audio'].map(w => ({ do: 'clear', what: w })), ...DOC.messages.map(m => ({ do: 'message', what: 'show', name: m.name })), { do: 'message', what: 'hide' },
    ...DOC.props.flatMap(p => [{ do: 'prop', what: 'show', name: p.name }, { do: 'prop', what: 'hide', name: p.name }]), ...DOC.timers.flatMap(t => ['start', 'stop', 'reset'].map(w => ({ do: 'timer', what: w, name: t.name }))),
    { do: 'audience', on: true }, { do: 'audience', on: false }, ...DOC.media.map(m => ({ do: 'media', id: m.id }))];
  return [
    { t: 'Edit', f: () => enterEdit(key, s) }, { sep: true },
    { t: 'Cut', k: '⌘X', f: () => slideOp(key, s, 'cut') }, { t: 'Copy', k: '⌘C', f: () => slideOp(key, s, 'copy') },
    { t: 'Paste', k: '⌘V', dim: !state.clip || state.clip.type !== 'slides', f: () => slideOp(key, s, 'paste') },
    { t: 'Duplicate', f: () => slideOp(key, s, 'duplicate') }, { t: n > 1 ? `Delete ${n} Slides` : 'Delete', f: () => undoable(n > 1 ? `Delete ${n} slides?` : 'Delete this slide?', 'Undo brings them back.', 'Delete', () => slideOp(key, s, 'delete')) },
    { t: 'Move Up', dim: s === 0, f: () => slideOp(key, s, 'up') }, { t: 'Move Down', dim: s === d.slides.length - 1, f: () => slideOp(key, s, 'down') }, { sep: true },
    { t: 'Group', sub: DOC.groups.map(g => ({ t: g.name, on: sl.group === g.name, f: () => setSlides(key, s, x => { x.group = g.name; }) })) },
    { t: 'Label', sub: [{ t: 'None', on: !sl.label, f: () => setSlides(key, s, x => { x.label = ''; }) }, ...LABELS.map(l => ({ t: l, on: sl.label === l, f: () => setSlides(key, s, x => { x.label = l; }) })),
      { t: 'Another…', f: () => ask('Label', 'Label', sl.label, v => setSlides(key, s, x => { x.label = v; }), { allowEmpty: true }) }] },
    { t: 'Transition', sub: transitionSub(sl.transition, v => setSlides(key, s, x => { x.transition = v; })) },
    { t: sl.hotkey ? `Hot Key: ${sl.hotkey}` : 'Hot Key…', f: () => ask('Hot key', 'A letter or digit that puts this slide on screen', sl.hotkey, v => mutate(() => { sl.hotkey = v.slice(0, 1).toUpperCase(); }), { allowEmpty: true }) },
    { t: 'Go to Next', sub: [0, 3, 5, 8, 15, 30].map(t => ({ t: t ? `After ${t} seconds` : 'None', on: (sl.advance || 0) === t, f: () => setSlides(key, s, x => { x.advance = t; }) })) },
    { t: 'Template', sub: [{ t: 'Usual (the theme picks)', on: !sl.template, f: () => setSlides(key, s, x => { x.template = null; }) }, ...th.templates.filter(t => t.for !== 'bible').map(t => ({ t: t.name, on: sl.template === t.id, f: () => setSlides(key, s, x => { x.template = t.id; }) }))] },
    { t: 'Media', sub: [{ t: 'None', on: !sl.media, f: () => setSlides(key, s, x => { x.media = null; }) }, ...DOC.media.map(m => ({ t: m.name, on: sl.media === m.id, f: () => setSlides(key, s, x => { x.media = m.id; }) }))] },
    { t: `Actions${sl.actions.length ? ` (${sl.actions.length})` : ''}`, sub: [...sl.actions.map((a, i) => ({ t: `Remove: ${stepText(a)}`, f: () => mutate(() => { sl.actions.splice(i, 1); }) })), sl.actions.length && { sep: true },
      { t: 'Add an Action', sub: stepMenu(c => { closeSheet(); mutate(() => { sl.actions.push(clone(c)); }); }) }] },
    { t: sl.enabled ? 'Disable' : 'Enable', f: () => setSlides(key, s, x => { x.enabled = !sl.enabled; }) }, sl.check && { t: 'Mark as Checked', f: () => setSlides(key, s, x => { delete x.check; }) }, { sep: true },
    { t: 'Copy Style', f: () => slideOp(key, s, 'style') }, { t: 'Paste Style', dim: !state.clip || state.clip.type !== 'style', f: () => state.clip && state.clip.type === 'style' && slideOp(key, s, 'pastestyle') }];
};

/* ───────── middle ───────── */
function slideTile(d, sl, s, at) {      // `at`, when the song has an arrangement: where this tile stands in the order sung
  const q = at ? at.q : -1, again = !!(at && at.again), num = two((q >= 0 ? q : s) + 1);
  const first = at ? at.prev !== sl.group : s === 0 || d.slides[s - 1].group !== sl.group, name = [sl.group, sl.label].filter(Boolean).join(' · ');
  const picked = state.picked.deck === d.key && state.picked.set.includes(s);
  const badges = [sl.check ? html`<i class="sh-b chk" title="${sl.check}. Its menu has Mark as Checked">Check</i>` : '', sl.hotkey ? html`<i class="sh-b key">${sl.hotkey}</i>` : '', sl.advance ? html`<i class="sh-b">${sl.advance}s</i>` : '', sl.actions && sl.actions.length ? html`<i class="sh-b">${sl.actions.length} act</i>` : '', sl.transition ? html`<i class="sh-b">${sl.transition.kind}</i>` : ''];
  const colour = sl.bible || sl.vox ? 'var(--c-bible)' : groupColour(sl.group), cued = isCued(d.key, q, s), cls = `${(q >= 0 ? !!state.live && !!state.on && state.live.deck === d.key && state.live.q === q : isLive(d.key, s)) ? 'live' : ''} ${cued ? 'cued' : ''} ${again ? 'again' : ''} ${at && at.out ? 'out' : ''} ${picked ? 'pickd' : ''} ${sl.enabled === false ? 'off' : ''} ${first || !d.song ? '' : 'cont'} ${state.flash === sl.id ? 'sl-new' : ''}`;
  const drag = d.song && !again && !d.key.startsWith('cat-'), a = { 'data-a': again ? `goAt:${d.key},${q}` : `go:${d.key},${s}`, 'data-m': `slide:${d.key},${s}`, draggable: drag ? 'true' : null, 'data-drag': drag ? `slide:${d.key},${s}` : null }, v = DOC.settings.view;
  if (v === 'easy') return html`<button class="sh-easy ${cls}" style="--g:${colour}" ${a}><span class="n mono">${num}</span><i class="dot"></i><span class="w">${slideWords(sl).replace(/\n/g, ' / ')}</span><span class="g">${name}</span><span class="edit" data-a="menu:slide,${d.key},${s}" title="More">${I.more}</span></button>`;
  if (v === 'table') return html`<button class="sh-trow ${cls}" style="--g:${colour}" ${a}><span class="n mono">${num}</span><span class="g"><i class="dot"></i>${name}</span><span class="w">${slideWords(sl).replace(/\n/g, ' / ')}</span><span class="nt">${sl.notes || ''}</span></button>`;
  return html`<button class="slide ${cls}" style="--g:${colour}" ${a}>${thumb(sl, d.ctx)}
    <div class="strip"><span class="n">${num}</span><i class="dot"></i><span class="lbl">${name}</span>${again ? html`<i class="sh-b" title="The same slide, sung again">again</i>` : ''}${badges}${d.song ? html`<span class="edit" data-a="editSlide:${d.key},${s}" title="Edit this slide">${I.pen}</span>` : ''}<span class="edit" data-a="menu:slide,${d.key},${s}" title="More">${I.more}</span></div></button>`;
}
function deckHTML(d) {
  const open = { id: `deck-${d.key}`, 'data-open': d.key === state.openItem ? 1 : 0 }, m = d.item ? { 'data-m': `item:${d.key}` } : null, at = html`<i class="sh-at" id="at-${d.key}"></i>`;
  if (d.kind === 'header') return html`${at}<div class="sh-head cap" ${open} ${m}>${d.title}</div>`;
  if (d.kind === 'missing') return html`${at}<div class="grp-h gone" ${open} ${m}><b>${d.title}</b><span class="pill">Missing</span><span class="sp"></span></div>`;
  if (d.kind === 'media') return html`${at}<div class="grp-h" ${open} ${m}><b>${d.title}</b><span class="pill">${d.media && d.media.video ? 'Video' : 'Picture'}</span><span class="sp"></span></div>
    <div class="grid"><button class="slide ${d.media && state.mediaOn === d.media.id ? 'live' : ''} ${d.media ? '' : 'off'}" ${d.media ? { 'data-a': `media:${d.media.id}` } : null}><div class="thumb"><div class="bg" style="background:${d.media ? d.media.bg : '#111'}"></div>${d.media && d.media.poster ? html`<img class="sl-img" src="${d.media.poster}" alt="" draggable="false">` : ''}${d.media && d.media.video ? html`<span class="vlen">${lenText(d.media.length || 0)}</span>` : ''}</div><div class="strip"><span class="lbl say">Click to show it</span></div></button></div>`;
  if (d.kind === 'mediaPlaylist') return html`${at}<div class="grp-h" ${open} ${m}><b>${d.title}</b><span class="pill">Media playlist</span><span class="sp"></span></div>
    <div class="grid"><button class="slide ${d.mp && state.mediaPl && state.mediaPl.id === d.mp.id ? 'live' : ''}" ${d.mp ? { 'data-a': `playMp:${d.mp.id}` } : null}><div class="thumb sh-stack">${d.mp ? d.mp.items.slice(0, 3).map((id, n) => html`<div class="bg" style="background:${(mediaById(id) || {}).bg};inset:${n * 7}% ${(2 - n) * 7}% ${(2 - n) * 7}% ${n * 7}%"></div>`) : ''}</div><div class="strip"><span class="lbl">${d.mp ? `${d.mp.items.length} items · click to play them round` : 'Gone'}</span></div></button></div>`;
  if (d.kind === 'placeholder') return html`${at}<div class="grp-h" ${open} ${m}><b>${d.title}</b><span class="pill">Placeholder</span><span class="sp"></span></div>
    <div class="grid"><button class="sh-slottile" data-a="fillSlot:${d.key}"><span>${I.plus} Choose a song…</span></button></div>`;
  const s = d.song, a = s && arrOf(s), showArr = s && (a || state.arrOpen[s.id]);
  let chips = '';
  if (showArr) {
    let q = 0; const liveQ = state.live && state.live.deck === d.key && state.on ? state.live.q : -1;
    chips = html`<div class="sh-arr" data-arr="${s.id}"><button class="pill sh-arrname" data-a="menu:arrPick,${s.id}">${keepWidthOf(a ? a.name : 'As written', ['As written', ...s.arrangements.map(x => x.name)], 'capped')} ▾</button>${!a ? html`<span class="sub">Pick or make an arrangement to sing the groups in another order</span>` : [arrRuns(a.groups).map(({ g, start: n, count }) => {
      const len = s.slides.filter(sl => sl.enabled && sl.group === g).length, on = liveQ >= q && liveQ < q + len * count, pass = on && len ? Math.floor((liveQ - q) / len) + 1 : 0; q += len * count;
      return html`<button class="sh-chip ${on ? 'on' : ''}" style="--g:${groupColour(g)}" data-a="arrGo:${d.key},${n}" data-m="arrChip:${s.id},${n}" draggable="true" data-drag="arr:${s.id},${n}" title="Click to go there · drag to move · the arrow sets how many times"><i class="dot"></i>${g}${count > 1 ? html`<b class="sh-x mono">${on ? `${pass}/${count}` : '×' + count}</b>` : ''}<span class="sh-chipmore" data-a="menu:arrChip,${s.id},${n}" title="Times, move or remove">${I.chev}</span></button>`; }), html`<button class="iconbtn" data-a="menu:arrAdd,${s.id}" title="Add a group">${I.plus}</button>`]}</div>`;
  }
  const catHere = d.key.startsWith('cat-');      // a catalog song: to look at and add, not to change
  const tools = catHere ? '' : (!s ? (d.app ? html`<span class="pill">Opens in the app</span>` : d.kind === 'passage' ? html`<span class="pill">Bible</span>${verTool(d)}` : d.kind === 'vox' ? html`<span class="pill">Live captions</span>` : '')
    : html`${d.slot ? html`<span class="pill">${d.slot}</span>` : ''}${s.loop ? html`<span class="pill">Loops</span>` : ''}<span class="sh-tools"><button class="iconbtn" data-a="songInfo:${s.id}" title="Details">${I.info}</button><button class="iconbtn" data-a="songWords:${s.id}" title="Edit Words">${I.words}</button><button class="iconbtn ${showArr ? 'lit' : ''}" data-a="songArr:${s.id}" title="Arrangement">${I.arr}</button>${verTool(d)}<button class="iconbtn ${s.notes ? 'lit' : ''}" data-a="songNotes:${s.id}" title="Notes">${I.notes}</button><button class="iconbtn" data-a="${d.item ? `menu:item,${d.key}` : `menu:song,${s.id}`}" title="More">${I.more}</button></span>`);
  const v = DOC.settings.view, wrap = body => html`<div class="${v === 'grid' ? 'grid' : v === 'easy' ? 'sh-list' : 'sh-tbl'}">${v === 'table' ? html`<div class="sh-thead"><span></span><span>Group</span><span>Words</span><span>Notes</span></div>` : ''}${body}</div>`;
  let body;
  if (a) {       // with an arrangement the slides stand in the order they are sung: a group sung again is shown again, and what is left out waits underneath
    const out = d.slides.map((_, i) => i).filter(i => !d.seq.includes(i));
    body = [wrap(d.seq.map((i, q) => slideTile(d, d.slides[i], i, { q, again: d.seq.indexOf(i) !== q, prev: q ? d.slides[d.seq[q - 1]].group : null }))),
      out.length ? [html`<div class="sh-outh cap">Not in this arrangement · still there to click</div>`, wrap(out.map((i, n) => slideTile(d, d.slides[i], i, { q: -1, out: true, prev: n ? d.slides[out[n - 1]].group : null })))] : ''];
  } else body = wrap(d.slides.map((sl, i) => slideTile(d, sl, i)));
  const askHere = s && state.changedOutside === s.id ? html`<div class="sh-ask"><i class="nk ask">?</i><span>This song was changed outside SoftPresenter. Read it again from its file, or keep SoftPresenter’s version?</span><button class="btn sm primary" data-a="outside:reload">Reload</button><button class="btn sm" data-a="outside:keep">Keep mine</button></div>` : '';
  return html`${at}<div class="grp-h" ${open} ${m}><b>${d.title}</b>${tools}<span class="sp"></span></div>${catHere ? catBar(d) : catLine(s)}${askHere}${chips}${body}`;
}
/* The media section's heading in the dashboard look (?media=1, a proposal, 9 December). Left: which media the strip shows, as
   a chooser key, and beside it ⋯ for managing media playlists (new, rename, follow a folder, delete), so choosing and managing
   are apart. Right: how media goes on screen, as the same row of keys the slides have (Cut, Dissolve, Fade) with the time
   beside it; then Add and Hide, as words. */
const urKeys = () => html`<button class="iconbtn ui-ur" data-a="undo" aria-label="Undo" ${undoStack.length ? { title: `Undo (${keyText('⌘Z')})` } : { disabled: true, title: 'Nothing to undo' }}>${I.undo}</button><button class="iconbtn ui-ur" data-a="redo" aria-label="Redo" ${redoStack.length ? { title: `Redo (${keyText('⇧⌘Z')})` } : { disabled: true, title: 'Nothing to redo' }}>${I.redo}</button>`;
/* ?media=3 (the owner, 9 December: "i would simplify it even more, i dont like how theres two rows of stuff"): one row. The
   slides' own row is gone; its keys sit at the right of the media heading (without the theme-version key: the owner, 11
   December, "whats the point of having theme in the media bin?", "lets remove it"). Left: the chooser (which also holds playing the
   playlist and its housekeeping, under a heading) and Hide, so the row is the same seven keys whatever is chosen. Add is the last tile of the strip. */
const mediaHead3 = mv => html`<div class="media-h mh mh3">
  <button class="mh-key mh-pick" data-a="menu:mediaSrc" title="${mv && mv.follow ? `Follows the folder ${mv.follow}. ` : ''}Choose which media the strip shows" aria-haspopup="menu"><span>${keepWidthOf(mv ? mv.name : 'All Media', ['All Media', ...DOC.mediaPlaylists.map(p => p.name)], 'capped')}</span>${I.chev}</button>
  <button class="mh-key sh-mhide" data-a="mediaHide" title="${mediaHid() ? 'Show the media strip' : 'Hide the media strip'}">${keepWidthOf(mediaHid() ? 'Show' : 'Hide', ['Show', 'Hide'])}</button>
  <span class="sp"></span>${urKeys()}
  <button class="mh-key mh-pick" data-a="menu:transAll" aria-haspopup="menu" title="How slides and media go on screen"><span>Transitions</span>${I.chev}</button>
  <button class="mh-key mh-pick" data-a="menu:slideView" aria-haspopup="menu" title="How the slides are drawn here"><span>View</span>${I.chev}</button></div>`;
const mediaHead = (mv, mt) => state.mediaLook === 3 ? mediaHead3(mv) : html`<div class="media-h mh"><span class="cap">Media</span>
  <button class="mh-key mh-pick" data-a="menu:mediaSrc" title="Choose which media the strip shows" aria-haspopup="menu"><span>${keepWidthOf(mv ? mv.name : 'All Media', ['All Media', ...DOC.mediaPlaylists.map(p => p.name)], 'capped')}</span>${I.chev}</button><button class="iconbtn mh-more" data-a="menu:mediaMng" aria-label="Media playlists: new, rename, delete" title="Media playlists: new, rename, delete">${I.more}</button>
  ${mv ? html`<button class="mh-key" data-a="playMp:${mv.id}">${I.play} Play</button>${mv.follow ? html`<span class="pill">Follows ${mv.follow}</span>` : ''}` : ''}<span class="sp"></span>
${state.mediaLook >= 2 ? '' : html`  <div class="seg mh-seg" role="group" aria-label="How media goes on screen" title="How media goes on screen">${['Cut', 'Dissolve', 'Fade'].map(k => html`<button class="${mt.kind === k ? 'on' : ''}" data-a="mediaKind:${k}">${k}</button>`)}</div><button class="mh-key mh-time" data-a="menu:mediaTime" aria-haspopup="menu" title="How long it takes" ${{ disabled: mt.kind === 'Cut' }}><span>${keepWidthOf(`${mt.kind === 'Cut' ? MEDIA_TIMES[1] : mt.time} s`, MEDIA_TIMES.map(t => `${t} s`))}</span>${I.chev}</button>`}
  <button class="mh-key" data-a="addMedia" title="Add pictures or videos">${I.plus} Add</button><button class="mh-key sh-mhide" data-a="mediaHide" title="${mediaHid() ? 'Show the media strip' : 'Hide the media strip'}">${keepWidthOf(mediaHid() ? 'Show' : 'Hide', ['Show', 'Hide'])}</button></div>`;
/* ?media=2 (the owner, 9 December: "the cut desolve and other buttons faders sliders in that row just adds a lot of things to
   subcontiously track"): what is set once leaves the rows. One key, Transitions, holds how slides and how media go on screen and
   what Next does at a song's end; one key, View, holds how the slides are drawn and how large. Neither key's words change. */
M.transAll = () => { const st = DOC.settings, tr = st.transition, mt = DOC.mediaTransition, other = tr.kind !== 'Cut' && tr.kind !== 'Dissolve'; return [
  { head: 'Slides go on with' }, { t: 'Cut', on: tr.kind === 'Cut', f: () => A.trans(['Cut']) }, { t: 'Dissolve', on: tr.kind === 'Dissolve', f: () => A.trans(['Dissolve']) }, { t: other ? `${tr.kind}, and Others…` : 'Another…', on: other, f: () => A.transSheet() },
  { head: 'Media goes on with' }, ...[['Cut', 0], ['Dissolve', .4], ['Dissolve', 1], ['Fade', 1]].map(([kind, time]) => ({ t: kind === 'Cut' ? 'Cut' : `${kind}, ${time} s`, on: mt.kind === kind && mt.time === time, f: () => mutate(() => { DOC.mediaTransition = { kind, time }; }) })),
  { head: 'At the end of a song, Next' }, { t: 'Goes On to the Next Song', on: st.continuous, f: () => { if (!st.continuous) A.continuous(); } }, { t: 'Stays on the Last Slide', on: !st.continuous, f: () => { if (st.continuous) A.continuous(); } }]; };
M.slideView = () => { const st = DOC.settings, size = n => () => { st.size = n; render(); }; return [
  { head: 'Show the slides as' }, ...[['grid', 'Pictures'], ['easy', 'Words Only'], ['table', 'A Table']].map(([k, t]) => ({ t, on: st.view === k, f: () => A.view([k]) })),
  { head: 'Size' }, ...[['Small', 150], ['Medium', 210], ['Large', 280]].map(([t, n]) => ({ t, on: Math.abs(st.size - n) < 30, f: size(n) }))]; };
const MEDIA_TIMES = [.2, .4, .5, 1, 2];
A.mediaKind = ([kind]) => mutate(() => { const t = DOC.mediaTransition; DOC.mediaTransition = { kind, time: kind === 'Cut' ? 0 : t.time || .4 }; });
M.mediaTime = () => MEDIA_TIMES.map(time => ({ t: `${time} s`, on: DOC.mediaTransition.time === time, f: () => mutate(() => { DOC.mediaTransition = { kind: DOC.mediaTransition.kind, time }; }) }));
M.mediaMng = () => { const mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView), all = M.mediaSrc(), pick = p => all.find(x => x && x.t && x.t.startsWith(p)); return [
  pick('New Media Playlist'), { head: mv ? `“${mv.name}”` : 'Choose a media playlist to change it' },
  mv ? { t: 'Rename', f: () => renameAt('[data-a="menu:mediaSrc"] span', mv.name, v => mutate(() => { mv.name = v; }), 'Rename') } : { t: 'Rename', dim: true, f: () => {} },
  mv ? pick('Follow a Folder') || pick('Stop Following') : { t: 'Follow a Folder…', dim: true, f: () => {} },
  mv ? pick('Delete') : { t: 'Delete', dim: true, f: () => {} }, pick('Add the Sample') && { sep: true }, pick('Add the Sample')]; };
function renderShowCentre() {
  const st = DOC.settings, tr = st.transition, mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView);
  $('media').hidden = false; $('foot').hidden = state.mediaLook === 3;
  $('slides').className = 'slides';
  document.documentElement.style.setProperty('--tile', st.size + 'px');
  const ds = decks();
  put('slides', ds.length ? [ds.map(deckHTML), html`<i class="sh-tail" aria-hidden="true"></i>`] : state.src.type === 'pl'
    ? html`<div class="sh-empty"><b>${playlist().name} is empty</b><span>A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come.</span>
        <div><button class="btn primary" data-a="emptyAdd:song">${I.plus} Add a song</button><button class="btn" data-a="emptyAdd:passage">Add a Bible passage</button><button class="btn" data-a="emptyAdd:header">Add a header</button><button class="btn" data-a="importSheet">Import…</button></div></div>`
    : html`<div class="sh-empty"><b>No song is open</b><span>${librarySongs().length ? 'Pick a song on the left to see its slides.' : 'This library has no songs yet.'}</span><div><button class="btn primary" data-a="newSong">${I.plus} New song</button><button class="btn" data-a="importSheet">Import…</button></div></div>`);
  sizeTail();
  if (state.mediaLook === 3) put('foot', '');
  else if (state.mediaLook === 2) put('foot', html`<button class="mh-key mh-pick" data-a="menu:transAll" aria-haspopup="menu" title="How slides and media go on screen"><span>Transitions</span>${I.chev}</button>
    ${DOC.versions.length ? html`<button class="btn sh-vbtn ${state.version ? 'lit' : ''}" data-a="menu:version" title="Theme version: ${state.version ? `the ${versionName(state.version.id)} version is on` : 'the usual look'}" aria-label="Theme version">${I.theme}<i class="chev">▾</i></button>` : ''}<span class="sp"></span>
    <button class="iconbtn ui-ur" data-a="undo" aria-label="Undo" ${undoStack.length ? { title: `Undo (${keyText('⌘Z')})` } : { disabled: true, title: 'Nothing to undo' }}>${I.undo}</button><button class="iconbtn ui-ur" data-a="redo" aria-label="Redo" ${redoStack.length ? { title: `Redo (${keyText('⇧⌘Z')})` } : { disabled: true, title: 'Nothing to redo' }}>${I.redo}</button>
    <button class="mh-key mh-pick" data-a="menu:slideView" aria-haspopup="menu" title="How the slides are drawn here"><span>View</span>${I.chev}</button>`);
  else put('foot', html`<div class="seg"><button class="${tr.kind === 'Cut' ? 'on' : ''}" data-a="trans:Cut">Cut</button><button class="${tr.kind === 'Dissolve' ? 'on' : ''}" data-a="trans:Dissolve">Dissolve</button>
      <button class="${tr.kind !== 'Cut' && tr.kind !== 'Dissolve' ? 'on' : ''}" data-a="transSheet" title="Every other transition">${keepWidthOf(tr.kind !== 'Cut' && tr.kind !== 'Dissolve' ? tr.kind : 'Advanced', ['Advanced', ...TRANSITIONS.filter(k => k !== 'Cut' && k !== 'Dissolve')], 'sh-trk')} ▾</button></div>
    <i class="sh-div"></i><button class="btn ${st.continuous ? 'onkey' : ''}" data-a="continuous" title="Next at the end of a song goes on to the next song">Continuous</button>
    ${DOC.versions.length ? html`<button class="btn sh-vbtn ${state.version ? 'lit' : ''}" data-a="menu:version" title="Theme version: ${state.version ? `the ${versionName(state.version.id)} version is on` : 'the usual look'}. Choose a version, such as ${DOC.versions[0].name}, for every screen whose theme has it" aria-label="Theme version">${I.theme}<i class="chev">▾</i></button>` : ''}
    <i class="sh-div sh-urdiv"></i><button class="iconbtn ui-ur" data-a="undo" aria-label="Undo" ${undoStack.length ? { title: `Undo (${keyText('⌘Z')})` } : { disabled: true, title: 'Nothing to undo' }}>${I.undo}</button><button class="iconbtn ui-ur" data-a="redo" aria-label="Redo" ${redoStack.length ? { title: `Redo (${keyText('⇧⌘Z')})` } : { disabled: true, title: 'Nothing to redo' }}>${I.redo}</button><span class="sp"></span>
    <div class="seg">${[['grid', I.grid, 'Grid'], ['easy', I.easy, 'Words only'], ['table', I.table, 'Table']].map(([k, ic, t]) => html`<button class="${st.view === k ? 'on' : ''}" data-a="view:${k}" title="${t}">${ic}</button>`)}</div>
    <input type="range" min="130" max="340" value="${st.size}" data-i="size" aria-label="Slide size">`);
  renderMediaStrip();
}
// The media strip under the slides, and under the Bible page (which draws it too, so its Hide and Show work there).
function renderMediaStrip() {
  const st = DOC.settings, tr = st.transition, mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView), ds = decks();
  const list = (mv ? mv.items.map(mediaById).filter(Boolean) : DOC.media).filter(m => !m.deck), mt = DOC.mediaTransition;
  put('media', html`${mediaRowsOn() && !mediaHid() ? html`<div class="media-grip" data-grip="media" title="Drag to give the media more rows, or fewer" aria-label="Drag to give the media more rows, or fewer"></div>` : ''}${state.mediaLook ? mediaHead(mv, mt) : html`<div class="media-h"><span class="cap">Media</span><kbd class="kh">${keyText('⇧⌘M')} then 1–9</kbd><button class="pill" data-a="menu:mediaSrc">${keepWidthOf(mv ? mv.name : 'All Media', ['All Media', ...DOC.mediaPlaylists.map(p => p.name)], 'capped')} ▾</button>
      ${mv ? html`<button class="btn sm" data-a="playMp:${mv.id}">${I.play} Play this playlist</button>${mv.follow ? html`<span class="pill">Follows ${mv.follow}</span>` : ''}` : ''}
      <span class="sp"></span><button class="pill" data-a="menu:mediaTr">${keepWidthOf(mt.kind === 'Cut' ? 'Cut' : `${mt.kind} ${mt.time}s`, M.mediaTr().map(x => x.t))} ▾</button><button class="iconbtn" data-a="addMedia" title="Add pictures or videos">${I.plus}</button><button class="iconbtn sh-mhide ${mediaHid() ? 'up' : ''}" data-a="mediaHide" title="${mediaHid() ? 'Show the media strip' : 'Hide the media strip'}" aria-label="${mediaHid() ? 'Show the media strip' : 'Hide the media strip'}">${I.chev}</button></div>`}
    <div class="bin ${mediaRowsOn() ? 'rows' : ''}" ${{ hidden: !!mediaHid(), style: mediaRowsOn() ? `--rows:${mediaRows()}` : null }}>${brokenFile('bin') ? brokenCard('The media bin couldn’t be read', 'Its file', 'Until SoftPresenter starts again, pictures and videos can’t be added to it, removed or changed.') : list.length ? list.map(m => { const mi = inputOf(m); return html`<button class="clip ${state.mediaOn === m.id ? 'on' : ''} ${state.mediaPick.includes(m.id) ? 'pickd' : ''} ${mi && !mi.live ? 'ndi-off' : ''}" ${mi ? { title: mi.live ? `${mi.plug}: ${mi.from}` : mi.gone ? `${mi.name}: ${mi.gone}. It shows as soon as it is back` : `${mi.from} has no signal now. It shows as soon as it has one` } : null} data-a="media:${m.id}" data-m="media:${m.id}" draggable="true" data-drag="media:${m.id}">
      <div class="pic ${mi && mi.live ? 'ndi-mov ndi-mov' + mi.look % 3 : ''}" style="background:${m.bg}">${mi && mi.live ? html`<i class="ndi-fig"></i>` : ''}${m.poster ? html`<img class="sl-img" src="${m.poster}" alt="" draggable="false">` : ''}${bdIs(m) ? html`<span class="vlen bd-tag" title="The screens show this picture where they would be black">Backdrop</span>` : ''}${m.video ? state.mediaLook ? html`<span class="vlen mh-v" title="A video${(m.end || (m.loop ? 'loop' : '')) === 'loop' ? ' that plays again from its start' : ''}"><svg width="7" height="8" viewBox="0 0 7 8"><path d="M0 0v8l7-4z" fill="currentColor"/></svg>${lenText(m.length || 0)}${(m.end || (m.loop ? 'loop' : '')) === 'loop' ? I.loop : ''}</span>` : html`<span class="vlen">${lenText(m.length || 0)}</span>` : ''}${(m.starts || []).length + (m.ends || []).length ? html`<span class="sh-clipacts" aria-label="Does things when it starts or ends">${(m.starts || []).length + (m.ends || []).length}</span>` : ''}${mi ? html`<span class="vlen ndi-b">${mi.live ? html`<i></i>${mi.plug}${m.mute ? ' · muted' : ''}` : mi.gone ? (mi.kind === 'card' ? 'Not connected' : ndiState() === 'none' ? 'NDI not installed' : 'Not sending') : 'No signal'}</span>` : ''}<span class="sh-clipmore" data-a="menu:media,${m.id}" title="More">${I.more}</span></div><div class="nm" title="${m.name}">${mediaLabel(m)}</div></button>`; }).concat(!mv || state.mediaLook === 3 ? [html`<button class="clip sh-addtile" data-a="addMedia" title="Add pictures or videos from this computer" aria-label="Add pictures or videos"><div class="pic"><svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true"><path d="M9 3v12M3 9h12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg></div><div class="nm">${state.ndiMedia ? 'Add Media' : 'Add'}</div></button>`,
      state.ndiMedia ? html`<button class="clip sh-addtile" data-a="addInput" aria-haspopup="menu" title="Add a live video input: a camera or computer sending over NDI" aria-label="Add a video input"><div class="pic"><svg width="22" height="18" viewBox="0 0 22 18" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="4" width="12" height="10" rx="2.2"/><path d="M14 8.1l5-2.700v7.200l-5-2.700"/></svg></div><div class="nm">Add Video Input</div></button>` : ''] : [])      /* the Add tile, as the app has it: after the last item of All Media, a picture's size; drawn quietly here, a thin plus in an empty frame with Add where a name goes */ : html`<button class="sh-binempty" data-a="addMedia">${I.plus} ${mv ? 'This media playlist is empty. Add pictures or videos' : 'Add pictures or videos to show behind the words'}</button>${!mv && samplesMissing().length ? html`<button class="sh-binempty sh-binsample" data-a="sampleBackgrounds">Or use the sample backgrounds</button>` : ''}`}</div>`);
}
A.trans = ([kind]) => mutate(() => { DOC.settings.transition = { kind, time: kind === 'Cut' ? 0 : .5, dir: 'Left' }; });
A.transSheet = () => { const t = DOC.settings.transition; openSheet({ title: 'Transition for all slides',
  body: html`${field('Kind', html`<select class="sel" id="trKind">${options(TRANSITIONS, t.kind)}</select>`)}${field('Time', html`<input type="range" id="trTime" min="0" max="5" step="0.1" value="${t.time}" style="width:100%">`)}${field('Direction', html`<select class="sel" id="trDir">${options(['Left', 'Right', 'Up', 'Down'], t.dir)}</select>`)}`,
  note: 'A song and a slide can each have their own, from their menus', buttons: [{ t: 'Cancel' }, { t: 'Use it', primary: true, f: () => mutate(() => { DOC.settings.transition = { kind: $('trKind').value, time: +$('trTime').value, dir: $('trDir').value }; }) }] }); };
A.continuous = () => mutate(() => { DOC.settings.continuous = !DOC.settings.continuous; });
A.view = ([v]) => { DOC.settings.view = v; render(); };

/* ───────── media bin ───────── */
A.media = ([id], el, ev) => { if (ev && (ev.metaKey || ev.ctrlKey || ev.shiftKey)) { state.mediaPick.includes(id) ? state.mediaPick.splice(state.mediaPick.indexOf(id), 1) : state.mediaPick.push(id); return render(); } state.mediaPick = [];
  if (state.ann && state.ann.media === id && !state.annOffSlides) return;      // already showing over the slides: nothing changes
  if (state.annLast === id) return playAnnMedia(id);      // what played on the announcements layer plays there again, every time
  showMedia(id); };
A.playMp = ([id]) => playMediaPlaylist(id);
/* Video inputs in the media strip (approved 11 December; built 10 and 11 December). The owner: "we need to make the ui better to be
   albe to add ndi sources and the selecting of it needs to be better than it is rightnow"; "its not only ndi but also input
   video via decklink and other input cards". In the app, Add NDI Source makes an empty item whose source is chosen afterwards
   in the tile's menu. Here an input is any live picture coming in: over the network (NDI), or through a capture card or USB
   device on this computer. Adding and choosing are one step, in one window, and a media item made from one has `input`: its id. */
const CARD_INPUTS = [      /* the sample's capture inputs; the app lists what its cards report */
  { id: 'card:decklink-duo2:1', kind: 'card', name: 'DeckLink 1', from: 'Duo 2 · Input 1', plug: 'SDI', fmt: '1080p59.94', live: true },
  { id: 'card:decklink-duo2:2', kind: 'card', name: 'DeckLink 2', from: 'Duo 2 · Input 2', plug: 'SDI', fmt: '', live: false },
  { id: 'card:usb:1', kind: 'card', name: 'USB Capture', from: 'USB Capture HDMI', plug: 'USB', fmt: '1080p60', live: true }];
const NDI_BG = ['linear-gradient(160deg,#2b3a4a,#11161c 70%)', 'linear-gradient(200deg,#4a3a2b,#1c1611 70%)', 'linear-gradient(140deg,#2b4a3c,#111c17 70%)', 'linear-gradient(170deg,#3d2b4a,#16111c 70%)', 'linear-gradient(150deg,#4a2b33,#1c1114 70%)', 'linear-gradient(190deg,#2b424a,#11181c 70%)'];
const ndiFound = () => ndiState() === 'found' && !state.ndiEmpty ? NDI_SOURCES.filter(n => !n.own && !(state.ndiLost || []).includes(n.id)) : [];
const cardInputs = () => state.noCards ? [] : CARD_INPUTS;
/* every input there is now, in one shape: { id, kind: 'ndi' | 'card', name, from, plug, fmt, live, look } */
const videoInputs = () => [...ndiFound().map(n => ({ id: n.id, kind: 'ndi', name: n.name, from: n.host, plug: 'NDI', fmt: ['1080p59.94', '1080p29.97', '720p60'][NDI_SOURCES.indexOf(n) % 3], live: true })), ...cardInputs()].map(x => ({ ...x, look: inputLook(x.id) }));
const inputLook = id => { const n = [...NDI_SOURCES.map(x => x.id), ...CARD_INPUTS.map(x => x.id)].indexOf(id); return Math.max(0, n) % NDI_BG.length; };
/* a media item's input as it is now; an NDI one that left the network, or a card pulled out, is still named, with gone: why */
const inputOf = m => { if (!m || !m.input) return null; const x = videoInputs().find(v => v.id === m.input); if (x) return x; const nd = !m.input.startsWith('card:'), was = nd ? ndiSource(m.input) : CARD_INPUTS.find(c => c.id === m.input);
  return { id: m.input, kind: nd ? 'ndi' : 'card', name: was ? was.name : m.input, from: was ? was.host || was.from : '', plug: nd ? 'NDI' : was ? was.plug : '', fmt: '', live: false, look: inputLook(m.input), gone: nd ? (ndiState() === 'none' ? 'NDI isn’t installed on this computer' : 'It isn’t sending now') : 'Its card isn’t connected' }; };
const inputUsed = id => DOC.media.some(m => m.input === id);
const addInput = id => { const x = videoInputs().find(v => v.id === id); if (!x) return; const m = { id: newId('m'), name: x.name, input: id, bg: NDI_BG[x.look], scaling: 'Scale to Fill' };
  mutate(() => { DOC.media.push(m); const mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView); if (mv) mv.items.push(m.id); }); const t = document.querySelector(`.clip[data-a="media:${m.id}"]`); if (t) t.scrollIntoView({ block: 'nearest', inline: 'nearest' }); };
const setInput = (m, id) => mutate(() => { const was = inputOf(m), x = videoInputs().find(v => v.id === id); if (!x) return; if (!was || m.name === was.name) m.name = x.name; m.input = id; m.bg = NDI_BG[x.look]; });
/* Two Add tiles (the owner, 10 December: "i do like how instantly we can click on the add and it opens the search finder to
   import video, so im thinking maybe two boxes, one add media other add video input"). Add Media opens the file picker at
   once, as before. Add Video Input opens the window below; a click on an input makes its tile. */
A.addMedia = () => pickFiles('image/*,video/*', addMediaFiles);
/* The window that chooses a video input (the owner: "can we make the ndi select for dropdown better?", "ok i like the popup",
   "can you preview the sources?", "can we polish the popup", "can we make the video input screen popup clenaer? i dont rly
   like how we break up netwrok and capture cards"). One grid of every input there is, four across, however it comes in. A
   card is its live picture (a moving stand-in here; the light stream in the app) with a lamp while it has a picture, its
   name with a lamp beside it as the layer keys have (lit while it has a picture), and one line saying how it comes in and from where ("NDI · STREAM-PC", "SDI · DeckLink Duo 2, Input 1"). An input
   already in the strip has a tick on its picture. One click uses it and closes the window. NDI not being installed is one
   quiet line under the grid, with its key. With id, the same window changes that tile's input. */
const inputSheet = id => { const m = id && mediaById(id), now = inputOf(m), st = ndiState(), all = videoInputs();
  const card = x => { const on = !!m && m.input === x.id, used = !m && inputUsed(x.id); return html`<button class="ndi-card ${on ? 'on' : ''}" data-a="inputPick:${x.id}" title="${m ? `Show ${x.name} in this tile` : `Add ${x.name} to the media strip`}${x.fmt ? ` (${x.fmt})` : ''}${used ? '. It is already in the strip' : ''}">
      <span class="ndi-pic ${x.live ? 'ndi-mov ndi-mov' + x.look % 3 : 'ndi-dark'}" style="background:${x.live ? NDI_BG[x.look] : '#0c0c0c'}">${x.live ? html`<i class="ndi-fig"></i>` : html`<i class="ndi-nosig">No signal</i>`}${on || used ? html`<i class="ndi-tick" title="${on ? 'This tile shows it' : 'Already in the strip'}">${I.check}</i>` : ''}</span>
      <span class="ndi-nm"><i class="lamp ${x.live ? 'run' : ''}" title="${x.live ? 'It has a picture now' : 'No picture now'}"></i><b>${x.name}</b></span><span class="ndi-sub">${x.plug} · ${x.from.replace(' · ', ', ')}</span></button>`; };
  openSheet({ key: 'inputPick', wide: true, cls: 'ndi-sheet', inputFor: id || null, title: m ? `Choose the input for “${m.name}”` : 'Add a video input',
    body: html`${now && now.gone ? html`<div class="ndi-lost"><i class="nk ask">!</i><span><b>${now.name}</b>: ${now.gone.charAt(0).toLowerCase() + now.gone.slice(1)}. The tile shows it again as soon as it is back; or choose another.</span></div>` : ''}
      ${all.length ? html`<div class="ndi-grid">${all.map(card)}</div>` : html`<div class="ndi-empty"><b>${st === 'looking' ? 'Looking for video inputs…' : 'No video inputs yet'}</b><span>A camera or computer sending over NDI, a capture card or a USB capture device shows here as soon as it is there.</span></div>`}
      ${st === 'none' ? html`<div class="ndi-line"><span>NDI isn’t installed, so cameras and computers on the network don’t show here.</span><button class="btn sm" data-a="ndiIn:open">Install NDI…</button></div>` : ''}`,
    note: all.length ? (st === 'looking' ? 'Still looking on the network…' : 'New inputs show here by themselves') : '', buttons: [{ t: 'Cancel' }] }); };
A.addInput = () => inputSheet(null);
A.inputPick = ([id]) => { const m = state.sheet && state.sheet.inputFor && mediaById(state.sheet.inputFor); closeSheet(); if (m) setInput(m, id); else addInput(id); };
// The media strip folds away to its heading and back (it was View › Media Bin in the Mac menu); ⇧⌘M opens it again to number what is in it
// The Bible view keeps its own word on the media strip, and starts with it put away: the page is for reading (the proposal of 11 December).
const bibleOwnStrip = () => state.mode === 'bible' && !!state.bibleNew, mediaHid = () => bibleOwnStrip() ? !state.bible.mediaShown : !!state.mediaHidden;
A.mediaHide = () => { if (bibleOwnStrip()) state.bible.mediaShown = !state.bible.mediaShown; else state.mediaHidden = !state.mediaHidden; render(); };
// Media in rows (the owner, 28 November: "it should stack in rows instead of being one big row, one big row isnt rly optimal to
// find things quickly"). Tiles keep their size and wrap; the section shows a row and a half unless changed (his: "so the media bar
// dosent take up all the space for slides"), up to three and a half, and scrolls up and down for the rest. Its top edge drags to give it more rows or fewer, a row at a time; remembered on this
// computer. ?mediarow=1 shows the one long row as it was.
const MEDIA_ROW_H = 104;      // a tile (72) with its name, and the gap under it; the section shows its rows and half of the next (the owner: "1 and a half")
const mediaRowsOn = () => state.mediaRowsOff !== true;
const mediaRows = () => Math.max(1, Math.min(3, DOC.settings.mediaRows || 1));      // one row and a half unless changed; up to three and a half
document.addEventListener('pointerdown', e => { const g = e.target.closest && e.target.closest('[data-grip="media"]'); if (!g) return; e.preventDefault(); const y0 = e.clientY, r0 = mediaRows(); g.setPointerCapture(e.pointerId); g.classList.add('on');
  const move = ev => { const r = Math.max(1, Math.min(3, r0 + Math.round((y0 - ev.clientY) / MEDIA_ROW_H))); if (r !== mediaRows()) { DOC.settings.mediaRows = r; const b = document.querySelector('.bin.rows'); if (b) b.style.setProperty('--rows', r); } };
  const up = () => { g.removeEventListener('pointermove', move); g.removeEventListener('pointerup', up); g.removeEventListener('pointercancel', up); g.classList.remove('on'); render(); };
  g.addEventListener('pointermove', move); g.addEventListener('pointerup', up); g.addEventListener('pointercancel', up); });
// The sample backgrounds that come with the app (CC0, drawn for it; design-requests/backgrounds): added to the media bin as any
// picture is, and gathered in their own media playlist so they are easy to find and to remove together. One already in the
// bin is not added twice; once all are in, the media playlist itself is how to reach them.
const SAMPLE_BACKGROUNDS = [['Still.jpg', 'still'], ['First Light.jpg', 'first-light'], ['Night Blue.jpg', 'night-blue'], ['Evening Hills.jpg', 'evening-hills'],
  ['Olive.jpg', 'olive'], ['Room Out of Focus.jpg', 'room-out-of-focus'], ['Drifting Light.mp4', 'drifting-light', 16]];
const samplesMissing = () => SAMPLE_BACKGROUNDS.filter(([name]) => !DOC.media.some(m => m.sample === name));
A.sampleBackgrounds = () => {
  const add = samplesMissing(), mp = () => DOC.mediaPlaylists.find(p => p.sample);
  if (!add.length) { if (mp()) { state.mediaView = mp().id; render(); } return; }
  mutate(() => {
    const made = add.map(([name, file, length]) => ({ id: newId('m'), name, sample: name, bg: `url("samples/${file}.jpg") center / cover`, scaling: 'Scale to Fill', ...(length ? { video: true, length, loop: true } : {}) }));
    DOC.media.push(...made);
    if (!mp()) DOC.mediaPlaylists.push({ id: newId('mp'), name: 'Sample Backgrounds', items: [], follow: null, sample: true });
    const p = mp(); p.items.push(...made.map(m => m.id)); state.mediaView = p.id;
  });
};
// A picture's or video's place in the strip: in a media playlist its list of ids, in All Media the bin itself. Moving one
// changes only the order: what is on screen stays on screen, with its ring.
const mediaOrder = () => state.mediaView ? byId(DOC.mediaPlaylists, state.mediaView).items : null;
function mediaMove(id, toId, after) { const L = mediaOrder();
  if (L) { const from = L.indexOf(id); let to = L.indexOf(toId) + (after ? 1 : 0); if (from < 0 || to < 0) return; if (from < to) to--; L.splice(to, 0, L.splice(from, 1)[0]); return; }
  const m = mediaById(id), at = mediaById(toId); if (!m || !at || m === at) return; DOC.media.splice(DOC.media.indexOf(m), 1); DOC.media.splice(DOC.media.indexOf(at) + (after ? 1 : 0), 0, m); }
const mediaShown = () => { const L = mediaOrder(); return (L ? L.map(mediaById).filter(Boolean) : DOC.media).filter(m => !m.deck).map(m => m.id); };
M.media = ([id]) => { const m = mediaById(id), d = decks().find(x => x.key === state.openItem && x.song) || decks().find(x => x.song); return [
  { t: 'Show', f: () => showMedia(id) },
  { t: 'Play on Announcements Layer', f: () => playAnnMedia(id) },
  m.input && { t: 'Change Input…', f: () => inputSheet(m.id) },
  m.input && { t: 'Sound', on: !m.mute, f: () => mutate(() => { m.mute = !m.mute; }) },
  m.input && { t: 'Rename…', f: () => ask('Rename', 'Name', m.name, v => mutate(() => { m.name = v; })) },
  { t: 'Scaling', sub: ['Scale to Fill', 'Scale to Fit', 'Stretch to Fill'].map(s => ({ t: s, on: m.scaling === s, f: () => mutate(() => { m.scaling = s; }) })) },
  !m.video && !m.input && !state.bdOld && { t: bdIs(m) ? 'Stop Using as Backdrop' : 'Use as Backdrop', on: bdIs(m), f: () => bdIs(m) ? A.bdClear() : A.bdSet([m.id]) },
  m.video && { t: 'Loop', on: m.loop, f: () => mutate(() => { m.loop = !m.loop; }) },
  m.video && state.vidLook === 'c' && { t: 'At the End', sub: VID_ENDS.map(([e, name, why]) => ({ t: `${name}: ${why.toLowerCase()}`, on: (m.end || (m.loop ? 'loop' : 'stop')) === e, f: () => mutate(() => { m.end = e; m.loop = e === 'loop'; if (state.mediaOn === m.id) state.video.loop = m.loop; }) })) },
  m.video && state.vidLook === 'c' && state.mediaOn === m.id && { t: `Start Here Every Time (${mmss(state.video.pos)})`, f: () => A.vidMark(['in']) },
  m.video && state.vidLook === 'c' && state.mediaOn === m.id && { t: `End Here Every Time (${mmss(state.video.pos)})`, f: () => A.vidMark(['out']) },
  m.video && state.vidLook === 'c' && (m.in || m.out) && { t: `Play the Whole Video (now ${mmss(m.in || 0)} to ${mmss(m.out || m.length)})`, f: () => mutate(() => { m.in = 0; m.out = 0; }) },
  !(typeof REMOTE_MODE !== 'undefined' && REMOTE_MODE) && { t: `When It Starts and Ends…${(m.starts || []).length + (m.ends || []).length ? ` (${(m.starts || []).length + (m.ends || []).length})` : ''}`, f: () => mediaActsSheet(id) },
  state.src.type === 'pl' && { t: `Add to Playlist “${playlist().name}”`, f: () => addItem({ kind: 'media', media: id }) },
  d && { t: `Add to “${d.song.title}” as a Slide`, f: () => mutate(() => { d.song.slides.push(slide('', '', '', { media: id, label: m.name, objects: [] })); }) },
  { t: 'Media Playlists', sub: DOC.mediaPlaylists.map(p => ({ t: p.name, on: p.items.includes(id), f: () => mutate(() => { p.items.includes(id) ? p.items.splice(p.items.indexOf(id), 1) : p.items.push(id); }) })) },
  // by keyboard or menu, the same move as a drag: one place at a time, greyed at either end
  ...(L => { const i = L.indexOf(id); return [{ sep: true }, { t: mediaRowsOn() ? 'Move Earlier' : 'Move Left', dim: i <= 0, f: () => mutate(() => mediaMove(id, L[i - 1], false)) }, { t: mediaRowsOn() ? 'Move Later' : 'Move Right', dim: i < 0 || i >= L.length - 1, f: () => mutate(() => mediaMove(id, L[i + 1], true)) }]; })(mediaShown()),
  { sep: true }, state.mediaView ? (() => { const mp = byId(DOC.mediaPlaylists, state.mediaView), all = state.mediaPick.includes(id) ? state.mediaPick : [id]; return mp.follow ? { t: `Remove from “${mp.name}”`, dim: true, f: () => refuse('It follows a folder: what is in the folder is in it, by name') } : { t: all.length > 1 ? `Remove ${all.length} Items from “${mp.name}”` : `Remove from “${mp.name}”`, f: () => mutate(() => { mp.items = mp.items.filter(x => !all.includes(x)); state.mediaPick = []; }) }; })() : { t: 'Delete…', f: () => confirmDo(`Delete “${m.name}” from the media bin?`, 'The file stays where it is on the computer. This can’t be undone.', 'Delete', () => mutate(() => { DOC.media.splice(DOC.media.indexOf(m), 1); DOC.mediaPlaylists.forEach(p => { p.items = p.items.filter(x => x !== id); }); if (state.mediaOn === id) state.mediaOn = null; })) }]; };
// When it starts / When it ends (automation slice 1, 26 November): a picture's or video's own lists of steps, run wherever it
// plays (Media or Announcements layer) as the operator puts it live; "ends" is any way it leaves the screen. One sheet, opened
// from the tile's ⋯ menu, two lists in the macro editor's rows, each with Add an Action (the same grouped menu).
function mediaActsSheet(id) { const m = mediaById(id); m.starts = m.starts || []; m.ends = m.ends || [];
  const list = (k, cap, line) => html`<div class="sh-acts"><div class="sh-actsh"><b>${cap}</b><span class="sub">${line}</span></div>
    ${m[k].length ? m[k].map((st, n) => html`<div class="lv-step"><span class="mono sub">${n + 1}</span>${st.do === 'unknown' ? html`<span class="t lv-stept gone lv-stepnew"><span class="lv-steptx"><span>${stepText(st)}</span><span class="lv-stepwhy">${stepWhy(st)}</span></span></span>`
      : html`<button class="t lv-stept ${stepGone(st) ? 'gone' : ''}" data-a="menu:mediaActPick,${id},${k},${n}"><span class="lv-steptx"><span>${stepText(st)}</span>${stepWhy(st) ? html`<span class="lv-stepwhy">${stepWhy(st)}</span>` : ''}</span>${I.chev}</button>`}<button class="iconbtn" data-a="mediaActDel:${id},${k},${n}" aria-label="Remove this step" title="Remove">${I.x}</button></div>`)
      : html`<p class="ui-p sub">Nothing yet.</p>`}
    <button class="btn sm lv-stepadd" data-a="menu:mediaActAdd,${id},${k}">${I.plus} Add an Action</button></div>`;
  openSheet({ title: `“${mediaLabel(m)}”`, wide: true, cls: 'sh-actsheet', body: html`${list('starts', 'When it starts', 'As it goes on screen, on the Media or Announcements layer')}${list('ends', 'When it ends', 'As it leaves the screen: played to its end, cleared, or replaced')}`,
    note: 'A preview or a thumbnail never sets these off', buttons: [{ t: 'Done' }] }); }
M.mediaActAdd = ([id, k]) => [{ head: 'Add an action' }, ...stepMenu(c => { const m = mediaById(id); m[k].push(clone(c)); mutate(() => {}); mediaActsSheet(id); })];
M.mediaActPick = ([id, k, n]) => { const m = mediaById(id); return [{ head: 'Change this step to' }, ...stepMenu(c => { m[k][+n] = clone(c); mutate(() => {}); mediaActsSheet(id); }, m[k][+n])]; };
A.mediaActDel = ([id, k, n]) => { const m = mediaById(id); m[k].splice(+n, 1); mutate(() => {}); mediaActsSheet(id); };
M.mediaSrc = () => { const mv = state.mediaView && byId(DOC.mediaPlaylists, state.mediaView); return [
  { t: 'All Media', on: !mv, f: () => { state.mediaView = null; render(); } }, ...DOC.mediaPlaylists.map(p => ({ t: p.name, on: mv === p, f: () => { state.mediaView = p.id; render(); } })), { sep: true },
  { t: 'New Media Playlist…', f: () => { const p = { id: newId('mp'), name: 'New Media Playlist', items: [], follow: null }; mutate(() => { DOC.mediaPlaylists.push(p); state.mediaView = p.id; }); renameAt('[data-a="menu:mediaSrc"] span', p.name, v => mutate(() => { p.name = v; }), 'Name the media playlist'); } },
  samplesMissing().length && { t: 'Add the Sample Backgrounds', f: () => A.sampleBackgrounds() },
  mv && { t: 'Play This Playlist', f: () => playMediaPlaylist(mv.id) },
  mv && (mv.follow ? { t: 'Stop Following the Folder', f: () => mutate(() => { mv.follow = null; }) } : { t: 'Follow a Folder…', f: () => ask('Follow a folder', 'Folder', 'Announcements export', v => mutate(() => { mv.follow = v; }), { note: 'Pictures and videos put in it join the playlist as they appear' }) }),
  mv && { t: 'Rename…', f: () => ask('Rename', 'Name', mv.name, v => mutate(() => { mv.name = v; })) },
  mv && { t: 'Delete', f: () => mutate(() => { DOC.mediaPlaylists.splice(DOC.mediaPlaylists.indexOf(mv), 1); state.mediaView = null; }) }]; };
/* In the proposal the chooser only chooses (and makes a new one), and a tile's menu is sorted under three headings: putting it
   on screen, using it somewhere, and its own settings; a video's Loop becomes At the End, the same four choices as under the preview. */
{ const src = M.mediaSrc, tile = M.media;
  M.mediaSrc = () => { const all = src().filter(Boolean); if (!state.mediaLook || mediaMngAsk) return all; const cut = all.findIndex(x => x.sep), choose = [...all.slice(0, cut + 1), all.find(x => x.t && x.t.startsWith('New Media Playlist'))]; if (state.mediaLook !== 3) return choose; const mng = M.mediaMng().slice(1), play = all.find(x => x.t && x.t.startsWith('Play This Playlist')); return [...choose, ...(state.mediaView && byId(DOC.mediaPlaylists, state.mediaView) ? [mng[0], play, ...mng.slice(1)] : mng.filter(x => x && x.t && x.t.startsWith('Add the Sample')).flatMap(x => [{ sep: true }, x]))]; };
  M.mediaMng = (f => () => { mediaMngAsk = true; try { return f(); } finally { mediaMngAsk = false; } })(M.mediaMng);
  M.media = a => { const all = tile(a).filter(Boolean); if (!state.mediaLook) return all; const m = mediaById(a[0]), pick = p => all.find(x => x.t && x.t.startsWith(p)), last = all.map(x => !!x.sep).lastIndexOf(true);
    return [{ head: 'Put it on screen' }, pick('Show'), pick('Play on Announcements'), { head: 'Use it in' }, pick('Add to Playlist'), pick('Add to “'), pick('Media Playlists'),
      { head: m.video ? 'This video' : m.input ? 'This video input' : 'This picture' }, pick('Change Input'), pick('Sound'), pick('Rename'), pick('Scaling'), pick('Use as Backdrop') || pick('Stop Using as Backdrop'),
      m.video && { t: 'At the End', sub: VID_ENDS.map(([e, name, why]) => ({ t: `${name}: ${why.toLowerCase()}`, on: (m.end || (m.loop ? 'loop' : 'stop')) === e, f: () => mutate(() => { m.end = e; m.loop = e === 'loop'; if (state.mediaOn === m.id) state.video.loop = m.loop; }) })) },
      pick('When It Starts'), { sep: true }, pick('Move Earlier') || pick('Move Left'), pick('Move Later') || pick('Move Right'), ...all.slice(last)]; }; }
let mediaMngAsk = false;
M.mediaTr = () => [['Cut', 0], ['Dissolve', .4], ['Dissolve', 1], ['Fade', 1]].map(([kind, time]) => ({ t: kind === 'Cut' ? 'Cut' : `${kind} ${time}s`, on: DOC.mediaTransition.kind === kind && DOC.mediaTransition.time === time, f: () => mutate(() => { DOC.mediaTransition = { kind, time }; }) }));

/* ───────── bringing songs in and sending them out (the file part is the app's; this shows what happens) ───────── */
M.importMenu = () => [{ head: 'Import Songs' }, (APPLE ? { t: 'A Library Folder…', f: () => A.importDo(['folder']) } : { t: 'A Library Folder…', sub: [{ t: 'A Folder…', f: () => A.importDo(['folder']) }, { t: 'Files…', f: () => A.importDo(['folder']) }] })      /* Windows' and Linux's pickers choose a folder or files, not both */, { t: 'A Song Bundle…', f: () => A.importDo(['pack']) }, { t: 'Song Files…', f: () => A.importDo(['songs']) }, { t: 'Words from Text…', f: () => A.newSong() },
  { sep: true }, { t: 'Slides…', f: () => A.importSheet() }];
A.importSheet = () => openSheet({ title: 'Import Slides', wide: true,
  body: html`<div class="ui-cards">
    <button class="ui-card" data-a="importDo:pictures"><b>Pictures as slides</b><span>Pictures chosen together become one presentation, a slide each, in the order their names number them</span></button>
    <button class="ui-card" data-a="importPres"><b>A presentation</b><span>A .pptx, .ppsx, .key, .odp, .ppt or .pps file, or a PDF. You choose how it comes in</span></button></div>`,
  note: 'In the app you can also drop files on the window', buttons: [{ t: 'Close' }] });
// A presentation (as the app has it, c46ddff): As Slides (editable, read straight from a .pptx or .ppsx) or As Pictures (the exact
// look, drawn unseen by an app on this computer that can open the file). The last choice for each kind of file is ready on Enter.
const PRES_FILES = '.pptx,.ppsx,.key,.odp,.ppt,.pps,.pdf';
A.importPres = () => pickFiles(PRES_FILES, files => files[0] && presChoice(files[0].name));
function presChoice(name) {
  closeSheet();
  const ext = (name.split('.').pop() || '').toLowerCase();
  if (ext === 'pdf') return presImport(name, 'pictures');      // a PDF is pictures already: no question
  const slides = ext === 'pptx' || ext === 'ppsx', pictures = !state.noDrawApp, kept = (DOC.settings.importAs || {})[ext], last = kept || (slides ? 'slides' : 'pictures');
  if (!slides && !pictures) return openSheet({ title: `Import “${name}”`, body: html`<p class="ui-p">No app on this computer can open .${ext} files to draw them, so “${name}” can’t come in. Saved as .pptx, it could come in as slides.</p>`, buttons: [{ t: 'OK', primary: true }] });
  const pick = slides && pictures ? last : slides ? 'slides' : 'pictures';
  const card = (how, title, line, can, why) => html`<button class="ui-card ui-choice ${pick === how ? 'on' : ''}" data-a="presAs:${how}" ${can ? null : { disabled: true, title: why }}>
    <b>${title}${pick === how && kept === how && slides && pictures ? html`<i class="ui-last cap">Last time</i>` : ''}</b><span>${can ? line : why}</span></button>`;
  state.presFile = { name, ext, pick };
  openSheet({ title: `Import “${name}”`, wide: true, body: html`<div class="ui-cards">
    ${card('slides', 'As Slides', 'Words stay words, ready to edit. Read straight from the file in a moment. Charts and tables come in as pictures', slides, `Only .pptx and .ppsx files can come in as slides`)}
    ${card('pictures', 'As Pictures', 'The exact look, each slide a picture. An app on this computer that can open the file draws it unseen, and is closed again', pictures, `No app on this computer can open .${ext} files to draw them`)}</div>`,
    note: `Enter takes the one ringed. The choice is kept for .${ext} files`, buttons: [{ t: 'Cancel' }] });
}
A.presAs = ([how]) => { const f = state.presFile; if (!f) return; DOC.settings.importAs = { ...(DOC.settings.importAs || {}), [f.ext]: how }; closeSheet(); presImport(f.name, how); };
// The sample: five slides. As Slides, two are named to check (a chart and a table that came in as pictures), one keeps its notes, one
// keeps its words' own sizes and colours (a .pptx's runs become styled words), and one hidden in the file comes in switched off.
// A PDF's deck shows at once and its pages fill in.
function presSlide(p, n) {
  const sl = slide('', `${p}\n${n === 1 ? '• Youth evening, Friday\n• Lunch after the service' : ''}`.trim(), '', { label: '', notes: n === 0 ? 'Welcome everyone; mention the visitors’ card' : '', enabled: n !== 3, check: n === 2 ? 'A chart came in as its picture' : n === 4 ? 'A table came in as its picture' : '' });
  if (n === 1) { const m = sl.objects.find(o => o.role === 'main'); m.spans = [{ from: 0, to: p.length, size: 120, color: '#8fc8ff' }, { from: m.text.indexOf('Friday'), to: m.text.indexOf('Friday') + 6, italic: true, bold: false }]; }      // a heading bigger and coloured, a day in italics
  return sl;
}
function presImport(name, how) {
  const title = name.replace(/\.[^.]+$/, ''), pages = ['Welcome', 'This week', 'Giving', 'Small groups', 'Thank you'];
  let s;
  mutate(() => {
    s = song(title, []);
    s.slides = pages.map((p, n) => how === 'slides'
      ? presSlide(p, n)
      : slide('', '', '', { label: `Page ${n + 1}`, pending: name.toLowerCase().endsWith('.pdf'), objects: [obj('image', `Page ${n + 1}`, { media: DOC.media[n % 3].id, frame: { x: 0, y: 0, w: 1920, h: 1080 } })] }));
    DOC.songs.push(s); state.src = { type: 'lib', id: 'all' }; state.openSong = s.id;
  });
  const checks = s.slides.map((x, n) => x.check ? n + 1 : 0).filter(Boolean);
  const named = checks.length > 8 ? `${checks.slice(0, 8).join(', ')} and ${checks.length - 8} more` : checks.length > 1 ? `${checks.slice(0, -1).join(', ')} and ${checks[checks.length - 1]}` : String(checks[0]);
  const reasons = [...new Set(s.slides.filter(x => x.check).map(x => x.check.toLowerCase()))].join('; ');      // each reason once
  toast(how === 'slides' ? `“${title}” came in as ${s.slides.length} slides.${checks.length ? ` Check slide${checks.length > 1 ? 's' : ''} ${named}: ${reasons}.` : ''}` : `“${title}” came in as ${s.slides.length} picture slides.`);
  if (s.slides.some(x => x.pending)) { let n = 0; const fill = () => { const sl = s.slides[n++]; if (!sl) return; delete sl.pending; render(); setTimeout(fill, 150); }; setTimeout(fill, 150); }
}
A.importDo = ([what]) => {
  closeSheet();
  if (what === 'songs') return pickFiles('.txt,.text,.cho,.chopro,.crd,.pro,text/plain', files => Promise.all(files.map(f => f.text().then(t => importSongText(f.name, t)))).then(addImportedSongs));
  if (what === 'pictures') return pickFiles('image/*', addPictureSlides);
  if (what.startsWith('sample-')) what = what.slice(7);
  mutate(() => {
    if (what === 'slides') {      // the old sample, kept for the checks: a PDF's three pages
      const s = song('Sermon slides.pdf', []); s.slides = [1, 2, 3].map(n => slide('', '', '', { label: `Page ${n}`, objects: [obj('image', `Page ${n}`, { media: DOC.media[(n - 1) % 3].id, frame: { x: 0, y: 0, w: 1920, h: 1080 } })] }));
      DOC.songs.push(s); state.src = { type: 'lib', id: 'all' }; state.openSong = s.id; return toast('3 pages came in as picture slides');
    }
    const made = song(what === 'pack' ? 'Lantern Song' : 'River Song', [['Verse 1', ['Down by the river\nWe sing', '']], ['Chorus', ['Flow on, flow on', '']], ['Verse 2', ['Up on the hill', '']]]);
    made.info.author = 'Anna Writer'; DOC.songs.push(made);
    if (what === 'folder') { DOC.libraries.push({ id: newId('lib'), name: 'Imported library', songs: [made.id] }); state.src = { type: 'lib', id: DOC.libraries[DOC.libraries.length - 1].id }; }
    else state.src = { type: 'lib', id: 'all' };
    state.openSong = made.id;
    toast(what === 'pack' ? '1 song, 1 theme and 2 pictures came in from the pack' : `1 song came in${what === 'songs' ? '' : ', in a library of its own'}`);
  });
};
function exportSheet(name, songIds) {
  openSheet({ title: `Export “${name}”`, body: html`<p class="ui-p">A song pack with ${songIds.length} song${songIds.length === 1 ? '' : 's'}, the themes they set for themselves, and their pictures and videos. Nothing from this computer's paths or user name goes in.</p>
    <label class="ui-check"><input type="checkbox" id="exVideos" checked> Include videos (about 48 MB)</label>`,
    buttons: [{ t: 'Cancel' }, { t: 'Export', primary: true, f: () => toast(`${name}.sppack was made${$('exVideos').checked ? '' : ' without its videos'}`) }] });
}

/* ───────── the backdrop (approved 13 December): set from a picture's menu, or in Settings › Screens ───────── */
const bdPictures = () => DOC.media.filter(m => !m.video && !m.input && !m.deck);
A.bdSet = ([id]) => { const m = mediaById(id), was = DOC.backdrop || {}; if (!m) return; closeSheet();
  mutate(() => { DOC.backdrop = { id: m.id, name: m.name, bg: m.bg, poster: m.poster || '', fit: was.fit || 'fill', keep: was.keep ?? true }; }); toast(`${bareName(m.name)} is the backdrop: the screens show it where they were black`); };
A.bdClear = () => { if (!DOC.backdrop) return; mutate(() => { DOC.backdrop = null; }); toast('No backdrop: the screens are black when nothing is showing'); };
A.bdFit = ([v]) => mutate(() => { DOC.backdrop.fit = v; });
A.bdKeep = () => mutate(() => { DOC.backdrop.keep = !DOC.backdrop.keep; });
A.bdFile = () => pickFiles('image/*', files => { const f = files[0], was = DOC.backdrop || {}; if (!f) return; closeSheet();
  mutate(() => { DOC.backdrop = { id: '', name: f.name, bg: '#000', poster: URL.createObjectURL(f), fit: was.fit || 'fill', keep: was.keep ?? true }; }); });
/* The window lists every picture in SoftPresenter's media (never videos or inputs), all of them to begin with. With many, two
   ways to get to one (the owner, 13 December: "dose it display all iamges in sp or bansed on playlists? and what happens hwen
   theres a lot of media?"): the media playlists as a strip over the tiles, and a box to type part of a name. The tiles
   scroll inside the window, which keeps its size. */
const bdShown = () => { const pl = state.bdPl && byId(DOC.mediaPlaylists, state.bdPl); return bdPictures().filter(m => !pl || pl.items.includes(m.id)); };
const bdTiles = () => { const list = bdShown(); return list.length ? list.map(m => html`<button class="bd-tile ${bdIs(m) ? 'on' : ''}" data-a="bdSet:${m.id}" data-n="${bareName(m.name).toLowerCase()}"><span class="pic" style="${bdStyle(m)}"></span><span class="nm">${bareName(m.name)}</span></button>`) : html`<p class="st-inote">${state.bdPl ? 'No pictures in this media playlist.' : 'No pictures in the media bin yet.'}</p>`; };
A.bdPl = ([id]) => { state.bdPl = id || ''; put('bdTiles', bdTiles()); document.querySelectorAll('.bd-pls button').forEach(x => { const on = (x.dataset.a.split(':')[1] || '') === state.bdPl; x.classList.toggle('on', on); x.setAttribute('aria-checked', on); }); bdFind(($('bdFind') || {}).value || ''); };
function bdFind(v) { const f = v.trim().toLowerCase(); let n = 0; document.querySelectorAll('#bdTiles .bd-tile').forEach(t => { const hit = !f || t.dataset.n.includes(f); t.hidden = !hit; if (hit) n++; }); const none = $('bdNone'); if (none) none.hidden = n > 0 || !document.querySelector('#bdTiles .bd-tile'); }
A.bdChoose = () => { state.bdPl = ''; const pls = DOC.mediaPlaylists.filter(p => p.items.some(id => bdPictures().some(m => m.id === id)));
  openSheet({ key: 'bd', title: 'Choose a Backdrop', wide: true, cls: 'dk-sheet bd-sheet',
  body: html`<p class="bd-lead">One picture that stays up where the screens would be black. Slides, media and props go over it; Clear All comes back to it.</p>
    <div class="bd-bar">${pls.length ? html`<div class="seg np-seg bo-seg bd-pls" role="radiogroup" aria-label="Which media">${[['', 'All Media'], ...pls.map(p => [p.id, p.name])].map(([v, t]) => html`<button class="${v === '' ? 'on' : ''}" role="radio" aria-checked="${v === ''}" data-a="bdPl:${v}">${t}</button>`)}</div>` : ''}<span class="sp"></span><input class="field bd-find" id="bdFind" data-i="bdFind" placeholder="Find a picture" aria-label="Find a picture by name"></div>
    <div class="bd-tiles" id="bdTiles">${bdTiles()}</div><p class="st-inote" id="bdNone" hidden>No picture has that in its name.</p>`,
  note: 'Pictures only', buttons: [{ t: 'From This Computer…', f: () => { A.bdFile(); return false; } }, { t: 'Cancel' }] }); };
function backdropCard() { const b = backdrop(), aud = DOC.screens.filter(s => s.kind === 'Audience' && !s.keyOf), yes = aud.filter(bdShows), no = aud.filter(s => !bdShows(s));
  const where = html`${yes.length ? `Shows on ${yes.map(s => s.name).join(', ')}.` : 'No audience screen shows it.'}${no.length ? ` Not on ${no.map(s => `${s.name} (${s.bgMode === 'clear' ? 'see-through' : 'no media layer'})`).join(', ')}.` : ''} Never on a stage screen.`;
  /* In the dashboard's own parts (the owner, 13 December: "can we make those parts like the new ui? that way were making that
     transition to new ui buttons and desing slowly"): raised keys with small capitals, a joined strip for the choice of one,
     a lamp key for the on/off, small capital captions; no On/Off word key and no flat buttons. */
  const strip = html`<div class="seg np-seg bo-seg" role="radiogroup" aria-label="Size">${[['fill', 'Fill the screen'], ['fit', 'Fit inside it']].map(([v, t]) => html`<button class="${b && b.fit === v ? 'on' : ''}" role="radio" aria-checked="${!!b && b.fit === v}" data-a="bdFit:${v}">${t}</button>`)}</div>`;
  return html`<section class="bd-card bd2"><div class="bd-h"><span class="cap">Backdrop</span><span class="bd-sub">What the audience screens show when nothing is showing</span></div>
    <div class="bd-row"><div class="bd-thumb ${b ? '' : 'none'}" style="${b ? bdStyle(b) : ''}">${b ? '' : html`<span>Black</span>`}</div>
      <div class="bd-info">${b ? html`<b class="bd-name">${bareName(b.name)}</b><span class="bd-where">${where}</span>
          <span class="bd-keys"><button class="bo-key plain" data-a="bdChoose"><b>Change…</b></button><button class="bo-key plain" data-a="bdClear"><b>Remove</b></button></span>`
        : html`<b class="bd-name">No backdrop</b><span class="bd-where">The screens are black when nothing is showing. A backdrop is one picture that stands there instead.</span>
          <span class="bd-keys"><button class="bo-key plain" data-a="bdChoose"><b>Choose a Picture…</b></button></span>`}</div></div>
    ${b ? html`<div class="bd-opts"><span class="cap">Size</span>${strip}<span class="bd-note">${b.fit === 'fit' ? 'All of it, with black at the sides.' : 'No black; the edges may be cut.'}</span>
      <span class="cap">After quitting</span><button class="bo-key ${b.keep ? 'on' : ''}" data-a="bdKeep" aria-pressed="${!!b.keep}"><i class="lamp"></i><b>Always stays up</b></button><span class="bd-note">${b.keep ? 'Still here the next time you open.' : 'Gone the next time you open.'}</span></div>` : ''}</section>`; }

/* ═════════ live.js ═════════ */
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
  const on = anythingOn(), s = state.on, rv = rowVideo(), v = rv ? rv.v : state.video, vm = rv && rv.m, vk = rv ? rv.key : 'video', m = state.mediaOn && mediaById(state.mediaOn), ri = !vm && m && m.input ? { m, x: inputOf(m) } : null;      /* ri: a video input on screen (a camera over NDI, a capture card) */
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
    : vm ? { big: html`<span id="roBig">${mmss(Math.max(0, vidEndAt(vm) - v.pos))}</span>`, l2: `${mmss(vidEndAt(vm) - (vm.in || 0))} long · ${({ stop: 'then stops', clear: 'then clears', loop: 'loops', next: 'then the next item' })[vidEnd(vm, v)]}` }
    : ri ? { big: ri.x.live ? html`<span id="roBig">${mmss(inputSecs())}</span>` : html`--`, l2: ri.x.live ? ri.x.fmt : ri.x.gone || 'Nothing is coming in' }
    : { big: html`--<small>/--</small>`, l2: m.scaling || '' };
  put('pgFoot', html`<div class="readout ${state.ndiMedia ? 'ro-fix' : ''}" ${s ? { 'data-a': 'goLiveSlide', title: 'Go to the slide on screen', role: 'button', tabindex: '0' } : {}}><span class="big">${ro ? ro.big : html`${s ? two(s.n) : '--'}<small>/${s ? two(s.total) : '--'}</small>`}</span>
      <span class="txtline"><span class="l1">${s ? html`<b>${s.group || ''}</b> · ${s.title}` : state.ann && annName() ? html`<b>Announcements</b> · ${annName()}` : state.mediaOn && mediaById(state.mediaOn) ? html`<b>${mp ? mp.name : mediaById(state.mediaOn).video ? 'Video' : mediaById(state.mediaOn).input ? 'Video input' : 'Picture'}</b> · ${mediaLabel(mediaById(state.mediaOn))}` : backdrop() && state.monitor !== 'Stage' ? html`<b>Backdrop</b> · ${bareName(backdrop().name)}` : 'Nothing on screen'}</span><span class="l2">${[s && s.hidden ? 'Words hidden' : '', monScreen() ? 'Looking at ' + monScreen().name : '', s && buildSteps(s.slide).length ? `build ${state.build}/${buildSteps(s.slide).length}` : ''].filter(Boolean).join(' · ')}${state.advanceLeft ? html`${monScreen() || (s && buildSteps(s.slide).length) ? ' · ' : ''}next in <span id="lvAdv">${state.advanceLeft}</span>s` : ''}</span><span class="l3" id="lvNext">${(nx => nx ? `Next: ${nx}` : ro ? ro.l2 : '')(nextWhat())}</span></span></div>
    <div class="pg-ctx">${vm ? html`<div class="lv-vid"><button class="vk big" data-a="${vk}:play" title="${v.playing ? 'Pause' : 'Play'}" aria-label="${v.playing ? 'Pause' : 'Play'}">${v.playing ? I.pause : I.play}</button>${state.vidLook === 'a' ? '' : html`<button class="vk" data-a="${vk}:restart" title="Start over">${I.prev}</button>`}${state.vidLook === 'a' ? '' : html`<button class="vk" data-a="${vk}:fwd" title="Forward 10 seconds">${I.fwd}</button>`}
        <span class="tm" id="vGone" hidden>${mmss(v.pos)}</span><input type="range" id="vSeek" data-i="vseek" min="0" max="${vm.length}" value="${v.pos}" style="--p:${vm.length ? v.pos / vm.length * 100 : 0}%;--in:${vm.length ? (vm.in || 0) / vm.length * 100 : 0}%;--out:${vm.length ? vidEndAt(vm) / vm.length * 100 : 100}%" aria-label="Place in the video"><span class="tm" id="vLeft" ${{ hidden: !!videoCountdown }}>-${mmss(Math.max(0, vidEndAt(vm) - v.pos))}</span>${videoCountdown ? html`<span class="tm" id="mediaCountdown" hidden></span>` : ''}
        ${state.vidLook === 'a' ? '' : html`<button class="vk ${v.loop ? 'act' : ''}" data-a="${vk}:loop" title="Loop">${I.loop}</button>`}${state.vidLook === 'a' ? html`<button class="vk wide vd-snd ${v.mute ? '' : 'act'}" data-a="${vk}:mute" title="The video's sound, on or off"><i class="lamp ${v.mute ? '' : 'run'}"></i>Sound</button>` : html`<button class="vk ${v.mute ? '' : 'act'}" data-a="${vk}:mute" title="Sound">${v.mute ? I.mute : I.sound}</button>`}${mp ? html`<button class="vk wide" data-a="clear:media" title="Stop the media playlist ${mp.name}">Stop</button>` : ''}${state.vidLook === 'a' && state.vidMore !== 2 ? html`<button class="vk wide vd-more ${state.vidOpen ? 'act' : ''}" data-a="vidFold" title="More control of the video" aria-expanded="${!!state.vidOpen}">${state.vidMore === 1 ? 'Controls' : 'More'}<span class="sc-chev">${I.chev}</span></button>` : ''}</div>`
      : ri ? html`<div class="lv-vid in-row"><span class="in-meter ${ri.x.live && !ri.m.mute ? 'on' : ''}" title="${ri.x.live ? (ri.m.mute ? 'Its sound is off' : 'How loud its sound is now') : ''}" aria-hidden="true"><i></i><i></i></span>
          <button class="vk wide vd-snd ${ri.m.mute ? '' : 'act'}" data-a="inMute" title="This input’s sound, on or off"><i class="lamp ${ri.m.mute ? '' : 'run'}"></i>Sound</button></div>`
      : mp ? html`<div class="lv-line"><span>Playing <b>${mp.name}</b> · ${state.mediaPl.n + 1} of ${mp.items.length}</span><button class="vk wide" data-a="clear:media">Stop</button></div>`
      : state.test !== 'off' ? html`<div class="lv-line"><span>Test pattern: <b>${({ bars: 'Colour bars', grid: 'Grid', white: 'White' })[state.test]}</b></span><button class="vk wide" data-a="test:off">Off</button></div>`
      : typeof state.ndiMuted === 'boolean' ? html`<div class="lv-vid"><button class="vk wide vd-snd ${state.ndiMuted ? '' : 'act'}" data-a="video:mute" title="This input’s sound, on or off"><i class="lamp ${state.ndiMuted ? '' : 'run'}"></i>Sound</button>${mp ? html`<button class="vk wide" data-a="clear:media">Stop</button>` : ''}</div>`      /* a network source from the app: its sound key, as a video input's */
      : state.identify ? html`<div class="lv-line"><span>Identifying the screens: <b>the room sees it</b></span><button class="vk wide" data-a="identify" title="Take each screen’s name and colour off it">Stop</button></div>` : ''}
      ${countdown && !videoCountdown ? html`<div class="lv-line" hidden><span>${m.name}</span><span class="tm" id="mediaCountdown"></span></div>` : ''}</div>${rv && state.vidLook === 'a' && state.vidMore === 2 ? html`<button class="vd-handle ${state.vidOpen ? 'open' : ''}" data-a="vidFold" aria-expanded="${!!state.vidOpen}"><i class="lamp ${rv.v.playing ? 'run' : ''}"></i><b>Video</b>${state.mediaPl ? '' : html`<span class="vd-then">${({ stop: 'Then stops', clear: 'Then clears', loop: 'Loops', next: 'Then next' })[vidEnd(rv.m, rv.v)]}</span>`}<span>${state.vidOpen ? 'Hide' : 'Controls'}</span><span class="sc-chev">${I.chev}</span></button>` : ''}${ri && state.vidLook === 'a' ? html`<button class="vd-handle ${state.inOpen ? 'open' : ''}" data-a="inFold" aria-expanded="${!!state.inOpen}"><i class="lamp in-lamp ${ri.x.live ? 'run' : ''}"></i><b>${ri.x.live ? 'Live' : ri.x.gone ? 'Gone' : 'No signal'}</b><span class="vd-then">${ri.x.plug} · ${ri.x.from.replace(' · ', ', ')}</span><span>${state.inOpen ? 'Hide' : 'Stats'}</span><span class="sc-chev">${I.chev}</span></button>` : ''}${!rv && !ri && state.vidLook === 'a' && state.vidMore === 2 ? html`<div class="vd-room"></div>` : ''}${ri && state.vidLook === 'a' && state.inOpen ? inputDeep(ri) : ''}${rv && state.vidLook === 'a' && state.vidOpen ? vidDeep(rv, 'pre') : ''}`);      // Identify can be stopped from anywhere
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
  put('transport', html`<button class="tbtn" data-a="step:-1">${I.prev} Previous</button><button class="tbtn nextbtn" data-a="step:1">Next ${I.next}</button>`);
  put('mobilebar', html`<button class="tbtn" data-a="step:-1">${I.prev} Prev</button><button class="tbtn clr ${on ? '' : 'idle'}" data-a="clear:all">Clear All</button><button class="tbtn nextbtn" data-a="step:1">Next ${I.next}</button>`);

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
    ${big ? html`<div class="vd-row vd-keys"><button class="vk wide" data-a="${key}:restart">Start over</button><button class="vk big wide" data-a="${key}:play">${v.playing ? I.pause : I.play}<span>${v.playing ? 'Pause' : 'Play'}</span></button><button class="vk wide ${v.mute ? '' : 'act'}" data-a="${key}:mute">Sound ${v.mute ? 'off' : 'on'}</button></div>` : ''}
    ${end ? html`<div class="vd-row"><span class="cap">At the end</span><span class="vd-seg">${VID_ENDS.map(([e, name, why]) => html`<button class="vk wide ${end === e ? 'act' : ''}" data-a="vidEnd:${e}" title="${why}">${name}</button>`)}</span></div>` : ''}
    <div class="vd-row vd-keys vd-steps"><span class="cap">Jump</span>${!big && state.vidMore === 2 ? html`<button class="vk wide vd-so" data-a="${key}:restart" title="Back to where the video starts">Start</button>` : ''}<button class="vk wide" data-a="${key}:back10">−10 s</button><button class="vk wide" data-a="${key}:back1">−1 s</button><button class="vk wide" data-a="${key}:fwd1">+1 s</button><button class="vk wide" data-a="${key}:fwd">+10 s</button></div>
    <div class="vd-row">${big || state.vidMore === 2 ? html`<span class="cap">Volume</span>` : html`<button class="vk wide vd-snd ${v.mute ? '' : 'act'}" data-a="${key}:mute" title="The video's sound, on or off"><i class="lamp ${v.mute ? '' : 'run'}"></i>Sound</button>`}<input type="range" class="${v.mute ? 'off' : ''}" data-i="soundLevel" min="0" max="100" value="${lvl}" style="--p:${lvl}%" aria-label="The video's volume"><span class="mono vd-pct" id="soundPct">${lvl}%</span></div>
    <div class="vd-row vd-trim"><span class="vd-pt"><small>Starts at</small><b class="mono">${mmss(m.in || 0)}</b></span><button class="vk wide" data-a="vidMark:in" title="Start the video from where it is now, every time">Start here</button><span class="vd-pt"><small>Ends at</small><b class="mono">${mmss(vidEndAt(m))}</b></span><button class="vk wide" data-a="vidMark:out" title="End the video where it is now, every time">End here</button>${m.in || m.out ? html`<button class="vk wide vd-x" data-a="vidMark:none" title="The whole video again" aria-label="The whole video again">${I.x || '×'}</button>` : ''}</div>
  </div>`; };
/* A video input on screen (the owner, 11 December: "can it display something in the video preview below section? ... for ndi
   or video input i think it be better to have stats display so if needed they can click dropdown and see stats"). The same
   two fixed rows a playing video has: a row with how loud its sound is, as wide as the row allows, and a SOUND key; and a handle that says LIVE with
   the red lamp (the owner: "can we move the live into where the light and input is at? that way we save on space and give
   more room for the audio bars") and opens what the app knows about the feed. Nothing to play, pause or seek: it is live. */
const INPUT_FPS = f => +((f || '').split('p')[1] || 0), INPUT_SIZE = f => ({ 1080: '1920 × 1080', 720: '1280 × 720', 2160: '3840 × 2160' })[(f || '').split('p')[0]] || '';
const inputSecs = () => Math.max(0, Math.floor((Date.now() - (state.inputAt || Date.now())) / 1000));
const inputFrames = x => `${Math.round(inputSecs() * INPUT_FPS(x.fmt)).toLocaleString('en-US')} received · 0 dropped`;
A.inFold = () => { state.inOpen = !state.inOpen; renderRight(); };
A.inMute = () => { const m = state.mediaOn && mediaById(state.mediaOn); if (m) mutate(() => { m.mute = !m.mute; }); };
const inputDeep = ({ m, x }) => { const lvl = DOC.settings.sound.video.level, row = (cap, val, id) => html`<div class="vd-row in-stat"><span class="cap">${cap}</span><b class="mono" ${id ? { id } : null}>${val}</b></div>`;
  return html`<div class="vd vd-pre in-deep">
    ${row('Source', x.kind === 'ndi' ? x.id : `${x.from.replace(' · ', ', ')} (${x.plug})`)}
    ${row('Signal', x.live ? `${INPUT_SIZE(x.fmt)} · ${INPUT_FPS(x.fmt)} a second` : x.gone || 'No signal: nothing is plugged in, or the camera is off')}
    ${x.live ? html`${row('On screen', mmss(inputSecs()), 'inTime')}${row('Pictures', inputFrames(x), 'inFrames')}
      ${x.kind === 'ndi' ? row('Network', '38 ms behind · 92 Mbit a second') : row('Colour', '10-bit 4:2:2')}
      ${row('Sound', '2 channels · 48 kHz')}` : ''}
    <div class="vd-row"><span class="cap">Volume</span><input type="range" class="${m.mute ? 'off' : ''}" data-i="soundLevel" min="0" max="100" value="${lvl}" style="--p:${lvl}%" aria-label="This input’s volume"><span class="mono vd-pct" id="soundPct">${lvl}%</span></div>
  </div>`; };
TAB_VIDEO = () => { const r = rowVideo(); return html`<div class="lv-h"><span class="cap">Video</span></div>${r ? html`<div class="card vd-plate">${vidDeep(r, 'tab')}</div>` : html`<div class="empty">No video is playing.</div>`}`; };

/* ───────── the tabs ───────── */
const TAB = {}; TAB.Video = () => TAB_VIDEO();
const head = (label, action, extra = '') => html`<div class="lv-h"><span class="cap">${label}</span>${extra}<button class="iconbtn" data-a="${action}" title="New">${I.plus}</button></div>`;
const more = (kind, id) => html`<button class="iconbtn lv-more" data-a="menu:${kind},${id}" aria-label="More">${I.more}</button>`;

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
  return html`<div class="card tm-card ${t.run ? 'run' : ''} ${open ? 'open' : ''} ${t.over ? 'over' : ''}" data-a="timerOpen:${t.id}" role="button" tabindex="0" aria-expanded="${open}"><div class="t" title="${timerSays(t)}"><b>${t.name}</b></div>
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
TAB.Messages = () => { const qm = quickMsg(), qOn = !!qm && state.message === qm.id, saved = DOC.messages.filter(m => !m.quick);
  const row = (cap, inner, hint) => html`<label class="tm-row" title="${hint}"><span class="cap">${cap}</span>${inner}</label>`;
  const card = m => { const open = state.msgOpen === m.id, set = k => `messageSet:${m.id},${k}`;
    return html`<div class="card ${state.tabLook ? 'tm-card' : ''} ${state.message === m.id ? 'shown' : ''} ${open ? 'open' : ''}" ${state.tabLook ? { 'data-a': `messageOpen:${m.id}`, role: 'button', tabindex: '0', 'aria-expanded': String(open) } : {}}><div class="t"><b>${m.name}</b><span>${m.text}${m.leaves ? ` · leaves after ${m.leaves}s` : ''} · ${m.look}</span></div>
  <button class="btn" data-a="message:${m.id}">${sw(state.message === m.id, 'Hide', 'Show')}</button>${more('message', m.id)}</div>${open ? html`<div class="tm-fold ${state.msgAnim === m.id ? 'unfold' : ''}">
    ${row('Name', html`<input class="field" data-c="${set('name')}" value="${m.name}">`, 'This message’s name, in the list and in macros.')}
    ${row('Words', html`<input class="field" data-c="${set('text')}" value="${m.text}">`, 'What the screens say. {clock} is the time; {timer:Name} is a timer.')}
    <div class="tm-row" title="How the message is drawn on the screens."><span class="cap">Look</span><button class="field tm-pick" data-a="menu:messageLook,${m.id}" aria-haspopup="menu"><span>${m.look}</span>${I.chev}</button></div>
    <div class="tm-row tm-over" title="Take the message off by itself after some seconds. Off, it stays until you hide it."><span class="tm-what"><b>Leaves by itself</b><small>${m.leaves ? 'After these seconds' : 'Stays until you hide it'}</small></span>${m.leaves ? html`<input class="field mono lv-secs" data-c="${set('leaves')}" value="${m.leaves}" aria-label="Seconds">` : ''}<span class="tm-rock" role="group" aria-label="Leaves by itself"><button class="${m.leaves ? '' : 'on'}" data-a="messageLeaves:${m.id},off" aria-pressed="${!m.leaves}">Off</button><button class="${m.leaves ? 'on' : ''}" data-a="messageLeaves:${m.id},on" aria-pressed="${!!m.leaves}"><i></i>On</button></span></div></div>` : ''}`; };
  if (!state.tabLook) return html`${head('Messages', 'messageEdit')}${saved.map(card)}`;
  // one plate, two places it can go: the screens, or the stage. Each keeps its own message, and both can be up together;
  // the lamp on each of the two keys says which is up.
  const st = state.msgTo === 'stage', on = st ? !!state.stageMsg : qOn, anyStage = stageScreens().length > 0;
  return html`<div class="card lv-smsg ${on ? 'shown' : ''}"><div class="lv-smsg-h"><span class="cap">Message</span><span class="lv-smsg-on">${on ? (st ? 'On stage' : 'On screen') : ''}</span></div>
      ${anyStage ? html`<div class="tm-rock lv-to" role="group" aria-label="Where the message goes"><button class="${st ? '' : 'on'} ${qOn ? 'lit' : ''}" data-a="msgTo:screens" aria-pressed="${!st}"><i></i>Screens</button><button class="${st ? 'on' : ''} ${state.stageMsg ? 'lit' : ''}" data-a="msgTo:stage" aria-pressed="${st}"><i></i>Stage</button></div>` : ''}
      ${st ? html`<input class="field" id="stageMsg" placeholder="A note for the people on stage" value="${state.stageMsg}" data-enter="stageMsg:show">` : html`<input class="field" id="quickMsg" placeholder="Type a message for the screens" value="${qOn ? qm.text : state.quickDraft || ''}" data-enter="messageQuick:show">`}
      <div class="lv-smsg-k"><button class="btn" data-a="${st ? 'stageMsg' : 'messageQuick'}:show">${sw(on, 'Change it', 'Show')}</button><button class="btn" data-a="${st ? 'stageMsg' : 'messageQuick'}:clear" ${{ disabled: !on }}>Take off</button></div></div>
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
  return html`<div class="card ${state.tabLook ? 'tm-card' : ''} ${on ? 'shown' : ''} ${open ? 'open' : ''}" ${state.tabLook ? { 'data-a': `propOpen:${p.id}`, role: 'button', tabindex: '0', 'aria-expanded': String(open) } : {}}><div class="lv-pthumb thumb">${slideHTML({ objects: p.objects }, { raw: true })}</div><div class="t"><b>${p.name}</b><span>${p.clears ? `Clears itself after ${p.clears}s` : 'Stays until taken off'}</span></div>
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
  return html`<div class="lv-macro ${open ? 'open' : ''}" style="--c:${m.color}"><div class="lv-macro-h" ${state.tabLook ? { 'data-a': `macroOpen:${m.id}`, role: 'button', tabindex: '0', 'aria-expanded': String(open) } : {}}><div class="t"><b>${m.name}</b><span>${steps.length} step${steps.length === 1 ? '' : 's'}${m.atStart ? ' · when SoftPresenter opens' : ''}</span></div>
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
A.stageMsg = ([what]) => { state.stageMsg = what === 'show' ? $('stageMsg').value : ''; render(); toast(state.stageMsg ? 'The stage sees the message' : 'Stage message cleared'); };
A.editLayouts = () => editOther('layout', DOC.stageLayouts[0].id);

const audioPl = () => byId(DOC.audio, state.audio.pl) || DOC.audio[0];
// Audio: the player first (what is playing, where in it, the keys, the level), then the list it plays from.
TAB.Audio = () => { const a = state.audio, pl = audioPl(), tr = pl && pl.tracks[a.track], total = pl && pl.tracks.every(t => t.length) ? pl.tracks.reduce((n, t) => n + t.length, 0) : 0;
  const player = html`<div class="lv-audio ${a.playing ? 'playing' : ''}">
      <div class="lv-now"><span class="cap">${a.playing ? 'Playing' : tr ? 'Ready' : 'Nothing to play'}</span><b class="${tr ? 'lv-tname' : ''}">${tr ? tr.name : 'Add a track to this playlist'}</b>${tr && !tr.url && !(typeof REMOTE === 'object' && REMOTE.on) ? html`<span class="sub">A sample track: it runs, but makes no sound</span>` : ''}</div>
      <div class="lv-seek"><span class="tm mono" id="aGone">${mmss(a.pos)}</span><input type="range" id="aSeek" min="0" max="${tr ? tr.length : 0}" value="${a.pos}" data-i="seek" aria-label="Where in the track" ${{ disabled: !tr }} style="--p:${tr && tr.length ? a.pos / tr.length * 100 : 0}%"><span class="tm mono" id="aLeft">${tr ? '−' + mmss(Math.max(0, tr.length - a.pos)) : '0:00'}</span></div>
      <div class="lv-keys"><button class="vk" data-a="audio:prev" title="Previous track">${I.prev}</button><button class="vk wide" data-a="audio:back" title="Back 15 seconds">−15</button><button class="vk big" data-a="audio:play" title="${a.playing ? 'Pause' : 'Play'}" aria-label="${a.playing ? 'Pause' : 'Play'}">${a.playing ? I.pause : I.play}</button>
        <button class="vk wide" data-a="audio:fwd" title="Forward 15 seconds">+15</button><button class="vk" data-a="audio:next" title="Next track">${I.next}</button></div>
      <div class="lv-vol"><button class="iconbtn ${a.muted ? 'lit' : ''}" data-a="audio:mute" title="${a.muted ? 'Sound back on' : 'Mute'}" aria-label="Mute">${a.muted ? I.mute : I.sound}</button><input type="range" min="0" max="100" value="${a.volume}" data-i="volume" aria-label="Volume" style="--p:${a.volume}%"><span class="tm mono" id="aVol">${a.muted ? 'Muted' : a.volume + '%'}</span></div>
      <div class="lv-opts"><button class="btn sm ${a.through ? 'onkey' : ''}" data-a="audio:through" title="When a track ends, go on to the next">Play through</button><button class="btn sm ${a.shuffle ? 'onkey' : ''}" data-a="audio:shuffle" title="Play the tracks in a random order">Shuffle</button><button class="btn sm ${a.loop ? 'onkey' : ''}" data-a="audio:loop" title="Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)">Loop</button></div>
      <div class="lv-opts"><span class="cap">Crossfade</span>${lvPick('crossfade', 'Crossfade', [0, 1, 3, 5, 10].map(n => [n, n ? `${n} s` : 'Off']), a.crossfade)}</div></div>`;
  const list = pl ? html`<div class="lv-h lv-listh"><span class="cap">${pl.tracks.length} track${pl.tracks.length === 1 ? '' : 's'}${total ? html` · ${mmss(total)}` : ''}</span><button class="btn sm" data-a="audio:add">${I.plus} Add tracks</button></div>${
      pl.tracks.length ? pl.tracks.map((t, n) => html`<div class="lv-track ${n === a.track ? 'cur' : ''} ${n === a.track && a.playing ? 'on' : ''}" draggable="true" data-drag="track:${pl.id},${n}" data-m="track:${n}"><button class="lv-tplay" data-a="audio:track,${n}" title="Play this track"><span class="mono n">${n === a.track && a.playing ? I.play : two(n + 1)}</span>${state.audioName === String(n) ? '' : html`<span class="t">${t.name}</span><span class="mono len">${t.length ? mmss(t.length) : ''}</span>`}</button>${state.audioName === String(n) ? html`<input class="field lv-namein lv-trackname" id="audioName" data-c="audioName" value="${t.name}" aria-label="Track name"><span class="mono len lv-renlen">${t.length ? mmss(t.length) : ''}</span>` : ''}${more('track', n)}</div>`)
        : html`<div class="sh-none">No tracks yet. Add music files from this computer.</div>`}` : '';
  // the heading is the name and + only, as on every tab (the owner, 9 December); which playlist plays is chosen in its own row above the tracks
  const which = html`${state.audioName === 'pl' && pl ? html`<input class="field lv-namein" id="audioName" data-c="audioName" value="${pl.name}" aria-label="Playlist name">` : lvPick('audioPl', 'Audio playlist', DOC.audio.map(p => [p.id, p.name]), pl && pl.id)}${pl ? more('audioPl', pl.id) : ''}`;
  return state.tabLook ? html`${head('Audio', 'audioNew')}${player}<div class="lv-h lv-plrow"><span class="cap">Playlist</span>${which}</div>${list}` : html`${head('Audio', 'audioNew', which)}${player}${list}`; };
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

/* ═════════ bible.js ═════════ */
// Bible: look a passage up, read the chapter, tap a verse to show it. Up to four translations on a slide.
'use strict';

VIEWS.bible = { left: renderBibleLeft, centre: renderBibleCentre };
const B = () => state.bible;
const hasText = (book, ch) => !!(BIBLE_DATA.text.kjv[book] && BIBLE_DATA.text.kjv[book][ch]);
const bookByName = n => BOOKS.find(b => b.name === n);
// What language the operator reads the Bible page in: book names, the reference field, the page's verse text, the find list's
// Bible rows. Auto: the language typed, else the last one typed, else the computer's; only languages with a Bible in use.
// It never changes the slides on screen; those follow the translations line.
const LANG_NAMES = { en: 'English', de: 'Deutsch', ru: 'Русский', uk: 'Українська' }, LANG_CODES = { en: 'EN', de: 'DE', ru: 'RU', uk: 'UK' };
const bibleLang = id => (BIBLE_DATA.bibles[id] || {}).lang;
const langsInUse = () => [...new Set(B().rows.filter(x => BIBLE_DATA.text[x.bible]).map(x => bibleLang(x.bible)))];
const bibleIn = lang => (B().rows.find(x => BIBLE_DATA.text[x.bible] && bibleLang(x.bible) === lang) || {}).bible;
const langOfText = t => /[іїєґ]/i.test(t) ? 'uk' : /[а-яё]/i.test(t) ? 'ru' : /[a-z]/i.test(t) ? 'en' : null;
function noteTyped(t) { const l = langOfText(t || ''); if (l) B().typedLang = l; }
function readLang(hint) {
  const use = langsInUse(), set = DOC.settings.bibleLang || 'auto';
  if (set !== 'auto' && use.includes(set)) return set;
  return [langOfText(hint || ''), B().typedLang, (navigator.language || 'en').slice(0, 2)].find(l => l && use.includes(l)) || use[0] || 'en';
}
const bookNameIn = (name, lang) => lang === 'ru' ? BOOK_NAMES_RU[name] || name : name;
const chapterTitle = (r, lang) => `${bookNameIn(r.book, lang)} ${lang === 'ru' && r.book === 'Psalm' ? r.chapter - 1 : r.chapter}`;
M.bibleLang = () => { const use = langsInUse(), set = DOC.settings.bibleLang || 'auto';
  return [{ head: 'Read the Bible page in' }, { t: `Auto · ${LANG_NAMES[readLang()]}`, on: set === 'auto', f: () => A.bibleLangSet(['auto']) },
    ...['en', 'ru', 'uk'].map(l => ({ t: LANG_NAMES[l] + (use.includes(l) ? '' : ' · no Bible in use'), on: set === l, dim: !use.includes(l), f: () => use.includes(l) && A.bibleLangSet([l]) })), { sep: true }, { t: 'The slides on screen keep the translations line', dim: true, f: () => {} }]; };
A.bibleLangSet = ([l]) => { DOC.settings.bibleLang = l; render(); };
A.bibleBooks = ([v]) => { DOC.settings.bibleBooks = v; renderBibleLeft(); };
const allBibles = () => [...Object.entries(BIBLE_DATA.bibles).map(([id, b]) => ({ id, ...b, text: true })), ...B().installed.map(n => ({ id: 'dl-' + n, name: n, short: n.split(' ').map(w => w[0]).join('').slice(0, 4).toUpperCase(), text: false }))];

// "jn 3 16", "John 3:16-18", "Psalm 23", "Пс 22:1-3", "Ів 3:16"
function parseRef(text) {
  const m = /^\s*((?:[1-3]\s*)?\p{L}{2,})\.?\s*(\d+)?(?:\s*[:.,\s]\s*(\d+)(?:\s*[-–]\s*(\d+))?)?\s*$/u.exec(text || '');
  if (!m) return null;
  const typed = m[1].toLowerCase().replace(/\s+/g, ' ');
  let name = BOOK_ALIASES[typed], shift = 0;
  if (name && name.endsWith('*')) { name = name.slice(0, -1); shift = 1; }       // a Russian Psalm number is one less
  if (!name) { const b = BOOKS.find(x => x.name.toLowerCase().startsWith(typed)) || BOOKS.find(x => x.code.toLowerCase() === typed); if (!b) return null; name = b.name; }
  const book = bookByName(name), chapter = m[2] ? +m[2] + shift : (Object.keys(BIBLE_DATA.text.kjv[name] || {})[0] | 0) || 1;
  if (!hasText(name, chapter)) return { missing: true, book: name, chapter };
  const vs = chapterVerses(name, chapter), from = m[3] ? +m[3] : vs[0], to = m[4] ? +m[4] : (m[3] ? from : vs[vs.length - 1]);
  if (!vs.includes(from)) return { missing: true, book: name, chapter };
  return { book: name, chapter, from, to: Math.min(to, vs[vs.length - 1]), code: book.code };
}
const bookHints = text => { const m = /^\s*((?:[1-3]\s*)?\p{L}+)\s*$/u.exec(text || ''); if (!m) return []; const t = m[1].toLowerCase(); return BOOKS.filter(b => b.name.toLowerCase().startsWith(t)).slice(0, 6); };

function lookUp(ref, quiet) {
  const b = B(), same = b.ref.book === ref.book && b.ref.chapter === ref.chapter;
  // the verse on screen stays there, and Space keeps reading on through its chapter, while the new one is looked at
  if (!same && state.live && state.live.deck === 'bible') { state.heldBible = { ...bibleDeck(), key: 'bible-held', ref: { ...b.ref } }; state.live = { ...state.live, deck: 'bible-held' }; }
  b.ref = { book: ref.book, chapter: ref.chapter, from: ref.from, to: ref.to };
  if (!quiet) {      // the passage's first verse is cued, nothing goes on screen, and the keys come back to the window
    const d = bibleDeck(), at = b.opts.per === 'verse' ? Math.max(0, d.slides.findIndex(sl => sl.v === ref.from)) : 0;
    state.mode = 'bible'; setCue('bible', at); if (document.activeElement && document.activeElement !== document.body) document.activeElement.blur();
    render(); const el = document.querySelector('.cued') || document.querySelector('.inrange'); if (el) el.scrollIntoView({ block: 'center' });
  }
}
function noteHistory() {
  const d = bibleDeck(), sl = d.slides[state.live.s], r = B().ref, per = B().opts.per === 'verse';
  const ref = per ? { ...r, from: sl.v, to: sl.v } : { ...r }, title = refTitle(ref);
  B().history = [{ ref, title, at: Date.now() }, ...B().history.filter(h => h.title !== title)].slice(0, 100);
}

/* ───────── left: books, chapters and verses as keys; or the history ───────── */
function renderBibleLeft() {
  const b = B(), r = b.ref, book = bookByName(r.book);
  const tabs = html`<div class="bi-side">${seg([['books', 'Books'], ['history', 'History']], b.side, 'bibleSide')}<button class="btn sm" data-a="bibleLists" title="Put the lists away">Hide</button></div>`;
  if (b.side === 'history') {
    put('left', tabs, html`<div class="sect">${b.history.length ? b.history.map((h, n) => html`<button class="rowbtn" data-a="bibleHist:${n}"><span class="t">${h.title}</span><span class="meta mono">${new Date(h.at).toLocaleTimeString('en-GB').slice(0, 5)}</span></button>`) : html`<div class="sh-none">Passages that were on screen are listed here, newest first.</div>`}
      ${b.history.length ? html`<button class="btn sh-add" data-a="bibleHistClear" style="margin-top:10px">Clear history</button>` : ''}</div>`);
    return;
  }
  const lang = readLang(), ru = lang === 'ru', lists = DOC.settings.bibleBooks === 'lists';
  const pick = html`<span class="sp"></span>${seg(state.bibleNew ? [['keypad', 'Keys'], ['lists', 'Lists']] : [['keypad', I.grid], ['lists', I.list]], lists ? 'lists' : 'keypad', 'bibleBooks')}`;
  if (lists) {       // the app's scrolling lists (bible_page.rs `lists`): book, chapter and verse side by side, each scrolling on its own
    const row = (cls, a, text, on, has = true, title = '') => html`<button class="bkl-row ${cls} ${on ? 'on' : ''} ${has ? 'has' : ''}" data-a="${a}" ${{ title: title || null }}>${String(text)}</button>`;
    const bl = BOOKS.map((x, n) => { const name = ru ? RU_FULL[n] : x.name; return [n === 0 ? html`<span class="bkl-h">Old Testament</span>` : n === 39 ? html`<span class="bkl-h new">New Testament</span>` : '', row('', `bibleBook:${x.code}`, name, x.name === r.book, !!BIBLE_DATA.text.kjv[x.name], name)]; });
    const cl = Array.from({ length: book.chapters }, (_, n) => n + 1).map(c => row('num', `bibleChapter:${c}`, ru && r.book === 'Psalm' ? c - 1 || c : c, c === r.chapter, true, 'Open this chapter.'));
    const vl = chapterVerses(r.book, r.chapter).map(v => row('num', `bibleVerse:${v}`, v, v >= r.from && v <= r.to, true, 'Click to pick. Double-click to put it on screen. Shift-click another for a passage.'));
    put('left', tabs, html`<div class="sect bkl"><div class="sect-h"><span class="cap">Book</span>${pick}</div>
      <div class="bkl-lists"><div class="bkl-col bkl-books">${bl}</div><div class="bkl-nums"><span class="bkl-h">Ch</span><div class="bkl-col">${cl}</div></div><div class="bkl-nums"><span class="bkl-h">Verse</span><div class="bkl-col">${vl}</div></div></div></div>`);
    for (const col of document.querySelectorAll('.bkl-col')) { const on = col.querySelector('.on'); if (on) col.scrollTop = Math.round((on.offsetTop - col.clientHeight / 2 + on.offsetHeight / 2) / 29) * 29; }      // each list opens on its chosen row, a whole row at its top
    return;
  }
  const books = BOOKS.map((x, n) => html`${n === 39 ? html`<i class="gap"></i>` : ''}<button class="bk ${BIBLE_DATA.text.kjv[x.name] ? 'has' : ''} ${x.name === r.book ? 'on' : ''}" data-a="bibleBook:${x.code}" title="${ru ? RU_FULL[n] : x.name}">${ru ? RU_SHORT[n] : x.code[0] + x.code.slice(1).toLowerCase()}</button>`);
  const chapters = Array.from({ length: book.chapters }, (_, n) => n + 1).map(c => html`<button class="bk ${hasText(r.book, c) ? 'has' : ''} ${c === r.chapter ? 'on' : ''}" data-a="bibleChapter:${c}">${ru && r.book === 'Psalm' ? c - 1 || c : c}</button>`);      // numbered in the language read, like the title and the lists, so the lit key and the title agree
  const verses = chapterVerses(r.book, r.chapter).map(v => html`<button class="bk has ${v >= r.from && v <= r.to ? 'on' : ''}" data-a="bibleVerse:${v}">${v}</button>`);
  put('left', tabs, html`<div class="sect"><div class="sect-h"><span class="cap">Book</span>${pick}</div><div class="bookgrid">${books}</div></div>
    <div class="sect"><div class="sect-h"><span class="cap">${bookNameIn(r.book, lang)} · chapter</span></div><div class="chgrid">${chapters}</div></div>
    <div class="sect" style="padding-bottom:14px"><div class="sect-h"><span class="cap" title="Click a verse; Shift-click another to take the passage between them">Verse <span class="bi-tip">· ⇧ for a passage</span></span></div><div class="chgrid">${verses}</div></div>`);
}
A.bibleSide = ([s]) => { B().side = s; renderBibleLeft(); };
A.bibleLists = () => { B().lists = !B().lists; render(); };
A.bibleBook = ([code]) => { const b = BOOKS.find(x => x.code === code), r = parseRef(b.name); return r && !r.missing ? lookUp(r) : refuse(`This sample only has ${BIBLE_SAMPLE}`); };
A.bibleChapter = ([c]) => { const r = parseRef(`${B().ref.book} ${c}`); return r && !r.missing ? lookUp(r) : refuse(`This sample only has ${BIBLE_SAMPLE}`); };
A.bibleVerse = ([v], el, ev) => { const r = B().ref; v = +v; lookUp(ev && ev.shiftKey ? { ...r, from: Math.min(r.from, v), to: Math.max(r.from, v) } : { ...r, from: v, to: v });
  if (ev && ev.detail === 2 && !ev.shiftKey && state.cue && state.cue.deck === 'bible') A.go(['bible', String(state.cue.s)]); };      // the second click of a double-click puts the verse on screen, as in the app
A.bibleHist = ([n]) => lookUp(B().history[+n].ref);
A.bibleHistClear = () => { B().history = []; renderBibleLeft(); };

/* ───────── middle ───────── */
function renderBibleCentre() {
  const b = B(), r = b.ref, rows = b.rows;
  $('media').hidden = false; $('foot').hidden = true; if (state.bibleNew) renderMediaStrip();
  $('slides').className = 'reader';
  const short = id => id === 'none' ? 'None' : (allBibles().find(x => x.id === id) || { short: '?' }).short;
  const table = b.fold ? html`<div class="bi-tr"><span class="cap">Translations</span>${rows.map(x => html`<span class="pill" title="Verse in ${x.verse}, reference in ${x.ref}">${short(x.bible)}</span>`)}<button class="btn sm" data-a="bibleFold">Change</button></div>`
    : html`<div class="bi-rows">${rows.map((x, n) => html`<div class="bi-row"><select class="sel" data-c="bibleRow:${n},bible" aria-label="Bible">${options([...allBibles().map(q => [q.id, q.name + (q.text ? '' : ' (no sample text)')]), ['none', 'None']], x.bible)}</select>
        <span class="cap">Verse in</span><select class="sel" data-c="bibleRow:${n},verse">${options([['verse1', 'Verse 1 box'], ['verse2', 'Verse 2 box']], x.verse)}</select>
        <span class="cap">Reference in</span><select class="sel" data-c="bibleRow:${n},ref">${options([['ref1', 'Reference 1 box'], ['ref2', 'Reference 2 box'], ['none', 'Nowhere']], x.ref)}</select>
        <button class="iconbtn" data-a="bibleRowDel:${n}" title="Take this translation off" ${{ disabled: rows.length === 1 }}>${I.x}</button></div>`)}
      <div class="bi-rowf">${rows.length < 4 ? html`<button class="btn sm" data-a="bibleRowAdd">${I.plus} Another translation</button>` : html`<span class="sub">Four is the most</span>`}<button class="btn sm" data-a="biblesSheet">Manage Bibles…</button><span class="sp"></span><button class="btn sm primary" data-a="bibleFold">Done</button></div></div>`;
  const pl = state.src.type === 'pl' ? playlist() : DOC.playlists[0];
  if (state.bibleNew && b.optsOpen && boInPlace()) { put('slides', bibleNewHead(pl), boPage()); fitAll($('boBody')); if (b.optsOpen === 'layout') blWire($('boBody')); return; }
  if (state.bibleNew) { put('slides', bibleNewHead(pl), html`<div id="bBody"></div>`); return renderBibleBody(); }
  put('slides', html`<div class="reader-h bi-head"><div class="bi-look"><input class="field" id="bRef" data-i="bref" placeholder="John 3:16-18 · Пс 22 · or words to search" value="${refTitle(r, bibleIn(readLang()))}" autocomplete="off" spellcheck="false"><div class="bi-hint" id="bHint" hidden></div></div>
      ${b.lists ? '' : html`<button class="btn" data-a="bibleLists" title="Bring the book, chapter and verse lists back">Books</button>`}<button class="btn sq" data-a="bibleGrow:-1" title="A verse longer at the start">‹</button><button class="btn sq" data-a="bibleGrow:1" title="A verse longer at the end">›</button>
      <span class="sp"></span><span class="bi-add"><button class="btn" data-a="bibleAdd:${pl.id}" title="Add ${refTitle(r)} to “${pl.name}”">${I.plus} Add</button><button class="btn sq" data-a="menu:bibleAdd" title="Add it to another playlist" aria-label="Another playlist">▾</button></span><i class="bi-div"></i>${seg([['page', 'Page'], ['slides', 'Slides']], b.view, 'bibleView')}<button class="btn bi-lang" data-a="menu:bibleLang" title="The language you read this page in: book names, the reference and the verse text. The slides on screen don’t change."><b>Аа</b>${keepWidthOf(DOC.settings.bibleLang && DOC.settings.bibleLang !== 'auto' ? LANG_CODES[readLang()] : 'Auto', ['Auto', ...Object.values(LANG_CODES)])}</button><button class="btn" data-a="bibleOptions">Options</button>
</div>
    ${table}<div id="bBody"></div>`);
  renderBibleBody();
}
function renderBibleBody(search) { drawBibleBody(search); const b = $('bBody'); if (b) fitAll(b);
  // the page and the slides open on the passage: on first sight, and when Page and Slides are switched (it opened at the chapter's top)
  const r = B().ref, key = `${B().view}|${r.book}|${r.chapter}|${r.from}|${state.mode}`; if (b && !search && state.bibleAt !== key) { state.bibleAt = key; requestAnimationFrame(() => { const el = b.querySelector('.cued') || b.querySelector('.inrange'); if (el) el.scrollIntoView({ block: 'center' }); }); } }
function drawBibleBody(search) {
  const b = B(), r = b.ref, d = bibleDeck(), lang = readLang(), avail = b.rows.filter(x => x.bible !== 'none' && BIBLE_DATA.text[x.bible]).sort((x, y) => (bibleLang(y.bible) === lang) - (bibleLang(x.bible) === lang)), first = avail[0], second = avail[1];      // the language read first
  const body = $('bBody'); if (!body) return;
  if (search) {
    const want = search.toLowerCase(), hits = [];
    const seen = new Set();       // every translation on the slide is searched
    for (const row of b.rows.filter(x => BIBLE_DATA.text[x.bible])) { const src = BIBLE_DATA.text[row.bible];
      for (const book in src) for (const ch in src[book]) for (const v in src[book][ch]) { const key = `${book} ${ch}:${v}`; if (hits.length < 30 && !seen.has(key) && src[book][ch][v].toLowerCase().includes(want)) { seen.add(key); hits.push({ book, ch: +ch, v: +v, text: src[book][ch][v] }); } } }
    put(body, html`<h1 class="bi-title">“${search}”<span class="pill">${hits.length} verse${hits.length === 1 ? '' : 's'}</span></h1>`, hits.length ? hits.map(h => html`<div class="bi-hit"><button class="verse" data-a="bibleOpen:${h.book},${h.ch},${h.v},${h.v}"><span class="v">${h.book} ${h.ch}:${h.v}</span><span class="t">${h.text}</span></button><button class="btn sm" data-a="bibleOpen:${h.book},${h.ch},1,999">Whole chapter</button></div>`) : html`<div class="note">No verse in the sample has those words.</div>`);
    return;
  }
  if (!first) { put(body, html`<div class="note">Choose a Bible that has text in this sample.</div>`); return; }
  const per = b.opts.per === 'verse', vs = chapterVerses(r.book, r.chapter);
  const pl = state.src.type === 'pl' ? playlist() : DOC.playlists[0];
  const title = html`<h1 class="bi-title">${per ? chapterTitle(r, lang) : refTitle(r, first.bible)}${state.bibleNew ? bnBibs() : html`<span class="pill">${BIBLE_DATA.bibles[first.bible].short}${second ? ' + ' + BIBLE_DATA.bibles[second.bible].short : ''}</span>`}</h1>`;
  const note = html`<div class="note">Click a verse to put it on screen; Space and the arrows move on through the chapter. This sample holds ${BIBLE_SAMPLE}.</div>`;
  requestAnimationFrame(() => { const h = document.querySelector('.bn-top') || document.querySelector('.bi-head'); if (h) body.style.setProperty('--bi-top', h.offsetHeight + 'px'); });      // the title stays put under the top bar
  if (b.view === 'slides') { put(body, title, html`<div class="grid">${d.slides.map((s, k) => html`<button class="slide ${isLive('bible', k) ? 'live' : ''} ${isCued('bible', k, k) ? 'cued' : ''} ${per && s.v >= r.from && s.v <= r.to ? 'inrange' : ''}" style="--g:var(--c-bible)" data-a="go:bible,${k}">${thumb(s, d.ctx)}<div class="strip"><span class="n">${two(k + 1)}</span><i class="dot"></i><span class="lbl">${s.group}</span></div></button>`)}</div>`, note); return; }
  // where the other Bible numbers this chapter differently (the Psalms, Russian against English), its line starts with its own reference
  const oNum = second && r.book === 'Psalm' && (bibleLang(second.bible) === 'ru') !== (bibleLang(first.bible) === 'ru');
  put(body, title, vs.map((v, k) => { const k2 = per ? k : 0, inr = v >= r.from && v <= r.to;
    return html`<button class="verse ${isLive('bible', k2) && (per || inr) ? 'live' : ''} ${(per ? isCued('bible', k, k) : inr && isCued('bible', 0, 0)) ? 'cued' : ''} ${inr ? 'inrange' : ''}" data-a="${per ? `go:bible,${k}` : inr ? 'go:bible,0' : state.bibleNew ? `bnShow:${v}` : `bibleVerse:${v}`}"><span class="v">${v}</span><span class="t">${bibleText(first.bible, r.book, r.chapter, v)}${second ? html`<i>${oNum ? html`<span class="v-oref">${refTitle({ book: r.book, chapter: r.chapter, from: v, to: v }, second.bible)}</span>` : ''}${bibleText(second.bible, r.book, r.chapter, v)}</i>` : ''}</span></button>`; }), note);
}
A.bibleOpen = ([book, ch, from, to]) => { const vs = chapterVerses(book, +ch); lookUp({ book, chapter: +ch, from: +from, to: Math.min(+to, vs[vs.length - 1]) }); };
A.bibleFold = () => { B().fold = !B().fold; render(); };
A.bibleView = ([v]) => { B().view = v; B().optsOpen = null; render(); };
A.bibleGrow = ([d]) => { const r = B().ref, vs = chapterVerses(r.book, r.chapter); if (+d < 0 && r.from > vs[0]) r.from--; if (+d > 0 && r.to < vs[vs.length - 1]) r.to++; render(); };
C.bibleRow = (v, [n, prop]) => { B().rows[+n][prop] = v; render(); };
A.bibleRowAdd = () => { const used = B().rows.map(r => r.bible), next = ['web', 'bsb', 'kjv', 'syn'].find(x => !used.includes(x)) || 'none'; B().rows.push({ bible: next, verse: 'verse2', ref: 'none' }); render(); };
A.bibleRowDel = ([n]) => { B().rows.splice(+n, 1); render(); };
const samePassage = (a, b) => a.book === b.book && a.chapter === b.chapter && a.from === b.from && a.to === b.to;
A.bibleAdd = ([plId]) => { const p = byId(DOC.playlists, plId), r = { ...B().ref };
  if (p.items.some(it => it.kind === 'passage' && samePassage(it.passage, r))) return refuse(`${refTitle(r)} is already in ${p.name}`);
  mutate(() => { p.items.push({ id: newId('it'), kind: 'passage', passage: r }); }); toast(`${refTitle(r)} added to ${p.name}`); };      // out of sight from the Bible page, so it says so
M.bibleAdd = () => { const front = state.src.type === 'pl' ? playlist() : DOC.playlists[0];
  return [...DOC.playlists.filter(p => p !== front).map(p => ({ t: `Add to “${p.name}”`, f: () => A.bibleAdd([p.id]) })), { sep: true },
    { t: 'New Playlist…', f: () => { const p = { id: newId('pl'), name: 'New Playlist', items: [{ id: newId('it'), kind: 'passage', passage: { ...B().ref } }] }; mutate(() => { DOC.playlists.push(p); state.src = { type: 'pl', id: p.id }; state.mode = 'show'; });
      renameAt('.plbtn > span', p.name, v => mutate(() => { p.name = v; }), 'Name the playlist'); } }]; };      // in front, in the Service view, its name ready to type

// The field follows what is typed a moment after typing stops; nothing goes on screen until a verse is clicked.
let brefTimer;
function typedRef(text) {
  { const pg = document.querySelector('#slides .bo-page');      // typing leaves Slide Options at once, the field and what was typed kept (the owner, 11 December: "so if they need to lockin realquick they can")
    if (pg) { B().optsOpen = null; state.bibleAt = null; const d = document.createElement('div'); d.id = 'bBody'; pg.replaceWith(d); const k = document.querySelector('.bn-moreb'); if (k) { k.classList.remove('onkey'); k.setAttribute('aria-pressed', 'false'); } renderBibleBody(); } }
  clearTimeout(brefTimer); noteTyped(text);
  const hint = $('bHint'), hints = bookHints(text), ref = parseRef(text);
  B().hint = hints;
  hint.hidden = !hints.length || (hints.length === 1 && hints[0].name.toLowerCase() === text.trim().toLowerCase());
  put(hint, hints.map((h, n) => html`<button data-a="bibleHint:${n}">${h.name}${BIBLE_DATA.text.kjv[h.name] ? '' : html` <i>not in this sample</i>`}</button>`));
  brefTimer = setTimeout(() => {
    if (ref && !ref.missing) { lookUp(ref, true); renderBibleLeft(); renderBibleBody(); }
    else if (ref && ref.missing) { const b = $('bBody'); if (b) put(b, html`<div class="note">This sample only has ${BIBLE_SAMPLE}.</div>`); }
    else if (text.trim().length >= 3 && !hints.length) renderBibleBody(text.trim());
  }, 250);
}
A.bibleHint = ([n]) => { const h = B().hint[+n], f = $('bRef'); f.value = h.name + ' '; f.focus(); typedRef(f.value); };

/* ───────── the Bible view, simpler (a proposal for the owner, 26 November: ?demo=biblenew) ─────────
   Everything that decides how a passage shows is in one strip under the reference, always on view, beside the slide as it
   will show: no Options window, no Change. The Bibles are an ordered list, the first on top; Swap trades the first two.
   A choice that can't apply is greyed and says why. One click on a verse always shows it. */
const BN_PLACE = ['On top', 'Below', 'Third', 'Fourth'];
const bnBox = n => ({ verse: n ? 'verse2' : 'verse1', ref: n ? 'ref2' : 'ref1' });
/* Slide Options as one window (the owner, 11 December: "maybe make it a popup? or something easier to navigate and quickly
   do what you need"). It was a menu with three more menus inside it. Now every choice is a key in plain sight, one click
   each, and the slides beside them change as a key is pressed. Nothing to confirm: Done only closes it. */
const BO_REF = [['every', 'Each verse', 'Each slide names its own verses: John 3:16, then John 3:17'], ['passage-every', 'Whole passage', 'Each slide names the whole passage: John 3:16-18'], ['last', 'Last slide', 'Only the last slide names the passage'], ['none', 'None', 'No reference on the slides']];
function boBody(page) { if (B().opts.per !== 'verse') A.boSet(['per', 'verse']);      // a slide is one verse here: the whole passage on one slide is no longer offered (the owner, 11 December)
  const b = B(), o = b.opts, r = b.ref, per = o.per === 'verse', none = o.refAt === 'none', sl = passageSlides(r), ctx = { kind: 'bible', theme: o.theme }, use = langsInUse(), set = DOC.settings.bibleLang || 'auto';
  const key = (on, act, t, hint, off) => html`<button class="bo-key ${on ? 'on' : ''}" data-a="${act}" aria-pressed="${!!on}" ${{ disabled: !!off, title: hint || null }}><i class="lamp"></i><b>${t}</b></button>`;
  // Two kinds of control, drawn apart (the owner, 11 December: a choice and an on/off key "look identical with slightly different
  // functions"). One of several: a joined strip, the chosen part raised, as Page | Slides is. On or off: a key of its own with a lamp.
  const strip = (list, now, act, label) => html`<div class="seg np-seg bo-seg" role="radiogroup" aria-label="${label}">${list.map(([v, t, h, off]) => html`<button class="${now === v ? 'on' : ''}" role="radio" aria-checked="${now === v}" data-a="${act}${v}" ${{ disabled: !!off, title: h || null }}>${t}</button>`)}</div>`;
  return html`<div class="bo-grid"><div class="bo-rows">
      <span class="cap">Reference</span>${strip(BO_REF, o.refAt, 'boSet:refAt,', 'Reference')}
      <span class="cap">Also show</span><div class="bo-keys two">${key(!!o.numbers, 'boFlip:numbers', 'Verse numbers', 'Put each verse’s number before its words')}${key(!!o.name && !none, 'boFlip:name', 'Bible’s name', none ? 'It follows the reference, which isn’t shown' : 'Put the Bible’s short name after the reference: John 3:16 KJV', none)}</div>
      <span class="cap">Theme</span><div class="bo-line"><select class="sel" data-c="boTheme" aria-label="Theme">${options(DOC.themes.map(t => [t.id, t.id === DOC.mainTheme ? `${t.name} (the main theme)` : t.name]), bnTheme().id)}</select><button class="bo-key plain" data-a="bnBoxes:back" title="Which of the theme’s layouts draws the slides, and which Bible goes in each box"><b>Layout…</b></button></div>
      <i class="bo-rule"></i><i class="bo-rule"></i>
      <span class="cap">Read the page in</span>${strip([['auto', 'Auto', `Follows what you type and the Bibles in use: ${LANG_NAMES[readLang()]} now`], ...['en', 'ru', 'uk'].map(l => [l, LANG_CODES[l], use.includes(l) ? LANG_NAMES[l] : `${LANG_NAMES[l]}: no Bible in use`, !use.includes(l)])], set, 'boLang:', 'Read the page in')}
    </div>
    ${page ? html`<div class="bo-all"><span class="cap">${refTitle(r)} · ${sl.length} ${sl.length === 1 ? 'slide' : 'slides'}, as they will show</span><div class="bo-slides">${sl.map(x => thumb(x, ctx))}</div></div>`
      : html`<div class="bo-prev"><span class="cap">${sl.length > 1 ? 'First slide' : 'The slide'}</span>${thumb(sl[0], ctx)}${sl.length > 1 ? html`<span class="cap">Last of ${sl.length}</span>${thumb(sl[sl.length - 1], ctx)}` : ''}<span class="bo-ref">${refTitle(r)}</span></div>`}</div>`; }
const boAgain = () => { bnAgain(); if (state.sheet && $('boBody')) { put('boBody', boBody()); fitAll($('boBody')); } };
/* In place of the popup (the owner, 11 December: "would it be better insted of the popup it would take over the slide/passages
   screen and use that to display and do the editing?"; a popup blocks the verses just the same). Slide Options and Theme and
   Layout draw where the page and the slides are, under the same top line, with every slide of the passage beside the keys.
   ?opts=popup keeps the windows, to compare. */
const boInPlace = () => !!state.bibleNew && !state.boPopup;
A.boClose = () => { B().optsOpen = null; state.bibleAt = null; render(); };
function boPage() { const lay = B().optsOpen === 'layout';
  return html`<div class="bo-page ${lay ? 'bo-lay' : ''}"><div class="bo-ph"><b>${lay ? 'Theme and Layout' : 'Slide Options'}</b><span class="sp"></span>${lay ? html`<button class="bo-key plain" data-a="bnEditTheme" title="Change the boxes themselves: their place, size, font and colour"><b>Edit This Layout…</b></button><button class="bo-key plain bo-done" data-a="bnOptions:open"><b>Back</b></button>`
      : html`<button class="bo-key plain bo-done" data-a="boClose" title="Back to the passage"><b>Done</b></button>`}</div>
    <div id="boBody">${lay ? blBody() : boBody(true)}</div></div>`; }
A.bnOptions = ([open] = []) => { if (boInPlace()) { const b = B(); b.optsOpen = b.optsOpen === 'options' && !open ? null : 'options'; state.bibleAt = null; return render(); }
  openSheet({ key: 'bo', title: 'Slide Options', wide: true, cls: 'dk-sheet bo-sheet', body: html`<div id="boBody">${boBody()}</div>`,
  buttons: [{ t: 'Done', primary: true }] }); };
A.boSet = ([k, v]) => { B().opts[k] = v; boAgain(); };
A.boFlip = ([k]) => { B().opts[k] = !B().opts[k]; boAgain(); };
A.boLang = ([l]) => { DOC.settings.bibleLang = l; render(); if (state.sheet && $('boBody')) put('boBody', boBody()); };
C.boTheme = v => { const o = B().opts; o.theme = v === DOC.mainTheme ? null : v; o.tpl = null; bnPlace(); boAgain(); };
function bibleNewHead(pl) {
  // Two calm lines (the owner, 26 November: no "how it shows", "its honestly a mess up there"). The first is for finding and
  // adding: the reference, a verse more at either end, Page or Slides, Add. The second is how it shows, with no box round it
  // and no captions: the Bibles in their order, one verse or the passage, the reference, verse numbers; the rest is in ⋯.
  const b = B(), r = b.ref, o = b.opts, rows = b.rows, per = o.per === 'verse';
  const refNames = per ? [['every', 'every slide'], ['passage-every', 'whole, each slide'], ['last', 'whole, at the end'], ['none', 'off']] : [['every', 'shown'], ['none', 'off']];
  const refNow = (refNames.find(c => c[0] === o.refAt) || refNames[0])[1];
  const bib = id => allBibles().find(q => q.id === id) || { short: 'None', name: 'None' };
  return html`<div class="bn-top"><div class="reader-h bi-head bn-head"><div class="bi-look"><input class="field" id="bRef" data-i="bref" placeholder="John 3:16-18 · Пс 22 · or words to search" value="${refTitle(r, bibleIn(readLang()))}" autocomplete="off" spellcheck="false"><div class="bi-hint" id="bHint" hidden></div></div>
      ${b.lists ? '' : html`<button class="btn" data-a="bibleLists" title="Bring the book, chapter and verse lists back">Books</button>`}
      ${seg([['page', 'Page'], ['slides', 'Slides']], b.view, 'bibleView')}<span class="sp"></span>
      <button class="btn bn-moreb ${b.optsOpen ? 'onkey' : ''}" data-a="bnOptions" aria-pressed="${!!b.optsOpen}" title="What each slide shows, the reference, verse numbers, the theme and layout, the page’s language, get Bibles">Slide Options</button>
      <button class="btn bn-addb" data-a="bibleAdd:${pl.id}" data-m="bibleAdd" title="Add ${refTitle(r)} to “${pl.name}”, to show again as it looks now. Right-click for another playlist">${I.plus} Add to Playlist</button></div></div>`;
}
// The Bibles on the slides, beside the passage's title (where the page already named them): the first is on top. A click on
// one chooses another or takes it off; ⇄ trades the two; + shows one more.
function bnBibs() { const rows = B().rows, bib = id => allBibles().find(q => q.id === id) || { short: 'None', name: 'None' };
  return html`<span class="bn-bibs">${rows.map((x, n) => html`${n === 1 ? html`<button class="bn-swap" data-a="bnSwap" title="Swap: ${bib(rows[1].bible).short} goes on top" aria-label="Swap the two Bibles">⇄ Swap</button>` : ''}<button class="bn-pick" data-a="menu:bnBible,${n}" title="${BN_PLACE[n]}: ${bib(x.bible).name}. Click to choose another, or take it off" aria-label="The Bible ${BN_PLACE[n].toLowerCase()}"><b>${bib(x.bible).short}</b><i class="chev">▾</i></button>`)}${rows.length < 4 ? html`<button class="bn-swap bn-addbib" data-a="menu:bnAdd" aria-haspopup="menu" title="Show another Bible beside ${rows.length > 1 ? 'these' : 'this one'}, or get more Bibles for this computer" aria-label="Add a Bible">${I.plus} Add Bible</button>` : html`<button class="bn-swap bn-addbib" data-a="biblesSheet" title="Download more Bibles for this computer">Get Bibles…</button>`}</span>`; }
// The reference's menu: where it goes, and whether the Bible's name follows it
M.bnRef = () => { const o = B().opts, per = o.per === 'verse', none = o.refAt === 'none';
  return [{ head: 'The reference' }, ...(per ? [['every', 'On every slide'], ['passage-every', 'The whole passage’s, on every slide'], ['last', 'The whole passage’s, on the last slide'], ['none', 'Not shown']] : [['every', 'Shown'], ['none', 'Not shown']])
      .map(([v, t]) => ({ t, on: o.refAt === v || (!per && v === 'every' && !none), f: () => { o.refAt = v; bnAgain(); } })), { sep: true },
    { t: `With the Bible’s name${none ? ' (the reference isn’t shown)' : ''}`, on: !!o.name && !none, dim: none, f: () => { if (!none) { o.name = !o.name; bnAgain(); } } }]; };
// Everything set once and left alone is in one menu at the end of the line (the owner: the reference, verse numbers, the
// template and its boxes "should be hidden away"): on the slides first, then the template, then the page and the Bibles.
M.bnMore = () => { const o = B().opts;
  return [{ head: 'On the slides' }, { t: 'Each Slide Shows', sub: [['verse', 'One Verse'], ['passage', 'The Whole Passage']].map(([v, t]) => ({ t, on: o.per === v, f: () => A.bnPer([v]) })) }, { t: 'Reference', sub: M.bnRef().filter(x => x && !x.head) }, { t: 'Verse Numbers', on: !!o.numbers, f: () => A.bnToggle(['numbers']) },
    { t: 'Theme and Layout…', f: () => A.bnBoxes() }, { sep: true }, { head: 'This page' }, { t: 'Read It In', sub: M.bibleLang().filter(x => x && x.t) }, { t: 'Get Bibles…', f: () => A.biblesSheet() }]; };
const bnAgain = () => { if (state.live && state.live.deck === 'bible') { state.live = null; state.on = null; } render(); };      // a look changed: what was on screen was the old look
A.bnToggle = ([k]) => { B().opts[k] = !B().opts[k]; bnAgain(); };
A.bnPer = ([v]) => { B().opts.per = v; if (v === 'passage' && !['every', 'none'].includes(B().opts.refAt)) B().opts.refAt = 'every'; bnAgain(); };
C.bnOpt = (v, [k]) => { B().opts[k] = v; bnAgain(); };
// A Bible's menu: every Bible on this computer by its full name; one in use elsewhere trades places with this one
M.bnBible = ([n]) => { const rows = B().rows, me = rows[+n];
  return [{ head: `The Bible ${BN_PLACE[+n].toLowerCase()}` }, ...allBibles().map(q => { const at = rows.findIndex(y => y.bible === q.id);
    return { t: `${q.short} · ${q.name}${at >= 0 && at !== +n ? ` (now ${BN_PLACE[at].toLowerCase()}: they swap)` : ''}`, on: q.id === me.bible, f: () => { if (at >= 0 && at !== +n) rows[at].bible = me.bible; me.bible = q.id; bnAgain(); } }; }),
    { sep: true }, rows.length > 1 && { t: `Take ${(allBibles().find(q => q.id === me.bible) || {}).short || 'It'} Off`, f: () => { rows.splice(+n, 1); bnAgain(); } }, { t: 'Get More Bibles…', f: () => A.biblesSheet() }]; };
A.bnSwap = () => { const r = B().rows; [r[0].bible, r[1].bible] = [r[1].bible, r[0].bible]; bnAgain(); };
/* Add Bible answers both things "add a Bible" can mean (the owner, 11 December: "how would people know that pressing on slide
   options you can add bibles?"): the Bibles on this computer not shown yet, one click to show one, and under them the way to
   get more. Getting Bibles is no longer inside Slide Options. */
M.bnAdd = () => { const rows = B().rows, used = rows.map(r => r.bible), free = allBibles().filter(q => !used.includes(q.id));
  return [{ head: 'Show another Bible' }, ...(free.length ? free.map(q => ({ t: `${q.short} · ${q.name}`, f: () => A.bnAdd([q.id]) })) : [{ t: 'Every Bible on this computer is shown', dim: true, f: () => {} }]),
    { sep: true }, { head: 'More Bibles' }, { t: 'Get More Bibles…', f: () => A.biblesSheet() }]; };
A.bnAdd = ([id]) => { const rows = B().rows; if (rows.length >= 4 || rows.some(r => r.bible === id)) return;
  rows.push({ bible: id, ...bnBox(rows.length) }); bnAgain(); };      // a Bible added shows at once: it has its boxes
// One click on a verse always shows it: in a whole passage, a verse outside it becomes the passage
A.bnShow = ([v]) => { const r = B().ref; lookUp({ ...r, from: +v, to: +v }); go('bible', 0); };
// Theme and Layout (the owner, 26 November: "a popup with the themes, the theme selected for it and linking bible verse and
// passage to objects in the theme and template they selected … simple yet effective"). Three things, left to right, each
// narrowing the next: the theme, its layouts for Bible slides, and the layout drawn with its boxes, each box saying what goes
// in it. Choosing for a box what another box has trades them. A change shows at once; there is nothing to save.
const bnTheme = () => byId(DOC.themes, B().opts.theme) || byId(DOC.themes, DOC.mainTheme);
const bnTpls = th => th.templates.filter(t => !t.version && (t.for === 'bible' || t.for === 'both'));
const bnTpl = () => { const th = bnTheme(), ts = bnTpls(th); return byId(th.templates, B().opts.tpl) || ts[0] || th.templates[0]; };
// Any theme fits (the owner, 26 November): every text box of the layout can take a verse or a reference, whatever it is called;
// the picture is the layout as it is (its colour, its shapes) with the boxes numbered, so small, many or overlapping boxes
// stay readable; the choosing is done in a list beside it, one line per box. A theme with no layout made for Bible slides
// offers its other layouts.
const bnKey = o => o.role || o.id;
const bnBoxesOf = t => t.objects.filter(o => o.kind === 'text').map(o => ({ ...o, role: bnKey(o) }));
const bnArea = o => { const f = o.frame || { w: 1000, h: 200 }; return f.w * f.h; };
const bnParts = () => B().rows.flatMap((r, n) => [{ n, part: 'verse', t: `${(allBibles().find(q => q.id === r.bible) || {}).short} verse` }, { n, part: 'ref', t: `${(allBibles().find(q => q.id === r.bible) || {}).short} reference` }]);
// Each Bible's verse and reference take the layout's boxes: a box named for it if there is one, else verses take the largest
// boxes left and references the smallest
function bnPlace() { const boxes = bnBoxesOf(bnTpl()), free = new Set(boxes.map(o => o.role)), named = k => /^(verse|ref)/.test(String(k));
  B().rows.forEach(r => { for (const part of ['verse', 'ref']) {      // one Bible whole before the next: its verse, then its reference
    const mine = [...free].filter(k => String(k).startsWith(part)), any = [...free].filter(k => !named(k)).map(k => boxes.find(o => o.role === k)).sort((x, y) => (part === 'verse' ? -1 : 1) * (bnArea(x) - bnArea(y))).map(o => o.role);
    const pick = free.has(r[part]) && (String(r[part]).startsWith(part) || !named(r[part])) ? r[part] : mine[0] || any[0] || 'none'; r[part] = pick; free.delete(pick); } }); }
A.bnBoxes = ([back] = []) => { if (back === 'back') state.blBack = true; else if (!state.sheet || state.sheet.key !== 'bnboxes') state.blBack = false;
  const th = bnTheme(), own = bnTpls(th), others = th.templates.filter(t => !t.version && !own.includes(t)), tpl = byId(th.templates, B().opts.tpl) || own[0] || th.templates[0], boxes = bnBoxesOf(tpl), parts = bnParts(), rows = B().rows;
  const at = role => parts.find(p => rows[p.n][p.part] === role), left = parts.filter(p => !boxes.some(x => x.role === rows[p.n][p.part]));
  const pos = x => { const f = x.frame || { x: 0, y: 0, w: 1920, h: 1080 }; return `left:${f.x / 19.2}%;top:${f.y / 10.8}%;width:${f.w / 19.2}%;height:${f.h / 10.8}%`; };
  const mini = t => html`<span class="bl-mini" style="background:${th.bg || '#000'}">${t.objects.map(x => html`<i class="${x.kind === 'text' ? 'tx' : 'sh'}" style="${pos(x)}"></i>`)}</span>`;
  const tplKey = t => html`<button class="bl-item bl-tpl ${t === tpl ? 'on' : ''}" role="radio" aria-checked="${t === tpl ? 'true' : 'false'}" data-a="bnTpl:${t.id}">${mini(t)}<b>${t.name}</b></button>`;
  const bodyOf = () => html`<div class="bl-grid">
    <div class="bl-col bl-pick"><span class="cap">Theme</span><div class="bl-list" role="radiogroup" aria-label="Theme">${DOC.themes.map(t => html`<button class="bl-item ${t === th ? 'on' : ''}" role="radio" aria-checked="${t === th ? 'true' : 'false'}" data-a="bnTheme:${t.id}"><b>${t.name}</b>${t.id === DOC.mainTheme ? html`<span class="ed-tag">Main</span>` : ''}</button>`)}</div>
      <span class="cap bl-c2">Layout</span><div class="bl-list" role="radiogroup" aria-label="Layout">${own.map(tplKey)}${own.length ? '' : html`<p class="bl-none">${th.name} has no layout made for the Bible. Any of its layouts can be used:</p>`}
        ${others.length ? html`${own.length ? html`<span class="bl-sub">Its other layouts</span>` : ''}${others.map(tplKey)}` : ''}</div></div>
    <div class="bl-col"><span class="cap">What goes in each box</span>
      <div class="bl-canvas" style="background:${th.bg || '#000'}">${tpl.objects.map(x => x.kind !== 'text' ? html`<i class="bl-shape" style="${pos(x)};background:${x.fill || '#333'};opacity:${x.opacity == null ? 1 : x.opacity}"></i>` : '')}
        ${boxes.map((x, i) => { const now = at(x.role); return html`<span class="bl-box ${now ? 'has' : ''}" style="${pos(x)}" data-box="${i}"><i class="bl-n">${i + 1}</i><span class="bl-in">${now ? now.t : ''}</span></span>`; })}</div>
      <div class="bl-rows">${boxes.length ? boxes.map((x, i) => { const now = at(x.role); return html`<label class="bl-row" data-box="${i}"><i class="bl-n">${i + 1}</i><b>${x.name}</b><select class="sel" data-c="bnBox:${x.role}" aria-label="What goes in ${x.name}">${options([...parts.map(p => [`${p.n},${p.part}`, p.t]), ['', 'Nothing']], now ? `${now.n},${now.part}` : '')}</select></label>`; }) : html`<p class="bl-none">This layout has no box for words. Choose another, or add one in Edit › Themes.</p>`}</div>
      <p class="bl-say ${left.length ? 'warn' : ''}">${left.length ? `Not on the slide: ${left.map(p => p.t).join(', ')}. This layout has ${boxes.length} ${boxes.length === 1 ? 'box' : 'boxes'} for words.` : boxes.length ? 'Everything has a box.' : ''}</p></div></div>`;
  if (back === 'body') return bodyOf();
  if (boInPlace() && state.mode === 'bible') { B().optsOpen = 'layout'; return render(); }
  openSheet({ key: 'bnboxes', title: 'Theme and Layout', wide: true, cls: 'bl dk-sheet bl2', body: bodyOf(),
    buttons: [{ t: 'Edit This Layout…', f: () => { A.bnEditTheme(); return false; } }, state.blBack ? { t: 'Back', primary: true, f: () => { A.bnOptions(); return false; } } : { t: 'Done', primary: true }] });
  blWire($('sheet')); };
const blBody = () => A.bnBoxes(['body']);
// pointing at a line lights its box, and the other way about
function blWire(sh) { if (sh) sh.querySelectorAll('[data-box]').forEach(e => { const on = v => sh.querySelectorAll(`[data-box="${e.dataset.box}"]`).forEach(x => x.classList.toggle('hot', v)); e.addEventListener('pointerenter', () => on(true)); e.addEventListener('pointerleave', () => on(false)); e.addEventListener('focusin', () => on(true)); e.addEventListener('focusout', () => on(false)); }); }
A.bnTheme = ([id]) => { const o = B().opts; o.theme = id === DOC.mainTheme ? null : id; o.tpl = null; bnPlace(); bnAgain(); A.bnBoxes(); };
A.bnTpl = ([id]) => { B().opts.tpl = id; bnPlace(); bnAgain(); A.bnBoxes(); };
A.bnEditTheme = () => { if (state.sheet) closeSheet(); toast(`${bnTheme().name} › ${bnTpl().name} opens in Edit › Themes`); };
// A box takes a Bible's verse or reference; what the box had goes where that came from (or off the slide)
C.bnBox = (v, [role]) => { const rows = B().rows, was = bnParts().find(p => rows[p.n][p.part] === role);
  if (v) { const [n, part] = v.split(','), old = rows[+n][part]; rows[+n][part] = role; if (was && !(was.n === +n && was.part === part)) rows[was.n][was.part] = bnBoxesOf(bnTpl()).some(x => x.role === old) ? old : 'none'; }
  else if (was) rows[was.n][was.part] = 'none';
  bnAgain(); A.bnBoxes(); };

/* ───────── Bibles, as two panes (proposal, 26 November: the owner, "make the get bibles list better") ─────────
   Languages on the left, yours first, each with how many Bibles it has; that language's Bibles on the right in short rows:
   its short name, its name, its terms, and one key that is Install, a bar while it downloads, then a tick with Remove.
   What is on this computer is the first entry. Typing in the search looks through every language at once. */
const BB_LANG = { en: 'English', ru: 'Русский', uk: 'Українська', de: 'Deutsch', fr: 'Français', es: 'Español', pt: 'Português', el: 'Ἑλληνική', he: 'עברית' };
const bbShort = n => n.split(/[\s(]+/).filter(w => /^[\p{L}\d]/u.test(w)).map(w => /^\d+$/.test(w) ? '' : w[0]).join('').slice(0, 4).toUpperCase();
// every Bible there is: built in, installed, or to download, each with its language
const bbAll = () => [...Object.values(BIBLE_DATA.bibles).map(b => ({ name: b.name, short: b.short, lang: BB_LANG[b.lang] || b.lang, built: true })),
  ...BIBLES_TO_DOWNLOAD.flatMap(([lang, list]) => list.map(n => ({ name: n, short: bbShort(n), lang, here: B().installed.includes(n) })))];
const bbLangs = () => { const all = bbAll(), names = [...new Set(all.map(b => b.lang))], mine = yourLanguages().map(c => BB_LANG[c]).filter(l => names.includes(l));
  return { mine, rest: names.filter(l => !mine.includes(l)).sort((a, b) => a.localeCompare(b)), count: l => all.filter(b => b.lang === l).length }; };
const bbState = () => state.bb || (state.bb = { at: null, q: '', busy: {} });
function bbRow(b) { const s = bbState(), pct = s.busy[b.name];
  return html`<div class="bb-row ${b.built || b.here ? 'here' : ''}"><span class="bb-short mono">${b.short}</span><span class="bb-name"><b>${b.name}</b><span>${b.built ? 'Comes with SoftPresenter' : 'Public domain'}</span></span>
    ${b.built ? html`<span class="bb-state">${I.check} Built in</span>` : pct != null ? html`<span class="bb-bar" role="progressbar" aria-valuenow="${pct}" aria-label="Downloading ${b.name}"><i style="width:${pct}%"></i></span>`
      : b.here ? html`<span class="bb-state">${I.check} Installed</span><button class="btn sm quiet bb-key" data-a="bbRemove:${encodeURIComponent(b.name)}">Remove</button>` : html`<button class="btn sm bb-key" data-a="bbInstall:${encodeURIComponent(b.name)}">Install</button>`}</div>`; }
function bbBody() { const s = bbState(), L = bbLangs(), all = bbAll(), q = s.q.trim().toLowerCase();
  if (s.at == null) s.at = L.mine.find(l => all.some(b => b.lang === l && !b.built && !b.here)) || 'here';
  const item = (id, label, n) => html`<button class="bb-lang ${!q && s.at === id ? 'on' : ''}" data-a="bbAt:${encodeURIComponent(id)}"><b>${label}</b><span class="mono">${n}</span></button>`;
  const here = all.filter(b => b.built || b.here), shown = q ? all.filter(b => (b.name + ' ' + b.short + ' ' + b.lang).toLowerCase().includes(q)) : s.at === 'here' ? here : all.filter(b => b.lang === s.at);
  const groups = q || s.at === 'here' ? [...new Set(shown.map(b => b.lang))].map(l => [l, shown.filter(b => b.lang === l)]) : [[null, shown]];
  return html`<div class="bb-grid"><nav class="bb-side" aria-label="Languages">${item('here', 'On this computer', here.length)}
      <span class="cap">Your languages</span>${L.mine.map(l => item(l, l, L.count(l)))}
      <span class="cap">Other languages</span>${L.rest.map(l => item(l, l, L.count(l)))}</nav>
    <div class="bb-list"><div class="bb-h"><b>${q ? `“${s.q.trim()}”` : s.at === 'here' ? 'On this computer' : s.at}</b><span class="cap">${shown.length} ${shown.length === 1 ? 'Bible' : 'Bibles'}${q ? ' in every language' : ''}</span></div>
      ${shown.length ? groups.map(([l, bs]) => html`${l ? html`<span class="cap bb-gl">${l}</span>` : ''}${bs.map(bbRow)}`) : html`<p class="ui-note">No Bible has that name. A Bible of your own installs from a file.</p>`}</div></div>`; }
const bbDraw = () => { const e = $('bbBody'); if (e) put(e, bbBody()); };
A.bbOpen = () => { const s = bbState(); s.q = '';
  openSheet({ key: 'bibles2', title: 'Bibles', wide: true, cls: 'bb', body: html`<div class="bb-top"><input class="field" placeholder="Search every language" data-i="bbFind" aria-label="Search Bibles"><button class="btn" data-a="bibleFromFile" title="Zefania, OSIS, Beblia, USFM, USX or SoftProjector’s .spb, zipped too">Install from File…</button></div><div id="bbBody">${bbBody()}</div>`,
    note: 'Every Bible here is free to share. A Bible file of your own can also be dropped on this window.', buttons: [{ t: 'Done', primary: true }] }); };
A.bbAt = ([id]) => { const s = bbState(); s.at = decodeURIComponent(id); s.q = ''; const f = document.querySelector('[data-i="bbFind"]'); if (f) f.value = ''; bbDraw(); };
A.bbInstall = ([n]) => { n = decodeURIComponent(n); const s = bbState(); s.busy[n] = 8; bbDraw();
  const t = setInterval(() => { s.busy[n] += 23; if (s.busy[n] >= 100) { clearInterval(t); delete s.busy[n]; B().installed.push(n); } bbDraw(); }, 160); };
A.bbRemove = ([n]) => { n = decodeURIComponent(n); B().installed = B().installed.filter(x => x !== n); B().rows.forEach(r => { if (r.bible === 'dl-' + n) r.bible = 'none'; }); bbDraw(); };

/* ───────── options, with a preview of the first and last slides ───────── */
A.bibleOptions = () => {
  const o = B().opts, r = B().ref, sl = passageSlides(r), ctx = { kind: 'bible', theme: o.theme };
  openSheet({ title: 'Bible slides', wide: true, body: html`<div class="bi-opts"><div>
      ${field('Each slide shows', html`<select class="sel" data-c="bibleOpt:per">${options([['verse', 'One verse'], ['passage', 'The whole passage']], o.per)}</select>`)}
      ${field('The reference goes', html`<select class="sel" data-c="bibleOpt:refAt">${options([['every', 'On every slide'], ['passage-every', 'The whole passage, on every slide'], ['last', 'The whole passage, on the last slide'], ['none', 'Nowhere']], o.refAt)}</select>`)}
      ${field('Theme', html`<select class="sel" data-c="bibleOpt:theme">${options([['', 'The main theme'], ...DOC.themes.map(t => [t.id, t.name])], o.theme || '')}</select>`)}
      <label class="ui-check"><input type="checkbox" data-c="bibleOpt:numbers" ${{ checked: !!o.numbers }}> Verse numbers</label>
      <label class="ui-check"><input type="checkbox" data-c="bibleOpt:name" ${{ checked: !!o.name }}> The translation's name</label>
      <button class="btn" data-a="biblesSheet" style="margin-top:12px">Manage Bibles…</button></div>
    <div class="bi-prev"><span class="cap">First slide</span>${thumb(sl[0], ctx)}<span class="cap">Last slide</span>${thumb(sl[sl.length - 1], ctx)}</div></div>`, buttons: [{ t: 'Done', primary: true }] });
};
C.bibleOpt = (v, [k], el) => { B().opts[k] = el.type === 'checkbox' ? el.checked : (v || (k === 'theme' ? null : v)); if (state.live && state.live.deck === 'bible') { state.live = null; state.on = null; } render(); A.bibleOptions(); };

/* ───────── the Bibles on this computer, and those that can be downloaded ───────── */
A.biblesSheet = () => {
  if (state.bibleNew) return A.bbOpen();
  const inst = B().installed;
  openSheet({ title: 'Bibles', wide: true, body: html`<input class="field" placeholder="Search" data-i="biblesFilter" style="margin-bottom:12px"><div id="biblesList">${biblesList('')}</div>`, note: 'Each is public domain or free to share; its terms are shown before it is installed. A Bible of your own installs from a file: Zefania, OSIS, Beblia, USFM, USX or SoftProjector’s .spb, zipped too.', buttons: [{ t: 'Install from File…', f: () => { A.bibleFromFile(); return false; } }, { t: 'Done', primary: true }] });
  state.sheet.inst = inst;
};
const BIBLE_LANG_CODE = { English: 'en', Deutsch: 'de', Français: 'fr', Español: 'es', Português: 'pt', Українська: 'uk', Ἑλληνική: 'el', עברית: 'he' };
// Whose languages, in order: the church's, if set; the app's own (or this computer's first); the computer's other languages
const yourLanguages = () => { const st = DOC.settings, sys = (navigator.languages || [navigator.language || 'en']).map(l => l.slice(0, 2));
  return [...new Set([...(st.langs || []), st.uiLang && st.uiLang !== 'auto' ? st.uiLang : sys[0], ...sys])]; };
function biblesList(f) {
  const hit = n => !f || n.toLowerCase().includes(f.toLowerCase()), inst = B().installed;
  return html`<span class="cap">Installed</span>${Object.values(BIBLE_DATA.bibles).filter(b => hit(b.name)).map(b => html`<div class="ui-row"><span class="t">${b.name}</span><span class="pill">Built in</span></div>`)}
    ${inst.filter(hit).map(n => html`<div class="ui-row"><span class="t">${n}</span><button class="btn sm" data-a="bibleRemove:${encodeURIComponent(n)}">Remove</button></div>`)}
    ${(() => { const group = ([lang, list]) => { const rows = list.filter(n => hit(n) && !inst.includes(n)); return rows.length ? [html`<span class="cap" style="margin-top:12px;display:block">${lang}</span>`, rows.map(n => html`<div class="ui-row"><span class="t">${n}</span><span class="sub">Public domain</span><button class="btn sm" data-a="bibleInstall:${encodeURIComponent(n)}">Install</button></div>`)] : ''; };
      // The person's languages first (the app, 304d8cf; the owner: "based on the languages that the user has selected to use, have
      // those bibles for download show up first"), in their order; the headings show only while one of theirs is listed
      const mine = yourLanguages(), code = ([lang]) => BIBLE_LANG_CODE[lang], listed = g => g[1].some(n => hit(n) && !inst.includes(n));
      const yours = mine.map(c => BIBLES_TO_DOWNLOAD.find(g => code(g) === c)).filter(g => g && listed(g)), rest = BIBLES_TO_DOWNLOAD.filter(g => !yours.includes(g));
      return yours.length ? [html`<div class="bi-yours"><b>Your languages</b></div>`, yours.map(group), rest.some(listed) ? html`<div class="bi-yours"><b>Other languages</b></div>` : '', rest.map(group)] : BIBLES_TO_DOWNLOAD.map(group); })()}`;
}
A.bibleInstall = ([n], el) => { n = decodeURIComponent(n); el.textContent = 'Downloading…'; el.disabled = true; setTimeout(() => { B().installed.push(n); if ($('biblesList')) put('biblesList', biblesList('')); toast(`${n} is installed`); }, 600); };
A.bibleRemove = ([n]) => { n = decodeURIComponent(n); B().installed = B().installed.filter(x => x !== n); B().rows.forEach(r => { if (r.bible === 'dl-' + n) r.bible = 'none'; }); put('biblesList', biblesList('')); render(); };

// A Bible from a file (as the app has it, 35b68c1): pick the file, then check its names; installing the same Bible again
// replaces the earlier copy.
A.bibleFromFile = () => { const inp = document.createElement('input'); inp.type = 'file'; inp.multiple = true; inp.accept = '.xml,.osis,.zef,.usfm,.sfm,.usx,.zip'; inp.onchange = () => bibleFiles([...inp.files].map(f => f.name)); inp.click(); };
// several files: each is read ("Reading <file>…"), then their sheets come one after another, the title saying how many wait
let bibleQueue = [];
function bibleFiles(names) { if (!names.length) return; bibleQueue = names.slice(1); toast(`Reading ${names[0]}…`); bibleFileSheet(names[0]); }
const bibleNext = () => { if (bibleQueue.length) { const n = bibleQueue.shift(); toast(`Reading ${n}…`); bibleFileSheet(n); return true; } return false; };
function bibleFileSheet(file) {
  const base = file.replace(/\.(xml|osis|zef|usfm|sfm|usx|zip)$/i, '').replace(/[_-]+/g, ' ').trim(), short = base.split(/\s+/).map(w => w[0] || '').join('').toUpperCase().slice(0, 4);
  const lang = /укр|ukr|ogienko|огієнк/i.test(base) ? 'uk' : /[а-яё]|rus|synod/i.test(base) ? 'ru' : 'en';
  openSheet({ title: `Install a Bible${bibleQueue.length ? ` · ${bibleQueue.length} more waiting` : ''}`, body: html`<p class="ui-p">From “${file}”. Check its names: the short name shows on slides and in the find list.</p>
    <label class="ui-f"><span>Name</span><input class="field" id="bfName" value="${base}"></label><label class="ui-f"><span>Short name</span><input class="field" id="bfShort" value="${short}"></label>
    <label class="ui-f"><span>Language</span><select class="sel" id="bfLang">${options([['en', 'English'], ['de', 'Deutsch'], ['ru', 'Русский'], ['uk', 'Українська'], ['other', 'Another language']], lang)}</select></label>`,
    buttons: [{ t: 'Cancel', f: () => { if (!bibleNext()) A.biblesSheet(); return false; } }, { t: 'Install', primary: true, f: () => { const n = $('bfName').value.trim(); if (!n) { refuse('A Bible needs a name'); return false; }
      const inst = B().installed, again = inst.includes(n); if (!again) inst.push(n); toast(again ? `Replaced your earlier ${n}; the earlier copy is in the Trash` : `Installed ${n}`); if (!bibleNext()) A.biblesSheet(); return false; } }] });
}

/* ═════════ edit.js ═════════ */
// The editor, the app's way: a slide is objects; pick one, then move, resize or restyle it.
// The same editor works on a song's slide, a theme's template, a prop and a stage layout.
'use strict';

VIEWS.edit = { left: renderEditLeft, centre: renderEditCentre };
VIEWS.themes = { left: renderThemesLeft, centre: renderEditCentre };

/* ───────── what is being edited ───────── */
function edTarget() {
  if (state.mode === 'themes') {
    const th = byId(DOC.themes, state.themeSel.theme) || DOC.themes[0], ver = state.themeSel.ver || null, tpl = byId(th.templates, state.themeSel.tpl) || th.templates.find(x => (x.version || null) === ver) || th.templates[0];
    return { type: 'template', theme: th, tpl, holder: tpl, ctx: { raw: true, bg: th.picture ? (mediaById(th.picture) || {}).bg || th.bg : th.bg }, title: `${th.name} · ${tpl.version ? versionName(tpl.version) + ' · ' : ''}${tpl.name}` };
  }
  const t = state.edit.target || {};
  if (t.type === 'prop') { const p = byId(DOC.props, t.id) || DOC.props[0]; if (!p) return { type: 'prop', prop: null, holder: { objects: [] }, ctx: { raw: true, bg: '#151515' }, title: 'Props' };      // none yet: the empty list, with its Add key
    return { type: 'prop', prop: p, holder: p, ctx: { raw: true, bg: '#151515' }, title: p.name }; }
  if (t.type === 'layout') { const l = byId(DOC.stageLayouts, t.id) || DOC.stageLayouts[0]; return { type: 'layout', layout: l, holder: l, ctx: stageCtx(), title: l.name }; }
  const sg = songById(t.songId) || DOC.songs[0], k = Math.max(0, Math.min(t.k || 0, sg.slides.length - 1));
  return { type: 'slide', song: sg, k, slide: sg.slides[k], holder: sg.slides[k], ctx: { song: sg, kind: 'songs' }, title: sg.title };
}
const edEff = t => resolved(t.holder, t.ctx).objects;
const edPicked = t => t.holder.objects.filter(o => state.sels.includes(o.id));
function edIsLive(t) { if (t.type !== 'slide' || !state.live || !state.on) return false; const d = deckByKey(state.live.deck); return !!d && !!d.song && d.song.id === t.song.id && liveSlideIndex() === t.k; }

function enterEdit(deckKey, s, songId) {
  let sg = songId && songById(songId), k = s || 0;
  if (!sg && deckKey) { const d = deckByKey(deckKey); if (d && d.song) sg = d.song; }
  if (!sg) { const d = decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem)); if (d && d.song) { sg = d.song; k = 0; } }
  if (!sg) { const d = state.live && deckByKey(state.live.deck); if (d && d.song) { sg = d.song; k = liveSlideIndex(); } }
  if (!sg) { const d = decks().find(x => x.song); sg = d ? d.song : DOC.songs[0]; k = 0; }
  if (!sg) return refuse('There is no song to edit yet. Make one with New song.');
  state.edit.target = { type: 'slide', songId: sg.id, k: Math.max(0, k) }; state.mode = 'edit'; state.sels = []; state.reflow = false; render();
}
function editOther(type, id) { state.edit.target = { type, id }; state.mode = 'edit'; state.sels = []; state.reflow = false; render(); }

// Setting something on an object. On a slide it becomes the object's own; the rest still comes from the theme.
function setProp(o, eff, path, v) {
  const [a, b] = path.split('.');
  if (a === 'frame') o.frame = { ...eff.frame, [b]: v };
  else if (a === 'style') o.style = { ...(o.style || {}), [b]: v };
  else if (a === 'gradient') { if (b === 'kind' && !v) delete o.gradient; else o.gradient = { kind: 'linear', to: '#000000', angle: 90, ...(o.gradient || {}), [b]: v }; }
  else if (a === 'stroke') o.stroke = { w: 0, color: '#ffffff', ...(o.stroke || {}), [b]: v };
  else if (a === 'build') o.build = { in: 'None', from: 'Left', when: 'With the slide', delay: 0, out: 'None', byPara: false, ...(o.build || {}), [b]: v };
  else o[a] = v;
}
const getProp = (e, path) => path.split('.').reduce((t, k) => t == null ? undefined : t[k], e);
// A word's look (font, size, bold, italic, underlined, struck, colour) is set on the words picked in a box when there are some, else on
// the whole box: then every word takes it (the spans give that look up). One change, one Undo step, typing not yet kept included.
// perRun: each piece from its own value (A− and A+ keep the differences between sizes).
function edApply(path, fn, perRun = false) {
  const t = edTarget(), list = edPicked(t); if (!list.length) return;
  const key = path.startsWith('style.') && WORD_LOOK.includes(path.slice(6)) ? path.slice(6) : null;
  const el = typingEl(), typed = el && list.some(o => o.id === el.dataset.tx) ? el : null, sel = typed ? typedSelection(typed) : null;
  const w = !key ? null : typed ? (sel && sel.to > sel.from ? { id: typed.dataset.tx, from: sel.from, to: sel.to } : null) : wordsPicked();
  if (typed) state.retype = { id: typed.dataset.tx, from: sel ? sel.from : null, to: sel ? sel.to : null };
  if (w) state.tsel = { id: w.id, from: w.from, to: w.to };
  mutate(() => {
    const tt = edTarget(), eff = edEff(tt);
    if (typed) foldTyped(typed, tt, eff);
    if (w) return styleWords(tt, eff, w, key, fn, perRun);
    edPicked(tt).forEach(o => { const e = eff.find(x => x.id === o.id);
      if (!key || o.kind !== 'text') return setProp(o, e, path, fn(getProp(e, path), e));
      if (perRun) { setProp(o, e, path, fn(e.style[key])); if (o.spans) o.spans = o.spans.map(sp => sp[key] !== undefined ? { ...sp, [key]: fn(sp[key]) } : sp); }
      else { setProp(o, e, path, fn(wordsSum(o.text || '', o.spans, e.style, 0, (o.text || '').length)[key], e)); if (o.spans) o.spans = o.spans.map(sp => { const c = { ...sp }; delete c[key]; return c; }); }
      if (o.spans) { o.spans = tidySpans(o.text || '', o.spans, { ...e.style, ...o.style }); if (!o.spans.length) delete o.spans; }
    });
  });
}
A.edSet = ([path, v]) => edApply(path, () => v === '' ? null : v);
A.edToggle = ([path]) => edApply(path, now => now !== true);      // some on and some off: all on
A.edBump = ([path, by]) => edApply(path, now => Math.max(8, (now || 0) + +by), true);
C.edIn = (v, [path], el) => edApply(path, () => el.type === 'number' || el.type === 'range' ? +v : v === '' ? null : v);

/* ───────── words picked inside a box ───────── */
const MIXED = Symbol('mixed');
// The look of some of a box's words, prop by prop: one value, or MIXED (and, under prop + 's', every value there).
function wordsSum(text, spans, box, from, to) {
  const runs = runsOf(text, spans, [from, to]).filter(r => r.from >= from && r.to <= to && r.to > r.from), sum = {};
  for (const p of WORD_LOOK) { const vals = new Set((runs.length ? runs : [{ look: {} }]).map(r => r.look[p] !== undefined ? r.look[p] : box[p])); sum[p] = vals.size > 1 ? MIXED : [...vals][0]; sum[p + 's'] = [...vals]; }
  return sum;
}
function styleWords(tt, eff, w, key, fn, perRun) {
  const o = byId(tt.holder.objects, w.id), e = eff.find(x => x.id === w.id); if (!o || !e) return;
  const text = o.text || '', from = Math.min(w.from, text.length), to = Math.min(w.to, text.length); if (to <= from) return;
  const runs = runsOf(text, o.spans, [from, to]), inside = r => r.from >= from && r.to <= to, now = wordsSum(text, o.spans, e.style, from, to)[key];
  o.spans = tidySpans(text, runs.map(r => { const look = { ...r.look };
    if (inside(r)) { const v = perRun ? fn(look[key] !== undefined ? look[key] : e.style[key]) : fn(now); if (v == null || (key === 'size' && !(v >= 1))) delete look[key]; else look[key] = v; }
    return { from: r.from, to: r.to, ...look }; }), e.style);
  if (!o.spans.length) delete o.spans;
}
// The words picked in the box being styled, kept while the inspector is used (a number typed, a font chosen), checked against now.
function wordsPicked() {
  const w = state.tsel; if (!w || (state.mode !== 'edit' && state.mode !== 'themes') || state.sels.length !== 1 || state.sels[0] !== w.id) return null;
  const o = byId(edTarget().holder.objects, w.id); if (!o || o.kind !== 'text' || o.linked) return null;
  const to = Math.min(w.to, (o.text || '').length); return to > w.from ? { id: w.id, from: w.from, to } : null;
}
// What the inspector shows for a text box: the picked words' look, or the whole box's; mixed where they differ.
function wordsNow(e) {
  const el = typingEl(), mine = el && el.dataset.tx === e.id, now = mine ? readTyped(el, e.style) : { text: e.text || '', spans: e.linked ? [] : e.spans || [] };
  let w = null;
  if (mine) { const r = typedSelection(el); if (r && r.to > r.from) w = r; } else { const p = wordsPicked(); if (p && p.id === e.id) w = p; }
  if (w && w.to > now.text.length) w = null;
  return { w, text: now.text, sum: wordsSum(now.text, now.spans, e.style, w ? w.from : 0, w ? w.to : now.text.length) };
}

/* ───────── typing: the box's words read back with their looks ───────── */
const typingEl = () => { const a = document.activeElement; return a && a.isContentEditable && a.dataset && a.dataset.tx ? a : null; };
// Each piece of what is in a typed box, in order: its words (a line break as \n) and the look of the piece it is in. A bullet or
// number the box draws is passed over.
function walkTyped(root, visit) {
  let text = '';
  const go = (n, look) => { for (const c of n.childNodes) {
    if (c.nodeType === 3) { const t = c.data.replace(/\u00a0/g, ' '); visit(t, c, look); text += t; continue; }
    if (c.nodeType !== 1 || c.hasAttribute('data-pre')) continue;
    if (c.tagName === 'BR') { visit('\n', c, look); text += '\n'; continue; }
    if (/^(DIV|P)$/.test(c.tagName) && text && !text.endsWith('\n')) { visit('\n', c, look); text += '\n'; }      // a line some browsers make a block of its own
    let mine = look; if (c.hasAttribute('data-look')) { try { mine = JSON.parse(c.getAttribute('data-look')); } catch (_) { /* drawn here, so it always reads */ } }
    go(c, mine);
  } };
  go(root, null);
  return text;
}
// The words and their spans as typed. What is typed takes the look of the words before it (at the very start, after it).
function readTyped(el, box) {
  let text = ''; const looks = [];
  walkTyped(el, (t, n, look) => { text += t; for (let i = 0; i < t.length; i++) looks.push(look); });
  while (text.endsWith('\n')) { text = text.slice(0, -1); looks.pop(); }
  for (let i = 1; i < looks.length; i++) if (!looks[i]) looks[i] = looks[i - 1];
  const first = looks.find(Boolean) || {}; for (let i = 0; i < looks.length && !looks[i]; i++) looks[i] = first;
  const spans = []; looks.forEach((l, i) => { const last = spans[spans.length - 1]; if (last && last.to === i && sameLook(last, l)) last.to = i + 1; else spans.push({ from: i, to: i + 1, ...l }); });
  return { text, spans: tidySpans(text, spans, box) };
}
function typedIndex(el, node, off) {
  let pos = 0, at = null; const pt = document.createRange(); pt.setStart(node, off);
  walkTyped(el, (t, n) => { if (at != null) return; if (n === node && n.nodeType === 3) { at = pos + Math.min(off, t.length); return; } if (pt.comparePoint(n, 0) >= 0) { at = pos; return; } pos += t.length; });
  return at == null ? pos : at;
}
function typedSelection(el) {
  const s = getSelection(); if (!s.rangeCount) return null; const r = s.getRangeAt(0);
  if (!el.contains(r.startContainer) || !el.contains(r.endContainer)) return null;
  const a = typedIndex(el, r.startContainer, r.startOffset), b = typedIndex(el, r.endContainer, r.endOffset);
  return { from: Math.min(a, b), to: Math.max(a, b) };
}
function typedPoint(el, index) {
  let pos = 0, at = null;
  walkTyped(el, (t, n) => { if (at) return; if (n.nodeType === 3 && index <= pos + t.length) at = [n, index - pos]; else if (n.nodeType !== 3 && index === pos) at = [n.parentNode, [...n.parentNode.childNodes].indexOf(n)]; pos += t.length; });
  return at || [el, el.childNodes.length];
}
// Typing not yet kept, kept: true if anything changed.
function foldTyped(el, tt, eff) {
  const id = el.dataset.tx, o = byId(tt.holder.objects, id), e = eff.find(x => x.id === id); if (!o || !e) return false;
  const r = readTyped(el, e.style);
  if (r.text === (o.text || '') && JSON.stringify(r.spans) === JSON.stringify(tidySpans(o.text || '', o.spans, e.style))) return false;
  o.text = r.text; if (r.spans.length) o.spans = r.spans; else delete o.spans;
  return true;
}
document.addEventListener('selectionchange', () => {      // words picked or let go while typing: the inspector says what it now changes
  const el = typingEl(); if (!el) return;
  const r = typedSelection(el), next = r && r.to > r.from ? { id: el.dataset.tx, from: r.from, to: r.to } : null, was = state.tsel;
  if (next === was || (next && was && next.id === was.id && next.from === was.from && next.to === was.to)) return;
  state.tsel = next;
  if ((state.mode === 'edit' || state.mode === 'themes') && state.itab === 'Text') renderInspector();
});
// A style key pressed while typing keeps the words picked and the typing going.
document.addEventListener('mousedown', e => { if (typingEl() && e.target.closest && e.target.closest('#tabbody button')) e.preventDefault(); }, true);

/* ───────── one editor, four kinds of thing ───────── */
const edKindNow = () => state.mode === 'themes' ? 'themes' : ({ prop: 'props', layout: 'stage' }[(state.edit.target || {}).type] || 'slides');
const edKinds = () => html`<div class="ed-kinds">${seg([['slides', 'Slides'], ['themes', 'Themes'], ['props', 'Props'], ['stage', 'Stage']], edKindNow(), 'edKind')}</div>`;
A.edKind = ([k]) => {
  if (k === 'slides') return enterEdit();
  if (k === 'themes') { state.mode = 'themes'; state.sels = []; state.reflow = false; return render(); }
  if (k === 'props') return DOC.props.length ? editOther('prop', DOC.props[0].id) : A.propNew();
  editOther('layout', DOC.stageLayouts[0].id);
};
// From a slide, straight to the template that gives it its look.
A.edThemeOf = () => { const t = edTarget(); if (t.type !== 'slide') return; const th = themeFor(t.song), tpl = templateFor(t.slide, t.song, 'songs'); state.themeSel = { theme: th.id, tpl: tpl.id }; state.mode = 'themes'; state.sels = []; render(); };

/* ───────── left ───────── */
function objectsList(t) {
  const glyph = { text: 'T', shape: '▢', image: '▣', video: '▶', web: '◎', screen: '⧉' };
  const obs = [...t.holder.objects].reverse();
  return html`<div class="ed-objs"><div class="sect"><div class="sect-h"><span class="cap">Objects · front first</span><span class="sub ed-objn">${t.holder.objects.length}</span></div></div><div class="oblist">${obs.length ? obs.map(o => html`<div class="obrow ${state.sels.includes(o.id) ? 'on' : ''}"><span class="k">${o.linked ? '⟲' : glyph[o.kind]}</span>
    <button class="nm" data-a="edPick:${o.id}">${o.name}${o.role ? html`<i class="ed-role">${o.role}</i>` : ''}</button>
    <button class="tg ${o.hidden ? 'act' : ''}" data-a="edObjToggle:hidden,${o.id}" title="Hide or show">Hide</button><button class="tg ${o.locked ? 'act' : ''}" data-a="edObjToggle:locked,${o.id}" title="Lock or unlock">Lock</button></div>`) : html`<div class="sh-none">Nothing on it yet. Use Add above the slide.</div>`}</div></div>`;
}
function renderEditLeft() {
  const t = edTarget();
  if (t.type === 'prop') { put('left', edKinds(), html`<div class="sect"><div class="sect-h"><span class="cap">Props</span></div>${edActs('edPropOp', edWhy(DOC.props, t.prop, { none: 'Add a prop first', one: '' }))}<div class="edslides">${DOC.props.length ? DOC.props.map((p, n) => edTile(p === t.prop, `edOther:prop,${p.id}`, `prop:${p.id}`, thumb({ objects: p.objects }, { raw: true, bg: '#000000' }), n + 1, p.name)) : html`<p class="th-vnone">No props yet. Add makes one.</p>`}</div></div>${t.prop ? objectsList(t) : ''}`); return; }
  if (t.type === 'layout') { put('left', edKinds(), html`<div class="sect"><div class="sect-h"><span class="cap">Stage layouts</span></div>${edActs('edLayoutOp', edWhy(DOC.stageLayouts, t.layout, { none: 'No stage layout is open', one: 'There is always one stage layout' }))}<div class="edslides">${DOC.stageLayouts.map((l, n) => edTile(l === t.layout, `edOther:layout,${l.id}`, `layout:${l.id}`, html`<div class="thumb">${stageHTML(l.id)}</div>`, n + 1, l.name))}</div></div>${objectsList(t)}`); return; }
  const songs = [...new Map((state.src.type === 'pl' ? decks().filter(d => d.song).map(d => d.song) : librarySongs()).concat([t.song]).map(s => [s.id, s])).values()], one = t.song.slides.length === 1;
  put('left', edKinds(), html`<div class="sect"><div class="sect-h"><span class="cap">Song</span></div><div class="ed-songs">${songs.map(s => html`<button class="rowbtn ${s === t.song ? 'on' : ''}" data-a="edSong:${s.id}"><span class="ico ed-ico">${I.song}</span><span class="t">${s.title}</span></button>`)}</div></div>
    <div class="sect"><div class="sect-h"><span class="cap">Slides</span></div><div class="edkeys ed-five"><button class="btn" data-a="edSlideOp:add">Add</button><button class="btn" data-a="edSlideOp:dup">Duplicate</button><button class="btn" data-a="edSlideOp:del" ${{ disabled: one, title: one ? 'A song keeps at least one slide' : null }}>Delete</button><button class="btn" data-a="edSlideOp:up" title="Move up">↑</button><button class="btn" data-a="edSlideOp:down" title="Move down">↓</button></div></div>
    <div class="edslides">${t.song.slides.map((sl, n) => html`<button draggable="true" data-drag="edslide:${n}" class="edslide ${n === t.k ? 'on' : ''} ${edIsLive({ ...t, k: n }) ? 'live' : ''} ${sl.enabled ? '' : 'off'}" style="--g:${groupColour(sl.group)}" data-a="edSlideGo:${n}" data-m="edSlide:${n}">${thumb(sl, t.ctx)}<div class="strip"><span class="n">${two(n + 1)}</span><i class="dot"></i><span class="lbl"><span class="g">${sl.group || ''}</span>${sl.label ? ' · ' + sl.label : ''}</span></div></button>`)}</div>${objectsList(t)}`);
}
A.edSong = ([id]) => enterEdit(null, 0, id);
// With no group bars in this column, a slide's group is renamed on its strip (a double click, or Rename Group on its
// right-click menu), for every slide of that group in the song.
A.edGroupRename = ([n]) => { const t = edTarget(), sl = t.song.slides[+n], old = sl.group || '';
  renameAt(`.edslide[data-drag="edslide:${n}"] .lbl .g`, old, v => mutate(() => { t.song.slides.forEach(x => { if ((x.group || '') === old) x.group = v; }); if (t.song.arrangements) t.song.arrangements.forEach(a => { a.groups = a.groups.map(g => g === old ? v : g); }); }), 'Rename group'); };
M.edSlide = ([n]) => { const t = edTarget(), go = f => () => { state.edit.target.k = +n; f(); }; return [{ t: 'Rename Group', f: () => A.edGroupRename([n]) }, { t: 'Duplicate', f: go(() => A.edSlideOp(['dup'])) },
  { t: 'Delete…', dim: t.song.slides.length === 1, f: go(() => undoable('Delete this slide?', 'Undo brings it back.', 'Delete', () => A.edSlideOp(['del']))) }, { sep: true },
  { t: 'Move Up', dim: +n === 0, f: go(() => A.edSlideOp(['up'])) }, { t: 'Move Down', dim: +n === t.song.slides.length - 1, f: go(() => A.edSlideOp(['down'])) }]; };
A.edSlideGo = ([k]) => { state.edit.target.k = +k; state.sels = []; render(); };
A.edOther = ([type, id]) => editOther(type, id);
A.edSlideOp = ([what]) => {
  const t = edTarget(), sl = t.song.slides, k = t.k;
  if (what === 'del' && edIsLive(t)) return refuse('This slide is on screen. Clear it or move on first.');
  if (what === 'del' && sl.length === 1) return refuse('A song keeps at least one slide.');
  mutate(() => {
    const tt = edTarget(), list = tt.song.slides; state.sels = [];
    if (what === 'add' || what === 'dup') { const c = clone(list[k]); c.id = newId('s'); c.objects.forEach(o => { o.id = newId('o'); if (what === 'add' && o.kind === 'text' && !o.linked) { o.text = o.role === 'main' ? 'New slide' : ''; delete o.spans; } });
      if (what === 'add') { c.objects = c.objects.filter(o => o.role !== 'translation'); c.label = ''; c.notes = ''; c.hotkey = ''; c.actions = []; }
      list.splice(k + 1, 0, c); state.edit.target.k = k + 1; }
    if (what === 'del') { list.splice(k, 1); state.edit.target.k = Math.min(k, list.length - 1); }
    if (what === 'up' && k > 0) { list.splice(k - 1, 0, list.splice(k, 1)[0]); state.edit.target.k = k - 1; }
    if (what === 'down' && k < list.length - 1) { list.splice(k + 1, 0, list.splice(k, 1)[0]); state.edit.target.k = k + 1; }
  });
};
A.layoutNew = () => ask('New stage layout', 'Name', '', v => { mutate(() => { DOC.stageLayouts.push({ id: newId('lay'), name: v, objects: [link('Words', 'current', { x: 60, y: 60, w: 1800, h: 700 }, { size: 100, shadow: false })] }); }); editOther('layout', DOC.stageLayouts[DOC.stageLayouts.length - 1].id); });
M.layout = ([id]) => { const l = byId(DOC.stageLayouts, id); return [{ t: 'Rename…', f: () => ask('Rename layout', 'Name', l.name, v => mutate(() => { l.name = v; })) },
  { t: 'Duplicate', f: () => mutate(() => { const c = clone(l); c.id = newId('lay'); c.name += ' copy'; c.objects.forEach(o => { o.id = newId('o'); }); DOC.stageLayouts.push(c); }) },
  { t: 'Delete', dim: DOC.stageLayouts.length === 1, f: () => mutate(() => { DOC.stageLayouts.splice(DOC.stageLayouts.indexOf(l), 1); DOC.screens.forEach(s => { if (s.layout === id) s.layout = DOC.stageLayouts[0].id; }); state.edit.target.id = DOC.stageLayouts[0].id; }) }]; };

/* themes: the list of themes, then the templates of the one open */
// One look for Edit's left column in every view, the slides view's (the owner, 22 November: "i prefer the slides view across
// all edit views"): what is picked from as plain rows, then its parts as pictures with a strip, under a row of actions.
// A tile's caption: the name may end in "…" (it is content, 06 rule 6) with the whole caption in its tooltip; a kind after it
// ("· Songs", "· Bible") is not a name and never shrinks
const edTile = (on, a, m, pic, n, label, kind) => html`<button class="edslide ${on ? 'on' : ''}" data-a="${a}" data-m="${m}" draggable="true" data-drag="edtile:${m.replace(':', ',')}" title="${kind ? label + ' · ' + kind : label}">${pic}<div class="strip"><span class="n">${two(n)}</span>${kind ? html`<span class="lbl split"><span class="tn">${label}</span><span class="tk">· ${kind}</span></span>` : html`<span class="lbl">${label}</span>`}</div></button>`;
// greyed by context, with the reason as the hover (as the app has it, 0e15f1d)
const edActs = (op, why = {}) => { const k = (w, label, title) => html`<button class="btn" data-a="${op}:${w}" ${{ disabled: !!why[w], title: why[w] || title || null }}>${label}</button>`;
  return html`<div class="edkeys ed-five">${k('add', 'Add')}${k('dup', 'Duplicate')}${k('del', 'Delete')}${k('up', '↑', 'Move up')}${k('down', '↓', 'Move down')}</div>`; };
const edWhy = (list, item, last) => { const i = list.indexOf(item); if (!item) return { dup: last.none, del: last.none, up: last.none, down: last.none };
  return { del: list.length === 1 ? last.one : '', up: i === 0 ? 'Already at the top' : '', down: i === list.length - 1 ? 'Already at the bottom' : '' }; };
function renderThemesLeft() {
  const t = edTarget(), th = t.theme, ver = t.tpl.version || null, vers = DOC.versions.filter(v => th.templates.some(tp => tp.version === v.id)), set = th.templates.filter(tp => (tp.version || null) === ver);
  const forName = f => ({ songs: 'Songs', bible: 'Bible', both: 'Songs and Bible', none: 'By hand' })[f];
  put('left', edKinds(), html`<div class="sect"><div class="sect-h"><span class="cap">Theme</span><button class="iconbtn" data-a="themeNew" title="New theme">${I.plus}</button></div>
      ${DOC.themes.map(x => html`<button class="rowbtn ${x === th ? 'on' : ''}" data-a="thPick:${x.id}" data-m="theme:${x.id}" ${x.builtIn ? null : { draggable: 'true', 'data-drag': `edtile:theme,${x.id}` }}><span class="ico ed-ico">${I.theme}</span><span class="t">${x.name}</span>${x.id === DOC.mainTheme ? html`<span class="ed-tag">Main</span>` : ''}</button>`)}</div>
    <div class="sect"><div class="sect-h"><span class="cap">Templates</span></div>
      <div class="ed-vers">${vers.length ? seg([['', 'Usual'], ...vers.map(v => [v.id, v.name])], ver || '', 'thVer') : html`<span class="sub">Usual templates</span>`}<button class="btn sm" data-a="versionNew" title="Add a version to this theme: other templates for a moment in the service, such as the offering">${I.plus} Version</button></div>
      ${ver ? html`<p class="ed-verline">Used while the ${versionName(ver)} version is on, on every screen with this theme.<button class="iconbtn" data-a="menu:themeVersion,${ver}" aria-label="More for this version">${I.more}</button></p>` : ''}
      ${edActs('edTplOp', edWhy(set, t.tpl, { none: 'No template is open', one: ver ? '' : 'A theme always keeps one usual template' }))}<div class="edslides">${set.map((tp, n) => edTile(tp === t.tpl, `tplPick:${tp.id}`, `tpl:${tp.id}`, thumb({ objects: tp.objects }, { raw: true, bg: th.bg }), n + 1, tp.name, forName(tp.for)))}</div></div>${objectsList(t)}`);
}
A.thPick = ([id]) => { state.themeSel = { theme: id, tpl: null, ver: null }; state.sels = []; render(); };
A.thVer = ([v]) => { const th = edTarget().theme; state.themeSel.ver = v || null; state.themeSel.tpl = (th.templates.find(tp => (tp.version || null) === (v || null)) || {}).id || null; state.sels = []; render(); };
A.tplPick = ([id]) => { state.themeSel.tpl = id; state.sels = []; render(); };
A.themeNew = () => ask('New theme', 'Name', '', v => mutate(() => { const th = { id: newId('theme'), name: v, bg: '#000000', picture: null, templates: [twoLang(), oneLang(), bibleTpl()] }; DOC.themes.push(th); state.themeSel = { theme: th.id, tpl: null }; }));
A.tplNew = () => ask('New template', 'Name', '', v => mutate(() => { const th = edTarget().theme, tp = { id: newId('tpl'), name: v, for: 'none', objects: [box('Main', 'main', { x: 120, y: 240, w: 1680, h: 600 }, { size: 96 }, 'The words of the song')] }; th.templates.push(tp); state.themeSel.tpl = tp.id; }));
M.theme = ([id]) => { const th = byId(DOC.themes, id); return [
  { t: 'Make It the Main Theme', on: DOC.mainTheme === id, f: () => mutate(() => { DOC.mainTheme = id; }) },
  { t: 'Use On', sub: DOC.screens.filter(s => s.kind === 'Audience').map(s => DOC.mainTheme === id && !s.theme ? { t: `${s.name} · follows the main theme`, on: true, dim: true, f: () => {} } : { t: s.name, on: s.theme === id, f: () => mutate(() => { s.theme = s.theme === id ? null : id; }) }) },
  { t: 'Duplicate', f: () => mutate(() => { const c = clone(th); c.id = newId('theme'); c.name += ' copy'; delete c.builtIn; c.templates.forEach(tp => { tp.id = newId('tpl'); tp.objects.forEach(o => { o.id = newId('o'); }); }); DOC.themes.push(c); }) },
  { t: 'Rename…', f: () => ask('Rename theme', 'Name', th.name, v => mutate(() => { th.name = v; })) },
  { t: 'Delete…', dim: th.builtIn || DOC.themes.length === 1, f: () => confirmDo(`Delete the theme “${th.name}”?`, 'Songs and screens that used it take the main theme. This can’t be undone.', 'Delete', () => mutate(() => { DOC.themes.splice(DOC.themes.indexOf(th), 1); if (DOC.mainTheme === id) DOC.mainTheme = DOC.themes[0].id; DOC.screens.forEach(s => { if (s.theme === id) s.theme = null; }); DOC.songs.forEach(s => { if (s.theme === id) s.theme = null; }); state.themeSel = { theme: DOC.mainTheme, tpl: null }; })) }]; };
M.tpl = ([id]) => { const th = edTarget().theme, tp = byId(th.templates, id); return [
  { t: 'Used For', sub: [['songs', 'Songs'], ['bible', 'Bible'], ['both', 'Songs and Bible'], ['none', 'By hand']].map(([k, n]) => ({ t: n, on: tp.for === k, f: () => mutate(() => { tp.for = k; }) })) },
  { t: 'Duplicate', f: () => mutate(() => { const c = clone(tp); c.id = newId('tpl'); c.name += ' copy'; c.objects.forEach(o => { o.id = newId('o'); }); th.templates.push(c); }) },
  { t: 'Rename…', f: () => ask('Rename template', 'Name', tp.name, v => mutate(() => { tp.name = v; })) },
  { t: 'Delete', dim: th.templates.length === 1, f: () => mutate(() => { th.templates.splice(th.templates.indexOf(tp), 1); state.themeSel.tpl = null; }) }]; };

/* ───────── middle: the slide, full size ───────── */
function renderEditCentre() {
  const t = edTarget(), live = edIsLive(t), stale = live && screenIsStale();
  $('media').hidden = true; $('foot').hidden = true; $('slides').className = 'ed';
  const what = { slide: `Slide ${two((t.k || 0) + 1)}`, template: t.tpl && t.tpl.version ? `Template · ${versionName(t.tpl.version)} version` : 'Template', prop: 'Prop', layout: 'Stage layout' }[t.type];
  if (t.type === 'prop' && !t.prop) { put('slides', html`<div class="ed-bar"><b>Props</b></div><div class="sh-empty"><b>No props yet</b><span>A prop is something shown over the slides: a logo, a name, a lower third. Add makes one.</span><div><button class="btn primary" data-a="edPropOp:add">${I.plus} Add a prop</button></div></div>`); return; }
  const bar = keys => html`<div class="ed-bar"><b>${t.title}</b><span class="sub">${what}</span>${live ? html`<span class="livetag">ON SCREEN</span>` : ''}<span class="sp"></span>${keys}</div>`;
  if (state.reflow && t.type === 'slide') {
    put('slides', html`${bar()}<div class="reflow"><textarea id="reflowText" spellcheck="true">${songText(t.song)}</textarea>
      <div class="row"><span class="sub">[Group] starts a group · a blank line starts a slide · -- starts the translation</span><button class="btn" data-a="reflow:cancel">Cancel</button><button class="btn primary" data-a="reflow:apply">Rebuild slides</button></div></div><div class="ed-hint sub">The slides keep their looks, labels and notes</div>`);
    return;
  }
  const z = state.zoom, width = z === 'Fit' ? 'min(100%, calc((100vh - 342px) * 16 / 9))' : (1920 * +z / 100) + 'px';
  put('slides', html`${bar(html`${t.type === 'slide' ? html`<button class="btn" data-a="edWords" title="The song's words as text">Words</button>` : ''}<button class="iconbtn ui-ur" data-a="undo" aria-label="Undo" title="Undo (${keyText('⌘Z')})">${I.undo}</button><button class="iconbtn ui-ur" data-a="redo" aria-label="Redo" title="Redo (${keyText('⇧⌘Z')})">${I.redo}</button><i class="rule"></i>
      <select class="sel" data-c="edZoom" aria-label="Zoom">${options(['Fit', '25', '50', '75', '100', '150', '200'].map(x => [x, x === 'Fit' ? 'Fit' : x + '%']), z)}</select><button class="btn ${state.gridOn ? 'onkey' : ''}" data-a="edGrid" title="A grid that boxes snap to">Grid</button><button class="btn sq ed-bd" data-a="menu:edBackdrop" aria-label="Backdrop" title="Backdrop: what shows behind the slide while you edit. It never goes on the screens."><i class="bd-sw bd-${edBackdrop()}" ${{ style: edBackdrop() === 'media' ? 'background:' + edBackdropMedia() : null }}></i></button>
      ${t.type === 'slide' ? html`<i class="rule"></i><button class="btn ${state.liveEdit ? 'onkey' : ''}" data-a="edLive" title="Send changes to the screens as they are made">Live edit</button>` : ''}`)}
    <div class="ed-stage ${z === 'Fit' ? '' : 'zoomed'}"><div class="ed-frame" style="width:${width}">${edAddRow()}<div class="thumb canvas bd-${edBackdrop()}" id="canvas" ${{ style: edBackdrop() === 'media' ? '--bd-media:' + edBackdropMedia() : null }}>${slideHTML(t.holder, t.ctx, true)}
      ${state.gridOn ? html`<i class="ed-grid"></i>` : ''}<i class="ed-safe"></i>${edRulers(t)}<i class="guide v"></i><i class="guide h"></i></div></div></div>
    <div class="ed-hint sub"><b class="ed-keys">Here the keyboard edits. Space and the arrows don’t run the show; click a slide or Clear All for that.</b>Click to pick · Shift-click picks more · drag to move · handles resize · click a picked text box again to type</div>
    ${stale ? html`<div class="stale"><span>The screen still shows the old version</span><button class="btn primary" data-a="edPush">Update screen</button></div>` : ''}`);
}
// Rulers in the slide's own pixels, with the picked object's extent marked.
function edRulers(t) {
  const e = edEff(t).filter(x => state.sels.includes(x.id)), tick = (list, per) => list.map(v => html`<i style="${per}:${per === 'left' ? v / 19.2 : v / 10.8}%">${v}</i>`);
  const L = e.length ? Math.min(...e.map(x => x.frame.x)) : 0, R = e.length ? Math.max(...e.map(x => x.frame.x + x.frame.w)) : 0, T = e.length ? Math.min(...e.map(x => x.frame.y)) : 0, B2 = e.length ? Math.max(...e.map(x => x.frame.y + x.frame.h)) : 0;
  return html`<div class="ed-ruler x">${tick([0, 200, 400, 600, 800, 1000, 1200, 1400, 1600, 1800], 'left')}${e.length ? html`<b style="left:${L / 19.2}%;width:${(R - L) / 19.2}%"></b>` : ''}</div>
    <div class="ed-ruler y">${tick([0, 200, 400, 600, 800, 1000], 'top')}${e.length ? html`<b style="top:${T / 10.8}%;height:${(B2 - T) / 10.8}%"></b>` : ''}</div>`;
}
C.edZoom = v => { state.zoom = v; render(); };
A.edGrid = () => { state.gridOn = !state.gridOn; render(); };
// The editor's backdrop (the owner, 28 November: on the black slide "you cant really see" a shadow being tried; "what do you think
// the bg should be? … or should it be checkered?"). A view of the editor only: what stands in for the slide's own background
// while editing. It never changes the slide, the theme or the screens, and is remembered on this computer.
const ED_BACKDROPS = [['check', 'Checkered'], ['slide', 'As on Screen'], ['light', 'Light'], ['media', 'The Media on Screen']];
const edBackdropMedia = () => { const m = state.mediaOn ? mediaById(state.mediaOn) : null; return m ? m.bg : null; };
const edBackdrop = () => { const b = DOC.settings.edBackdrop || 'check'; return b === 'media' && !edBackdropMedia() ? 'check' : b; };      // checkered unless chosen otherwise (the owner: "checkered should be defualt")
M.edBackdrop = () => ED_BACKDROPS.map(([k, t]) => ({ t, on: edBackdrop() === k, dim: k === 'media' && !edBackdropMedia(), f: () => { if (k === 'media' && !edBackdropMedia()) return refuse('No media is on screen'); DOC.settings.edBackdrop = k; render(); } }));
A.edWords = () => { state.reflow = true; state.sels = []; render(); };
A.edLive = () => { state.liveEdit = !state.liveEdit; if (state.liveEdit && edIsLive(edTarget())) putUp(); render(); };
A.edPush = () => { putUp(); render(); };
A.reflow = ([what]) => {
  if (what === 'cancel') { state.reflow = false; return render(); }
  const drafts = parseSongText($('reflowText').value); if (!drafts.length) return refuse('Type at least one line');
  mutate(() => { const t = edTarget(); t.song.slides = slidesFromDrafts(drafts, t.song.slides); state.edit.target.k = Math.min(t.k, drafts.length - 1); state.reflow = false; state.sels = []; });
};

/* adding objects: a row over the slide with every kind on view (the owner, 26 November: a menu called Add was hard for a
   first-timer to find a web page or text in). One click adds; the kinds with a choice (which shape, which picture, what the
   linked text shows) open that choice under the button, marked ▾. The list is M.edAdd, as the menu was. */
const ADD_ICON = { 'Text': 'addText', 'Shape': 'addShape', 'Picture or Video': 'addPic', 'Web Page': 'addWeb', 'NDI Source': 'addNdi', 'AirPlay': 'addPhone', 'Linked Text': 'addLinked', 'Screen Picture': 'monitor', 'A Box for Words': 'addBox' };
// Each key: its picture over a one-line name (x.s, short; the full name x.t is its tooltip and its menu entry), ▾ in the corner
// when it opens a choice. The keys share one width: the longest name's, so a longer translation widens them all alike.
const edAddRow = () => html`<div class="ed-add" role="toolbar" aria-label="Add to the slide"><span class="cap">Add</span><div class="ed-addkeys">${M.edAdd().filter(Boolean).map((x, i) =>
  html`<button class="btn ed-key" data-a="edAddTile:${i}" title="${x.sub ? `Add ${x.t.toLowerCase()}: choose which` : `Add ${x.t.toLowerCase()}`}" aria-label="${x.t}">${I[ADD_ICON[x.t]] || I.plus}<span>${x.s || x.t}</span>${x.sub ? html`<i class="ed-addm" aria-hidden="true">▾</i>` : ''}</button>`)}</div></div>`;
A.edAddTile = ([i], el) => { const x = M.edAdd().filter(Boolean)[+i]; if (!x) return; if (!x.sub) return x.f(); const r = el.getBoundingClientRect(); openMenu(x.sub, r.left, r.bottom + 4); };
M.edAdd = () => { const t = edTarget(); return [
  { t: 'Text', k: 'T', f: () => edInsert('text') },
  { t: 'Shape', s: 'Shape', sub: Object.entries(SHAPES).map(([k, n]) => ({ t: n, f: () => edInsert('shape', k) })) },
  { t: 'Picture or Video', s: 'Media', sub: DOC.media.map(m => ({ t: m.name, f: () => edInsert('media', m.id) })) },
  { t: 'Web Page', f: () => edInsert('web', '') },
  { t: 'NDI Source', f: () => edInsert('ndi', null) },
  { t: 'AirPlay', f: () => edInsert('mirror', null) },      // as built, 4f817ca: the screen of a device that shows it to this computer
  t.type !== 'template' && { t: 'Linked Text', sub: Object.entries(LINKS).map(([k, n]) => ({ t: n, f: () => edInsert('link', k) })) },
  t.type === 'layout' && { t: 'Screen Picture', s: 'Screen', sub: [{ t: 'Audience screens (main)', f: () => edInsert('screen', 'main') }, ...DOC.screens.filter(x => x.kind === 'Audience').map(x => ({ t: x.name, f: () => edInsert('screen', x.id) }))] },
  t.type === 'template' && { t: 'A Box for Words', s: 'Words Box', sub: ['main', 'translation', 'verse1', 'ref1', 'verse2', 'ref2'].map(r => ({ t: r, f: () => edInsert('role', r) })) }]; };
// An NDI source is chosen as a web page's address is: in the inspector, from the sources the finder sees on the network (the
// app's own outputs aren't offered: one shown in a slide would show itself). The line under it says what is happening.
const ndiLine = o => { const st = ndiState(), found = NDI_SOURCES.filter(n => !n.own).length, src = ndiSource(o.source);
  if (st === 'none') return 'NDI isn’t installed on this computer, so this box has nothing to show yet.';
  if (!o.source) return st === 'found' && found ? `${found} found on this network. The picture shows, live, while the slide is on screen.` : 'Looking for NDI on this network. A source shows here as soon as it starts sending.';
  if (!ndiHere(o.source)) return `“${src ? src.name : o.source}” isn’t sending now. On screen the slide shows without it until it is back.`;
  return 'The picture shows, live, while the slide is on screen.'; };
A.ndiLook = () => render();
function edInsert(kind, arg) {
  mutate(() => {
    const obs = edTarget().holder.objects; let o;
    // A new text box is named with its number on the slide ("Text 3"), in the language set at that moment, and keeps that
    // name; its sample words are drawn in the language set (as built, 24 November, 0f4542b)
    if (kind === 'text') o = obj('text', `Text ${obs.filter(x => x.kind === 'text').length + 1}`, { text: 'Text', frame: { x: 460, y: 440, w: 1000, h: 200 }, style: {} });
    if (kind === 'role') o = box(arg[0].toUpperCase() + arg.slice(1), arg, { x: 260, y: 400, w: 1400, h: 280 }, { size: 70 }, `Sample words for “${arg}”`);
    if (kind === 'link') o = link(LINKS[arg], arg, { x: 460, y: 80, w: 1000, h: 140 }, { size: 64, shadow: false }, arg === 'timer' ? { timer: DOC.timers[0] ? DOC.timers[0].name : '' } : {});
    if (kind === 'shape') o = obj('shape', SHAPES[arg], { shape: arg, fill: '#ff4a1a', frame: { x: 660, y: 390, w: 600, h: 300 } });
    if (kind === 'media') { const m = mediaById(arg); o = obj(m.video ? 'video' : 'image', m.name, { media: arg, scaling: 'Fill', frame: { x: 0, y: 0, w: 1920, h: 1080 } }); }
    if (kind === 'screen') o = obj('screen', 'Screen picture', { source: arg, frame: { x: 1160, y: 40, w: 720, h: 405 } });
    const same = k => obs.filter(x => x.kind === k).length, nth = (name, k) => same(k) ? `${name} ${same(k) + 1}` : name;      // a second one is "Web page 2", as the app names them
    // Anything that shows a picture of its own (a web page, an NDI source, AirPlay, a picture or video) fills the whole slide
    // when added (the owner, 26 November), not a small box
    if (kind === 'web') o = obj('web', nth('Web page', 'web'), { url: arg || '', frame: { x: 0, y: 0, w: 1920, h: 1080 } });
    if (kind === 'mirror') o = obj('mirror', nth('AirPlay', 'mirror'), { scaling: 'Fit', frame: { x: 0, y: 0, w: 1920, h: 1080 } });
    if (kind === 'ndi') o = obj('ndi', nth('NDI source', 'ndi'), { source: arg || '', scaling: 'Fit', quality: 'Full', sound: 'Off', frame: { x: 0, y: 0, w: 1920, h: 1080 } });
    // A picture or video goes just above the pictures and videos already at the bottom of the slide (so a logo added over a
    // full-slide background shows), under every text, shape and display box; with none there, to the bottom
    // (SoftPresenter2's ruling, 27 November). A web page, an NDI source or AirPlay fills the slide, so it goes behind the
    // words (the owner, 27 November: "land behind the words is fine"): just under the first box of words, over any picture.
    // The words stay in reach of a click, and the box is picked where no words are, or from the Objects list.
    if (kind === 'media') { const full = x => x.kind === 'shape' && x.frame && x.frame.x <= 0 && x.frame.y <= 0 && x.frame.x + x.frame.w >= 1920 && x.frame.y + x.frame.h >= 1080;   // an imported slide's Background rectangle
      const at = obs.findIndex(x => !['image', 'video'].includes(x.kind) && !full(x)); obs.splice(at < 0 ? obs.length : at, 0, o); }
    else if (['web', 'ndi', 'mirror'].includes(kind)) { const at = obs.findIndex(x => x.kind === 'text'); obs.splice(at < 0 ? obs.length : at, 0, o); }
    else obs.push(o);
    state.sels = [o.id]; state.itab = OWN_TAB[o.kind] || 'Box';
  });
  // A web page's address, or an NDI source, is chosen in the inspector, which takes the keyboard at once (as in the app)
  if (kind === 'web' || kind === 'ndi') setTimeout(() => { const f = document.querySelector(`[data-c="edIn:${kind === 'web' ? 'url' : 'source'}"]`); if (f) f.focus(); });
}
A.edPick = ([id], el, ev) => { state.tsel = null; if (ev && ev.shiftKey) state.sels.includes(id) ? state.sels.splice(state.sels.indexOf(id), 1) : state.sels.push(id); else state.sels = [id]; const o = edPicked(edTarget())[0]; if (o && !['Box', 'Animation'].includes(state.itab)) state.itab = OWN_TAB[o.kind] || 'Box'; render(); };      // Box and Animation stay open from one object to the next
A.edObjToggle = ([prop, id]) => mutate(() => { const o = byId(edTarget().holder.objects, id); o[prop] = !o[prop]; });
A.edObj = ([what]) => {
  const t = edTarget(), picked = edPicked(t); if (!picked.length) return;
  if (what === 'rename') return ask('Rename object', 'Name', picked[0].name, v => mutate(() => { edPicked(edTarget())[0].name = v; }));
  if (what === 'copy') { state.clip = { type: 'objects', objects: clone(picked), eff: clone(edEff(t).filter(e => state.sels.includes(e.id))) }; return toast(`${picked.length} object${picked.length > 1 ? 's' : ''} copied`); }
  mutate(() => {
    const obs = edTarget().holder.objects, sel = edPicked(edTarget());
    for (const o of sel) { const n = obs.indexOf(o);
      if (what === 'del') obs.splice(n, 1);
      if (what === 'front' && n < obs.length - 1) { obs.splice(n, 1); obs.splice(n + 1, 0, o); }
      if (what === 'back' && n > 0) { obs.splice(n, 1); obs.splice(n - 1, 0, o); } }
    if (what === 'del') state.sels = [];
    if (what === 'dup') state.sels = sel.map(o => { const e = edEff(t).find(x => x.id === o.id), c = clone(o); c.id = newId('o'); c.name += ' copy'; delete c.role; c.frame = { ...e.frame, x: e.frame.x + 40, y: e.frame.y + 40 }; if (o.kind === 'text') c.style = { ...e.style }; obs.push(c); return c.id; });
  });
};
A.edPaste = () => { if (!state.clip || state.clip.type !== 'objects') return; mutate(() => { const obs = edTarget().holder.objects; state.sels = state.clip.objects.map((o, n) => { const e = state.clip.eff[n], c = clone(o); c.id = newId('o'); delete c.role; c.frame = { ...e.frame, x: e.frame.x + 40, y: e.frame.y + 40 }; if (c.kind === 'text') c.style = { ...e.style }; obs.push(c); return c.id; }); }); };
A.edAlign = ([how]) => {
  const t = edTarget(), eff = edEff(t).filter(e => state.sels.includes(e.id)); if (!eff.length) return;
  const many = eff.length > 1, L = many ? Math.min(...eff.map(e => e.frame.x)) : 0, R = many ? Math.max(...eff.map(e => e.frame.x + e.frame.w)) : 1920, T = many ? Math.min(...eff.map(e => e.frame.y)) : 0, Bt = many ? Math.max(...eff.map(e => e.frame.y + e.frame.h)) : 1080;
  mutate(() => {
    const obs = edPicked(edTarget()), fr = o => eff.find(e => e.id === o.id).frame, put = (o, f) => { o.frame = { ...fr(o), ...f }; };
    if (how === 'spreadh' || how === 'spreadv') { const ax = how === 'spreadh' ? ['x', 'w'] : ['y', 'h'], sorted = [...obs].sort((a, b) => fr(a)[ax[0]] - fr(b)[ax[0]]), total = sorted.reduce((n, o) => n + fr(o)[ax[1]], 0), lo = how === 'spreadh' ? L : T, hi = how === 'spreadh' ? R : Bt, gap = (hi - lo - total) / Math.max(1, sorted.length - 1); let at = lo;
      sorted.forEach(o => { put(o, { [ax[0]]: Math.round(at) }); at += fr(o)[ax[1]] + gap; }); return; }
    obs.forEach(o => { const f = fr(o);
      if (how === 'left') put(o, { x: L }); if (how === 'right') put(o, { x: R - f.w }); if (how === 'center') put(o, { x: Math.round((L + R) / 2 - f.w / 2) });
      if (how === 'top') put(o, { y: T }); if (how === 'bottom') put(o, { y: Bt - f.h }); if (how === 'middle') put(o, { y: Math.round((T + Bt) / 2 - f.h / 2) }); });
  });
};

/* ───────── inspector: where the timers sit in Service ───────── */
// The inspector's tabs follow what is picked (the owner, 23 November: "instead of naming it shape … name it to something that
// makes sense"): the object's own tab first, named for what it is; then Box (where it sits, its size, the box's look, its order,
// rename, duplicate, delete); then Animation, on slides and props only. Several of one kind keep their kind's tab; several of
// different kinds share Box (and Animation).
const OWN_TAB = { text: 'Text', shape: 'Shape', image: 'Picture', video: 'Video', web: 'Web Page', ndi: 'NDI Source', mirror: 'AirPlay', screen: 'Screen' };
const inspTabs = (t, eff) => { const kinds = [...new Set(eff.map(e => e.kind))], own = kinds.length === 1 ? OWN_TAB[kinds[0]] : null;
  return [own, 'Box', t.type === 'slide' || t.type === 'prop' ? 'Animation' : null].filter(Boolean); };
function renderInspector() {
  const t = edTarget(), eff = edEff(t).filter(e => state.sels.includes(e.id)), o = eff[0];
  const none = { slide: 'Slide', template: 'Theme', prop: 'Prop', layout: 'Layout' }[t.type];
  const tabs = !o ? [none] : inspTabs(t, eff);
  if (!tabs.includes(state.itab)) state.itab = tabs[0];
  $('tabs').className = 'tabs' + (tabs.length === 1 ? ' one' : '');
  put('tabs', tabs.map(x => html`<button class="${x === state.itab ? 'on' : ''}" data-a="itab:${x}">${x}</button>`));
  const row = (label, ctl) => html`<div class="irow"><span class="cap">${label}</span><div class="ctl">${ctl}</div></div>`;
  const key = (face, on, a, title = '', mixed = false) => html`<button class="btn sq ${on ? 'onkey' : mixed ? 'mixed' : ''}" data-a="${a}" title="${mixed ? title + ': some are, some aren’t' : title}">${face}</button>`;
  // mixed: the words picked have several colours; none is ringed and the last well shows two of them
  const sw = (path, now, noneToo, mixed = null) => html`${noneToo ? html`<button class="swt none ${!now ? 'on' : ''}" data-a="edSet:${path}," title="None"></button>` : ''}${SWATCHES.map(c => html`<button class="swt ${now === c ? 'on' : ''}" style="background:${c}" data-a="edSet:${path},${c}" title="${c}"></button>`)}<label class="swt any ${now && !SWATCHES.includes(now) ? 'on' : ''}${mixed ? ' mixed' : ''}" title="${mixed ? 'Mixed colours: choose one for all' : 'Any colour'}" style="${mixed ? `background:linear-gradient(135deg, ${mixed[0]} 50%, ${mixed[1]} 50%)` : now && !SWATCHES.includes(now) ? 'background:' + now : ''}"><input type="color" data-c="edIn:${path}" value="${/^#[0-9a-f]{6}$/i.test(now || '') ? now : '#808080'}" aria-label="Any colour"></label>`;
  const sel = (path, list, now) => html`<select class="sel" data-c="edIn:${path}">${options(list, now == null ? '' : now)}</select>`;
  const num = (path, v, more = null) => html`<input class="num" type="number" data-c="edIn:${path}" value="${v}" ${more}>`;
  let body = '';
  if (!o) {
    if (t.type === 'slide') { const s = t.slide, th = themeFor(t.song);
      // Group: shown with its colour, changed from one menu (the owner, 27 November: "being able to change is good")
      body = [row('Group', html`<span class="ed-grp"><i class="dot" style="background:${groupColour(s.group || '')}"></i><span class="g">${s.group || 'None'}</span><span class="sp"></span><button class="btn quiet" data-a="menu:edGroupOf">Change…</button></span>`),
        row('Label', html`<select class="sel" data-c="edSlide:label">${options([['', 'None'], ...new Set([...LABELS, s.label].filter(Boolean))], s.label)}</select>`),
        row('Template', html`<select class="sel" data-c="edSlide:template">${options([['', 'Usual (the theme picks)'], ...th.templates.filter(x => x.for !== 'bible').map(x => [x.id, x.name])], s.template || '')}</select>`),
        row('Go to next', html`<select class="sel" data-c="edSlide:advance">${options([0, 3, 5, 8, 15, 30].map(n => [n, n ? `After ${n} seconds` : 'Off']), s.advance || 0)}</select>`),
        html`<div class="hint">Words take their place and look from the theme’s template until a box is moved or restyled here. Pick an object to change it.</div>
        <button class="btn" data-a="edThemeOf" style="justify-self:start">Edit this slide’s template: ${themeFor(t.song).name} · ${templateFor(s, t.song, 'songs').name}</button>`];
    }
    if (t.type === 'template') body = [row('Used for', html`<select class="sel" data-c="tplFor">${options([['songs', 'Songs'], ['bible', 'Bible'], ['both', 'Both'], ['none', 'Nothing by itself']], t.tpl.for)}</select>`),
      row('Behind', SWATCHES.map(c => html`<button class="swt ${t.theme.bg === c ? 'on' : ''}" style="background:${c}" data-a="thSet:bg,${c}"></button>`)),
      row('Picture', html`<select class="sel" data-c="thPicture">${options([['', 'None'], ...DOC.media.filter(m => !m.video).map(m => [m.id, m.name])], t.theme.picture || '')}</select>`),
      t.tpl.for === 'bible' ? '' : row('Song end', html`<span class="ed-grp"><span class="g em-now" style="${endMarkOf(t.theme).color ? 'color:' + endMarkOf(t.theme).color : ''}">${endMarkText(endMarkOf(t.theme))}</span><span class="sp"></span><button class="btn quiet" data-a="endLook:${t.theme.id}">Change…</button></span>`),
      html`<div class="hint">The colour and picture show behind every slide of this theme while no media is on. A template’s boxes say where each kind of words goes; its shapes and pictures are drawn behind the words.</div>`];
    if (t.type === 'prop' && !t.prop) body = '';
    else if (t.type === 'prop') body = [row('Clears', html`<select class="sel" data-c="propClears:${t.prop.id}">${options([0, 10, 30, 60].map(n => [n, n ? `After ${n} seconds` : 'Never']), t.prop.clears || 0)}</select>`), html`<div class="hint">A prop stays over the slides until it is taken off. Make it here like a slide.</div>`];
    if (t.type === 'layout') body = html`<div class="hint">Each box shows something live: the words on screen, the next slide, the clock, a timer, the notes. Add more from Add › Linked Text. Screens using this layout: ${DOC.screens.filter(s => s.layout === t.layout.id).map(s => s.name).join(', ') || 'none'}.</div>`;
  } else if (state.itab === 'Text') { const s = o.style, wn = wordsNow(o), w = wn.w, v = wn.sum, mx = p => v[p] === MIXED;
    const said = w ? wn.text.slice(w.from, w.to).replace(/\s+/g, ' ').trim() : '', quote = said.length > 26 ? said.slice(0, 25).trimEnd() + '…' : said;
    // The line that says what the four rows under it change: the words picked, or the whole box (and then every word in it).
    const scope = (label, note) => html`<div class="iscope"><span class="cap">${label}</span>${note ? html`<span class="sub">${note}</span>` : ''}</div>`;
    // ---- The Text tab redrawn (a proposal behind state.inspNew; ?demo=textnew): the app's whole set of controls, with what
    // is set once and left alone opening from a ⋯ key on its own row. Opening one lays a small panel OVER the rows under it;
    // no row moves or changes size (the owner's rule), and the panel closes on a click outside it or Esc.
    if (state.inspNew !== false) { const d = (k, v) => s[k] == null ? v : s[k], open = n => state.ipop === n;
      const more = (n, title, set) => html`<button class="btn sq imore ${open(n) ? 'onkey' : ''} ${set ? 'set' : ''}" data-a="ipop:${n}" aria-expanded="${open(n)}" title="${title}${set ? ' (changed)' : ''}">⋯</button>`;
      const pop = (n, title, rows, up) => open(n) ? html`<div class="ipop ${up ? 'up' : ''}" role="group" aria-label="${title}"><div class="ipop-h"><span class="cap">${title}</span><button class="iconbtn" data-a="ipop:${n}" aria-label="Close">${I.x}</button></div>${rows}</div>` : '';
      const prow = (label, ctl) => html`<div class="irow"><span class="cap">${label}</span><div class="ctl">${ctl}</div></div>`;
      const mini = (label, path, v, moreAttrs = null) => html`<label class="ed-mini">${label}${num(path, v, moreAttrs)}</label>`;
      const split = (label, on, path, n, title, set) => html`<span class="isplit"><button class="btn ${on ? 'onkey' : ''}" data-a="edToggle:${path}">${label}</button>${more(n, title, set)}</span>`;
      const rowp = (label, ctl, p) => html`<div class="irow ${p ? 'haspop' : ''}"><span class="cap">${label}</span><div class="ctl">${ctl}</div>${p || ''}</div>`;
      const grad = d('gradKind', ''), marg = ['L', 'T', 'R', 'B'].map(k => d('margin' + k, s.margin || 0));
      body = [scope(w ? 'Selected words' : eff.length > 1 ? `${eff.length} boxes` : 'The whole box', w ? `“${quote}”` : eff.length > 1 || o.linked ? '' : 'Select words in it to change only them'),
        row('Font', [html`<button class="btn ed-font ${mx('font') ? 'mixed' : ''}" data-a="fontSheet" style="${mx('font') ? '' : 'font-family:' + FONTS[v.font]}">${mx('font') ? 'Mixed' : v.font}</button>`, html`<select class="sel iweight" data-c="edIn:style.weight" aria-label="Weight">${options(['Regular', 'Medium', 'Semibold', 'Bold'], d('weight', v.bold === true ? 'Bold' : 'Regular'))}</select>`]),
        row('Size', [num('style.size', mx('size') ? '' : v.size, { min: '8', max: '400', placeholder: mx('size') ? 'Mixed' : null, class: mx('size') ? 'num mixed' : null, 'aria-label': 'Size' }), key('A−', false, 'edBump:style.size,-4', 'Smaller'), key('A+', false, 'edBump:style.size,4', 'Bigger')]),
        row('Style', [key('B', v.bold === true, 'edToggle:style.bold', 'Bold (⌘B)', mx('bold')), key(html`<i>I</i>`, v.italic === true, 'edToggle:style.italic', 'Italic (⌘I)', mx('italic')), key(html`<u>U</u>`, v.underline === true, 'edToggle:style.underline', 'Underlined (⌘U)', mx('underline')), key(html`<s>S</s>`, v.strike === true, 'edToggle:style.strike', 'Struck through', mx('strike'))]),
        // Colour: the swatches, any colour, and last a swatch that is a gradient: it opens the gradient's panel and is ringed while a gradient is on
        rowp('Colour', [sw('style.color', mx('color') || grad ? null : v.color, false, mx('color') ? v.colors.slice(0, 2) : null), html`<button class="swt grad ${grad ? 'on' : ''} ${open('gradient') ? 'open' : ''}" data-a="ipop:gradient" aria-expanded="${open('gradient')}" title="Gradient…" style="${grad ? `background:linear-gradient(${grad === 'angle' ? d('gradAngle', 90) : 180}deg, ${v.color || '#fff'}, ${d('gradTo', '#000000')})` : ''}"></button>`],
          pop('gradient', 'Gradient', [prow('Kind', sel('style.gradKind', [['', 'None: one colour'], ['linear', 'Top to bottom'], ['angle', 'At an angle']], grad)), prow('Angle', [num('style.gradAngle', d('gradAngle', 90), { step: '15', disabled: grad !== 'angle' }), html`<span class="sub">degrees</span>`]), prow('To', html`<span class="iswatches ${grad ? '' : 'off'}">${sw('style.gradTo', d('gradTo', '#000000'), false)}</span>`)])),
        w ? scope('The whole box', '') : '',
        row('Align', [['left', 'center', 'right'].map(a => key(I[a], s.align === a, `edSet:style.align,${a}`, a)), html`<i class="rule"></i>`, ['top', 'middle', 'bottom'].map(a => key(I[a], s.valign === a, `edSet:style.valign,${a}`, a))]),
        rowp('Effects', [split('Outline', !!s.stroke, 'style.stroke', 'outline', 'Outline: width and colour', false), split('Shadow', !!s.shadow, 'style.shadow', 'shadow', 'Shadow: angle, offset, blur, opacity and colour', false)],
          [pop('outline', 'Outline', [prow('Width', [num('style.strokeWidth', d('strokeWidth', 2), { min: '0', max: '20', step: '0.5' }), html`<span class="sub">points</span>`]), prow('Colour', html`<span class="iswatches">${sw('style.strokeColor', d('strokeColor', '#000000'), false)}</span>`), s.stroke ? '' : html`<p class="ipop-n">Outline is off. Its look is kept for when it is on.</p>`]),
           pop('shadow', 'Shadow', [prow('Throw', html`${mini('Angle', 'style.shadowAngle', s.shadowAngle, { step: '15' })}${mini('Offset', 'style.shadowOffset', s.shadowOffset, { min: '0' })}${mini('Blur', 'style.shadowBlur', s.shadowBlur, { min: '0' })}`), prow('Opacity', html`<input type="range" min="0" max="1" step="0.05" value="${d('shadowOpacity', .3)}" data-c="edIn:style.shadowOpacity" aria-label="Shadow opacity" style="flex:1"><span class="ipct">${Math.round(d('shadowOpacity', .3) * 100)}%</span>`), prow('Colour', html`<span class="iswatches">${sw('style.shadowColor', d('shadowColor', '#000000'), false)}</span>`), s.shadow ? '' : html`<p class="ipop-n">Shadow is off. Its look is kept for when it is on.</p>`])]),
        rowp('Spacing', [mini('Letters', 'style.spacing', s.spacing, { step: '1' }), mini('Lines', 'style.lineHeight', s.lineHeight, { step: '0.05', min: '0.8', max: '3' }), html`<span class="sp"></span>`, more('spacing', 'Margins and more spacing', marg.some(Boolean) || !!d('paraSpace', 0) || !!d('baseline', 0))],
          pop('spacing', 'Margins and spacing', [prow('Margins', html`<div class="num4">${['Left', 'Top', 'Right', 'Bottom'].map((n, i) => html`<label>${n}${num('style.margin' + 'LTRB'[i], marg[i], { min: '0', max: '300', step: '10' })}</label>`)}</div>`), prow('Spacing', html`${mini('Paragraph', 'style.paraSpace', d('paraSpace', 0), { min: '0', step: '2' })}${mini('Baseline', 'style.baseline', d('baseline', 0), { step: '1' })}`), html`<div class="ipop-f"><button class="btn" data-a="edSpacingReset">Reset Spacing</button></div>`], true)),
        row('Fitting', sel('style.scaling', ['None', 'Text down', 'Text up', 'Text up or down', 'Box up or down'], s.scaling)),
        rowp('Words', [sel('style.caps', [['none', 'As typed'], ['upper', 'ALL CAPITALS'], ['lower', 'all small'], ['title', 'Each Word'], ['titlecase', 'Like a Title']], s.caps), more('lines', 'Lines: breaks, bullets, scrolling, what the colour behind covers', (s.bullets && s.bullets !== 'none') || (s.scroll && s.scroll !== 'none') || d('breaks', 'none') !== 'none' || d('covers', 'lines') !== 'lines')],
          pop('lines', 'Lines', [prow('Breaks', sel('style.breaks', [['none', 'As typed'], ['join', 'Run together'], ['slash', 'Run together, with / between lines'], ['word', 'A word on each line'], ['letter', 'A letter on each line']], d('breaks', 'none'))), prow('Bullets', sel('style.bullets', [['none', 'Plain'], ['bullets', 'Bullets'], ['numbers', 'Numbers']], s.bullets)), prow('Scroll', sel('style.scroll', [['none', 'Still'], ['left', 'Scrolls left'], ['right', 'Scrolls right'], ['up', 'Scrolls up'], ['down', 'Scrolls down']], s.scroll)), prow('Behind', sel('style.covers', [['lines', 'Covers the lines only'], ['box', 'Covers the whole box']], d('covers', 'lines')))], true)),
        // one place for a text box's background (the owner, 28 November: "b"): its colour here, and its gradient from the last swatch
        rowp('Behind', html`<span class="ifill">${sw('style.bg', s.bg, true)}<button class="swt grad ${o.gradient ? 'on' : ''} ${open('boxgrad') ? 'open' : ''}" data-a="ipop:boxgrad" aria-expanded="${open('boxgrad')}" title="Gradient${o.gradient ? ' (on)' : ''}"></button></span>`,
          pop('boxgrad', 'Gradient', [prow('Kind', html`<select class="sel" data-c="edIn:gradient.kind">${options([['', 'None'], ['linear', 'Linear'], ['radial', 'Radial']], o.gradient ? o.gradient.kind : '')}</select>`), o.gradient && o.gradient.kind === 'linear' ? prow('Angle', [num('gradient.angle', o.gradient.angle, { step: '15' }), html`<span class="sub">degrees</span>`]) : '', o.gradient ? prow('To', sw('gradient.to', o.gradient.to)) : ''], true)),
        row('Shows', html`<select class="sel" data-c="edIn:linked">${options([['', 'Its own words'], ...Object.entries(LINKS)], o.linked || '')}</select>${o.linked === 'timer' ? html`<select class="sel" data-c="edIn:timer">${options(DOC.timers.map(x => x.name), o.timer)}</select>` : ''}`),
        t.type === 'template' ? row('Holds', html`<select class="sel" data-c="edIn:role">${options(['main', 'translation', 'verse1', 'ref1', 'verse2', 'ref2'], o.role || 'main')}</select>`) : '',
        html`<div class="ctl istyle"><button class="btn" data-a="edStyle:copy">Copy Style</button><button class="btn" data-a="edStyle:paste">Paste Style</button><span class="sp"></span><button class="btn sq imore" data-a="menu:edStyleMore" title="More: back to the theme, clear word styles">⋯</button></div>`];
    } else
    body = [scope(w ? 'Selected words' : eff.length > 1 ? `${eff.length} boxes` : 'The whole box', w ? `“${quote}”` : eff.length > 1 || o.linked ? '' : 'Select words in it to change only them'),
      row('Font', html`<button class="btn ed-font ${mx('font') ? 'mixed' : ''}" data-a="fontSheet" style="${mx('font') ? '' : 'font-family:' + FONTS[v.font]}">${mx('font') ? 'Mixed' : v.font}</button>`),
      row('Size', [num('style.size', mx('size') ? '' : v.size, { min: '8', max: '400', placeholder: mx('size') ? 'Mixed' : null, class: mx('size') ? 'num mixed' : null, 'aria-label': 'Size' }), key('A−', false, 'edBump:style.size,-4', 'Smaller'), key('A+', false, 'edBump:style.size,4', 'Bigger')]),
      row('Style', [key('B', v.bold === true, 'edToggle:style.bold', 'Bold (⌘B)', mx('bold')), key(html`<i>I</i>`, v.italic === true, 'edToggle:style.italic', 'Italic (⌘I)', mx('italic')), key(html`<u>U</u>`, v.underline === true, 'edToggle:style.underline', 'Underlined (⌘U)', mx('underline')), key(html`<s>S</s>`, v.strike === true, 'edToggle:style.strike', 'Struck through', mx('strike'))]),
      row('Colour', sw('style.color', mx('color') ? null : v.color, false, mx('color') ? v.colors.slice(0, 2) : null)),
      w ? scope('The whole box', '') : '',
      row('Align', [['left', 'center', 'right'].map(a => key(I[a], s.align === a, `edSet:style.align,${a}`, a)), html`<i class="rule"></i>`, ['top', 'middle', 'bottom'].map(a => key(I[a], s.valign === a, `edSet:style.valign,${a}`, a))]),
      row('Effects', html`<button class="btn ${s.stroke ? 'onkey' : ''}" data-a="edToggle:style.stroke">Outline</button><button class="btn ${s.shadow ? 'onkey' : ''}" data-a="edToggle:style.shadow">Shadow</button>`),
      // the row stays when Shadow is off, greyed, so nothing under it jumps (the owner's rule: nothing moves on a click)
      row('Shadow', html`<span class="ed-shrow ${s.shadow ? '' : 'off'}" title="${s.shadow ? '' : 'Shadow is off'}"><label class="ed-mini">Angle${num('style.shadowAngle', s.shadowAngle, { step: '15', disabled: !s.shadow })}</label><label class="ed-mini">Offset${num('style.shadowOffset', s.shadowOffset, { min: '0', disabled: !s.shadow })}</label><label class="ed-mini">Blur${num('style.shadowBlur', s.shadowBlur, { min: '0', disabled: !s.shadow })}</label></span>`),
      row('Margins', [num('style.margin', s.margin, { min: '0', max: '300', step: '10' }), html`<span class="sub">inside the box</span>`]),
      row('Spacing', html`<label class="ed-mini">Letters${num('style.spacing', s.spacing, { step: '1' })}</label><label class="ed-mini">Lines${num('style.lineHeight', s.lineHeight, { step: '0.05', min: '0.8', max: '3' })}</label>`),
      row('Capitals', sel('style.caps', [['none', 'As typed'], ['upper', 'ALL CAPITALS'], ['lower', 'all small'], ['title', 'Each Word']], s.caps)),
      row('Fitting', sel('style.scaling', ['None', 'Text down', 'Text up', 'Text up or down', 'Box up or down'], s.scaling)),
      row('Lines', [sel('style.bullets', [['none', 'Plain'], ['bullets', 'Bullets'], ['numbers', 'Numbers']], s.bullets), sel('style.scroll', [['none', 'Still'], ['left', 'Scrolls left'], ['right', 'Scrolls right'], ['up', 'Scrolls up'], ['down', 'Scrolls down']], s.scroll)]),
      row('Behind', sw('style.bg', s.bg, true)),
      row('Shows', html`<select class="sel" data-c="edIn:linked">${options([['', 'Its own words'], ...Object.entries(LINKS)], o.linked || '')}</select>${o.linked === 'timer' ? html`<select class="sel" data-c="edIn:timer">${options(DOC.timers.map(x => x.name), o.timer)}</select>` : ''}`),
      t.type === 'template' ? row('Holds', html`<select class="sel" data-c="edIn:role">${options([['', 'Nothing (just text)'], 'main', 'translation', 'verse1', 'ref1', 'verse2', 'ref2'], o.role || '')}</select>`) : '',
      html`<div class="ctl"><button class="btn" data-a="edStyle:copy">Copy style</button><button class="btn" data-a="edStyle:paste">Paste style</button>${t.type === 'slide' && o.role ? html`<button class="btn" data-a="edStyle:theme" title="Let the theme decide the box’s look and place again; words styled in it keep their own">Back to theme</button>` : ''}${o.spans && o.spans.length && !o.linked ? html`<button class="btn" data-a="edStyle:plain" title="Every word takes the box’s look again">Clear word styles</button>` : ''}</div>`];
  } else if (state.itab === 'Box') { const f = o.frame, g = o.gradient, st = o.stroke || { w: 0, color: '#ffffff' }, kinds = [...new Set(eff.map(e => e.kind))], words = kinds.every(k => k === 'text');
    const what = { text: 'text box', shape: 'shape', image: 'picture', video: 'video', web: 'web page', ndi: 'NDI source', screen: 'screen picture' };
    body = [eff.length > 1 ? html`<div class="iscope"><span class="cap">${eff.length} objects</span><span class="sub">${kinds.map(k => what[k] || k).join(', ')}</span></div>` : '',
      row('Place', html`<div class="num4">${['x', 'y', 'w', 'h'].map(p => html`<label>${p.toUpperCase()}${num('frame.' + p, Math.round(f[p]))}</label>`)}</div>`),
      row('Arrange', [['left', 'center', 'right', 'top', 'middle', 'bottom'].map(a => key(I[a], false, `edAlign:${a}`, `Align ${a}${eff.length > 1 ? '' : ' on the slide'}`)), eff.length > 2 ? html`<button class="btn" data-a="edAlign:spreadh">Spread ↔</button><button class="btn" data-a="edAlign:spreadv">Spread ↕</button>` : '']),
      row('Rotate', [num('rotation', o.rotation || 0, { step: '5', min: '-180', max: '180' }), html`<span class="sub">degrees</span>`]),
      row('Opacity', html`<input type="range" min="0" max="1" step="0.05" value="${o.opacity == null ? 1 : o.opacity}" data-c="edIn:opacity" aria-label="Opacity" style="flex:1">`),
      words ? [row('Fill', sw('fill', o.fill, true)), row('Gradient', html`<select class="sel" data-c="edIn:gradient.kind">${options([['', 'None'], ['linear', 'Linear'], ['radial', 'Radial']], g ? g.kind : '')}</select>${g && g.kind === 'linear' ? num('gradient.angle', g.angle, { step: '15' }) : ''}`), g ? row('To', sw('gradient.to', g.to)) : ''] : '',
      kinds.includes('shape') ? '' : row('Outline', [num('stroke.w', st.w, { min: '0', max: '60' }), SWATCHES.slice(0, 5).map(c => html`<button class="swt ${st.color === c ? 'on' : ''}" style="background:${c}" data-a="edSet:stroke.color,${c}"></button>`)]),
      row('Effects', html`<button class="btn ${o.shadow ? 'onkey' : ''}" data-a="edToggle:shadow">Shadow</button><button class="btn ${o.flipH ? 'onkey' : ''}" data-a="edToggle:flipH">Flip ↔</button><button class="btn ${o.flipV ? 'onkey' : ''}" data-a="edToggle:flipV">Flip ↕</button>`),
      row('Order', html`<button class="btn" data-a="edObj:front">Forward</button><button class="btn" data-a="edObj:back">Back</button>`),
      row('Object', html`<button class="btn" data-a="edObj:rename">Rename</button><button class="btn" data-a="edObj:dup">Duplicate</button><button class="btn" data-a="edObj:del">Delete</button>`)];
    // The Box tab, redrawn to the Text tab's pattern (28 November; ?boxold=1 shows the rows above for comparison): what is set
    // once opens from a key on its row as a small panel over the rows; no row moves; the two flips sit with Rotate; Opacity
    // reads its number; Outline is no longer a row of its own; a text box's fill and gradient are on the Text tab only.
    if (state.boxNew !== false) { const open = n => state.ipop === n, pct = Math.round((o.opacity == null ? 1 : o.opacity) * 100), media = kinds.some(k => k !== 'text' && k !== 'shape');
      const more = (n, title, set) => html`<button class="btn sq imore ${open(n) ? 'onkey' : ''} ${set ? 'set' : ''}" data-a="ipop:${n}" aria-expanded="${open(n)}" title="${title}${set ? ' (changed)' : ''}">⋯</button>`;
      const pop = (n, title, rows, up) => open(n) ? html`<div class="ipop ${up ? 'up' : ''}" role="group" aria-label="${title}"><div class="ipop-h"><span class="cap">${title}</span><button class="iconbtn" data-a="ipop:${n}" aria-label="Close">${I.x}</button></div>${rows}</div>` : '';
      const prow = (label, ctl) => html`<div class="irow"><span class="cap">${label}</span><div class="ctl">${ctl}</div></div>`;
      const rowp = (label, ctl, p) => html`<div class="irow ${p ? 'haspop' : ''}"><span class="cap">${label}</span><div class="ctl">${ctl}</div>${p || ''}</div>`;
      body = [eff.length > 1 ? html`<div class="iscope"><span class="cap">${eff.length} objects</span><span class="sub">${kinds.map(k => what[k] || k).join(', ')}</span></div>` : '',
        row('Place', html`<div class="num4">${['x', 'y', 'w', 'h'].map(p => html`<label>${p.toUpperCase()}${num('frame.' + p, Math.round(f[p]))}</label>`)}</div>`),
        row('Align', [['left', 'center', 'right', 'top', 'middle', 'bottom'].map(a => key(I[a], false, `edAlign:${a}`, `Align ${a}${eff.length > 1 ? '' : ' on the slide'}`)), eff.length > 2 ? html`<button class="btn" data-a="edAlign:spreadh">Spread ↔</button><button class="btn" data-a="edAlign:spreadv">Spread ↕</button>` : '']),
        row('Rotate', [num('rotation', o.rotation || 0, { step: '5', min: '-180', max: '180' }), html`<span class="sub ideg">°</span>`, key('↔', !!o.flipH, 'edToggle:flipH', 'Flip left to right'), key('↕', !!o.flipV, 'edToggle:flipV', 'Flip top to bottom')]),
        row('Opacity', [html`<input type="range" min="0" max="1" step="0.05" value="${o.opacity == null ? 1 : o.opacity}" data-c="edIn:opacity" aria-label="Opacity" style="flex:1">`, html`<span class="iread mono">${pct}%</span>`]),
        rowp('Effects', [kinds.includes('shape') ? '' : html`<span class="isplit"><button class="btn ${st.w > 0 ? 'onkey' : ''}" data-a="edBump:stroke.w,${st.w > 0 ? -st.w : 4}">Outline</button>${more('boxoutline', 'Outline', st.w > 0)}</span>`, html`<button class="btn ${o.shadow ? 'onkey' : ''}" data-a="edToggle:shadow">Shadow</button>`],
          pop('boxoutline', 'Outline', [prow('Width', [num('stroke.w', st.w, { min: '0', max: '60' }), html`<span class="sub">points</span>`]), prow('Colour', SWATCHES.slice(0, 9).map(c => html`<button class="swt ${st.color === c ? 'on' : ''}" style="background:${c}" data-a="edSet:stroke.color,${c}"></button>`))])),
        row('Order', html`<button class="btn" data-a="edObj:front">Forward</button><button class="btn" data-a="edObj:back">Back</button>`),
        row('Object', html`<button class="btn" data-a="edObj:rename">Rename</button><button class="btn" data-a="edObj:dup">Duplicate</button><button class="btn" data-a="edObj:del">Delete</button>`)]; }
  } else if (state.itab !== 'Animation') { const g = o.gradient, st = o.stroke || { w: 0, color: '#ffffff' }, m = (o.kind === 'image' || o.kind === 'video') && mediaById(o.media);      // the object's own tab
    body = o.kind === 'shape' ? [row('Shape', sel('shape', Object.entries(SHAPES), o.shape)), row('Fill', sw('fill', o.fill, true)), row('Gradient', html`<select class="sel" data-c="edIn:gradient.kind">${options([['', 'None'], ['linear', 'Linear'], ['radial', 'Radial']], g ? g.kind : '')}</select>${g && g.kind === 'linear' ? num('gradient.angle', g.angle, { step: '15' }) : ''}`), g ? row('To', sw('gradient.to', g.to)) : '',
        row('Outline', [num('stroke.w', st.w, { min: '0', max: '60' }), SWATCHES.slice(0, 5).map(c => html`<button class="swt ${st.color === c ? 'on' : ''}" style="background:${c}" data-a="edSet:stroke.color,${c}"></button>`)])]
      : o.kind === 'image' || o.kind === 'video' ? [row('File', html`<span class="ed-file" title="${m ? m.name : ''}">${m ? m.name : 'Gone from the media bin'}</span>`), row('Fits', sel('scaling', ['Fit', 'Fill', 'Stretch'], o.scaling || 'Fill')),
        o.kind === 'video' ? html`<p class="ed-line">It plays from the start while the slide is on screen.</p>` : '']
      : o.kind === 'mirror' ? [html`<p class="ed-line ${mirrorSet().on ? '' : 'care'}">${!mirrorSet().on ? 'AirPlay is switched off. Switch it on in Settings › AirPlay.' : state.mirrorDevice ? `${state.mirrorDevice} is showing its screen. It shows here, live, while the slide is on screen.` : `Nobody is showing a screen yet. On the iPhone or iPad, open Control Centre, tap Screen Mirroring and choose ${mirrorSet().name}.`}</p>`,
        row('Fits', sel('scaling', ['Fit', 'Fill', 'Stretch'], o.scaling || 'Fit'))]
      : o.kind === 'ndi' ? [row('Source', html`<select class="sel" data-c="edIn:source">${options([['', ndiState() === 'none' ? 'NDI isn’t installed' : ndiState() === 'found' && NDI_SOURCES.some(n => !n.own) ? 'Choose a source…' : 'Looking…'], ...(ndiState() === 'found' ? NDI_SOURCES.filter(n => !n.own).map(n => [n.id, `${n.name} · ${n.host}`]) : []), ...(o.source && !ndiHere(o.source) ? [[o.source, `${ndiSource(o.source) ? ndiSource(o.source).name : o.source} · not sending`]] : [])], o.source || '')}</select><button class="btn" data-a="ndiLook" title="Look for NDI sources again">Look again</button>`),
        html`<p class="ed-line ${o.source && !ndiHere(o.source) && ndiState() !== 'none' ? 'care' : ''}">${ndiLine(o)}</p>${ndiState() === 'none' ? html`<p class="ed-line"><button class="btn" data-a="ndiIn:open">Install NDI…</button></p>` : ''}`,
        row('Fits', sel('scaling', ['Fit', 'Fill', 'Stretch'], o.scaling || 'Fit')),
        row('Quality', html`${sel('quality', ['Full', 'Light'], o.quality || 'Full')}<span class="sub">Light takes the sender’s smaller picture</span>`),
        row('Sound', html`<select class="sel" data-c="edIn:sound" disabled>${options(['Off'], 'Off')}</select><span class="sub">Sound comes later</span>`)]      // as the app has it (de5bc10): no way yet to take NDI's sound
      : o.kind === 'web' ? [row('Address', html`<input class="field" data-c="edIn:url" placeholder="https://…" value="${o.url == null ? '' : o.url}">`),
        html`<p class="ed-line ${o.url && !/^https:\/\//.test(o.url) ? 'care' : ''}">${o.url && !/^https:\/\//.test(o.url) ? 'Only web pages whose address starts with https:// can be shown.' : 'The page shows, live, while the slide is on screen.'}</p>`]
      : o.kind === 'screen' ? [row('Shows', html`<select class="sel" data-c="edIn:source">${options([['main', 'Audience screens (main)'], ...DOC.screens.filter(x => x.kind === 'Audience').map(x => [x.id, x.name])], o.source)}</select>`), html`<p class="ed-line">A live picture of that screen, for the stage.</p>`]
      : '';
  } else { const b = { in: 'None', from: 'Left', when: 'With the slide', delay: 0, out: 'None', byPara: false, ...(o.build || {}) };
    body = [row('Comes on', [sel('build.in', ['None', 'Dissolve', 'Fly In', 'Zoom'], b.in), b.in === 'Fly In' ? sel('build.from', ['Left', 'Right', 'Top', 'Bottom'], b.from) : '']),
      row('When', sel('build.when', ['With the slide', 'On a click of Next'], b.when)), row('Delay', [num('build.delay', b.delay, { min: '0', max: '10', step: '0.5' }), html`<span class="sub">seconds</span>`]),
      row('Goes off', sel('build.out', ['None', 'Dissolve', 'Fly Out', 'Zoom'], b.out)),
      o.kind === 'text' ? row('Text', html`<button class="btn ${b.byPara ? 'onkey' : ''}" data-a="edToggle:build.byPara">By paragraph</button>`) : '',
      html`<div class="hint">Next sets a slide’s click builds going in order before it moves on; Previous takes them back. They play in the preview on the right when the slide goes up.</div>`];
    // The Animation tab, redrawn to the Text tab's pattern (28 November; ?animold=1 shows the rows above). The app's tab kept
    // every row in place and greyed more than half of them for a box with no builds. Here a box has two rows, how it comes on
    // and how it goes off, each with one line saying what will happen; the rest opens from ⋯ as a small panel over the rows.
    if (state.animNew !== false) { const open = n => state.ipop === n, isText = o.kind === 'text', B = { secs: 0.5, outSecs: 0.5, outDelay: 0, to: 'Left', ...b }, inOn = B.in !== 'None', outOn = B.out !== 'None';
      const more = (n, title, on) => html`<button class="btn sq imore ${open(n) ? 'onkey' : ''}" data-a="ipop:${n}" aria-expanded="${open(n)}" ${{ disabled: !on, title: on ? title : 'Choose an effect first' }}>⋯</button>`;
      const pop = (n, title, rows) => open(n) ? html`<div class="ipop" role="group" aria-label="${title}"><div class="ipop-h"><span class="cap">${title}</span><button class="iconbtn" data-a="ipop:${n}" aria-label="Close">${I.x}</button></div>${rows}</div>` : '';
      const prow = (label, ctl) => html`<div class="irow"><span class="cap">${label}</span><div class="ctl">${ctl}</div></div>`;
      const rowp = (label, ctl, p) => html`<div class="irow ${p ? 'haspop' : ''}"><span class="cap">${label}</span><div class="ctl">${ctl}</div>${p || ''}</div>`;
      const says = t => html`<div class="irow isay"><span class="cap"></span><div class="ctl sub">${t}</div></div>`, secs = n => `${n} second${+n === 1 ? '' : 's'}`;
      const inSays = !inOn ? 'Shows with the slide, at once.' : `${B.when === 'With the slide' ? 'With the slide' : 'On a click of Next'}${isText && B.byPara ? ', a paragraph at a time' : ''}, over ${secs(B.secs)}${+B.delay ? `, after ${secs(B.delay)}` : ''}.`;
      const outSays = !outOn ? 'Stays until the slide changes.' : `When Next is clicked, over ${secs(B.outSecs)}${+B.outDelay ? `, after ${secs(B.outDelay)}` : ''}.`;
      const eff = edEff(t), nameOf = x => (x.kind === 'text' ? String(x.text || '').split('\n')[0] : x.name) || x.name || 'A box', built = x => ({ in: 'None', when: 'With the slide', out: 'None', ...(x.build || {}) });
      const order = [...eff.filter(x => built(x).in !== 'None' && built(x).when !== 'With the slide').map(x => `${nameOf(x)}: ${built(x).in}`), ...eff.filter(x => built(x).out !== 'None').map(x => `${nameOf(x)}: ${built(x).out}`)];
      body = [rowp('Comes on', [sel('build.in', ['None', 'Dissolve', 'Fly In', 'Zoom'], B.in), more('animin', 'Comes on: when, how long, and from where', inOn)],
          pop('animin', 'Comes on', [B.in === 'Fly In' ? prow('From', sel('build.from', ['Left', 'Right', 'Top', 'Bottom'], B.from)) : '', prow('Starts', sel('build.when', ['With the slide', 'On a click of Next'], B.when)),
            prow('Lasts', [num('build.secs', B.secs, { min: '0', max: '10', step: '0.1' }), html`<span class="sub">seconds</span>`]), prow('Delay', [num('build.delay', B.delay, { min: '0', max: '30', step: '0.5' }), html`<span class="sub">seconds</span>`]),
            isText ? prow('Text', [html`<button class="btn ${B.byPara ? 'onkey' : ''}" data-a="edToggle:build.byPara">By paragraph</button>`]) : '',
            isText && B.byPara ? html`<p class="ipop-say sub">${B.when === 'With the slide' ? 'Each paragraph follows the last after its time in seconds.' : 'Each click shows the next paragraph.'}</p>` : ''])), says(inSays),
        rowp('Goes off', [sel('build.out', ['None', 'Dissolve', 'Fly Out', 'Zoom'], B.out), more('animout', 'Goes off: how long, and to where', outOn)],
          pop('animout', 'Goes off', [B.out === 'Fly Out' ? prow('To', sel('build.to', ['Left', 'Right', 'Top', 'Bottom'], B.to)) : '', prow('Lasts', [num('build.outSecs', B.outSecs, { min: '0', max: '10', step: '0.1' }), html`<span class="sub">seconds</span>`]),
            prow('Delay', [num('build.outDelay', B.outDelay, { min: '0', max: '30', step: '0.5' }), html`<span class="sub">seconds</span>`]), html`<p class="ipop-say sub">It leaves when Next is clicked.</p>`])), says(outSays),
        html`<div class="iorder"><span class="cap">Click order</span>${order.length ? html`<ol>${order.map(x => html`<li>${x}</li>`)}</ol>` : html`<p class="sub">No builds wait for a click. Next goes straight to the next slide.</p>`}</div>`]; }
  }
  // Slide notes live in one place, the foot of this column, whatever is picked (the owner, 27 November: 4A)
  put('tabbody', html`<div class="insp">${body}</div>${t.type === 'slide' ? html`<div class="insp-foot"><button class="btn quiet" data-a="edNotes" title="For the operator and the stage screen">Slide Notes</button></div>` : ''}`);
}
// The redrawn inspector's ⋯ panels: one open at a time; a click outside it or Esc closes it
A.ipop = ([n]) => { state.ipop = state.ipop === n ? null : n; render(); };
A.edSpacingReset = () => edApplyMany({ 'style.spacing': 0, 'style.lineHeight': 1.25, 'style.paraSpace': 0, 'style.baseline': 0, 'style.marginL': 0, 'style.marginT': 0, 'style.marginR': 0, 'style.marginB': 0, 'style.margin': 0 });
const edApplyMany = set => mutate(() => { const tt = edTarget(), eff = edEff(tt); edPicked(tt).forEach(o => { const e = eff.find(x => x.id === o.id); for (const [p, v] of Object.entries(set)) setProp(o, e, p, v); }); });
M.edStyleMore = () => { const t = edTarget(), o = edPicked(t)[0]; return [{ t: 'Back to the Theme', dim: !(t.type === 'slide' && o && o.role), f: () => A.edStyle(['theme']) }, { t: 'Clear Word Styles', dim: !(o && o.spans && o.spans.length && !o.linked), f: () => A.edStyle(['plain']) }]; };
document.addEventListener('pointerdown', e => { if (!state.ipop || !e.target.closest) return; if (e.target.closest('.ipop') || e.target.closest('[data-a^="ipop:"]')) return; state.ipop = null; render(); }, true);
document.addEventListener('keydown', e => { if (e.key === 'Escape' && state.ipop) { e.preventDefault(); e.stopImmediatePropagation(); state.ipop = null; render(); } }, true);
M.edGroupOf = () => { const s = edTarget().slide; return [{ head: 'This slide’s group' }, ...[...new Set([s.group, ...DOC.groups.map(g => g.name)].filter(Boolean))].map(g => ({ t: g, on: s.group === g, f: () => mutate(() => { edTarget().slide.group = g; }) }))]; };
A.edNotes = () => { const s = edTarget().slide; if (!s) return; openSheet({ title: 'Slide notes', body: html`<textarea class="field ed-notes" data-c="edSlide:notes" placeholder="For the operator and the stage screen">${s.notes}</textarea>`, buttons: [{ t: 'Done', primary: true }] }); };
A.itab = ([x]) => { state.itab = x; renderRight(); };
// One html piece, not a bare list: main.js's font search still draws #fontList from it as a string, through the bridge.
const fontNames = () => [DEF_FONT, ...Object.keys(FONTS).filter(n => n !== DEF_FONT).sort((a, b) => a.localeCompare(b))];      // the app's order: its own face first, then the computer's A–Z
const fontRows = f => { const names = fontNames().filter(n => n.toLowerCase().includes(f.toLowerCase()));
  return names.length ? html`${names.map(n => html`<button class="rowbtn" data-a="fontPick:${n}"><span class="t" style="font-family:${FONTS[n]};font-size:17px">${n}</span></button>`)}` : html`<p class="ui-p sub">No font by that name</p>`; };
A.fontSheet = () => openSheet({ title: 'Font', body: html`<input class="field" id="fontFind" data-i="fontFind" placeholder="Search fonts"><div class="ui-list" id="fontList">${fontRows('')}</div>`, buttons: [{ t: 'Cancel' }] });
A.fontPick = ([n]) => { closeSheet(); edApply('style.font', () => n); };
C.edSlide = (v, [prop]) => { if (prop === 'notes') { edTarget().slide.notes = v; return; } mutate(() => { const s = edTarget().slide; s[prop] = prop === 'advance' ? +v : v || (prop === 'template' ? null : ''); }); };
C.tplFor = v => mutate(() => { edTarget().tpl.for = v; });
A.thSet = ([prop, v]) => mutate(() => { edTarget().theme[prop] = v; });
C.thPicture = v => mutate(() => { edTarget().theme.picture = v || null; });
C.propClears = (v, [id]) => mutate(() => { byId(DOC.props, id).clears = +v; });
A.edStyle = ([what]) => {
  const t = edTarget(), e = edEff(t).find(x => state.sels.includes(x.id)); if (!e || e.kind !== 'text') return;
  if (what === 'copy') { state.clip = { type: 'style', style: clone(e.style) }; return toast('Text style copied'); }
  if (what === 'paste' && (!state.clip || state.clip.type !== 'style')) return refuse('Copy a style first');
  if (what === 'plain') { state.tsel = null; return mutate(() => edPicked(edTarget()).forEach(o => { delete o.spans; })); }
  mutate(() => edPicked(edTarget()).forEach(o => { if (what === 'theme') { delete o.style; delete o.frame; } else if (o.kind === 'text') o.style = { ...(o.style || {}), ...clone(state.clip.style) }; }));
};

/* ───────── typing in a text box: kept when the box loses focus ───────── */
// from, to: the words to pick again (after a style was set while typing); none: the caret at the end.
function startTyping(id, from, to) {
  const el = document.querySelector(`#canvas [data-tx="${CSS.escape(id)}"]`); if (!el) return;
  el.setAttribute('contenteditable', 'plaintext-only'); el.focus();
  const r = document.createRange();
  if (from == null) { r.selectNodeContents(el); r.collapse(false); }
  else { const x = typedPoint(el, from), y = typedPoint(el, to == null ? from : to); r.setStart(x[0], x[1]); r.setEnd(y[0], y[1]); }
  const s = getSelection(); s.removeAllRanges(); s.addRange(r);
}
document.addEventListener('focusout', e => {
  const el = e.target, id = el.dataset && el.dataset.tx; if (!id || !el.hasAttribute('contenteditable')) return;
  el.removeAttribute('contenteditable');
  if (drawing) return;      // taken away by a redraw: what was typed was kept just before it
  const keep = [e.relatedTarget, pointerEl].some(n => n && n.closest && n.closest('aside.right, #sheet, #menu'));      // to the inspector or its font list: the words stay picked
  if (!keep) state.tsel = null;
  if (!el.isConnected) return;
  if (el.dataset.cancel) { delete el.dataset.cancel; state.tsel = null; return render(); }      // Escape: back as it was
  const t = edTarget(), o = byId(t.holder.objects, id), ef = edEff(t).find(x => x.id === id); if (!o || !ef) return;
  const r = readTyped(el, ef.style), same = r.text === (o.text || '') && JSON.stringify(r.spans) === JSON.stringify(tidySpans(o.text || '', o.spans, ef.style));
  if (keep && state.tsel) {      // to the inspector with words selected: what was typed is kept (one Undo step) and only the slide is redrawn, with the
    // words highlighted, so the field or key being pressed stays where it is
    if (!same) { undoStack.push(JSON.stringify(DOC)); redoStack = []; foldTyped(el, t, edEff(t)); fixState(); if (state.liveEdit && edIsLive(t)) putUp(); }
    VIEWS[state.mode].centre(); fitAll($('canvas')); return;
  }
  if (same) { if (el.querySelector('.tsel')) render(); return; }
  fromField = pointerHeld && !!pointerEl && !el.contains(pointerEl);
  try { mutate(() => foldTyped(el, edTarget(), edEff(edTarget()))); } finally { fromField = false; }
});

/* ───────── picking, moving and resizing on the slide ───────── */
let drag = null;
document.addEventListener('pointerdown', e => {
  if ((state.mode !== 'edit' && state.mode !== 'themes') || state.reflow) return;
  const cv = e.target.closest && e.target.closest('#canvas'); if (!cv || e.target.isContentEditable) return;
  if (state.tsel && !typingEl()) { state.tsel = null; render(); }      // the words picked for the inspector are let go
  const hd = e.target.closest('[data-hd]'), ob = e.target.closest('[data-ob]');
  if (!ob) { if (state.sels.length) { state.sels = []; render(); } return; }
  const id = ob.dataset.ob, was = state.sels.length === 1 && state.sels[0] === id;
  if (e.shiftKey) { state.sels.includes(id) ? state.sels.splice(state.sels.indexOf(id), 1) : state.sels.push(id); render(); return; }
  if (!state.sels.includes(id)) { state.sels = [id]; const o0 = byId(edTarget().holder.objects, id); if (!['Box', 'Animation'].includes(state.itab)) state.itab = OWN_TAB[o0.kind] || 'Box'; render(); }
  const t = edTarget(), eff = edEff(t), moving = edPicked(t).filter(o => !o.locked); if (!moving.length) return;
  e.preventDefault();
  drag = { ids: moving.map(o => o.id), start: Object.fromEntries(moving.map(o => [o.id, { ...eff.find(x => x.id === o.id).frame }])), hd: hd ? hd.dataset.hd : '', x: e.clientX, y: e.clientY, k: 1920 / $('canvas').getBoundingClientRect().width, moved: false, was, id, before: JSON.stringify(DOC), now: {},
    linesX: [0, 960, 1920, ...eff.filter(x => !state.sels.includes(x.id) && !x.hidden).flatMap(x => [x.frame.x, x.frame.x + x.frame.w / 2, x.frame.x + x.frame.w])], linesY: [0, 540, 1080, ...eff.filter(x => !state.sels.includes(x.id) && !x.hidden).flatMap(x => [x.frame.y, x.frame.y + x.frame.h / 2, x.frame.y + x.frame.h])] };
});
document.addEventListener('pointermove', e => {
  if (!drag) return;
  let dx = (e.clientX - drag.x) * drag.k, dy = (e.clientY - drag.y) * drag.k;
  if (!drag.moved && Math.abs(dx) + Math.abs(dy) < 4 * drag.k) return;
  drag.moved = true;
  const snap = v => state.gridOn ? Math.round(v / 40) * 40 : Math.round(v);
  let gv = false, gh = false;
  for (const id of drag.ids) {
    let { x, y, w, h } = drag.start[id];
    if (!drag.hd) { x += dx; y += dy;
      if (drag.ids.length === 1 && !state.gridOn) {        // snap an edge or the middle to the slide's edges and middle, and to the other objects'
        const near = (edges, lines) => { let best = null; for (const [off] of edges) for (const l of lines) { const d = l - off; if (Math.abs(d) < 14 && (!best || Math.abs(d) < Math.abs(best.d))) best = { d, l }; } return best; };
        const sx = near([[x], [x + w / 2], [x + w]], drag.linesX), sy = near([[y], [y + h / 2], [y + h]], drag.linesY);
        if (sx) { x += sx.d; gv = sx.l; } if (sy) { y += sy.d; gh = sy.l; } } }
    else { if (drag.hd.includes('e')) w = Math.max(40, w + dx); if (drag.hd.includes('s')) h = Math.max(40, h + dy);
      if (drag.hd.includes('w')) { const nw = Math.max(40, w - dx); x += w - nw; w = nw; } if (drag.hd.includes('n')) { const nh = Math.max(40, h - dy); y += h - nh; h = nh; } }
    const f = { x: snap(x), y: snap(y), w: snap(w), h: snap(h) }; drag.now[id] = f;
    const el = document.querySelector(`#canvas [data-ob="${id}"]`);
    if (el) Object.assign(el.style, { left: f.x / 19.2 + '%', top: f.y / 10.8 + '%', width: f.w / 19.2 + '%', height: f.h / 10.8 + '%' });
  }
  const GV = document.querySelector('.guide.v'), GH = document.querySelector('.guide.h');
  GV.classList.toggle('show', gv !== false); GH.classList.toggle('show', gh !== false); if (gv !== false) GV.style.left = gv / 19.2 + '%'; if (gh !== false) GH.style.top = gh / 10.8 + '%';
});
document.addEventListener('pointerup', () => {
  if (!drag) return;
  const d = drag; drag = null;
  if (d.moved) { undoStack.push(d.before); redoStack = []; const obs = edTarget().holder.objects; for (const id of d.ids) if (d.now[id]) byId(obs, id).frame = d.now[id]; return afterChange(); }
  const o = byId(edTarget().holder.objects, d.id);
  if (d.was && o && o.kind === 'text' && !o.linked && !d.hd) startTyping(d.id);     // a second click on a picked text box types in it
});

// Adding a version to a theme: a name (one the other themes use, so the screens switch together, or a new one) and a start:
// copies of the theme's usual song templates, Bible template, or both, to change on the canvas.
A.versionNew = () => { const th = edTarget().theme, have = DOC.versions.filter(v => th.templates.some(tp => tp.version === v.id)), others = DOC.versions.filter(v => !have.includes(v));
  const songs = th.templates.filter(tp => !tp.version && (tp.for === 'songs' || tp.for === 'both')), bible = th.templates.filter(tp => !tp.version && tp.for === 'bible');
  openSheet({ title: `Add a version to “${th.name}”`, body: html`<p class="ui-p">A version is another set of templates for a moment in the service, such as the offering, communion or a kids’ segment. Switching to it by name changes every screen whose theme has a version of that name, each in its own way; the others stay as they are.</p>
    <label class="ui-f"><span>Name</span><input class="field" id="verName" list="verNames" placeholder="${others[0] ? others[0].name : 'Offering'}" value="${others[0] ? others[0].name : ''}"><datalist id="verNames">${others.map(v => html`<option value="${v.name}"></option>`)}</datalist></label>
    ${others.length ? html`<p class="ui-p sub">${others.map(v => `“${v.name}”`).join(', ')} ${others.length === 1 ? 'is' : 'are'} in another theme: use the same name so the screens switch together.</p>` : ''}
    <div class="ui-f"><span>Start from copies of</span><label class="ui-chk"><input type="checkbox" id="verSongs" ${{ checked: !!songs.length, disabled: !songs.length }}> The song templates${songs.length ? ` (${songs.map(x => x.name).join(', ')})` : ''}</label><label class="ui-chk"><input type="checkbox" id="verBible" ${{ disabled: !bible.length }}> The Bible template${bible.length ? ` (${bible[0].name})` : ''}</label></div>
    <p class="ui-p sub">A kind it has no template for (songs or Bible) keeps the usual look while the version is on.</p>`,
    buttons: [{ t: 'Cancel' }, { t: 'Add version', primary: true, f: () => { const name = $('verName').value.trim(); if (!name) { refuse('A version needs a name'); return false; }
      const pick = [...($('verSongs').checked ? songs : []), ...($('verBible').checked ? bible : [])]; if (!pick.length) { refuse('Copy at least one template to start from'); return false; }
      let made;
      mutate(() => { let v = DOC.versions.find(x => x.name.toLowerCase() === name.toLowerCase()); if (!v) { v = { id: newId('ver'), name }; DOC.versions.push(v); }
        if (th.templates.some(tp => tp.version === v.id)) return refuse(`“${th.name}” already has the ${v.name} version`);
        const copies = pick.map(tp => { const c = clone(tp); c.id = newId('tpl'); c.version = v.id; c.objects.forEach(o => { o.id = newId('o'); }); return c; }); th.templates.push(...copies); made = copies[0]; state.themeSel.tpl = made.id; state.themeSel.ver = v.id; });
 } }] }); };
M.themeVersion = ([vid]) => { const th = edTarget().theme, v = byId(DOC.versions, vid), tps = th.templates.filter(tp => tp.version === vid);
  const copyable = th.templates.filter(tp => !tp.version && !tps.some(x => x.for === tp.for && x.name === tp.name));
  return [{ head: `The ${v.name} version` },
    { t: 'Rename…', f: () => ask('Rename version', 'Name', v.name, nv => mutate(() => { v.name = nv; }), { note: 'The name is shared: every theme’s version of this name is renamed with it.' }) },
    { t: 'Add a Copy Of', sub: copyable.length ? copyable.map(tp => ({ t: `${tp.name} (${tp.for})`, f: () => mutate(() => { const c = clone(tp); c.id = newId('tpl'); c.version = vid; c.objects.forEach(o => { o.id = newId('o'); }); th.templates.push(c); state.themeSel.tpl = c.id; }) })) : [{ t: 'Every usual template is in it already', dim: true, f: () => {} }] },
    { sep: true }, { t: `Remove It From “${th.name}”`, f: () => undoable(`Remove the ${v.name} version from “${th.name}”?`, `Its ${tps.length} template${tps.length === 1 ? '' : 's'} go. Screens using this theme keep the usual look while ${v.name} is on.`, 'Remove', () => mutate(() => {
      th.templates = th.templates.filter(tp => tp.version !== vid); state.themeSel.ver = null; if (!themesWith(vid).length) { DOC.versions = DOC.versions.filter(x => x.id !== vid); if (state.version && state.version.id === vid) state.version = null; DOC.playlists.forEach(p => p.items.forEach(it => { if (it.version === vid) { delete it.version; delete it.versionKeep; } })); } state.themeSel.tpl = null; })) }]; };

// The action rows of Edit's left column, each acting on the picture picked
const moveIn = (list, item, d, all = list) => { const i = list.indexOf(item), o = list[i + d]; if (!o) return; const a = all.indexOf(item), b = all.indexOf(o); [all[a], all[b]] = [all[b], all[a]]; };
A.edTplOp = ([what]) => { const t = edTarget(), th = t.theme, ver = state.themeSel.ver || null, set = th.templates.filter(tp => (tp.version || null) === ver), tp = t.tpl;
  // a new template starts with the open one's main box and is used By hand, so it never takes over song slides by itself (as the app has it)
  if (what === 'add') return ask('New template', 'Name', '', v => mutate(() => { const main = tp && tp.objects.find(o => o.role === 'main'), n = { id: newId('tpl'), name: v, for: 'none', objects: [main ? { ...clone(main), id: newId('o') } : box('Main', 'main', { x: 120, y: 240, w: 1680, h: 600 }, { size: 96 }, 'The words of the song')] }; if (ver) n.version = ver; th.templates.push(n); state.themeSel.tpl = n.id; }), { placeholder: 'Title slide' });
  if (what === 'dup') return mutate(() => { const c = clone(tp); c.id = newId('tpl'); c.name += ' copy'; c.objects.forEach(o => { o.id = newId('o'); }); th.templates.splice(th.templates.indexOf(tp) + 1, 0, c); state.themeSel.tpl = c.id; });
  if (what === 'del') { if (!ver && set.length === 1) return refuse('A theme keeps at least one usual template');
    return undoable(`Delete “${tp.name}”?`, ver && set.length === 1 ? `It is the last template of the ${versionName(ver)} version here, so the version leaves this theme.` : 'Slides that used it take another of the theme’s templates.', 'Delete', () => mutate(() => {
      th.templates.splice(th.templates.indexOf(tp), 1); state.themeSel.tpl = null; if (ver && !th.templates.some(x => x.version === ver)) { state.themeSel.ver = null; if (!themesWith(ver).length) DOC.versions = DOC.versions.filter(x => x.id !== ver); } })); }
  mutate(() => moveIn(set, tp, what === 'up' ? -1 : 1, th.templates)); };
A.edPropOp = ([what]) => { const p = edTarget().prop, L = DOC.props;
  if (what === 'add') return A.propNew();
  if (!p) return;
  if (what === 'dup') return mutate(() => { const c = clone(p); c.id = newId('prop'); c.name += ' copy'; c.objects.forEach(o => { o.id = newId('o'); }); L.splice(L.indexOf(p) + 1, 0, c); state.edit.target = { type: 'prop', id: c.id }; });
  if (what === 'del') return undoable(`Delete “${p.name}”?`, 'It comes off the screens if it is showing.', 'Delete', () => mutate(() => { L.splice(L.indexOf(p), 1); state.propsOn = state.propsOn.filter(x => x !== p.id); state.edit.target = { type: 'prop', id: L.length ? L[0].id : null }; }));      // the last one gone: the empty Props list stays
  mutate(() => moveIn(L, p, what === 'up' ? -1 : 1)); };
A.edLayoutOp = ([what]) => { const l = edTarget().layout, L = DOC.stageLayouts;
  if (what === 'add') return A.layoutNew();
  if (what === 'dup') return mutate(() => { const c = clone(l); c.id = newId('lay'); c.name += ' copy'; c.objects.forEach(o => { o.id = newId('o'); }); L.splice(L.indexOf(l) + 1, 0, c); state.edit.target = { type: 'layout', id: c.id }; });
  if (what === 'del') { if (L.length === 1) return refuse('Keep at least one stage layout'); return undoable(`Delete “${l.name}”?`, 'Stage screens using it take the first layout.', 'Delete', () => mutate(() => { L.splice(L.indexOf(l), 1); DOC.screens.forEach(x => { if (x.layout === l.id) x.layout = L[0].id; }); state.edit.target = { type: 'layout', id: L[0].id }; })); }
  mutate(() => moveIn(L, l, what === 'up' ? -1 : 1)); };

/* ═════════ logos.js ═════════ */
// Pictures for Settings: the list's small icons, a flag for each language of the app's own words, and the logos of the
// services and assistants. A logo is here only when it is the owner's own (VoxLive, TimelyChurch) or its company's terms
// allow it and are recorded in handoff/logos.md; without one, a card shows the service's initials.
'use strict';
const ST_ICON = { Screens: svg('M1.500 2.500h10v6.500h-10zM4.500 11.500h4'), 'AirPlay': svg('M4 1.500h5v10H4zM6 9.800h1'), Sound: svg('M2 5v3h2l3 2.500V2.500L4 5zM9.200 4.500a3 3 0 0 1 0 4'),
  Slides: svg('M1.500 3h10v7h-10zM4 6h5M5 8h3'), Groups: svg('M3 6.500h.010M6.500 6.500h.010M10 6.500h.010', 2.4), Language: svg('M6.500 1.500a5 5 0 1 0 0 10a5 5 0 0 0 0-10M1.500 6.500h10M6.500 1.500c-2 2-2 8 0 10c2-2 2-8 0-10', 1.2),
  Integrations: svg('M5 8l3-3M4.200 6.300L3 7.500a2 2 0 0 0 2.800 2.800L7 9.100M6.200 4l1.200-1.200a2 2 0 0 1 2.800 2.800L9 6.800'), 'AI assistants': svg('M6.500 1.500l1.200 3.800 3.800 1.200-3.800 1.200-1.200 3.800-1.200-3.800-3.800-1.200 3.800-1.200z', 1.2),
  'Phone remote': svg('M3.500 1.500h4v10h-4zM9.500 4.500a3 3 0 0 1 0 4'), Keys: svg('M1.500 3.500h10v6h-10zM3.500 5.500h.010M6.500 5.500h.010M9.500 5.500h.010M4.500 7.500h4', 1.2), 'Command line': svg('M2 3.500l3 3-3 3M6.500 9.500h4.500'),
  'Song files': svg('M3 1.500h4.500l2.500 2.500v7.500H3zM7.500 1.500V4H10'), About: svg('M6.500 1.500a5 5 0 1 0 0 10a5 5 0 0 0 0-10M6.500 6v3M6.500 4h.010', 1.2), Coverage: svg('M2.500 6.500l3 3 5-6') };
// A flag stands for a language here, not a country: the one most people know that language by.
const FLAGS = { de: html`<svg class="st-flag" viewBox="0 0 24 16" shape-rendering="crispEdges" aria-hidden="true"><rect width="24" height="5.34" fill="#000"/><rect y="5.33" width="24" height="5.34" fill="#dd0000"/><rect y="10.66" width="24" height="5.34" fill="#ffce00"/></svg>`,
  en: html`<svg class="st-flag" viewBox="0 0 24 16" shape-rendering="crispEdges" aria-hidden="true"><rect y="0.0" width="24" height="2.29" fill="#b22234"/><rect y="2.29" width="24" height="2.29" fill="#fff"/><rect y="4.57" width="24" height="2.29" fill="#b22234"/><rect y="6.86" width="24" height="2.29" fill="#fff"/><rect y="9.14" width="24" height="2.29" fill="#b22234"/><rect y="11.43" width="24" height="2.29" fill="#fff"/><rect y="13.71" width="24" height="2.29" fill="#b22234"/><rect width="10.5" height="9.14" fill="#3c3b6e"/></svg>`, es: html`<svg class="st-flag" viewBox="0 0 24 16" shape-rendering="crispEdges" aria-hidden="true"><rect width="24" height="16" fill="#aa151b"/><rect y="4" width="24" height="8" fill="#f1bf00"/></svg>`, ru: html`<svg class="st-flag" viewBox="0 0 24 16" shape-rendering="crispEdges" aria-hidden="true"><rect width="24" height="16" fill="#fff"/><rect y="5.33" width="24" height="5.34" fill="#0039a6"/><rect y="10.67" width="24" height="5.33" fill="#d52b1e"/></svg>`, uk: html`<svg class="st-flag" viewBox="0 0 24 16" shape-rendering="crispEdges" aria-hidden="true"><rect width="24" height="8" fill="#0057b7"/><rect y="8" width="24" height="8" fill="#ffd700"/></svg>`,
  auto: html`<svg class="st-flag plain" viewBox="0 0 24 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="4" y="1.500" width="16" height="10" rx="1.500"/><path d="M9 14.500h6"/></svg>` };
const LOGOS = { vox: html`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="none"><g transform="translate(15 24)" stroke="#F3F0E8" stroke-linecap="round" fill="none"><path d="M0 -8 Q6 0 0 8" stroke-width="2.2"/><path d="M6 -11 Q14 0 6 11" stroke-width="2"/><path d="M13 -14 Q23 0 13 14" stroke-width="1.8" opacity="0.55"/></g><circle cx="13" cy="24" r="2.4" fill="#D4A24A"/></svg>`, timely: html`<img alt="" src="logos/timelychurch.png">`,
  grok: html`<img alt="" src="logos/grok.svg">`, canva: html`<img alt="" src="logos/canva.svg">`,
  // used without these companies' approval, on the owner's decision of 2026-11-25; removed on his request or theirs (handoff/logos.md)
  claude: html`<img alt="" src="logos/claude.svg">`, chatgpt: html`<img alt="" src="logos/chatgpt.svg">`, wla: html`<img alt="" src="logos/worship-leader-app.png">`,
  // NDI's own logo, the light one for dark grounds, from NDI's logo package (docs.ndi.video/brand); its safety margins are in the file
  ndi: html`<img class="wide" alt="" src="logos/ndi.svg">`,
  // Home Assistant's own logomark, in colour, from the Open Home Foundation's brand files. Their guide says not to put it in a
  // square or other container; the owner chose the same tile as every other card (28 November: "every integraion card has a
  // rounded box around the logo … it should have right"). Removed on his request or the foundation's (handoff/logos.md)
  ha: html`<img alt="" src="logos/home-assistant.svg">` };      // each as its company provides it, unaltered (handoff/logos.md)

/* ═════════ settings.js ═════════ */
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
    <div class="st-kt-style"><span class="cap">Show a slide with</span><div class="seg st-kt-seg" role="radiogroup" aria-label="Show a slide with">${[['one', 'One Click'], ['double', 'A Double-Click']].map(([v, n]) => html`<button class="${clickMode() === v ? 'on' : ''}" role="radio" aria-checked="${clickMode() === v ? 'true' : 'false'}" data-a="clickMode:${v}">${n}</button>`)}</div><span class="st-kt-sline">${clickMode() === 'double' ? 'As in SoftProjector. Within the item already on screen, one click still shows.' : 'A click on any slide puts it on screen.'}</span></div>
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

/* ═════════ setup.js ═════════ */
// The first-run setup and the song catalog it brings (the owner, 23 November: "i want it to look nice and very simple";
// "make sure all the importatn things are in the onbaording so when theyre done its ready for them to use").
// Five steps: Languages (with the welcome), Songs, Bibles, Screens, Ready. Each can be skipped; every answer is the same one
// Settings makes, and the setup can be opened again from the SoftPresenter menu. Approved by the owner on 23 November.
'use strict';

/* ───────── the song catalog (Worship Leader App) ─────────
   Songs downloaded from it are kept apart from the church's own: found in the find box and the chooser, marked with where they
   came from, and joining the library when one goes into a playlist or is edited. Untouched songs update quietly; anything the
   church changed stays changed. */
const CAT_LANGS = Object.keys(CATALOG.langs);
I.catalog = svg('M3.500 2h7v8.500h-7zM1.800 3.800v8h6.500M5.500 4.500h3M5.500 6.500h3', 1.2);      // a stack of pages: a collection to look in (the name says whose)
const catState = () => state.cat || (state.cat = { have: {}, dl: {}, fail: {}, offline: false });      // nothing downloaded in the sample until the owner approves the design; ?demo=cat… turns it on
const catSample = () => { catState().have = { ru: { at: Date.now() - 3 * 864e5 }, en: { at: Date.now() - 3 * 864e5 } }; };      // the sample church keeps Russian and English
const catHave = () => catState().have;
const catOn = () => CATALOG.songs.length > 0 && CAT_LANGS.some(l => catHave()[l]);
const catCount = () => CAT_LANGS.filter(l => catHave()[l]).reduce((n, l) => n + CATALOG.langs[l].songs, 0);
const fmtN = n => n.toLocaleString('en-GB');
const langName = l => CATALOG.langs[l] ? CATALOG.langs[l].name : l;
const CAT_CACHE = {};
// A catalog song as a song to look at (not in the library): its own words only.
function catSong(key) {
  if (CAT_CACHE[key]) return CAT_CACHE[key];
  const c = CATALOG.songs.find(x => x.key === key); if (!c) return null;
  const s = song(c.title, c.groups.map(([, g, w]) => [g, [w, '']]));
  s.id = 'wla-' + key; s.cat = { key, no: c.no || null, lang: c.lang };
  return (CAT_CACHE[key] = s);
}
const catSongs = () => CATALOG.songs.filter(c => catHave()[c.lang]).map(c => catSong(c.key));
const catOf = s => s && (s.cat || s.from) ? CATALOG.songs.find(c => c.key === (s.cat || s.from).key) : null;
// The other language comes along group by group, where both versions have the group (Verse 1 with Verse 1); a group with no
// partner shows one language. Returns the slides' second lines, and the groups left with one language.
function catLineUp(c, lang) {
  const other = c.links && CATALOG.songs.find(x => x.key === c.links[lang]); if (!other) return null;
  const theirs = Object.fromEntries(other.groups.map(([code, , w]) => [code, w]));
  return { lines: c.groups.map(([code]) => theirs[code] || ''), alone: c.groups.filter(([code]) => !theirs[code]).map(([, g]) => g), other };
}
// Into the library: a copy of its own, in a library named after the catalog, with the second language if the church shows one.
function catJoin(key) {
  const had = DOC.songs.find(s => s.from && s.from.key === key); if (had) return had;
  const c = CATALOG.songs.find(x => x.key === key), langs = DOC.settings.langs || [], below = langs.find(l => l !== c.lang);
  const up = below && DOC.settings.catLinked !== false ? catLineUp(c, below) : null;
  const s = song(c.title, c.groups.map(([, g, w], n) => [g, [w, up ? up.lines[n] : '']]));
  s.from = { key, no: c.no || null, lang: c.lang, added: Date.now(), changed: false, newer: false, alone: up && up.alone.length ? { lang: below, groups: up.alone } : null, with: up ? below : null };
  DOC.songs.push(s);
  let lib = DOC.libraries.find(l => l.catalog); if (!lib) { lib = { id: newId('lib'), name: CATALOG.name, songs: [], catalog: true }; DOC.libraries.push(lib); }
  lib.songs.push(s.id);
  return s;
}
// A song the church edits stops updating from the catalog (it is never overwritten); the Edit page calls this through mutate.
const catTouched = s => { if (s && s.from && !s.from.changed) s.from.changed = true; };

// The catalog in the chooser and the left column: songs to find, never mixed into the church's own.
function catLeft(hit) {
  const list = catSongs().filter(s => hit(s.title) || s.slides.some(sl => hit(allWords(sl))) || (s.cat.no && hit(String(s.cat.no))));
  const rows = list.length ? list.map(s => html`<div class="item"><button class="rowbtn ${state.openCat === s.id ? 'on' : ''}" data-a="openCat:${s.id}" data-m="catSong:${s.cat.key}" draggable="true" data-drag="song:${s.id}" title="Drag it onto a playlist or library in the chooser"><span class="ico">${I.catalog}</span><span class="t">${s.title}</span><span class="meta mono">${s.cat.lang.toUpperCase()}</span></button></div>`)
    : html`<div class="sh-none">No songs match</div>`;
  return { rows: [html`<p class="cat-note">Free songs to find. One joins your library when you add it, put it in a playlist or edit it.</p>`, rows],
    add: html`<button class="btn sh-add" data-a="catSettings">Languages and updates…</button>` };
}
M.catSong = ([key]) => [{ t: 'Add to Library', f: () => A.catAdd([key]) }, { head: 'Add to Playlist' }, ...DOC.playlists.map(p => ({ t: p.name, f: () => catToPlaylist(key, p.id) }))];
function catToPlaylist(key, pid) { let s; const p = byId(DOC.playlists, pid); mutate(() => { s = catJoin(key); p.items.push({ id: newId('it'), kind: 'song', song: s.id }); }); toast(`Added ${s.title} to ${p.name}${s.from.with ? `, with its ${CATALOG.langs[s.from.with].en} version below` : ''}.`); }
// A catalog song's slides: to look at, put on screen, or take into the library; changing one starts with the library.
const slideMenu0 = M.slide;
M.slide = ([key, s]) => !String(key).startsWith('cat-') ? slideMenu0([key, s]) : [{ t: 'Add Song to Library', f: () => A.catAdd([key.slice(8)]) }, { t: 'Edit (it joins your library)', f: () => A.editSlide([key, s]) }];
A.openCat = ([id]) => { state.openCat = id; deckCache = null; render(); };
A.catSettings = () => { state.mode = 'settings'; state.setTab = 'integrations'; render(); };
// The title bar of a catalog song: where it is from, in words, and the way into the library.
function catBar(d) {
  const s = d.song, c = catOf(s); if (!c) return '';
  const others = Object.keys(c.links || {}).filter(l => catHave()[l]);
  return html`<div class="cat-bar"><span class="cat-src">${I.catalog} From ${CATALOG.name}</span>${others.length ? html`<span class="sub">Also in ${others.map(langName).join(', ')}</span>` : ''}${c.chords ? html`<span class="sub" title="Chords are kept with the song; slides never show them">Has chords</span>` : ''}<span class="sp"></span><button class="btn sm" data-a="menu:catSong,${c.key}">${I.plus} Add to… ▾</button></div>`;
}
A.catAdd = ([key]) => { let s; mutate(() => { s = catJoin(key); }); toast(`“${s.title}” is in your library now${s.from.with ? `, with its ${CATALOG.langs[s.from.with].en} version below` : ''}`); };
// A library song that came from the catalog: a quiet line under its title bar, only when there is something to say.
function catLine(s) {
  if (!s || !s.from) return '';
  const bits = [];
  if (s.from.alone) bits.push(`${s.from.alone.groups.join(', ')} ${s.from.alone.groups.length === 1 ? 'shows' : 'show'} ${CATALOG.langs[s.from.lang].en} only: the ${CATALOG.langs[s.from.alone.lang].en} version has no ${s.from.alone.groups.length === 1 ? 'such group' : 'such groups'}`);
  if (s.from.changed && s.from.newer) bits.push(`A newer version is in ${CATALOG.name}; yours is kept`);
  return bits.length ? html`<div class="cat-line">${I.catalog}<span>${bits.join(' · ')}</span>${s.from.changed && s.from.newer ? html`<button class="btn sm" data-a="songInfo:${s.id}">Look at it</button>` : ''}</div>` : '';
}
// In a song's details: where it came from, with the site, and what updating does to it.
function catInfo(s) {
  if (!s || !s.from) return '';
  const when = new Date(s.from.added).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' });
  return html`<div class="cat-info"><div class="cat-src">${I.catalog} From ${CATALOG.name}</div>
    <p class="cat-p">Added ${when}${s.from.no ? html` · <span title="The catalog’s own number for it">№ ${s.from.no}</span>` : ''}${s.from.with ? ` · with its ${CATALOG.langs[s.from.with].en} version` : ''}</p>
    <p class="cat-p">${s.from.changed ? `Changed here, so it is never updated from ${CATALOG.name}.` : `Kept up to date from ${CATALOG.name} until it is changed here.`}</p>
    ${s.from.changed && s.from.newer ? html`<div class="cat-newer"><span>A newer version is in ${CATALOG.name}. Yours stays as it is unless you choose it.</span><button class="btn sm" data-a="catNewer:${s.id}">Use the Newer Version</button></div>` : ''}
    <button class="btn sm" data-a="catSite" title="Opens ${CATALOG.site} in your browser">${CATALOG.site} ↗</button></div>`;
}
A.catSite = () => toast(`${CATALOG.site} opens in your browser`);      // the app opens it; this page stays on its own address
A.catNewer = ([id]) => { closeSheet(); mutate(() => { const s = songById(id); s.from.newer = false; s.from.changed = false; }); toast('The newer version is in; Undo brings yours back'); };

// Find: the church's own songs first, then the downloaded songbooks' as their own group, then Bible verses (as built,
// 24 November, ab23fcd). Ranked: the title is the words, starts with them, has them, then the first line has them (then
// any other line); the church's languages first within each rank. A song already in the library is left out. As many as
// the church's songs leave room for among six, always at least two. A bare number finds the catalog's number for a song.
function catFind(want, room = 4) {
  if (!catOn() || want.length < 2) return [];
  const num = /^\d+$/.test(want) ? +want : null, church = DOC.settings.langs || [], found = [];
  for (const c of CATALOG.songs) {
    if (!catHave()[c.lang] || DOC.songs.some(s => s.from && s.from.key === c.key)) continue;
    const s = catSong(c.key), title = s.title.toLowerCase(), first = slideWords(s.slides[0]).split('\n')[0];
    const k = num != null ? -1 : s.slides.findIndex(sl => [s.title, sl.group, allWords(sl)].join('\n').toLowerCase().includes(want));
    const rank = num != null ? (c.no === num ? 0 : -1) : title === want ? 0 : title.startsWith(want) ? 1 : title.includes(want) ? 2 : first.toLowerCase().includes(want) ? 3 : k >= 0 ? 4 : -1;
    if (rank < 0) continue;
    const at = church.indexOf(c.lang);
    found.push({ c, s, k, first, rank, lang: at < 0 ? church.length : at });
  }
  found.sort((a, b) => a.rank - b.rank || a.lang - b.lang);
  const out = found.slice(0, room).map(({ c, s, k, first }) => html`<button class="fd-row cat" data-a="findCat:${s.id},${Math.max(0, k)}" draggable="true" data-drag="find:cat,${c.key}" title="From ${CATALOG.name}. Drag it into the playlist, or open it"><i class="fd-ico">${I.note}</i><b>${s.title}</b><span class="mono">${num != null ? `№ ${c.no} · ` : 'Song · '}${CATALOG.langs[c.lang].name}</span><em>${first}</em></button>`);
  return out.length ? [html`<div class="fd-sect cap">From ${CATALOG.name}</div>`, ...out] : [];
}
A.findCat = ([id]) => { $('find').value = ''; $('found').hidden = true; $('find').blur(); state.mode = 'show'; state.src = { type: 'cat', id: 'wla' }; state.openCat = id; state.srcMenu = false; deckCache = null; render(); };

/* ───────── the setup ───────── */
const SU_STEPS = ['Welcome', 'Languages', 'Songs', 'Bibles', 'Screens', 'Ready'];      // the welcome isn't numbered; Reports is a line of Ready (the owner, 26 November)
// Every Bible the setup offers, as the Bibles sheet lists them: those built in, then those to download, each with its language
const suBibles = () => [...Object.entries(BIBLE_DATA.bibles).map(([id, b]) => ({ id, name: b.name, lang: b.lang, built: true })),
  ...BIBLES_TO_DOWNLOAD.flatMap(([lang, list]) => list.map(n => ({ id: 'dl-' + n, name: n, lang: BIBLE_LANG_CODE[lang] || lang, built: false })))];
const suBible = id => suBibles().find(b => b.id === id) || null;
const suPick = l => (suBibles().find(b => b.lang === l) || {}).id || null;      // a language's first: built in before downloaded
const BIBLE_LANG_NAME = Object.fromEntries(Object.entries(BIBLE_LANG_CODE).map(([n, c]) => [c, n]));
const suLangName = l => CATALOG.langs[l] ? CATALOG.langs[l].name : BIBLE_LANG_NAME[l] || l;
const SU_DISPLAYS = [['HP 27f', '1920 × 1080'], ['3DTV', '3840 × 2160'], ['Stage TV', '1920 × 1080']];      // the sample's displays; the main one (with the menu bar) is never offered

function suNew(at = 0) {
  const sys = (navigator.languages || ['en']).map(l => l.slice(0, 2)), had = DOC.settings.langs && DOC.settings.langs.length ? [...DOC.settings.langs] : null;
  const langs = had || (CAT_LANGS.filter(l => sys.includes(l)).length ? CAT_LANGS.filter(l => sys.includes(l)) : ['en']);
  state.su = { step: at, again: !!DOC.settings.setupDone, langs, songs: Object.fromEntries(langs.map(l => [l, !catHave()[l]])), skipped: {},
    top: suPick(langs[0]), below: langs[1] ? suPick(langs[1]) : null, aud: 'HP 27f', stage: 'Stage TV', find: { phase: 'idle', rows: [], picked: {} }, bOthers: false };
  // Coming from SoftProjector? Unanswered on a first run; run again, it shows things as they stand (Yes while the keys are
  // SoftProjector's), and only a changed answer changes the keys and the end of a song's mark, at the end of the setup
  state.su.spWas = keyStyle() === 'softprojector'; state.su.sp = DOC.settings.setupDone ? state.su.spWas : null;      // the answer is weighed against things as they stand
}
A.setup = ([step]) => { suNew(+(step || 0)); suOpen(); };
A.suFrom = ([v]) => { state.su.sp = v === 'yes'; suOpen(); };
// What the keys and the end mark will be once the setup is done: the answer if it was changed, else as they are
const spWill = u => u.sp != null && u.sp !== u.spWas ? { style: u.sp ? 'softprojector' : 'softpresenter', mark: u.sp } : { style: keyStyle(), mark: !!DOC.settings.endMark };
// What Continue does on each step, and its words
function suNext() { const u = state.su, n = u.step;
  const ticked = n === 2 ? CAT_LANGS.filter(l => u.songs[l] && !catHave()[l] && !catState().offline && CATALOG.langs[l].songs) : [];
  const found = n === 2 ? u.find.rows.filter(r => u.find.picked[r.id] && !r.why && fsNew(r)) : [];
  const dlBible = n === 3 ? [u.top, u.below].map(suBible).filter(b => b && !b.built) : [];
  return { ticked, found, dlBible, words: n === 0 ? (u.again ? 'Continue' : 'Get Started') : n === SU_STEPS.length - 1 ? 'Start Using SoftPresenter' : 'Continue' }; }
// On a first start the setup fills the window, in the brand's dark with its beam: the first thing anyone sees. Opened again from
// Settings it is the usual sheet over the window, so it never covers a service in progress.
function suOpen() {
  const u = state.su, n = u.step, last = n === SU_STEPS.length - 1, nx = suNext();
  u.seen = Math.max(u.seen || 0, n); const same = !!(state.sheet && state.sheet.key === 'su:' + n);
  openSheet({ key: 'su:' + n, title: u.again ? 'Set up SoftPresenter' : '', wide: true, cls: `su ${u.again ? '' : 'su-first'} ${n === 0 ? 'su-welcome' : ''}`, body: html`${n ? suBar(n) : ''}${suBody(n)}`,
    note: html`<span id="suProgress" class="su-prog">${suProgress()}</span>`,
    buttons: [n === 0 ? { t: u.again ? 'Close' : 'Skip Setup', f: () => { if (!u.again) toast('The setup is in Settings whenever you want it: Set up SoftPresenter…'); } } : { t: 'Back', keep: true, f: () => suGo(n - 1) },
      ...(n > 0 && !last ? [{ t: 'Skip', keep: true, f: () => { u.skipped[n] = true; suGo(n + 1); } }] : last ? [{ t: 'Show a Test Slide', keep: true, f: suTest }] : []),
      { t: nx.words, primary: true, keep: !last, f: () => { if (last) return suFinish(); if (n === 1 && !u.langs.length) { refuse('Choose at least one language'); return false; } delete u.skipped[n];
        if (n === 1) suLangsDone(); if (n === 2) { nx.ticked.forEach(catDownload); if (nx.found.length) suBringIn(nx.found); } if (n === 3) nx.dlBible.forEach(b => toast(`${b.name} is downloading`)); suGo(n + 1); } }] });
  if (!same && document.activeElement && $('sheet').contains(document.activeElement)) document.activeElement.blur();      // a new step: a question to read first, not a field to type in
}
const suGo = n => { state.su.step = Math.max(0, Math.min(SU_STEPS.length - 1, n)); const u = state.su;
  if (u.step === 3 && [u.top, u.below].some(id => id && !u.langs.map(suPick).includes(id))) u.bOthers = true;      // a choice from More Bibles is on view
  suOpen(); const b = $('sheet').querySelector('.ui-sb'); if (b) b.scrollTop = 0; };
// The steps along the top, numbered from Languages: the one now in ink, those done with a tick, those skipped with a dash
const suBar = n => html`<div class="su-bar">${SU_STEPS.slice(1).map((t, k) => { const i = k + 1; return html`<button class="su-dot ${i === n ? 'on' : i < n ? (state.su.skipped[i] ? 'skip' : 'done') : ''}" data-a="suStep:${i}" ${{ disabled: i > (state.su.seen || 0) }}><i>${i < n && !state.su.skipped[i] ? I.check : i}</i><span>${t}</span></button>`; })}</div>`;
A.suStep = ([i]) => { if (state.su.step === 1 && +i > 1) { if (!state.su.langs.length) return refuse('Choose at least one language'); suLangsDone(); } suGo(+i); };      // only to steps already reached
const suHead = (t, line) => html`<h2 class="su-t">${t}</h2>${line ? html`<p class="su-line">${line}</p>` : ''}`;

function suBody(n) {
  const u = state.su;
  // Welcome: the mark, the name, one line; the app's own language first so the rest is read in it; a pre-release says so
  if (n === 0) return html`<div class="su-hero"><span class="su-mark" aria-hidden="true"></span>
      <h1 class="su-h1">${u.again ? 'Set up SoftPresenter' : 'Welcome to SoftPresenter'}</h1>
      <p class="su-lead">${u.again ? 'Your answers are filled in. Change what you like; nothing else changes.' : 'A minute to get ready for Sunday: your languages, your songs, your Bibles and the screens. Everything can be changed later, in Settings.'}</p>
      <div class="su-ui"><span class="cap">Language of SoftPresenter</span>${uiLangMenu()}</div>
      <div class="su-ui su-from"><span class="cap">Coming from SoftProjector?</span><div class="seg su-yn" role="radiogroup" aria-label="Coming from SoftProjector?">${[['yes', 'Yes', true], ['no', 'No', false]].map(([v, n, b]) => html`<button class="${u.sp === b ? 'on' : ''}" role="radio" aria-checked="${u.sp === b ? 'true' : 'false'}" data-a="suFrom:${v}">${n}</button>`)}</div></div>
      <p class="su-small su-from-line">${APPLE ? 'Yes selects the Like SoftProjector key layout (Esc clears the slide), a double-click to show a slide, and * * * under a song’s last slide.' : 'Yes selects the Like SoftProjector key layout (Esc clears the slide, F5 shows, F2 adds to the playlist), a double-click to show a slide, and * * * under a song’s last slide.'} All can be changed in Settings › Keys and Settings › Slides.</p>
      ${isPrerelease() ? html`<div class="su-pre"><b>This is a pre-release (${APP_VERSION})</b><span>Things may still change: the core of how SoftPresenter works and looks will stay, and bugs will be fixed in the versions that come next. Check for updates (Settings › About) tells you when one is out.</span></div>` : ''}</div>`;
  // Languages: which the church shows, and in what order, beside a slide that shows it
  if (n === 1) {
    const card = l => { const on = u.langs.includes(l), L = CATALOG.langs[l];
      return html`<button class="su-lang ${on ? 'on' : ''}" data-a="suLang:${l}" aria-pressed="${on ? 'true' : 'false'}"><i class="su-tick">${on ? I.check : ''}</i><b>${L.name}</b><span>${[L.en !== L.name ? L.en : '', L.songs ? `${fmtN(L.songs)} free songs` : ''].filter(Boolean).join(' · ')}</span></button>`; };
    const sel = (which, now) => html`<select class="sel" data-c="suOrder:${which}">${options(u.langs.map(l => [l, langName(l)]), now)}</select>`, k = u.langs.length;
    return html`${suHead('Which languages does your church show?', 'Songs and Bible passages can show two, one above the other.')}
      <div class="su-split"><div class="su-langs">${CAT_LANGS.map(card)}</div>
        <figure class="su-prev"><div class="su-prev-pic">${suPreview()}</div>
          <div class="su-order"><span class="cap">On top</span>${k ? sel(0, u.langs[0]) : html`<select class="sel" disabled><option>—</option></select>`}<span class="cap">Below</span>${k > 1 ? sel(1, u.langs[1]) : html`<select class="sel" disabled><option>${k ? 'None (one language)' : '—'}</option></select>`}</div>
          <figcaption class="su-small">${!k ? 'Choose at least one.' : k === 1 ? 'One language on screen. Choose a second for songs and passages in two.' : k > 2 ? `${langName(u.langs[2])} songs and Bibles are there too, for when you want them.` : 'How a song will look.'}</figcaption></figure></div>`;
  }
  // Songs: what is already on this computer, found and listed to choose from (SoftProjector songbooks as libraries), then free songbooks
  if (n === 2) {
    const f = u.find, st = catState(), shown = u.langs.concat(CAT_LANGS.filter(l => !u.langs.includes(l)));
    const picked = f.rows.filter(r => f.picked[r.id] && !r.why && fsNew(r)), total = picked.reduce((k, r) => k + fsNew(r), 0);
    const places = html`<span class="st-hachips">${FIND_PLACES.map(p => html`<span class="pill">${p}</span>`)}</span>`;
    const mine = f.phase === 'idle' ? html`<div class="su-findh"><span class="su-small">It looks in</span>${places}</div>
        <div class="su-acts"><button class="btn" data-a="say:A file picker opens: text, ChordPro, Word and other song files">Choose Song Files…</button><button class="btn" data-a="suFind">Look on This Computer</button></div>
        ${isMac() ? html`<p class="su-small">macOS may ask whether SoftPresenter can look in each folder. Choose OK; it only reads songs.</p>` : ''}`
      : f.phase === 'searching' ? html`<div class="st-fprog"><span>Looking in ${f.where}… ${f.rows.length ? `${f.rows.length} found` : ''}</span><button class="btn sm" data-a="suFindStop">Stop</button></div>${f.rows.map(r => fsRow(r, f, { first: !u.again, act: 'suFindPick' }))}`
      : f.phase === 'none' ? html`<p class="su-small">No song libraries or song files were found in ${FIND_PLACES.join(', ')}.</p><div class="su-acts"><button class="btn" data-a="say:A file picker opens">Choose Song Files…</button></div>`
      : html`${f.rows.map(r => fsRow(r, f, { first: !u.again, act: 'suFindPick' }))}<p class="su-small">${total ? `${fmtN(total)} ${total === 1 ? 'song comes' : 'songs come'} in with Continue, each library under its own name.` : 'Tick what to bring in.'} ${u.again ? 'Songs already in your library stay out.' : ''}</p>`;
    const row = l => { const L = CATALOG.langs[l], have = catHave()[l], dl = st.dl[l];
      if (!L.songs) return html`<div class="su-row off"><span class="su-chk"></span><b>${L.name}</b><span class="sub">No songs in this language yet</span></div>`;
      if (have) return html`<div class="su-row"><i class="su-have">${I.check}</i><b>${L.name}</b><span class="su-n mono">${fmtN(L.songs)} songs</span><span class="sub">On this computer</span></div>`;
      return html`<label class="su-row ${st.offline ? 'off' : ''}"><input type="checkbox" data-c="suSongs:${l}" ${{ checked: !!u.songs[l] && !st.offline, disabled: st.offline }}><b>${L.name}</b><span class="su-n mono">${fmtN(L.songs)} songs</span><span class="sub">${dl ? `Downloading · ${dl.pct}%` : `${L.mb} to download`}${u.langs.includes(l) ? ' · Recommended' : ''}</span></label>`; };
    return html`${suHead('Bring your songs in', 'What you already have, and free songbooks to start with. Nothing comes in until you choose.')}
      <div class="su-songs"><div class="su-card ${f.rows.length ? 'su-found' : ''}"><div class="su-ch"><b>Already on this computer</b><span class="su-small">Song libraries, SoftProjector songbooks and song files</span></div>${mine}</div>
      <div class="su-card"><div class="su-ch"><b>Free songbooks</b><span class="su-small">From ${CATALOG.name}, kept on this computer apart from your own songs</span><button class="btn sm su-site" data-a="catSite">${CATALOG.site.replace(/^https?:\/\//, '')} ↗</button></div>
        ${st.offline ? html`<div class="su-warn"><i class="nk warn"></i><span>Not connected to the internet. The songs can be downloaded later, here or in Settings › Integrations.</span><button class="btn sm" data-a="suRetry">Try Again</button></div>` : ''}
        <div class="su-rows">${shown.map(row)}</div>
        </div></div>`;
  }
  // Bibles: every one there is. Shown: the recommended one in each of the church's languages and whatever is chosen; the rest
  // under More Bibles, by language, the church's languages first. Two languages: On top / Below. One: a plain choice of one.
  if (n === 3) {
    const all = suBibles(), two = u.langs.length > 1, rec = u.langs.map(suPick).filter(Boolean);
    const shown = rec.map(suBible).filter(Boolean), more = all.filter(b => !shown.some(x => x.id === b.id));
    const order = [...u.langs, ...new Set(all.map(b => b.lang))].filter((l, k, a) => a.indexOf(l) === k), groups = order.map(l => [l, more.filter(b => b.lang === l)]).filter(([, g]) => g.length);
    const tx = b => html`<span class="tx"><b>${b.name}</b><span>${suLangName(b.lang)} · ${b.built ? 'On this computer' : 'Downloads with Continue'}${rec.includes(b.id) ? html` · <em class="su-rec">Recommended</em>` : ''}</span></span>`;
    const row = b => two ? html`<div class="su-brow ${u.top === b.id || u.below === b.id ? 'on' : ''}">${tx(b)}<span class="seg su-bseg"><button class="${u.top === b.id ? 'on' : ''}" data-a="suBibleSet:top,${b.id}">On top</button><button class="${u.below === b.id ? 'on' : ''}" data-a="suBibleSet:below,${b.id}">Below</button></span></div>`
      : html`<label class="su-brow one ${u.top === b.id ? 'on' : ''}"><input type="radio" name="suBible" data-c="suBibleOne:${b.id}" ${{ checked: u.top === b.id }}>${tx(b)}</label>`;
    return html`${suHead(two ? 'Your Bibles' : 'Your Bible', two ? 'Passages show two translations, one above the other. Choose which goes on top and which below.' : 'Choose the translation passages show.')}
      <div class="su-split su-bsplit"><div class="su-blist">${shown.map(row)}
        <details class="su-bmore" ${{ open: !!u.bOthers }}><summary data-a="suBOthers">More Bibles <span class="su-n">${more.length}</span></summary>${groups.map(([l, g]) => html`<span class="cap">${suLangName(l)}</span>${g.map(row)}`)}</details>
        <p class="su-small">Each one to download is public domain or free to share; its terms are shown before it is installed.</p></div>
        <div>${suBiblePreview()}</div></div>`;
  }
  if (n === 4) {
    const card = (which, name, size, now) => html`<button class="su-scr ${now === name ? 'on' : ''}" data-a="suScreen:${which},${name}"><i class="su-scr-pic">${name.startsWith('In a window') ? '▭' : name.startsWith('No') || name === 'Not now' ? '—' : ''}</i><b>${name}</b><span>${size}</span></button>`;
    // Only one display (as built, 24 November): it is where the operator works, so the audience never covers it. The screen
    // waits in a window and goes to a TV or projector the moment one is plugged in; NDI is offered when it is installed.
    if (u.one) { const ndi = ndiState() !== 'none';
      return html`${suHead('Screens', `Only one display is connected (${u.one}). This is where you work, so the audience screen never covers it: the congregation sees it on a TV or projector.${ndi ? ' It can also be sent over NDI, to a stream or a video switcher.' : ''}`)}
        <h3 class="su-q">The congregation sees</h3>
        <div class="su-scrs">${card('aud', 'In a window for now', 'On a TV or projector as soon as one is plugged in', u.aud)}${ndi ? card('aud', 'Send over NDI', 'For a stream or a video switcher', u.aud) : ''}${card('aud', 'Not now', 'Choose in Settings later', u.aud)}</div>`; }
    return html`${suHead('Screens', 'Where the slides go. A screen goes there at once, so you can check.')}
      <h3 class="su-q">The congregation sees</h3>
      <div class="su-scrs">${SU_DISPLAYS.filter(([d]) => d !== u.stage || d === u.aud).map(([d, sz]) => card('aud', d, sz, u.aud))}${card('aud', 'In a window', 'Move it to a screen later', u.aud)}${card('aud', 'Not now', 'Choose in Settings later', u.aud)}</div>
      <h3 class="su-q">The band sees <span class="su-w">a stage screen, if you have one</span></h3>
      <div class="su-scrs">${SU_DISPLAYS.filter(([d]) => d !== u.aud).map(([d, sz]) => card('stage', d, sz, u.stage))}${card('stage', 'No stage screen', '', u.stage)}</div>
      ${/* NDI in the setup (the owner, 28 November: "the install ndi we can probably thow into the onboarding too"), a proposal: one
           key beside Identify Screens, at the foot of the step where the slides' destinations are chosen, opening the same Install
           NDI window. No step of its own: most churches never need NDI, and a newcomer can't judge a step about it. One row, so
           the step still fits a 1100 × 700 window. */''}
      <div class="su-id"><button class="btn" data-a="identify">Identify Screens</button>${ndiState() === 'none' ? html`<button class="btn" data-a="ndiIn:open" title="NDI sends the slides over your network, to a live stream or another computer. It’s free.">Install NDI…</button>` : html`<span class="su-ndi-ok"><i class="led lit"></i>NDI ${ndiUp().v} is installed</span>`}
        <span class="su-small">Identify shows each screen’s name on it. ${ndiState() === 'none' ? 'NDI sends the slides over your network, for a live stream; it can be added later too.' : 'A screen can be sent over your network: choose NDI for it in Settings › Screens.'}</span></div>`;
  }
  // Ready: what is set, with a way back to each; what was skipped or still needs doing says so. Anonymous reports are its last
  // line (the owner, 26 November: "fold into last step"; the app had them as a step of their own, 25 November): on unless turned
  // off, with its switch where the others have Change; where the computer's region is the EU, the EEA or the UK they start off
  // and the line invites turning them on. What is never sent is said on the line itself; the next report, whole, and the
  // privacy page are in the fold under the list.
  const st = catState(), dl = Object.keys(st.dl), fail = Object.keys(st.fail), kept = CAT_LANGS.filter(l => catHave()[l]);
  const item = (i, label, text, warn = false, act = null, none = false) => html`<div class="su-done ${warn ? 'warn' : ''}"><i class="su-di">${warn ? html`<i class="nk warn"></i>` : none ? '–' : I.check}</i><span class="cap">${label}</span><span class="su-dt">${text}</span>${act || html`<button class="btn sm" data-a="suStep:${i}">Change</button>`}</div>`;
  const brought = u.brought ? `${fmtN(u.brought.songs)} songs from this computer, in ${u.brought.libs} ${u.brought.libs === 1 ? 'library' : 'libraries'}` : '';
  const songsText = fail.length ? html`<span>${fail.map(l => `${CATALOG.langs[l].en} songs didn’t download: ${st.fail[l]}`).join('; ')}.</span>`
    : kept.length || dl.length ? html`<span>${fmtN(kept.concat(dl).reduce((n, l) => n + CATALOG.langs[l].songs, 0))} songs from ${CATALOG.name}${dl.length ? html` · <b class="su-pct">${Math.round(dl.reduce((n, l) => n + st.dl[l].pct, 0) / dl.length)}%</b>` : ''}</span>` : 'None yet. Your own songs, or the catalog’s, can come in at any time.';
  const prev = suPreview(), r = reportsSet();
  const repKey = html`<button class="btn sm ${r.on ? 'onkey' : ''}" data-a="reportsOn" aria-label="Send anonymous reports">${sw(r.on, 'On', 'Off')}</button>`;
  return html`${suHead('Ready for Sunday', 'Here is what is set. Everything can be changed in Settings at any time.')}
    <div class="su-ready"><div class="su-list">
      ${item(1, 'Languages', u.langs.length > 1 ? `${langName(u.langs[0])} on top, ${langName(u.langs[1])} below` : langName(u.langs[0] || 'en'))}
      ${item(2, 'Songs', brought ? html`<span>${brought}${kept.length || dl.length ? ' · ' : ''}</span>${kept.length || dl.length ? songsText : ''}` : songsText, fail.length > 0, fail.length ? html`<button class="btn sm" data-a="suRetry">Try Again</button>` : null, !fail.length && !kept.length && !dl.length && !brought)}
      ${item(3, 'Bibles', (b => b.length > 1 ? `${b[0]} on top, ${b[1]} below` : b[0] || 'None yet')([u.top, u.below].map(suBible).filter(Boolean).map(b => b.name)) + (u.skipped[3] ? ' (the recommended)' : ''))}
      ${u.skipped[4] || u.aud === 'Not now' ? item(4, 'Screens', 'No screen chosen yet: slides won’t show anywhere until one is.', true, html`<button class="btn sm" data-a="suStep:4">Choose</button>`)
        : item(4, 'Screens', `The congregation: ${u.aud}${u.stage && !u.stage.startsWith('No') ? ` · the band: ${u.stage}` : ''}`)}
      ${item(0, 'Keys', `${spWill(u).style === 'softprojector' ? 'SoftProjector’s keys' : 'Standard keys'}${spWill(u).mark ? ' · * * * at a song’s end' : ''}`)}
      ${item(0, 'Reports', r.startsOff ? 'Off until turned on; they help us fix problems. Never your songs, Bible text, file names or anything about you.' : 'Anonymous: speeds and crashes. Never your songs, Bible text, file names or anything about you.', false, repKey, !r.on)}
    </div><figure class="su-prev"><div class="su-prev-pic">${prev}</div><figcaption class="su-small">How songs will look. Change the look in Edit › Themes.</figcaption></figure></div>
    ${suFolds()}
    ${u.again ? '' : html`<p class="su-tips"><b>Click a slide</b> to put it on screen, <b>Space</b> for the next, <b>Esc</b> to ${spWill(u).style === 'softprojector' ? 'clear the slide' : 'clear'}. Later, in Settings: <b>Phone remote</b>, to run the slides from a phone. Click <b>?</b> at the top right for Quick Help.</p>`}`;      // the first-timer's tips; run again from Settings, the sheet leaves them out
}
// Ready's two folds side by side, one line, and the open one's words across the whole width under them: what the computer will
// ask (none on Linux), and what the reports send. One open at a time; a fold's key keeps its size open or closed.
const suFolds = () => { const f = state.su.fold, ks = [suAsksTitle() && ['asks', suAsksTitle()], ['reports', 'What the reports send']].filter(Boolean);
  return html`<div class="su-folds">${ks.map(([k, t]) => html`<button class="su-fsum ${f === k ? 'open' : ''}" data-a="suFold:${k}" aria-expanded="${f === k ? 'true' : 'false'}">${t}</button>`)}</div>
    ${f === 'asks' && suAsksTitle() ? suAsks() : f === 'reports' ? suReports() : ''}`; };
A.suFold = ([k]) => { state.su.fold = state.su.fold === k ? null : k; suOpen();
  const f = state.su.fold && $('sheet').querySelector('.su-folds'); if (f) f.scrollIntoView({ block: 'start' }); };      // an opened fold is brought into view
// What the reports send: the next one, whole, with Copy, and the privacy page (in Settings › About too)
const suReports = () => html`<div class="su-asks su-repf"><p class="su-small">Anonymous reports: the kind of computer, speeds and crashes. The next report, as it stands now: this is all of it, nothing else is sent with it. Change it later in Settings › About.</p>
    <div class="st-coderow"><pre class="mono">${reportsSample()}</pre><button class="btn sm" data-a="reportsCopy">${keepWidth(state.reportsCopied ? 1 : 0, ['Copy', 'Copied'])}</button></div>
    <p class="su-small"><button class="btn sm" data-a="say:The privacy page opens in the browser">Read the privacy page</button></p></div>`;
// What the computer will ask, and why (the app's setup.asks.*): said once at the end, where it can be read calmly; Linux asks nothing
const suAsksTitle = () => APPLE ? 'What macOS will ask' : WINDOWS ? 'What Windows will ask' : '';
const suAsks = () => APPLE ? html`<div class="su-asks"><p class="su-small">macOS asks before an app does some things. When these come up, choose Allow or OK:</p>
    <ul><li><b>Local Network</b><span>When a screen is sent over NDI (to a stream or a video switcher). Without it, NDI can’t be seen on the network.</span></li>
      <li><b>Files in your Documents folder</b><span>When SoftPresenter looks for songs or opens songs, pictures and videos kept there.</span></li>
      <li><b>Controlling the app that opens a presentation</b><span>The first time you bring a presentation in as pictures, SoftPresenter asks an app on this Mac that can open it to draw its slides.</span></li></ul>
    <p class="su-small">SoftPresenter never asks for your password. If you chose Don’t Allow by mistake, change it in System Settings › Privacy &amp; Security.</p></div>`
  : WINDOWS ? html`<div class="su-asks"><p class="su-small">Windows asks once, before other computers and phones can reach SoftPresenter. When it comes up, choose Allow:</p>
    <ul><li><b>Windows Defender Firewall</b><span>The first time a screen is sent over NDI, or Remote Control is switched on. Choose Allow for private networks.</span></li></ul>
    <p class="su-small">If you chose Cancel by mistake, allow SoftPresenter in the Windows firewall’s settings.</p></div>` : '';
// John 3:16 in the translations chosen, as passages will show (one still to download shows once it is in).
function suBiblePreview() {
  const u = state.su, chosen = [u.top, u.below].filter(Boolean), ids = chosen.filter(id => BIBLE_DATA.bibles[id] && bibleText(id, 'John', 3, 16)), one = ids.length === 1;
  if (!ids.length) return chosen.length ? html`<figure class="su-prev su-bprev"><div class="su-prev-pic su-prev-wait"><span>${(suBible(chosen[0]) || {}).name}</span><span>John 3:16 shows here once it is downloaded</span></div></figure>` : '';
  const objs = ids.flatMap((id, n) => [{ id: 'suv' + n, kind: 'text', name: 'Verse', role: n ? 'verse2' : 'verse1', text: bibleText(id, 'John', 3, 16), opacity: 1, ...(one ? { frame: { x: 160, y: 200, w: 1600, h: 560 }, style: { size: 92, align: 'center', valign: 'middle' } } : {}) },
    { id: 'sur' + n, kind: 'text', name: 'Reference', role: n ? 'ref2' : 'ref1', text: refTitle({ book: 'John', chapter: 3, from: 16, to: 16 }, id), opacity: 1, ...(one ? { frame: { x: 160, y: 800, w: 1600, h: 100 }, style: { size: 52, align: 'center' } } : {}) }]);
  const later = chosen.filter(id => !ids.includes(id)).map(id => (suBible(id) || {}).name).filter(Boolean);
  return html`<figure class="su-prev su-bprev"><div class="su-prev-pic">${thumb({ id: 'su-bible', group: '', label: '', objects: objs, bible: true }, { kind: 'bible' })}</div><figcaption class="su-small">John 3:16, as passages will show${later.length ? ` (${later.join(', ')} once downloaded)` : ''}.</figcaption></figure>`;
}
const isMac = () => APPLE;      // ?keys=pc and ?os= show the other systems
const suAgo = t => { const d = Math.round((Date.now() - t) / 864e5); return d <= 0 ? 'today' : d === 1 ? 'yesterday' : `${d} days ago`; };
// A slide in the chosen languages, from the sample catalog song.
function suPreview() {
  const u = state.su, c = CATALOG.songs.find(x => x.key === ({ ru: 'ru1', en: 'en1', uk: 'uk1', es: 'es1' }[u.langs[0] || 'en'] || 'en1')), up = u.langs[1] ? catLineUp(c, u.langs[1]) : null;
  return thumb(slide(c.groups[1][1], c.groups[1][2], up ? up.lines[1] : ''), { kind: 'songs' });
}
const suProgress = () => { const st = catState(), dl = Object.keys(st.dl); if (!dl.length) return '';
  return html`<i class="su-dl">↓</i>${dl.map(l => `${CATALOG.langs[l].en} songs ${st.dl[l].pct}%`).join(' · ')}`; };

A.suLang = ([l]) => { const u = state.su; u.langs = u.langs.includes(l) ? u.langs.filter(x => x !== l) : [...u.langs, l]; if (!(l in u.songs)) u.songs[l] = !catHave()[l]; suOpen(); };
C.suOrder = (v, [which]) => { const u = state.su, i = +which, j = u.langs.indexOf(v); if (j < 0 || j === i) return; [u.langs[i], u.langs[j]] = [u.langs[j], u.langs[i]]; suOpen(); };
function suLangsDone() {      // the languages choose the Bibles recommended: the first in each language, top and below
  const u = state.su;
  if (!u.top || (suBible(u.top) || {}).lang !== u.langs[0]) u.top = suPick(u.langs[0]);
  if (u.langs[1] && (!u.below || (suBible(u.below) || {}).lang !== u.langs[1])) u.below = suPick(u.langs[1]);
  if (!u.langs[1]) u.below = null;
}
C.suSongs = (v, [l]) => { state.su.songs[l] = v; suOpen(); };
C.suLinked = v => { DOC.settings.catLinked = v; };
A.suLook = () => { state.su.looked = true; suOpen(); };
A.suRemove = ([l]) => catRemove(l, suOpen);
// Taking a language's songs off asks first: Undo can't download them again.
function catRemove(l, then) { const L = CATALOG.langs[l];
  openSheet({ title: `Remove the ${L.en} songs?`, body: html`<p class="ui-p">${fmtN(L.songs)} songs from ${CATALOG.name} come off this computer and out of find. They can be downloaded again. Songs already in your library stay.</p>`,
    buttons: [{ t: 'Cancel', f: () => { then(); return false; } }, { t: 'Remove', primary: true, f: () => { delete catHave()[l]; toast(`${L.en} songs from ${CATALOG.name} are off this computer`); then(); return false; } }] }); }
A.suRetry = () => { const st = catState(); st.offline = false; const again = Object.keys(st.fail); st.fail = {}; again.forEach(catDownload); suOpen(); };
A.suBibleSet = ([which, id]) => { const u = state.su; if (which === 'below' && u.below === id) u.below = null; else { if (u[which === 'top' ? 'below' : 'top'] === id) u[which === 'top' ? 'below' : 'top'] = u[which]; u[which] = id; } suOpen(); };
A.suBOthers = () => { state.su.bOthers = !state.su.bOthers; };
C.suBibleOne = (v, [id]) => { if (v) { state.su.top = id; state.su.below = null; suOpen(); } };
// Look on This Computer: the same finder as Settings › Song files, its rows in the setup
A.suFind = () => { const f = state.su.find; Object.assign(f, { phase: 'searching', rows: [], picked: {}, where: 'Documents' }); suOpen(); const all = state.findNone ? [] : FIND_SAMPLE.map(r => ({ ...r, here: state.su.again ? r.here : 0 })), where = FIND_PLACES;
  let k = 0; const tick = () => { if (!state.su || f.phase !== 'searching') return; f.where = where[Math.min(k, where.length - 1)]; if (all[k]) { f.rows.push(all[k]); if (!all[k].why && fsNew(all[k])) f.picked[all[k].id] = true; }
    k++; if (k > Math.max(all.length, where.length)) f.phase = f.rows.length ? 'results' : 'none'; if (state.su.step === 2) suOpen(); if (f.phase === 'searching') setTimeout(tick, 380); }; setTimeout(tick, 380); };
A.suFindStop = () => { const f = state.su.find; f.phase = f.rows.length ? 'results' : 'none'; suOpen(); };
C.suFindPick = (v, [id]) => { state.su.find.picked[id] = !!v; suOpen(); };
function suBringIn(rows) { const n = rows.reduce((k, r) => k + fsNew(r), 0); state.su.brought = { songs: n, libs: rows.length }; toast(`${fmtN(n)} songs are coming in from ${rows.length} ${rows.length === 1 ? 'library' : 'libraries'}`); }
A.suScreen = ([which, name]) => { state.su[which] = name; suOpen(); };
function suTest() { const d = decks().find(x => x.song && x.seq && x.seq.length); if (d) go(d.key, 0); toast(state.su.aud === 'Not now' ? 'A test slide is up, but no screen is chosen to show it' : `A test slide is on ${state.su.aud}. Esc clears it`); }
function suFinish() {
  const u = state.su;
  mutate(() => { DOC.settings.langs = [...u.langs]; DOC.settings.setupDone = true;
    if (u.sp != null && u.sp !== u.spWas) { setKeyStyle(u.sp ? 'softprojector' : 'softpresenter'); DOC.settings.endMark = u.sp; }      // only a changed answer
    const rows = B().rows; if (!u.skipped[2]) { if (u.top && BIBLE_DATA.bibles[u.top]) rows[0].bible = u.top; if (u.below && BIBLE_DATA.bibles[u.below]) { if (rows[1]) rows[1].bible = u.below; else rows.push({ bible: u.below, verse: 'verse2', ref: 'ref2' }); } else if (!u.below) rows.splice(1); } });      // the Bible page's translations line: skipped, it stays as it was
  if (Object.keys(catState().dl).length) toast(`Downloading songs from ${CATALOG.name}. You can start; they become findable as they arrive.`);
}
// A download: carries on behind the setup, and after it, with its progress; a notice says when the songs can be found.
function catDownload(l) {
  const st = catState(); if (st.dl[l] || catHave()[l]) return;
  st.dl[l] = { pct: 0 }; const step = Math.max(4, Math.round(40 / Math.max(1, CATALOG.langs[l].songs / 3000)));
  const tick = () => { const d = st.dl[l]; if (!d) return; d.pct = Math.min(100, d.pct + step);
    if (d.pct >= 100) { delete st.dl[l]; st.have[l] = { at: Date.now() }; toast(`${fmtN(CATALOG.langs[l].songs)} ${CATALOG.langs[l].en} songs from ${CATALOG.name} can be found now`); if (state.mode === 'show' && !state.sheet) renderShowLeft(); }
    const p = $('suProgress'); if (p) put(p, suProgress()); const pct = document.querySelector('.su-pct'); if (pct && state.su) { const dl = Object.keys(st.dl); pct.textContent = dl.length ? Math.round(dl.reduce((n, x) => n + st.dl[x].pct, 0) / dl.length) + '%' : 'done'; }
    if (st.dl[l]) setTimeout(tick, 350); };
  setTimeout(tick, 350);
}

// Settings › Integrations: the catalog's languages, updates and credit. Nothing names it on the audience's screens unless chosen.
function catCard(card) {
  // The songbooks in three groups, as the app has them (24 November, 0a0212e): those on this computer, those recommended
  // (the church's languages; the app recommends the operator's language until it asks which languages the church shows),
  // then the other languages
  const st = catState(), langs = CAT_LANGS.filter(l => CATALOG.langs[l].songs), have = catHave();
  const church = DOC.settings.langs && DOC.settings.langs.length ? DOC.settings.langs : ['en'];
  const row = l => { const L = CATALOG.langs[l], got = have[l], dl = st.dl[l];
    return stLine(L.name, got ? html`<button class="btn" data-a="say:Checking ${L.en} songs for changes">Update Now</button><button class="btn" data-a="catDrop:${l}">Remove</button>` : dl ? html`<span class="sub">Downloading · ${dl.pct}%</span>` : html`<button class="btn" data-a="catGet:${l}">Download</button>`,
      got ? `${fmtN(L.songs)} songs · checked ${suAgo(got.at)}` : `${fmtN(L.songs)} songs · ${L.mb} to download · ${L.disk} on this computer`); };
  const group = (title, ls) => ls.length ? html`<div class="st-group"><span class="cap">${title}</span>${ls.map(row)}</div>` : '';
  return card(CATALOG.name, 'Free songbooks, one for each language', [
    group('On this computer', langs.filter(l => have[l])), group('Recommended', langs.filter(l => !have[l] && church.includes(l))), group('Other languages', langs.filter(l => !have[l] && !church.includes(l))),
    stLine('Second language', onoff(DOC.settings.catLinked !== false, 'catLinkedSet'), 'A song’s version in your second language comes along below it, group by group, when it has one'),
    stLine('Name it in the copyright line', onoff(!!DOC.settings.catCredit, 'catCreditSet'), `Adds “Songs: ${CATALOG.name}” where the copyright line shows, on the audience’s screens. Off unless you choose it`),
    html`<p class="lede" style="margin:10px 0 12px">Songs you haven’t changed are brought up to date about once a month, never while something is on screen. A song you changed is never overwritten: its details say when a newer version is there.</p>`],
    html`<button class="btn sm" data-a="catSite">${CATALOG.site} ↗</button>`);
}
A.catGet = ([l]) => { catDownload(l); render(); };
A.catDrop = ([l]) => catRemove(l, () => { closeSheet(); render(); });
A.catLinkedSet = () => mutate(() => { DOC.settings.catLinked = DOC.settings.catLinked === false; });
A.catCreditSet = () => mutate(() => { DOC.settings.catCredit = !DOC.settings.catCredit; });

/* ═════════ drag.js ═════════ */
// Dragging: slides and playlist items into a new order, songs onto a playlist or library, pictures and videos onto slides, items and placeholders.
'use strict';

let dragging = null;
const dragOf = el => { const d = el && el.closest && el.closest('[data-drag]'); if (!d) return null; const n = d.dataset.drag.indexOf(':'); return { kind: d.dataset.drag.slice(0, n), args: d.dataset.drag.slice(n + 1).split(','), el: d }; };
// Which half of the thing the pointer is over: dropping lands after it in the far half, before it in the near half.
const farHalf = (el, e, across) => { const r = el.getBoundingClientRect(); return across ? e.clientX > r.left + r.width / 2 : e.clientY > r.top + r.height / 2; };
function dropFor(el, e = {}) {      // what dropping here would do, or null
  if (!dragging || !el.closest) return null;
  const k = dragging.kind, over = dragOf(el), src = el.closest('[data-a^="src:"]'), slot = el.closest('[data-a^="fillSlot:"]'), bar = el.closest('.grp-h[id^="deck-"]');
  if (k === 'slide' && over && over.kind === 'slide' && over.args[0] === dragging.args[0] && over.el !== dragging.el) { const sg = deckByKey(over.args[0]).song;
    if (sg && arrOf(sg) && sg.slides[+over.args[1]].group !== sg.slides[+dragging.args[1]].group) return null; }      // under an arrangement the groups stand where the arrangement puts them: a slide moves only among its own group
  if (k === 'slide' && over && over.kind === 'slide' && over.args[0] === dragging.args[0] && over.el !== dragging.el) return { el: over.el, what: 'moveSlide', to: +over.args[1], after: farHalf(over.el, e, true), across: true };
  if (k === 'item' && over && over.kind === 'item' && over.el !== dragging.el) return { el: over.el, what: 'moveItem', to: over.args[0], after: farHalf(over.el, e) };
  if (k === 'find') {      // from the find list: only into the list shown (the owner, 23 November: to put it elsewhere, open that first). Into the open
    // playlist at the line or onto a placeholder; into the library listed, songs only. The chooser doesn't come up.
    const song = dragging.args[0] !== 'passage', slotRow = over && over.kind === 'item' && (byId(playlist().items, over.args[0]) || {}).kind === 'placeholder';
    if (over && over.kind === 'item' && state.src.type === 'pl') return slotRow && song ? { el: over.el, what: 'findInSlot', to: over.args[0], into: true } : { el: over.el, what: 'findToItem', to: over.args[0], after: farHalf(over.el, e) };
    if (song && state.src.type === 'lib' && state.src.id !== 'all' && el.closest('#left .items')) return { el: el.closest('#left .items'), what: 'findTo', type: 'lib', id: state.src.id, into: true };
    return null;
  }
  if (k === 'edtile' && over && over.kind === 'edtile' && over.args[0] === dragging.args[0] && over.el !== dragging.el) return { el: over.el, what: 'moveEdTile', to: over.args[1], after: farHalf(over.el, e, false) };
  // In the media strip a tile drags to a new place, in All Media as in a media playlist (the owner, 28 November: "this is big
  // and we should add ability to reorder"). An ink line shows where it lands; the other tiles stay still until the drop.
  if (k === 'media' && over && over.kind === 'media' && over.el !== dragging.el && over.el.closest('.bin')) return { el: over.el, what: 'moveMedia', to: over.args[0], after: farHalf(over.el, e, true), across: true };
  if (k === 'edslide' && over && over.kind === 'edslide' && over.el !== dragging.el) return { el: over.el, what: 'moveEdSlide', to: +over.args[0], after: farHalf(over.el, e) };
  if (k === 'arr') {       // anywhere along the arrangement is a place to drop: the nearest piece decides, and the side of it the pointer is on
    const row = el.closest('.sh-arr'); if (!row || row.dataset.arr !== dragging.args[0]) return null;
    const x = e.clientX || 0, y = e.clientY || 0, chips = [...row.querySelectorAll('[data-drag^="arr:"]')]; let best = null, bd = Infinity;
    for (const c of chips) { const r = c.getBoundingClientRect(), dist = Math.abs(y - (r.top + r.height / 2)) * 4 + Math.abs(x - (r.left + r.width / 2)); if (dist < bd) { bd = dist; best = c; } }
    if (!best) return null;
    const r = best.getBoundingClientRect(), after = x > r.left + r.width / 2, i = chips.indexOf(best), me = chips.indexOf(dragging.el);
    if (best === dragging.el || (after && i + 1 === me) || (!after && i - 1 === me)) return { el: dragging.el, what: 'stay' };      // it would land where it already is
    return { el: best, what: 'moveArr', to: +best.dataset.drag.split(',')[1], after, across: true };
  }
  if (k === 'step' && over && over.kind === 'step' && over.args[0] === dragging.args[0] && over.el !== dragging.el) return { el: over.el, what: 'moveStep', to: +over.args[1], after: farHalf(over.el, e) };
  if (k === 'track' && over && over.kind === 'track' && over.args[0] === dragging.args[0] && over.el !== dragging.el) return { el: over.el, what: 'moveTrack', to: +over.args[1], after: farHalf(over.el, e) };
  if (k === 'song' && src) { const [type, id] = src.dataset.a.slice(4).split(','); if (type === 'pl' || (type === 'lib' && id !== 'all')) return { el: src, what: 'songTo', type, id }; }
  if (k === 'media') {
    // Onto a song (the owner, 11 December: "i should be able to drag any media in media bin into a slide/song and it should add it as
    // a slide or should be able to place it anywyere in the song"). Near a slide's edge it goes in as a slide of its own, there: a
    // line shows the place, as when a slide is moved. On a slide's middle it goes behind that slide's words, as before. In the
    // room after the last slide it becomes the last slide.
    if (over && over.kind === 'slide' && deckByKey(over.args[0]).song) { const r = over.el.getBoundingClientRect(), across = over.el.classList.contains('slide'), f = across ? (e.clientX - r.left) / r.width : (e.clientY - r.top) / r.height;
      return f < .3 || f > .7 ? { el: over.el, what: 'mediaSlideAt', key: over.args[0], s: +over.args[1], after: f > .5, across } : { el: over.el, what: 'mediaOnSlide', key: over.args[0], s: +over.args[1] }; }
    { const room = !over && el.closest('#slides .grid, #slides .sh-list, #slides .sh-tbl'), tiles = room ? [...room.querySelectorAll('[data-drag^="slide:"]')] : []; let best = null, bd = Infinity;      // between two slides, or past the last: the nearest slide and the side of it the pointer is on decide
      for (const c of tiles) { const r = c.getBoundingClientRect(), dist = Math.hypot((e.clientX || 0) - (r.left + r.width / 2), ((e.clientY || 0) - (r.top + r.height / 2)) * (c.classList.contains('slide') ? 3 : 1)); if (dist < bd) { bd = dist; best = c; } }
      const bo = best && dragOf(best);
      if (bo && deckByKey(bo.args[0]).song) { const across = best.classList.contains('slide'); return { el: best, what: 'mediaSlideAt', key: bo.args[0], s: +bo.args[1], after: farHalf(best, e, across), across }; } }
    if (over && over.kind === 'item') return { el: over.el, what: 'mediaAfterItem', to: over.args[0] };
    if (slot) return { el: slot, what: 'mediaInSlot', id: slot.dataset.a.split(':')[1] };
    if (bar) { const d = deckByKey(bar.id.slice(5)); if (d && d.song) return { el: bar, what: 'mediaAsSlide', key: d.key }; }
  }
  return null;
}
const clearDropMarks = () => document.querySelectorAll('.dropping').forEach(x => x.classList.remove('dropping', 'drop-after', 'drop-across', 'drop-into'));
document.addEventListener('dragstart', e => {
  const d = dragOf(e.target); if (!d) return;
  d.x = e.clientX; d.y = e.clientY;
  dragging = d; d.el.classList.add('drag-src'); document.body.classList.add('is-dragging'); if (d.kind === 'song') document.body.classList.add('is-dragging-song'); if (d.kind === 'find') document.body.classList.add('is-dragging-find');      // the find list stays open; the chooser shows for songs from the song list only
  try { e.dataTransfer.setData('text/plain', d.el.dataset.drag); e.dataTransfer.effectAllowed = 'copyMove'; } catch (_) { /* a scripted drag has no data transfer */ }
});
document.addEventListener('dragover', e => { if (dragging) { const o = dragOf(e.target); dragging.home = !!o && o.el === dragging.el; } const t = dropFor(e.target, e); clearDropMarks(); if (!t) return; e.preventDefault(); if (t.what === 'stay') return; t.el.classList.add('dropping'); if ('after' in t) { t.el.classList.toggle('drop-after', t.after); t.el.classList.toggle('drop-across', !!t.across); } else t.el.classList.add('drop-into'); });
document.addEventListener('dragend', e => {
  const d = dragging; dragging = null; clearDropMarks(); if (d) d.el.classList.remove('drag-src'); document.body.classList.remove('is-dragging', 'is-dragging-song', 'is-dragging-find'); pointerHeld = false; flushRender();
  if (d && Math.hypot(e.clientX - d.x, e.clientY - d.y) > 10) return;      // it really was dragged, then brought back: that is a change of mind, not a click
  if (d && d.home && d.el.isConnected && d.el.dataset.a) act(d.el.dataset.a, d.el, e);      // a sloppy click: it ended on the thing it started on
});
document.addEventListener('drop', e => {
  const t = dropFor(e.target, e), d = dragging; if (!t) return; if (t.what === 'stay') return e.preventDefault();      // not a place to drop: the drag's end decides what happens
  dragging = null; clearDropMarks(); if (d) d.el.classList.remove('drag-src'); document.body.classList.remove('is-dragging', 'is-dragging-song', 'is-dragging-find'); pointerHeld = false; e.preventDefault();
  mutate(() => {
    if (t.what === 'moveSlide') {       // the picked slides move together, in their order; the slide on screen stays on screen
      const key = d.args[0], from = +d.args[1], sl = deckByKey(key).song.slides, idx = targets(key, from), moving = idx.map(i => sl[i]), before = sl[t.to];
      if (moving.includes(before)) return;
      [...idx].reverse().forEach(i => sl.splice(i, 1)); sl.splice(sl.indexOf(before) + (t.after ? 1 : 0), 0, ...moving); state.picked = { deck: null, set: [] };
    }
    if (t.what === 'moveItem') {      // the picked items move together, in their order, to the one line
      const items = playlist().items, ids = itemSel().includes(d.args[0]) ? itemSel() : [d.args[0]], moving = items.filter(i => ids.includes(i.id)), before = byId(items, t.to);
      if (moving.includes(before)) return; moving.forEach(it => items.splice(items.indexOf(it), 1)); items.splice(items.indexOf(before) + (t.after ? 1 : 0), 0, ...moving); }
    if (t.what.startsWith('find')) {      // a slide found by its words brings its whole song. The search and its results stay, for the next one, and the
      // view stays on what is open: the new item flashes where it landed and opens when clicked (the owner, 26 November)
      let [kind, ...a] = d.args; if (kind === 'cat') { const j = catJoin(a[0]); kind = 'song'; a = [j.id]; if (j.from.with) toast(`“${j.title}” is in your library now, with its ${CATALOG.langs[j.from.with].en} version below`); }      // from the catalog: it joins the library as it goes in
      const item = () => kind === 'song' ? { id: newId('it'), kind: 'song', song: a[0] } : { id: newId('it'), kind: 'passage', passage: { book: a[0], chapter: +a[1], from: +a[2], to: +a[3] } };
      const name = kind === 'song' ? songById(a[0]).title : `${a[0]} ${a[1]}:${a[2]}${a[3] !== a[2] ? '-' + a[3] : ''}`;
      if (t.what === 'findToItem') { const items = playlist().items, it = item(); items.splice(items.indexOf(byId(items, t.to)) + (t.after ? 1 : 0), 0, it); dropFlash(it.id); }
      if (t.what === 'findInSlot') { const it = byId(playlist().items, t.to); it.song = a[0]; dropFlash(it.id); }
      if (t.what === 'findTo' && t.type === 'pl') { const p = byId(DOC.playlists, t.id); p.items.push(item()); toast(`Added ${name} to ${p.name}.`); }
      if (t.what === 'findTo' && t.type === 'lib') { const l = byId(DOC.libraries, t.id); if (!l.songs.includes(a[0])) l.songs.push(a[0]); toast(`Added ${name} to ${l.name}.`); }
      renderFind(); $('find').blur(); }      // the words and results stay, but the box gives up the keyboard: Space, the arrows and a clicker run the show at once (the app, 27 November)
    if (t.what === 'moveEdTile') {      // templates (within the set shown), props, stage layouts and themes, as slides are
      const [kind, id] = d.args, th = edTarget().theme, L = { tpl: th && th.templates, prop: DOC.props, layout: DOC.stageLayouts, theme: DOC.themes }[kind];
      if (L) { const it = byId(L, id), before = byId(L, t.to); if (kind === 'theme' && before && before.builtIn && !t.after) return; if (it && before && it !== before) { L.splice(L.indexOf(it), 1); L.splice(L.indexOf(before) + (t.after ? 1 : 0), 0, it); } } }
    if (t.what === 'moveMedia') mediaMove(d.args[0], t.to, t.after);      // the order shown is the order played; what is on screen stays on screen
    if (t.what === 'moveEdSlide') { const tt = edTarget(), sl = tt.song.slides, it = sl[+d.args[0]], before = sl[t.to]; sl.splice(sl.indexOf(it), 1); sl.splice(sl.indexOf(before) + (t.after ? 1 : 0), 0, it); it.group = before.group; state.edit.target.k = sl.indexOf(it); }      // it takes the group of the slide it lands beside
    if (t.what === 'moveArr') arrMove(arrOf(songById(d.args[0])).groups, +d.args[1], t.to, t.after);
    if (t.what === 'moveStep') { const st = byId(DOC.macros, d.args[0]).steps, from = +d.args[1]; let to = t.to + (t.after ? 1 : 0); if (from < to) to--; st.splice(to, 0, st.splice(from, 1)[0]); }
    if (t.what === 'moveTrack') { const pl = byId(DOC.audio, d.args[0]), from = +d.args[1]; let to = t.to + (t.after ? 1 : 0); if (from < to) to--; trackMove(pl, from, to); }
    if (t.what === 'songTo') { const ids = (state.songPick.includes(d.args[0]) ? state.songPick : [d.args[0]]).map(id => id.startsWith('wla-') ? catJoin(id.slice(4)).id : id);      // a catalog song joins the library as it goes
      if (t.type === 'pl') { const p = byId(DOC.playlists, t.id); ids.forEach(id => p.items.push({ id: newId('it'), kind: 'song', song: id })); toast(ids.length > 1 ? `Added ${ids.length} songs to ${p.name}.` : `Added ${songById(ids[0]).title} to ${p.name}.`); }
      else { const l = byId(DOC.libraries, t.id); ids.forEach(id => { if (!l.songs.includes(id)) l.songs.push(id); }); toast(ids.length > 1 ? `Added ${ids.length} songs to ${l.name}.` : `Added ${songById(ids[0]).title} to ${l.name}.`); }
      state.songPick = []; }
    if (t.what === 'mediaOnSlide') targets(t.key, t.s).forEach(i => { deckByKey(t.key).song.slides[i].media = d.args[0]; });
    if (t.what === 'mediaSlideAt') { const m = mediaById(d.args[0]), sl = deckByKey(t.key).song.slides, by = sl[t.s], ns = slide(by.group, '', '', { media: m.id, label: mediaLabel(m), objects: [] });      // it joins the group of the slide it lands beside, so an arrangement sings it there
      sl.splice(t.s + (t.after ? 1 : 0), 0, ns); state.picked = { deck: null, set: [] }; state.flash = ns.id; setTimeout(() => { if (state.flash === ns.id) { state.flash = null; render(); } }, 1400); }
    if (t.what === 'mediaAfterItem') { const items = playlist().items; items.splice(items.indexOf(byId(items, t.to)) + 1, 0, { id: newId('it'), kind: 'media', media: d.args[0] }); }
    if (t.what === 'mediaInSlot') { const it = byId(playlist().items, t.id); it.kind = 'media'; it.media = d.args[0]; delete it.song; }
    if (t.what === 'mediaAsSlide') { const m = mediaById(d.args[0]); deckByKey(t.key).song.slides.push(slide('', '', '', { media: m.id, label: m.name, objects: [] })); }
  });
});

/* ═════════ files.js ═════════ */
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

/* ═════════ remote-words.js ═════════ */
'use strict';
// The remote page's words in the app's languages: built by translation-review/es/build-remote-table.js from the app's
// own tables (crates/sp-app/locales) and remote-map.json. Don't edit by hand: rebuild. Read by remote-lang.js.
const REMOTE_WORDS = {
 "de": {
  "exact": {
   "A Bible passage…": "Bibelstelle…",
   "A header…": "Überschrift…",
   "A Library Folder…": "Bibliotheksordner…",
   "A media playlist": "Medienliste",
   "A picture or video": "Bild oder Video",
   "A placeholder…": "Platzhalter…",
   "A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come.": "Ein Ablauf ist das Programm eines Gottesdienstes: Lieder, Bibelstellen, Bilder und Videos in der Reihenfolge, in der sie drankommen.",
   "A question is waiting: click to answer it": "Eine Frage wartet: Klicke, um sie zu beantworten",
   "a service, in order": "ein Gottesdienst, der Reihe nach",
   "A small tag beside each button with its key. Also in Settings › Keys.": "Ein kleines Schild neben jeder Schaltfläche mit ihrer Taste. Auch unter Einstellungen › Tasten.",
   "A Song Bundle…": "Liedbündel…",
   "A song…": "Lied…",
   "A–Z": "A–Z",
   "Actions": "Aktionen",
   "Add a Bible passage": "Bibelstelle hinzufügen",
   "Add a header": "Überschrift hinzufügen",
   "Add a song": "Lied hinzufügen",
   "Add a track to this playlist": "Füge dieser Liste einen Track hinzu",
   "Add pictures or videos": "Bilder oder Videos hinzufügen",
   "Add pictures or videos to show behind the words": "Füge Bilder oder Videos hinzu, die hinter dem Text gezeigt werden",
   "Add Slide": "Folie hinzufügen",
   "Add the Sample Backgrounds": "Beispielhintergründe hinzufügen",
   "Add to playlist": "Zum Ablauf hinzufügen",
   "Add to Playlist": "Zu einem Ablauf hinzufügen",
   "Adding music is done at the computer for now.": "Musik wird vorerst am Computer hinzugefügt.",
   "Adding pictures and videos from here comes with the next step. Add them at the computer for now.": "Bilder und Videos von hier aus hinzufügen kommt mit dem nächsten Schritt. Füge sie vorerst am Computer hinzu.",
   "Advanced": {
    "in": [
     [
      ".st-navg",
      "Erweitert"
     ]
    ],
    "else": "Mehr"
   },
   "All Media": "Alle Medien",
   "Announce": "Ankündigungen",
   "Arrangement": "Arrangement: die Teile des Lieds in anderer Reihenfolge spielen",
   "As listed": "Original",
   "Audience": "Saal",
   "Audience screens on or off (⇧⌘1)": "Bildschirme im Saal ein- oder ausschalten (⇧⌘1)",
   "Audience screens, stage screens, on or off": "Bildschirme im Saal, Bildschirme auf der Bühne ein- oder ausschalten",
   "Audio": "Audio",
   "Audio playlist": "Audioliste",
   "Back 15 seconds": "15 Sekunden zurück",
   "Bible": "Bibel",
   "Bible, too (Bold while editing a slide)": "Auch Bibel (beim Bearbeiten einer Folie: Fett)",
   "Blinds": "Jalousie",
   "Cancel": "Abbrechen",
   "Changing songs, playlists and settings is done at the computer for now. Running the show works from here.": "Lieder, Abläufe und Einstellungen werden vorerst am Computer geändert. Den Gottesdienst kannst du von hier aus fahren.",
   "Changing things": "Ändern",
   "Checkerboard": "Schachbrett",
   "Choose": "Wählen",
   "Choose a library or playlist (⌘P)": "Ablauf oder Bibliothek wählen (⌘P)",
   "Choose a song…": "Lied wählen…",
   "Choosing from the menu bar is done at the computer, not from the remote page.": "Punkte in der Menüleiste wählst du am Computer, nicht über die Fernsteuerung.",
   "Choosing the stage layouts": "Die Auswahl der Bühnenlayouts",
   "CLEAR": {
    "in": [
     [
      ".video-points",
      "AUSBLENDEN"
     ]
    ],
    "else": "LEER"
   },
   "AT THE END": "AM ENDE",
   "STARTS AT": "BEGINNT BEI",
   "ENDS AT": "ENDET BEI",
   "STOP": "STOPP",
   "LOOP": "SCHLEIFE",
   "NEXT": "WEITER",
   "Clear All": "Alles ausblenden",
   "Clear everything": "Alles ausblenden",
   "Clear it": "Ausblenden",
   "Clear the slide, media, props, audio or messages: the layer keys under the preview": "Folie, Medien, Grafiken, Audio oder Nachrichten ausblenden: die Ebenentasten unter der Vorschau",
   "Clearing": "Ausblenden",
   "Click to show it": "Zum Zeigen klicken",
   "Clock": "Uhr",
   "Close": "Schließen",
   "comes to the remote page with the next step. Use the computer for now.": "kommt mit dem nächsten Schritt auf die Fernsteuerungsseite. Nutze vorerst den Computer.",
   "Connect": "Verbinden",
   "Connected": "Verbunden",
   "Connecting…": "Wird verbunden…",
   "Continuous": "Durchgehend",
   "Copy": "Kopieren",
   "Copy Style": "Stil kopieren",
   "Copy, cut, paste the picked slides (objects in Edit)": "Ausgewählte Folien kopieren, ausschneiden, einfügen (im Editor: Objekte)",
   "Could not sign in.": "Die Anmeldung hat nicht geklappt.",
   "Crossfade": "Überblenden",
   "Cut": {
    "in": [
     [
      "#foot",
      "Schnitt"
     ]
    ],
    "else": "Ausschneiden"
   },
   "Delete": {
    "in": [
     [
      ".ui-keys",
      "Entf"
     ]
    ],
    "else": "Löschen"
   },
   "Delete Song from Library…": "Lied aus der Bibliothek löschen…",
   "Delete what is picked: what Undo brings back goes at once (playlist items, slides, a media playlist’s items); songs in a library, pictures in the bin and screens ask first": "Ausgewähltes löschen: Was „Widerrufen“ zurückholt, ist sofort weg (Einträge im Ablauf, Folien, Einträge einer Medienliste); bei Liedern in einer Bibliothek, Bildern in der Mediathek und Bildschirmen wird erst nachgefragt",
   "Delete…": "Löschen…",
   "Details": "Details: Autor, Verlag und CCLI-Nummer des Lieds",
   "Disable": "Folie deaktivieren",
   "Disconnected at the computer: click to connect again": "Am Computer getrennt: Klick, um wieder zu verbinden",
   "Dissolve": "Blende",
   "Done": "Fertig",
   "Door": "Tür",
   "Drag it into a playlist": "Zieh es in einen Ablauf",
   "Drag it into a playlist or a library": "Zieh es in einen Ablauf oder eine Bibliothek",
   "Drag to give the media more rows, or fewer": "Ziehen, um den Medien mehr oder weniger Reihen zu geben",
   "Duplicate": "Duplizieren",
   "Edit": {
    "in": [
     [
      "#modes",
      "Editor"
     ]
    ],
    "else": "Bearbeiten"
   },
   "Edit this slide": "Diese Folie bearbeiten",
   "Edit Words": "Text bearbeiten",
   "Every other transition": "Alle anderen Übergänge und wie lange sie dauern",
   "every song you keep": "alle deine Lieder",
   "Fade": "Verblassen",
   "Fade Black": "Über Schwarz",
   "Fade White": "Über Weiß",
   "Fill with Song…": "Mit Lied füllen…",
   "Filter": "Filtern",
   "Find a song, a line or a verse": "Lied, Zeile oder Vers suchen",
   "Find a song, a line, or a verse": "Lied, Zeile oder Vers suchen",
   "First slide of the song, or verse in Bible": "Erste Folie des Lieds, oder erster Vers in der Bibel",
   "Flip": "Umdrehen",
   "Fly In": "Einfliegen",
   "Forward 15 seconds": "15 Sekunden vor",
   "Go to Next": "Automatisch weiter",
   "Go to the slide on screen": "Zur Folie gehen, die gerade live ist",
   "Going places": "Gehe zu",
   "Grid": "Raster",
   "Group": "Teil",
   "Hide": "Ausblenden",
   "Hide the media strip": "Medienleiste verbergen",
   "Hot Key…": "Tastenkürzel…",
   "How long one track fades into the next": "Wie lange ein Track in den nächsten überblendet",
   "Import Songs": "Lieder importieren",
   "Import songs or slides": "Lieder oder Folien importieren",
   "Import…": "Importieren…",
   "In Edit: a new text box, duplicate, pick everything": "Im Editor: neues Textfeld, duplizieren, alles auswählen",
   "In Edit: nudge the picked object (Shift for one pixel)": "Im Editor: ausgewähltes Objekt verschieben (mit Umschalt um ein Pixel)",
   "Iris": "Iris",
   "is empty": "ist leer",
   "Jump to a group (C for the chorus), or a slide’s own hot key": "Zu einem Liedteil springen (C für den Refrain) oder zur eigenen Schnelltaste einer Folie",
   "Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)": "Weiterspielen, bis gestoppt wird: nach dem letzten Track wieder mit dem ersten beginnen (ist „Nacheinander“ aus, diesen Track wiederholen)",
   "Keys": "Tasten",
   "Label": "Bezeichnung",
   "Last slide of the song, or verse in Bible": "Letzte Folie des Lieds, oder letzter Vers in der Bibel",
   "Library": "Bibliothek",
   "Longest": "Längste",
   "Looking up the Bible comes to the remote page with the next step. Use the Bible page at the computer for now.": "Das Nachschlagen in der Bibel kommt mit dem nächsten Schritt auf die Fernsteuerungsseite. Nutze vorerst die Bibel-Ansicht am Computer.",
   "Loop": {
    "in": [
     [
      ".lv-audio",
      "Schleife"
     ]
    ],
    "else": "Schleife"
   },
   "Macros": "Makros",
   "Media": "Medien",
   "Media Playlists": "Medienlisten",
   "Menus and windows": "Menüs und Fenster",
   "Messages": "Nachrichten",
   "More": "Mehr",
   "Move": "Auswahl bewegen",
   "Move Down": "Nach unten",
   "Move Earlier": "Früher",
   "Move In": "Hereinfahren",
   "Move Later": "Später",
   "Move Up": "Nach oben",
   "Mute": "Stummschalten",
   "New": "Neuer Timer",
   "New library": "Neue Bibliothek",
   "New Media Playlist…": "Neue Medienliste…",
   "New playlist": "Neuer Ablauf",
   "New song": "Neues Lied",
   "Next": "Weiter",
   "Next at the end of a song goes on to the next song": "„Weiter“ am Ende eines Lieds geht zum nächsten Lied",
   "Next slide": "Nächste Folie",
   "Next track": "Nächster Track",
   "No song is open": "Kein Lied geöffnet",
   "No songs here yet. Make one, import some, or drag songs onto this library’s name.": "Hier sind noch keine Lieder. Erstelle eins, importiere welche oder ziehe Lieder auf den Namen dieser Bibliothek.",
   "No tracks yet. Add music files from this computer.": "Noch keine Tracks. Füge Musikdateien von diesem Computer hinzu.",
   "Not connected to SoftPresenter.": "Keine Verbindung zu SoftPresenter.",
   "Notes": "Notizen",
   "Nothing found": "Nichts gefunden",
   "Nothing showing": "Nichts aktiv",
   "Nothing to play": "Nichts zum abspielen",
   "Nothing to redo": "Nichts zu wiederholen",
   "Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.": "Nichts zu melden. Hier erscheinen Probleme, Fragen und was außer Sicht geschieht (etwas zu einem anderen Ablauf hinzugefügt, eine Datei gelesen oder geschrieben).",
   "Nothing to undo": "Nichts zu widerrufen",
   "Notices": "Meldungen",
   "Off": {
    "in": [
     [
      ".ui-sw",
      "Aus"
     ],
     [
      "#outAudience, #outStage",
      "Aus"
     ]
    ],
    "else": "Aus"
   },
   "ON": "EIN",
   "ON SCREEN": "LIVE",
   "Open": "Öffnen",
   "Open a group of choices; go back": "Untermenü öffnen; zurück",
   "Open Timers, Messages, Props, Macros, Stage, Audio, VoxLive": "Timer, Nachrichten, Grafiken, Makros, Bühne, Audio, VoxLive öffnen",
   "Or use the sample backgrounds": "Oder Beispielhintergründe",
   "Order": "Ordnen",
   "Password": "Passwort",
   "Paste": "Einfügen",
   "Paste Style": "Stil einfügen",
   "Pause": "Pause",
   "Pick several in the left column: grow the pick, or pick them all": "Mehrere in der linken Spalte auswählen: die Auswahl erweitern oder alle auswählen",
   "Picture": "Bild",
   "Placeholder": "Platzhalter",
   "Play": "Abspielen",
   "Play on Announcements Layer": "Auf der Ankündigungsebene abspielen",
   "Play the tracks in a random order": "Die Tracks in zufälliger Reihenfolge abspielen",
   "Play through": "Nacheinander",
   "Playing": "Läuft",
   "Playlist": "Ablauf",
   "Playlists": "Abläufe",
   "Playlists and libraries": "Abläufe und Bibliotheken",
   "Press / to search from anywhere": "Drück /, um von überall zu suchen",
   "Prev": "Zurück",
   "Previous": "Zurück",
   "Previous slide": "Vorherige Folie",
   "Previous track": "Vorheriger Track",
   "Props": "Grafiken",
   "Push": "Schieben",
   "Quick Help": "Schnellhilfe",
   "Quick Help: switch it on, then point at anything to see what it does. For every key, press ?": "Schnellhilfe: Schalte sie ein und zeige dann auf etwas, um zu sehen, was es tut. Für alle Tasten drücke ?",
   "Ready": "Bereit",
   "Reconnecting…": "Verbindung wird wiederhergestellt …",
   "Redo": "Wiederholen",
   "Remote Control": "Fernsteuerung",
   "Remove from Playlist": "Aus dem Ablauf entfernen",
   "Rename": "Umbenennen",
   "Reset": "Zurücksetzen",
   "Reveal": "Aufdecken",
   "Running the slides": "Folien steuern",
   "s": "s",
   "Scaling": "Skalierung",
   "Service": "Ablauf",
   "Service (⌥S)": "Ablauf (⌥S)",
   "Service, Bible (ready for a reference), Edit (in the app ⌘1 ⌘2 ⌘3; a browser keeps those)": "Ablauf, Bibel (bereit für eine Bibelstelle), Editor (in der App ⌘1 ⌘2 ⌘3; ein Browser behält diese für sich)",
   "Settings": "Einstellungen",
   "Settings are changed at the computer.": "Einstellungen werden am Computer geändert.",
   "Show": "Zeigen",
   "Show a message": "Eine Nachricht zeigen",
   "Show keys on buttons": "Tasten an Schaltflächen anzeigen",
   "Show that picture or video": "Dieses Bild oder Video zeigen",
   "Shuffle": "Zufällig",
   "Sign In": "Anmelden",
   "Sign Out of This Device…": "Von diesem Gerät abmelden …",
   "Signing in…": "Anmeldung läuft …",
   "Slide": "Folie",
   "Slide size": "Foliengröße",
   "Slides…": "Folien…",
   "SoftPresenter Remote Control": "SoftPresenter Fernsteuerung",
   "Something went wrong: click to see": "Etwas ist schiefgegangen: Klicke, um es anzusehen",
   "Song": "Lied",
   "Song Files…": "Lieddateien…",
   "Song libraries": "Liedbibliotheken",
   "Sound": "Ton",
   "Split": "Teilen",
   "Stage": "Bühne",
   "Stage screens on or off (⇧⌘2)": "Bildschirme auf der Bühne ein- oder ausschalten (⇧⌘2)",
   "Start that timer, show that message or prop, run that macro, switch the stage to that layout, play that track": "Diesen Timer starten, diese Nachricht oder Grafik zeigen, dieses Makro ausführen, die Bühne auf dieses Layout umschalten, diesen Track abspielen",
   "Stop": "Stopp",
   "Swap": "Tauschen",
   "Table": "Tabelle",
   "Template": "Vorlage",
   "The car with the lights on, please": "Das Auto mit eingeschaltetem Licht, bitte",
   "The computer didn't answer.": "Der Computer hat nicht geantwortet.",
   "The item above or below, picked at its first slide; in Bible, the verse before or after": "Eintrag darüber oder darunter; in der Bibel den Vers davor oder danach auswählen",
   "The keys listed in Settings › Keys do what it says there. Any other key can be added.": "Die Tasten unter Einstellungen › Tasten tun, was dort steht. Jede andere Taste lässt sich hinzufügen.",
   "The live tools": "Live-Werkzeuge",
   "The menu for the slide on screen": "Das Menü der Folie, die gerade live ist",
   "The picked slide or verse goes on screen (after a search, or ↑ ↓)": "Die ausgewählte Folie oder der ausgewählte Vers geht auf die Bildschirme (nach einer Suche oder ↑ ↓)",
   "then 1–9": "dann 1 … 9",
   "This device is remembered once it signs in, until it is forgotten in Settings › Phone remote on the computer.": "Dieses Gerät wird nach der Anmeldung gemerkt, bis es am Computer unter Einstellungen › Fernbedienung vergessen wird.",
   "This library has no songs yet.": "Diese Bibliothek hat noch keine Lieder.",
   "This list": "Diese Liste (unten: „Tasten an Schaltflächen anzeigen“)",
   "This sample only has": "Dieses Beispiel hat nur",
   "Timers": "Timer",
   "track": "Track",
   "Transition": "Übergang",
   "Typing in a box: bold, italic, underlined, for the words selected (or the whole box)": "Beim Tippen in einem Feld: fett, kursiv, unterstrichen, für den markierten Text (oder das ganze Feld)",
   "Undo": "Widerrufen",
   "Undo, redo": "Widerrufen, wiederholen",
   "Unmute": "Ton einschalten",
   "Volume": "Lautstärke",
   "VoxLive": "VoxLive",
   "Waiting for SoftPresenter": "Warten auf SoftPresenter",
   "Waiting for SoftPresenter to answer. Try again in a moment.": "SoftPresenter hat noch nicht geantwortet. Versuch es gleich noch einmal.",
   "When a track ends, go on to the next": "Wenn ein Track endet, zum nächsten gehen",
   "Wipe": "Wischen",
   "With nothing on screen, move the pick; Space or Page Down or Enter puts it on": "Ist nichts auf den Bildschirmen, bewegst du die Auswahl; Leertaste, Bild ab oder Enter zeigt sie",
   "Words": {
    "in": [
     [
      ".ui-sheet",
      "Text"
     ]
    ],
    "else": "Text"
   },
   "Words from Text…": "Liedtexte aus Textdateien…",
   "Words once…": "Schnellnachricht…",
   "Words only": "Nur Text",
   "Zoom In": "Hineinzoomen",
   "Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.": "Ob ein Handy, iPad oder Mac seinen Bildschirm zeigen darf, entscheidest du am Computer, nicht über die Fernsteuerung.",
   "There is no track to play. Add music at the computer.": "Es gibt keinen Track zum Abspielen. Füge am Computer Musik hinzu.",
   "Find a song, a line of its words, or a Bible verse. Press / to start typing.": "Finde ein Lied, eine Textzeile oder einen Bibelvers. Drück /, um zu tippen.",
   "Open this item. Its slides show in the middle; nothing changes on screen.": "Diesen Eintrag öffnen. Seine Folien erscheinen in der Mitte; auf den Bildschirmen ändert sich nichts.",
   "More to do with this.": "Weitere Aktionen dazu.",
   "Type to show only the items whose names have these letters.": "Tippe, um nur die Einträge anzuzeigen, deren Namen diese Buchstaben enthalten.",
   "Put this slide on screen.": "Diese Folie auf die Bildschirme bringen.",
   "Show this picture or video on the media layer, behind the words.": "Dieses Bild oder Video auf der Medienebene zeigen, hinter dem Text.",
   "Choose what goes in this empty place in the playlist.": "Wähle, was an diesen leeren Platz im Ablauf kommt.",
   "Change slides at once, with no fade.": "Folien wechseln sofort, ohne Blende.",
   "Fade from one slide to the next.": "Von einer Folie zur nächsten überblenden.",
   "How large the slides are drawn here.": "Wie groß die Folien hier gezeichnet werden.",
   "Which screens this preview shows: the audience’s or the stage’s.": "Welche Bildschirme diese Vorschau zeigt: die im Saal oder die auf der Bühne.",
   "Take everything off the screens.": "Alles von den Bildschirmen nehmen.",
   "Put this timer back to its full time.": "Diesen Timer auf seine volle Zeit zurücksetzen.",
   "Type words to show once, without keeping them as a message.": "Text eintippen, um ihn einmal zu zeigen, ohne ihn als Nachricht zu speichern.",
   "Show this message on the screens, or take it off.": "Diese Nachricht auf den Bildschirmen zeigen oder wieder wegnehmen.",
   "Choose which audio playlist plays.": "Wähle, welche Audioliste spielt.",
   "Move to another place in the track.": "Zu einer anderen Stelle im Track springen.",
   "How loud the music plays.": "Wie laut die Musik spielt.",
   "Add music to this audio playlist.": "Musik zu dieser Audioliste hinzufügen.",
   "Show or hide the playlist.": "Den Ablauf anzeigen oder verbergen.",
   "Go back to the slide before.": "Zurück zur vorherigen Folie.",
   "Go on to the next slide.": "Weiter zur nächsten Folie."
  },
  "patterns": [
   {
    "re": "^(.+) \\(⌥(\\d), then 1 to 9 for what is in it\\)$",
    "to": "{1t} (⌥{2}, dann 1 bis 9 für das, was darin ist)",
    "key": "page.tool_tab.hint"
   },
   {
    "re": "^Running SoftPresenter as (.+)$",
    "to": "SoftPresenter wird gesteuert als {1}",
    "key": "page.conn.as"
   },
   {
    "re": "^Notices: (\\d+) need you$",
    "to": "Meldungen: {1} brauchen dich",
    "key": "page.notices.many"
   },
   {
    "re": "^Counts down from (.+?)$",
    "to": "Countdown ab {1}",
    "key": "tools.timer.down_from"
   },
   {
    "re": "^(.+) (\\d+(?:\\.\\d+)?)s$",
    "to": "{1t} {2} s",
    "key": "page.transition.time"
   },
   {
    "re": "^Notices: 1 needs you$",
    "to": "Meldungen: 1 braucht dich",
    "key": "page.notices.one"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?) s$",
    "to": "{1} s",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?)s$",
    "to": "{1} s",
    "key": "common.seconds_unit"
   },
   {
    "re": "^Bible · (.+)$",
    "to": "Bibel · {1}",
    "key": "page.find.bible_tag"
   },
   {
    "re": "^Add to (.+?)$",
    "to": "Zum Ablauf {1} hinzufügen",
    "key": "left.song.add_to"
   },
   {
    "re": "^(.+?) tracks$",
    "to": "{1} Tracks",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Song · (.+)$",
    "to": "Lied · {1}",
    "key": "find.tag.song_group"
   },
   {
    "re": "^(.+?) items$",
    "to": "{1} Einträge",
    "key": "media.items"
   },
   {
    "re": "^(.+?) songs$",
    "to": "{1} Lieder",
    "key": "integrations.songbooks.songs"
   },
   {
    "re": "^(.+?) track$",
    "to": "{1} Track",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Start (.+?)$",
    "to": "Starten: {1}",
    "key": "tools.steps.timer_start"
   }
  ],
  "keys": {
   "Shift": "Umschalt"
  },
  "format": {
   "decimal": ",",
   "group": ".",
   "group_from": 4,
   "quote_open": "„",
   "quote_close": "“"
  }
 },
 "es": {
  "exact": {
   "A Bible passage…": "Un pasaje de la Biblia…",
   "A header…": "Un encabezado…",
   "A Library Folder…": "Una carpeta de biblioteca…",
   "A media playlist": "Una lista multimedia",
   "A picture or video": "Una imagen o un vídeo",
   "A placeholder…": "Un hueco…",
   "A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come.": "Una lista es el orden de un culto: canciones, pasajes de la Biblia, imágenes y vídeos, en el orden en que van.",
   "A question is waiting: click to answer it": "Hay una pregunta esperando: haz clic para responderla",
   "a service, in order": "un culto, en orden",
   "A small tag beside each button with its key. Also in Settings › Keys.": "Una etiqueta pequeña junto a cada botón con su tecla. También en Ajustes › Teclas.",
   "A Song Bundle…": "Un paquete de canciones…",
   "A song…": "Una canción…",
   "A–Z": "A–Z",
   "Actions": "Acciones",
   "Add a Bible passage": "Añadir un pasaje de la Biblia",
   "Add a header": "Añadir un encabezado",
   "Add a song": "Añadir una canción",
   "Add a track to this playlist": "Añade una pista a esta lista",
   "Add pictures or videos": "Añadir imágenes o vídeos",
   "Add pictures or videos to show behind the words": "Añade imágenes o vídeos para mostrarlos detrás de la letra",
   "Add Slide": "Añadir diapositiva",
   "Add the Sample Backgrounds": "Añadir los fondos de ejemplo",
   "Add to playlist": "Añadir a la lista",
   "Add to Playlist": "Añadir a una lista",
   "Adding music is done at the computer for now.": "Por ahora, la música se añade en el ordenador.",
   "Adding pictures and videos from here comes with the next step. Add them at the computer for now.": "Añadir imágenes y vídeos desde aquí llegará en el próximo paso. Por ahora, añádelos en el ordenador.",
   "Advanced": {
    "in": [
     [
      ".st-navg",
      "Avanzado"
     ]
    ],
    "else": "Más"
   },
   "All Media": "Todo",
   "Announce": "Anuncios",
   "Arrangement": "Arreglo: reproducir los grupos de la canción en otro orden",
   "As listed": "Como está",
   "Audience": "Público",
   "Audience screens on or off (⇧⌘1)": "Pantallas del público: encender o apagar (⇧⌘1)",
   "Audience screens, stage screens, on or off": "Pantallas del público y del escenario, encender o apagar",
   "Audio": "Audio",
   "Audio playlist": "lista de audio",
   "Back 15 seconds": "Retroceder 15 segundos",
   "Bible": "Biblia",
   "Bible, too (Bold while editing a slide)": "También Biblia (Negrita al editar una diapositiva)",
   "Blinds": "Persianas",
   "Cancel": "Cancelar",
   "Changing songs, playlists and settings is done at the computer for now. Running the show works from here.": "Por ahora, las canciones, las listas y los ajustes se cambian en el ordenador. Llevar la presentación sí se puede desde aquí.",
   "Changing things": "Cambios",
   "Checkerboard": "Tablero",
   "Choose": "Elegir",
   "Choose a library or playlist (⌘P)": "Elegir una lista o una biblioteca (⌘P)",
   "Choose a song…": "Elegir una canción…",
   "Choosing from the menu bar is done at the computer, not from the remote page.": "Elegir en la barra de menús se hace en el ordenador, no desde la página remota.",
   "Choosing the stage layouts": "Elegir los diseños del escenario",
   "CLEAR": {
    "in": [
     [
      ".video-points",
      "QUITAR"
     ]
    ],
    "else": "DESPEJADA"
   },
   "AT THE END": "AL FINAL",
   "STARTS AT": "EMPIEZA EN",
   "ENDS AT": "TERMINA EN",
   "STOP": "PARAR",
   "LOOP": "EN BUCLE",
   "NEXT": "SIGUIENTE",
   "Clear All": "Borrar todo",
   "Clear everything": "Borrar todo",
   "Clear it": "Quitarlo",
   "Clear the slide, media, props, audio or messages: the layer keys under the preview": "Quitar la diapositiva, lo multimedia, los gráficos, el audio o los mensajes: las teclas de capa bajo la vista previa",
   "Clearing": "Borrar",
   "Click to show it": "Haz clic para mostrarlo",
   "Clock": "Reloj",
   "Close": "Cerrar",
   "comes to the remote page with the next step. Use the computer for now.": "llegará a esta página en el próximo paso. Por ahora, usa el ordenador.",
   "Connect": "Conectar",
   "Connected": "Conectado",
   "Connecting…": "Conectando…",
   "Continuous": "Continuo",
   "Copy": "Copiar",
   "Copy Style": "Copiar estilo",
   "Copy, cut, paste the picked slides (objects in Edit)": "Copiar, cortar y pegar las diapositivas elegidas (objetos en Editar)",
   "Could not sign in.": "No se pudo iniciar sesión.",
   "Crossfade": "Fundido",
   "Cut": {
    "in": [
     [
      "#foot",
      "Corte"
     ]
    ],
    "else": "Cortar"
   },
   "Delete": {
    "in": [
     [
      ".ui-keys",
      "Supr"
     ]
    ],
    "else": "Eliminar"
   },
   "Delete Song from Library…": "Eliminar canción de la biblioteca…",
   "Delete what is picked: what Undo brings back goes at once (playlist items, slides, a media playlist’s items); songs in a library, pictures in the bin and screens ask first": "Eliminar lo elegido: lo que Deshacer recupera se elimina al momento (elementos de la lista, diapositivas, elementos de una lista multimedia); las canciones de una biblioteca, las imágenes de la mediateca y las pantallas preguntan antes",
   "Delete…": "Eliminar…",
   "Details": "Detalles: el autor, el editor y el número CCLI de la canción",
   "Disable": "Desactivar diapositiva",
   "Disconnected at the computer: click to connect again": "Desconectado desde el ordenador: haz clic para volver a conectar",
   "Dissolve": "Fundido",
   "Done": "Hecho",
   "Door": "Puerta",
   "Drag it into a playlist": "Arrástralo a una lista",
   "Drag it into a playlist or a library": "Arrástralo a una lista o a una biblioteca",
   "Drag to give the media more rows, or fewer": "Arrastra para dar más filas a los medios, o menos",
   "Duplicate": "Duplicar",
   "Edit": {
    "in": [
     [
      "#modes",
      "Editar"
     ]
    ],
    "else": "Editar"
   },
   "Edit this slide": "Editar esta diapositiva",
   "Edit Words": "Editar letra",
   "Every other transition": "Todas las demás transiciones, y lo que tardan",
   "every song you keep": "todas tus canciones",
   "Fade": "Desvanecer",
   "Fade Black": "Desvanecer a negro",
   "Fade White": "Desvanecer a blanco",
   "Fill with Song…": "Rellenar con una canción…",
   "Filter": "Filtrar",
   "Find a song, a line or a verse": "Buscar una canción, una línea o un versículo",
   "Find a song, a line, or a verse": "Buscar canción, línea o versículo",
   "First slide of the song, or verse in Bible": "Primera diapositiva de la canción, o primer versículo en Biblia",
   "Flip": "Girar",
   "Fly In": "Entrar volando",
   "Forward 15 seconds": "Adelantar 15 segundos",
   "Go to Next": "Pasar a la siguiente",
   "Go to the slide on screen": "Ir a la diapositiva que está en pantalla",
   "Going places": "Ir a sitios",
   "Grid": "Cuadrícula",
   "Group": "Grupo",
   "Hide": "Ocultar",
   "Hide the media strip": "Ocultar la tira multimedia",
   "Hot Key…": "Tecla rápida…",
   "How long one track fades into the next": "Cuánto tarda una pista en fundirse con la siguiente",
   "Import Songs": "Importar canciones",
   "Import songs or slides": "Importar canciones o diapositivas",
   "Import…": "Importar…",
   "In Edit: a new text box, duplicate, pick everything": "En Editar: un cuadro de texto nuevo, duplicar, elegirlo todo",
   "In Edit: nudge the picked object (Shift for one pixel)": "En Editar: mover el objeto elegido (con Mayús, un píxel)",
   "Iris": "Iris",
   "is empty": "está vacía",
   "Jump to a group (C for the chorus), or a slide’s own hot key": "Saltar a un grupo (C para el coro), o a la tecla propia de una diapositiva",
   "Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)": "Seguir sonando hasta que lo pares: tras la última pista, volver a empezar por la primera (con Continuo apagado, repetir esta pista)",
   "Keys": "Teclas",
   "Label": "Etiqueta",
   "Last slide of the song, or verse in Bible": "Última diapositiva de la canción, o último versículo en Biblia",
   "Library": "Biblioteca",
   "Longest": "Más largas",
   "Looking up the Bible comes to the remote page with the next step. Use the Bible page at the computer for now.": "Buscar en la Biblia llegará a esta página en el próximo paso. Por ahora, usa la página de la Biblia en el ordenador.",
   "Loop": {
    "in": [
     [
      ".lv-audio",
      "Repetir"
     ]
    ],
    "else": "En bucle"
   },
   "Macros": "Macros",
   "Media": "Multimedia",
   "Media Playlists": "Listas multimedia",
   "Menus and windows": "Menús y ventanas",
   "Messages": "Mensajes",
   "More": "Más",
   "Move": "Moverse",
   "Move Down": "Bajar",
   "Move Earlier": "Mover antes",
   "Move In": "Entrar",
   "Move Later": "Mover después",
   "Move Up": "Subir",
   "Mute": "Silenciar",
   "New": "Temporizador nuevo",
   "New library": "Biblioteca nueva",
   "New Media Playlist…": "Lista multimedia nueva…",
   "New playlist": "Lista nueva",
   "New song": "Canción nueva",
   "Next": "Siguiente",
   "Next at the end of a song goes on to the next song": "Al final de una canción, Siguiente pasa a la siguiente canción",
   "Next slide": "Diapositiva siguiente",
   "Next track": "Pista siguiente",
   "No song is open": "No hay ninguna canción abierta",
   "No songs here yet. Make one, import some, or drag songs onto this library’s name.": "Aún no hay canciones aquí. Crea una, importa algunas o arrastra canciones sobre el nombre de esta biblioteca.",
   "No tracks yet. Add music files from this computer.": "Aún no hay pistas. Añade archivos de música de este ordenador.",
   "Not connected to SoftPresenter.": "No hay conexión con SoftPresenter.",
   "Notes": "Notas",
   "Nothing found": "No se encontró nada",
   "Nothing showing": "No se muestra nada",
   "Nothing to play": "Nada que reproducir",
   "Nothing to redo": "Nada que rehacer",
   "Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.": "Nada que contarte. Aquí llegan los problemas, las preguntas y lo que pasa fuera de la vista (algo añadido a otra lista, un archivo leído o guardado).",
   "Nothing to undo": "Nada que deshacer",
   "Notices": "Avisos",
   "Off": {
    "in": [
     [
      ".ui-sw",
      "No"
     ],
     [
      "#outAudience, #outStage",
      "No"
     ]
    ],
    "else": "No"
   },
   "ON": "SÍ",
   "ON SCREEN": "EN PANTALLA",
   "Open": "Abrir",
   "Open a group of choices; go back": "Abrir un grupo de opciones; volver",
   "Open Timers, Messages, Props, Macros, Stage, Audio, VoxLive": "Abrir Temporizadores, Mensajes, Gráficos, Macros, Escenario, Audio, VoxLive",
   "Or use the sample backgrounds": "O usa los fondos de ejemplo",
   "Order": "Orden",
   "Password": "Contraseña",
   "Paste": "Pegar",
   "Paste Style": "Pegar estilo",
   "Pause": "Pausa",
   "Pick several in the left column: grow the pick, or pick them all": "Elegir varios en la columna izquierda: ampliar la selección o elegirlos todos",
   "Picture": "Imagen",
   "Placeholder": "Hueco",
   "Play": "Reproducir",
   "Play on Announcements Layer": "Reproducir en la capa de anuncios",
   "Play the tracks in a random order": "Reproducir las pistas en orden aleatorio",
   "Play through": "Continuo",
   "Playing": "Sonando",
   "Playlist": "Lista",
   "Playlists": "Listas",
   "Playlists and libraries": "Listas y bibliotecas",
   "Press / to search from anywhere": "Pulsa / para buscar desde cualquier sitio",
   "Prev": "Ant.",
   "Previous": "Anterior",
   "Previous slide": "Diapositiva anterior",
   "Previous track": "Pista anterior",
   "Props": "Gráficos",
   "Push": "Empujar",
   "Quick Help": "Ayuda rápida",
   "Quick Help: switch it on, then point at anything to see what it does. For every key, press ?": "Ayuda rápida: actívala y señala cualquier cosa para ver qué hace. Para ver todas las teclas, pulsa ?",
   "Ready": "Listo",
   "Reconnecting…": "Reconectando…",
   "Redo": "Rehacer",
   "Remote Control": "Control remoto",
   "Remove from Playlist": "Quitar de la lista",
   "Rename": "Renombrar",
   "Reset": "Reiniciar",
   "Reveal": "Revelar",
   "Running the slides": "Las diapositivas",
   "s": "s",
   "Scaling": "Tamaño",
   "Service": "Culto",
   "Service (⌥S)": "Culto (⌥S)",
   "Service, Bible (ready for a reference), Edit (in the app ⌘1 ⌘2 ⌘3; a browser keeps those)": "Culto, Biblia (lista para una referencia), Editar (en el programa ⌘1 ⌘2 ⌘3; un navegador se los queda)",
   "Settings": "Ajustes",
   "Settings are changed at the computer.": "Los ajustes se cambian en el ordenador.",
   "Show": "Mostrar",
   "Show a message": "Mostrar un mensaje",
   "Show keys on buttons": "Teclas en los botones",
   "Show that picture or video": "Mostrar esa imagen o ese vídeo",
   "Shuffle": "Aleatorio",
   "Sign In": "Iniciar sesión",
   "Sign Out of This Device…": "Cerrar sesión en este dispositivo…",
   "Signing in…": "Iniciando sesión…",
   "Slide": "Diapositiva",
   "Slide size": "Tamaño de las diapositivas",
   "Slides…": "Diapositivas…",
   "SoftPresenter Remote Control": "Control remoto de SoftPresenter",
   "Something went wrong: click to see": "Algo ha fallado: haz clic para verlo",
   "Song": "Canción",
   "Song Files…": "Archivos de canciones…",
   "Song libraries": "Bibliotecas de canciones",
   "Sound": "Sonido",
   "Split": "Dividir",
   "Stage": "Escenario",
   "Stage screens on or off (⇧⌘2)": "Pantallas del escenario: encender o apagar (⇧⌘2)",
   "Start that timer, show that message or prop, run that macro, switch the stage to that layout, play that track": "Iniciar ese temporizador, mostrar ese mensaje o gráfico, ejecutar esa macro, poner el escenario en ese diseño, reproducir esa pista",
   "Stop": "Parar",
   "Swap": "Intercambiar",
   "Table": "Tabla",
   "Template": "Plantilla",
   "The car with the lights on, please": "El coche con las luces encendidas, por favor",
   "The computer didn't answer.": "El ordenador no respondió.",
   "The item above or below, picked at its first slide; in Bible, the verse before or after": "El elemento de arriba o de abajo; en Biblia, elegir el versículo anterior o siguiente",
   "The keys listed in Settings › Keys do what it says there. Any other key can be added.": "Las teclas de la lista de Ajustes › Teclas hacen lo que allí se indica. Se puede añadir cualquier otra tecla.",
   "The live tools": "Las herramientas en vivo",
   "The menu for the slide on screen": "El menú de la diapositiva que está en pantalla",
   "The picked slide or verse goes on screen (after a search, or ↑ ↓)": "La diapositiva o el versículo marcado pasa a pantalla (después de una búsqueda, o con ↑ ↓)",
   "then 1–9": "luego 1 … 9",
   "This device is remembered once it signs in, until it is forgotten in Settings › Phone remote on the computer.": "Este dispositivo se recuerda en cuanto inicia sesión, hasta que lo olvides en Ajustes › Mando del móvil en el ordenador.",
   "This library has no songs yet.": "Esta biblioteca aún no tiene canciones.",
   "This list": "Esta lista (al pie tiene Teclas en los botones)",
   "This sample only has": "Esta muestra solo tiene",
   "Timers": "Temporizadores",
   "track": "Pista",
   "Transition": "Transición",
   "Typing in a box: bold, italic, underlined, for the words selected (or the whole box)": "Al escribir en un cuadro: negrita, cursiva, subrayado, para el texto elegido (o todo el cuadro)",
   "Undo": "Deshacer",
   "Undo, redo": "Deshacer, rehacer",
   "Unmute": "Activar sonido",
   "Volume": "Volumen",
   "VoxLive": "VoxLive",
   "Waiting for SoftPresenter": "Esperando a SoftPresenter",
   "Waiting for SoftPresenter to answer. Try again in a moment.": "Esperando la respuesta de SoftPresenter. Vuelve a intentarlo en un momento.",
   "When a track ends, go on to the next": "Al terminar una pista, pasar a la siguiente",
   "Wipe": "Barrido",
   "With nothing on screen, move the pick; Space or Page Down or Enter puts it on": "Sin nada en pantalla, mueve la marca; Espacio, Av Pág o Intro la pone en pantalla",
   "Words": {
    "in": [
     [
      ".ui-sheet",
      "Texto"
     ]
    ],
    "else": "Letra"
   },
   "Words from Text…": "Letra desde texto…",
   "Words once…": "Texto una vez…",
   "Words only": "Solo letra",
   "Zoom In": "Acercar",
   "Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.": "Dejar que un teléfono, iPad o Mac muestre su pantalla se decide en el ordenador, no desde la página remota.",
   "There is no track to play. Add music at the computer.": "No hay ninguna pista para reproducir. Añade música en el ordenador.",
   "Find a song, a line of its words, or a Bible verse. Press / to start typing.": "Busca una canción, una línea de su letra o un versículo. Pulsa / para empezar a escribir.",
   "Open this item. Its slides show in the middle; nothing changes on screen.": "Abrir este elemento. Sus diapositivas aparecen en el centro; en pantalla no cambia nada.",
   "More to do with this.": "Más acciones para esto.",
   "Type to show only the items whose names have these letters.": "Escribe para ver solo los elementos cuyo nombre contiene estas letras.",
   "Put this slide on screen.": "Poner esta diapositiva en pantalla.",
   "Show this picture or video on the media layer, behind the words.": "Mostrar esta imagen o este vídeo en la capa multimedia, detrás de la letra.",
   "Choose what goes in this empty place in the playlist.": "Elige qué va en este lugar vacío de la lista.",
   "Change slides at once, with no fade.": "Cambia de diapositiva al instante, sin fundido.",
   "Fade from one slide to the next.": "Funde una diapositiva con la siguiente.",
   "How large the slides are drawn here.": "El tamaño con que se dibujan aquí las diapositivas.",
   "Which screens this preview shows: the audience’s or the stage’s.": "Qué pantallas muestra esta vista previa: las del público o las del escenario.",
   "Take everything off the screens.": "Quita todo de las pantallas.",
   "Put this timer back to its full time.": "Devuelve este temporizador a su tiempo completo.",
   "Type words to show once, without keeping them as a message.": "Escribe un texto para mostrarlo una vez, sin guardarlo como mensaje.",
   "Show this message on the screens, or take it off.": "Muestra este mensaje en las pantallas, o quítalo.",
   "Choose which audio playlist plays.": "Elige qué lista de audio suena.",
   "Move to another place in the track.": "Ve a otro punto de la pista.",
   "How loud the music plays.": "El volumen de la música.",
   "Add music to this audio playlist.": "Añade música a esta lista de audio.",
   "Show or hide the playlist.": "Muestra u oculta la lista.",
   "Go back to the slide before.": "Vuelve a la diapositiva anterior.",
   "Go on to the next slide.": "Pasa a la siguiente diapositiva."
  },
  "patterns": [
   {
    "re": "^(.+) \\(⌥(\\d), then 1 to 9 for what is in it\\)$",
    "to": "{1t} (⌥{2}, luego del 1 al 9 para lo que contiene)",
    "key": "page.tool_tab.hint"
   },
   {
    "re": "^Running SoftPresenter as (.+)$",
    "to": "Usando SoftPresenter como {1}",
    "key": "page.conn.as"
   },
   {
    "re": "^Notices: (\\d+) need you$",
    "to": "Avisos: {1} te necesitan",
    "key": "page.notices.many"
   },
   {
    "re": "^Counts down from (.+?)$",
    "to": "Cuenta atrás desde {1}",
    "key": "tools.timer.down_from"
   },
   {
    "re": "^(.+) (\\d+(?:\\.\\d+)?)s$",
    "to": "{1t} {2} s",
    "key": "page.transition.time"
   },
   {
    "re": "^Notices: 1 needs you$",
    "to": "Avisos: 1 te necesita",
    "key": "page.notices.one"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?) s$",
    "to": "{1} s",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?)s$",
    "to": "{1} s",
    "key": "common.seconds_unit"
   },
   {
    "re": "^Bible · (.+)$",
    "to": "Biblia · {1}",
    "key": "page.find.bible_tag"
   },
   {
    "re": "^Add to (.+?)$",
    "to": "Añadir a {1}",
    "key": "left.song.add_to"
   },
   {
    "re": "^(.+?) tracks$",
    "to": "{1} pistas",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Song · (.+)$",
    "to": "Canción · {1}",
    "key": "find.tag.song_group"
   },
   {
    "re": "^(.+?) items$",
    "to": "{1} elementos",
    "key": "media.items"
   },
   {
    "re": "^(.+?) songs$",
    "to": "{1} canciones",
    "key": "integrations.songbooks.songs"
   },
   {
    "re": "^(.+?) track$",
    "to": "{1} pista",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Start (.+?)$",
    "to": "Iniciar {1}",
    "key": "tools.steps.timer_start"
   }
  ],
  "keys": {
   "Shift": "Mayús"
  },
  "format": {
   "decimal": ",",
   "group": ".",
   "group_from": 5,
   "quote_open": "“",
   "quote_close": "”"
  }
 },
 "ru": {
  "exact": {
   "A Bible passage…": "Отрывок из Библии…",
   "A header…": "Заголовок…",
   "A Library Folder…": "Папка библиотеки…",
   "A media playlist": "Медиасписок",
   "A picture or video": "Картинка или видео",
   "A placeholder…": "Пустое место…",
   "A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come.": "Список — это порядок служения: песни, отрывки из Библии, картинки и видео, в том порядке, в каком они идут.",
   "A question is waiting: click to answer it": "Есть вопрос: нажмите, чтобы ответить",
   "a service, in order": "служение, по порядку",
   "A small tag beside each button with its key. Also in Settings › Keys.": "Маленькая метка с клавишей возле каждой кнопки. Также в разделе Настройки › Клавиши.",
   "A Song Bundle…": "Пакет песен…",
   "A song…": "Песня…",
   "A–Z": "А–Я",
   "Actions": "Действия",
   "Add a Bible passage": "Добавить отрывок из Библии",
   "Add a header": "Добавить заголовок",
   "Add a song": "Добавить песню",
   "Add a track to this playlist": "Добавьте трек в этот список",
   "Add pictures or videos": "Добавить картинки или видео",
   "Add pictures or videos to show behind the words": "Добавьте картинки или видео, чтобы показывать их за словами",
   "Add Slide": "Добавить слайд",
   "Add the Sample Backgrounds": "Добавить образцы фонов",
   "Add to playlist": "Добавить в список",
   "Add to Playlist": "Добавить в список",
   "Adding music is done at the computer for now.": "Музыка пока добавляется за компьютером.",
   "Adding pictures and videos from here comes with the next step. Add them at the computer for now.": "Добавлять картинки и видео отсюда можно будет на следующем этапе. Пока добавляйте их за компьютером.",
   "Advanced": {
    "in": [
     [
      ".st-navg",
      "Дополнительно"
     ]
    ],
    "else": "Другие"
   },
   "All Media": "Все медиа",
   "Announce": "Объявления",
   "Arrangement": "Порядок исполнения: петь части песни в другом порядке",
   "As listed": "Как в библиотеке",
   "Audience": "Зал",
   "Audience screens on or off (⇧⌘1)": "Экраны для зала: включить или выключить (⇧⌘1)",
   "Audience screens, stage screens, on or off": "Экраны для зала, экраны для сцены: вкл. или выкл.",
   "Audio": "Аудио",
   "Audio playlist": "Аудиосписок",
   "Back 15 seconds": "Назад на 15 секунд",
   "Bible": "Библия",
   "Bible, too (Bold while editing a slide)": "Тоже Библия (при правке слайда — жирный)",
   "Blinds": "Жалюзи",
   "Cancel": "Отмена",
   "Changing songs, playlists and settings is done at the computer for now. Running the show works from here.": "Песни, списки и настройки пока меняются за компьютером. Вести показ можно отсюда.",
   "Changing things": "Изменения",
   "Checkerboard": "Шахматы",
   "Choose": "Выбрать",
   "Choose a library or playlist (⌘P)": "Выберите список или библиотеку (⌘P)",
   "Choose a song…": "Выбрать песню…",
   "Choosing from the menu bar is done at the computer, not from the remote page.": "Выбор в строке меню делается за компьютером, а не со страницы пульта.",
   "Choosing the stage layouts": "Выбор макетов сцены",
   "CLEAR": {
    "in": [
     [
      ".video-points",
      "УБРАТЬ"
     ]
    ],
    "else": "ПУСТО"
   },
   "AT THE END": "В КОНЦЕ",
   "STARTS AT": "НАЧАЛО",
   "ENDS AT": "КОНЕЦ",
   "STOP": "СТОП",
   "LOOP": "ПО КРУГУ",
   "NEXT": "ДАЛЕЕ",
   "Clear All": "Очистить всё",
   "Clear everything": "Очистить всё",
   "Clear it": "Убрать",
   "Clear the slide, media, props, audio or messages: the layer keys under the preview": "Убрать слайд, медиа, накладки, аудио или сообщения: кнопки слоёв под предпросмотром",
   "Clearing": "Очистка",
   "Click to show it": "Нажмите, чтобы показать",
   "Clock": "Часы",
   "Close": "Закрыть",
   "comes to the remote page with the next step. Use the computer for now.": "появится на странице пульта на следующем этапе. Пока пользуйтесь компьютером.",
   "Connect": "Подключить",
   "Connected": "Подключено",
   "Connecting…": "Подключение…",
   "Continuous": "Подряд",
   "Copy": "Копировать",
   "Copy Style": "Копировать стиль",
   "Copy, cut, paste the picked slides (objects in Edit)": "Копировать, вырезать, вставить выбранные слайды (в Редакторе — объекты)",
   "Could not sign in.": "Не удалось войти.",
   "Crossfade": "ПЕРЕХОД",
   "Cut": {
    "in": [
     [
      "#foot",
      "Сразу"
     ]
    ],
    "else": "Вырезать"
   },
   "Delete": {
    "in": [
     [
      ".ui-keys",
      "Delete"
     ]
    ],
    "else": "Удалить"
   },
   "Delete Song from Library…": "Удалить песню из библиотеки…",
   "Delete what is picked: what Undo brings back goes at once (playlist items, slides, a media playlist’s items); songs in a library, pictures in the bin and screens ask first": "Удалить выбранное: то, что возвращает «Отменить», удаляется сразу (пункты списка, слайды, пункты медиасписка); песни в библиотеке, картинки в корзине и экраны сначала спрашивают",
   "Delete…": "Удалить…",
   "Details": "Сведения: автор песни, издатель и номер CCLI",
   "Disable": "Отключить слайд",
   "Disconnected at the computer: click to connect again": "Отключено на компьютере: нажмите, чтобы подключиться снова",
   "Dissolve": "Плавно",
   "Done": "Готово",
   "Door": "Двери",
   "Drag it into a playlist": "Перетащите в список",
   "Drag it into a playlist or a library": "Перетащите в список или в библиотеку",
   "Drag to give the media more rows, or fewer": "Потяните, чтобы дать медиа больше рядов или меньше",
   "Duplicate": "Дублировать",
   "Edit": {
    "in": [
     [
      "#modes",
      "Редактор"
     ]
    ],
    "else": "Изменить"
   },
   "Edit this slide": "Изменить этот слайд",
   "Edit Words": "Изменить слова",
   "Every other transition": "Все остальные переходы и их длительность",
   "every song you keep": "все ваши песни",
   "Fade": "Затухание",
   "Fade Black": "Через чёрный",
   "Fade White": "Через белый",
   "Fill with Song…": "Заполнить песней…",
   "Filter": "Фильтр",
   "Find a song, a line or a verse": "Найти песню, строку или стих",
   "Find a song, a line, or a verse": "Найти песню, строку или стих",
   "First slide of the song, or verse in Bible": "Первый слайд песни или первый стих в Библии",
   "Flip": "Переворот",
   "Fly In": "Влёт",
   "Forward 15 seconds": "Вперёд на 15 секунд",
   "Go to Next": "Переход дальше",
   "Go to the slide on screen": "Перейти к слайду, который на экране",
   "Going places": "Переходы",
   "Grid": "Сетка",
   "Group": "Часть",
   "Hide": "Скрыть",
   "Hide the media strip": "Скрыть полосу медиа",
   "Hot Key…": "Горячая клавиша…",
   "How long one track fades into the next": "Сколько длится плавный переход одного трека в следующий",
   "Import Songs": "Импорт песен",
   "Import songs or slides": "Импорт песен или слайдов",
   "Import…": "Импорт…",
   "In Edit: a new text box, duplicate, pick everything": "В Редакторе: новый текстовый блок, дублировать, выбрать всё",
   "In Edit: nudge the picked object (Shift for one pixel)": "В Редакторе: сдвинуть выбранный объект (с Shift — на один пиксель)",
   "Iris": "Диафрагма",
   "is empty": "— пустой список",
   "Jump to a group (C for the chorus), or a slide’s own hot key": "Перейти к части (C — припев) или по собственной горячей клавише слайда",
   "Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)": "Играть, пока не остановят: после последнего трека начать снова с первого (если «Подряд» выключено — повторять этот трек)",
   "Keys": "Клавиши",
   "Label": "Метка",
   "Last slide of the song, or verse in Bible": "Последний слайд песни или последний стих в Библии",
   "Library": "Библиотека",
   "Longest": "Самые длинные",
   "Looking up the Bible comes to the remote page with the next step. Use the Bible page at the computer for now.": "Поиск по Библии появится на странице пульта на следующем этапе. Пока пользуйтесь страницей Библии на компьютере.",
   "Loop": {
    "in": [
     [
      ".lv-audio",
      "Повтор"
     ]
    ],
    "else": "По кругу"
   },
   "Macros": "Макросы",
   "Media": "Медиа",
   "Media Playlists": "Медиасписки",
   "Menus and windows": "Меню и окна",
   "Messages": "Сообщения",
   "More": "Ещё",
   "Move": "Перемещаться",
   "Move Down": "Переместить вниз",
   "Move Earlier": "Раньше",
   "Move In": "Въезд",
   "Move Later": "Позже",
   "Move Up": "Переместить вверх",
   "Mute": "Выключить звук",
   "New": "Новый таймер",
   "New library": "Новая библиотека",
   "New Media Playlist…": "Новый медиасписок…",
   "New playlist": "Новый список",
   "New song": "Новая песня",
   "Next": "Далее",
   "Next at the end of a song goes on to the next song": "«Далее» в конце песни переходит к следующей песне",
   "Next slide": "Следующий слайд",
   "Next track": "Следующий трек",
   "No song is open": "Песня не открыта",
   "No songs here yet. Make one, import some, or drag songs onto this library’s name.": "Здесь пока нет песен. Создайте песню, импортируйте или перетащите песни на название этой библиотеки.",
   "No tracks yet. Add music files from this computer.": "Треков пока нет. Добавьте музыкальные файлы с этого компьютера.",
   "Not connected to SoftPresenter.": "Нет связи с SoftPresenter.",
   "Notes": "Заметки",
   "Nothing found": "Ничего не найдено",
   "Nothing showing": "Ничего не показано",
   "Nothing to play": "НЕЧЕГО ИГРАТЬ",
   "Nothing to redo": "Нечего повторять",
   "Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.": "Пока сообщать нечего. Сюда приходят неполадки, вопросы и то, что происходит вне поля зрения (добавлено в другой список, файл прочитан или записан).",
   "Nothing to undo": "Нечего отменять",
   "Notices": "Уведомления",
   "Off": {
    "in": [
     [
      ".ui-sw",
      "Выкл"
     ],
     [
      "#outAudience, #outStage",
      "Выкл"
     ]
    ],
    "else": "Выкл"
   },
   "ON": "ВКЛ",
   "ON SCREEN": "НА ЭКРАНЕ",
   "Open": "Открыть",
   "Open a group of choices; go back": "Открыть группу пунктов; назад",
   "Open Timers, Messages, Props, Macros, Stage, Audio, VoxLive": "Открыть Таймеры, Сообщения, Накладки, Макросы, Сцену, Аудио, VoxLive",
   "Or use the sample backgrounds": "Или возьмите образцы фонов",
   "Order": "Порядок",
   "Password": "Пароль",
   "Paste": "Вставить",
   "Paste Style": "Вставить стиль",
   "Pause": "Пауза",
   "Pick several in the left column: grow the pick, or pick them all": "Выбрать несколько в левой колонке: расширить выбор или выбрать всё",
   "Picture": "Картинка",
   "Placeholder": "Пустое место",
   "Play": "Воспроизвести",
   "Play on Announcements Layer": "Показать на слое объявлений",
   "Play the tracks in a random order": "Воспроизводить треки в случайном порядке",
   "Play through": "Подряд",
   "Playing": "ИГРАЕТ",
   "Playlist": "Список",
   "Playlists": "Списки",
   "Playlists and libraries": "Списки и библиотеки",
   "Press / to search from anywhere": "Нажмите /, чтобы искать откуда угодно",
   "Prev": "Назад",
   "Previous": "Назад",
   "Previous slide": "Предыдущий слайд",
   "Previous track": "Предыдущий трек",
   "Props": "Накладки",
   "Push": "Выталкивание",
   "Quick Help": "Быстрая справка",
   "Quick Help: switch it on, then point at anything to see what it does. For every key, press ?": "Быстрая справка: включите её и наведите указатель на что угодно, чтобы узнать, что это делает. Все клавиши — нажмите ?",
   "Ready": "Готово",
   "Reconnecting…": "Переподключение…",
   "Redo": "Повторить",
   "Remote Control": "Удалённое управление",
   "Remove from Playlist": "Убрать из списка",
   "Rename": "Переименовать",
   "Reset": "Сбросить",
   "Reveal": "Открытие",
   "Running the slides": "Показ слайдов",
   "s": "с",
   "Scaling": "Масштаб",
   "Service": "Служение",
   "Service (⌥S)": "Служение (⌥S)",
   "Service, Bible (ready for a reference), Edit (in the app ⌘1 ⌘2 ⌘3; a browser keeps those)": "Служение, Библия (готова к вводу ссылки), Редактор (в приложении ⌘1 ⌘2 ⌘3; в браузере они заняты)",
   "Settings": "Настройки",
   "Settings are changed at the computer.": "Настройки меняются за компьютером.",
   "Show": "Показать",
   "Show a message": "Показать сообщение",
   "Show keys on buttons": "Клавиши на кнопках",
   "Show that picture or video": "Показать эту картинку или видео",
   "Shuffle": "Вперемешку",
   "Sign In": "Войти",
   "Sign Out of This Device…": "Выйти на этом устройстве…",
   "Signing in…": "Вход…",
   "Slide": "Слайд",
   "Slide size": "Размер слайдов",
   "Slides…": "Слайды…",
   "SoftPresenter Remote Control": "Пульт SoftPresenter",
   "Something went wrong: click to see": "Что-то пошло не так: нажмите, чтобы посмотреть",
   "Song": "Песня",
   "Song Files…": "Файлы песен…",
   "Song libraries": "Библиотеки песен",
   "Sound": "Звук",
   "Split": "Разделение",
   "Stage": "Сцена",
   "Stage screens on or off (⇧⌘2)": "Экраны для сцены: включить или выключить (⇧⌘2)",
   "Start that timer, show that message or prop, run that macro, switch the stage to that layout, play that track": "Запустить этот таймер, показать это сообщение или накладку, выполнить этот макрос, переключить сцену на этот макет, включить этот трек",
   "Stop": "Стоп",
   "Swap": "Обмен",
   "Table": "Таблица",
   "Template": "Шаблон",
   "The car with the lights on, please": "Чья машина с включёнными фарами?",
   "The computer didn't answer.": "Компьютер не ответил.",
   "The item above or below, picked at its first slide; in Bible, the verse before or after": "Пункт выше или ниже; в Библии — стих до или после",
   "The keys listed in Settings › Keys do what it says there. Any other key can be added.": "Клавиши из списка Настройки › Клавиши делают то, что там указано. Можно добавить любую другую клавишу.",
   "The live tools": "Инструменты показа",
   "The menu for the slide on screen": "Меню слайда, который на экране",
   "The picked slide or verse goes on screen (after a search, or ↑ ↓)": "Выбранный слайд или стих выходит на экран (после поиска или ↑ ↓)",
   "then 1–9": "затем 1 … 9",
   "This device is remembered once it signs in, until it is forgotten in Settings › Phone remote on the computer.": "Это устройство запоминается после входа, пока его не забудут на компьютере: Настройки › Пульт на телефоне.",
   "This library has no songs yet.": "В этой библиотеке пока нет песен.",
   "This list": "Этот список (внизу — «Клавиши на кнопках»)",
   "This sample only has": "В этом примере есть только",
   "Timers": "Таймеры",
   "track": "Трек",
   "Transition": "Переход",
   "Typing in a box: bold, italic, underlined, for the words selected (or the whole box)": "При вводе в блоке: жирный, курсив, подчёркнутый — для выбранных слов (или всего блока)",
   "Undo": "Отменить",
   "Undo, redo": "Отменить, повторить",
   "Unmute": "Включить звук",
   "Volume": "Громкость",
   "VoxLive": "VoxLive",
   "Waiting for SoftPresenter": "Ждём SoftPresenter",
   "Waiting for SoftPresenter to answer. Try again in a moment.": "Ждём ответа SoftPresenter. Попробуйте ещё раз через минуту.",
   "When a track ends, go on to the next": "Когда трек кончится, перейти к следующему",
   "Wipe": "Шторка",
   "With nothing on screen, move the pick; Space or Page Down or Enter puts it on": "Когда на экране пусто, выбрать слайд; пробел, Page Down или Enter выводит его на экран",
   "Words": {
    "in": [
     [
      ".ui-sheet",
      "Слова"
     ]
    ],
    "else": "Слова"
   },
   "Words from Text…": "Слова из текста…",
   "Words once…": "Слова один раз…",
   "Words only": "Только слова",
   "Zoom In": "Приближение",
   "Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.": "Разрешить телефону, iPad или Mac показывать свой экран можно только за компьютером, а не со страницы пульта.",
   "There is no track to play. Add music at the computer.": "Нет трека для воспроизведения. Добавьте музыку за компьютером.",
   "Find a song, a line of its words, or a Bible verse. Press / to start typing.": "Найдите песню, строку её текста или стих Библии. Нажмите /, чтобы начать ввод.",
   "Open this item. Its slides show in the middle; nothing changes on screen.": "Открыть этот пункт. Его слайды появятся посередине; на экране ничего не изменится.",
   "More to do with this.": "Другие действия с этим.",
   "Type to show only the items whose names have these letters.": "Введите буквы, чтобы показать только названия, в которых они есть.",
   "Put this slide on screen.": "Показать этот слайд на экране.",
   "Show this picture or video on the media layer, behind the words.": "Показать эту картинку или видео на слое медиа, за словами.",
   "Choose what goes in this empty place in the playlist.": "Выберите, что будет на этом пустом месте в списке.",
   "Change slides at once, with no fade.": "Слайды сменяются сразу, без перехода.",
   "Fade from one slide to the next.": "Плавный переход от слайда к слайду.",
   "How large the slides are drawn here.": "Размер слайдов в этом окне.",
   "Which screens this preview shows: the audience’s or the stage’s.": "Какие экраны показывает этот предпросмотр: зала или сцены.",
   "Take everything off the screens.": "Убрать всё с экранов.",
   "Put this timer back to its full time.": "Вернуть таймер к полному времени.",
   "Type words to show once, without keeping them as a message.": "Напечатайте слова, чтобы показать их один раз, не сохраняя как сообщение.",
   "Show this message on the screens, or take it off.": "Показать это сообщение на экранах или убрать его.",
   "Choose which audio playlist plays.": "Выберите, какой аудиосписок играет.",
   "Move to another place in the track.": "Перейти к другому месту трека.",
   "How loud the music plays.": "Громкость музыки.",
   "Add music to this audio playlist.": "Добавить музыку в этот аудиосписок.",
   "Show or hide the playlist.": "Показать или скрыть список.",
   "Go back to the slide before.": "Вернуться к предыдущему слайду.",
   "Go on to the next slide.": "Перейти к следующему слайду."
  },
  "patterns": [
   {
    "re": "^(.+) \\(⌥(\\d), then 1 to 9 for what is in it\\)$",
    "to": "{1t} (⌥{2}, затем 1 … 9 внутри вкладки)",
    "key": "page.tool_tab.hint"
   },
   {
    "re": "^Running SoftPresenter as (.+)$",
    "to": "Вы управляете SoftPresenter с устройства {1}",
    "key": "page.conn.as"
   },
   {
    "re": "^Notices: (\\d+) need you$",
    "to": "Уведомлений, ждущих вас: {1}",
    "key": "page.notices.many"
   },
   {
    "re": "^Counts down from (.+?)$",
    "to": "Обратный отсчёт от {1}",
    "key": "tools.timer.down_from"
   },
   {
    "re": "^(.+) (\\d+(?:\\.\\d+)?)s$",
    "to": "{1t} {2} с",
    "key": "page.transition.time"
   },
   {
    "re": "^Notices: 1 needs you$",
    "to": "Уведомления: 1 ждёт вас",
    "key": "page.notices.one"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?) s$",
    "to": "{1} с",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?)s$",
    "to": "{1} с",
    "key": "common.seconds_unit"
   },
   {
    "re": "^Bible · (.+)$",
    "to": "Библия · {1}",
    "key": "page.find.bible_tag"
   },
   {
    "re": "^Add to (.+?)$",
    "to": "Добавить в «{1}»",
    "key": "left.song.add_to"
   },
   {
    "re": "^(.+?) tracks$",
    "to": "{1} трека",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Song · (.+)$",
    "to": "Песня · {1}",
    "key": "find.tag.song_group"
   },
   {
    "re": "^(.+?) items$",
    "to": "{1} пункта",
    "key": "media.items"
   },
   {
    "re": "^(.+?) songs$",
    "to": "{1} песни",
    "key": "integrations.songbooks.songs"
   },
   {
    "re": "^(.+?) track$",
    "to": "{1} трек",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Start (.+?)$",
    "to": "Запустить: {1}",
    "key": "tools.steps.timer_start"
   }
  ],
  "keys": {
   "Shift": "Shift"
  },
  "format": {
   "decimal": ",",
   "group": " ",
   "group_from": 4,
   "quote_open": "«",
   "quote_close": "»"
  }
 },
 "uk": {
  "exact": {
   "A Bible passage…": "Уривок з Біблії…",
   "A header…": "Заголовок…",
   "A Library Folder…": "Папка бібліотеки…",
   "A media playlist": "Медіасписок",
   "A picture or video": "Зображення або відео",
   "A placeholder…": "Порожнє місце…",
   "A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come.": "Список — це порядок служіння: пісні, уривки з Біблії, зображення й відео в тому порядку, в якому вони йдуть.",
   "A question is waiting: click to answer it": "Чекає запитання: клацніть, щоб відповісти",
   "a service, in order": "служіння, за порядком",
   "A small tag beside each button with its key. Also in Settings › Keys.": "Маленька мітка з клавішею біля кожної кнопки. Також у розділі Налаштування › Клавіші.",
   "A Song Bundle…": "Пакет пісень…",
   "A song…": "Пісня…",
   "A–Z": "А–Я",
   "Actions": "Дії",
   "Add a Bible passage": "Додати уривок з Біблії",
   "Add a header": "Додати заголовок",
   "Add a song": "Додати пісню",
   "Add a track to this playlist": "Додайте трек до цього списку",
   "Add pictures or videos": "Додати зображення або відео",
   "Add pictures or videos to show behind the words": "Додайте зображення або відео, щоб показувати їх за словами",
   "Add Slide": "Додати слайд",
   "Add the Sample Backgrounds": "Додати зразки фонів",
   "Add to playlist": "Додати до списку",
   "Add to Playlist": "Додати до списку",
   "Adding music is done at the computer for now.": "Додавати музику поки що можна за компʼютером.",
   "Adding pictures and videos from here comes with the next step. Add them at the computer for now.": "Додавати зображення й відео звідси можна буде на наступному етапі. Поки що додавайте їх за компʼютером.",
   "Advanced": {
    "in": [
     [
      ".st-navg",
      "Додатково"
     ]
    ],
    "else": "Більше"
   },
   "All Media": "Усі медіа",
   "Announce": "Оголошення",
   "Arrangement": "Порядок виконання: співати частини пісні в іншому порядку",
   "As listed": "Як є",
   "Audience": "Зал",
   "Audience screens on or off (⇧⌘1)": "Екрани для залу: увімкнути або вимкнути (⇧⌘1)",
   "Audience screens, stage screens, on or off": "Екрани для залу, екрани для сцени: увімкнути чи вимкнути",
   "Audio": "Аудіо",
   "Audio playlist": "аудіосписок",
   "Back 15 seconds": "Назад на 15 секунд",
   "Bible": "Біблія",
   "Bible, too (Bold while editing a slide)": "Також Біблія (жирний шрифт під час редагування слайда)",
   "Blinds": "Жалюзі",
   "Cancel": "Скасувати",
   "Changing songs, playlists and settings is done at the computer for now. Running the show works from here.": "Пісні, списки й налаштування поки що змінюють за компʼютером. Керувати служінням можна звідси.",
   "Changing things": "Зміни",
   "Checkerboard": "Шахівниця",
   "Choose": "Вибрати",
   "Choose a library or playlist (⌘P)": "Вибрати список або бібліотеку (⌘P)",
   "Choose a song…": "Вибрати пісню…",
   "Choosing from the menu bar is done at the computer, not from the remote page.": "Вибирати в смузі меню можна за компʼютером, не зі сторінки пульта.",
   "Choosing the stage layouts": "Вибір макетів сцени",
   "CLEAR": {
    "in": [
     [
      ".video-points",
      "ПРИБРАТИ"
     ]
    ],
    "else": "ЧИСТО"
   },
   "AT THE END": "НАПРИКІНЦІ",
   "STARTS AT": "ПОЧАТОК",
   "ENDS AT": "КІНЕЦЬ",
   "STOP": "СТОП",
   "LOOP": "ПО КОЛУ",
   "NEXT": "ДАЛІ",
   "Clear All": "Очистити все",
   "Clear everything": "Очистити все",
   "Clear it": "Прибрати",
   "Clear the slide, media, props, audio or messages: the layer keys under the preview": "Прибрати слайд, медіа, накладки, аудіо чи повідомлення: клавіші шарів під попереднім переглядом",
   "Clearing": "Очищення",
   "Click to show it": "Клацніть, щоб показати",
   "Clock": "Годинник",
   "Close": "Закрити",
   "comes to the remote page with the next step. Use the computer for now.": "зʼявиться на сторінці пульта на наступному етапі. Поки що користуйтеся компʼютером.",
   "Connect": "Підключити",
   "Connected": "Підключено",
   "Connecting…": "Підключення…",
   "Continuous": "Підряд",
   "Copy": "Скопіювати",
   "Copy Style": "Скопіювати стиль",
   "Copy, cut, paste the picked slides (objects in Edit)": "Скопіювати, вирізати, вставити вибрані слайди (обʼєкти в Редакторі)",
   "Could not sign in.": "Не вдалося увійти.",
   "Crossfade": "ПЕРЕХІД",
   "Cut": {
    "in": [
     [
      "#foot",
      "Одразу"
     ]
    ],
    "else": "Вирізати"
   },
   "Delete": {
    "in": [
     [
      ".ui-keys",
      "Delete"
     ]
    ],
    "else": "Видалити"
   },
   "Delete Song from Library…": "Видалити пісню з бібліотеки…",
   "Delete what is picked: what Undo brings back goes at once (playlist items, slides, a media playlist’s items); songs in a library, pictures in the bin and screens ask first": "Видалити вибране: те, що повертає «Відмінити», видаляється одразу (пункти списку, слайди, пункти медіасписку); пісні в бібліотеці, зображення в медіатеці та екрани спершу питають",
   "Delete…": "Видалити…",
   "Details": "Відомості: автор, видавець і номер CCLI пісні",
   "Disable": "Вимкнути слайд",
   "Disconnected at the computer: click to connect again": "Відключено на компʼютері: клацніть, щоб підключитися знову",
   "Dissolve": "Плавно",
   "Done": "Готово",
   "Door": "Двері",
   "Drag it into a playlist": "Перетягніть у список",
   "Drag it into a playlist or a library": "Перетягніть у список або в бібліотеку",
   "Drag to give the media more rows, or fewer": "Потягніть, щоб дати медіа більше рядів або менше",
   "Duplicate": "Дублювати",
   "Edit": {
    "in": [
     [
      "#modes",
      "Редактор"
     ]
    ],
    "else": "Редагувати"
   },
   "Edit this slide": "Редагувати цей слайд",
   "Edit Words": "Редагувати слова",
   "Every other transition": "Усі інші переходи і їхня тривалість",
   "every song you keep": "усі ваші пісні",
   "Fade": "Згасання",
   "Fade Black": "Згасання в чорне",
   "Fade White": "Згасання в біле",
   "Fill with Song…": "Заповнити піснею…",
   "Filter": "Фільтр",
   "Find a song, a line or a verse": "Знайти пісню, рядок або вірш",
   "Find a song, a line, or a verse": "Знайти пісню, рядок або вірш",
   "First slide of the song, or verse in Bible": "Перший слайд пісні або перший вірш у Біблії",
   "Flip": "Перевертання",
   "Fly In": "Виліт",
   "Forward 15 seconds": "Уперед на 15 секунд",
   "Go to Next": "Перейти далі",
   "Go to the slide on screen": "Перейти до слайда, що на екрані",
   "Going places": "Переходи",
   "Grid": "Сітка",
   "Group": "Частина",
   "Hide": "Сховати",
   "Hide the media strip": "Сховати смугу медіа",
   "Hot Key…": "Гаряча клавіша…",
   "How long one track fades into the next": "Скільки триває плавний перехід одного треку в наступний",
   "Import Songs": "Імпортувати пісні",
   "Import songs or slides": "Імпортувати пісні або слайди",
   "Import…": "Імпортувати…",
   "In Edit: a new text box, duplicate, pick everything": "У Редакторі: нове текстове поле, дублювати, вибрати все",
   "In Edit: nudge the picked object (Shift for one pixel)": "У Редакторі: зсунути вибраний обʼєкт (із Shift — на один піксель)",
   "Iris": "Діафрагма",
   "is empty": "— порожній список",
   "Jump to a group (C for the chorus), or a slide’s own hot key": "Перейти до частини (C — приспів) або за власною гарячою клавішею слайда",
   "Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)": "Грати, доки не зупините: після останнього треку почати знову з першого (коли «Підряд» вимкнено, повторювати цей трек)",
   "Keys": "Клавіші",
   "Label": "Мітка",
   "Last slide of the song, or verse in Bible": "Останній слайд пісні або останній вірш у Біблії",
   "Library": "Бібліотека",
   "Longest": "Найдовші",
   "Looking up the Bible comes to the remote page with the next step. Use the Bible page at the computer for now.": "Пошук у Біблії зʼявиться на сторінці пульта на наступному етапі. Поки що користуйтеся сторінкою Біблії на компʼютері.",
   "Loop": {
    "in": [
     [
      ".lv-audio",
      "По колу"
     ]
    ],
    "else": "По колу"
   },
   "Macros": "Макроси",
   "Media": "Медіа",
   "Media Playlists": "Медіасписки",
   "Menus and windows": "Меню і вікна",
   "Messages": "Повідомлення",
   "More": "Більше",
   "Move": "Переміщення",
   "Move Down": "Перемістити нижче",
   "Move Earlier": "Раніше",
   "Move In": "Насування",
   "Move Later": "Пізніше",
   "Move Up": "Перемістити вище",
   "Mute": "Вимкнути звук",
   "New": "Новий таймер",
   "New library": "Нова бібліотека",
   "New Media Playlist…": "Новий медіасписок…",
   "New playlist": "Новий список",
   "New song": "Нова пісня",
   "Next": "Далі",
   "Next at the end of a song goes on to the next song": "«Далі» в кінці пісні переходить до наступної пісні",
   "Next slide": "Наступний слайд",
   "Next track": "Наступний трек",
   "No song is open": "Жодну пісню не відкрито",
   "No songs here yet. Make one, import some, or drag songs onto this library’s name.": "Тут ще немає пісень. Створіть пісню, імпортуйте кілька або перетягніть пісні на назву цієї бібліотеки.",
   "No tracks yet. Add music files from this computer.": "Треків ще немає. Додайте музичні файли з цього компʼютера.",
   "Not connected to SoftPresenter.": "Немає звʼязку з SoftPresenter.",
   "Notes": "Нотатки",
   "Nothing found": "Нічого не знайдено",
   "Nothing showing": "Нічого не показується",
   "Nothing to play": "НЕМАЄ ЩО ГРАТИ",
   "Nothing to redo": "Нічого повторювати",
   "Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.": "Поки нічого. Сюди приходять проблеми, запитання і те, що стається поза увагою (додано до іншого списку, файл прочитано чи записано).",
   "Nothing to undo": "Нічого відміняти",
   "Notices": "Сповіщення",
   "Off": {
    "in": [
     [
      ".ui-sw",
      "Вимк"
     ],
     [
      "#outAudience, #outStage",
      "Вимк"
     ]
    ],
    "else": "Вимк"
   },
   "ON": "УВІМК",
   "ON SCREEN": "НА ЕКРАНІ",
   "Open": "Відкрити",
   "Open a group of choices; go back": "Відкрити набір варіантів; повернутися",
   "Open Timers, Messages, Props, Macros, Stage, Audio, VoxLive": "Відкрити Таймери, Повідомлення, Накладки, Макроси, Сцену, Аудіо, VoxLive",
   "Or use the sample backgrounds": "Або візьміть зразки фонів",
   "Order": "Порядок",
   "Password": "Пароль",
   "Paste": "Вставити",
   "Paste Style": "Вставити стиль",
   "Pause": "Пауза",
   "Pick several in the left column: grow the pick, or pick them all": "Вибрати кілька в лівій колонці: розширити вибір або вибрати все",
   "Picture": "Зображення",
   "Placeholder": "Порожнє місце",
   "Play": "Відтворити",
   "Play on Announcements Layer": "Відтворити в шарі оголошень",
   "Play the tracks in a random order": "Відтворювати треки у випадковому порядку",
   "Play through": "Підряд",
   "Playing": "ГРАЄ",
   "Playlist": "Список",
   "Playlists": "Списки",
   "Playlists and libraries": "Списки й бібліотеки",
   "Press / to search from anywhere": "Натисніть /, щоб шукати будь-звідки",
   "Prev": "Назад",
   "Previous": "Назад",
   "Previous slide": "Попередній слайд",
   "Previous track": "Попередній трек",
   "Props": "Накладки",
   "Push": "Виштовхування",
   "Quick Help": "Швидка довідка",
   "Quick Help: switch it on, then point at anything to see what it does. For every key, press ?": "Швидка довідка: увімкніть її і наведіть вказівник на будь-що, щоб дізнатися, що це робить. Усі клавіші — натисніть ?",
   "Ready": "Готово",
   "Reconnecting…": "Перепідключення…",
   "Redo": "Повторити",
   "Remote Control": "Дистанційне керування",
   "Remove from Playlist": "Вилучити зі списку",
   "Rename": "Перейменувати",
   "Reset": "Скинути",
   "Reveal": "Відкриття",
   "Running the slides": "Ведення слайдів",
   "s": "с",
   "Scaling": "Масштаб",
   "Service": "Служіння",
   "Service (⌥S)": "Служіння (⌥S)",
   "Service, Bible (ready for a reference), Edit (in the app ⌘1 ⌘2 ⌘3; a browser keeps those)": "Служіння, Біблія (готова до введення посилання), Редактор (у програмі ⌘1 ⌘2 ⌘3; у браузері вони зайняті)",
   "Settings": "Налаштування",
   "Settings are changed at the computer.": "Налаштування змінюють за компʼютером.",
   "Show": "Показати",
   "Show a message": "Показати повідомлення",
   "Show keys on buttons": "Клавіші на кнопках",
   "Show that picture or video": "Показати це зображення чи відео",
   "Shuffle": "Вперемішку",
   "Sign In": "Увійти",
   "Sign Out of This Device…": "Вийти на цьому пристрої…",
   "Signing in…": "Вхід…",
   "Slide": "Слайд",
   "Slide size": "Розмір слайдів",
   "Slides…": "Слайди…",
   "SoftPresenter Remote Control": "Пульт SoftPresenter",
   "Something went wrong: click to see": "Щось пішло не так: клацніть, щоб побачити",
   "Song": "Пісня",
   "Song Files…": "Файли пісень…",
   "Song libraries": "Бібліотеки пісень",
   "Sound": "Звук",
   "Split": "Розділення",
   "Stage": "Сцена",
   "Stage screens on or off (⇧⌘2)": "Екрани для сцени: увімкнути або вимкнути (⇧⌘2)",
   "Start that timer, show that message or prop, run that macro, switch the stage to that layout, play that track": "Запустити цей таймер, показати це повідомлення чи накладку, виконати цей макрос, перемкнути сцену на цей макет, відтворити цей трек",
   "Stop": "Зупинити",
   "Swap": "Обмін",
   "Table": "Таблиця",
   "Template": "Шаблон",
   "The car with the lights on, please": "Чиє авто з увімкненими фарами?",
   "The computer didn't answer.": "Компʼютер не відповів.",
   "The item above or below, picked at its first slide; in Bible, the verse before or after": "Пункт вище чи нижче; у Біблії — вибрати попередній чи наступний вірш",
   "The keys listed in Settings › Keys do what it says there. Any other key can be added.": "Клавіші зі списку Налаштування › Клавіші роблять те, що там указано. Можна додати будь-яку іншу клавішу.",
   "The live tools": "Під час служіння",
   "The menu for the slide on screen": "Меню слайда, що на екрані",
   "The picked slide or verse goes on screen (after a search, or ↑ ↓)": "Вибраний слайд або вірш виходить на екран (після пошуку або ↑ ↓)",
   "then 1–9": "потім 1 … 9",
   "This device is remembered once it signs in, until it is forgotten in Settings › Phone remote on the computer.": "Цей пристрій запамʼятовується після входу, доки його не забудуть на компʼютері: Налаштування › Пульт на телефоні.",
   "This library has no songs yet.": "У цій бібліотеці поки що немає пісень.",
   "This list": "Цей перелік (унизу є «Клавіші на кнопках»)",
   "This sample only has": "У цьому зразку є лише",
   "Timers": "Таймери",
   "track": "Трек",
   "Transition": "Перехід",
   "Typing in a box: bold, italic, underlined, for the words selected (or the whole box)": "Під час введення в полі: жирний, курсив, підкреслений — для вибраних слів (або всього поля)",
   "Undo": "Відмінити",
   "Undo, redo": "Відмінити, повторити",
   "Unmute": "Увімкнути звук",
   "Volume": "Гучність",
   "VoxLive": "VoxLive",
   "Waiting for SoftPresenter": "Чекаємо на SoftPresenter",
   "Waiting for SoftPresenter to answer. Try again in a moment.": "Чекаємо на відповідь SoftPresenter. Спробуйте ще раз за мить.",
   "When a track ends, go on to the next": "Коли трек закінчується, переходити до наступного",
   "Wipe": "Шторка",
   "With nothing on screen, move the pick; Space or Page Down or Enter puts it on": "Коли на екрані порожньо, вибрати слайд; пробіл, Page Down або Enter виводить його на екран",
   "Words": {
    "in": [
     [
      ".ui-sheet",
      "Слова"
     ]
    ],
    "else": "Слова"
   },
   "Words from Text…": "Слова з тексту…",
   "Words once…": "Швидкий текст…",
   "Words only": "Лише слова",
   "Zoom In": "Наближення",
   "Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.": "Дозволити телефону, iPad чи Mac показувати свій екран можна лише за компʼютером, не зі сторінки пульта.",
   "There is no track to play. Add music at the computer.": "Немає треку для відтворення. Додайте музику за компʼютером.",
   "Find a song, a line of its words, or a Bible verse. Press / to start typing.": "Знайдіть пісню, рядок її тексту або вірш Біблії. Натисніть /, щоб почати введення.",
   "Open this item. Its slides show in the middle; nothing changes on screen.": "Відкрити цей пункт. Його слайди зʼявляться посередині; на екрані нічого не зміниться.",
   "More to do with this.": "Інші дії з цим.",
   "Type to show only the items whose names have these letters.": "Введіть літери, щоб показати лише назви, у яких вони є.",
   "Put this slide on screen.": "Показати цей слайд на екрані.",
   "Show this picture or video on the media layer, behind the words.": "Показати це зображення чи відео на шарі медіа, за словами.",
   "Choose what goes in this empty place in the playlist.": "Виберіть, що буде на цьому порожньому місці у списку.",
   "Change slides at once, with no fade.": "Слайди змінюються одразу, без переходу.",
   "Fade from one slide to the next.": "Плавний перехід від слайда до слайда.",
   "How large the slides are drawn here.": "Розмір слайдів у цьому вікні.",
   "Which screens this preview shows: the audience’s or the stage’s.": "Які екрани показує цей перегляд: зали чи сцени.",
   "Take everything off the screens.": "Прибрати все з екранів.",
   "Put this timer back to its full time.": "Повернути таймер до повного часу.",
   "Type words to show once, without keeping them as a message.": "Введіть текст, щоб показати його один раз, не зберігаючи як повідомлення.",
   "Show this message on the screens, or take it off.": "Показати це повідомлення на екранах або прибрати його.",
   "Choose which audio playlist plays.": "Виберіть, який аудіосписок грає.",
   "Move to another place in the track.": "Перейти до іншого місця треку.",
   "How loud the music plays.": "Гучність музики.",
   "Add music to this audio playlist.": "Додати музику до цього аудіосписку.",
   "Show or hide the playlist.": "Показати або сховати список.",
   "Go back to the slide before.": "Повернутися до попереднього слайда.",
   "Go on to the next slide.": "Перейти до наступного слайда."
  },
  "patterns": [
   {
    "re": "^(.+) \\(⌥(\\d), then 1 to 9 for what is in it\\)$",
    "to": "{1t} (⌥{2}, потім 1 … 9 усередині вкладки)",
    "key": "page.tool_tab.hint"
   },
   {
    "re": "^Running SoftPresenter as (.+)$",
    "to": "Ви керуєте SoftPresenter із пристрою {1}",
    "key": "page.conn.as"
   },
   {
    "re": "^Notices: (\\d+) need you$",
    "to": "Сповіщень, що чекають на вас: {1}",
    "key": "page.notices.many"
   },
   {
    "re": "^Counts down from (.+?)$",
    "to": "Зворотний відлік від {1}",
    "key": "tools.timer.down_from"
   },
   {
    "re": "^(.+) (\\d+(?:\\.\\d+)?)s$",
    "to": "{1t} {2} с",
    "key": "page.transition.time"
   },
   {
    "re": "^Notices: 1 needs you$",
    "to": "Сповіщення: 1 чекає на вас",
    "key": "page.notices.one"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?) s$",
    "to": "{1} с",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?)s$",
    "to": "{1} с",
    "key": "common.seconds_unit"
   },
   {
    "re": "^Bible · (.+)$",
    "to": "Біблія · {1}",
    "key": "page.find.bible_tag"
   },
   {
    "re": "^Add to (.+?)$",
    "to": "Додати до «{1}»",
    "key": "left.song.add_to"
   },
   {
    "re": "^(.+?) tracks$",
    "to": "{1} треки",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Song · (.+)$",
    "to": "Пісня · {1}",
    "key": "find.tag.song_group"
   },
   {
    "re": "^(.+?) items$",
    "to": "{1} пункти",
    "key": "media.items"
   },
   {
    "re": "^(.+?) songs$",
    "to": "{1} пісні",
    "key": "integrations.songbooks.songs"
   },
   {
    "re": "^(.+?) track$",
    "to": "{1} трек",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Start (.+?)$",
    "to": "Запустити {1}",
    "key": "tools.steps.timer_start"
   }
  ],
  "keys": {
   "Shift": "Shift"
  },
  "format": {
   "decimal": ",",
   "group": " ",
   "group_from": 4,
   "quote_open": "«",
   "quote_close": "»"
  }
 }
};

/* ═════════ remote-lang.js ═════════ */
'use strict';
// The remote page in the app's language (designed 24 November). The page's words are written in English in the code; this
// puts them in the language the app is set to, from a table built out of the app's own tables (translation-review/es:
// build-remote-table.js → remote-words.js). The page never chooses: the app's choice comes in the served page
// (window.SP_LANGUAGE) and then live in the status (parts.app), so a team reads the same words as the operator.
//
// Content is never touched: song words and titles, names, files, verses, keys, anything typed or anything the app sends.
// Each word keeps its English, so switching back, or to another language, starts from the English every time.
// With English, or a language the table doesn't have, nothing changes at all.

const UI_LANGS = ['en', 'de', 'es', 'ru', 'uk'];
// What is content: langtool's list (less the keys: a key's name is a word of the page's, "Space" is Espacio, Shift is
// Mayús), and the remote page's own (a message's words, a header's name, a group's name on a
// slide, the running timer's name and time). The harvest of the page's words reads this same line.
const UI_CONTENT = '.thumb, #canvas, .canvas, .ob, .sl-words, .tt, .clip .nm, .grp-h b, .verse, .vt, input, textarea, select option[value=""] ~ option, .st-key, .readout .txtline, #found .t, .ed-songs .t, .plbtn > span, .sh-src .t, .mono.num, .item .num, script, style, svg, .cat-words, .bi-hit, .lv-name, .lv-tname, .lv-track .t, [data-c="audioPl"] option, .card .t b, .card .t span, .sh-hrow .hn, .sh-head, .strip .lbl:not(.say), #found .fd-row b, #found .fd-row em, #runTimer, #remotetest, #selftest, .rm-content';
const UI_ATTRS = ['title', 'placeholder', 'aria-label'];

const UI = (() => {
  let lang = 'en', words = null, format = null, titleSrc = null;
  const srcText = new WeakMap(), outText = new WeakMap();      // a text node → its English, and what was last written in it
  const srcAttr = new WeakMap();                               // an element → { attr: { src, out } }
  const isContent = el => !!(el && el.closest && el.closest(UI_CONTENT));
  // A number as the language writes it: "13,613" → "13.613" (grouped from five figures), "0.4" → "0,4"
  const num = s => { if (!format) return s; const m = /^(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d+))?$/.exec(s); if (!m) return s;
    const whole = m[1].replace(/,/g, ''), grouped = whole.length >= (format.group_from || 4) ? whole.replace(/\B(?=(\d{3})+(?!\d))/g, format.group || ',') : whole;
    return grouped + (m[2] != null ? (format.decimal || '.') + m[2] : ''); };
  // One English word, two meanings: the word where it stands ("Cut" in the bar under the slides is Corte, in a menu Cortar)
  const inPlace = (w, el) => { for (const [sel, es] of w.in) if (el && el.closest && el.closest(sel)) return es; return w.else; };
  const say = (en, el) => {
    const t = en.replace(/\s+/g, ' ').trim(); if (!t || !words) return en;
    const lead = en.match(/^\s*/)[0], tail = en.match(/\s*$/)[0];
    if (Object.prototype.hasOwnProperty.call(words.exact, t)) { const w = words.exact[t]; return lead + (typeof w === 'string' ? w : inPlace(w, el)) + tail; }
    // A sentence with values: each value as the language writes numbers, or ("{1t}") a word of the page's own put in the language too
    if (el && el.closest && el.closest('kbd, .kh') && words.keys) { const k = t.replace(/\b(Shift|Ctrl|Alt)\b/g, w => words.keys[w] || w); if (k !== t) return lead + k + tail; }      // "Ctrl+Shift+Z" → "Ctrl+Mayús+Z"
    for (const p of words.patterns) { const m = p.re.exec(t); if (m) return lead + p.to.replace(/\{(\d+)(t?)\}/g, (_, i, tr) => tr ? say(m[+i], el).trim() : num(m[+i])) + tail; }
    return en;
  };
  function textNode(n) {
    if (isContent(n.parentElement)) return;
    const now = n.nodeValue, src = outText.get(n) === now ? srcText.get(n) : now;      // written by someone else since: that is the new English
    srcText.set(n, src); const out = lang === 'en' ? src : say(src, n.parentElement);
    outText.set(n, out); if (out !== now) n.nodeValue = out;
  }
  function attrs(el) {
    if (!el.getAttribute) return;
    const field = el.matches && el.matches('input, textarea');
    if (isContent(el) && !field) return;
    let rec = srcAttr.get(el); if (!rec) srcAttr.set(el, rec = {});
    for (const a of UI_ATTRS) {
      if (field && a !== 'placeholder' && a !== 'aria-label' && a !== 'title') continue;
      const now = el.getAttribute(a); if (now == null) continue;
      const r = rec[a], src = r && r.out === now ? r.src : now, out = lang === 'en' ? src : say(src, el);
      rec[a] = { src, out }; if (out !== now) el.setAttribute(a, out);
    }
  }
  function pass(root) {
    if (!root) return;
    if (root.nodeType === 3) return textNode(root);
    if (root.nodeType !== 1 && root.nodeType !== 9) return;
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let n = walk.nextNode(); n; n = walk.nextNode()) textNode(n);
    if (root.nodeType === 1) attrs(root);
    for (const el of root.querySelectorAll ? root.querySelectorAll('*') : []) attrs(el);
  }
  let watching = false;
  function watch() {
    if (watching || typeof MutationObserver !== 'function') return; watching = true;
    new MutationObserver(ms => { if (lang === 'en' && !words) return;
      for (const m of ms) {
        if (m.type === 'childList') m.addedNodes.forEach(pass);
        else if (m.type === 'characterData') textNode(m.target);
        else if (m.type === 'attributes') attrs(m.target);
      } }).observe(document, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: UI_ATTRS });
  }
  // The language the app is set to, and its number format. Anything but the four codes is English.
  function set(code, fmt) {
    const next = UI_LANGS.includes(code) ? code : 'en';
    const table = next !== 'en' && typeof REMOTE_WORDS === 'object' && REMOTE_WORDS[next] ? REMOTE_WORDS[next] : null;
    format = fmt && typeof fmt === 'object' ? { decimal: String(fmt.decimal || '.').slice(0, 2), group: String(fmt.group == null ? ',' : fmt.group).slice(0, 2), group_from: Number(fmt.group_from) || 4 }
      : table && table.format ? table.format : null;
    const was = lang; lang = table ? next : 'en';
    words = table ? { exact: table.exact, keys: table.keys || null, patterns: (table.patterns || []).map(p => ({ re: new RegExp(p.re), to: p.to })) } : null;
    document.documentElement.lang = table ? next : 'en';
    if (lang !== 'en' || was !== 'en') {
      watch(); pass(document.body);
      if (titleSrc == null) titleSrc = document.title;
      document.title = lang === 'en' ? titleSrc : say(titleSrc);
    }
    return lang;
  }
  return { set, get lang() { return lang; }, say: en => (lang === 'en' ? en : say(en)) };
})();
// The served page says the app's language before anything else; in the prototype, ?uilang= stands in for it
UI.set(window.SP_LANGUAGE || new URLSearchParams(location.search).get('uilang') || 'en');

/* ═════════ remote.js ═════════ */
'use strict';
// The link to SoftPresenter's Remote Control (the app's docs/remote-api.md): one WebSocket; the snapshot and each change
// take the place of the sample data; the show's controls go to the app as its own commands, aimed at this page's open item.
// Served by the app, the page starts here (window.SP_REMOTE). In the prototype, ?remote=fixture plays the app's captured
// samples through a stand-in socket, so the checks can run it without an app.
//
// Running the show works from here. Changing songs, playlists or settings is done at the computer for now: the app's Undo
// doesn't cover changes from a page yet (step 2 of the API), and this page never changes the app's data behind its back.

const REMOTE_MODE = window.SP_REMOTE === true ? 'app' : window.SP_REMOTE === 'fixture' || new URLSearchParams(location.search).get('remote') === 'fixture' ? 'fixture' : null;
const REMOTE = { queue: [], lastStep: 0, libs: {}, on: false, mode: null, socket: null, epoch: null, version: 0, parts: {}, you: null, offset: 0, nextId: 1, waiting: new Map(), retry: 500,
  preview: null, lastBeat: 0, watch: 0, status: 'off', sent: [], slides: new Map(), loading: new Set(), lists: {}, library: null, refusedEdit: false };
const AT_THE_COMPUTER = 'Changing songs, playlists and settings is done at the computer for now. Running the show works from here.';
const serverNow = () => Date.now() + REMOTE.offset;
// The app's values are checked where they come in: ids are plain words (a Uuid, a hex rev), colours are #rrggbb. Anything
// else is dropped, so nothing the app sends can change what an action's arguments are, or what a style does.
const ID = /^[\w-]{1,64}$/, okId = x => typeof x === 'string' && ID.test(x), okColour = c => /^#[0-9a-f]{6}$/i.test(String(c)) ? c : '#808080';
const ANSWERS = new Set(['outside:reload', 'outside:keep']);
// An id from a name, with nothing in it an action could split on (a name may hold a comma or a colon).
const nameId = (p, name) => p + [...String(name)].reduce((h, c) => (Math.imul(h, 31) + c.codePointAt(0)) >>> 0, 2166136261).toString(36);
const REASON = { bible: 'Looking up the Bible comes to the remote page with the next step. Use the Bible page at the computer for now.', edit: 'Changing songs, playlists and settings is done at the computer for now. Running the show works from here.', settings: 'Settings are changed at the computer.' };
// The sample's names, kept for the checks: none may show once the app's state has come.
const SAMPLE_NAMES = [...DOC.songs.map(x => x.title), ...DOC.playlists.map(x => x.name), ...DOC.libraries.map(x => x.name), ...DOC.media.map(x => x.name), ...DOC.timers.map(x => x.name), ...DOC.messages.map(x => x.name),
  ...DOC.props.map(x => x.name), ...DOC.macros.map(x => x.name), ...DOC.screens.map(x => x.name), ...DOC.stageLayouts.map(x => x.name), ...((DOC.voxlive || {}).screens || []).map(x => x.name)];
const SCREEN_LIKE = clone(DOC.screens.find(x => x.kind === 'Audience') || DOC.screens[0]);      // the fields a screen needs here, filled from the app's list

/* ───────── the socket ───────── */
function remoteStart(mode = REMOTE_MODE) {
  remoteSliders();
  REMOTE.mode = mode; REMOTE.on = true; REMOTE.status = 'connecting';
  emptyDoc(); render(); remoteConnect();      // only reads are sent until someone presses something
  clearInterval(REMOTE.watch); REMOTE.watch = setInterval(() => {      // no beat for 30 seconds: the connection is dead, though nobody said so
    if (REMOTE.socket && REMOTE.status === 'on' && Date.now() - REMOTE.lastBeat > 30000) REMOTE.socket.close();
  }, 5000);
}
function remoteConnect() {
  const ws = REMOTE.mode === 'fixture' ? new FixtureSocket() : new WebSocket('wss://' + location.host + '/api/ws');
  REMOTE.socket = ws; ws.binaryType = 'blob';
  ws.addEventListener('open', () => {
    REMOTE.retry = 500; REMOTE.lastBeat = Date.now();
    const hello = { type: 'hello', preview: true };
    if (REMOTE.epoch) hello.resume = { epoch: REMOTE.epoch, version: REMOTE.version };
    ws.send(JSON.stringify(hello));
  });
  ws.addEventListener('message', e => {
    if (typeof e.data !== 'string') return remotePicture(e.data);
    let m; try { m = JSON.parse(e.data); } catch (_) { return; }
    remoteTake(m);
  });
  ws.addEventListener('close', e => {
    if (REMOTE.socket !== ws) return;
    for (const [, done] of REMOTE.waiting) done({ ok: false, text: 'Not connected.' });
    REMOTE.waiting.clear(); REMOTE.socket = null;
    if (e.code === 4401) { REMOTE.status = 'off'; return location.replace('/login'); }      // signed out: the device was forgotten, or the password changed
    if (e.code === 4000) { REMOTE.status = 'stopped'; renderTop(); return trouble('Disconnected at the computer. Click Connect in the top bar to connect again.'); }
    REMOTE.status = 'lost'; renderTop();
    setTimeout(() => { if (REMOTE.on && !REMOTE.socket && REMOTE.status !== 'stopped') remoteConnect(); }, REMOTE.retry);
    REMOTE.retry = Math.min(REMOTE.retry * 2, 8000);
  });
}
function remoteTake(m) {
  if (typeof m.now === 'number') REMOTE.offset = m.now - Date.now();
  if (m.type === 'snapshot') { REMOTE.epoch = m.epoch; REMOTE.version = m.version; REMOTE.parts = m.parts || {}; REMOTE.you = m.you || null; REMOTE.lastBeat = Date.now(); REMOTE.status = 'on'; remoteApply(true); }
  else if (m.type === 'change') { REMOTE.version = m.version; Object.assign(REMOTE.parts, m.parts || {}); REMOTE.lastBeat = Date.now(); REMOTE.status = 'on'; remoteApply(false, Object.keys(m.parts || {})); }
  else if (m.type === 'reply') { const done = REMOTE.waiting.get(m.id); REMOTE.waiting.delete(m.id); if (done) done(m.reply || { ok: false }); }
  else if (m.type === 'beat') REMOTE.lastBeat = Date.now();
  else if (m.type === 'error') trouble(m.text || 'The app couldn’t read what this page sent.');
}
// The live preview: the first byte says what the picture is (1: what the audience sees), a JPEG after it.
function remotePicture(blob) {
  blob.slice(0, 1).arrayBuffer().then(head => {
    if (new Uint8Array(head)[0] !== 1) return;
    // A frame is decoded before it is shown, and goes into the picture already there: the picture is never rebuilt and never
    // empty, so nothing flickers while a video plays or a slide fades (the owner saw the picture's label flash between frames).
    const url = URL.createObjectURL(blob.slice(1, blob.size, 'image/jpeg')), seq = REMOTE.frame = (REMOTE.frame || 0) + 1, next = new Image();
    const show = () => { if (seq < (REMOTE.shownFrame || 0)) return URL.revokeObjectURL(url);      // a later frame is up already
      const old = REMOTE.preview, img = document.querySelector('#monLayers img.rm-preview'); REMOTE.shownFrame = seq; REMOTE.preview = url;
      if (img) { img.src = url; const kept = typeof monLast !== 'undefined' && monLast && monLast.querySelector('img.rm-preview'); if (kept) kept.src = url; } else remotePaintPreview();
      if (old) setTimeout(() => URL.revokeObjectURL(old), 1000); };
    next.src = url; (next.decode ? next.decode() : Promise.resolve()).then(show, show);
  });
}
// A command, as `sp` would type it. A refusal comes back in the app's own words, shown as the cue under what was clicked.
// An ok reply shows nothing, an end reached (`"at_end": true`) among them: the owner wants nothing said there.
function remoteSend(args, quiet) {
  REMOTE.sent.push(args);
  return new Promise(resolve => {
    const ws = REMOTE.socket;
    if (!ws || ws.readyState !== 1) return resolve({ ok: false, text: 'Not connected to SoftPresenter.' });
    if (REMOTE.waiting.size >= 4) return resolve({ ok: false, text: 'Waiting for SoftPresenter to answer. Try again in a moment.', busy: true });      // the server lets four wait
    const id = REMOTE.nextId++; REMOTE.waiting.set(id, resolve);
    ws.send(JSON.stringify({ type: 'command', id, args: args.map(String) }));
  }).then(r => { if (!r.ok && !quiet) refuse(r.text || 'SoftPresenter said no.'); return r; });
}

/* ───────── the app's state, as this page's ───────── */
function emptyDoc() {      // never through clear(): only reads go to the app until someone presses something
  Object.assign(state, { live: null, on: null, mediaOn: null, mediaPl: null, propsOn: [], message: null, ann: null, vox: null, cue: null, heldDeck: null, heldBible: null }); undoStack = []; redoStack = [];
  Object.assign(DOC, { songs: [], libraries: [], playlists: [{ id: 'rpl:', name: 'Connecting…', items: [] }], media: [], mediaPlaylists: [], timers: [], messages: [], props: [], macros: [], audio: [], versions: [], groups: [], screens: [] });      // nothing of the sample shows on the real page
  state.src = { type: 'pl', id: 'rpl:' }; state.openItem = null; state.mode = 'show'; state.mediaView = null; state.picked = { deck: null, set: [] }; state.songPick = []; state.mediaPick = []; state.itemPick = [];
  NOTES.length = 0;
}
const TEST_PATTERNS = { ColorBars: 'bars', Grid: 'grid', White: 'white' };
const wordsSlideFrom = (s, img) => ({ id: s.id || newId('rs'), group: s.group || '', label: s.label || '', notes: '', enabled: s.enabled !== false, hotkey: s.hot_key || '', advance: 0, transition: null, template: null, actions: [], media: null, img: img || s.thumb || null,
  objects: [obj('text', 'Words', { role: 'main', text: String(s.words || '').split(' / ').join('\n'), frame: { x: 120, y: 140, w: 1680, h: 800 }, style: { size: 80 } })] });
function songObject(key, title, more) {
  const cached = REMOTE.slides.get(key);
  return { id: key, title, info: { artist: '', author: '', publisher: '', year: '', ccli: '' }, notes: '', theme: null, transition: null, loop: false, arrangements: [], arrangement: null,
    slides: cached ? cached.slides : [], loaded: !!cached, ...more };
}
function remoteApply(all, changed = []) {
  const P = REMOTE.parts, has = k => all || changed.includes(k);
  // The app's language and its way of writing numbers (parts.app): the page's words follow it, live (remote-lang.js)
  if (has('app') && P.app && typeof UI === 'object') UI.set(P.app.language, P.app.format);
  if (has('bin')) {
    REMOTE.mediaById = !!(P.bin || {}).by_id;
    DOC.media = ((P.bin || {}).items || []).filter(b => okId(b.id)).map(b => ({ id: b.id, num: b.number, name: b.name, bg: '#151515', poster: b.poster || null, video: b.kind === 'video', length: 0, loop: !!b.loop, scaling: b.fit === 'fit' ? 'Scale to Fit' : 'Scale to Fill' }));
    DOC.mediaPlaylists = ((P.bin || {}).playlists || []).filter(p => okId(p.id)).map(p => ({ id: p.id, name: p.name, items: [], follow: null }));
  }
  if (has('timers')) DOC.timers = (P.timers || []).filter(t => okId(t.id)).map(t => { const k = t.kind || {};
    return { id: t.id, name: t.name, kind: k.type === 'countdown' ? 'down' : k.type === 'countdown_to' ? 'to' : 'up', start: k.type === 'countdown' ? k.seconds || 0 : k.type === 'elapsed' ? k.start || 0 : 0,
      at: k.type === 'countdown_to' ? `${two(k.hour)}:${two(k.minute)}` : '10:30', left: 0, run: !!t.running, description: t.description, app: t }; });
  if (has('messages')) DOC.messages = (P.messages || []).map(m => ({ id: nameId('rm', m.name), name: m.name, text: m.text || '', leaves: m.leaves_after || 0, look: 'Band', showing: !!m.showing }));
  if (has('props')) DOC.props = (P.props || []).map(p => ({ id: nameId('rp', p.name), name: p.name, clears: p.clears_after || 0, objects: [], showing: !!p.showing }));
  if (has('macros')) DOC.macros = (P.macros || []).map((m, n) => ({ id: nameId('rc', m.name), name: m.name, color: SWATCHES[2 + n % 6], atStart: !!m.startup, steps: [], appSteps: m.steps || [] }));
  if (has('versions')) DOC.versions = ((P.versions || {}).versions || []).filter(v => okId(v.id)).map(v => ({ id: v.id, name: v.name }));
  if (has('screens')) DOC.screens = ((P.screens || {}).screens || []).map((x, n) => ({ ...clone(SCREEN_LIKE), id: 'rs' + n, name: x.name, kind: x.kind === 'stage' ? 'Stage' : 'Audience', on: x.shown !== false, doing: x.doing || '', tone: x.tone }));
  if (all) remoteSend(['groups'], true).then(r => { if (r.ok && Array.isArray(r.data)) { DOC.groups = r.data.map(g => ({ name: g.group, color: okColour(g.color), key: g.key || '', names: g.names || [] })); render(); } });      // the groups' colours, for the dots under the slides
  if (has('library')) { const rev = (P.library || {}).rev;      // the library changed: the lists open here are read again
    if (REMOTE.library && REMOTE.library.rev !== rev) remoteFetchSongs();
    for (const name of Object.keys(REMOTE.libs)) if (REMOTE.libs[name].rev !== rev) remoteFetchLibrary(name); }
  if (has('playlist') || has('playlists') || has('bin') || has('library')) remotePlaylists();
  if (has('notices')) remoteNotices();
  remoteLive();
  remoteTimes();
  fixState(); render();
}
// The playlists: the one in front with its items; the others by name (their items come when asked for).
function remotePlaylists() {
  const P = REMOTE.parts, front = P.playlist || { items: [] }, songs = new Map();
  const was = (() => { const pl = DOC.playlists.find(p => p.front), it = pl && pl.items.find(i => i.id === state.openItem); if (!it) return null;
    const so = it.song && byId(DOC.songs, it.song); return { kind: it.kind, appId: so && so.appId, title: so ? so.title : it.name || '', rev: pl.rev }; })();
  const item = i => {
    const uid = okId(i.uid) ? i.uid : null, id = uid ? 'ru' + uid : 'ri' + (Number(i.item) | 0), base = { id, num: Number(i.item) | 0, uid };      // an item's own id, kept across moves
    if (i.kind === 'header') return { ...base, kind: 'header', name: i.title };
    if (i.kind === 'placeholder') return { ...base, kind: 'placeholder', name: i.title, song: null };
    if (i.kind === 'media') { const m = DOC.media.find(x => x.num === i.number); return { ...base, kind: 'media', media: m ? m.id : 'gone' }; }
    if (i.kind === 'media_playlist') { const mp = DOC.mediaPlaylists.find(x => x.name === i.title); return { ...base, kind: 'mediaPlaylist', mp: mp ? mp.id : 'gone' }; }
    if (i.missing) return { ...base, kind: 'song', song: 'gone', title: i.title };
    // a song or a passage: its slides come with `slides item N`, kept under the item's number and the playlist's rev
    const lib = (P.library || {}).rev, key = uid ? `is${uid}r${okId(lib) ? lib : 'x'}` : `is${okId(front.rev) ? front.rev : 'x'}n${Number(i.item) | 0}`;      // read again when the library changes
    songs.set(key, songObject(key, i.title, { appId: okId(i.id) ? i.id : null, num: i.number || null, item: i.item, uid, passage: i.kind === 'passage', notInLibrary: true }));
    return { ...base, kind: 'song', song: key };
  };
  const frontItems = (front.items || []).map(item);
  // A built-in playlist shows its label in the app's language ("Culto") while its stored name ("Service") keeps its id the
  // same through a language switch; commands name it by its number (the app refuses the stored name while it shows another)
  const shown = x => (typeof x.label === 'string' && x.label) || x.name;
  DOC.playlists = (P.playlists || []).map(p => ({ id: nameId('rpl', p.name), name: shown(p), num: p.number, rev: p.rev, orderRev: p.order_rev, front: !!p.front, items: p.front ? frontItems : [] }));
  if (!DOC.playlists.length) DOC.playlists = [{ id: nameId('rpl', front.name || ''), name: shown(front) || 'Playlist', front: true, items: frontItems }];
  const libSongs = remoteLibrarySongs();
  DOC.songs = [...songs.values(), ...libSongs];
  DOC.libraries = ((P.library || {}).libraries || []).map(l => ({ id: nameId('rl', l.name), name: l.name, songs: REMOTE.libs[l.name] ? REMOTE.libs[l.name].songs.map(x => libKey(x.id)) : [] }));
  const f = DOC.playlists.find(p => p.front) || DOC.playlists[0];
  if (was && was.rev !== front.rev) {      // reordered, added to or taken from elsewhere: the open item is found again by what it is
    const same = it => { const so = it.song && songs.get(it.song); return it.kind === was.kind && (so ? (was.appId ? so.appId === was.appId : so.title === was.title) : (it.name || '') === was.title); };
    const now = frontItems.find(i => i.id === state.openItem); if (!now || !same(now)) { const found = frontItems.find(same); state.openItem = found ? found.id : null; }
    state.itemPick = []; state.cue = null;
  }
  const onAll = state.src.type === 'lib' && (state.src.id === 'all' || DOC.libraries.some(l => l.id === state.src.id));      // All Songs or a library stays open; anything else goes back to the playlist in front
  if (!onAll && (state.src.type !== 'pl' || !byId(DOC.playlists, state.src.id) || !byId(DOC.playlists, state.src.id).front)) state.src = { type: 'pl', id: f.id };
  if (!f.items.some(i => i.id === state.openItem)) state.openItem = (f.items.find(i => i.kind === 'song') || f.items[0] || {}).id || null;
}
function remoteNotices() {
  const list = REMOTE.parts.notices || [];
  NOTES.length = 0;
  for (const n of list) if (n.kind !== 'ask' && Number.isSafeInteger(n.id)) NOTES.push({ id: n.id, kind: n.kind, text: n.text, time: new Date((n.time || 0) * 1000), seen: !!n.seen, action: null });
}
// questions from the app, with its own answers as buttons
// A question the page may not answer shows without its buttons, saying where it is answered (a device is let onto the screens
// only at the computer: the app refuses mirror:allow from a page)
const remoteAsks = () => (REMOTE.parts.notices || []).filter(n => n.kind === 'ask' && Number.isSafeInteger(n.id)).map(n => { const acts = n.actions || [], ok = acts.filter(a => ANSWERS.has(a.id));
  const atComputer = !ok.length && acts.some(a => /^mirror:/.test(String(a.id)));      // its own words, so they can be put in the app's language
  return { kind: 'ask', text: n.text, html: atComputer ? html`${n.text} <span class="sub">Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.</span>` : null, actions: ok.map(a => [a.label, `remoteAnswer:${n.id},${a.id}`]) }; });
A.remoteAnswer = ([id, action]) => remoteSend(['notices', 'answer', id, action]);
// What is on screen, and the switches beside it.
function remoteLive() {
  const L = REMOTE.parts.live || {}, on = L.live;
  state.audience = L.audience_on !== false; state.stage = L.stage_on !== false; state.identify = !!L.identify; DOC.settings.continuous = !!L.continuous;
  state.test = TEST_PATTERNS[L.test_pattern] || 'off';
  state.stageMsg = L.stage_message && L.stage_message.on ? L.stage_message.text || '' : '';
  const V = (REMOTE.parts.versions || {}).on; state.version = V && V.id ? { id: V.id, keep: !!V.keep, from: null } : null;
  if (!on) { state.on = null; state.live = null; }
  else {
    const all = decks();
    const deck = (Number.isInteger(L.live_item) && all.find(d => d.item && d.item.num === L.live_item)) || (on.id && all.find(d => d.song && d.song.appId === on.id)) || null;
    const s = (on.slide || 1) - 1, song = deck && deck.song, sl = song && song.slides[s];
    state.live = deck ? { deck: deck.key, q: deck.seq ? deck.seq.indexOf(s) : s, s } : null;
    const was = state.on;
    state.on = { slide: sl ? clone(sl) : wordsSlideFrom({ words: on.words, group: '' }, L.thumb), songId: song ? song.id : null, kind: on.kind === 'passage' ? 'bible' : 'songs', raw: true, bg: '#000000',
      title: on.song || '', group: sl ? sl.group : '', n: on.slide, total: on.slides, tr: DOC.settings.transition, stamp: was && was.title === on.song && was.n === on.slide ? was.stamp : Date.now() };
    state.on.slide.img = L.thumb || state.on.slide.img;
  }
  const media = REMOTE.parts.media || {};
  state.mediaOn = media.showing ? media.showing.id : null;
  state.ndiMuted = media.ndi_muted;
  state.message = L.message ? ((DOC.messages.find(m => m.name === L.message) || {}).id || null) : null;
  state.propsOn = (L.props || []).map(n => (DOC.props.find(p => p.name === n) || {}).id).filter(Boolean);
  remoteAudio();
  state.ann = null; state.advanceLeft = 0; state.build = L.build || 0;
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
        const left = k.hour * 3600 + k.minute * 60 + (k.second || 0) - day;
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
    if (v.loop && endsAt > startsAt && pos >= endsAt) pos = startsAt + (pos - startsAt) % (endsAt - startsAt);
    Object.assign(state.video, { playing: !!v.playing, pos: Math.min(endsAt ?? Infinity, Math.max(startsAt, pos)),
      loop: !!v.loop, mute: !!v.mute, startsAt, endsAt, trimmed, endAction: v.end_action });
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
function remoteTick() { remoteTimes(); remoteAudioPlace(); paintAudio(); paintClock(); }      // in place, as the sample's clock does: a press is never lost to a redraw

// The audio player (the app since 9bc1cc6). The status names the playing track, where it is (from when it started, on the
// app's clock, or where it was paused) and the switches; the tracks' names come from `audio`, asked for when the track isn't
// among those known. Only the playing track's length is sent, so the others show none.
function remoteAudio() {
  const a = REMOTE.parts.audio || {}, names = REMOTE.tracks || [], at = names.indexOf(a.track);
  if (a.track && at < 0 && !REMOTE.tracksAsked) { REMOTE.tracksAsked = true;
    remoteSend(['audio'], true).then(r => { REMOTE.tracksAsked = false; if (r.ok && Array.isArray(r.data)) { REMOTE.tracks = r.data.filter(x => typeof x === 'string'); remoteAudio(); render(); } }); }
  const list = names.length ? names : a.track ? [a.track] : [];
  DOC.audio = [{ id: 'app', name: 'Audio', tracks: list.map(n => ({ name: n, length: n === a.track ? Math.round((a.length_ms || 0) / 1000) : 0 })) }];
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
  const later = {}, settle = (k, f) => { clearTimeout(later[k]); later[k] = setTimeout(f, 250); }, seek = TYPED.seek, vseek = TYPED.vseek, volume = TYPED.volume, cross = C.crossfade;
  TYPED.seek = v => { if (!REMOTE.on) return seek(v); state.audio.pos = +v; paintAudio(); settle('seek', () => remoteSend(['audio', 'seek', String(Math.round(+v))])); };
  TYPED.vseek = v => {
    if (!REMOTE.on) return vseek(v);
    const item = state.mediaOn;
    state.video.pos = +v;
    paintClock();
    settle('vseek', () => { if (item && item === state.mediaOn) remoteSend(['video', 'seek', String(+v)]); });
  };
  const soundLevel = TYPED.soundLevel;
  TYPED.soundLevel = (v, el) => { if (!REMOTE.on) return soundLevel(v, el); renderRight(); refuse('The volume videos play at is set at the computer for now.'); };      // the app has no command for it yet; the slider goes back
  TYPED.volume = (v, el) => { volume(v, el); if (REMOTE.on) settle('volume', () => remoteSend(['audio', 'volume', String(Math.round(+v))])); };
  C.crossfade = v => REMOTE.on ? remoteSend(['audio', 'crossfade', String(+v)]) : cross(v); }

// All Songs: the app's list, each song with its own id (asked for when All Songs is opened, and again when the library changes)
function remoteFetchSongs() {
  const rev = (REMOTE.parts.library || {}).rev;
  remoteSend(['songs'], true).then(r => {
    if (!r.ok || !Array.isArray(r.data)) return;
    REMOTE.library = { rev, songs: r.data.filter(x => x && okId(x.id)).map(x => ({ id: x.id, num: x.number, title: x.title })) };
    remotePlaylists(); fixState(); render();
  });
}
const libKey = id => { const rev = (REMOTE.parts.library || {}).rev; return `sg${id}r${okId(rev) ? rev : 'x'}`; };
function remoteLibrarySongs() {      // every song in a list open here, once each
  const seen = new Map();
  for (const list of [REMOTE.library, ...Object.values(REMOTE.libs)]) for (const x of (list && list.songs) || []) if (!seen.has(x.id)) seen.set(x.id, songObject(libKey(x.id), x.title, { appId: x.id, num: x.num }));
  return [...seen.values()];
}
// A library of its own: its songs, each with its id (a song that can't be found has none, and isn't listed)
function remoteFetchLibrary(name) {
  const rev = (REMOTE.parts.library || {}).rev;
  remoteSend(['library', name], true).then(r => {
    if (!r.ok || !Array.isArray(r.data)) return;
    REMOTE.libs[name] = { rev, songs: r.data.filter(x => x && !x.missing && okId(x.id)).map(x => ({ id: x.id, num: x.number, title: x.title })) };
    remotePlaylists(); fixState(); render();
  });
}

// Slides are read when they come into view, so a long playlist opens at once: two at a time (the server lets four
// commands wait, and Next must never queue behind reads), each tried again a little later if the app was busy.
function remoteLoadVisible() {
  if (!REMOTE.on || REMOTE.status !== 'on') return;
  for (const d of decks()) { const so = d.song; if (so && !so.loaded && !REMOTE.loading.has(so.id) && !REMOTE.queue.some(x => x.id === so.id)) REMOTE.queue.push({ id: so.id, tries: 0 }); }
  remotePump();
}
function remotePump() {
  while (REMOTE.loading.size < 2 && REMOTE.queue.length) {
    const job = REMOTE.queue.shift(), so = byId(DOC.songs, job.id); if (!so || so.loaded) continue;
    REMOTE.loading.add(so.id); REMOTE.maxLoading = Math.max(REMOTE.maxLoading || 0, REMOTE.loading.size);
    const args = so.item ? ['slides', 'item', so.item] : so.appId ? ['slides', so.appId] : ['slides', so.num];
    remoteSend(args, true).then(r => {
      REMOTE.loading.delete(job.id);
      if (r.ok && Array.isArray(r.data)) {
        const slides = r.data.map(x => wordsSlideFrom(x)); REMOTE.slides.set(job.id, { slides });
        const now = byId(DOC.songs, job.id); if (now) { now.slides = slides; now.loaded = true; }
        remoteLive(); render();
      } else if (job.tries < 3 && REMOTE.on) setTimeout(() => { REMOTE.queue.push({ ...job, tries: job.tries + 1 }); remotePump(); }, 800 * (job.tries + 1));
      remotePump();
    });
  }
}

/* ───────── the show's controls, sent to the app ───────── */
function remoteWrap(name, fn) { const orig = window[name]; window[name] = function (...a) { return REMOTE.on ? fn(orig, ...a) : orig(...a); }; }
function remoteWrapA(name, fn) { const orig = A[name]; if (!orig) return; A[name] = function (...a) { return REMOTE.on ? fn(orig, ...a) : orig(...a); }; }
const frontPl = () => DOC.playlists.find(p => p.front) || DOC.playlists[0];
const aimOf = key => { const d = deckByKey(key), p = frontPl(); if (!(d && d.item && state.src.type === 'pl' && playlist() === p)) return null;
  return d.item.uid ? ['--aim', d.item.uid] : d.item.num ? ['--aim', d.item.num, '--rev', REMOTE.parts.playlist ? REMOTE.parts.playlist.rev : ''] : null; };
remoteWrap('go', (orig, key, q, s) => {
  const d = deckByKey(key); if (!d || !d.slides) return;
  if (q == null) q = d.seq.indexOf(s);
  const n = (q >= 0 ? d.seq[q] : s) + 1, aim = aimOf(key);
  state.cue = null;
  if (aim) return remoteSend(['go', aim[0], aim[1], n, ...aim.slice(2)]);
  if (d.song && (d.song.appId || d.song.num)) return remoteSend(['go', d.song.appId || d.song.num, n]);
  refuse('That can’t be put on screen from here yet.');
});
remoteWrap('step', (orig, dir) => {
  if (cueHere() && !state.on) return dir > 0 ? goCue() : moveCue(-1);
  if (Date.now() - REMOTE.lastStep < 90) return;      // a held key repeats faster than the server takes messages
  REMOTE.lastStep = Date.now();
  const aim = aimOf(state.openItem);
  remoteSend([dir > 0 ? 'next' : 'previous', ...(aim || [])]);
});
remoteWrap('clear', (orig, layer) => remoteSend(['clear', layer || 'all']));
// A media item is named to the app by its own id where the app takes one (its bin part says by_id), never by its place in the
// bin: with tiles dragged to new places a number can be a second stale, and a tap would show a different picture (the app's
// media-updates review, 28 November). An older app, which knows only numbers and names, gets those.
remoteWrap('showMedia', (orig, id) => { const m = mediaById(id); if (m) remoteSend(['media', 'show', REMOTE.mediaById ? m.id : m.num || m.name]); });
remoteWrap('playMediaPlaylist', (orig, id) => { const mp = byId(DOC.mediaPlaylists, id); if (mp) remoteSend(['media-playlist', 'play', mp.name]); });
remoteWrap('versionUse', (orig, id, keep) => remoteSend(id ? ['version', 'use', versionName(id), ...(keep ? ['--keep'] : [])] : ['version', 'off']));
remoteWrap('mutate', () => refuse(AT_THE_COMPUTER));
remoteWrapA('mode', (orig, [m]) => REASON[m] ? refuse(REASON[m]) : orig([m]));      // Bible and Edit aren't on the page yet: a tap says so
remoteWrapA('out', (orig, [k]) => remoteSend([k, state[k] ? 'off' : 'on']));
remoteWrapA('identify', () => remoteSend(['identify', state.identify ? 'off' : 'on']));
remoteWrapA('test', (orig, [k]) => remoteSend(['test', k]));
remoteWrapA('timer', (orig, [what, id]) => { const t = byId(DOC.timers, id); if (t) remoteSend(['timer', what === 'run' ? (t.run ? 'stop' : 'start') : 'reset', t.name]); });
remoteWrapA('message', (orig, [id]) => { const m = byId(DOC.messages, id); if (m) remoteSend(state.message === id ? ['message', 'hide'] : ['message', 'show', m.name]); });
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
remoteWrapA('stageMsg', (orig, [what]) => { const f = $('stageMsg'), text = f ? f.value.trim() : ''; if (what !== 'show') return remoteSend(['stage', 'message', 'clear']); if (!text) return refuse('Type the message first.'); remoteSend(['stage', 'message', text]); });
remoteWrapA('messageQuick', (orig, [what]) => { const f = $('quickMsg'), text = f ? f.value.trim() : ''; if (what !== 'show') return remoteSend(['message', 'hide']); if (!text) return refuse('Type the message first.'); remoteSend(['message', 'show', '--text', text]); });
remoteWrapA('addInput', () => refuse('Video inputs are added at the computer for now.'));
// What makes or changes things opens nothing here: it says at once where it is done (a form filled in vain helps nobody).
for (const name of ['transSheet', 'messageEdit', 'timerEdit', 'propNew', 'macroNew', 'newSong', 'importSheet', 'audioNew', 'macroStepDel', 'macroAtStart']) remoteWrapA(name, () => refuse(REASON.edit));
// The backdrop is set at the computer (the app keeps its command from pages: it can name a file on the computer), and a folder is imported there
for (const name of ['bdSet', 'bdClear', 'bdChoose', 'bdFile', 'bdFit', 'bdKeep']) remoteWrapA(name, () => refuse('The backdrop is set at the computer for now: Settings › Screens.'));
remoteWrapA('importFolder', () => refuse('Importing a folder of songs is done at the computer for now.'));
remoteWrapA('addMedia', () => refuse('Adding pictures and videos from here comes with the next step. Add them at the computer for now.'));
remoteWrapA('sampleBackgrounds', () => refuse('The sample backgrounds are added at the computer for now: the media bin’s list, Add the Sample Backgrounds.'));
// A message shown once: the app keeps it as "Quick message"
remoteWrapA('continuous', () => remoteSend(['continuous', DOC.settings.continuous ? 'off' : 'on']));
remoteWrapA('notesOpen', orig => { const closing = state.notesOpen; orig([]); if (closing) remoteSend(['notices', 'seen'], true); });
remoteWrapA('notesClear', () => remoteSend(['notices', 'clear']));
remoteWrapA('undo', () => refuse('Undo for changes made from here comes with the next step. Use Undo at the computer.'));
remoteWrapA('redo', () => refuse('Undo for changes made from here comes with the next step. Use Undo at the computer.'));
// another playlist: the app runs from the one in front, so choosing one here puts it in front there too
remoteWrapA('src', (orig, [type, id]) => { if (type === 'lib' && id === 'all') { orig([type, id]); if (!REMOTE.library) remoteFetchSongs(); return; }
  if (type === 'lib') { const l = byId(DOC.libraries, id); if (!l) return; orig([type, id]); if (!REMOTE.libs[l.name]) remoteFetchLibrary(l.name); return; }
  const p = byId(DOC.playlists, id); if (!p || p.front) return orig([type, id]);
  const args = Number.isSafeInteger(p.num) && okId(p.orderRev) ? [String(p.num), '--rev', p.orderRev] : [p.name];
  remoteSend(['playlist', 'open', ...args]); });
remoteWrap('render', orig => {
  if (state.mode !== 'show') { const why = REASON[state.mode] || REASON[state.mode === 'themes' ? 'edit' : 'settings']; state.mode = 'show'; state.sels = []; setTimeout(() => refuse(why), 0); }
  orig(); remoteLoadVisible();
});
// Each mode not yet open to a page says why, where it is chosen.
remoteWrap('renderTop', orig => {
  orig();
  const why = { bible: REASON.bible, edit: REASON.edit };
  for (const b of document.querySelectorAll('#modes [data-a^="mode:"]')) { const m = b.dataset.a.slice(5); if (why[m]) { b.classList.add('rm-not'); b.title = why[m]; } }
  const gear = $('gear'); if (gear) { gear.classList.add('rm-not'); gear.title = REASON.settings; }
  const c = $('connBtn'); if (!c) return;
  c.classList.add('rm'); c.classList.toggle('live', REMOTE.status === 'on'); c.classList.toggle('lost', REMOTE.status === 'lost' || REMOTE.status === 'stopped');
  c.querySelector('span').textContent = { on: 'Connected', connecting: 'Connecting…', lost: 'Reconnecting…', stopped: 'Connect', off: 'Not connected' }[REMOTE.status] || 'Not connected';
  c.title = REMOTE.status === 'on' ? `Running SoftPresenter${REMOTE.you ? ` as ${REMOTE.you.device}` : ''}` : REMOTE.status === 'stopped' ? 'Disconnected at the computer: click to connect again' : 'Waiting for SoftPresenter';
});
M.link = () => REMOTE.on ? [
  { head: REMOTE.you ? REMOTE.you.device : 'This device' },
  REMOTE.status === 'stopped' ? { t: 'Connect Again', f: () => { REMOTE.status = 'connecting'; renderTop(); remoteConnect(); } } : null,
  { t: 'Sign Out of This Device…', f: () => confirmDo('Sign out of this device?', 'SoftPresenter forgets this device. Signing in again needs the password.', 'Sign Out', () => remoteSignOut()) },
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
  return html`<img class="rm-preview" src="${REMOTE.preview}" alt="" aria-label="What the audience sees" draggable="false">${state.audience ? '' : html`<div class="off">The audience screens are off</div>`}`;
});
function remotePaintPreview() { if (REMOTE.on) renderMonitor(); }


// The tabs whose state the page isn't sent yet say so, rather than show anything that isn't the app's.
for (const [tab, what] of [['Stage', 'Choosing the stage layouts'], ['VoxLive', 'VoxLive']]) {
  const orig = TAB[tab];
  TAB[tab] = () => REMOTE.on ? html`<div class="lv-h"><span class="cap">${tab}</span></div><p class="ui-p sub rm-later">${what} comes to the remote page with the next step. Use the computer for now.</p>` : orig();
}

/* ───────── a stand-in for the app's socket, playing its captured samples (the checks, ?remote=fixture) ───────── */
// It replays the app's own clock as captured (each message's `now`), so times are worked out as they would be live.
class FixtureSocket extends EventTarget {
  constructor() { super(); this.readyState = 0; this.binaryType = 'blob'; setTimeout(() => { this.readyState = 1; this.dispatchEvent(new Event('open')); }, 0); }
  emit(data) { setTimeout(() => { if (this.readyState === 1) { const e = new MessageEvent('message', { data: typeof data === 'string' ? data : data }); this.dispatchEvent(e); } }, 0); }
  // ?fixture=es plays the same state in Spanish; ?fixture=first (or first-es) the untouched first playlist ("Service", "Culto")
  get mode() { return new URLSearchParams(location.search).get('fixture') || window.SP_FIXTURE || ''; }
  send(text) {
    const m = JSON.parse(text), F = window.REMOTE_FIXTURE, md = this.mode, es = /es$/.test(md), first = /^first/.test(md) && F.firstStart;
    const AU = F.audio || {};
    if (m.type === 'hello') { window.fixtureEmit = key => this.emit(JSON.stringify((first && first[key]) || AU[key] || F[key]));
      if (md === 'audio' && AU.snapshotAudio) { this.emit(JSON.stringify(AU.snapshotAudio)); if (m.preview) this.picture(); return; }      // a test sends a change or an error
      this.emit(JSON.stringify(first ? (es ? first.snapshotSpanish : first.snapshot) : es && F.snapshotSpanish ? F.snapshotSpanish : F.snapshot)); if (m.preview) this.picture(); return; }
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
  close(code = 1000) { if (this.readyState === 3) return; this.readyState = 3; this.dispatchEvent(new CloseEvent('close', { code })); }
}
// A slide picture the app can't give (a passage only listed, or the app busy) leaves the slide's words showing.
document.addEventListener('error', e => { if (e.target && e.target.matches && e.target.matches('img.sl-img')) e.target.hidden = true; }, true);

/* ═════════ main.js ═════════ */
// Wiring: one handler each for clicks, right-clicks, changes, typing and keys; the clock; and the start.
'use strict';

/* ───────── clicks and menus ───────── */
// A card that opens on a click opens from the keyboard too: Enter or Space while it has the focus (not while a key or field inside it has)
document.addEventListener('keydown', e => { const c = e.target; if ((e.key === 'Enter' || e.key === ' ') && c.matches && c.matches('[role="button"][data-a]') && !e.metaKey && !e.ctrlKey && !e.altKey) { e.preventDefault(); e.stopPropagation(); const a = c.dataset.a; act(a, c, e); flushRender(); const again = document.querySelector(`[role="button"][data-a="${a}"]`); if (again) again.focus(); } }, true);
// Enter in a field marked data-enter does that field's main action (the stage message: show it)
document.addEventListener('keydown', e => { const f = e.target.closest && e.target.closest('input[data-enter]'); if (f && e.key === 'Enter' && !e.isComposing) { e.preventDefault(); act(f.dataset.enter, f, e); flushRender(); } });
document.addEventListener('click', e => {
  if (e.target.closest && e.target.closest('.renaming')) return;      // a click inside a name being retyped places the caret, nothing else
  const el = e.target.closest('[data-a]'), inMenu = e.target.closest('#menu');
  if (el) lastAct = { rect: el.getBoundingClientRect(), at: Date.now() };      // where a refusal's cue goes
  if (state.menu && !inMenu && !(el && el.dataset.a.startsWith('menu:'))) closeMenu();
  if (!el) { if (e.target.id === 'scrim') document.body.classList.remove('nav-open'); if (e.target.id === 'sheet') closeSheet(); return; }
  if (el.disabled) return;
  act(el.dataset.a, el, e);
  flushRender();
});
document.addEventListener('pointerdown', e => { pointerHeld = true; pointerEl = e.target; }, true);
const pointerGone = () => { pointerHeld = false; pointerEl = null; setTimeout(flushRender, 0); };
document.addEventListener('pointerup', pointerGone, true); document.addEventListener('pointercancel', pointerGone, true); window.addEventListener('blur', pointerGone);
document.addEventListener('contextmenu', e => {
  const el = e.target.closest('[data-m]'); if (!el) return;
  e.preventDefault();
  const [kind, ...rest] = el.dataset.m.split(':'), args = rest.join(':').split(',');
  if (M[kind]) openMenu(M[kind](args), e.clientX, e.clientY);
});
document.addEventListener('change', e => {
  if (e.target.matches('select, input[type=range]') && !e.target.closest('#sheet')) setTimeout(() => e.target.blur(), 0);      // so the arrow keys go back to running the show
  const el = e.target.closest('[data-c]'); if (!el) return;
  const n = el.dataset.c.indexOf(':'), name = n < 0 ? el.dataset.c : el.dataset.c.slice(0, n), args = n < 0 ? [] : el.dataset.c.slice(n + 1).split(',');
  fromField = pointerHeld && !!pointerEl && pointerEl !== el && !el.contains(pointerEl);      // only when the press that ended the edit landed on something else
  try { if (C[name]) C[name](el.type === 'checkbox' ? el.checked : el.value, args, el); } finally { fromField = false; }
});
A.nav = () => document.body.classList.toggle('nav-open');

/* ───────── typing ───────── */
const TYPED = {
  find: () => renderFind(),
  filter: (v, el) => { state.filter = v; renderShowLeft(); const f = document.querySelector('[data-i="filter"]'); f.focus(); f.setSelectionRange(v.length, v.length); },
  size: v => { DOC.settings.size = +v; document.documentElement.style.setProperty('--tile', v + 'px'); },
  vseek: v => { const r = rowVideo(); if (r) r.v.pos = +v; syncVideo(); paintClock(); const e = $('vSeek'); if (e && r) e.style.setProperty('--p', (r.m.length ? +v / r.m.length * 100 : 0) + '%'); },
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
  if (does === 'next') { took(); step(1); return true; }
  if (does === 'previous') { took(); step(-1); return true; }
  if (does === 'clearAll') { took(); state.picked = { deck: null, set: [] }; clear('all'); return true; }
  if (KEY_CLEARS[does]) { took(); clear(KEY_CLEARS[does]); return true; }
  // Hide the Words: the words off the audience screens, the slide's background and media left up (Clear Slide takes the background too)
  if (does === 'hideWords') { took(); if (state.on && !state.on.hidden) { state.on.hidden = true; render(); } return true; }
  // Show Again: back what Hide the Words or a clear last took off, if nothing has gone up since; else nothing
  if (does === 'showAgain') { took(); if (state.on && state.on.hidden) { state.on.hidden = false; render(); } else if (!state.on && state.lastOff) { state.on = state.lastOff; state.lastOff = null; render(); } return true; }
  // Show Selected: what Enter puts on screen: the cued slide or verse, else the picked slide, else the open item from its first slide
  if (does === 'showSelected') { took(); const p = state.picked, pd = p.deck && deckByKey(p.deck);
    if (cueHere()) return goCue(), true;
    if (pd && pd.slides && p.set.length) return go(p.deck, null, p.set[0]), true;
    const d = state.mode === 'bible' ? deckByKey('bible') : decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem));
    if (d && d.slides && d.seq.length) go(d.key, 0); return true; }
  if (does === 'addToPlaylist') { took(); const pl = front();
    if (state.mode === 'bible') return A.bibleAdd([pl.id]), true;
    if (state.mode === 'show' && state.src.type === 'lib' && state.openSong) { const sg = songById(state.openSong); mutate(() => { pl.items.push({ id: newId('it'), kind: 'song', song: sg.id }); }); toast(`Added ${sg.title} to ${pl.name}.`); return true; }
    refuse('Open a song in a library, or a passage in Bible, to add it to the playlist'); return true; }
  if (does === 'removeFromPlaylist') { took(); if (state.mode === 'show' && state.src.type === 'pl' && itemSel().length) removeItems(itemSel()); else refuse('Pick an item in the playlist to take it out'); return true; }
  if (does === 'goBible') { took(); A.mode(['bible']); return true; }
  if (does === 'goService') { took(); A.mode(['show']); return true; }
  // In Bible, First and Last go to the first and last verse (as the app has it, SoftPresenter2 26 November): of the passage on
  // screen if one is, else of the one open here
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
  const r = parseRef(el.value);
  if (el.id === 'find' && does === 'addToPlaylist') return findAdd(), true;
  if (r && !r.missing) { clearTimeout(brefTimer); if (el.id === 'find') { noteTyped(el.value); el.value = ''; renderFind(); } el.blur(); lookUp(r); return runKeyAction(does, e); }      // as Enter does in each
  const first = el.id === 'find' && document.querySelector('#found [data-a]'); if (!first) { refuse(el.id === 'find' ? 'Nothing found to show' : 'Type a reference to show'); return true; }
  first.click(); return runKeyAction(does, e);
}
document.addEventListener('keydown', e => {
  if (state.keyCapture) { e.preventDefault(); e.stopPropagation(); return keyCaptured(e); }      // Settings › Keys › Add a Key is listening
  const el = e.target, k = e.key, cmd = e.metaKey || e.ctrlKey;
  // The show's keys go by their place on the keyboard, not the letter it types, so they work with any layout (C is the chorus
  // with a Russian layout too, where it types "с"); typing a reference in Bible still takes the letter typed.
  const pk = /^Key[A-Z]$/.test(e.code || '') ? e.code.slice(3).toLowerCase() : e.code === 'Slash' ? '/' : /^Digit[0-9]$/.test(e.code || '') ? e.code.slice(5) : k;
  // Command-N opens New Presentation, wherever the keyboard is not in a field (the app's rule). A browser keeps Command-N for its own new window, so in a browser tab this page never hears it: there Control-N does it, and the New key over the list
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
    if (k === 'Enter') { const r = parseRef(el.value); if (r && !r.missing) { noteTyped(el.value); el.value = ''; renderFind(); el.blur(); return lookUp(r); } const first = document.querySelector('#found [data-a]'); if (first) first.click(); }
    return;
  }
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

  const p = state.picked, d = p.deck && deckByKey(p.deck);
  if (cmd && d && d.song && p.set.length && 'cxv'.includes(k.toLowerCase())) { e.preventDefault(); return slideOp(p.deck, p.set[0], { c: 'copy', x: 'cut', v: 'paste' }[k.toLowerCase()]); }
  if (cmd && k.toLowerCase() === 'a' && state.mode === 'show') { e.preventDefault();      // ⌘A picks every row of the left column's list
    if (state.src.type === 'pl') { state.itemPick = itemIds(); state.itemAnchor = state.itemPick[0]; } else if (state.src.type === 'lib') state.songPick = librarySongs().map(s => s.id); return renderShowLeft(); }
  if (cmd || e.altKey) return;
  if (e.shiftKey && (k === 'ArrowUp' || k === 'ArrowDown') && state.mode === 'show' && state.src.type === 'pl') { e.preventDefault();      // Shift-↑/↓ grow or shrink the pick from the anchor
    const ids = itemIds(), a = state.itemAnchor || state.openItem || ids[0], c = ids[Math.max(0, Math.min(ids.length - 1, ids.indexOf(state.itemCursor || a) + (k === 'ArrowUp' ? -1 : 1)))];
    state.itemAnchor = a; state.itemCursor = c; state.itemPick = itemRange(a, c); return renderShowLeft(); }
  if ((k === 'Delete' || k === 'Backspace') && state.mode === 'show' && state.src.type === 'pl' && !(d && d.song && p.set.length) && !state.mediaPick.length && itemSel().length) { e.preventDefault(); return removeItems(itemSel()); }
  if ((k === 'Delete' || k === 'Backspace') && state.mediaView && state.mediaPick.length && !(d && d.song && p.set.length)) { e.preventDefault(); const mp = byId(DOC.mediaPlaylists, state.mediaView); if (mp.follow) return refuse('It follows a folder: what is in the folder is in it, by name'); const all = [...state.mediaPick]; state.mediaPick = []; return mutate(() => { mp.items = mp.items.filter(x => !all.includes(x)); }); }      // in a media playlist's view, Delete removes from that playlist only, at once
  if ((k === 'Delete' || k === 'Backspace') && !(d && d.song && p.set.length) && (state.songPick.length || state.mediaPick.length)) {      // what is picked in the list last clicked
    e.preventDefault(); const songs = state.songPick.length, ids = songs ? [...state.songPick] : [...state.mediaPick];
    return confirmDo(songs ? `Delete ${ids.length} song${ids.length > 1 ? 's' : ''}?` : `Take ${ids.length} item${ids.length > 1 ? 's' : ''} out of the bin?`, songs ? 'They leave every library; playlists keep their place and show them as missing. This can’t be undone.' : 'The files stay where they are.', 'Delete', () => mutate(() => {
      if (songs) { DOC.songs = DOC.songs.filter(s => !ids.includes(s.id)); DOC.libraries.forEach(l => { l.songs = l.songs.filter(x => !ids.includes(x)); }); state.songPick = []; }
      else { DOC.media = DOC.media.filter(m => !ids.includes(m.id)); DOC.mediaPlaylists.forEach(pl => { pl.items = pl.items.filter(x => !ids.includes(x)); }); state.mediaPick = []; } }));
  }
  if ((k === 'Delete' || k === 'Backspace') && d && d.song && p.set.length) { e.preventDefault(); const key = p.deck, s = p.set[0], n = p.set.length; return undoable(n > 1 ? `Delete ${n} slides?` : 'Delete this slide?', 'Undo brings them back.', 'Delete', () => slideOp(key, s, 'delete')); }
  // a key's row goes by its place (keyIdOf); in Bible, letters and digits type a reference whatever a row says
  const does = state.mode === 'bible' && (/^[a-z0-9]$/i.test(pk) || /^[\p{L}\p{N}]$/u.test(k)) ? undefined :      // …or the letter a key types there (ю on the . key of a Russian layout)
     keyAction(keyIdOf(e)) || keyAction(pk) || keyAction(k);
  if (cueHere() && !state.on && ((k === 'ArrowRight' && does === 'next') || (k === 'ArrowLeft' && does === 'previous'))) { e.preventDefault(); return moveCue(k === 'ArrowRight' ? 1 : -1); }      // nothing on screen: the arrows choose (while they are still Next and Previous), Space or Enter put it on
  if ((state.mode === 'bible' || (does !== 'first' && does !== 'last')) && runKeyAction(does, e)) return;      // First and Last wait for Service's own checks below; Bible's run here
  if (state.mode === 'bible' && (k === 'ArrowUp' || k === 'ArrowDown')) { e.preventDefault(); const dir = k === 'ArrowUp' ? -1 : 1;      // as the app has it (a55e297), the owner's rule:
    if (state.on) return step(dir);                                    // something on screen: the arrows stay with it, as Space does
    if (cueHere()) return moveCue(dir);                                // nothing on screen: they move the pick
    const bd = bibleDeck(), at = Math.max(0, bd.slides.findIndex(sl => sl.v === B().ref.from)); setCue('bible', state.bible.opts.per === 'verse' ? at : 0); render(); return followLive('.cued'); }      // nothing picked: pick the passage's first verse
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
    const d = decks().find(x => x.key === (state.src.type === 'lib' ? 'lib-' + state.openSong : state.openItem)); e.preventDefault();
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
  $('aGone').textContent = mmss(a.pos); $('aLeft').textContent = tr ? '−' + mmss(Math.max(0, tr.length - a.pos)) : '0:00';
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
  'clickMode:one': 'A click on any slide puts it on screen.', 'clickMode:double': 'A double-click puts a slide on screen. Within the item already on screen, one click does.', 'keyStyle:standard': 'SoftPresenter’s own keys.', 'keyStyle:softprojector': 'Esc and the full stop take the slide off screen.', keyStyle: 'Which set of keys runs the show.',
  keyDoes: 'Choose what this key does in the show.', keyAdd: 'Add another key, or a clicker’s button, and choose what it does.', keysReset: 'Put every key back to what it did at first.',
  cvFilter: 'Show only these rows.',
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
function renderFind() {
  const box = $('found'), text = $('find').value, want = text.trim().toLowerCase(), ref = parseRef(text);
  box.hidden = !want; if (!want) return;
  // each result says what kind it is at a glance: a note in the library tint for a song, an open book in the scripture tint for the Bible
  const row = (a, title, tag, line) => { const kind = a.startsWith('bible') ? 'bible' : 'song', drag = kind === 'bible' ? 'passage,' + a.slice(10) : 'song,' + a.slice(9).split(',')[0];
    return html`<button class="fd-row ${kind}" data-a="${a}" draggable="true" data-drag="find:${drag}" title="Drag it into a playlist${kind === 'song' ? ' or a library' : ''}"><i class="fd-ico">${kind === 'bible' ? I.book : I.note}</i><b>${title}</b><span class="mono">${tag}</span><em>${line}</em></button>`; };
  const lang = readLang(text), bib = bibleIn(lang) || 'kjv', short = BIBLE_DATA.bibles[bib].short;      // Bible rows in the language being read
  const rows = !ref ? [] : ref.missing ? [html`<div class="none">This sample only has ${BIBLE_SAMPLE}</div>`] : [row(`bibleOpen:${ref.book},${ref.chapter},${ref.from},${ref.to}`, refTitle(ref, bib), `Bible · ${short}`, bibleText(bib, ref.book, ref.chapter, ref.from))];
  let n = 0;
  for (const s of DOC.songs) for (let k = 0; k < s.slides.length && n < 6; k++) if ([s.title, s.slides[k].group, allWords(s.slides[k])].join('\n').toLowerCase().includes(want)) { rows.push(row(`findSong:${s.id},${k}`, s.title, `Song · ${s.slides[k].group}`, slideWords(s.slides[k]).split('\n')[0])); n++; }
  if (/^\d+$/.test(want)) for (const s of DOC.songs) if (s.from && s.from.no === +want) { rows.push(row(`findSong:${s.id},0`, s.title, `Song · № ${s.from.no}`, slideWords(s.slides[0]).split('\n')[0])); n++; }      // a song from the catalog, by the catalog's number for it
  rows.push(...catFind(want, Math.max(2, 6 - n)));      // then the downloaded songbooks' songs, before Bible verses
  if (!ref && want.length >= 3) { let b = 0; const src = BIBLE_DATA.text[bib]; for (const book in src) for (const ch in src[book]) for (const v in src[book][ch]) if (b < 3 && src[book][ch][v].toLowerCase().includes(want)) { rows.push(row(`bibleOpen:${book},${ch},${v},${v}`, refTitle({ book, chapter: +ch, from: +v, to: +v }, bib), `Bible · ${short}`, src[book][ch][v])); b++; } }
  // The list has a line at its foot saying what the keys do. After a drop the box rests: it has given the keyboard back to
  // the show (Space, the arrows, Return and letters run the slides), so the list says so and steps back: its rows dim, the
  // box's words dim, and / shows in the box again. The rows still drag, for the next song. (SoftPresenter2's ask, 27 November.)
  const resting = document.activeElement !== $('find');
  box.classList.toggle('resting', resting); $('find').classList.toggle('resting', resting);
  put(box, rows.length ? rows : html`<div class="none">Nothing found</div>`, resting
    ? html`<div class="fd-foot rest"><span>The keys run the slides again.</span><span><b>Drag</b> another in</span><span><kbd>/</kbd> or a click in the box to search again</span><span><kbd>${keyText('esc')}</kbd> Close</span></div>`
    : html`<div class="fd-foot"><span><kbd>↵</kbd> Open</span><span><kbd>${keyText('⌘↵')}</kbd> Add to Playlist</span><span><kbd>${keyText('esc')}</kbd> Close</span></div>`);
}
// the list follows the box: typing while it holds the keyboard, resting when it doesn't; a click anywhere else while it rests
// ends the search, as Esc does (the list would otherwise stay over the slides' top line)
$('find').addEventListener('focus', () => { if ($('find').value.trim()) renderFind(); });
$('find').addEventListener('blur', () => setTimeout(() => { if ($('find').value.trim()) renderFind(); }, 0));
document.addEventListener('pointerdown', e => { const f = $('find'); if (!f.value.trim() || document.activeElement === f) return;
  if (e.target.closest && (e.target.closest('#found') || e.target.closest('#find'))) return; f.value = ''; renderFind(); }, true);
// ⌘Return in find: the first result goes into the playlist in front (a passage as one item), and nothing goes on screen
function findAdd() {
  const f = $('find'), r = parseRef(f.value), first = document.querySelector('#found [data-a]'), p = state.src.type === 'pl' ? playlist() : DOC.playlists[0];
  let item = null, name = '';
  if (r && !r.missing) { item = { kind: 'passage', passage: { book: r.book, chapter: r.chapter, from: r.from, to: r.to } }; name = refTitle(r); }
  else if (first && first.dataset.a.startsWith('findSong:')) { const id = first.dataset.a.slice(9).split(',')[0]; item = { kind: 'song', song: id }; name = songById(id).title; }
  else if (first && first.dataset.a.startsWith('findCat:')) { const key = first.dataset.a.slice(12).split(',')[0]; item = { kind: 'song', catKey: key }; name = catSong(key).title; }      // from the catalog: it joins the library as it goes in
  else if (first && first.dataset.a.startsWith('bibleOpen:')) { const [book, ch, v] = first.dataset.a.slice(10).split(','); item = { kind: 'passage', passage: { book, chapter: +ch, from: +v, to: +v } }; name = refTitle(item.passage); }
  if (!item) return refuse('Nothing to add');
  mutate(() => { if (item.catKey) { item.song = catJoin(item.catKey).id; delete item.catKey; } p.items.push({ id: newId('it'), ...item }); }); f.value = ''; renderFind(); f.blur(); if (!(state.mode === 'show' && state.src.type === 'pl' && p === playlist())) toast(`${name} added to ${p.name}`);      // only when it went out of sight
}
A.findSong = ([id, k]) => {       // jump to it and cue that slide; nothing goes on screen until Enter
  $('find').value = ''; $('found').hidden = true; $('find').blur(); state.mode = 'show'; deckCache = null;
  let d = decks().find(x => x.song && x.song.id === id);
  if (!d) { state.src = { type: 'lib', id: 'all' }; state.openSong = id; deckCache = null; d = decks()[0]; } else if (state.src.type === 'lib') state.openSong = id; else state.openItem = d.key;
  setCue(d.key, null, +k); render();
  const el = document.querySelector('#slides .cued'); if (el) el.scrollIntoView({ block: 'center' });
};

/* ───────── the clock: it changes only the text it owns, and redraws the rest only when something really changed ───────── */
function paintClock() {
  $('clock').textContent = new Date().toLocaleTimeString('en-GB');
  for (const t of DOC.timers) { const el = document.querySelector(`[data-time="${CSS.escape(t.id)}"]`); if (el) el.textContent = fmt(t.left); }
  const run = DOC.timers.find(t => t.run), rt = $('runTimer'); rt.hidden = !run; if (run) rt.textContent = `${run.name} ${fmt(run.left)}`;
  const r = rowVideo(), m = r && r.m, v = r ? r.v : state.video;
  if (m && $('vSeek')) { if (document.activeElement !== $('vSeek')) $('vSeek').value = v.pos; $('vSeek').style.setProperty('--p', (m.length ? v.pos / m.length * 100 : 0) + '%'); $('vGone').textContent = mmss(v.pos); const left = Math.max(0, vidEndAt(m) - v.pos); $('vLeft').textContent = '-' + mmss(left);
    const soon = state.vidLook && v.playing && vidEnd(m, v) !== 'loop' && left <= 30, last = soon && left <= 10; for (const id of ['vLeft', 'vLeftD']) { const e = $(id); if (e) { e.textContent = '-' + mmss(left); e.classList.toggle('soon', !!soon && !last); e.classList.toggle('last', !!last); } } if ($('vGoneD')) $('vGoneD').textContent = mmss(Math.max(0, v.pos - (m.in || 0))); }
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
  else if (state.ann) { const s = songById(state.ann.song); if (!s) state.ann = null; else if (--state.ann.left <= 0) { state.ann.q = (state.ann.q + 1) % s.slides.length; state.ann.left = s.slides[state.ann.q].advance || 8; changed = true; } }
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
if (REMOTE_MODE) remoteStart();      // served by SoftPresenter: its own state; only reads are sent until someone presses something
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
  if (q.get('bible') !== 'old' && !q.has('selftest')) state.bibleNew = true;      // PROPOSED, 11 December: the Bible view's simpler top line, Show key and reading room (?bible=old for the view as it was)
  if (q.get('opts') === 'popup') state.boPopup = true;
  if (q.get('get') === 'old') state.getOld = true;
  if (q.get('backdrop') === 'old') state.bdOld = true;      // the page without the backdrop (approved 13 December)      // the chooser without its Add songs part
  if (q.get('face') === 'old') document.body.classList.add('face-old');      // the computer's own faces, as before 11 December (?face=old)
  if (q.get('media') !== 'old') { state.mediaLook = 3; document.body.classList.add('md1', 'md2', 'md3'); }
  if (q.get('list') !== 'old') { state.listLook = 'i'; document.body.classList.add('li'); }
  { const vq = q.get('video'); state.vidLook = vq === 'old' ? null : /^[bc]$/.test(vq || '') ? vq : 'a'; state.vidMore = q.get('more') ? +q.get('more') : state.vidLook === 'a' ? 2 : 0; if (state.vidLook) document.body.classList.add('vid-' + state.vidLook); if (q.get('open')) state.vidOpen = true;
    if (vq) { const m = DOC.media.find(x => x.video); if (m) { state.mediaOn = m.id; state.video.pos = 52; state.video.loop = false; m.end = 'stop'; } } } if (q.get('link')) document.body.classList.add('showlink'); /* ?notice=error|warn|update|new puts one sample notice of that kind in the list, to see the Notices key's lamp */ if (q.get('notice')) { const k = { error: ['trouble', 'The second screen stopped answering'], warn: ['warn', 'The disk is nearly full'], update: ['update', 'SoftPresenter 0.9.1 is ready to install'], new: ['info', 'Added to Sunday morning'] }[q.get('notice')]; if (k) NOTES.unshift({ kind: k[0], text: k[1], time: new Date() }); } /* the Sample data key is the prototype's own, not the product's: hidden unless ?link=1 */ }
render();      // the first drawing came before these were read
if (/^[abcd]$/.test(q.get('tabs') || '')) state.tabLook = q.get('tabs'); if (/^(a|b|c)$/.test(q.get('lit') || '')) state.tabLit = q.get('lit'); if (/^(fade|slide|rise)$/.test(q.get('page') || '')) state.pageAnim = q.get('page');      // the tab row's three looks, to choose from
if (q.get('mediarow')) state.mediaRowsOff = true; if (q.get('boxold')) state.boxNew = false; if (q.get('animold')) state.animNew = false;      // the Box tab as it was, for comparison
qhPaint();
if (DEMOS[q.get('demo')]) DEMOS[q.get('demo')]();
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
if (['keys2', 'keysheet', 'keyschanged', 'keyschangedsheet', 'keyspj', 'keyspjsheet', 'endmark', 'endmarkcopy', 'slidesend', 'endlook', 'endlookdots', 'hidewords', 'su0pj'].includes(q.get('demo'))) DEMOS[q.get('demo')]();
DEMOS.arr = () => { const g = DOC.songs[0].arrangements[0].groups; g.splice(1, 1, 'Chorus', 'Chorus', 'Chorus'); deckCache = null; go(decks().find(d => d.song === DOC.songs[0]).key, 3); };      // Testing aid: a group sung three times
if (q.get('demo') === 'arr') DEMOS.arr();

DEMOS.sound = () => { state.mode = 'settings'; state.section = 'Sound'; DOC.settings.sound.music = { to: 'usb', pair: 1 }; DOC.settings.sound.video.to = 'tv'; render(); };
if (q.get('demo') === 'sound') DEMOS.sound();
// Testing aids for the design review: states that had no demo of their own
Object.assign(DEMOS, { messages: () => { state.tab = 'Messages'; render(); }, timers: () => { state.tab = 'Timers'; DOC.timers[0].run = true; render(); }, webctl: () => { state.mode = 'settings'; state.section = 'Web control'; render(); },
  bslides: () => { state.mode = 'bible'; B().view = 'slides'; render(); }, chooser: () => { state.srcMenu = true; render(); }, onescreen: () => { state.monScreen = DOC.screens[1].id; render(); }, cleared: () => { A.clear(['all']); },
  editwords: () => { A.mode(['edit']); const b = document.querySelector('[data-a^="edWords"], [data-a="words"]'); if (b) b.click(); }, scropen: () => { state.mode = 'settings'; state.section = 'Screens'; state.scrOpen = DOC.screens[0].id; render(); } });
if (['messages', 'timers', 'webctl', 'bslides', 'chooser', 'onescreen', 'cleared', 'editwords', 'scropen'].includes(q.get('demo'))) DEMOS[q.get('demo')]();
if (q.has('dump')) setTimeout(() => { const sc = document.createElement('script'); sc.src = 'handoff/dump.js'; document.body.appendChild(sc); }, 400);      // the hand-off's measuring pass
if (q.has('schema')) setTimeout(() => { const sc = document.createElement('script'); sc.src = 'handoff/schema.js'; document.body.appendChild(sc); }, 300);
// Testing aids: the find list with both kinds, a cued verse, a cued slide
Object.assign(DEMOS, { findmix: () => { $('find').value = 'light'; renderFind(); }, cuebible: () => { lookUp(parseRef('gen 1 4')); }, cueshow: () => { A.openItem([decks().find(d => d.song).key, 'key']); } });
if (['findmix', 'cuebible', 'cueshow'].includes(q.get('demo'))) DEMOS[q.get('demo')]();
Object.assign(DEMOS, { blists: () => { lookUp(parseRef('jn 3 16')); DOC.settings.bibleBooks = 'lists'; render(); }, bru: () => { lookUp(parseRef('jn 3 16')); DOC.settings.bibleLang = 'ru'; render(); } });      // Testing aids: the book lists, and the page in Russian
if (['blists', 'bru'].includes(q.get('demo'))) DEMOS[q.get('demo')]();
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
if (['scrndi', 'scrstage', 'scrdeck', 'scrkey', 'scrclash', 'scrident', 'scrnostage'].includes(q.get('demo'))) DEMOS[q.get('demo')]();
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
if (['vers1', 'vers2', 'vers3', 'vers4'].includes(q.get('demo'))) DEMOS[q.get('demo')]();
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
if (['notes', 'notesnew', 'noteask', 'noterefuse', 'notenewer', 'spready', 'mirror', 'mirrorask', 'mirrorbox'].includes(q.get('demo'))) DEMOS[q.get('demo')]();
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
if (/^(su|cat)/.test(q.get('demo') || '') && DEMOS[q.get('demo')]) DEMOS[q.get('demo')]();
// Testing aid: the sample backgrounds: offered in the media bin's list, offered by an empty bin, and once added
Object.assign(DEMOS, {
  samplesmenu: () => setTimeout(() => { const el = document.querySelector('[data-a="menu:mediaSrc"]'), r = el.getBoundingClientRect(); openMenu(M.mediaSrc(), r.left, r.bottom + 4); }, 50),
  samplesempty: () => { DOC.media = []; DOC.mediaPlaylists.forEach(p => { p.items = []; }); state.mediaOn = null; render(); },
  samples: () => A.sampleBackgrounds(),
});
if (/^samples/.test(q.get('demo') || '') && DEMOS[q.get('demo')]) DEMOS[q.get('demo')]();
// Testing aid: an NDI source in a slide: just added (its source to choose), finding none, without NDI, chosen, and stopped
Object.assign(DEMOS, {
  ndiadd: () => { DEMOS.edit(); edInsert('ndi', null); render(); },
  ndinone: () => { state.ndi = 'looking'; DEMOS.edit(); edInsert('ndi', null); render(); },
  ndimissing: () => { state.ndi = 'none'; DEMOS.edit(); edInsert('ndi', null); render(); },
  ndiobj: () => { DEMOS.edit(); edInsert('ndi', 'STREAM-PC (Camera 1)'); render(); },
  ndilost: () => { DEMOS.edit(); edInsert('ndi', 'STREAM-PC (Camera 1)'); state.ndiLost = ['STREAM-PC (Camera 1)']; trouble('NDI “Camera 1” stopped sending. Its slides show without it until it is back.'); render(); },
  webadd: () => { DEMOS.edit(); edInsert('web', ''); render(); },
});
if (/^(ndi|webadd|deck|rmdevices|rmlocal|integask|scrvox|qhelp|mediarows|report)/.test(q.get('demo') || '') && DEMOS[q.get('demo')]) DEMOS[q.get('demo')]();
// Testing aid: the inspector's tabs for each kind: a picture, a web page's Box, and two kinds picked together
Object.assign(DEMOS, {
  insppic: () => { DEMOS.edit(); edInsert('media', 'm1'); render(); },
  inspbox: () => { DEMOS.edit(); edInsert('web', 'https://example.org/live'); state.itab = 'Box'; render(); },
  inspmixed: () => { DEMOS.edit(); edInsert('web', 'https://example.org/live'); state.sels.push(edTarget().holder.objects[0].id); render(); },
});
if (/^insp/.test(q.get('demo') || '') && DEMOS[q.get('demo')]) DEMOS[q.get('demo')]();
// Testing aid: the homes of what the Mac menu gave up: Settings › About, and the media strip folded
Object.assign(DEMOS, { about: () => { state.mode = 'settings'; state.section = 'About'; render(); }, mediafold: () => { state.mediaHidden = true; render(); } });
if (['about', 'mediafold'].includes(q.get('demo'))) DEMOS[q.get('demo')]();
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
  if (/^(upd|install|movemac|wsetup|wfinishing|whatsnew)/.test(q.get('demo') || '') && DEMOS[q.get('demo')]) DEMOS[q.get('demo')](); }
