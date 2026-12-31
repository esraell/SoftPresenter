# Working on SoftPresenter as an AI agent

This file is for AI coding agents (Claude, Codex, Cursor and others). People are welcome to read
it too.

**Start with the [README](README.md).** It says what SoftPresenter is and who it is for. How to
build and run it, the crate map and the checks to run before a change are in
[docs/building.md](docs/building.md); what works today, in full, is in [docs/features.md](docs/features.md). This file doesn't repeat any of that; it adds
what an agent needs on top. Two more pages are
written for agents as much as for people:

- [docs/app-map.md](docs/app-map.md): every view, panel and window, what each part does, the
  matching command-line command, where the data lives and how the code is laid out.
- [docs/cli.md](docs/cli.md): `sp` (full name `softpresenter`), which controls the running app from a
  terminal or a script: every command with the replies it gives, JSON, recipes for preparing
  and running a service, and how to try it safely.

## Running the app without getting in anyone's way

SoftPresenter opens full-screen windows on other displays and can send over the network. A
careless test run puts a slide in front of whoever is using the computer.

- **Every test run sets `SOFTPRESENTER_QUIET=1`** (or uses `--capture-home FILE`). Its windows
  then open behind everything else and don't take the keyboard, its screens never go full screen,
  and it sends nothing over NDI and opens no DeckLink card.
- **Use a data folder of your own:** `SOFTPRESENTER_DATA=/some/empty/folder`. Without it, the
  app reads and writes the owner's real library, Bibles and settings in
  `~/Documents/SoftPresenter/` (on a Mac whose library hasn't moved there yet, in
  `~/Library/Application Support/SoftPresenter/`, which the first start moves). A data folder
  of your own is never moved.
