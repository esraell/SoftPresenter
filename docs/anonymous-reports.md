# The anonymous report (version 1)

What SoftPresenter sends to `POST /v1/public/report` when anonymous reports are on: every
field, and the rules the app and the server both keep. [PRIVACY.md](../PRIVACY.md) says the same
in plain words, and Settings › About › See what's sent shows the next regular report as it
stands now (a crash report, or one already waiting, isn't shown there).

This page is the format's description, and the one that is edited. The app builds a report only
from the closed types in `crates/sp-app/src/reports/format.rs`, and checks it with
`crates/sp-app/src/reports/check.rs` before it is kept for sending; the server makes the same
check again. `crates/sp-app/src/testdata/anonymous-report-fixtures.json` holds reports that must
be taken and reports that must be refused: the app's tests and the server's both read that
file, so the two can't drift apart.

## The rules the format follows

- **Closed.** A field that is not listed below, at any level, refuses the whole report (400).
  Adding a field means changing the server first.
- **No words.** Views, tools, events and what is on screen are *codes*: names the program made
  up (`^[a-z][a-z0-9_]{0,31}$`), such as `service`, `tool_bible`, `slow_pass`, `video_1080p30`.
  A code can't hold a title in another script, a path, an address or a sentence.
- **Three places hold text**: a crash's message and backtrace, and the problem lines. They may
  hold only plain ASCII (so nothing in Russian, Ukrainian or Spanish, which is what a song's
  title or a file's name would be in), and the server refuses the report if it finds in them a
  home or disk folder (`/Users/…`, `/home/…`, `C:\…`, `\\server\…`), an e-mail address, an
  IPv4 or MAC address, a link, or (message and problem lines only, because a backtrace is
  full of `::` and long names) an IPv6 address or a long run of mixed letters and digits that
  could be a key. Names in plain English letters and host names without a link pass this
  check: only the app, which knows what a line is about, can leave those out. The app must already have removed all of these, and must *drop*
  a log line that could hold a name rather than clean it; the server's check is the second
  one, for the app's mistakes.
- **Small.** 12 KB as sent (gzip), 64 KB uncompressed. The lists have limits (below); when the
  app has more than fits (a full report of unlike rows is about 10 KB as sent), it leaves the
  oldest out until the gzip fits and says how many in `dropped`.

## What the app must do (the server can't check these)

- Reports are **on unless the person turns them off**, but **nothing is sent, and nothing is
  queued for sending, until the person has seen** the setup's last step, Ready, whose Reports line says so (or, in an
  install updated from an earlier build, the one-time notice with its Turn off key). A first
  start that quits before then sends nothing.
- On a computer whose **region** (not its language) is in the European Union, the rest of the
  European Economic Area (Iceland, Liechtenstein, Norway) or the United Kingdom, reports are
  **off unless the person turns them on**: the Reports line of the setup's Ready step shows the
  switch Off with a line inviting them to turn it on, and there is no one-time notice (nothing is on). The region is
  asked of the system (`crates/sp-app/src/reports/region.rs`: a Mac's `AppleLocale`, Windows'
  `GetUserDefaultGeoName`, elsewhere the territory of `LC_ALL`, `LC_MESSAGES` or `LANG`), is
  never sent and is not kept; a region that can't be read counts as one where reports start
  on. A choice the person has made is kept and always wins over either starting point.
- Turning reports off stops sending at once and deletes the queue. A report on its way is given
  up unless it has already been handed to the system, and is never tried again. The choice is saved at once and not
  after what is being sent; a quit waits for that save, two seconds at the most. A save that fails
  is tried again every five seconds and as the app quits, and the person is told. On a disk with
  no room, off is written over the old choice. On one that can't be written to at all, the old setting is
  back at the next start.
- A choice that is on disk and **can't be read, or was only half written, counts as off**, in every
  region, until the person turns reports on, and what waited is deleted.
- A new anonymous id deletes the queue and what was gathered, and starts a new `session` and a new
  count (`uptime_s`, `up_s` and `t` start from 0 again). Nothing is sent, and the new id isn't saved,
  until that is deleted; if the app ends before then, the old id and its own reports are back at the
  next start (the person is told that the change isn't saved).
  The rest of a report still describes the same computer. Turning reports off and on again does
  the same, with the id kept.
- A test copy never sends: one run with `SOFTPRESENTER_QUIET`, with a data folder of its own
  (`SOFTPRESENTER_DATA`), or only to save a picture. (The testing switch in
  [AGENTS.md](../AGENTS.md) sends a test copy's reports to a server on the same computer.)
- When: one report every fifteen minutes, one as the app quits (waited for for two seconds at
  the most), one as a start fails (waited for for three seconds at the most before the program ends, or sent by the next start) and one for a crash (once the app has ended, by the watcher below, or at the next start if it could not go), none sooner than a
  minute after the person was told (in a later run, a crash or a report that waits and the report at quit
  go at once). A freeze (a thread busy for over three seconds) brings the next report forward,
  to no sooner than five minutes after the last one, and not while reports already wait for the
  network. With no network they wait on disk, 256 KB at the
  most, the oldest going first. A crash is first written down as it is (`crash-<time>.json`, readable only by
  the person's own account on a Mac and Linux), and its report is made, and cleaned, by the reporter.
- **What the computer is** (the system's version, the processor's name, the memory) is asked once in a
  run, on a thread of its own when the first report needs it, as the answer takes seconds on Windows.
  At quit a report is written to the queue first and waits at most one of the two seconds for the
  answer. Without it, that report waits for the next start, which adds those three (`os.version`,
  `cpu.model`, `ram_gb`; they are of the computer as it is then) and sends it; if that start ends too before the answer, it goes without them.
- **A run that ends without quitting.** While reports are on and the person has been told, the
  next report is also kept on disk as it stands, written again once a minute and within fifteen
  seconds of a freeze (at once for the first), with the number the system gave the program (never
  sent) and a few empty files that say how the run
  stands: still starting, frozen now, a panic in the last minute, quit. The app deletes them as
  it quits; a kept report that the quit left no time to queue stays, and the next start sends it
  with no such event. A start that finds them takes them away and sends that report, with one more event
  that says how the run ended (`ended_…`, below), at once; for a run that had kept no report yet
  it sends one with only that event, the app's version, the system's name and architecture and
  the number of cores, and what the computer is once it has answered. Each end is in one report at the most. A run that ended so while reports were
  off, or before the person was told, left nothing and is never told of. Turning reports off, or
  asking for a new `install_id`, deletes all of it. (`crates/sp-app/src/reports/this_run.rs`
  lists the files.)
- **A crash that ends the app** is sent within seconds of the end by a watcher
  (`crates/sp-app/src/reports/watcher.rs`): the app's own program, started beside it in a mode that
  opens nothing, once the reporter may send. The two are joined by a pipe. After a quit, or as reports
  are turned off, the app says so on it and the watcher ends having done nothing (the quit waits for that
  six tenths of a second at the most). When it closes
  without a word, the watcher reads the settings again and, only if reports are still on and the person
  was told, sends the crash records that wait, each as the crash report below, and ends (fourteen
  seconds after the app at the very most). It sends nothing else: how the run ended, and what it had gathered,
  are the next start's to send. What it says of the computer is what the run's kept report says; a run
  too short to have kept one gives no graphics or displays.
- **A crash no panic notes** (in a graphics driver or a system library, an abort, a stack that ran out)
  is never read inside the crashing process: there is no signal handler and no exception filter. The
  watcher reads what the system itself wrote down (`crates/sp-app/src/reports/watcher/native.rs`). On
  Windows, the code the process ended with, and the module and offset of the Application log's
  "Application Error" record for it. On a Mac, the exception, the signal and the first twelve steps of
  the crashed thread from the system's crash file for it (before macOS 12, the exception and signal
  only). On Linux nothing says. A module is named only when it is the program (always `softpresenter`)
  or in the folders of the system's own libraries and drivers (`/System/Library` and its like, `/usr/lib`,
  `/Library/Apple`; `System32`, `SysWOW64` and `WinSxS` in the Windows folder); any other
  is `other`. The crash file itself, a memory dump, a path or a symbol's name is never sent. An end the
  system wrote nothing of (a Force Quit, a shut-down) is not a crash, and sends nothing.
- A problem line is sent only from the areas of the log that are about the computer and the
  drawing (`gpu`, `output`, `window`, `video`), and
  only if it holds no quotation, no file name, no path, nothing the log's cleaner would
  change and nothing outside plain ASCII. A line that fails is dropped whole, never cleaned.
  A crash's message goes by the same rule.
- `install_id` is random (not made from anything about the computer), kept beside the log
  (this computer's own place, not the library, which may be copied or synced to another), and replaced with a new random one when the person asks.
- A crash's `location` and the paths in its backtrace are the *build* computer's. They are
  cut down to the part inside the program's source (`crates/sp-app/src/deck.rs:412:17`,
  `wgpu-27.0.1/src/api/device.rs`), with `/` between the parts on every system, so no
  builder's home folder is sent either. Rust's own library keeps its usual
  `/rustc/<commit>/library/…`, which is the same in everyone's build. A `location` in any
  other shape refuses the whole crash report.
- Hardware names keep to the characters below; any other character is replaced with a space.

## Sending

    POST /v1/public/report
    Content-Type: application/json
    Content-Encoding: gzip

No key and no other header. Answers: `201 {"id":"…"}` taken; `200 {"repeat":true}`
taken before, and kept once; `400` not a valid report (drop
it); `413` too large (drop it); `429` too many, try again in a minute or later; `503` the
store is full for today (`Retry-After` says when; keep it or drop it); anything else, try
again later. The error text never repeats what was sent.

A report leaves the disk only once an answer has come. When the app ends, or the network goes,
between the server taking a report and that answer, the same report is sent again. The server
knows it by what is in it, all but the three the next start may add (`os.version`, `cpu`,
`ram_gb`), and keeps the first. It looks among the 100 newest reports of that install. Two crashes alike in everything, or two runs that ended before
they had kept a report, whose reports are made in the same second count as one.

## The fields

Required: `v`, `kind`, `install_id`, `sent_at`, `app` (with `version` and `channel`), `os`
(with `name`). Everything else may be left out.

| Field | What it is | Limits |
|---|---|---|
| `v` | the format's version | `1` |
| `kind` | `report` (how it has been running) or `crash` | |
| `install_id` | a random number the app made up; says which reports came from the same install, not whose it is; the person can reset it | 32 lowercase hex |
| `session` | another random number, new each time the app starts | 32 lowercase hex |
| `sent_at` | when the report was made, unix seconds | whole number |
| `app.version` | the app's version, as Settings › About shows it (a pre-release's too, such as `1.0.1-dev.3`) | 40, letters digits `. + -` |
| `app.commit` | the commit it was built from, which the packages' scripts find (`scripts/source-commit.sh`) | 7 to 40 hex, or `unknown` |
| `app.channel` | `release` or `dev` | |
| `os.name` | `macos`, `windows` or `linux` | |
| `os.version` | the system's version, as it names itself (`15.1`, `Windows 11 Pro (build 26100)`) | 80, hardware characters |
| `os.arch` | `x86_64`, `aarch64` | 16 |
| `cpu.model`, `cpu.cores` | the processor's name as its maker wrote it, and how many cores | 80, hardware characters; up to 4096 |
| `ram_gb` | memory, in whole gigabytes | up to 65536 |
| `gpu.name`, `gpu.driver` | the graphics card's and its driver's name | 80 each, hardware characters |
| `gpu.backend` | `metal`, `vulkan`, `dx12`, `gl`, `other` | |
| `gpu.type` | `integrated`, `discrete`, `virtual`, `cpu`, `other` | |
| `displays[]` | each display's `w`, `h` (pixels), `scale`, `hz`, `main`; never its name | 16 displays |
| `outputs` | counts: `audience`, `stage` screens set up, how many are `on`, and how many send to a `display`, a `window`, `ndi`, `decklink` | each up to 64 |
| `integrations` | whether `ndi`, `decklink`, `ffmpeg` are there | true or false |
| `language` | the app's language (`en`, `ru`, `uk`, `es`, `de`) | like `en` or `pt-BR` |
| `uptime_s` | seconds since the app started | |
| `minutes[]` | a row for each minute of running, below | 30 rows |
| `events[]` | things that happened, below | 200 |
| `features` | how many times each view or tool was used: `{"tool_bible": 7}` | 100 entries, names are codes |
| `problems[]` | lines from the app's log that report a problem, cleaned | 20 lines of 300, ASCII, tripwires |
| `crash` | only with kind `crash`, below | |
| `drawing` | how the windows are drawn, below; not sent before the graphics are chosen, or with a crash | |
| `dropped` | how many `minutes`, `events`, `problems` were left out to fit | |

Hardware characters: letters, digits, space and `. _ ( ) @ / + , : # -`.

A minute row (`at` and `ticks` required):

| Field | What it is |
|---|---|
| `at`, `up_s` | when the minute ended (unix seconds), and seconds since the app started |
| `ticks` | how many five-second readings it holds (1 to 60) |
| `cpu.app`, `cpu.video`, `cpu.system` | processor use in percent, each `[average, highest]` |
| `mem_mb.app`, `mem_mb.video` | memory in megabytes, each `[average, highest]`; `mem_mb.free_least` the least free memory seen, or null |
| `ui` | the operator's window: `view` (a code), `frames` drawn, how long a frame took in ms (`p50`, `p95`, `max`), how many took `over50` and `over100` ms |
| `screens` | the same for the screens: `passes`, `p50`, `p95`, `max`, `over50`, `over100`, and pictures `shown` in the screens' windows and `not_shown`; `not_shown_by`, sent only when there were any, says why not, a count for each reason: `late` (the window's next picture didn't come in the short while the screens wait), `timed_out` (the graphics gave up waiting for it, after a second), `covered` (the system says the window is covered or hidden), `set_up` (the window had to be set up again); each up to 1,000,000,000 |
| `scene` | what kinds of thing were on screen, up to 12 codes (`song`, `bible`, `video_1080p30`, `player_ffmpeg`, `prop`) |
| `actions` | how many `keys` were pressed and `clicks` made, and actions from Remote Control (`remote`); counts only |
| `outputs_on` | how many screens were on |
| `windows_on` | of the screens that were on as the minute ended, how many filled a display (`full`) and how many were in an ordinary window (`window`): where each really was, whatever it is set to; each up to 64 |

An event (`t` and `kind` required): `t` seconds since the app started; `kind` a code
(`slow_pass`, `freeze_window`, `display_added`, `notice`, `start_failed`); `id` a notice's id, never its words
(`media.missing`: codes joined by dots); `n` a count; `ms` a time.

A `slow_frame` (a drawing of the operator's window that took 100 ms or more, noted at most once
a second) also has `step`, the step it spent longest in, and `step_ms`, how long that was (up to
10,000,000 ms). `step` is one of:

| `step` | What the window was doing |
|---|---|
| `set_up` | setting its surface up again (a new size, or one that was lost), which waits for the GPU |
| `layout` | laying the window out, with the thumbnails painted meanwhile |
| `tessellate` | turning what was laid out into triangles |
| `upload` | handing the GPU the textures and triangles |
| `acquire` | waiting for the window's next picture to draw into |
| `submit` | recording the drawing and handing it to the GPU |
| `present` | handing the picture back to be shown |
| `other` | the time none of these covers |

`drawing`: `window_present` and `screen_present`, how the pictures of the operator's window, and
of the screen's window set up last, wait for the display (`fifo`, `fifo_relaxed`, `mailbox`,
`immediate`, `other`); and `adapters`, how many graphics adapters of each type SoftPresenter
found to choose from (`integrated`, `discrete`, `virtual`, `cpu`, `other`, each up to 16; the
most any one graphics library lists, so a card two of them list counts once). Never a name: only
the graphics in use are named, in `gpu`. Where the graphics library chooses by itself, only the
one it chose is counted.

