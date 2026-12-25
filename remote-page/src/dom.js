'use strict';
// The phone view: a narrow window, or a touch phone held sideways. It is said once, at the top of styles.css; bundle.py puts it here.
const PH_QUERY = '@media (--phone)';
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
  // The button just pressed has the keyboard. Chrome says that it is gone in the middle of the replacing, and with the list half empty then its
  // place is lost: it stands at its top. So the keyboard is taken off before; the button goes, and the keyboard with it, in any case.
  const kb = document.activeElement; if (kb && kb !== el && el.contains(kb) && kb.matches('button')) kb.blur();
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
