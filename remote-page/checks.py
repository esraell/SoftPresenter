#!/usr/bin/env python3
"""Runs the Remote Control page's checks (sample/remotetest.js) on the sample data and prints the result.

    python3 remote-page/checks.py          in your own browser: nothing to install. Leave the tab in front until it is done
    python3 remote-page/checks.py --all    phone and desktop size in Chromium and WebKit (the engine of every browser on an iPhone),
                                           with no window. It needs Playwright, see remote-page/README.md

Ends with an error if a check is wrong.
"""
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import webbrowser
from pathlib import Path

sys.dont_write_bytecode = True      # no __pycache__ beside the scripts
import bundle      # noqa: E402
import run      # noqa: E402

RUNS = [('WebKit, iPhone, 390x844', ['--device', 'iPhone 15', '--viewport-size', '390,844']),
        ('Chromium, Android, 390x844', ['--device', 'Pixel 7', '--viewport-size', '390,844']),
        ('WebKit, desktop, 1280x800', ['--browser', 'webkit', '--viewport-size', '1280,800']),
        ('Chromium, desktop, 1280x800', ['--browser', 'chromium', '--viewport-size', '1280,800'])]
# One thing the policy refuses today: the arrow of a list in a sheet, at phone width (`#sheet select` in styles.css), is a data:
# picture, so the list shows without it. When that is put right, take this line out.
KNOWN = 'img-src: data @ app.js'
INSTALL = 'Install Node.js (https://nodejs.org), then run: npx playwright install chromium webkit'
results = queue.Queue()


class Handler(run.Handler):
    def do_POST(self):      # the page's checks send their result here when they are done
        if self.path != '/checked':
            return self.answer(404)
        results.put(self.rfile.read(int(self.headers.get('Content-Length') or 0)).decode('utf-8'))
        self.answer(204)


def result(name, wait):
    """Prints one run's result, and says whether every check was right."""
    try:
        text = results.get(timeout=wait)
    except queue.Empty:
        print(f'{name}: no result. Open the page with run.py and read the browser\'s console: a script may have stopped')
        return False
    found = re.match(r'REMOTETEST checks=(\d+) fails=(\d+) errors=(\d+) refused=(\d+) ?(.*)', text, re.S)
    if not found:
        print(f'{name}: {ascii(text)}')
        return False
    checks, fails, errors, refused = map(int, found.groups()[:4])
    lines = [line for line in found.group(5).split(' | ') if line]
    refused -= sum(line.startswith(KNOWN) for line in lines)
    print(f'{name}: {checks} checks, {fails} wrong, {errors} script errors, {refused} refused by the policy')
    for line in lines:
        print('  ' + line + (' (known, see KNOWN in checks.py)' if line.startswith(KNOWN) else ''))
    return checks > 0 and not (fails or errors or refused)


def main():
    if sys.argv[1:] not in ([], ['--all']):
        sys.exit(__doc__)
    if hasattr(sys.stdout, 'reconfigure'):
        sys.stdout.reconfigure(errors='replace')      # an older Windows terminal can't show every letter
    bundle.write_sample()
    s = run.server(0, Handler)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    page = f'http://127.0.0.1:{s.server_port}/checks.html'
    if not sys.argv[1:]:
        print(f'Opening {page}', flush=True)
        webbrowser.open(page)
        sys.exit(0 if result('Your browser', 120) else 1)
    npx = shutil.which('npx')
    if not npx:
        sys.exit(INSTALL)
    good = True
    with tempfile.TemporaryDirectory() as folder:
        for name, how in RUNS:
            # `playwright screenshot` is the whole of what is needed: it opens the page with no window, waits for the result, and closes.
            done = subprocess.run([npx, '--yes', 'playwright', 'screenshot', *how, '--timeout', '120000', '--wait-for-selector', '#remotetest', page,
                                   str(Path(folder) / 'page.png')], capture_output=True, text=True, encoding='utf-8', errors='replace')
            if done.returncode:
                said = (done.stderr or done.stdout).strip()
                print(f'{name}: the browser gave no result\n{said}')
                if 'install' in said:
                    print(INSTALL)
                good = False
            else:
                good = result(name, 10) and good
    sys.exit(0 if good else 1)


if __name__ == '__main__':
    main()