How a run ended that did not quit is one of four events, the first of these that is so:

| Event | What is known |
|---|---|
| `ended_panic` | there was a panic in the run's last minute or so; the crash itself is a report of its own |
| `ended_starting` | its window was not up yet |
| `ended_frozen` | the window's thread or the screens' was frozen (`freeze_window`, `freeze_screens`) and had not gone on |
| `ended_unknown` | none of those. The app can't tell a crash in a driver or in the system's own code from a Force Quit, a kill, a shut-down that gave it no time or a power cut, so this is not a count of crashes |

Its `t` is when that run last kept its report, up to about a minute before it ended. In a report with nothing
else, `t` is 0 and there is no `session`.

A crash: `message` (500, ASCII, tripwires), `location` (a place in the program's source,
never from the root of a disk), `thread` (40), `backtrace` (16000, ASCII lines, tripwires
except the key one), `uptime_s`. One the system wrote down has no `location`; its `message` is
`Ended by EXC_BAD_ACCESS (SIGSEGV)` or `Ended by exception c0000005`, its `thread` is `main`, `output` or
left out, and its `backtrace` is lines of a module's name and an offset
(`   0: libsystem_kernel.dylib + 0x9d38`, `   1: softpresenter + 0x1a2b3c`, `   2: other + 0x40`), and its `uptime_s` counts from the start of the watcher.

## What is never in it

Song words or titles, Bible text, the names of the person's own files, folders, displays, screens,
NDI sources or devices, people's or churches' names, the computer's name or model, the user name, IP or
MAC addresses, Remote Control devices, passwords, keys, the log itself, anything the person
typed. The server adds nothing of its own to what it keeps: no IP address and no country.

## What the server keeps

The report, written out again from the fields it checked (so nothing unchecked is stored),
with its install id, version, system, kind, size and the time it arrived, for 90 days; then a
daily clean-up deletes it. The server adds nothing of its own: no IP address and no country,
and its request logs are switched off. To have the reports of an install deleted sooner, send
its anonymous id (Settings › About, or `sp reports`) in an issue.
