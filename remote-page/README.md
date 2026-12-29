# The Remote Control page

SoftPresenter can be run from a phone, a tablet or a laptop. Remote Control serves a web page to
it, and this folder holds that page's source. It is plain JavaScript, HTML and CSS, with no
framework and nothing to install.

You can work on it with Python 3 and a browser. You don't need Rust, a build of SoftPresenter or a
church's computer. This guide is for you and for your AI coding agent; have the agent read
[AGENTS.md](../AGENTS.md) too.

## Four commands

Run them from the repository's root. On Windows, type `py` in place of `python3`.

| To | Command |
|---|---|
| Run the page with sample data, at http://127.0.0.1:4320/ | `python3 remote-page/run.py` |
| Pack it into the files the app serves | `python3 remote-page/bundle.py` |
| See whether the packed files are up to date | `python3 remote-page/bundle.py --check` |
| Run its checks | `python3 remote-page/checks.py --all` |

`run.py` packs the page again each time you load it, so save a file in `src/` and reload. Only your
own computer can open it. A small stand-in plays the app from recorded answers, and it knows only a
few: Next shows the second slide of "Harbour Lights" and then stays there. "Morning Hills" and the
passage in the playlist have slides too, and `bible text` answers for John 3:16 and John 3:16-18,
typed in any of the five languages (`sample/answers.js`). Some addresses to try:

- `/?fixture=es`: the page in Spanish. For German, Russian or Ukrainian, type `UI.set('de')`, `'ru'`
  or `'uk'` in the browser's console.
- `/?away=lost`: the page when it has lost the app.
- `/login.html`: the sign-in page.

