#!/usr/bin/env python3
"""Packs the Remote Control page: the files in src/ become the ones SoftPresenter serves.

    python3 remote-page/bundle.py            writes crates/sp-app/src/remote/page/ (and dist/, a copy with sample data)
    python3 remote-page/bundle.py --check    writes nothing, and fails if the served page isn't what src/ packs to

It needs Python 3 and nothing else. It refuses to write a page that could turn a string into markup, run a string
as code, or carry a local path. The fonts aren't packed: they are kept once, in the served page's own folder.
"""
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SRC = HERE / 'src'
SAMPLE = HERE / 'sample'
DIST = HERE / 'dist'      # the copy with sample data, for run.py and checks.py; git ignores it
PAGE = HERE.parent / 'crates' / 'sp-app' / 'src' / 'remote' / 'page'

# app.js is these, one after another. The order matters: a script uses what those before it made.
SCRIPTS = ['dom.js', 'data.js', 'core.js', 'show.js', 'live.js', 'bible.js', 'edit.js', 'logos.js', 'settings.js', 'setup.js', 'drag.js', 'files.js',
           'remote-words.js', 'remote-lang.js', 'remote.js', 'bible-remote.js', 'main.js', 'phone.js', 'phone-service.js', 'phone-more.js']
# What two parts of the page still wait for, empty until the app sends it. Both go in after data.js.
BIBLE = """
/* ═════════ the Bible, until step 2 ═════════ */
const BIBLE_DATA = { bibles: { kjv: { name: 'King James Version', short: 'KJV', lang: 'en' }, syn: { name: 'Russian Synodal', short: 'RST', lang: 'ru' } }, text: { kjv: {}, syn: {} } };      // the Bible page waits for step 2 of the API
"""
CATALOG = """
/* ═════════ the song catalog, until the app serves it ═════════ */
const CATALOG = { name: 'Worship Leader App', site: 'worshipleaderapp.com', langs: {}, songs: [] };      // the catalog comes with a later step of the API
"""
HEAD = """'use strict';
// SoftPresenter Remote Control: the page, packed by bundle.py from the design prototype. Every word from the app goes in as text (dom.js).
"""
NEVER = [(r'\binnerHTML\b|\bouterHTML\s*=|insertAdjacentHTML|document\.write|DOMParser|createContextualFragment|srcdoc\s*=|setHTMLUnsafe|parseHTMLUnsafe', 'turns a string into markup'),
         (r'\beval\s*\(|\bFunction\s*\(|setTimeout\s*\(\s*[\'"`]|setInterval\s*\(\s*[\'"`]', 'runs a string as code'),
         (r'/Users/(?!you/)|/home/[a-z]|C:\\\\Users', 'carries a local path')]      # /Users/you/ is an example in the page's help


def read(path):
    """A file's text, with LF line endings whatever the editor saved."""
    return path.read_bytes().decode('utf-8').replace('\r\n', '\n')


def custom_media():
    """The names styles.css gives its media queries (@custom-media, at its top), each with the queries it stands for."""
    names = {}
    for name, said in re.findall(r'^@custom-media (--[\w-]+) ([^;]+);$', read(SRC / 'styles.css'), re.M):
        names[name] = queries(said, names)
    return names


def queries(said, names):
    """The queries a list of them comes to, with every name in it replaced by what it stands for."""
    out = []
    for query in said.split(','):
        name = re.search(r'\((--[\w-]+)\)', query)
        out += [query.replace(name[0], one).strip() for one in names[name[1]]] if name else [query.strip()]
    return out


def style_css():
    names = custom_media()
    text = re.sub(r'^@custom-media [^;]+;\n', '', read(SRC / 'styles.css'), flags=re.M)
    return re.sub(r'(?<=@media )[^{]*\(--[^{]*(?= \{)', lambda m: ', '.join(queries(m[0], names)), text)


