#!/usr/bin/env python3
"""Runs the Remote Control page on this computer with sample data: no SoftPresenter, nothing on any screen.

    python3 remote-page/run.py                then open http://127.0.0.1:4320/
    python3 remote-page/run.py --port 4400    on another port

Save a file in src/ and load the page again to see the change. Only this computer can open it. Control-C stops it.
"""
import argparse
import http.server
import sys
import time

sys.dont_write_bytecode = True      # no __pycache__ beside the scripts
import bundle      # noqa: E402

PAGES = {'/', '/index.html', '/checks.html', '/login.html'}
# Stands in for the slide pictures the app draws.
PICTURE = (b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 270"><rect width="480" height="270" fill="#20262e"/>'
           b'<text x="240" y="145" fill="#8f8f88" font-family="sans-serif" font-size="22" text-anchor="middle">The app draws this slide</text></svg>')

BUSY = {}      # how often each picture asked for as one that comes late is still refused
ASKED = {}     # how often each picture was asked for
UNDONE = set()      # the slides changed back to what they were


class Handler(http.server.SimpleHTTPRequestHandler):
    # Said here, as Windows may have its own idea of what a .js file is.
    extensions_map = {'.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8',
                      '.woff2': 'font/woff2', '.txt': 'text/plain; charset=utf-8', '': 'application/octet-stream'}

    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=str(bundle.DIST), **kwargs)

    def end_headers(self):
        # The policy the app serves the page under (`finish` in crates/sp-app/src/remote/server.rs), so what it refuses there is refused here.
        self.send_header('Content-Security-Policy', "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; font-src 'self'; "
                         f"connect-src 'self' wss://127.0.0.1:{self.server.server_port}; base-uri 'none'; form-action 'self'; frame-ancestors 'none'; "
                         "require-trusted-types-for 'script'; trusted-types 'none'")
        self.send_header('X-Content-Type-Options', 'nosniff')
        self.send_header('Cache-Control', 'no-store')
        super().end_headers()

    def do_GET(self):
        path = self.path.split('?')[0]
        if path.startswith('/thumb/') and path.endswith('/bu5y.jpg') and BUSY.setdefault(path, 2):      # the app too busy to draw it, the first two times
            BUSY[path] -= 1
            return self.answer(503)
        if path.startswith('/thumb/'):
            ASKED[path] = ASKED.get(path, 0) + 1
            if path.endswith('/0ld.jpg'):      # one of a slide that has another by now
                return self.answer(307, to=path.replace('0ld', '70b16'))
            if path.endswith('/70b16.jpg'):      # one with too much on it to draw
                return self.answer(422)
            if path.endswith('/m0ved.jpg') and path not in UNDONE:      # too busy the first time; by the second the slide has another
                return self.answer(503) if ASKED[path] < 2 else self.answer(307, to=path.replace('m0ved', '0ther'))
            if path.endswith('/0ther.jpg'):      # that one: a narrow picture
                return self.answer(200, PICTURE.replace(b'<svg ', b'<svg width="96" height="54" '), 'image/svg+xml')
            if path.endswith('/und0.jpg'):      # the slide is changed back
                UNDONE.add(path.replace('und0', 'm0ved'))
            if path.endswith('/57a11.jpg'):      # one the app never answers
                time.sleep(4)
                return self.answer(503)
            if path.endswith('/asked.jpg'):      # how often its neighbour was asked for
                return self.answer(200, str(ASKED.get(path.replace('asked', '70b16'), 0)).encode())
            return self.answer(200, PICTURE, 'image/svg+xml')
        if path == '/favicon.ico':
            return self.answer(204)
        if path in PAGES:
            bundle.write_sample()      # packed again at every load, from what src/ holds now
        super().do_GET()

    def answer(self, code, body=b'', kind='text/plain', to=None):
        self.send_response(code)
        if to:
            self.send_header('Location', to)
        self.send_header('Content-Type', kind)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_request(self, *args):      # only what goes wrong is worth a line
        pass


def server(port, handler=Handler):
    s = http.server.ThreadingHTTPServer(('127.0.0.1', port), handler)
    s.daemon_threads = True
    return s


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument('--port', type=int, default=4320)
    port = ask.parse_args().port
    bundle.write_sample()
    try:
        s = server(port)
    except OSError as e:
        sys.exit(f"Port {port} can't be used ({e.strerror}). Try another: python3 remote-page/run.py --port {port + 1}")
    print(f'The page, with sample data: http://127.0.0.1:{port}/\nControl-C stops it.', flush=True)
    try:
        s.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == '__main__':
    main()