`checks.py --all` runs the checks in Chromium and in WebKit, at phone and desktop size, without
opening a window. It needs Playwright: install [Node.js](https://nodejs.org), then run
`npx playwright install chromium webkit` (on Linux, add `--with-deps`). Without `--all` it uses your
own browser and needs nothing installed.

## Seeing it at phone size

Every browser on an iPhone runs on WebKit, the engine of Safari, so look there first. With `run.py`
running, any of these will do:

- **WebKit in a window the size of an iPhone** (Mac, Windows or Linux, with Playwright):
  `npx playwright open --device "iPhone 15" http://127.0.0.1:4320/`. For Chrome on Android, use
  `--device "Pixel 7"`.
- **A picture, which an AI agent can look at:**
  `npx playwright screenshot --device "iPhone 15" http://127.0.0.1:4320/ remote-page/dist/phone.png`
  (git ignores `dist/`).
- **Your browser's own device mode,** in its developer tools.

Try 390 × 844 and 430 × 932 (iPhones), 375 × 667 (a small iPhone), and 360 × 800 and 412 × 915
(Android). Browser bars take some of that height. Then turn the phone on its side: 740 × 360, and
748 × 298 with a browser's bar.

**A field and its keyboard** are only shown to work on a real phone, or in the iPhone Simulator's Safari. A
keyboard moves the page, and none of the ways above does that. Held upright, scroll the list down first, then tap the
field and type: the field and its key must stay in sight. Do the same sideways, where a field may scroll away with
its list: start at the list's top there.

## What is where

| File | What it is |
|---|---|
| `src/index.html` | The page's frame: the top row, the left, middle and right columns, the bar at the foot of the phone |
| `src/styles.css` | Every style. The app serves it as `style.css` |
| `src/dom.js` | ``html`…` `` and `put()`, the one way anything is drawn |
| `src/core.js` | The page's state, menus and sheets, drawing slides, Next and Previous |
| `src/show.js` | The playlist and libraries on the left, the slides in the middle, the media |
| `src/live.js` | The right column: what is on screen, the layers, the tabs (Timers, Messages, Props…), and the phone's bottom bar |
| `src/main.js` | Clicks, typing and keys, most of the phone view, and the start |
| `src/remote.js` | The link to the app, and the stand-in that plays it |
| `src/bible-remote.js` | The Bible at a computer's width, with the app behind it. Finding and Show are the phone's, in `src/main.js`; a verse clicked goes up by `brShow()`, by the app's own Show a slide with (`slide_click`) |
| `src/remote-lang.js`, `src/remote-words.js` | The page in the app's language |
| `src/settings.js`, `src/bible.js`, `src/edit.js`, `src/setup.js`, `src/logos.js`, `src/drag.js`, `src/files.js`, `src/data.js` | The rest of the window. Much of it waits for the app to take changes from a page |
| `src/login.html`, `src/login.js` | The sign-in page |
| `sample/` | The recorded answers, those written by hand (`answers.js`), and the checks. None of it goes into the app |

A control carries its action in `data-a="name:value"`, and `A.name` does it. To find the code
behind a key, look up its `data-a` in the browser's inspector and search for `A.` and that name.

### The phone view

A window 720 pixels wide or less gets the phone view, and so does a phone held sideways, which is
often wider: a touch screen lying down, at most 500 pixels high. When it holds is said once, at the
top of `styles.css` (`@custom-media --phone`), and `bundle.py` puts it in place there and in
`dom.js`, as `PH_QUERY`. Write `@media (--phone)` for a rule of the phone view,
`@media (--phone-side)` for one that holds only sideways, and `matchMedia(PH_QUERY)` in a script.
The body has the classes `ph2`, `ph-three` and, with the app or the sample
behind it, `ph-app`; `data-ph` on the body says which part shows.

| Part | Where |
|---|---|
| The three tabs, Remote, Service and Screen | `PH_TABS` and `phGo()` in `main.js`; drawn in `live.js` (`put('mobilebar', …)`) |
| Prev and Next under them | The same line of `live.js` |
| Remote: what is on screen, and the large Next pad | `phRemoteDraw()` in `main.js` (`.phr-now`, `.phr-next`). What the pad says comes next is `nextPeek()` in `core.js`, which knows nothing while the app runs the show, so there the pad says only "Next" |
| Service: the items, then a song's slides | `renderShowLeft()` and `renderShowCentre()` in `show.js`; the slides as a list or as pictures is `phView()` in `main.js` |
| Screen: Clear All first, what can be cleared, and the parts that open | `phLiveDraw()` and `PH_ROWS` in `main.js` (Clear All is drawn once there, then only switched); each part's own page is in `TAB` in `live.js` |
| The Bible, opened from Service | `phBibleRemoteDraw()` in `main.js`. A look-up is `bible text`, one at a time; only Show sends `bible … --show`, with the mark of the passage read here (`--expect`), so the app never puts up another. What it says of Next is `phBNext()`, from `next` in the app's live part |
| What is left out because the app can't take it from a page yet | `phApp()` and `phAtComputer()` in `main.js`; `.ph-app` in `styles.css` |
| The styles | `styles.css`, in the `@media (--phone)` blocks. Nearly all come after the comment "the phone has four places", and their rules start with `body.ph2`. What only a phone held sideways gets is in the `@media (--phone-side)` blocks at the end. The height of the bar at the foot is `--ph-bar`: count from it for anything that sits on the bar or keeps clear of it |

It is a first draft. A comment that starts with PROPOSED marks something that may still change, and
some of what it describes (four tabs, the Room phone) isn't on the page people get.

## How the page talks to the app

[docs/remote-api.md](../docs/remote-api.md) is the whole of it. The page opens one WebSocket, is sent
the state of the show and then each change, and sends the same commands as the `sp` command line.
`remote.js` does this. A key asks the app; the page then draws what the app says happened, and never
what it expects to happen.

## Rules

1. **Next always moves what the audience sees.** Opening an item in the playlist only lines it up.
   Once one of its slides is on screen, Next moves that item.
2. **Nothing reaches the screens without a deliberate tap.** Loading, scrolling, searching, opening
   an item, turning the phone or connecting again sends nothing that changes the show.
3. **Words from the app go in as text.** Draw with ``html`…` `` and `put()` from `dom.js`, which can't
   turn a song's title into markup. `innerHTML` and its relations are refused when the page is
   packed, and `style="…"` and scripts inside the HTML are refused by the app's policy, which
   `run.py` applies too.
4. **The page's own words are written in English in the code,** and `remote-lang.js` puts them in the
   app's language from `remote-words.js`. That table is generated from the app's translations, so
   don't edit it. A new word shows in English until the maintainer adds it: list every new or changed
   word in your pull request. Give an element that shows a song's words, a title or a name the class
   `rm-content`, so it is never translated.
5. **Keys carry words, not only icons.** The people who use this are volunteers, often for the first
   time.
6. **Nothing needs sideways scrolling,** at any phone width and in any of the five languages. Russian
   and German words are longer than English ones.
7. **The look is the maintainer's to decide.** Show a change to it before it is merged: open your
   pull request as a draft, with screenshots at phone size from before and after, or
   [open an issue](https://github.com/esraell/SoftPresenter/issues/new/choose) with a sketch first.
   Nothing that changes the look is merged until the maintainer has said yes to it there.
8. **Never try a change on a church's running SoftPresenter.** One tap can change what the
   congregation sees. Use `run.py`.

## Sending a change

1. Change the files in `src/`. Never edit `crates/sp-app/src/remote/page/` by hand: the next packing
   would undo it.
2. Look at it at the phone sizes above, in WebKit and Chromium, and in one longer language.
3. For a change in behaviour, add a check to `sample/remotetest.js`.
4. Run `bundle.py`, then `checks.py --all`, and commit `src/` and the packed files together.
5. Send the pull request as [CONTRIBUTING.md](../CONTRIBUTING.md#sending-a-change) says, with a
   screenshot from before and one from after. Open it as a draft if the look still needs a yes.
6. Every commit carries your own sign-off, `git commit -s`, with the same name and email as the
   commit's author; the automatic checks refuse a commit without it. Read what your AI agent wrote,
   then sign it off yourself: the agent never adds it for you.

If the packed files conflict when you bring your branch up to date, settle the conflict in `src/`, run
`bundle.py`, and add what it wrote. The fonts aren't packed. They are kept only in
`crates/sp-app/src/remote/page/fonts/`.