def app_js(sample):
    names = custom_media()
    text = HEAD + ("window.SP_REMOTE = 'fixture';\n" if sample else 'window.SP_REMOTE = true;\n')
    for name in SCRIPTS:
        text += f'\n/* ═════════ {name} ═════════ */\n' + read(SRC / name)
        if name == 'data.js':
            text += BIBLE + CATALOG
    text = re.sub(r"'@media \((--[\w-]+)\)'", lambda m: "'" + ', '.join(names[m[1]]) + "'", text)
    if sample:
        text += '\n' + read(SAMPLE / 'remote-fixture.js') + '\n' + read(SAMPLE / 'answers.js')
    return text


def login_js():
    """The sign-in page's script, with the words and languages. The app writes its language just after "use strict"."""
    mark = '"use strict";\n'
    head, rest = read(SRC / 'login.js').split(mark, 1)
    return head + mark + read(SRC / 'remote-words.js') + read(SRC / 'remote-lang.js') + rest


def pack(sample=False):
    """The page's files, by name. `sample` is the copy that plays sample data in place of the app."""
    files = {'index.html': read(SRC / 'index.html'), 'app.js': app_js(sample), 'style.css': style_css(),
             'login.html': read(SRC / 'login.html'), 'login.js': login_js()}
    if sample:      # errors.js first, so an error while app.js starts is counted too; and the page once more, with its checks
        files['index.html'] = files['index.html'].replace('<script src="app.js">', '<script src="errors.js"></script>\n<script src="app.js">')
        files['checks.html'] = files['index.html'].replace('</body>', '<script src="overlay.js"></script>\n<script src="remotetest.js"></script>\n</body>')
        files['overlay.js'] = read(PAGE.parent / 'overlay' / 'overlay.js')      # the overlays' script too: the checks try its rules
        files['errors.js'] = read(SAMPLE / 'errors.js')
        files['remotetest.js'] = read(SAMPLE / 'remotetest.js')
    return files


def refused(files):
    """Every place that breaks a rule in NEVER."""
    bad = []
    for name, text in files.items():
        for pattern, why in NEVER:
            for m in re.finditer(pattern, text):
                bad.append(f'{name}, line {text.count(chr(10), 0, m.start()) + 1}: {why}: {ascii(text[max(0, m.start() - 40):m.end() + 40])}')
    return bad


def write(folder, files):
    """Writes the files that differ, as they are (never with Windows line endings), and says which."""
    folder.mkdir(parents=True, exist_ok=True)
    changed = []
    for name, text in files.items():
        data, path = text if isinstance(text, bytes) else text.encode('utf-8'), folder / name
        if not path.exists() or path.read_bytes() != data:
            path.write_bytes(data)
            changed.append(name)
    return changed


def write_sample():
    write(DIST, pack(sample=True))
    write(DIST / 'fonts', {f.name: f.read_bytes() for f in (PAGE / 'fonts').iterdir()})


def differs(files):
    """The served files that aren't what src/ packs to, each with the first line that differs."""
    out = []
    for name, text in files.items():
        path = PAGE / name
        served = path.read_bytes() if path.exists() else b''
        want = text.encode('utf-8')
        if served != want:
            a, b = served.split(b'\n'), want.split(b'\n')
            line = next((n for n, (x, y) in enumerate(zip(a, b), 1) if x != y), min(len(a), len(b)))
            out.append(f'{name} (from line {line})')
    return out


def main():
    if sys.argv[1:] not in ([], ['--check']):
        sys.exit(__doc__)
    files = pack()
    bad = refused(files)
    if bad:
        sys.exit('Not packed. The page would break these rules (remote-page/README.md, "Rules"):\n  ' + '\n  '.join(bad))
    if sys.argv[1:] == ['--check']:
        wrong = differs(files)
        if wrong:
            sys.exit("The page SoftPresenter serves (crates/sp-app/src/remote/page/) isn't what remote-page/src/ packs to:\n  "
                     + '\n  '.join(wrong) + '\nMake the change in remote-page/src/, never in the packed files, then run: python3 remote-page/bundle.py')
        return print('The served page is what remote-page/src/ packs to.')
    changed = write(PAGE, files)
    write_sample()
    print('Packed into crates/sp-app/src/remote/page/: ' + (', '.join(changed) if changed else 'nothing had changed') + '.')


if __name__ == '__main__':
    main()