- **Never run `sp` (or `softpresenter ctl`) against the owner's app.** Set `SOFTPRESENTER_DATA` and
  `SOFTPRESENTER_CONTROL_SOCKET` to a test copy first. Without them, `sp` drives the owner's
  live app, which may be on the real screens in front of a congregation.
  [docs/cli.md](docs/cli.md#trying-it-safely) has a wrapper that refuses to run without the
  test copy's socket.
- **`sp mcp` is `sp` too** (the MCP server, [docs/mcp.md](docs/mcp.md)): try it with the test
  copy's variables set, and never add it to the owner's Claude Code, Claude Desktop or any other
  assistant's setup. The card's Add buttons and `sp mcp connect` change those apps' settings: a
  test copy finds no assistant unless `SOFTPRESENTER_ASSISTANTS_HOME` names a stand-in home
  folder, with stand-ins for `claude`, `codex` and `grok` that record their words. A new `sp`
  command stays closed to assistants until `crates/sp-app/src/mcp/policy.rs` lists it.
- **Quit a test copy through its own socket** (`sp menu Quit` with its variables set), never by
  name or path (`osascript -e 'quit app "SoftPresenter"'`): macOS may send that to the owner's
  copy, or to another session's test copy.
- **Run one instance at a time,** and close it when you are done. Don't leave builds running
  that you haven't measured.
- **Before leaving a build running,** watch it idle for a few seconds:
  `top -l 5 -pid <pid> -stats pid,cpu,mem` (top's MEM includes GPU memory). Expect about 0% CPU
  and flat memory. Then run a few seconds with `SOFTPRESENTER_STRESS=1` (continuous redrawing)
  and check that memory stays flat. A redraw loop once leaked a gigabyte a second.
- **A test copy on another Mac** (a test machine reached over SSH) never goes through `open`
  or anything else of LaunchServices, and is never left at a path that outlives a sign-out:
  remove the copy and its folders as soon as its check is done. macOS reopens, after a session
  restarts, the apps that were open in it, a test copy too, without its variables: on the
  owner's library, not quiet. It happened: a hung GPU restarted the session, and the copy that
  came back hung it again.
- **You may not be able to see the screen.** `--capture-home FILE` and the
  `SOFTPRESENTER_CAPTURE_*` switches save pictures of the windows, so you can look at what you
  built.

## Testing switches

The app reads these environment variables so that a test, or an agent, can drive it without a
person. A switch that makes the app fail on purpose, acts by itself (drops files, chooses menu
items, puts something on screen, quits), hides or makes up hardware, or points the app at a test
server works only in a test copy: one with `SOFTPRESENTER_DATA` set. Left set on a church's
computer, it does nothing there. The switches for a picture work in a test copy or a
`--capture-home` run; the tester's own (`LOG_REPAINTS`, `HELD_PASSES`, `FADE_CACHE`, `MEDIA_PASS`, `GPU_MEMORY`, `SLIDE_PAINTER`, `VIDEO_RGBA`,
`VIDEO_COPY`, `VIDEO_HWACCEL`, `DIALOG_OWNED`, the `TRACE_*`) work in any copy. Which is which is listed in
`crates/sp-app/src/testing_aids.rs`, and the log says, as the app starts, every switch set and
those it left alone (`[testing]`).

| Switch | What it does |
|---|---|
| `SOFTPRESENTER_UPDATE_TEST_KEYS="<release hex> <backup hex>"` (when building) | A test build trusts these two keys instead of the built-in ones, so the public updater can be tried end to end with throwaway keys (`scripts/release-manifest.sh` with a throwaway keychain and `--any-key`). Only a build whose `SOFTPRESENTER_RELEASE_VERSION` has `-updatetest.` in it may have them: any other doesn't build. Never for a release |
| `SOFTPRESENTER_RELEASE_VERSION=<version>` (when building) | A pre-release made from the public source for GitHub's releases calls itself this (`0.9.0-dev.16`) in About, the log and Check for Updates, so it is told of newer pre-releases; nothing else changes (unlike a development build, it offers no song catalog) |
| `SOFTPRESENTER_GIT_COMMIT=<commit>` (when building) | The commit the anonymous reports and Report a Problem say the build is from. The packaging scripts find it themselves (`scripts/source-commit.sh`); set it to build a version to share from a copied folder that has neither git nor an exported `packaging/source-commit`, or in a container where git won't read the folder because another user owns it; they stop without it. A release also stops when the checkout has changes that aren't committed |
| `SOFTPRESENTER_QUIET=1` | Windows open behind everything, no full screen, no NDI, no DeckLink card, and no camera or capture card of this computer is listed or opened (`SOFTPRESENTER_CAPTURE_ALLOW`); no anonymous reports are sent, and the one-time notice about them is not shown (the same in any copy with `SOFTPRESENTER_DATA`, or one that only saves a picture); Remote Control, if switched on, listens on 127.0.0.1 only and announces nothing; so does AirPlay, which then announces nothing; sound plays, timed and mixed as usual (NDI included), but the speakers get silence |
| `SOFTPRESENTER_DATA=<folder>` | Keep the library, Bibles, settings and log in that folder instead of the owner's |
| `SOFTPRESENTER_CONTROL_SOCKET=<path>` | Where `sp` and the app meet; a short path for a test copy (a socket file on Windows too) |
| `SOFTPRESENTER_TRACE_CLI=1` (or a file's path) | In any copy: each run of `sp` says as it ends, in one line (`sp timing: …`) on its standard error, or added to the end of that file (for a script whose shell makes the standard error into something else, as Windows PowerShell 5.1's `2>&1` does), how long each step took: from the program's start to `main` (on Windows only, as Windows noted the start, in steps of its clock's tick, about 16 ms), the console set up, connected to the app, the request sent, the reply read, the reply printed, and the processor time used. Set for the app too, its log says for each command (`[control] timing of …`) how long it waited for the main thread, how long that took to carry it out, and when the reply was written. What started the program (a shell, a script) and its ending are not in the line: a script's own measure less the line's whole is theirs |
| `SOFTPRESENTER_TEST_ROOT=<folder>` | For test programs built on one computer and run on another (Windows tests built on the Mac): the golden pictures and shipped Bibles are read from that copy of the repository instead of the build's own source folder |
| `SOFTPRESENTER_TRACE_WEB=1` | Logs web boxes' loading and drawing once a second. On Linux it also logs how often GTK was polled, how many times it dispatched work and how long it spent. Winit polls GTK every 8 ms while a page is shown and every 100 ms while pages rest. It stops one second after the last page closes. Each poll runs non-blocking iterations for up to 2 ms, though one callback can take longer |
| `SOFTPRESENTER_TRACE_MIXER=1` | Logs every byte SoftPresenter writes to the sound desk and reads from it, in hex, with the milliseconds since the connection opened. It is for a test on a real desk: how long the desk takes a step before a get answers with it, and what it answers at connect. Any copy may use it; it only logs |
| `--capture-home FILE` | Go to the third slide, save a PNG of the home window, quit |
| `SOFTPRESENTER_CAPTURE_AFTER=<seconds>` | How long a capture run waits before taking its picture |
| `SOFTPRESENTER_CAPTURE_*` | Capture a particular view or window instead (`_BIBLE`, `_EDITOR` (`=props` for the props), `_THEMES`, `_SETTINGS`, `_STAGE_LAYOUTS`, `_OUTPUT`, `_NOTICES` (the list under NOTICES, once there is one)…) |
| `SOFTPRESENTER_CAPTURE_VIDEO_CONTROLS=1` | A capture run opens the box under the preview's video (CONTROLS), for a picture of it; the item it puts on screen must be a video (`SOFTPRESENTER_CAPTURE_MEDIA=N` picks it) |
| `SOFTPRESENTER_CAPTURE_HIDE_WORDS=1` | A capture run hides the words of the slide it put on screen, as Hide the Words does, for a picture of what stays up (the background, and no copyright line or end of a song's mark) |
| `SOFTPRESENTER_GO_LIVE=1` | Start with the first slide on screen and the first media item behind it |
| `SOFTPRESENTER_STATUS_WINDOW=1` | In a test copy, `status` over the socket says under `window` what the operator's window has open and holds unfinished (the view, the playlist and its open item, the song, the Bible page, the editor's draft, the words in Edit Words), to compare it before and after a command, and whether the window has drawn what is on screen now (`drawn`) |
| `SOFTPRESENTER_REFERENCE_TYPED=<text>` | In a test copy, `bible REFERENCE` leaves this in the Bible page's field, as if the next reference had been begun there |
| `SOFTPRESENTER_OPEN_ITEM=<n>` | Open the nth item of the playlist in front, as a click does |
| `SOFTPRESENTER_CHAIN_LIMIT=<n>` | In a test copy, stop a chain of slides setting each other going after `n` slides instead of 3. With `0` every macro, message, prop or timer asked for is dropped, as one that meets a chain at its limit is |
| `SOFTPRESENTER_OPEN_ITEM_WHEN=<file>` | In a test copy, once the file is there, open the item of the playlist in front whose place (from 0) it holds, as a click on its row does, and take the file away |
| `SOFTPRESENTER_CLICK_WHEN=<file>` | In a test copy, once the file is there, click the key of the window it names with the window's own pointer (`controls`, `clear all`, `layer N`, `tab N`, `identify stop`; `,double` for a double-click), take the file away and say in `<file>.said` whether a video's CONTROLS are open and which tool tab is in front |
| `SOFTPRESENTER_PUT_WHEN=<file>` | In a test copy, once the file is there, do in the editors what it holds, as a hand would, and take the file away: a word and what it is done with, set apart by tabs. `slide SONG N`, `prop NAME` and `theme NAME` open one and `close` closes it; `drop FILE…`, `add ITEM` (of the media bin), `choose FILE`, `into FILE` (the first picture box there) and `behind FILE` (a theme) go on what is open; `show PROP ITEM` is the Props tab's Picture; `drag ITEM SONG N` drops a media item after that slide |
| `SOFTPRESENTER_PICK=songs:0,2` | Pick out songs, media items (`media:0,1`) or the playlist's items (`items:1,3`) by place, as Command-clicks do |
| `SOFTPRESENTER_DROP=<files>` | Drop files on the window (several separated as in PATH), as dragging from the Finder does |
| `SOFTPRESENTER_IMPORT_FILES=<files>` | Supply the file chooser’s answer when Import is chosen (several paths separated as in PATH). Use with `sp menu Import` or the Import button |
| `SOFTPRESENTER_IMPORT_PANIC=<file name>` | The thread making slides from, or opening a bundle of, a file of that name panics before it starts, as a fault nobody has found yet would. The import must still arrive: the file's failure is said in a notice that names it, and the rest of the import comes in. For a song pack of that name, the thread that compares it again, once songs came in since it was opened, panics, and so does the one that copies the songs it is to replace; with ` again` after the name, only when it copies songs changed since it first did, with some of the pack in already |
| `SOFTPRESENTER_DROP_AT=X,Y` | Where in the window (points) the dropped files land; `none` says nothing of where, as Windows and X11 don't (pictures and videos alone then go into the media bin) |
| `SOFTPRESENTER_HOVER=<files>` | Files held over the window, so the place they would land lights up |
| `SOFTPRESENTER_OPEN_DIALOG=add-media` | A few frames in, open the media bin's Add window (the system's file window) as a click on the empty bin does, to see that the window, `sp` and the screens go on while it is open. The log says `[dialog] Add Media opened`, and once it is closed how long it was open, how many files were chosen and how many times the window was drawn meanwhile |
| `SOFTPRESENTER_DIALOG_OWNED=1` | On Windows, a file window or question has the app's window as its owner, as the system's usual way has it, to compare with the app's own way (none): Windows then switches the app's window off while it is open, so it takes no clicks and no drops |
| `SOFTPRESENTER_TYPING_IN=<object>` | The first time an editor has a box of words of that name open, typing begins in it with its third to fifth characters selected, as with the pointer. The log says (`[editor] Testing aid:`) what is typed in, what is selected and of how many objects, each time that changes: to see that a command that changes what is open leaves the operator typing |
| `SOFTPRESENTER_MENU=<ids>` | Choose menu bar items by id, one every few frames |
| `SOFTPRESENTER_WINDOW_SIZE=1100x700` | Open the window at another size, never under its least size (950x540 points) where the display has room for that, as a person's window is held to; `SOFTPRESENTER_CAPTURE_SIZE` lays a picture out at any size |
| `SOFTPRESENTER_CAPTURE_SIZE=2560x1440` | A capture run lays the home window out as if it were that big (points), whatever room the display has, at the size Interface size gives it, and saves the picture at that size at the display's scale (5120 × 2880 on a Retina display), drawn off the window: to see the window at sizes this computer's display can't hold |
| `SOFTPRESENTER_SURFACE_RACE=<n>` | The operator's window's surface starts at half its window's size, as on Windows where a new window takes its size a moment after it opens, and the next n set-ups of that surface are lost (not made, and said to have failed), as when the screens' thread hands the GPU work at that moment time after time; Output windows are left alone. Each is tried again later, the wait doubling from a frame up to a second. The log says (`[window] Testing aid:`) the sizes it starts with, each lost set-up, the size the surface has when it follows its window again, and the first frame drawn after (`surface_setup.rs`) |
| `SOFTPRESENTER_REDUCE_MOTION=1` (or `=0`) | In a test copy or a capture run, the dashboard kit (`kit.rs`) draws as with the system's reduce motion setting on (every lamp, key and fold changes at once) or, with `0`, off, whatever the computer is set to. Without it the kit follows the computer's own setting on macOS and Windows; the tests never ask the computer. `SOFTPRESENTER_LIVE_TAB=kit` draws one of each part of the kit in the first tab's place, and `SOFTPRESENTER_NOTICES=warn` or `update` fills the notices with a warning or an update, beside `new`, `trouble`, `ask`, `list`, `open` (the list open, with what the run itself brings) and `refuse`; `video`, `videos` or `videos-many` tells of the media bin's videos what the check of videos tells (one that can't play; one of each kind; several of each) and marks their tiles |
| `SOFTPRESENTER_STRESS=1` | Redraw continuously, to check memory stays flat |
| `SOFTPRESENTER_SCREENS_FILL=<display name>` | A quiet run's screens fill that one named display (never the main one), through the real window code, instead of opening in a window. For a virtual display made by `spikes/virtual-display` and nothing anyone looks at; with `SOFTPRESENTER_SCREENS_ON_TOP=1` the windows also take the real level above the menu bar |
| `SOFTPRESENTER_SCREEN_PACE=1` | A screen's window is given one picture per refresh of its display, asked for on that window's own thread, as a Wayland desktop's always is. Unasked, every other is given its next picture as soon as the system has one. To compare the two on one computer with no new build: the log's fade lines (`[output] A … fade … drew … pictures`) say how many a second (`output/next_picture.rs`) |
| `SOFTPRESENTER_SCREENS_ON_TOP=1` | Keep the screens' windows above all others, so a timing run on one display really draws them (in a quiet run too, where they still don't take the keyboard) |
| `SOFTPRESENTER_HOME_ON_TOP=1` | On a Mac, keep a quiet run's operator window on top, so another window covering it doesn't stop the preview drawing during a repaint measurement. Honoured only in a test copy (with `SOFTPRESENTER_DATA`) |
| `SOFTPRESENTER_CLOSE_BUTTON_IN_WINDOWS=1` | Screens shown in an ordinary window get the X that a screen filling a display shows when the pointer moves over it (`close_button.rs`), so it can be tried without filling a display |
| `SOFTPRESENTER_CLOSE_BUTTON_PLAY=1` (or `move`) | Play the pointer over the first screen's window that has the X, through the same steps as real pointer events: moving across it for 1.2 s, resting on the X, then pressing it once, which switches that screen off (`move` only moves, and leaves the X to fade). With the switch above in a quiet run, where nobody can move the pointer there; the log says each step (`[screens]`) |
| `SOFTPRESENTER_KEEP_AWAKE=1` (or `pretend`, `fail`) | A quiet run keeps the display awake the system's own way while a screen is on, as a person's copy does (`caffeinate -d -i` on a Mac, a power request on Windows, `systemd-inhibit` and `gnome-session-inhibit` on Linux), to see it in `pmset -g assertions`, `powercfg /requests`, `systemd-inhibit --list` or `gnome-session-inhibit --list`, and in `sp status`. Without it a quiet run decides the same way, from where a person's copy would place the screens, but asks nothing of the computer ("Display kept awake: yes (pretend: …)"). `fail` is refused every time, to see the `[power]` log line and the notice; `pretend` asks nothing in any test copy. Honoured only in a test copy (with `SOFTPRESENTER_DATA`) |
| `SOFTPRESENTER_RESIZE_AID=<from>x<to>` | Resize the operator's window in 40 steps, 50 ms apart, from that width (points) to the other and back, saying on stderr for each step the window's size, the size its surface was drawn at and how many frames were drawn at the new size, then quit. With `x<rounds>@<seconds>` after the widths (`900x1400x5@4`) it begins that many seconds after the start, goes there and back that many times, a quarter of a second's rest between two, says in the log when it has done (`[window] Testing aid:`), and leaves the app running, for a test that has the screens draw meanwhile |
| `SOFTPRESENTER_SCREEN_RESIZE_AID=<from>x<to>x<rounds>@<seconds>` | Resize the first screen's window in 40 steps, 50 ms apart, from that width (points; 16:9) to the other and back, that many times, beginning that many seconds after the start. The log says each size a screen's window is set up at again (`[output] Testing aid:`), and the size the window has a second after the last step (`[screens] Testing aid:`) |
| `SOFTPRESENTER_TERMINATE_AFTER=<s>` | On a Mac, that many seconds after it started the app asks macOS to terminate it the way the Dock's Quit, a log-out, a restart and a shut-down do (never through the app's own Quit), to try what it does then: it must save and stop as its own Quit does |
| `SOFTPRESENTER_END_SESSION_WHEN=<file>` | On Windows, with `SOFTPRESENTER_DATA` set, once that file exists the operator's window is sent, from a thread of its own, what Windows sends it at a log-off, a restart or a shut-down (may the session end, then that it is ending), to try what the app does then without logging off, at a moment the test chooses: it must save and stop before it answers, as its own Quit does. A file that says `closeapp` sends what the Restart Manager sends when an installer needs a file the app holds (`ENDSESSION_CLOSEAPP`) instead: the app must save everything and stay open |
| `SOFTPRESENTER_STOP_DRAWING_AFTER=<s>` | Stop drawing the window after a while, as minimising does |
| `SOFTPRESENTER_LOG_REPAINTS=1` (or a file named `log-repaints` in the data folder) | Once a minute the log says (`[repaints]`) how many times the operator's window was drawn, how long each drawing took and where (laying out, tessellating, handing the GPU textures and triangles, waiting for the window's picture, submitting, presenting), and what asked for each: a call in the code by its place (`sp-app/src/main.rs:1234`), a new Program preview picture, an event the window was told (`told CursorMoved`), a time the window set itself and why, or, for a time the toolkit asked for, the place in the code that asked for the soonest one (`the toolkit for sp-app/src/studio.rs:1221`, the clock); a larger number has it said that many seconds apart; and how often the app's loop woke and which of its clocks it slept until (and, on Linux, how many wake-ups that brought nothing before its time it slept through without a pass: the window system's answers to the graphics driver, with Mesa's about one for each picture a screen's window is given). The file is for a computer where setting a variable is a bother (a tester's PC). Read once as the app starts |
| `SOFTPRESENTER_ROOM_ATTACH=<six figures>` | With `SOFTPRESENTER_DATA` set, in a copy started with `--screens-only`: the waiting screen on an empty audience screen shows those figures as the code to type at a main computer ("482 917"), the screen for attaching a room to a desk, which nothing else shows until attaching is built. Anything but six figures is left alone |
| `SOFTPRESENTER_ROOM_HOLD_GATE=<ms>` | With `SOFTPRESENTER_DATA` set, at a SoftPresenter Room box: a room phone's command (or a paired program's), carried out, waits up to that long (at most 10 s) before the room's gate is decided after it, ending as soon as the main computer has connected and its first state has come, so a test has the main's hello come while a phone's command runs (the e2e `a_phones_command_as_the_main_comes_back_*`). The log says how long it held when the main came |
| `SOFTPRESENTER_REMOTE_ANNOUNCE=1` | In any copy: Remote Control, on and listening on the network, announces itself there (Bonjour, `_softpresenter._tcp`; [remote-api.md](docs/remote-api.md#finding-the-computer)). Off without it until the announcement has been tried on real networks (the Mac's local network question, the Windows firewall on UDP 5353); never in a quiet copy or on this computer only. Read once as the app starts |
| `SOFTPRESENTER_LOG_KEYS=1` | With `SOFTPRESENTER_DATA` set: the log says, for each key pressed in the home window, whether it waited for the window to draw the keys before it (and how long), where it went (the find box, the show, Enter, the window) and what was picked, chosen and on screen after it, each drawing of the window that took 40 ms or more, and how long each search (its thread's name first) took from being asked to its answer being taken for the window; a letter is said as "a letter". For a person pressing keys in a test copy on a slow computer |
| `SOFTPRESENTER_FADE_IN_SOFTWARE=1` | With `SOFTPRESENTER_DATA` set: the audience screens fade also where they are drawn in software (Windows' Basic Render Driver, llvmpipe), where they otherwise only cut: for the tests of what happens during a fade, and to compare the two |
| `SOFTPRESENTER_CLOCK_SECONDS=1` (or `0`) | With `SOFTPRESENTER_DATA` set: the clock in the top bar shows its seconds, or leaves them out, whatever the computer draws with. To measure what the window's one drawing a second costs, both ways with one build |
| `SOFTPRESENTER_GPU_TOO_SLOW=<n>` or `<n>@<seconds>` | The screens give up the next n pictures they must wait for the GPU for, as when it is too slow (from that many seconds after the start) |
| `SOFTPRESENTER_SLOW_DRAWING=<ms>` | With `SOFTPRESENTER_DATA` set: each drawing of the operator's window takes that many milliseconds longer, as on a computer that draws it with the processor (GitHub's Windows runners take half a second to a second and a half for one), to see on any computer that what must not wait for the window's drawing doesn't (a change sent to the phone pages). `acquire:<ms>` spends them where the drawing waits for the window's next picture, as a slow graphics card does. With `@<file>` after them (a whole path), one drawing alone, the next once that file is there: it is taken away as the drawing begins to wait. The log says each drawing held back (`[window] Testing aid:`). Read once as the app starts |
| `SOFTPRESENTER_END_BADLY=<how>@<seconds>` | A test copy ends that many seconds after it started as a panic on the main thread ends it (`panic`: the panic is noted for the anonymous reports, and the program is gone at once, with no time for them), as a failed check in a library does (`abort`) or as a stack that runs out does (`overflow`). The last two are real crashes: the system makes its own record, and a Mac may show its "quit unexpectedly" window, so use them only on a test machine. For their watcher (`reports/watcher.rs`), with `SOFTPRESENTER_REPORTS_TEST_URL` |
| `SOFTPRESENTER_LETTING_GO_HANGS=<where>` | A quit stands still for ever once everything is saved, as a graphics driver can: `graphics` where the graphics, the sound and the windows are let go, `end` at the program's own end. For the watch that ends the program all the same (`quit_watch.rs`). Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_LETTING_GO_LATE=<seconds>` | Once a quit has saved everything, letting go of the graphics and the sound takes that much longer, as where they draw in software; its limit is then the longer one of software graphics too (`quit_watch.rs`). Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_NO_TASKKILL=1` | On Windows, the watch that ends a quit that stands still finds no `taskkill.exe`, so it ends the program by an abort (`quit_watch.rs`). Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_HOLD_WINDOW_PICTURE=<ms>@<seconds>` or `<ms>@<file>` (`:none` after it) | The first picture a screen's window asks for that many seconds after its first one, or once that file (its whole path) is there, comes that many milliseconds late, once, as when the window system is slow to give a window its next picture (works in a quiet run). With `:none` it doesn't come at all then, as when the window system gives up on it, and the log says when a screen's window is next asked for one. With less than 50 ms (`20@30:none`) it is refused while the screens still wait for it, as by a graphics driver that answers at once |
| `SOFTPRESENTER_HOLD_WINDOW_PICTURES_UNTIL=<file>` | With `SOFTPRESENTER_DATA` set: for as long as that file isn't there, the graphics count as busy with the operator's window's own small pictures (its thumbnails, its first preview, the slide being edited), which are left out meanwhile: the window waits for none of them (`thumbs.rs`). The log says what the window shows of the slide being edited and as its own preview, as that changes. With `SOFTPRESENTER_EARLY_ON_PROCESSOR=1`, as only there it would wait |
| `SOFTPRESENTER_FAIL_WINDOW_PICTURES_UNTIL=<file>` | With `SOFTPRESENTER_DATA` set: for as long as that file isn't there, the graphics fail at each of the operator's window's own small pictures, a page's and a Stream Deck's among them (`thumbs.rs`); the screens' own are drawn as ever |
| `SOFTPRESENTER_PREVIEW_BUSY=<ms>@<seconds>` | From that many seconds after the start, the graphics count as busy with the Program preview's pictures for that many milliseconds, as on an Intel Mac whose graphics stand still: the preview's drawings are left out meanwhile and owed, and no screen waits (`Output::preview_has_room`) |
| `SOFTPRESENTER_WINDOW_NOT_SHOWN=<seconds>` | From that many seconds after the start the operator's window's surface gives no picture: each time it is asked it waits a second and gives none, as a Linux Wayland desktop does for a window it shows nowhere (a hidden window, a display that went away). To see that `sp` goes on being answered at once: the surface is then asked less and less often, and the log says so (`[window]`) |
| `SOFTPRESENTER_WINDOW_UNSYNCED=0` (or `1`) | With `0`, an Intel Mac's operator window waits for the display before each of its pictures is shown, as it did before, which holds up the screens' pictures in the graphics queue they share; with `1`, another computer's doesn't wait, where its surface offers that. To measure a playing video both ways |
| `SOFTPRESENTER_LONE_PICTURE=1` | On an Intel Mac, a picture of the operator's window that comes after a rest (a clock's, a countdown's) stays the only one, as before; without it the window is drawn once more 33 ms later. To measure how late a slide comes both ways. With `SOFTPRESENTER_LOG_REPAINTS=1` the log counts those drawings as `the second picture after a rest`. Nothing changes on other computers |
| `SOFTPRESENTER_WINDOW_PICTURE_LATE=<ms>` or `<ms>@<seconds>` | The operator's window's next picture comes that many milliseconds late every time it is asked for (with seconds, only the first one asked for after each that many seconds), as when the window system, the driver or a busy GPU keeps a shown window's picture back for a moment, time after time. The window's thread must not be held by it for more than 50 ms: `sp` is answered as ever, and the window is drawn when the picture comes (`SOFTPRESENTER_WINDOW_WAITS`) (works in a quiet run; `surface_setup.rs`) |
| `SOFTPRESENTER_LATE_FENCE=<ms>` or `<ms>@<seconds>` | On Windows, the same pictures late inside the graphics library: through Vulkan the picture is taken and its fence hasn't come, through DirectX 12 the wait for it hasn't ended. `SOFTPRESENTER_WINDOW_PICTURE_LATE` never reaches the library (`surface_setup.rs`) |
| `SOFTPRESENTER_SLOW_WINDOW_PICTURES=<ms>` | The graphics count as drawing in software, and as taking that many milliseconds over each picture of the operator's window, one after the other. The window then hands over one at a time: a drawing that comes sooner is laid out and left out, and the window is drawn again once there is room (`window_turn.rs`). The log says of each drawing whether it was handed over, with how many unfinished, or left out (works in a quiet run) |
| `SOFTPRESENTER_WINDOW_WAITS=1`, `=brief` or `=thread` | How the operator's window's next picture is asked for and waited for, with no new build, to compare the ways on one computer. `1`: every drawing waits on the window's thread for as long as it takes (up to a second), as it once did everywhere; on a Mac this is the way back. `brief`: 50 ms at most, then the window's thread looks again now and then, as Windows and Linux do unasked (but where DirectX 12 draws in software `1` is what is done unasked, and the log says so). `thread`: on a thread of the window's own, waited for 50 ms at most, the window drawn when it comes, as a Mac does unasked; elsewhere only to try it, since on Windows it once left the window's thread stuck (`surface_setup.rs`). Read as the window's surface is made |
| `SOFTPRESENTER_SLOW_PRESENT=<ms>` or `<ms>@<screen>` | Every picture a screen's window asks for comes that many milliseconds late (only the window of the screen of that name, with one), time after time, as when the window system is slow to take a window's pictures and give them back (a display behind a splitter, a busy window system): the window is shown fewer pictures, and nothing else should be held up by it (works in a quiet run) |
| `SOFTPRESENTER_SLOW_SET_UP=<ms>` | The set-up of a screen's new window takes that many milliseconds longer, as on a slow graphics driver: on Windows the operator's window's first picture waits for it, three seconds at most, and the log says so (works in a quiet run) |
| `SOFTPRESENTER_HELD_PASSES=<ms>` | The screens' thread writes every pass held that many milliseconds or longer to the log, with where its time went (`The screens' thread was held …`: scene build, vello paint and its GPU wait, the window's steps), where it otherwise writes only passes of 100 ms or more: to see what the first drawing of a slide costs under a playing video. A whole number from 10 to 100; anything else changes nothing. Each line written takes the thread a moment itself (the next line says how long under "writing the log"), so ask for no less than is needed. The minute's counts stay as they are, and the look at the GPU's memory that follows a pass of 100 ms is not made for a shorter one. Read once as the screens' thread starts |
| `SOFTPRESENTER_FADE_CACHE=0` (or `off`) | The way back to the old drawing, with no new build: a fade draws both slides again at every step, and a slide over a playing video is drawn again for each picture of the video, as before. By default a fade on a solid screen draws each slide once into a texture and then only blends the two (`Output::cache_sides`), and the slide over a video is drawn once into a texture that each picture of the video is laid under (`Output::steady_scene`), a fade between two such slides blending their textures over the video's pictures (`Output::sides_over_video`). A file named `fade-cache-off` in the data folder does the same without setting anything. Read once as the app starts |
| `SOFTPRESENTER_MEDIA_PASS=0` (or `off`) | The renderer paints every picture of a video or a live input (NDI, a camera, a mirrored screen), as before. By default, where that picture is one whole picture on one flat colour behind a slide that stands still, one pass puts it into the window's picture and the slide's texture is laid over it (`Output::lay_media`, `sp_render::MediaPass`); the log says so once for each window: "goes into the window's by one pass". Read once as the screens' thread starts |
| `SOFTPRESENTER_TRACE_GPU=1` | Only where the graphics draw in software (Windows' "Microsoft Basic Render Driver", llvmpipe): a `[gpu] finished no. N, …` line as the graphics finish each picture handed to them (a screen's, the same put into its window, a video's, the operator's preview, the operator's window, a thumbnail), with how long after it was handed over and how long they were at it alone. A small thread asks them every 5 ms while something is unfinished. On a graphics card or chip it does nothing |
| `SOFTPRESENTER_SONG_PACK=off` (or `on`) | The start opens every song file, as before, and neither reads nor writes the packed copy of a large library that is kept on Windows (`song_pack.rs`): to compare the two on one computer with no new build. `on` has a Mac or Linux keep one too, for the tests. The log's `[start] songs:` line says which was done and how long each part took. Read once as the app starts |
| `SOFTPRESENTER_EARLY_ON_PROCESSOR=1` | With `SOFTPRESENTER_DATA` set: pictures are worked out on the processor and only filled in by the graphics, on any computer, as on Windows' software graphics and an Intel Mac (`sp_render::early_stages_on_processor`): what goes wrong only there (a slide with too much on it, a window that waits for the graphics) can then be tried on any |
| `SOFTPRESENTER_SHADER_FAILS=1` | Every painter asks the graphics for one more compute pipeline, which they must refuse (`sp-render testing aid`), as a GPU whose compiler won't take one of the painter's shaders does: the start ends at once, saying this computer's graphics can't run SoftPresenter, the part they refused, what may fix it on this system and where to tell us (`no_graphics.rs`), and the log's `[gpu]` line names the graphics and what they said of the pipeline. In a run that isn't quiet the same words are shown in a message window, "SoftPresenter can't start", with Quit and Report… |
| `SOFTPRESENTER_SLOW_GL_PIPELINES=<ms>` (or `<ms>:<times>`, either with `@<thread>`) | Where the graphics draw through OpenGL (`WGPU_BACKEND=gl`), every compute pipeline of the painters (or only the first that many; with a thread's name, `main` or `output`, only those made on it) takes that many milliseconds longer to make (the graphics library's own, made with the device, are left alone, unless `WGPU_DISCARD_HAL_LABELS` takes their labels away), the one OpenGL context the graphics library shares between the threads held all the while, as on a PC whose driver is slow to compile a shader: the other threads that draw wait for it meanwhile. Each hold is said on the standard error (`SoftPresenter testing aid: the OpenGL context was held …`), and so is a value not of that form (an empty thread's name too), which holds nothing. Read by the copy of the graphics library's OpenGL layer (`third_party/wgpu-hal`), once, and honoured only in a test copy (with `SOFTPRESENTER_DATA`) |
| `SOFTPRESENTER_PAINTERS_TOGETHER=1` (`0`, `off`, `no`, `false` or empty: off) | Where the graphics draw through OpenGL, the screens' painter and the window's are made at the same moment as the app starts, as on Metal, DirectX 12 and Vulkan, instead of one after the other, each thread waiting up to 60 s for the other's (`output::one_painter_at_a_time`): with `SOFTPRESENTER_SLOW_GL_PIPELINES`, one thread waits for the other's holds of the OpenGL context, and each wait over a second is in the log (Windows only: an event with its time and place, `[gpu] The thread … waited … s for the OpenGL context, asked for in …`, and a problem with a range, `… waited over 1 s …`) |
| `SOFTPRESENTER_GPU_MEMORY=performance` (or `small`) | Ask for wgpu's large blocks (128 then 256 MB) or small blocks (8 to 64 MB) on every adapter to compare the app's memory and the screens' timing. The app ignores case and surrounding spaces. By default, built-in graphics on Windows get the small blocks and all other adapters get the large ones. Metal and OpenGL ignore the hints. The log's `[gpu]` line says which blocks were requested for the chosen adapter. Read once as the app starts |
| `SOFTPRESENTER_SLIDE_PAINTER=processor` (or `gpu`) | In any copy: every painter paints its slides on the processor (Vello CPU, `sp_render::ProcessorPainter`) and hands the graphics only the finished picture, as on a Raspberry Pi, whose own GPU (V3D) can't be trusted with a slide; or, with `gpu`, on the GPU, as every other computer does, a Pi too. To compare the two ways on one computer, or go back with no new build. The log's `[gpu]` line ends "slides are painted on the processor" when they are, and `[output]` says why any picture was painted on the GPU all the same (one drawn with a picture only the GPU holds). The screens' thread then has its pictures painted ahead on a thread of their own ("slide painter") and only sends the finished ones to the GPU; each minute something is drawn, `[output]` says how many pictures were painted on which thread and how many were left to the GPU. Read as each painter is made. The app's end-to-end tests pass it to every copy they start when run with `E2E_SLIDE_PAINTER=processor` |
| `SOFTPRESENTER_PLANES=on` (or `off`) | In any copy, on Linux: a screens-only copy (`--screens-only`) shows its screens through the display hardware's own planes (`sp-kms`, `planes.rs`), with no window system, which it does by itself when it isn't quiet and finds no Wayland or X11 display to connect to. `on` asks for the planes under a window system too (which then must not be drawing on the graphics card: the log's `[start]` line says when the card can't be taken, and the copy opens windows); `off` for windows whatever is found. To compare the two ways on one box, or go back with no new build. The log's `[screens]` line says which display each screen was given, and `[output]` says, once for each reason, why a picture was painted into a texture and read back instead of going to the display as painted. Read once as the app starts |
| `SOFTPRESENTER_PLANES_REFUSE=<file>` | On Linux, for a screen on the display hardware's own planes: a number written into the file, at any time, is how many of the next pictures its display refuses, as the kernel does when it has no memory for one. With a screen's name after it (`3 Projector`) only that screen's display refuses; with `leaving` (`1 leaving`) only the steps of a dissolve in which a video leaves its plane. Each must reach the display by itself soon after: the first picture, a new slide, and a Clear with a video on |
| `SOFTPRESENTER_OUTPUT_ROOM=<lines>` | The screens' painter has room for that many lines whatever is drawn, so a fuller slide is too heavy for them |
| `SOFTPRESENTER_LOSE_GPU=<place>@<slides>` (several with `;` between) | The graphics device is really lost in this copy, found out by the work of `screens` (as a drawing of every screen begins) or `window` (as the operator's window is drawn), in its first drawing after that many new slides have been put on screen. The device is destroyed and the loss told at once; in a test build with the feature `remove-device`, on DirectX 12, the system itself removes it (`ID3D12Device5::RemoveDevice`). Further items make the way back go wrong once: `again` loses the new device too, `no-painter` has the screens' thread unable to make its painter, `no-surface` has one screen's window refused a surface, `away:<ms>` keeps the graphics away that long. No driver is reset and no other program notices (works in a quiet run; `graphics_lost.rs`) |
| `SOFTPRESENTER_OUTPUT_PANIC=<place>`, `<place>:<times>`, or either with `@<slides>` (several with `;` between) | The screens' thread panics at a place in its work, as a fault nobody has found yet would: `draw` (as a drawing of every screen begins), `fade` (as a step of a fade begins), `ndi` (as the pictures for NDI and DeckLink are about to be drawn), `ahead` (as the picture is built of a slide painted ahead for an empty screen), `present` (with a window's next picture in hand), `readback` (with copies for NDI and DeckLink on their way back from the GPU), `shutdown` (as it is told the app is closing) or `restart` (as it starts over after a panic; `slow-restart` makes starting over take three seconds longer instead); once, or the next that many times it comes there; from the start, or only once that many new slides have been put on screen (`draw@2`: in the drawing of the second slide shown). The thread must start again and put what is on screen back on every window, NDI source and DeckLink output, saying so in the log (`[output] The screens stopped on an error … and were started again`); a panic again before every screen was drawn once takes what is on screen off and tells the operator, and the window clears those layers; the third panic within a minute with nothing on screen stops the drawing (the outputs are kept, the log says so, and the window says the output has stopped); a panic while closing never holds up the quit |
| `SOFTPRESENTER_SETUP=1` (or a step: `languages`, `songs`, `bibles`, `screens`, `ready`; `ready-asks` or `ready-reports` for Ready with that fold open) | Show the first-start setup in a quiet run too, at that step. The steps' earlier names still open where their part went (`free-songs` Songs; `permissions` Ready with what the system will ask opened; `reports` Ready, `reports-open` with what the reports send opened). A test copy that has never been set up shows it as a first start does (filling the window); one whose preferences say it was seen shows the sheet Settings opens |
| `SOFTPRESENTER_CATALOG_OFFERED=1` | Offer the song catalog's windows (the setup's Songs step, Settings › Integrations › Worship Leader App) in a build that isn't a development build. Development builds (compiled with `SOFTPRESENTER_DEV_VERSION` set) offer them anyway; releases don't, until Worship Leader App answers |
| `SOFTPRESENTER_CATALOG_URL=<address>` | Fetch song packs from there (a local test server; `http` allowed for 127.0.0.1) instead of Worship Leader App's own address |
| `SOFTPRESENTER_SONGBOOK_URL=<address>` | Fetch the free songbooks from there (a local test server; `http` allowed for 127.0.0.1 and localhost) instead of the site that shares them; each file must still have the size and SHA-256 the app expects |
| `SOFTPRESENTER_SONGBOOK_LOOK_UNTIL=<file>` | Looking through a free songbook's songs to remove it lasts until that file is there (five minutes at most), on its own thread, to try what is done meanwhile (Next, an edit, a second Remove, a song's file changed). Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_LIBRARY_LOOK=<ms>` (or `off`) | The library's folders are looked at for songs and themes changed outside the app that often, instead of every two seconds (`off`: never, so such a change is found only when its song is opened), to try what happens before a change is found. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_WORDS_DONE_WHEN=<file>` | Done is pressed in Edit Words once that file is there and Edit Words is open; the file is then deleted (`SOFTPRESENTER_WORDS_TYPED` types the words). Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_FFMPEG_FETCH_URL=http://127.0.0.1:<port>/<file>` | A test copy keeps the videos' FFmpeg in a folder of its own as a person's copy on Windows does (`ffmpeg_fetch.rs`), on any system: `ffmpeg/` in its own data folder (never `%LOCALAPPDATA%`, never beside the program), checked at start, copied from beside the program when the two programs there have the SHA-256s expected, or else fetched from a server on this computer instead of the project's GitHub release; once checked, the lookup runs that copy first. Honoured only together with `SOFTPRESENTER_DATA`, and only for `http://127.0.0.1` or `http://localhost`; set to anything else, nothing is copied or fetched at all. The zip and the programs must still be the real ones, to the byte and their SHA-256, unless `SOFTPRESENTER_FFMPEG_FETCH_EXPECT=<bytes>:<zip sha256>:<ffmpeg.exe sha256>:<ffprobe.exe sha256>` gives a test's own (honoured only with it). Without the switch a test copy (quiet, its own data folder, or a capture) never copies or fetches |
| `SOFTPRESENTER_FREE_SONGBOOKS=1` | Open the Free Songbooks window as the app starts, as Free Songbooks… in the library chooser or the File menu does |
| `SOFTPRESENTER_TIMELYCHURCH_URL=<base address>` | Ask a stand-in (or TimelyChurch's own test servers) in place of TimelyChurch's Worship API, whose address is built in (`https://app.timelychurch.com/api/v1/worship`): the whole base address, `https` with a certificate a public authority signed (checked against the authorities built into the app, not the system's), or plain `http` to 127.0.0.1 or localhost only. For the demo church in the tests (`timelychurch/mock.rs`: `cargo test -p sp-app timelychurch::mock::serve -- --ignored --nocapture` serves it at `http://127.0.0.1:4320/api/v1/worship`, pairing code `DEMO-2026`). A connection is taken up again only at the address it was made at: started without the switch (or with another address), the copy asks for a new pairing code and never sends the token kept elsewhere. Settings › Integrations › TimelyChurch is always there; nothing is asked of the network or the secure store until a pairing code is given. Never pair a test copy with a real church's code |
| `SOFTPRESENTER_TIMELYCHURCH_SHOW=<state>` | In a test copy (with `SOFTPRESENTER_DATA`), Settings › Integrations › TimelyChurch is shown in that state, for pictures of states a capture run can't reach by itself: `connected`, `held`, `held-two` (playlists waiting until their song is off screen), `unreachable`, `unread` (the kept connection couldn't be read), `unread-denied` (the system's question about it was turned down), `paused-401`, `paused-403`, `pairing`, `pair-wait` (asked to wait before another pairing code), `code-length`, `code-refused`, `disconnected`. Every sentence is made where the app makes it; nothing is asked of the network or of any store (`timelychurch/show.rs`). With `SOFTPRESENTER_CAPTURE_PREFERENCES=timelychurch` |
| `SOFTPRESENTER_CAPTURE_PREFERENCES=<page>` | Open Settings at a page in a capture run, by its English name (`slides`, `phone-remote`, `ai-assistants`…), or a service's own page (`voxlive`, `canva`, `songbooks`, `timelychurch`; `voxlive-end`, `canva-end` or `timelychurch-end` scrolled to its end), or Slides scrolled on to In your window with Interface size (`interface-size`), or Phone remote with Port and certificate folded out (`remote-more`), or Keys scrolled on to Always the same (`keys-fixed`), or Slides with the window of the main theme's end mark open (`end-look`), or AI assistants scrolled on to its tiles (`mcp-tiles`), to Other apps opened (`mcp-apps`) or to What gets copied opened (`mcp-copied`), or as a made-up picture of Full control that is drawn and gives no assistant anything (`mcp-full-ask`: its question open; `mcp-full`: on, with an assistant connected; `mcp-revoked`: just taken back; `mcp-notice`: the home window with its notice in the open list and Stop assistants in the top bar), or Song files with Find songs' Find pressed (`find-songs`), and Import pressed too once it has found (`find-songs-import`), or Stop once it has found two (`find-songs-stop`, with `SOFTPRESENTER_FIND_SONGS_SLOW` so it hasn't ended first), or the songs of the first source to choose from, one unticked (`find-songs-choose`), or before a search with a folder added to where it looks (`find-songs-folder`, a folder named Worship songs), or About with the Report a Problem or Ask for Something window open over it (`report`), at a kind (`report-idea`, `report-integration`) or with made-up words and a made-up computer in a state (`report-see`, `-bare`, `-filled`, `-sending`, `-sent`, `-failed`, `-refused`; nothing is sent and nothing of this computer's is read), or opened as a click opens it with See What's Sent showing what this computer and this copy's log really give (`report-live`; nothing is sent), or so with made-up words, sending once it has gathered, only to `SOFTPRESENTER_REQUEST_TEST_URL` (`report-live-send`), or About with the What's new window open over it (`whats-new`), scrolled to its end (`whats-new-end`), or About with the window of the safety copies open over it (`safety`), at the question before the newest one is put back (`safety-put-back`) or before going back to the last version (`safety-back`; `safety-back-data`: with the songs and settings put back too), or Screens with the Choose a Backdrop window open over it (`backdrop-choose`); Settings is shown in the captured main window |
| `SOFTPRESENTER_FIND_SONGS_HOME=<folder>` | The home folder a test copy's Find songs on this computer (Settings › Song files, `sp songs find`) looks in: its `Documents`, `Downloads`, `Desktop`, and `SoftProjector` for SoftProjector's folder. A test copy (quiet, its own data folder, or a capture) without it looks in no usual place, only in folders added, so it never reads the owner's folders. ProPresenter's libraries are looked for under it too: in `Documents`, and in `Library/Application Support` on a Mac or `AppData/Roaming` on Windows |
| `SOFTPRESENTER_FIND_SONGS_SLOW=<ms>` | In a test copy, each folder Find songs looks in, and each song its import reads, takes that many milliseconds longer, so a picture can catch the card looking and bringing songs in |
| `SOFTPRESENTER_FIND_SONGS_CLOUD=<words, by commas>` | In a test copy, Find songs takes a file whose name holds one of the words as only in the cloud, as iCloud Drive or OneDrive keeps one (nothing on this computer can make one), so a picture can show its rows for such files |
| `SOFTPRESENTER_FIND_SONGS_FAIL=<n>` | In a test copy, Find songs' search thread panics once it has listed n sources, so a picture can show a search that went wrong (the panic is caught, and logged as one) |
| `SOFTPRESENTER_CAPTURE_SETTINGS=1` | Capture the selected screen’s editor in Settings (`=shape`: scrolled to its LED wall card). Use `SOFTPRESENTER_CAPTURE_SIZE=1100x700` for the smallest main window |
| `SOFTPRESENTER_END_LOOK=MARK,SIZE,PLACE,COLOUR,UNDER` (as `•,120,bottom,ffc400,last`; any part may be left empty, and the last ones left off) | With `SOFTPRESENTER_DATA` set: the main theme draws the end of a song's mark with that look for the run (one of `* - ° • ● ▪ ■`, 40 to 160, `under` or `bottom`, six hex digits, `each` (a mark under each language's words, the usual) or `last` (the last words only)), to picture a last slide and the mark's window with it; nothing is saved unless the look is then changed in the window |
| `SOFTPRESENTER_KEYS_F_ROWS=1` (or `0`) | With `SOFTPRESENTER_DATA` set: Settings › Keys draws its table with the F rows, as off a Mac (or without them, as on one), so either system's page can be pictured on the other; the keys themselves go on as this system's do |
| `SOFTPRESENTER_ASSISTANTS_HOME=<folder>` | The home folder a test copy looks for assistant apps in (Settings › AI assistants, `sp mcp connect`): their settings files (`Library/Application Support/Claude/`, `.cursor/`, `.copilot/`, `.gemini/`, and `AppData/Roaming` for Windows' own) and their programs (`.local/bin/claude`, `.local/bin/codex`, `.grok/bin/grok`), and nowhere else, not the PATH. A test copy without it finds none, so it never reads or changes the owner's |
| `SOFTPRESENTER_LANGUAGE=<es\|ru\|uk\|de\|en>` | Stands in for the computer's language, so a test copy starts in that language (the app's own words, and the Bible view's reading language), unless the Language setting chose one; for captures and tests. Several separated by commas (`ru,uk,en`) stand in for the computer's preferred languages, its own first (the Bibles window lists Bibles in them first) |
| `SOFTPRESENTER_REPORTS_TEST_URL=http://127.0.0.1:<port>` | A test copy sends its anonymous reports to a server on this computer (the reports Worker run locally), as a person's own copy sends them to the project's: the one-time notice is shown, the first report goes a minute later, then one every fifteen minutes and one at quit. Honoured only together with `SOFTPRESENTER_DATA`, and only for `http://127.0.0.1` or `http://localhost`; with any other address the copy sends nowhere. `sp reports`, `reports show`, `reports on|off` drive it without a pointer; `SOFTPRESENTER_SETUP=ready` opens the setup at its Ready step, where the Reports line is (`ready-reports` with What the reports send opened) and `SOFTPRESENTER_CAPTURE_PREFERENCES=reports-sent` Settings › About with it opened |
| `SOFTPRESENTER_REQUEST_TEST_URL=http://127.0.0.1:<port>` | A test copy's Report a Problem or Ask for Something window (Settings' Report or Request…, About's row, Integrations' last card) sends to a server on this computer (the reports Worker run locally, `POST /v1/request`) instead of saying that a test copy sends nothing. Honoured only together with `SOFTPRESENTER_DATA`, and only for `http://127.0.0.1` or `http://localhost`; with any other address the copy sends nowhere |
| `SOFTPRESENTER_UPDATES_SHOW=<state>` | In a test copy (with `SOFTPRESENTER_DATA`), Settings › About's Updates row is shown in that state, for pictures of states no check on this computer reaches: `never`, `checking`, `newest`, `found`, `check-failed`, `check-blocked`; a newer version offered as its page to a copy that can't update itself: `found-move` (a Mac copy in Downloads), `found-admin`, `found-package`, `found-package-off` (the Linux package with its updates turned off), `found-source`; the public updater's `public-downloading`, `public-ready`, `public-agreed`, `public-agreed-live` (a song and a picture on screen), `public-agreed-ask` (and Update and Restart pressed: the row asks), `public-refused`, `public-older`, `public-copying` (the songs and settings being copied first), `public-not-copied` (they couldn't be), `public-went-back` (ready again, after going back from it); and those of a development build's updater: `downloading`, `ready`, `ready-live` (a song and a picture on screen), `ready-ask` (the row asking), `failed`, `blocked`, `refused`, `cancelled`. Nothing is asked of the network, and Cancel, Update and Restart, Clear and Restart, Update When I Quit and Don't Update do nothing |
| `SOFTPRESENTER_SAFETY_SHOW=<state>` | In a test copy (with `SOFTPRESENTER_DATA`), Settings › About's safety copies and Go back to the last version are made up, for pictures: `some` (four copies, and 1.1.0 to go back to), `live` (a song on the screens), `none`, `downloading`, `copying`, `not-copied`, `failed`, `system` (the Linux package's command) `page` (a copy that can't replace itself), `said` (the notices after a copy was put back, and while one is made at quit) and `quitting` (the window as while a quit waits for the copy, until Quit is chosen: that notice alone, the keys and the pointer do nothing, and `sp` and the phone page are told "SoftPresenter is closing."). The keys do nothing |
| `SOFTPRESENTER_UPDATES_AGREE=1` | In a test copy, the public updater gives the yes Update When I Quit gives as soon as a version is downloaded and checked, so a test on a machine nobody sits at sees it go in at quit (with `SOFTPRESENTER_RELEASES_URL`, then `softpresenter ctl update check` and `softpresenter ctl menu Quit`). `=restart` presses Update and Restart instead: the copy quits by itself once the screens are clear, and the new version starts again with the same settings. `=restart-open` does the same, but on a Mac the new version is opened as a Mac app is (`open`, with the copy's settings passed along), the ending every other copy gets. Every check before it and at quit is the same: the keys built into the app, the size, the SHA-256 and the system's signature |
| `SOFTPRESENTER_FULL_CONTROL_TEST=1` | In a test copy of a build with debug assertions (what `cargo test` builds; never a release or a development build), Settings › AI assistants' Full control question is answered Give full control as the copy starts, for the agent contract's tests of what an assistant's session may do under it (a test has no pointer to click with). It is kept for the copy's next start, as Full control chosen in the window is (in the copy's own data folder). Everywhere else the question's key, clicked with the pointer, is the one way |
| `SOFTPRESENTER_COMPUTER_TEST=<word>` | In a test copy, the word stands in for the system's own id for this computer, which a kept choice of Full control is tied to (`mcp::this_computer`): the agent contract's tests start a copy as one computer and then as another |
| `SOFTPRESENTER_CONFIRM_SECONDS=<1–600>` | In a test copy, an AI assistant's question in the window (a command that can't be undone, or a change to the screens while Live lock is on: `mcp::confirm`) is good for this many seconds instead of two minutes (one for Live lock's), for the agent contract's test of a question running out |
| `SOFTPRESENTER_WEB_TEST_HOSTS=<name>=<address>[!],…` | In a test copy on Windows or Linux, the web boxes' proxy takes these names as standing for these addresses instead of asking the network (`outside.test=127.0.0.1!,rebind.test=127.0.0.1`), for the block's probe (`examples/web_probe.rs`): a name ending in `!` stands for a site on the internet although its address is on this computer; one without is a public-looking name for a local address, refused as any other. On Linux the probe's certificate is trusted for these names only. Names that are addresses or local names (`localhost`, `.local`) are left out |
| `SOFTPRESENTER_WEB_TEST_CERTIFICATE=<file.pem>` | In a test copy on Linux, the web boxes trust this certificate for the names in `SOFTPRESENTER_WEB_TEST_HOSTS` only (the probe writes it into its data folder as `web-test-certificate.pem`) |
| `SOFTPRESENTER_REGION=<DE>` | Stands in for the computer's region (a country's two-letter code), which decides whether anonymous reports start on or off (off in the EU, the EEA and the UK): a test copy then starts as a computer there does |
| `SOFTPRESENTER_READY_SHOW=<state>` | In a test copy (with `SOFTPRESENTER_DATA`), the window of "Ready for the service?" opens as the copy starts, with a made-up report, for pictures: `good`, `good-but` (some things couldn't be checked), `few`, `many`, `changed` (the few, taken back), `checking` or `stopped`. |
| `SOFTPRESENTER_MOVE_OFFER=ask` (or `move`, `later`, `never`) | On a Mac, a test copy offers to move itself into the Applications folder as a person's copy does when it runs from anywhere else (`move_app.rs`); with `move`, `later` or `never` the offer is answered so (Move to Applications, Not Now, Don't Ask Again) a second after it first shows, for a test without a pointer. The log says each step (`[applications]`). Without it a test copy never offers |
| `SOFTPRESENTER_APPLICATIONS=<folder>[\|<folder>]` | In a test copy, the first folder stands in for the Mac's Applications folder and the second (else `~/Applications`) for the account's own: where the offer moves the app to, and where a copy counts as installed. So a test never writes in `/Applications`, where the owner's own copy may be |
| `SOFTPRESENTER_HIDE_NDI=1` | Behave as on a computer without NDI installed |
| `SOFTPRESENTER_VIDEO_BEHIND=<n>` | A test copy takes the screens to show only n of a playing video's pictures a second: the operator is told that this computer doesn't keep up with it, after 20 seconds of play |
| `SOFTPRESENTER_COUNT_PLAYERS=1` | On a Mac, a test copy's log says (`[video] Testing aid:`), as each of the system's video players is made, how many have been made and how many of those are still in memory, to see that a player goes once its video has |
| `SOFTPRESENTER_COUNT_AUTORELEASED=1` | On a Mac, a test copy's screens' thread leaves an object in its autorelease pool each time it looks for a video's picture, and the log says (`[output] Testing aid:`), every hundred looks, how many of them are still in memory: a few, unless nothing empties the pool |
| `SOFTPRESENTER_SYSTEM_SAYS_PLAYS=1` | On a Mac, a test copy takes the system to say of every MP4 and MOV that its player can play it, so one it can't is opened with that player and gives no picture: FFmpeg then takes over at `SOFTPRESENTER_VIDEO_WAIT` |
| `SOFTPRESENTER_NO_AV1=1` | A test copy behaves as on a computer whose graphics chip can't decode AV1: on a Mac the system's player says it can't play any video, and FFmpeg has only its own AV1 decoder, which needs the chip |
| `SOFTPRESENTER_DECODE_SPEED="Name.mp4=0.7"` | A test copy takes that file to decode at so many times the speed it plays at (several apart by commas), in place of measuring it, for the notice that a video may stutter |
| `SOFTPRESENTER_HIDE_FFMPEG=1` | A test copy behaves as on a computer without FFmpeg: no video is opened with it, so on a Mac only what the system plays is played |
| `SOFTPRESENTER_FFMPEG_KILLED=<part of a name>` | Not on Windows: the system ends each FFmpeg asked what a video with that in its name is, or for its still, until the file named by `SOFTPRESENTER_FFMPEG_KILLED_UNTIL` is there |
| `SOFTPRESENTER_NDI_FOUND=<name>\|<name>…` | In a test copy, the NDI sources found on the network are these names, separated by `\|`, without looking for sources or opening receivers, so the choosers of a source offer them (set and empty: none are found) |
| `SOFTPRESENTER_NDI_SDK_URL=http://127.0.0.1:<port>/<file>` | A test copy's Install NDI downloads a made-up NDI SDK for Linux from a server on this computer instead of NDI's, and installs the Linux way on any system, so the whole flow (download, licence, install, Check for Updates, Install Update, Remove) can be tried without NDI's server. Honoured only together with `SOFTPRESENTER_DATA`, and only for `http://127.0.0.1` or `http://localhost`; with any other address the switch is ignored |
| `SOFTPRESENTER_NDI_FETCH_BY_ITSELF=1` | A test copy fetches and installs NDI by itself where a person's copy does (`ndi_download.rs`): on a Mac before macOS 13, from NDI's own server, as soon as an NDI screen or an NDI source on screen wants NDI and none is found. Without it a test copy never does. Honoured only together with `SOFTPRESENTER_DATA` |
| `SOFTPRESENTER_NDI_DEMO=<state>` | Shows the Install NDI window over the home window in a made-up state, for a picture: `install`, `downloading`, `licence`, `licencelink` (the Mac's step), `installing`, `done`, `update-done`, `fail-network`, `fail-blocked`, `fail-disk`, `fail-file`, `fail-closed`. `SOFTPRESENTER_CAPTURE_PREFERENCES=ndi` opens NDI's page in Settings, and `ndi-<state>` that page in a state (those, and `none`, `installed`, `newer`, `updating`, `updatefail`, `updated`; and Windows with a song and a picture on screen: `held` and `heldnewer` (Install NDI and Install Update, as ever), `helddownloaded` (an update downloaded, Install saying what is up), `heldask` (that Install pressed: the row asks), `heldwindow` (the first install's download waiting in the window)). Nothing is downloaded or installed. Only with `SOFTPRESENTER_DATA` |
| `SOFTPRESENTER_SLOW_PAGES=<ms>` | Each page of a PDF being made into slides takes that many milliseconds longer, to try a quit part way through (the pictures are drawn at the next start) or to see "Page N…" |
| `SOFTPRESENTER_SHORT_PICTURES=<times>:<part of a name>` | The media bin's readers find no memory the first so many times they read a file with that in its name, as a computer that hasn't it just then: to see that it is waited for and tried again. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_PICTURES_TOGETHER=<how many>:<part of a name>` | The media bin's readers hand over what they read of files with that in their names only once there is that much of it, all at once: to see several refused in one look. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_SLOW_PICTURES=<ms>:<part of a name>` | Each file with that in its name answers the media bin's readers that many milliseconds later, as one on a drive that is slow or gone: to see what the screens show, and what commands answer, until it has been read. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_SLOW_PICTURES_UNTIL=<file>` | With `SOFTPRESENTER_SLOW_PICTURES`, those files answer as soon as this one is there, and after its milliseconds at the latest: so a test says when, however slowly the copy started. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_SLOW_FULL_PICTURES=<ms>:<part of a name>` | As `SOFTPRESENTER_SLOW_PICTURES`, for each reading of such a file at the screens' size, by whichever reader, with its small copy read as ever: to see a media playlist come to a picture whose file has stopped answering. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_SONGBOOK_FILE=<file>` | Every free songbook is taken from this file instead of being downloaded, and what came isn't checked, so a test can install one. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_LARGEST_SONG=<bytes>` | A song (a presentation) whose file would be larger than this is too large to save, in place of 64 MB, and one another program made may be half of it when it is imported (`whole_file::largest_song`): to see that it is said and the last good file is kept, without making one that large. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_SLOW_SONGS=<ms>` | An import takes its songs into the library one a pass, that many milliseconds apart (`coming_in.rs`), so a test can do something else, or quit, while they come in. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_SLOW_FILES=<ms>` | Each time a media file is read, measured, compared or copied takes that many milliseconds longer, on whatever thread it is done, as on a slow or far-away drive: to see that the window and `sp` go on meanwhile. (None of that belongs on the window's thread: `bringing.rs`. When it is done there all the same the log says so, with or without this: "file work on the window's thread".) Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_OTHER_DRIVE=<folder>` | A picture or video in that folder counts as on a stick: added to the media bin, it is copied into the library by itself (`library_copies.rs`, `drives.rs`). To try that with no stick. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_SLOW_WRITES=<ms>` | Each file the library's writer writes (a song, the playlists, the libraries, the media bin), and each song copied before a song pack replaces it, takes that many milliseconds longer, as on a computer whose disk or virus scanner is slow (Windows Defender looks at every new file): to see that a big import never holds up the window or `sp`, and that quitting waits until every file is written. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_TRASH_REFUSES=1` | The Trash takes no file, saying so in the words a Mac does ("couldn't be moved to the trash because you don't have permission to access it"), to see what becomes then of a song, a songbook or a Bible removed, and of what the daily tidy finds (`put_away.rs`). Themes are erased, never put in the Trash. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_STANDS_STILL=<name>,<name>…` | The saves of these settings files stand still until there is a file named `answers` in the data folder (`outputs`, `sources`, `mixer`, `mirror`: those a `gear::here::Saver` writes), and so do the library's writer at a song (`songs`) the try a quit makes to write in the library (`room`), the copying again of songs a pack goes over that were changed meanwhile (`copies`) and the clearing away of old backdrops as the app ends (`backdrops`), as in a network folder that doesn't answer: to see that a quit closes the screens first, and loses nothing. Only with `SOFTPRESENTER_DATA` set |
| `SOFTPRESENTER_HIDE_PICTURE_APPS=1` | Behave as on a Mac where no app can open a presentation to draw it: a presentation to come in as pictures (any but a `.pptx`, or a `.pptx` chosen as pictures) is refused, and the notices and New Slides' cards say why |
| `SOFTPRESENTER_PRETEND_PICTURE_APPS=<folder>` | Behave as on a computer whose apps can draw every kind of presentation, on any system: no app is asked, and the pictures in that folder are what "the app" drew of whatever file was chosen |
| `SOFTPRESENTER_ONLY_PICTURE_APP=<bundle id>` | On a Mac with both apps of one name that export presentations, ask only the one with this id (see `Program::exporter_id` in `convert.rs`), and no other app: for trying each of them |
| `SOFTPRESENTER_VIDEO_COPY=1` | Videos the system plays reach the GPU as copies of their pixels, as on a computer where they can't go as the decoder's own memory (to compare the two ways) |
| `SOFTPRESENTER_VIDEO_PLANES=nv12` | On a Room box whose display shows pictures in three planes (a Raspberry Pi 5), the videos FFmpeg decodes on the processor are read into the display's memory in two planes (NV12), converted and copied by FFmpeg, as before, instead of in the three planes they are decoded in (to compare the two ways, or go back with no new build). Works in any copy |
| `SOFTPRESENTER_VIDEO_OPEN_SLOW=<ms>` | Every video FFmpeg plays takes that many milliseconds longer to open, before FFmpeg is asked what the video is, as on a computer where starting FFmpeg's programs is slow (a virus scanner reading them, a processor kept busy); on a Mac, so does reading the file of every video the system's player opens (an MP4 or MOV), as when macOS keeps it waiting on a question about the Documents folder nobody has answered: to see that the window, `sp` and the screens never wait for a video to open. `<ms>@<words>` holds back only a file whose name holds the words (a followed folder's new file that never starts, while the video before it plays). The log's `[video] opened …` line says how long was held back |
| `SOFTPRESENTER_AUDIO_OPEN_SLOW=<ms>` | Every audio track takes that many milliseconds longer to open, on its own thread, as on a computer whose disk or virus scanner is slow: to see that the window and other commands go on while `audio play` (or `audio next`, `audio previous`) waits, as it always has, up to five seconds to say whether the track plays |
| `SOFTPRESENTER_VIDEO_WAIT=<ms>` | The screens keep what they showed for at most that many milliseconds while a new video's first picture is still to come, instead of 10 seconds (`video_wait.rs`). The Mac's player and Linux DRM decoding get the same time before playback tries another decoder. At the limit the screens go on, the operator is told once, and a picture that comes later still goes on screen and takes the notice back |
| `SOFTPRESENTER_VIDEO_HWACCEL=off` (or, in a test copy, `cuda`, `vaapi`, with a device after a colon: `cuda:0`, `vaapi:/dev/dri/renderD128`) | On Linux: `off`, in any copy, has FFmpeg decode every video on the processor, instead of with the computer's own decoder (DRM for HEVC where the kernel has one, as on a Raspberry Pi 5; on a Room box's planes, a Raspberry Pi 4's own H.264 decoder) or the decoder of the graphics that draw for the videos it pays for (NVIDIA's through CUDA, Intel's and AMD's through VA-API on their own render node; larger than 1080p, and AV1). In a test copy, a decoder named is asked for every video and still, whatever draws, on that device: to measure it against the processor, or, with a device that isn't there, to see a decoder that can't be set up fall back (the video plays on the processor, and later videos aren't asked for it again). The log's `[video]` line at start says what was chosen |
| `SOFTPRESENTER_VIDEO_RGBA=1` | The video FFmpeg plays behind the words comes as RGBA pixels FFmpeg converts on the processor, as before, instead of as planes the GPU turns into colours (to compare the two ways, or go back with no new build) |
| `SOFTPRESENTER_NDI_LOSE=<n>` or `<n>@<place>` | The next n NDI pictures somebody is watching for count as lost on their way back from the GPU (with a place, only that picture of each drawing: 1 is the first) |
| `SOFTPRESENTER_NDI_NEVER_BACK=<n>` or `<n>:held` | Nothing is ever said of the next n NDI pictures copied back from the GPU for a source somebody is watching, though the copies are made: the answer is taken and dropped, as the graphics library does when a window's surface is set up while another thread hands the GPU work (with `:held`, kept for good and never given, to see the two-second limit). The pictures must still go out, and the ones after them; the log says each (`[output] Testing aid:`), and what became of it |
| `SOFTPRESENTER_NDI_SAMPLE=<x>,<y>,<w>,<h>` (or several, with `;` between) | The log says of every picture handed to an NDI source or a DeckLink output how bright each of those parts of it is, in NDI's pixels (1920 × 1080): the mean of its red, green and blue, 0 to 255, in a line `[output] Testing aid: the NDI picture of the stage screen <id> is <mean> <mean>…` (or `audience screen`). A test reads there what a screen was sent, picture by picture, through a fade |
| `SOFTPRESENTER_NDI=<name>` | Also send over NDI under this name, this run only |
| `SOFTPRESENTER_PRETEND_NDI=1` (or a number of seconds) | Every NDI source sends to a stand-in instead of NDI, in a quiet run too and on a computer without NDI: it always has one receiver, takes each picture at the source's rate as NDI's own pacing does, and sends nothing anywhere. With a number, each source says in the log how its pictures went out every that many seconds instead of every minute. With `SOFTPRESENTER_NDI=<name>`, a test has a watched NDI screen whose timing it can read |
| `SOFTPRESENTER_NDI_WATCH=<name>` or `<name>:<seconds>` (for `cargo test -p sp-ndi -- --ignored --nocapture a_named_source`) | That test watches the NDI source on the network whose name holds this, as a receiver does, for that many seconds (20 without), and says how its pictures arrived: how many, how many of them new, and the waits between them |
| `SOFTPRESENTER_MIRROR_PORT=<n>` | The port a quiet run's `softpresenter-mirror` listens on (any free one without it), so a test sender knows where to connect. A quiet run's helper listens on 127.0.0.1 only and never announces itself, whatever this says |
| `SOFTPRESENTER_MIRROR_HELPER=<program>` | A test copy starts this program in place of `softpresenter-mirror`: a test's stand-in, which says and sends what the test gives it, so what the app does with a device is tested without one |
| `SOFTPRESENTER_MIRROR_MODEL=<model>` | `softpresenter-mirror` says it is this model instead of its own (`SoftPresenter1,1`), to find out with a real phone whether a name of our own is accepted. Only the owner decides whether a build may ever say another model |
| `SOFTPRESENTER_MIRROR_ANNOUNCE=system` | On a Mac, `softpresenter-mirror` announces itself through the system's own Bonjour (the `dns-sd` tool) instead of its own responder, to find out with a real phone which is seen more reliably. Never in a quiet run, which announces nothing |
| `SOFTPRESENTER_MIRROR_H264_ONLY=1` | `softpresenter-mirror` leaves out the feature bit that lets a sender choose HEVC, to tell a codec problem from a protocol one |
| `SOFTPRESENTER_HIDE_DECKLINK=1` | Behave as on a computer without Desktop Video (the DeckLink driver) |
| `SOFTPRESENTER_PRETEND_CAPTURE=<name>\|<name>` | List made-up cameras and capture cards by name as video inputs; each sends a moving pattern, 1280 × 720 at 30 a second. While a file `<name>.unplugged`, `<name>.in-use`, `<name>.refused` or `<name>.no-signal` is in the data folder's `pretend-capture/`, that device is taken out, held by another program, not allowed, or open with nothing coming. A file `access` there stands for the person's answer to the system's question about all of them: `not-asked`, `asking`, `refused`, `restricted` or `allowed`, read at each look |
| `SOFTPRESENTER_CAPTURE_ALLOW=<name>\|<name>` | The cameras and capture cards of this computer a test copy may list and open, by their exact names. Without it a test copy, and any quiet run, lists and opens none: a camera can see a room |
| `SOFTPRESENTER_CAPTURE_PREFERENCES=atem\|mixer\|streamdeck` | Settings › Integrations with the switcher's, the mixer's or the Stream Decks' page open as it stands (`-end`: scrolled to its end; `integrations-end`: the list of services at its last cards). In a test copy (with `SOFTPRESENTER_DATA`), a made-up state for a picture, in which nothing is connected to and no key or field sends anything (`studio_cards::staged`): `integrations-studio` (the list with all three in use), `atem-connected`, `atem-problems`, `atem-full`, `mixer-connected`, `mixer-taken`, `streamdeck-off`. For a deck in use, give the copy `SOFTPRESENTER_PRETEND_STREAMDECK` and capture `streamdeck` |
| `SOFTPRESENTER_PRETEND_STREAMDECK=<folder>` | Give a test copy a made-up Stream Deck XL: each key's picture is written into the folder as the deck would be sent it (`key-00.jpg` to `key-31.jpg`, turned half round as an XL wants them), its brightness as the file `brightness`, and a file `press` put there holding a key's number (from 1) presses that key. No real deck is looked for |
| `SOFTPRESENTER_STREAMDECK_ALLOW=1` | A test copy may open the Stream Decks plugged into this computer (Linux). Without it a test copy, and any quiet run, opens none: the keys of a deck in use would change under someone's fingers |
| `SOFTPRESENTER_PRETEND_DECKLINK=1` | List made-up DeckLink devices ("Pretend DeckLink (1)"…) in place of real ones; what they are sent goes nowhere |
| `SOFTPRESENTER_PRETEND_DECKLINK_STALL=<s>` | Each pretend DeckLink card stops taking frames that many seconds after it starts, as a card taken away does |

There are more, each beside the code that reads it with a `// Testing aid:` comment. List them
all with:

    git grep -ohE 'SOFTPRESENTER_[A-Z_]+' crates | sort -u

A new switch gets the same `// Testing aid:` comment, a `Testing aid:` line in its commit
message, and a place in one of `testing_aids.rs`'s lists (`testing_aids::every_switch_is_sorted`
fails until it has one); one that works only in a test copy is read through
`testing_aids::var` (in another crate, its own `testing_aid`).

## End-to-end tests

`crates/sp-app/tests/e2e.rs` starts the app Cargo built as a quiet test copy and drives it
through `sp`, as a script would: songs, slides and the six clears, a Bible passage, a picture
behind the words, a playlist, audio, a 300-song import on a slow disk, Remote Control's sign-in,
snapshot and sign-out over HTTPS, Check for Updates against a stand-in on this computer, and a
`--capture-home` picture. It runs with `cargo test`, in about half a minute on a Mac. The
automatic checks run it on all three systems with cargo-nextest, apart from the other tests and
one test at a time (`--no-capture`: the harness's one-copy-at-a-time lock holds within one
process, and nextest gives each test a process of its own). One test alone:

    cargo test -p sp-app --test e2e remote_control -- --nocapture

- **Its own copy, always quit.** Each test starts a copy of its own, with
  `SOFTPRESENTER_QUIET=1`, `SOFTPRESENTER_DATA` and `SOFTPRESENTER_CONTROL_SOCKET` in a
  temporary folder named `spe2e-<process>-<n>` (under `/tmp` on a Mac and Linux), and every other
  `SOFTPRESENTER_*` variable taken out of its environment and `sp`'s, so it never reaches the
  owner's library, log or socket. Copies run one at a time. When a test ends, passed or failed,
  its guard sends `menu Quit` through the copy's own socket and kills the copy if it hasn't gone
  30 seconds later. A failed test keeps its folder (the copy's log, standard output and error),
  and says where.
- **What a quit is checked for:** exit code 0, no `[crash]`, `panicked` or `Graphics error` in
  the log or on the standard error, no reply to `sp` left unwritten, and the socket gone.
- **Is it right, or is it fast?** Never both by one limit.
  - *Right*: wait for the thing itself with the one wait (`tests/waiting/mod.rs`), whose limit is
    generous and only ends a test whose thing never comes. No fixed sleep before looking for something
    that is to come; one is right only where nothing may happen meanwhile.
  - *Fast*: hold the app to a time through `judge_speed`, in a test named in `tests/speed-tests.txt`. On
    GitHub, whose computers are shared and draw in software, the time is only told, as a notice, and the
    test checks all else; everywhere else it is judged, with nothing to set (`SOFTPRESENTER_JUDGE_SPEED`,
    read by the tests, never by the app: `1` judges on GitHub too, `0` nowhere). Before a release the
    list runs on a quiet computer, once with its graphics card and once drawing in software, by
    `scripts/speed-tests.sh E2E_PROGRAM`. A test that says itself what a computer lacks is named there as
    not judged, without failing the run; each name on the list must have been judged on at least one
    computer of each kind, graphics card and software (the slow track's needs a sound output).
    A whole run that draws in software sets `SOFTPRESENTER_JUDGE_SPEED=0`, and this script runs after it,
    alone, with a verdict of its own; a whole run on a real graphics card judges as it goes.
    A limit that is not kept is the app's fault to mend, not a limit to raise.
- **Skipped, out loud:** `SOFTPRESENTER_E2E=off` (or `off (why)`) skips them all, as does a Linux computer with
  no display; a part a computer can't do (sound, with no sound output) is skipped with the
  reason printed, and as a notice on a GitHub run.
  On GitHub (`GITHUB_ACTIONS`) only a chosen skip passes (`SOFTPRESENTER_E2E=off (why)`): a
  Linux job that lost its display fails, and so does a missing FFmpeg in sp-video's tests on
  the Linux job, which installs it.
- **Switches it uses:** `SOFTPRESENTER_SLOW_WRITES` (the import), `SOFTPRESENTER_SLOW_REPLIES` (each
  reply to `sp` written late, to see `menu Quit` still answered), `SOFTPRESENTER_RELEASES_URL`
  (the updates stand-in), `SOFTPRESENTER_VIDEO_OPEN_SLOW` (a video slow to open, which must hold
  up neither `sp` nor the window), `SOFTPRESENTER_AUDIO_OPEN_SLOW` (a track slow to open, whose
  `audio play` must hold up neither other commands nor the window),
  `SOFTPRESENTER_SONGBOOK_LOOK_UNTIL` (what is done while a songbook being removed is looked
  through), `SOFTPRESENTER_VIDEO_WAIT`
  (the screens' wait for a video's first picture, shortened), `SOFTPRESENTER_COUNT_PLAYERS`
  (the system's video players still in memory, on a Mac), `SOFTPRESENTER_COUNT_AUTORELEASED`
  (what the screens' thread was handed to be let go of later, on a Mac), `SOFTPRESENTER_SLOW_DRAWING` (each
  drawing of the window held back, so a change must reach a phone page without waiting for it,
  on every computer), `SOFTPRESENTER_SLOW_GL_PIPELINES` and `SOFTPRESENTER_PAINTERS_TOGETHER`
  (on Windows, with `WGPU_BACKEND=gl`: the start's painters made through one OpenGL context
  with a driver slow to compile, one after the other, each way round, and at once; skipped
  only where the start says no graphics device could be used, or that the home window's
  surface couldn't be made because no backend had started, wgpu's own words for it: any other
  reason fails), `SOFTPRESENTER_LANGUAGE=en`.
- **On our own Windows PCs** set `SOFTPRESENTER_E2E_REQUIRE_GL=1` (read by the tests, never by
  the app): OpenGL works there, so every OpenGL test that would skip fails instead.
- **On a Wayland desktop that shows one window at a time** (`cage`) set
  `SOFTPRESENTER_E2E_ONE_WINDOW_SHOWN=1` (read by the tests, never by the app): the test of a
  window the desktop shows nowhere runs there, fails where there is no Wayland desktop, and is
  skipped without it.
- **On another computer** (the Mac's Intel build on an Intel Mac, which this Mac can't run):
  build the tests without running them (`cargo test --release --target x86_64-apple-darwin -p
  sp-app --test e2e --no-run` prints the test program's path), copy that program and the app
  there, and run it with `SOFTPRESENTER_E2E_APP=<the app's program>` (instead of the one Cargo
  built, whose path is this Mac's) and `SOFTPRESENTER_E2E_FOLDER=<a folder of its own>` (for the
  tests' folders, instead of `/tmp`).
- **The tests need a graphics device,** as the app does. CI gives them one: Metal on the Mac,
  WARP (DirectX 12 in software) on Windows, and on Linux Mesa's software Vulkan under `xvfb-run`.
- **To draw with WARP on a PC that has a graphics card** (as a PC with no graphics driver
  does), set wgpu's own `WGPU_BACKEND=dx12` and `WGPU_ADAPTER_NAME=Microsoft Basic Render Driver`
  for a test copy. The log's `[gpu]` line then ends "software graphics: pictures are worked out
  on the processor": the painters run the renderer's early stages themselves there
  (`sp_render::early_stages_on_processor`), because WARP faults on one of them.

## Rules

- **`unsafe` code** is allowed only in `sp-video`'s macOS modules (`mac` for videos and
  pictures, with its `gpu` part that hands a decoded picture's memory to wgpu through wgpu's
  Metal interface, its `cover` part that puts a screen's window on its display and listens for
  the displays changing, its `drag` part that reads the system's drag pasteboard as file URLs,
  for a file dragged out of another program's own folder, and its `output` part that plays
  silence on the sound output for a moment (Core Audio) to see that it runs before a video with
  sound is made, or an audio track first opens the output; `mac` also puts the stall watch's block on the main queue (`dispatch_async_f`),
  `web_mac` for web pages), `sp-video`'s
  `web_windows` module (WebView2, Windows Composition and D3D11 frame capture), its Linux
  `web_linux` module (destroying a web page's GTK offscreen window), `sp-ndi`'s
  `runtime` module (including macOS SystemConfiguration interface types for the NDI network
  notice), `sp-capture`'s `windows` module (cameras and capture cards through Media Foundation,
  whose functions its `media_foundation` part looks up when one is asked for, never linked:
  Windows' N editions don't have them) and its `mac` module (AVFoundation),
  `sp-winapi`'s `windows` module (the few Windows calls the
  app needs: joining the console a command was typed in, asking a monitor for its work area,
  renaming a file into place written through to the disk, hearing on the operator's window that
  Windows is ending the session or an installer asks the app to close (subclassing it, so the app
  saves before Windows is answered) and telling Windows why it waits, the reason its shut-down
  screen shows (`ShutdownBlockReasonCreate` and `ShutdownBlockReasonDestroy`),
  a small window of Windows' own kind saying the app is starting while the app's isn't up yet
  (`sign`), asking Windows the names the monitors give themselves and the country the user's location is set to, reading how much processor time and
  memory the app, the programs it started and the computer use (its `stats` part, for the
  anonymous reports, and when a run of the program began, for the command line's timing line), putting a folder on the user's PATH and
  taking it off again, reading a text an installed program noted of itself for every user (where NDI's uninstaller is), reading how the user has Windows write the time (their own `Control Panel\International` settings, for the clock) and the languages they chose (`Control Panel\International\User Profile`, for the app's first language), holding a named mutex that keeps the app to one copy per data folder,
  letting the copy running come to the front when another start asks and asking Windows the
  user's display languages for the message such a start shows when that copy doesn't answer, for the app's file windows, setting up OLE on the thread that shows one, bringing it back to the front and giving the operator's window the front back when it closes, asking Windows to keep the display on and the computer awake while the screens are on (a power request: `PowerCreateRequest`, `PowerSetRequest` and `PowerClearRequest`), reading whether the speakers are muted and how loud they are set (its `speakers` part: `IAudioEndpointVolume`, only read),
  asking Windows not to slow the app down while another program is in front (`SetProcessInformation` with `ProcessPowerThrottling`),
  listing IPv4 network adapters and identifying physical hardware (`GetAdaptersAddresses` and
  `GetIfEntry2`, using `Win32_NetworkManagement_IpHelper`, `Win32_NetworkManagement_Ndis` and
  `Win32_Networking_WinSock`) for the NDI network notice,
  reading the timer's resolution for the log (`NtQueryTimerResolution`), holding the timer finer and letting it go again (`timeBeginPeriod` and `timeEndPeriod`), in its `security` part, reading and setting who owns and may open the
  control socket's folder, finding the user the app runs as and telling one sign-in from another
  (the token's `TokenStatistics`, so a start a shut-down cut short isn't taken for a crash), and, in its `credentials` part,
  reading, writing and removing the user's entries in Credential Manager, where keys are kept,
  and, in its `look` part, asking a file for the time it last changed in any way, for the packed copy
  of the songs (`GetFileInformationByHandleEx` and `GetFileInformationByHandle`, and
  `GetVolumeInformationByHandleW` for whether its disk keeps such times),
  and, for the updater, waiting for a process to end (`OpenProcess` and `WaitForSingleObject`),
  setting the version and size the installer's entry in Installed apps shows (`RegOpenKeyExW`,
  `RegSetValueExW` and `RegCloseKey`, in a key the installer made under the user's own part of
  the registry), for Start when this computer starts reading Task Manager's mark on the app's
  own value under the user's `CurrentVersion\Run` key and removing that value or that mark, and
  only those (`RegGetValueW` and `RegDeleteKeyValueW`), in its `trust` part checking a program's Authenticode signature with revocation
  and reading its signer's name, key usages and chain (`WinVerifyTrust`,
  `WTHelperProvDataFromStateData`, `WTHelperGetProvSignerFromChain`,
  `WTHelperGetProvCertFromChain`, `CertGetNameStringW` and `CertGetEnhancedKeyUsage`) and a
  program's version resource (`GetFileVersionInfoSizeW`, `GetFileVersionInfoW` and
  `VerQueryValueW`), and making the updater load libraries from System32 only
  (`SetDefaultDllDirectories`)),
  `sp-kms`'s `v4l2` module (a Raspberry Pi's own video decoders, through V4L2: a Pi 4's for
  H.264, and a Pi 5's and 4's for HEVC; their ioctls, the media device's requests for HEVC,
  and mapping their buffers into the app; the owner agreed to that on 2026-12-16 for H.264
  and on 2026-12-19 for HEVC),
  its `stop_signal` module (`sigaction` only: the handler that hears the system tell the app to stop on a Mac and
  Linux, SIGTERM: it writes one byte to a socket, and nothing else is done inside the signal) and
  `sp-decklink`'s `ffi`
  module, and every block says why it is sound. `web_mac` also calls two web view settings outside Apple's published interface
  (window occlusion detection and the page background), only when the web view answers to them;
  the owner agreed to that on 2026-11-20. Anywhere else, find a safe way or ask the owner.
  The copy of Vello in `third_party/vello` is not a workspace crate and carries the one
  `unsafe` block Vello itself has (it creates the shader modules); changes made to it here
  add none. The copy of Fontique in `third_party/fontique` is not a workspace crate either and
  carries Fontique's own `unsafe` code (calls into the systems' font services, and mapping
  font files while it looks for fonts); changes made to it here removed two of its maps and
  added one, which maps only a font file nothing else can change (a Mac's read-only system
  volume, or a private copy left with no name) and says why it is sound. The owner agreed to
  carrying it, with `unsafe` code of its own, on 2026-11-21. The copy of smithay-clipboard in
  `third_party/smithay-clipboard` (the clipboard on Linux Wayland desktops, which also takes files
  dragged onto the window there) is not a workspace crate either and carries smithay-clipboard's
  own `unsafe` code (joining the window library's connection, and reading and writing the
  clipboard's pipes); changes made to it here add none. The owner agreed to carrying it, with
  `unsafe` code of its own, on 2026-11-26. The copies of naga and wgpu-hal in
  `third_party/naga` and `third_party/wgpu-hal` (two crates of wgpu, the graphics library, so
  that Intel's graphics on a Mac are sent compute shaders their compiler takes, and, in
  wgpu-hal, so that a thread drawing through OpenGL on Windows waits 6 seconds for the one
  context the threads share, not 1, as a slow driver's compile needs, tells the app of
  each wait over a second for the log, and never panics again while a panic unwinds it, and so
  that a window's picture over a second late through Vulkan on Windows is asked for again instead
  of the graphics device being taken for lost, wgpu's issue 9029, mended in its pull request 11000
  but in no release yet, and so that an Intel Mac's windows are each shown through a graphics queue
  of their own, where one picture could hold up the audience's next slide) are not workspace crates either; naga has no `unsafe` code, wgpu-hal carries its own throughout (calls
  into the systems' graphics), and changes made to them here add no `unsafe` code, but for one place: in wgpu-hal,
  DirectX 12's queue is waited for with a limit (`wait_for_present_queue_idle` and its `Idler`), so that a
  window's set-up can't hang a start on Windows. The owner agreed to that on 2026-12-28, and to
  carrying them, with wgpu-hal's `unsafe` code of its own, on 2026-11-28. wgpu has the fault as
  its issue 5827, with a fix proposed in its pull request 10731, and the short wait as its issue
  5299; the copies go when wgpu releases a fix for both, and the app's call for the long waits
  (`long_context_wait` in `main.rs`) goes with them. `sp-decklink`'s `ffi` module calls
  the DeckLink driver through SoftPresenter's own C++ bridge (`bridge/bridge.cpp`, compiled
  with the DeckLink SDK's headers in `third_party/decklink-sdk`), the same arrangement as NDI's;
  the owner agreed to that on 2026-11-21. The bridge never calls back into Rust, and its
  functions take only plain values and buffers with their lengths.
- **Live safety.** Nothing slow (reading files, decoding, network, waiting on NDI) runs on the
  thread that draws the screens. The audience must never see a freeze or the wrong slide because
  the operator's window was busy.
- **Clean room.** Behaviour familiar from other presentation software is fine. Their names,
  wording, names for features, icons, artwork and looks are not, anywhere: code, comments, the
  interface, file formats, commit messages, the README, issues and pull requests. Nothing comes
  from decompiling another product or from file formats extracted from one. One exception,
  agreed by the owner: the song importer reads ProPresenter 7 `.pro` documents using
  greyshirtguy's MIT-licensed definitions, and (asked for by the owner on 2026-11-21)
  `.proBundle` files, a ZIP of one or more `.pro` and the pictures and videos they show, whose
  layout was learnt from the MIT-licensed propresenter7-php-lib's notes and from the owner's
  own bundles; it may name ProPresenter as a plain fact where it says what it reads, and
  never writes those formats; since 23 December 2026 it also reads that program's playlists, from
  the same definitions
  ([docs/licences/song-documents.md](docs/licences/song-documents.md)); it may also say which of
  that program's libraries are there, from the names and times of folders and files alone (agreed by
  the owner on 23 December 2026), and never opens its database. A second, the same way:
  the song importer reads SoftProjector's song databases and songbooks, and the Bible importer
  its Bible files (`.spb`), whose layout was learnt from SoftProjector's GPL-3.0 source (table
  and column names, how a song's text is split, the lines of a Bible file); none of its code is
  used, and SoftProjector may be named where the importer says what it reads. SoftProjector's
  saved schedules (`.spsc`) are allowed as a source on the same terms, and so, agreed by the
  owner on 23 December 2026, are EasyWorship's song libraries (`Songs.db` and `SongWords.db`, and
  the older `Songs.DB` and `Songs.MB`, a Paradox table):
  their layout is learnt from public descriptions of the files and from open-source programs that
  read them, as facts, with none of their code or text. The newer databases are SQLite files, read by
  SoftPresenter's own reader
  (`crates/sp-model/src/sqlite_read.rs`), written from SQLite's published description of the
  file: no SQLite library is linked and no SQLite tool is run, on any system. For people
  switching over, the app and its help pages may name three programs, EasyWorship, ProPresenter
  and SoftProjector, only where they say what can be brought across from them (agreed by the owner
  on 23 December 2026); the README and the changelog say no more than such a fact ("imports songs
  from EasyWorship"), and beyond these and the programs whose song files are named below, no other
  presentation program is named anywhere. The owner also
  named a key layout after it (26 November 2026): Settings › Keys' Key layout is Standard or
  Like SoftProjector, for the people coming from it, who look for it by name. Beyond the songs
  above, the interface may name SoftProjector only for that layout (the switch, the line beside
  it and Reset to
  Defaults' hints, in every language), for the line beside Show a slide with's A Double-Click
  under it (the design session's wording, confirmed by the owner on 28 November 2026) and
  where the importers say what they read; the docs and
  the changelog may name it only where they describe that layout (Show a slide with, which
  follows it, too) or an import. SoftProjector
  is an open-source program (GPL-3.0), not one of the products the rule above
  keeps out, and none of its code, wording or artwork is used. The same goes, agreed by the
  owner on 2026-12-23, for the song files of OpenLP, Quelea and FreeShow, three more open-source
  programs (GPL-3.0): their layouts may be learnt from their public source, none of their code
  is used, and they may be named only where the importers say what they read, in the docs that
  describe an import and in the changelog. A third, agreed by the owner on 2026-11-24: `softpresenter-mirror`
  (`crates/sp-mirror`), the separate program that receives an iPhone, iPad or Mac screen,
  follows UxPlay's `lib/` (LGPL-2.1-or-later) and carries a Rust port of playfair (GPL-3.0),
  whose tables came from someone else's study of Apple's own program; it may name Apple,
  AirPlay and those projects as plain facts where it says what it does, and it keeps their
  notices ([docs/licences/screen-mirroring.md](docs/licences/screen-mirroring.md)). It stays a
  separate program: `sp-app` never depends on that crate, the crate depends on no `sp-*` crate,
  and SoftPresenter's additional permission for NDI and DeckLink does not extend to it. The
  interface calls the feature AirPlay (in every language; its switch says what it does, "Show an
  iPhone, iPad or Mac screen") and says, wherever it is switched on, that it is unofficial.
- **Content.** No song lyrics or Bible text that isn't public domain, in tests or anywhere else.
  Tests use text written for them.
- **Privacy.** No secrets, tokens, local paths (`/Users/…`), links to private sessions or
  documents, or personal details of real people.
- **Anonymous reports** ([PRIVACY.md](PRIVACY.md), [docs/anonymous-reports.md](docs/anonymous-reports.md)).
  A report is built only from the closed types in `crates/sp-app/src/reports/format.rs`: views,
  tools, events and what is on screen are codes the program made up, never words, and nothing
  that could hold a name (a title, a file, a display, a person) is ever put in one. A new field
  changes the server, the format's page, the fixtures and PRIVACY.md together. Text for a
  report is dropped when in doubt, never cleaned (`reports/scrub.rs`). Nothing is counted,
  written or sent before the person has been told, and a test copy never sends.
- **The Remote Control page** (what a phone, tablet or laptop opens) is made in
  [remote-page/](remote-page/README.md), and its README says how. Never edit the packed files in
  `crates/sp-app/src/remote/page/`: change `remote-page/src/`, run `python3 remote-page/bundle.py`,
  and commit both. `python3 remote-page/bundle.py --check`, which the automatic checks run, fails
  when they differ.
- **Third-party code.** Before linking anything new, read its licence and record it in
  `docs/licences/`, and in `NOTICE.md` if it ships with the app.
- **Tests that need a GPU** go in `crates/sp-render/tests/golden.rs`, which the automatic checks
  leave out, or are marked `#[ignore]` with the reason. The one exception is the
  [end-to-end tests](#end-to-end-tests), which compare no pictures and run everywhere.
- **The docs follow the code.** When what works changes, update
  [docs/features.md](docs/features.md) in the same commit (and the README's one-line overview
  if a whole area changes). When a planned feature is built, take it off
  [docs/roadmap.md](docs/roadmap.md).
- **So does the changelog.** Every change a church would notice adds one line under
  `## Unreleased` in [CHANGELOG.md](CHANGELOG.md), in the same commit (the first takes the place
  of "Nothing yet."), as one line, `- **Name.** One plain sentence.` and any detail, in its part:
  `### New` (something you couldn't do before), `### Better` (it worked, and now works or looks
  better) or `### Fixed` (it was wrong), in that order, below the one plain sentence under the
  heading that says what the version is about. Write it for the volunteer running the service:
  what changed for them, with no commit ids, code names or file names. A fix says what was
  wrong as they saw it ("Some looping videos froze on their last picture instead of going
  round; they loop now.").
  Internal work (tests, refactoring, testing aids, docs) adds no line. When a version is made,
  its heading takes the place of Unreleased (`## 0.9.0 — 27 November 2026`) and a new Unreleased,
  saying "Nothing yet.", goes on top.
- **Words.** British spelling (colour, licence, behaviour). Plain words in the interface, the
  way a church volunteer would say them.
- **Every control says what it does** (Quick Help, `crates/sp-app/src/quick_help.rs`). Every hover
  goes through `quick_help::Hint` on the control's `Response`: `.hint()` (what it does, shown while
  Quick Help is on), `.reason()` or `.greyed()` (why it is greyed, always shown), `.full_name()`
  (a name cut short, always shown), `.status()`, `.no_hint()` (no control: a background). egui's
  own `on_hover_text` is refused by a test. A new key, field, switch, tab, row or card gets one
  plain sentence saying what it does (never how to click it), in the `quickhelp` table unless its
  area already has one; a switch or key in a Settings row says its row's sentence.
  `quick_help::coverage::every_control_has_a_hint` draws the windows (the right column's tabs
  empty and filled, their cards folded out) and names any control that would show nothing with
  Quick Help on: a whole name alone, or a reason while the control isn't greyed, isn't enough.
  A new view, page, sheet or state adds its case there.
- **A test makes its files in `crate::test_folder::folder()`** (`crates/sp-app/src/test_folder.rs`, which
  another crate takes in with `#[path]`), never in `std::env::temp_dir()` itself: that folder is the test's
  own and goes when the test ends, also when it fails. A run that was killed leaves
  `sp-tests/<process>` in the temporary folder; after any other, `sp-tests` there is empty. A test in
  `testing_aids.rs` goes red where that folder is named itself, but for the few places it lists.
- **A test that names a port takes it from `test_ports::free()`** (`crates/sp-app/src/test_ports.rs`; the
  end-to-end tests have it too), whether something is to listen there or nothing. A port the system chose
  (port 0) and the test let go is given to a test beside it.

## Commits

Follow the commit standard in [CONTRIBUTING.md](CONTRIBUTING.md#commits). The three things that
matter most:

1. The subject line says what changed for the person running a service, in plain English, in
   at most 72 characters, with no `feat:`-style prefix.
2. The body ends by saying what was checked and what wasn't.
3. A commit you helped write ends with your co-author line (for Claude:
   `Co-Authored-By: Claude <model> <noreply@anthropic.com>`). Never add a `Signed-off-by:` line
   yourself, and never add links to your sessions.

## Workflow

- **Until 1.0,** the owner and the owner's agents commit straight to `master` and push.
  Everyone else forks and sends a pull request.
- **Never force-push or rewrite `master`.** To undo a pushed commit, revert it.
- **Several agents at once:** each works in its own git worktree. Don't write in another
  session's working tree; hand it your commits to cherry-pick instead.
- **A Mac build that leaves this computer** is universal, for Apple silicon and Intel Macs:
  `scripts/macos-app.sh --universal` (a build with `SOFTPRESENTER_RELEASE_VERSION` or
  `SOFTPRESENTER_DEV_VERSION` set is universal anyway). Every Mac program is made for macOS 11,
  the oldest the app runs on (`.cargo/config.toml`), so a call into anything macOS added later
  is asked for only when the system answers to it (`respondsToSelector:`, or a check of the
  version), never made unguarded.
- **A build that leaves this computer** (sent to a tester, released, copied to another machine)
  carries no one's home folder: `scripts/macos-app.sh` shortens it to `~` with
  `--remap-path-prefix`; for any other build to share (Windows, Linux), set
  `RUSTFLAGS="--remap-path-prefix=$HOME=~"` yourself. Check with
  `strings <program> | grep -c "$HOME"`, which must be 0.

## Releases

- **Only from green checks.** Nothing is built to share, whether a release or a development
  build, from a commit whose Checks, Windows and Linux runs haven't all passed on GitHub. The
  commit must be on `master` and the last commit of its push: GitHub runs a push's checks on
  its last commit only. `.github/scripts/checks-green.sh <owner/repo> <commit>` says whether
  a commit's checks are green.
- **A tag makes a draft.** Give the version its heading in CHANGELOG.md (see Rules), push
  that to `master`, then tag the commit and push the tag: `git tag v0.9.0-dev.28 <commit>`,
  then `git push origin v0.9.0-dev.28`. `.github/workflows/release.yml` waits for the commit's
  checks (up to 90 minutes), and stops if one is red. It then builds the Mac zip (universal,
  signed ad hoc), the Windows zip and the Linux .deb on GitHub's machines, and makes a draft
  pre-release for the tag with the three files and that CHANGELOG section as its notes.
- **The Mac zip is signed with the Developer ID afterwards.** GitHub's build is signed ad hoc,
  as no key is kept there. Before publishing, the maintainer runs
  `scripts/macos-sign-notarize.sh` on the draft's Mac zip, on the Mac that holds the Developer
  ID: it signs the app again from the inside out (hardened runtime, secure timestamp,
  `packaging/macos/SoftPresenter.entitlements`), has Apple notarize it, staples the ticket,
  zips it in the same layout and checks it as macOS checks a download; that zip replaces the
  draft's. A new entitlement is added only when something stops working without it, with the
  reason beside it in that file.
- **Then it goes in a disk image.** `scripts/macos-dmg.sh` on that notarized zip, on the same
  Mac, makes the `.dmg` people download: the app as it is (never signed again, and refused unless
  `codesign -R` finds it signed by the team Y6KYLALRVK and notarized) and a shortcut
  to the Applications folder, in a compressed HFS+ image macOS 11 opens, made with macOS's own
  `hdiutil`. Its window's picture and layout are committed files (`packaging/macos/dmg`); when a
  number moves, `make-ds-store.py` there writes the layout (`DS_Store`) again, and its first lines
  say how. Making an image never scripts the Finder. The image is signed with the Developer ID, notarized and stapled, then checked as a
  download is: marked as from the internet, `spctl -a -t open --context
  context:primary-signature` on the image, and, opened, `spctl -a -t exec` on the app inside.
  The zip stays beside it: the updater installs the zip. Both scripts read the identity and the
  notary key through `scripts/macos-developer-id.sh`, call the system's tools by full path, and
  refuse to run under `sh -x`, which would print the notary key's settings.
- **Signed, then the manifest.** Before it is published, the draft's Mac zip is replaced by one
  signed with the Developer ID and notarized, its ticket stapled (`scripts/macos-sign-notarize.sh`),
  and its Windows zip by one whose programs are Authenticode-signed (`scripts/windows-sign.sh`;
  FFmpeg's two programs stay unsigned, since the app pins their SHA-256s, unless they are a new
  FFmpeg, signed with `--include-pinned`). The updater checks every program and library in the
  Windows zip before it goes in: SoftPresenter.exe and any other program or library must carry
  SoftPresenter's own signature (pinned to the Artifact Signing identity's own key usage and
  Microsoft's ID Verified root, `OURS` in `crates/sp-app/src/updates/install.rs`),
  WebView2Loader.dll Microsoft's, ffmpeg.exe and ffprobe.exe the running app's FFmpeg SHA-256s or
  SoftPresenter's signature, and any other kind of file Windows runs is refused. Both systems'
  new copies must say the release's version (Info.plist's CFBundleShortVersionString, which
  `scripts/macos-app.sh` writes; the Windows program's version resource, which
  `crates/sp-app/build.rs` writes), so build them with `SOFTPRESENTER_RELEASE_VERSION` set to
  the tag's version. Then `scripts/release-manifest.sh v0.9.1 --files DIR` is run on the owner's
  Mac, DIR holding the release's files as signed there. It writes each one's name, size and
  SHA-256 from DIR (never from what GitHub serves) with the version, downloads the draft's files
  and stops unless they are DIR's byte for byte (none more, none fewer), and only then reads the
  release key, signs (Ed25519), checks the signature, and attaches the manifest to the draft as
  `softpresenter-update.txt` (it refuses to replace one already there without `--replace`).
  The release key is in the owner's login Keychain and nowhere else (a generic password, service
  `softpresenter-release-signing`, account `release`, holding the key's PEM in base64): the
  script reads it once with `security find-generic-password`, so macOS asks the owner each run
  (answer Allow, not Always Allow), and decodes it into a pipe to OpenSSL, never onto the disk.
  `--keygen` makes a release key straight into the Keychain, and `--to-keychain FILE` puts a key
  file there (delete the file once a signing run has worked); both hand the secret to `security`
  on its standard input, never on a command line. Copies of the app fetch a newer version
  themselves only from a release with this file, signed by a key built into the app (the release
  key, `RELEASE_KEY` in `crates/sp-app/src/updates/manifest.rs`, which the script insists on,
  or the backup key, `BACKUP_KEY`), and only files whose SHA-256 it lists, so a file changed
  after the manifest (signed again, say) is refused: make the manifest last. A release without
  one is offered as its download page, as before.
- **The backup key** (`~/.config/softpresenter/release-signing-backup/`, kept offline once
  copied there) signs no release routinely. If the release key is lost or stolen: take it out of
  the Keychain, `--keygen` a new one, then `--new-release-key N` (N one more than
  `RELEASE_KEY_NUMBER`): the backup key signs a record naming the new key, written to
  `packaging/release-key-record.txt`. Commit that, put the new key and N in `RELEASE_KEY` and
  `RELEASE_KEY_NUMBER`, and release as usual: every manifest from then on carries the record,
  and a copy that meets it (even one that missed releases) checks it against the backup key,
  keeps it in its data folder (`release-key.txt`) and trusts the new key from then on, never the
  old one; a record with a lower number, or not signed by the backup key, refuses the manifest.
  `--with-backup` signs a manifest with the backup key instead, should the release key be out of
  reach. To try any of it: `--files DIR --no-upload --out FILE` makes a manifest from a local
  copy without asking GitHub, `SOFTPRESENTER_RELEASE_KEYCHAIN` names a throwaway keychain file (made with `security
  create-keychain` and a known password, deleted after; the script's items there let `security`
  read them without asking, so the owner sees no prompt), `SOFTPRESENTER_RELEASE_SIGNING_BACKUP_DIR`
  a throwaway backup key, `SOFTPRESENTER_RELEASE_KEY_RECORD` another record, and `--any-key`
  takes keys that aren't the app's. Never try it with the real keys.
- **A person publishes it,** by hand on the Releases page, after reading and editing the notes
  and trying the downloads. The workflow never publishes, and leaves alone a release already
  made for the tag.
- **Past red checks** only by running the workflow by hand (Actions › Release › Run workflow)
  with a written reason, which goes into the draft's notes.
- **The Windows zip is signed before it is published.** GitHub's build is unsigned, as no key
  is kept there. On a computer that holds the Artifact Signing account's sign-in
  (`~/.config/softpresenter/windows-signing/azure.env`, never in the repository), the
  maintainer runs `scripts/windows-sign.sh` on the draft's Windows zip. It signs and timestamps
  every program and library in the zip that has no signature yet, through Microsoft Artifact
  Signing, zips it again in the same layout, reads each signature back, and leaves
  `SoftPresenter-<version>-windows-signed.zip` beside it. Copy that to the original file name in
  another folder, then `gh release upload v<version> <that folder>/SoftPresenter-<version>-windows.zip --clobber`.
  `ffmpeg.exe` and `ffprobe.exe` stay unsigned, because the app checks their SHA-256s
  (`crates/sp-app/src/ffmpeg_fetch.rs`) and a signature would change them. Signed copies need
  a new FFmpeg release, signed with `--include-pinned`, and its new SHA-256s in the code.
- **The Windows installer is built from the signed zip.** `scripts/windows-installer.sh` (NSIS 3.08
  or newer, `brew install makensis`) turns the zip into `NAME-setup.exe`, from
  `packaging/windows/SoftPresenter.nsi`. It installs for one user, with no administrator, in
  `%LOCALAPPDATA%\Programs\SoftPresenter`, a folder the app's updater can write to. Songs and
  settings stay in `%APPDATA%\SoftPresenter`, which the uninstaller deletes only when its box is
  ticked. To sign the uninstaller too, build it first with `--uninstaller-only`, sign it with
  `scripts/windows-sign.sh`, and pass the signed copy with `--uninstaller`; then sign the setup
  program the same way. The four steps are at the top of the script. The installer carries
  Microsoft's WebView2 bootstrapper, pinned by size and SHA-256 in the script, and runs it only
  where the WebView2 runtime is missing. Folders are deleted with the script's `RemoveTree`, never
  NSIS's `RMDir /r`, which goes through a junction and deletes what it points at.
- **Linux updates come through SoftPresenter's apt repository.** It is the R2 bucket
  `softpresenter-apt`, served at the address in `scripts/linux-deb-apt.sh` (`apt.softpresenter.com`,
  the bucket's custom domain). A cache rule on that hostname caches each file for as long as its
  Cache-Control says and never caches a 404; `upload` sets each file's headers. The package adds
  the repository's source as it installs, so a computer that installed one .deb gets every later
  version with the system's own updates. The repository is signed on the Mac that holds the key
  (the secret half of `packaging/linux/softpresenter.gpg`), never on GitHub's machines. The key
  has a passphrase, kept in the login keychain as the password of the item with service
  `softpresenter-apt-signing` and account `apt`. The item trusts no program, so each signing asks
  the key's owner to let `security` read it, and `apt-repo.sh` passes it to gpg through a pipe.
  To add it: `security add-generic-password -s softpresenter-apt-signing -a apt -T "" -w`
  (with `-w` last, `security` asks for the passphrase). A fork or test names its own key
  folder with `SOFTPRESENTER_APT_GNUPGHOME`, and its own item with
  `SOFTPRESENTER_APT_KEYCHAIN_SERVICE` (empty for a key with no passphrase) and
  `SOFTPRESENTER_APT_KEYCHAIN` (a keychain file). It takes
  only .debs downloaded from the published release, so the key signs what GitHub built from the
  tag. For each release, with a folder `REPO` kept from one release to the next:

  ```sh
  gh release download v0.9.0-dev.38 -R esraell/SoftPresenter -p '*.deb'
  scripts/apt-repo.sh build REPO softpresenter_0.9.0.dev.38_amd64.deb   # adds, indexes, signs, checks
  CLOUDFLARE_ACCOUNT_ID=<the account with softpresenter.com> scripts/apt-repo.sh upload REPO
  ```

  `build` takes only `softpresenter_<version>_<amd64|arm64>.deb` whose package says the same
  name, version and architecture (GitHub's `.` for the version's `~` is taken), checks every .deb
  before adding any, and won't replace a version already in the repository. `upload` sends the
  packages and the indexes by their hashes first; before anything changes in place it asks the
  address for every file the new `InRelease` names and stops if one isn't there at its size (run
  `upload` again: it sends those again). `InRelease` goes last, then it checks the live repository
  against `REPO`, every package by its SHA-256; `scripts/apt-repo.sh live REPO` checks it again
  later. Never run `apt-repo.sh` with shell tracing (`sh -x`): it refuses, as tracing would print
  the passphrase. Building the .deb doesn't need the
  repository; publishing a release does. Before the first release whose .deb adds the source,
  the repository must be live, even with no packages yet (`build REPO` with no .debs, then
  `upload`), and `scripts/apt-repo.sh live REPO` must pass: a source that leads nowhere makes
  every apt update fail on the computers that installed the .deb. `Release` has no `Valid-Until`.
  apt 2.6, 3.0 and 3.2 quietly keep the newer state they have when served an older signed one.
  But a computer with no lists yet takes any signed state, however old, and one that is served
  the same state forever is never told it is stale.
