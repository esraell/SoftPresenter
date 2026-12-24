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
    { id: newId('msg'), name: 'Starting soon', text: 'Service begins in {Timer: Service starts}', leaves: 0, look: 'Lower third' },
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
// The books' names and keypad keys in the app's other languages, in the order of BOOKS: the app's own (BOOKS in crates/sp-bible/src/books.rs and
// `book_key` in crates/sp-app/src/bible_page.rs), each a name the app reads back as the same book. A test holds the two together
// (`the_remote_page_names_the_books_as_this_page_does`, bible_page.rs).
const BOOK_WORDS = {
  ru: { names: ['Бытие', 'Исход', 'Левит', 'Числа', 'Второзаконие', 'Иисус Навин', 'Судьи', 'Руфь', '1 Царств', '2 Царств', '3 Царств', '4 Царств', '1 Паралипоменон', '2 Паралипоменон', 'Ездра', 'Неемия', 'Есфирь', 'Иов', 'Псалтирь', 'Притчи', 'Екклесиаст', 'Песня Песней', 'Исаия', 'Иеремия', 'Плач Иеремии', 'Иезекииль', 'Даниил', 'Осия', 'Иоиль', 'Амос', 'Авдий', 'Иона', 'Михей', 'Наум', 'Аввакум', 'Софония', 'Аггей', 'Захария', 'Малахия', 'От Матфея', 'От Марка', 'От Луки', 'От Иоанна', 'Деяния', 'К Римлянам', '1 Коринфянам', '2 Коринфянам', 'Галатам', 'Ефесянам', 'Филиппийцам', 'Колоссянам', '1 Фессалоникийцам', '2 Фессалоникийцам', '1 Тимофею', '2 Тимофею', 'Титу', 'Филимону', 'Евреям', 'Иакова', '1 Петра', '2 Петра', '1 Иоанна', '2 Иоанна', '3 Иоанна', 'Иуды', 'Откровение'],
    keys: ['Быт', 'Исх', 'Лев', 'Чис', 'Втор', 'Нав', 'Суд', 'Руф', '1Цар', '2Цар', '3Цар', '4Цар', '1Пар', '2Пар', 'Езд', 'Неем', 'Есф', 'Иов', 'Пс', 'Прит', 'Еккл', 'Песн', 'Ис', 'Иер', 'Плач', 'Иез', 'Дан', 'Ос', 'Иоил', 'Ам', 'Авд', 'Ион', 'Мих', 'Наум', 'Авв', 'Соф', 'Агг', 'Зах', 'Мал', 'Мф', 'Мк', 'Лк', 'Ин', 'Деян', 'Рим', '1Кор', '2Кор', 'Гал', 'Еф', 'Флп', 'Кол', '1Фес', '2Фес', '1Тим', '2Тим', 'Тит', 'Флм', 'Евр', 'Иак', '1Пет', '2Пет', '1Ин', '2Ин', '3Ин', 'Иуд', 'Откр'] },
  uk: { names: ['Буття', 'Вихід', 'Левит', 'Числа', 'Повторення Закону', 'Ісуса Навина', 'Суддів', 'Рут', '1 Самуїлова', '2 Самуїлова', '1 Царів', '2 Царів', '1 Хронік', '2 Хронік', 'Ездри', 'Неемії', 'Естер', 'Йова', 'Псалом', 'Приповісті', 'Екклезіяст', 'Пісня над піснями', 'Ісаї', 'Єремії', 'Плач Єремії', 'Єзекіїля', 'Даниїла', 'Осії', 'Йоіла', 'Амоса', 'Овдія', 'Йони', 'Михея', 'Наума', 'Авакума', 'Софонії', 'Огія', 'Захарія', 'Малахії', 'Від Матвія', 'Від Марка', 'Від Луки', 'Від Івана', 'Дії', 'До римлян', '1 до коринтян', '2 до коринтян', 'До галатів', 'До ефесян', 'До филип’ян', 'До колосян', '1 до солунян', '2 до солунян', '1 до Тимофія', '2 до Тимофія', 'До Тита', 'До Филимона', 'До євреїв', 'Якова', '1 Петра', '2 Петра', '1 Івана', '2 Івана', '3 Івана', 'Юди', 'Об’явлення'],
    keys: ['Бут', 'Вих', 'Лев', 'Чис', 'Повт', 'Нав', 'Суд', 'Рут', '1Сам', '2Сам', '1Цар', '2Цар', '1Хр', '2Хр', 'Езд', 'Неем', 'Ест', 'Йов', 'Пс', 'Пр', 'Екл', 'Пісн', 'Іс', 'Єр', 'Плач', 'Єз', 'Дан', 'Ос', 'Йоіл', 'Ам', 'Овд', 'Йона', 'Мих', 'Наум', 'Ав', 'Соф', 'Ог', 'Зах', 'Мал', 'Мт', 'Мр', 'Лк', 'Ів', 'Дії', 'Рим', '1Кор', '2Кор', 'Гал', 'Еф', 'Фил', 'Кол', '1Сол', '2Сол', '1Тим', '2Тим', 'Тит', 'Фили', 'Євр', 'Як', '1Пет', '2Пет', '1Ів', '2Ів', '3Ів', 'Юд', 'Об'] },
  de: { names: ['1. Mose', '2. Mose', '3. Mose', '4. Mose', '5. Mose', 'Josua', 'Richter', 'Rut', '1. Samuel', '2. Samuel', '1. Könige', '2. Könige', '1. Chronik', '2. Chronik', 'Esra', 'Nehemia', 'Ester', 'Hiob', 'Psalmen', 'Sprüche', 'Prediger', 'Hoheslied', 'Jesaja', 'Jeremia', 'Klagelieder', 'Hesekiel', 'Daniel', 'Hosea', 'Joel', 'Amos', 'Obadja', 'Jona', 'Micha', 'Nahum', 'Habakuk', 'Zefanja', 'Haggai', 'Sacharja', 'Maleachi', 'Matthäus', 'Markus', 'Lukas', 'Johannes', 'Apostelgeschichte', 'Römer', '1. Korinther', '2. Korinther', 'Galater', 'Epheser', 'Philipper', 'Kolosser', '1. Thessalonicher', '2. Thessalonicher', '1. Timotheus', '2. Timotheus', 'Titus', 'Philemon', 'Hebräer', 'Jakobus', '1. Petrus', '2. Petrus', '1. Johannes', '2. Johannes', '3. Johannes', 'Judas', 'Offenbarung'],
    keys: ['1Mo', '2Mo', '3Mo', '4Mo', '5Mo', 'Jos', 'Ri', 'Rut', '1Sam', '2Sam', '1Kön', '2Kön', '1Chr', '2Chr', 'Esr', 'Neh', 'Est', 'Hi', 'Ps', 'Spr', 'Pred', 'Hld', 'Jes', 'Jer', 'Klgl', 'Hes', 'Dan', 'Hos', 'Joel', 'Am', 'Ob', 'Jon', 'Mi', 'Nah', 'Hab', 'Zef', 'Hag', 'Sach', 'Mal', 'Mt', 'Mk', 'Lk', 'Joh', 'Apg', 'Röm', '1Kor', '2Kor', 'Gal', 'Eph', 'Phil', 'Kol', '1Th', '2Th', '1Tim', '2Tim', 'Tit', 'Phlm', 'Hebr', 'Jak', '1Pet', '2Pet', '1Joh', '2Joh', '3Joh', 'Jud', 'Offb'] },
  es: { names: ['Génesis', 'Éxodo', 'Levítico', 'Números', 'Deuteronomio', 'Josué', 'Jueces', 'Rut', '1 Samuel', '2 Samuel', '1 Reyes', '2 Reyes', '1 Crónicas', '2 Crónicas', 'Esdras', 'Nehemías', 'Ester', 'Job', 'Salmos', 'Proverbios', 'Eclesiastés', 'Cantares', 'Isaías', 'Jeremías', 'Lamentaciones', 'Ezequiel', 'Daniel', 'Oseas', 'Joel', 'Amós', 'Abdías', 'Jonás', 'Miqueas', 'Nahúm', 'Habacuc', 'Sofonías', 'Hageo', 'Zacarías', 'Malaquías', 'Mateo', 'Marcos', 'Lucas', 'Juan', 'Hechos', 'Romanos', '1 Corintios', '2 Corintios', 'Gálatas', 'Efesios', 'Filipenses', 'Colosenses', '1 Tesalonicenses', '2 Tesalonicenses', '1 Timoteo', '2 Timoteo', 'Tito', 'Filemón', 'Hebreos', 'Santiago', '1 Pedro', '2 Pedro', '1 Juan', '2 Juan', '3 Juan', 'Judas', 'Apocalipsis'],
    keys: ['Gn', 'Éx', 'Lv', 'Nm', 'Dt', 'Jos', 'Jue', 'Rt', '1Sam', '2Sam', '1Re', '2Re', '1Cr', '2Cr', 'Esd', 'Neh', 'Est', 'Jb', 'Sal', 'Pr', 'Ecl', 'Cnt', 'Is', 'Jer', 'Lm', 'Eze', 'Dn', 'Os', 'Jl', 'Am', 'Abd', 'Jon', 'Mi', 'Nah', 'Hab', 'Sof', 'Hag', 'Zac', 'Mal', 'Mt', 'Mr', 'Lc', 'Jn', 'Hch', 'Ro', '1Co', '2Co', 'Gál', 'Ef', 'Fil', 'Col', '1Ts', '2Ts', '1Ti', '2Ti', 'Tit', 'Flm', 'Heb', 'Stg', '1Pe', '2Pe', '1Jn', '2Jn', '3Jn', 'Jud', 'Apoc'] } };
const RU_FULL = BOOK_WORDS.ru.names, RU_SHORT = BOOK_WORDS.ru.keys;
BOOKS.forEach((b, n) => { if (!BOOK_NAMES_RU[b.name]) BOOK_NAMES_RU[b.name] = RU_FULL[n]; });
const BIBLE_SAMPLE = 'Genesis 1, Psalm 23, John 1, John 3 and Romans 8';
const BIBLES_TO_DOWNLOAD = [['English', ['American Standard Version', "Young's Literal Translation", 'Geneva Bible', 'Darby Bible']], ['Deutsch', ['Luther 1912', 'Elberfelder 1905']], ['Français', ['Louis Segond', 'Darby (français)']],
  ['Español', ['Reina-Valera 1909', 'Versión Biblia Libre']], ['Português', ['Bíblia Livre']], ['Українська', ['Огієнка', 'Куліша']], ['Ἑλληνική', ['Robinson-Pierpont', 'SBL Greek New Testament']], ['עברית', ['Westminster Leningrad Codex']]];
