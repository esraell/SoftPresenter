# Controlling SoftPresenter from the command line

While SoftPresenter runs, `sp` controls it from a terminal, a script or an AI agent. Every
command is carried out by the same code as the window's own buttons, so what the command line
does and what a click does are always the same.

Every example on this page was run against a test copy of the app, with a small library made
for testing (songs written for it, and the public-domain hymn Blessed Assurance); the replies
shown are the ones it gave. Until version 1.0, the commands, their words and their replies may
change, as everything else may (see the README).

- [Install](#install) and [the basics](#the-basics): names, numbers, `--json`, exit codes
- [Trying it safely](#trying-it-safely): a test copy for agents and scripts
- Commands: [what is going on](#what-is-going-on) (and [waiting for a change](#waiting-for-a-change)) ·
  [running the show](#running-the-show) ·
  [media and video](#media-and-video) ·
  [messages, props, timers, macros](#messages-props-timers-and-macros) · [audio](#audio) ·
  [the Bible](#the-bible) · [songs](#songs-and-other-presentations) · [the song catalog](#the-song-catalog) ·
  [changing a slide](#changing-a-slide) ·
  [playlists and libraries](#playlists-and-libraries) · [themes](#themes) ·
  [screens and settings](#screens-and-settings) ·
  [undo, jobs and the menu bar](#undo-jobs-and-the-menu-bar) · [notices](#notices) · [anonymous reports](#anonymous-reports) · [Remote Control](#remote-control) ·
  [AI assistants (MCP)](#ai-assistants-mcp)
- [Song text](#song-text) · [song files edited outside the app](#song-files-edited-outside-the-app) ·
  [song packs](#song-packs)
- [Every command, and who may send it](commands.md): one table, made from the app's own list
- [Recipes](#recipes) · [replies as JSON](#replies-as-json) ·
  [not on the command line yet](#not-on-the-command-line-yet) ·
  [how it works](#how-it-works-and-who-can-use-it)

## Install

There is nothing to do: the first time an installed copy of SoftPresenter starts (on a Mac, one
in Applications), it puts `sp` where a terminal finds it and says so in the notices. Open a new
terminal window and type `sp status`.

**Settings › Command line** says how it stands ("sp is installed
(~/.local/bin/sp)", or that sp opens another copy of SoftPresenter, which **Use This Copy**
points here) and has **Install** and **Remove**; what a click did shows under the buttons at
once. `softpresenter install-cli` and `softpresenter remove-cli` do the same from a terminal.

- **On a Mac and on Linux**, `sp` and its full name `softpresenter` are links to the app in
  `~/.local/bin` (links an earlier version put in Homebrew's `bin` folder or `/usr/local/bin` are
  updated where they are). When a new terminal wouldn't look in `~/.local/bin`, one line goes at
  the end of your own shell startup file, under a comment that says who added it:

      # Added by SoftPresenter: the sp command
      export PATH="$HOME/.local/bin:$PATH"

  For zsh (a Mac's usual shell) that is `~/.zshrc`; for bash on a Mac, the first of
  `~/.bash_profile`, `~/.bash_login` and `~/.profile` that is there (a Mac's Terminal starts
  login shells, which read those and not `~/.bashrc`; `~/.bash_profile` is made only when none
  is there); for bash on Linux, `~/.bashrc` (a line in `~/.profile` would only count from your
  next sign-in); for fish, `fish_add_path ~/.local/bin` in `~/.config/fish/config.fish`. Nothing
  is added when a startup file the shell reads already puts the folder on the PATH, however it is
  written, so installing twice adds one line. For another shell nothing is written, and the card
  says to add the folder to your PATH yourself.
- **On Windows**, `sp.cmd` and `softpresenter.cmd` in `%LOCALAPPDATA%\SoftPresenter\bin`, and
  that folder on your own PATH.
- **Installed from the Linux package** (`.deb`), `sp` and `softpresenter` are already in
  `/usr/bin`, put there by the package and taken away when it is removed. Settings › Command
  line says "sp came with SoftPresenter's package (/usr/bin/sp)" and offers nothing to install
  or remove; the app adds nothing to `~/.local/bin` or a startup file, and `install-cli` says
  it is in `/usr/bin`. An `sp` of this copy's own in `~/.local/bin` (which a terminal looks in
  first) is still the one the card speaks of, and Remove takes only that away.

No administrator password is needed, and no system file is changed. **Remove** takes away the
links (or batch files), SoftPresenter's line, and on Windows the folder on the PATH; a program of
someone else's called `sp` is never replaced or removed.

The app installs it by itself once for each place it is installed in (it notes the place in
`sp-command.txt` in its data folder, and does it again after the app has moved), and not again
after Remove until Install is pressed. It never takes over an `sp` that opens another copy of
SoftPresenter that is still there, and never runs from a place the app is only passing through
(on a Mac, anywhere outside Applications, such as a disk image or Downloads; on Windows and
Linux, the temporary folder, a mounted disk or a build folder) or in a test copy (one with
`SOFTPRESENTER_QUIET`, `SOFTPRESENTER_DATA` or a capture switch set).

    sp                  # what is on screen; starts SoftPresenter first if it isn't running
    sp go "Blessed Assurance" 3
    sp next
    sp clear

`softpresenter COMMAND` and `sp ctl COMMAND` do the same as `sp COMMAND`. From the source,
`cargo run --release -- COMMAND`.

On Windows, `sp` alone opens the app (it doesn't print what is on screen). PowerShell already
uses `sp` for one of its own commands, so in PowerShell type `softpresenter` (or `sp.cmd`);
Command Prompt takes `sp`. Without installing, the commands can be typed after the program
itself: `SoftPresenter.exe COMMAND`.

On Windows the program is a window program, so no console opens beside the app. A command typed
in a console still prints its answer there: with a command, the program joins the console it
was typed in, unless its output already goes to a file or a pipe (`> out.txt`, `| more`, an ssh
session), when it uses that and attaches to nothing. Windows consoles don't wait for a window
program, so the prompt comes back at once and the answer may appear after it, and `%ERRORLEVEL%`
or `$LASTEXITCODE` isn't set. To wait for the answer and get the exit code, run it through
`start /wait softpresenter.exe COMMAND` (cmd) or
`Start-Process -Wait -PassThru softpresenter.exe -ArgumentList 'COMMAND'` (PowerShell, with
output sent to a file), or pipe it: `softpresenter.exe COMMAND | more`.

## The basics

- **Names** can be typed in full or in part, in any case and any script: `sp go bless` finds
  "Blessed Assurance", `sp go бытие` finds "Бытие 1:1-31". A part matches anywhere in a name.
  A name that fits several things is never guessed:

      $ sp go hymn
      “hymn” fits several songs: Hymn One (8), Hymn Two (9). Type more of the name, or its number.
      $ sp go "River Song"
      Several songs are called “River Song”: River Song (3), River Song (11). Give its number instead.

- **Numbers** are places in the lists (`sp songs`, `sp slides SONG`, `sp playlist NAME`…), from 1.
  A list changes when things are added or deleted, so list again before using a number.
- **An id**, as `sp song info` and the JSON replies give it, names a thing too, and never
  changes: `sp slides e6985576-8dfd-44d8-b81c-99a7dc6a9b54`. It tells apart things that share a
  name. `#` and the id's first four or more characters will do, quoted so the shell keeps the
  `#`: `sp slides "#e698"`. A start several ids share is refused, with each of them listed. Every
  command that takes a name takes an id: songs, playlist items (their `uid`), slides, media bin
  items, media playlists, themes, templates, theme versions, arrangements and groups, screens,
  stage layouts and their objects, messages, props, timers, macros, libraries and audio
  playlists. The lists give each one's `id` in JSON (`songs`, `slides`, `playlist`, `screens`,
  `stage layouts`, `timers`, `messages`, `props`, `macros`, `libraries`, `theme templates`);
  `media`, `themes` and `media-playlist` give theirs with `--ids`
  (`{"names": […], "media"|"themes"|"playlists": [{"number", "id", "name"…}]}`). Playlists and
  Bibles have no id: a playlist is named by its name or number, a Bible by its short name.
- **Several at once**: `playlist remove`, `playlist move`, `slide delete`, `slide duplicate`,
  `slide move` and `media delete` take several items or slides, as `1,3,5`, `2-4` or several
  `"#ID"`s (commas or spaces between them). Every one is found before anything changes: one that
  isn't there refuses the lot with `not_found` (or `ambiguous`), naming it, and nothing changes.
  The change is one step for `sp undo` (a media bin item deleted is still for good), and the
  JSON reply's `data.changed` lists each thing changed, with its `id`.
- **Names with spaces** can be quoted, or typed as separate words where nothing else follows:
  `sp go blessed assurance 2`, `sp playlist add open fields to friday`. The words `to`, `from`,
  `in`, `at` and `as` part a name from what follows (at the last of them), so quote a name
  that contains one ("O Come to the Altar"). Quote names in `slide` commands, and `key=value`
  settings whose value has spaces (`"layout=Words Only"`).
- **`--json`**, anywhere on the line, prints the whole reply as JSON ([below](#replies-as-json)).
- **`--yes`** is needed by every command that deletes something Undo can't bring back (a song,
  a media bin item, a theme, a screen, a Bible, a connection), as the window asks about those.
  What Undo brings back goes at once, as in the window, and `sp undo` puts it back: slides,
  playlists, items taken out of a playlist, libraries, audio playlists, timers, messages,
  props, macros and theme versions. An old `--yes` on those is let by.
- **`--wait`** makes a command that runs in the background (a pack with videos, a Bible
  download) wait until it is done (a song pack's import is waited for without it); see [jobs](#undo-jobs-and-the-menu-bar).
  `status --wait SECONDS` is something else: it waits for a change
  ([below](#waiting-for-a-change)), and `until` waits for one thing to be so
  ([below](#waiting-until-something-is-so)).
- **`--if-rev KIND:ID=REV`** makes a change depend on what was read: it is done only while that
  thing is still at that revision, and otherwise refused as `changed` (exit 5) with nothing done
  ([below](#revisions-and-if-rev)).
- **`sp --dry-run COMMAND`** only checks a command, and nothing is done. The reply says which
  command it is (`data.id`), what it changes (`access`, `touches`), whether undo takes it back
  (`undo`), its params as the structured form gives them (`params`), and what was looked at
  (`checked`). A refusal is the one the command itself would get, with the same code and exit
  (`not_found` for a song that isn't there). A command that asks first (`--yes`) and is checked
  without it is allowed with `asks_first: true`. `--dry-run` may come anywhere among the words,
  as `--json` may. `data.dry_run` says how far the check went, and `sp help --json` gives it for
  each command (`dry_run`):
  - **`"plan"`**: the playlist changes (`playlist open`, `add`, `new`, `rename`, `delete`,
    `remove`, `move`, `header`, `media`, `media-playlist`, `placeholder`, `fill` and `item N
    show-with`). The change is planned exactly as when it is sent, and the reply says what it
    would do: in words (`sp --dry-run playlist remove 1,3 from Sunday` says "Remove 2 items from
    Sunday: Amazing Grace, How Great. Nothing was done: this was a dry run."), and as data.
    `data.plan` has those words, the playlist (`name`, `number`, and `rev` for a change to its
    items), and where the row has them `to` (the new name, or the place the playlist moves to)
    and `item` (what goes in or is shown in a version: its `title` and `number`, `what` it is,
    the placeholder it `fills`, the `version` and `keep`). `data.changed` is what the real
    call's reply would name in its `data.changed`, in the same order: the items taken out or
    moved and a song added, then each playlist made, changed (with the `rev` it would have) or
    removed. It is left out when nothing would be named, as for moving a playlist among the
    others. A song added has no `id` there: it gets one once it is in. A song added or filled
    in whose file changed outside SoftPresenter may be read again by the real call first; then
    the song's title and the playlist's `rev` can differ, and the real reply names the song
    too. A song renamed a moment before may still have its old title in the playlists; the
    real call puts the new one in first. Sent for real, the command is
    planned again from the playlists as they are then: to hold it to what the dry run saw, send
    it with `--if-rev` or the playlists' `--rev`.

    The song and library changes are planned the same way: `song rename`, `theme`,
    `transition`, `loop`, `steps`, `words`, `delete` and `keep`, `song info SONG key=value…`, `song text
    SONG FILE`, `song arrangement SONG use|set|delete|chorus-after`, `catalog keep-mine`, and
    `library open`, `new`, `rename`, `delete`, `move`, `add` and `remove`. For a song,
    `data.plan` has the song as found (`id`, `title`, `rev`) and the change (`to`, `theme`,
    `transition`, `details`, `loops`, `steps`, `slides`, `arrangement`, `groups`; for `song delete` the
    number of `playlists` it comes out of, `on_screen` and `yes`). For a library it has the library (`id`,
    `name`, `number`), `to`, and the `songs` it adds or takes out. `data.changed` names the song
    with the `rev` it would have, or `removed`, then each playlist whose items would change
    (the song's new title in them, or a deleted song out of them). It names nothing for a change that leaves the song as it is
    (a theme it has already), nor for a library. A song whose file changed outside SoftPresenter
    is read again by the real call first, and the change is worked out from what was read; a
    dry run refused for what the song holds (an arrangement or group added in the file) may
    then go through. What a change makes anew gets an id of its own each time, so the real call's `rev` then
    differs from the dry run's: an arrangement (`song arrangement … set` with a new name, and
    `chorus-after`, `song words` or `song text` when they make the song's automatic
    arrangement), and the slides and groups `song words` or `song text` add.

    A song's slides changed are planned the same way: `slide text`, `style`, `frame`, `add`
    (with words, `--blank` or `--media`), `delete`, `duplicate`, `move`, `group`, `label`,
    `notes`, `enable`, `disable`, `checked`, `hotkey`, `transition`, `go-next`, `template`,
    `media`, `macro`, `timer`, `web` and `link`, and Edit Words opened (`view words`). `data.plan` has
    the song as found (`id`, `title`, `rev`), the `slides` it changes (by number) with what it
    sets, and `on_screen`: what the screens do while a slide of the song is on them (`now`;
    `when_shown`, for a change to the objects of the slide on screen with Live Edit off;
    `taken_off`, when the song no longer has that slide), or null. The slide on the screens stays
    there when slides are moved, copied, added or deleted around it. `data.changed` names
    each slide deleted, copied or moved, then the song with the `rev` it would have. A slide,
    group or web page box the change makes gets its id only as it is made, so a copied slide is
    named without its `id`, and the song without its `rev`, when the change makes one (`slide
    add`, `duplicate`, `web`, and `group` with a new group). Several slides moved to where they
    are already name nothing, nor does Edit Words. As for a song, one whose file changed outside
    SoftPresenter is read again by the real call first.

    `object add`, `set`, `build`, `delete`, `duplicate`, `order`, `rename`, `hide` and `lock` are
    planned for a slide, a prop, a template and a stage layout alike (all but `object add TARGET
    media ITEM`: the picture is read and copied as it is added). `data.plan` has `of` and `object`
    as the reply has them, what is done to the object (`does`), the `song`, `theme` or `layout` it
    is in as found (with its `rev`), and `on_screen`, what the screens do while it is on them
    (`now`, `when_shown` or null). `data.changed` names the object, then what it is in with the
    `rev` it would have (a prop has none and isn't named). An object added or copied has no `id`
    there, and what it is in no `rev`. A change that is so already names nothing.

    A song made is planned as well: `song new`, in each of its shapes, `song duplicate` and
    `catalog add`; and so are `catalog use-newer` and `library tidy --apply`.
    `data.plan` has its `title`; for a new song how many `slides`, the `library` it goes into, its
    `theme`, and whether a presentation is called that already (`already_named`); for a copy the
    `song` copied; and the `playlist` it goes into with its `place`. `data.changed` names the song
    without the `id` and `rev` it gets as it is made, then the playlist without its `rev`.
    For a catalog song, `data.plan` has its `key` and whether the library has it `already` (then
    nothing is made). `catalog use-newer` leaves out the song's `rev`, and says in `on_screen`
    what the screens do while the song is on them, as for a slide's change. A dry run of a
    catalog command reads the catalog's index on this computer and may build it again, as
    `catalog search` does: it is a cache, and no song changes. For a tidy, `data.plan` is the
    list `library tidy` gives, with why a song would be left as it is (`not_done`).

    Settings are planned too: `settings set` (all but `start_at_login=`, which is the computer's
    own) and `keys set`, `add`, `remove`, `reset`, `layout` and `click`. `data.plan` has each
    setting with its value `now` and the one it would have (`to`). `data.changed` names the main
    theme, with the `rev` it would have, when the end of song look changes; other settings name
    nothing.

    So are the mixer's setup (`mixer connect`, `disconnect`, `allow`, `ceiling`, `automation`,
    `follow`, `name` and `link`) and what `atem` does (all but `atem` alone, `check` and `audio`
    alone). `data.plan` has what would be `set` and what it is `now`, or what would be done on
    the ATEM (`do`), which is refused, as when it is sent, while the ATEM isn't connected or the
    action's switch is off. A dry run connects to nothing and sends nothing.

    `notices seen` and `clear`, `mirror name`, `ask` and `stop`, `voxlive refresh` and `look`
    with settings, `canva stop` and `divider`, `timelychurch check`, `keep-mine` and
    `disconnect`, and `reports reset-id` are planned as well. A plan never says a key, a sign-in
    or the anonymous id. The commands that hold a secret (`connect`), read the computer's
    keychain, or act for the operator's safety (`agents …`) are `"policy"`.

    Planned too are the timers (`timer start`, `stop`, `reset`, `new`, `set`, `rename` and `delete`), the
    messages (`message show`, `hide`, `new` and `delete`), the macros (all but `macro run`), the
    screens (`test`, `identify`, `screen add`, `set`, `delete` and `SCREEN voxlive on|off`) and
    the Bible page (`bible rows`, `view`, `books` and `language` with what to set, `bible
    install` of a Bible offered, and `bible remove`). `data.plan` says what is done (`does`) and
    has the `timer`, `message`, `macro`, `screen` or `bible` with what it sets. For `screen
    delete` and `bible remove` it has `yes`: false means the real call refuses until `--yes` is
    given.
    `data.changed` names only a screen: one added by its name, without its `id` and `rev`; one
    changed with the `rev` it would have; or one `removed`. No display, output or card is opened
    for a dry run and no Bible is downloaded, so what goes wrong only then (a file that can't go
    to the Trash, a download that fails) is known only from the real call.

    The theme, version, prop and stage changes are planned the same way: `theme main`,
    `duplicate`, `rename`, `delete`, `box` and `template` (with `for=`, and `template add`,
    `duplicate`, `delete`, `rename` and `move`), `version add`, `rename`, `remove`, `use`, `off`
    and `keep`, `prop show`, `hide`, `new` (with one word or none), `delete`, `rename`,
    `duplicate`, `move` and `set` (but for `picture=`), and `stage message`, `message-clear`,
    `layout`, `picture` and `frame`. `data.plan` has what it does in a word (`does`) and what it
    acts on as found (`theme`, `prop` or `layout`, with its `name`, `number` and `id`, and the
    `rev` of a theme or stage layout). For a change to how a theme looks it says how many `songs`
    are drawn with the theme, and `on_screen`, what the screens do while a slide drawn with it is
    on them (`now`, or `when_shown` for a change they show from the next slide shown), or null.
    For a stage layout it lists the stage `screens` that show it (not one that is switched off,
    except for `stage layout delete`, which gives it another layout). `data.changed` names what the
    real call would: the playlists with an item set to a version that goes, the screen set to
    another stage layout, then the stage layouts or themes, with the `rev` they would have. A
    theme or stage layout made has no `id` there, and a theme or layout given a new template,
    version or object no `rev`. Props have no revision and are never named.

    The live values are planned too, with what feeds and sends them: `value add`, `edit`, `set`,
    `set-many`, `clear`, `next`, `prev`, `current` and `remove`, `source add`, `edit`,
    `remove`, `pause` and `resume`, `output add`, `set`, `remove`, `pause` and `resume`, `prop
    link` and `theme link`; the updater's `update agree`, `cancel` and `daily`; and `remote
    password`, `forget`, `disconnect`, `pair` and `pair off`, `remote overlays pair`, `pair
    off` and `logo off`, and `room detach`. `data.plan` names the value, source, output, prop,
    theme, device, page or room, and says what it would do. `data.changed` is there for `value
    set-many` (the paths that would change, `[]` for none) and for a theme changed; the others
    name nothing, as their replies don't. A dry run sends nothing, asks no address, looks at no
    file and makes no secret or code, so it can't say whether an address answers or a file is
    there. One name is looked up all the same: that of the host a page gives in `output add` or
    `output set`, sent or tried, as one that turns out to be this computer is refused. It never
    says back where a source reads or an output sends, a header, a password or a code:
    `data.params` leaves those out. A webhook's secret and a pairing's code are made only
    by the real call, and a pairing already open stays open. `output test`, `update check` and
    `install`, `remote on`, `off`, `port`, `listen` and `certificate new`, `remote overlays on`,
    `off`, `port`, `logo FILE` and `custom example`, and `room attach` are known only once they
    are tried, so they answer `"policy"`.
  - **`"policy"`**: every other command, and a refusal before a command is planned (one that
    may not be sent). `macro run` is one (its steps are carried out one after another, each from
    what the one before left), `message set` and `bible options` with settings, a passage looked
    up (`bible REFERENCE`), and a Bible installed from a file. What is looked at is whether it
    may be sent, `--if-rev`, and that the songs, playlists, themes, screens, messages, props,
    timers and macros it acts on are there. What exactly the change would make is known only once
    it is made.
- **Files** can be given by full path or relative to the current folder.
- **Exit codes** come from the reply's `code` ([below](#codes-and-exit-codes)): 0 when the
  command was done (a change made but not saved over a song file changed outside the app too:
  it was made, and its warning says so); 1 when it failed; 2 for words that don't parse or a
  first word that is neither a command nor a file; 3 for a name that isn't there or fits several
  things; 4 when the way in isn't allowed to; 5 when the state isn't right for it (nothing to act
  on, changed since it was read, a yes needed first); 6 when the app isn't running, is starting
  or is busy; 7 when it didn't answer in time.

      $ sp go nosuch; echo $?
      No song called “nosuch”.
      3
      $ sp nosuch; echo $?
      sp: no command or file called 'nosuch'. See: sp help
      2
      $ sp status; echo $?   # with the app closed
      SoftPresenter isn't running (or isn't listening for commands). Open it, then try again.
      6

- **Help:** `sp help` lists every command, and `sp help song` the ones starting with that word.
  Both work with the app closed.
- **Saving and undo:** changes are saved at once. A change to a song or a slide can be undone
  with `sp undo`, and so can what was deleted that Undo brings back (above), in the window or
  from here; other changes to playlists, and changes to libraries, themes and settings, can't,
  as in the window. `sp undo` takes back the last of those even when a theme or playlist change
  came after it, and says what it changed.
- Each command that changes something is written to the app's log with its result (`done` or
  `refused`). Commands that only read are not, so a script or page asking every second or two
  doesn't fill it: `status`, `songs`, `slides`, `slide SONG N` and `slide item …`, `playlists`,
  `playlist [NAME]`,
  `libraries`, `themes`, `screens`, `timers`, `messages`, `props`, `macros`, `groups`,
  `displays`, `bibles`, `bible text`, `bible search`, `search`, `job`, `help`, and `media`, `media-playlist`, `audio`,
  `audio playlists`, `settings`, `menu`, `voxlive` and `voxlive screens`, and `timelychurch`,
  `timelychurch services` and `timelychurch newer`, with nothing after them.

## Trying it safely

`sp` drives whichever SoftPresenter is listening, and that may be on the screens in front of a
congregation. Scripts and agents that are trying things out use a test copy of their own:

    export SOFTPRESENTER_QUIET=1                       # windows behind everything, no NDI
    export SOFTPRESENTER_DATA=/path/to/test-library    # its own library, settings and log
    export SOFTPRESENTER_CONTROL_SOCKET=/tmp/sp-test/ctl.sock   # its own socket (keep it short)
    /Applications/SoftPresenter.app/Contents/MacOS/softpresenter &

With the same variables set, `sp` talks to that copy only. If `SOFTPRESENTER_CONTROL_SOCKET` is
set and nothing answers there, `sp` exits 6 (`not_running`) and never starts an app. A small wrapper makes the
mistake impossible:

    #!/bin/sh
    SOCK=/tmp/sp-test/ctl.sock
    [ -S "$SOCK" ] || { echo "test copy not running" >&2; exit 99; }
    SOFTPRESENTER_DATA=/path/to/test-library SOFTPRESENTER_CONTROL_SOCKET=$SOCK exec sp "$@"

- An empty data folder starts with the sample song, a playlist and the four Bibles that come
  with the app. For real-looking data, copy a library into it (`~/Documents/SoftPresenter`),
  leaving out `control/` and `screens.json`.
- **Quit the test copy with `sp menu Quit`** through the wrapper. Never quit it by name or path
  (`osascript -e 'quit app "SoftPresenter"'`): macOS sends that to whichever copy it picks.
- A song file opened by path gets its `.sppres` saved beside it; keep test files in a folder
  copied fresh for each run. Songs and Bibles deleted from a test copy go to the owner's Trash.
- Run one test copy at a time; [AGENTS.md](../AGENTS.md) says how to measure it before leaving
  it running.

## What is going on

| Command | Gives |
|---|---|
| `sp` or `status` | What is on screen (song, slide, words), what Next will put on screen (the words of the line under the window's preview: "Next: Chorus", "Next: Amazing Grace, slide 1", "Next: nothing — end of the playlist"; no line when Next would put nothing new on), the media, the backdrop if one is set ("Backdrop: Candle"; it is not a layer, so with only the backdrop up the first line still says nothing is on screen; JSON: `backdrop` with `name` and `missing`, or `null`), any message and props, the announcements layer, a media playlist playing, running timers, the audio, the playlist in front, the theme version on (once any theme has one), whether the screens, Continuous and Identify are on, whether the display is kept awake while a screen is on and how ("Display kept awake: yes (caffeinate -d -i)", or "no (no screen is on)"; see [what keeps it awake](features.md#screens)), and the main theme |
| `status --wait SECONDS [--since TOKEN]` | The same, once something has changed since TOKEN (or, with no TOKEN, from now), or when SECONDS (0 to 30) are up; see [waiting for a change](#waiting-for-a-change) |
| `until CONDITION [--timeout SECONDS]` | Answered once a job is done, a track or video is playing, paused, stopped or at a point, a screen is in a health, or a connection is up or down; refused as `timeout` (exit 7) when SECONDS (30 unless given, up to 60) are up; see [waiting until something is so](#waiting-until-something-is-so) |
| `songs` (or `presentations`) | Every presentation in the library, numbered: the songs, slides made from pictures or files, and saved Bible passages. A song whose file changed outside the app is marked. `--json` gives each song's `number`, `title`, stable `id` and `changed_outside`; `go`, `slides`, `slide` and the other commands that name a song take the id in place of its title or number |
| `slides [SONG]` | A song's slides: number, group, words (lines joined with " / ", main language first), which is on screen, and marks for a slide that is off, labelled or has a hot key |
| `slides item N [in PLAYLIST]` | The slides of a playlist's item N (of the playlist in front if none is named): a song's, or a saved Bible passage's, made as opening it would make them but without opening it, so the Bible page stays as it is. Refused for the moment a long passage takes to be split over its slides; ask again |
| `slides SONG --full`, `slides item N [in PLAYLIST] --full` | Every slide as `slide SONG N` gives it (its own settings, its objects, their words, places and looks), in one reply |
| `search WORDS [--limit N]` | Songs with those words in their title or slides, and on which slides. A number (`search 105`) lists the songs whose title starts with it first, then those whose number begins with it in number order, then the other matches; of the same number, the library shown's first. With `--limit N` (1 to 200): the N best, as the find box finds them: every word typed, in any order and over a line's or a slide's end, titles first; each is named with only the slide of the line that matches best |
| `libraries`, `library NAME` | The libraries with how many songs each has (and how many are missing); one library's songs (with `--json`, each song's number, title, `id` and whether it is `missing`) |
| `playlists`, `playlist [NAME]` | The playlists; one playlist's items (the one in front if none is named) |
| `media` | The media bin's pictures and videos, each with what its tile says is wrong with it here in brackets, such as "(Can't play here)", "(May stutter)" or "(Looks cut off)" |
| `themes`, `timers`, `messages`, `props`, `macros`, `audio` | Each list, with its state: a timer's kind, time and whether it runs; a message's words and whether it shows; a prop on screen; a macro's steps |
| `screens`, `displays`, `decklink`, `stage layouts` | Each screen and what it is doing (for a screen on NDI, how many receivers are watching it, or that nobody is; for one on DeckLink, the format it plays in, or why it isn't playing, and where its format comes from), and whether it is see-through (with its alpha) or the key of another (and why it shows black, if it does); on a box with no window system, which screen's display the sound goes out of (and its sound card), and that a key's never carries it; the connected displays; the DeckLink outputs, numbered, with their formats and keying and the format a new output starts in, with where it comes from (or why there are none); the stage layouts and the screens that use them |
| `ready [PLAYLIST]` | "Ready for the service?": checks the screens, the sound output, room on the disk and that the app can save, the notices nobody has read, and the playlist (the one in front if none is named): its items, the files they show and the words on their slides. An AI assistant, a program paired to read and a key of a Stream Deck aren't told the names of other rooms' boxes, cameras or inputs, nor of the video switcher, only that something else needs a look; a page isn't told the rooms' names. Says "All good" only when every one of these was seen to be so; else what to fix, the worst first, or "Nothing wrong found", and what couldn't be checked. Takes a few seconds at most (8, or 12 with something on the screens) and changes nothing: no picture, sound or test pattern, and nothing sent to the sound desk or the switcher. Asked again while a check of the same playlist has only just begun or waits, it gives that check's answer; a new one may wait up to 2 seconds after the last |
| `groups` | The group names that have a jump key, with their colours |
| `settings` | The app's settings |
| `menu` | Every command the menu bar once held, and the few it holds now: its id and its words |

    $ sp status
    On screen: Blessed Assurance, slide 2 of 7 (Verse 1).
    Words: Heir of salvation, purchase of God / Born of His Spirit, washed in His blood
    Next: Chorus
    Media: Bars.mp4
    Stage message: Two minutes / Then the sermon
    Audience screens: on   Stage screens: on
    Display kept awake: yes (caffeinate -d -i)
    Song shown in the window: Blessed Assurance
    Announcements: Harbour Lights, slide 1
    Timers running: Timer 00:05:00
    Playlist in front: Sunday (listed in the left column); item last opened from it: Blessed Assurance
    Continuous: off   Identify screens: off   Main theme: Built-in

    $ sp screens
      1. Screen 1: In a window
      2. Stream: Sending as "Sanctuary" to 2 receivers
      3. Lobby feed: On NDI as "Lobby"; nobody is watching

    $ sp slides "River Song"
    River Song
      1. [Verse 1] Down by the river the morning is new / Light on the water, dew on the grass / У реки утро снова встаёт / Свет на воде и роса на траве
      2. [Verse 2] A second verse arrives today / Второй куплет
      3. [Chorus] Sing it again, let the valley reply / Пой снова, пусть долина ответит   (label Instrumental, key Q)

    $ sp playlist friday
    Friday
      1. — Worship —
      2. River Song
      3. River Song
      4. Psalms 117:1-2
      5. media.png (picture)
      6. Sermon slides (placeholder)
      7. Harbour Lights
    $ sp slides "Psalms 117:1-2"
    No song called “Psalms 117:1-2”.
    $ sp slides item 4 in friday
    Psalms 117:1-2
      1. [Psalms 117:1] O praise the LORD, all ye nations: praise him, all ye people. / Praise the LORD, all you nations! Extol him, all you peoples! / Psalm 117:1 / Psalm 117:1
      2. [Psalms 117:2] For his merciful kindness is great toward us: and the truth of the LORD endureth for ever. Praise ye the LORD. / For his loving kindness is great toward us. The LORD’s faithfulness endures forever. Praise the LORD! / Psalm 117:2 / Psalm 117:2
    $ sp slides item 5 in friday
    media.png is a picture, not slides (sp playlist go 5 1 in Friday shows it).
    $ sp slides item 6 in friday
    Sermon slides is a placeholder; it has no slides yet (sp playlist fill Sermon slides with SONG in Friday).
    $ sp slides "Harbour Lights" --full
    Harbour Lights, slide 1 of 2 (Verse 1)
     1. Main: "Lanterns are lit along the shore"
        at x=120 y=240 w=1680 h=600 (the theme's)
        font SoftPresenter Sans, size 96, weight 700, italic off, colour #ffffff, align Center, scaling TextDown

    Harbour Lights, slide 2 of 2 (Verse 2)
     1. Main: "Harbour lights for evermore"
        at x=120 y=240 w=1680 h=600 (the theme's)
        font SoftPresenter Sans, size 96, weight 700, italic off, colour #ffffff, align Center, scaling TextDown

`item` followed by a number names a playlist item; a song whose title starts with "Item" and a
number is named by its number, its id, or its title in quotes (`sp slides "Item 3"`).

    $ sp search foretaste
      1. Blessed Assurance (slide 1)
    $ sp timers
      1. Sermon: counts down from 30:00, 00:30:00 (stopped)
      2. Service: counts down to 10:30, 00:00:00 (stopped)
      3. Timer: counts down from 5:00, 00:05:00 (running)
    $ sp macros
      1. Opening: Clear All; Show Prop: Logo; Start Timer: Sermon; Go to Song: Blessed Assurance
    $ sp groups
    A  Verse 1  #4285f4
    S  Verse 2  #4285f4
    …
    C  Chorus 1  #cc4eb4
    …
    $ sp displays
      1. Built-in Retina Display (3024x1964), the main display

An empty list says `(none)`.

While a stage message is up, `status` shows its words on a `Stage message` line, with lines
joined by ` / `. `status --json` gives the full text with its line breaks in `data.stage_message`.
The field is omitted when the message is off.

### Waiting for a change

A page or script that shows what is going on needn't ask `status` every second.
`status --json` gives a `token` (three parts: what `status` says, the playlists and their
items, and the library: songs and their slides, libraries, the media bin and media playlists).
`status --wait SECONDS --since TOKEN` answers at once if anything has changed since that token,
and otherwise as soon as something does, or when SECONDS are up, with the status and a new
token. Its JSON says which parts changed, in `changed` (`status`, `playlists`, `library`; none
when the time was up), so the page knows whether to read the playlist or the songs again too.
`status` shows the time until a playing media playlist advances beside the media name, and
as `media_seconds_left` in JSON while there is a countdown. A picture asked for that is still
being read, or a video that hasn't given its first picture yet, is named too, as
`media_coming` in JSON, beside what is on the screens until it comes. The media countdown, the time a
timer shows and how far the audio has played change every second and don't count as changes
for `status --wait` (a timer starting or stopping does).

    $ sp status --json | jq -r .data.token
    d86eed1f29b6730e-bfa496941899fa4c-b4a26a3cf80db679
    $ sp status --wait 20 --since d86eed1f29b6730e-bfa496941899fa4c-b4a26a3cf80db679
    On screen: Harbour Lights, slide 1 of 2 (Verse 1).      # two seconds later, after sp go "Harbour Lights"
    …
    $ TOKEN=$(sp status --json | jq -r .data.token)
    $ sp status --wait 4 --since "$TOKEN"     # a timer running, nothing else
    Nothing changed in 4 s.
    $ sp status --wait 31
    A wait is 0 to 30 seconds, not 31.

- Each wait is answered on a thread of its own, so other commands, from the same page or
  anyone else, are answered meanwhile; the app does nothing while it waits.
- At most 8 waits at once: a ninth is refused at once ("8 connections are already waiting for a
  change; ask again in a moment, or without --wait.").
- A wait with no `--since` waits for the next change from now; `--wait 0` answers at once.
- `sp` waits as long as asked. A program talking to the socket itself should allow SECONDS plus
  a little before giving up on the reply.

A page's loop, then: `status --json` once, then `status --wait 25 --since TOKEN` again and again,
each time with the token the last reply gave.

### Waiting until something is so

`until` asks once and is answered by the app as soon as what it names is so, instead of a script
asking again and again. It is held as a `status --wait` is (on a thread of its own, at most 8 at
once, counted apart from those), and looked at again as soon as something happens, or every
quarter of a second for what the app isn't told of at once.

| Condition | Answered when |
|---|---|
| `job N` (or `job N done`) | The job is done, well or not; the reply is the job's own, as `job N` gives it. A job this run hasn't got is `not_found` at once |
| `audio playing\|paused\|stopped`, `audio at SECONDS` (or `track …`) | A track is playing; one is loaded and paused; none is loaded; one is at SECONDS or later |
| `video playing\|paused\|stopped`, `video at SECONDS` | The same for the video on screen |
| `screen SCREEN good\|starting\|off\|trouble` | The screen's health, as Settings › Screens shows it (`screen.health` events say each change). A name no screen has is `not_found` at once |
| `voxlive\|timelychurch\|canva connected\|disconnected` | The connection is up or down (`on`/`off` and `up`/`down` are the same words) |
| `remote on\|off` | Remote Control is listening, or not |

    $ sp until job 2
    Saved river-video.sppack: 1 song, 1 video (1 MB).
    $ sp until audio at 30 --timeout 45
    audio at 30: yes, after 12.4 s.
    $ sp until screen "HDMI main" good --timeout 10; echo $?
    screen HDMI main good: not within 10 s.
    7

`--json` gives `data.until` (its words), `met`, `waited_ms`, and `now`, what the thing is now:
`{"loaded", "playing", "seconds"}` for a track or video, `{"health"}` for a screen,
`{"connected"}` for a connection. A job's reply is the job's (`job`, `run`, `done`), with `until`,
`met` and `waited_ms`; a job still going when the time is up is refused as `timeout`, with `done`
false. What holds already is answered at once (`waited_ms` 0), and `--timeout 0` never waits.
`sp CMD --wait` waits for its job with `until job N`, asked again while the job goes on; with an
app from before `until`, it asks `job N` as it did.

`until` is for the command line. Remote pages and keys are refused it (they are sent each change
as it happens); an assistant's is answered at once with what is so now, if its policy lets it
through.

### Revisions and if-rev

Songs, playlists, themes, screens and stage layouts each have a revision, a word that changes
whenever the thing does: `songs`, `song info`, `song text SONG`, `slide SONG N`, `screens` and
`stage layouts` give it as `rev` in their JSON, and `playlists --rev` and `themes --rev` list
each playlist and theme with theirs (`data.playlists`: `name`, `rev`; `data.themes`: `id`,
`name`, `rev`). `slides SONG` and `playlist NAME` give lists without one: read the song's or
playlist's `rev` first, then the list, so a change made in between is caught.

A change's reply names what it made, changed or removed in `data.changed`, each with its kind
(`song`, `playlist`, `theme`, `screen`, `layout`), `id` (a playlist's is its name), its name
(`title` for a song) and its revision now, or `removed: true`:

    $ sp song rename "River Copy" to Stream --json | jq -c .data.changed
    [{"kind":"song","id":"829a…","title":"Stream","rev":"5c1e…"}]

`--if-rev KIND:ID=REV`, given once or more, makes a change depend on what was
read: if any of those things is at another revision now, nothing is done, and the reply is
`changed` (exit 5) with `data.moved` (the keys that moved on) and `data.current` (each key's
revision now, null for one that is gone):

    $ REV=$(sp songs --json | jq -r '.data[] | select(.title=="River Song") | .rev')
    $ ID=$(sp songs --json | jq -r '.data[] | select(.title=="River Song") | .id')
    $ sp slide text "River Song" 1 "New words" --if-rev "song:$ID=$REV"
    $ sp slide text "River Song" 1 "Newer words" --if-rev "song:$ID=$REV"; echo $?
    River Song changed since it was read, so nothing was done. Read it again, then try once more.
    5

A playlist is named by its name (`playlist:Sunday=REV`). `--if-rev` is sent with version 3 of
the socket's protocol, which an app from before it refuses, rather than make the change
unchecked. `sp` may name any kind; a remote page or an AI assistant only the kinds it may read
(`refused_role` or `refused_assistant` otherwise, with nothing of the thing in the reply).

## Running the show

| Command | Does |
|---|---|
| `go SONG [SLIDE]` | Puts a slide of a song of the library on screen (the first if SLIDE is left out); SONG may be its stable id (from `songs --json`). The window stays as it is: its view, its playlist, open item and song, the Bible page and the Edit view. So to edit the song, open it first: `select SONG`, then `view edit`. [What Next does then](#next-after-a-command) |
| `playlist go ITEM [SLIDE] [in PLAYLIST]` | Opens a playlist item as a click does: a song, or a passage on the Bible page, and with SLIDE puts that slide on screen. Continuous then follows the playlist. A picture or video, or a media playlist, has one thing to show: `1` shows it (or plays the media playlist round and round); without it, it is only opened. One of the announcements (what plays or last played on the Announcements layer, what a macro plays there, the Canva Sync playlist's) plays on the Announcements layer, as a click on its tile does: "Playing Bars.mp4 on the Announcements layer." A picture or video that is missing or can't be read, or a media playlist with nothing to play, is refused with `1`, saying why. With a reference begun on the Bible page (in front, or the item is a passage), or a Bible slide in the editor and a passage asked for, the item isn't opened: the slide still goes on screen, and [the reply says so](#not-opened) |
| `next`, `previous` (or `back`), `first`, `last` | As the arrow keys, Home and End; a switched-off slide is passed over and an arrangement is followed. Like the keys, `next` and `previous` act on the open item: with another item of the playlist opened (`sp playlist go ITEM` without a slide, a click on its row), they start it at its first slide, also after a reading from the Bible page or a song from a library has been shown and cleared (while one of those is still on screen, they go on with it and the item opened waits, until `next` at its last slide starts the item opened; `previous` at its first slide stays, and Enter starts the item opened at once). An opened picture or video that is missing or can't be read is gone past while words are on screen, and with none on (or hidden), or at their end, refused, saying why; so is a media playlist with nothing to play, except that the reply is `ok` with why as its text. An opened picture, video or media playlist that is on the media layer already isn't put on again: with words on screen they go on with those, and with the words hidden too (Hide the Words): `next` shows the song's next slide with its words; and with no slide on, to the song or Bible passage after it or before it in the playlist (with Continuous off they stay: "Continuous is off. On screen: Garden.png."); it stays on behind the words. So `next` does at the last slide of a reading or song from outside the playlist, where the item opened would come: it is up already, so on from it. Words cleared while it is up (`clear slide`) are gone on with first, up to their last slide, or back to their first, and then on from whichever of the two is later in the playlist (`previous`: earlier), or, with a song or reading from outside the playlist, from the picture; so it is when it has come off since (a video at its end, `clear media`), and it isn't started again, also when its row has been opened again, which only lines it up (Enter, a click on its tile, `playlist go ITEM 1` or `media show` starts it). `clear all`, or putting other media on, forgets them. For one on the Announcements layer they still start it, which changes nothing. At the end of a song, with Continuous on, they go on into the next song or Bible passage (or back into the item before); at either end of the playlist, or with Continuous off, the reply starts with why nothing changed, and its `data` is `{"at_end": true}` (the window says nothing then, and a page needn't either). While a slide picked in the window waits for Enter (what the find box or Scripture Lookup opened), they go on with what is on screen, and with nothing on screen they put nothing on and reply "Press Enter to put the picked verse on screen." (or slide). On a slide whose parts come at clicks, `next` and `previous` go through those first, and the reply says the click: "On screen: Harvest Talk, slide 3 of 8, step 2 of 7." (`click` and `clicks` in the data). A click at which the presentation did something SoftPresenter doesn't show counts too |
| `next --aim ITEM [--rev REV]`, `previous --aim ITEM [--rev REV]` | Next or Previous as if ITEM (its number, title or `uid` in the playlist in front: a `uid`, from `playlist --json`, names the item exactly wherever it has been moved to, and needs no `--rev`; one no longer there is refused) were the open item and nothing were picked: for a page or script that keeps its own open item, as the remote control page does. An item it starts goes on screen without becoming the window's open item, and the window's picks, chosen song and page stay as they are. With `--rev` (the playlist's `rev` from the remote control state), a playlist changed since is refused: "Sunday has changed since it was last looked at; look again and try once more." |
| `next --going-on`, `previous --going-on` (also with `--aim ITEM`) | Next or Previous only while a slide is on the audience's layer, with its words hidden or not. With none there, it is refused with `nothing_done` and nothing starts: "Nothing is on screen to go on from, so nothing was put on screen." A picture, a video, a message or a countdown on screen is no slide. For a page or script whose press means "go on in what is on screen", as the remote page's Bible sends it, so that a press just after a clear doesn't start the open item |
| `go --aim ITEM [SLIDE] [--rev REV]` | A slide of that item of the playlist in front on screen (its first without SLIDE; SLIDE is its number, or for a song also the slide's id, `"#ID"` from `slides --json`, which finds it wherever it stands by now and is refused with `not_found` once it is gone; a picture, video or media playlist with `1` or nothing, on the Announcements layer when it is one of the announcements, as with `playlist go`), without opening the item in the window or choosing its song there. A picture or video that is missing or can't be read is refused, saying why, and nothing on the screens changes. [What Next does then](#next-after-a-command) |
| `group NAME\|LETTER [in SONG]` | A group's first slide on screen: `group chorus`, `group c`, `group "verse 2"` (without SONG, in the song on screen, or the one a command put up if it was cleared). The window stays as it is, as with `go SONG` |
| `hotkey KEY` | The slide with that hot key, in the song on screen (or shown) |
| `select SONG` | Shows a song's slides in the window without putting anything on screen |
| `words hide`, `words show` | The window's Hide the Words and Show Again keys, carried out as the keys are: `words hide` takes the words off the slide on screen and keeps its background and media ("Nothing is on screen" is refused); `words show` puts hidden words back, or with none hidden brings back the slide the last clear took off while its place still holds it. The reply says what changed ("The words are hidden; the background and media stay. On screen: …"); `status` has `words_hidden` |
| `show-all` | Everything on the slide on screen, as it is after its last click, for a slide whose parts come one step at a time (a build that waits for a click, or a slide from PowerPoint): "All 7 steps are shown. On screen: …", with `click` and `clicks` in the data (`{"click":7,"clicks":7}`). What leaves at a click has left. Hidden words come back with it. With nothing left to come it changes nothing: "Everything on the slide is shown already. On screen: …" (with the words hidden, that the slide has no steps left, and the words stay hidden). With nothing on screen it is refused. `previous` then takes the steps back one at a time |
| `pick`, `pick SLIDE`, `pick next\|previous` | The slide picked to go on screen next, as a click set to pick in Settings › Keys picks one: `pick` reads it (JSON `picked`: `song`, `slide`, `slides`, `kind`, `id`, null with none; and `from`, what `pick SLIDE` picks a slide of now, with `song`, `slides`, `kind` and `id`), `pick 3` picks slide 3 of the song the window shows (in the Bible view, verse 3 of the passage it shows; a slide switched off or on screen already is refused), and `pick next` or `previous` moves the pick along the order sung, as → and ← do while one is picked (at an end it stays, with `at_end` in the data). Nothing goes on screen; `status` has `picked` |
| `show-picked` | What Enter puts on screen, by the very function the key uses: the slide picked; otherwise, in the Service view, the open item of the playlist from its first slide (with a library listed, the song shown); in the Bible view nothing until a verse is picked, which is refused with why |
| `continuous on\|off` | Continuous: after a song's last slide, Next goes on to the playlist's next item |
| `clear [LAYER]` | Clears `slide`, `media`, `props`, `messages`, `audio`, `announcements`, or `all` (the default), which takes the message on the stage screens off too |
| `audience on\|off`, `stage on\|off` | The audience or stage screens (off hides their windows at once; NDI sends black, or all clear for a see-through screen) |
| `identify on\|off` | Identify Screens |
| `stage message TEXT`, `stage message clear` | Words for the stage screens only, also shown from Messages › Stage (`\n` starts a new line) |
| `stage layout SCREEN LAYOUT` | Which stage layout a stage screen shows |
| `stage objects LAYOUT` | A stage layout's objects, back first as they are drawn: each one's number, name, what it shows (an item such as the clock, words of its own, a shape, a picture, or a screen's picture) and where it is |
| `stage picture LAYOUT main\|SCREEN\|off` | A picture of what an audience screen shows, live, on a stage layout: the layout's screen picture shows `main` (the first audience screen, whichever that is) or the audience screen named, kept by its id so renaming it changes nothing; a layout with none gets one at the top right. `off` takes the layout's screen pictures away. A stage screen is never shown |
| `stage frame LAYOUT OBJECT x= y= w= h=` | Where one of a stage layout's objects sits, in the stage's pixels (1920 × 1080). OBJECT is its number in `stage objects` or its name |
| `stage layout new [NAME]`, `stage layout duplicate LAYOUT [as NAME]` | A stage layout, as the Stage editor's New makes it ("Layout N", as the first built-in layout), or a copy of one after it ("… copy"). A layout open in the editor stays open; the new one isn't opened |
| `stage layout delete LAYOUT` | Deletes a stage layout at once, as the editor's Delete (it asks nothing): `sp undo` puts it back. The last one stays; stage screens that showed it show the first layout |
| `stage layout rename LAYOUT to NAME`, `stage layout move LAYOUT up\|down\|N` | Renames a stage layout; moves it one place up or down the list, or to number N. A screen called one of these words is reached by its number in `stage layout SCREEN LAYOUT` |
| `test bars\|grid\|white\|off` | A test pattern on the audience screens |
| `test wall [SCREEN]` | The wall test picture on every screen, stage screens too, or on one: drawn at the screen's true size, with its very edge, its middle, numbered squares, a circle, grey steps, lines one pixel wide, a moving bar, and its name, size and rate; `test off` takes it off |
| `view service\|bible\|edit\|themes`, `view words [SONG]` | Switches the window's view (`show`, the Service view's old name, still works; `themes` is the Edit view on the themes; `edit` is the Edit view on a song's slides); `view words` opens Edit Words, the song's words as text (`view reflow`, its old word, still works); words being typed there for that song stay. From a page, a button, a deck or an assistant a view is refused (`editing_at_computer`) while something another view would take away is unfinished at the computer: the Edit view open, a name being typed, a reference begun on the Bible page |

<a id="not-opened"></a>
**Something unfinished at the computer.** `playlist go`, `song new` and `song import` open what they
name, make or bring in, but never over something the operator has begun. `playlist go` leaves a
reference begun on the Bible page; `song new` and `song import` leave that page with one begun, an
editor open, and words, a title or a playlist's name being typed. The rest of the command is done,
and the reply ends "Not opened: something is unfinished at the computer.", or, for a reference,
"Not opened: a reference is being typed on the Bible page at the computer (ps 11)."; `playlist go`
without a slide has nothing else to do, so it is refused with those words. So is `bible REFERENCE`
without `--show` while a reference is begun, as it would take its place; one that can't be looked up
never changes the page's field. A reference is begun for a minute after the last key typed in it,
and only until it is looked up or its passage goes on screen, from the page or by a command. Slides still being made, or a
large bundle still being read, are looked at again when they are done.

<a id="next-after-a-command"></a>
**Next after `go SONG`, `go --aim`, `group` or the song step of a macro a command started.** The window stays on what it has open, and
Next (from anywhere) goes on in the song on screen. A song the playlist in front has is taken as
that item: with Continuous on, Next goes on from its end into the item after it, and the window's
open item stays the open one. After a song the playlist doesn't have, Next starts the window's open
item. Once a song is chosen, or another item opened, in the window, Next goes by that again. `first`
and `last`, and `group` with no song named, are the song's too, on screen or cleared, until a song is
chosen or a slide clicked in the window: opening a picture, a passage, a placeholder or a header there
doesn't change that. A macro started in the
window (a click, a key, or an action of a slide put up there) chooses its song there instead.

    $ sp go "River Song"
    On screen: River Song, slide 1 of 3 (Verse 1).
    $ sp next
    On screen: River Song, slide 2 of 3 (Verse 2).
    $ sp go "River Song" 9
    River Song has 3 slides; there is no slide 9.
    $ sp playlist go 3 2 in sunday
    On screen: Harbour Lights, slide 2 of 2 (Chorus).
    $ sp playlist go 4 2 in friday       # a saved Bible passage
    Psalms 117:1-2: On screen: Psalms 117:1-2, slide 2 of 2 (Psalms 117:2).
    $ sp go "Blessed Assurance"
    On screen: Blessed Assurance, slide 1 of 7 (Verse 1).
    $ sp group chorus
    On screen: Blessed Assurance, slide 3 of 7 (Chorus).
    $ sp group zzz
    Blessed Assurance has no group zzz. Its groups: Verse 1, Chorus, Verse 2, Verse 3.
    $ sp continuous on
    Continuous on: after a song's last slide, Next goes on to the playlist's next item.
    $ sp clear bogus
    Clear what? “bogus” isn't a layer.
    $ sp stage message "Two minutes\nthen the sermon"
    On the stage screens: “Two minutes
    then the sermon”
    $ sp stage picture "Words and Next" "HDMI main"
    Words and Next shows what HDMI main shows, at x=1240 y=130 w=640 h=360.
    $ sp stage frame "Words and Next" "Screen: HDMI main" x=1200 y=300
    Words and Next: Screen: HDMI main at x=1200 y=300 w=640 h=360.
    $ sp stage picture "Words and Next" Band
    Band is a stage screen; a screen picture shows an audience screen: main, Screen 1, HDMI main.
    $ sp test bars
    Colour bars on the audience screens.

A song put on screen with `go` is opened from the library, so Next stops at its last slide even
with Continuous on (unless an item of the playlist has been opened since, which Next then
starts); open it with `playlist go` to run through the playlist.

## Media and video

An NDI item in the media bin can be shown and cleared like other media. While it is on the
Media layer, `sp status --json` includes its full network name in `media_ndi_source`. A camera
or a capture card of this computer added as a video input is shown and cleared the same way,
and `media_ndi_source` has its device's name. For a camera or capture card, `sp media show`
waits up to five seconds for a picture or an opening error when an output or Program preview
shows the Media layer. If the wait runs out, the reply confirms the selection and says that
no picture has arrived yet. If opening fails during the wait, the reply gives the reason and
says where the device stays selected, on the screens or only in the
Program preview. SoftPresenter keeps trying while the device is needed. A device already known
to be unplugged is refused before selection. With nowhere showing the Media layer, the command selects an available input
and replies immediately.
`sp inputs` lists the inputs there are, and `sp media input add` makes a tile for one, as the
Add a video input window does (see below). Media
playlists use the picture time for NDI items, including any time set for the individual item.

| Command | Does |
|---|---|
| `media add FILE…` | Adds pictures or videos to the media bin, as dropping them on the window does. The reply comes once the pictures have been read (12 seconds at most), and says why one couldn't be; one still being read then is named (`data.being_read`), and may leave the bin again. A video's comes at once. A new video that is taller than it is wide (as it is shown, turned as its file says) is shown whole, `scaling=fit`, from the moment its size is known; any other, and every picture, fills the screen |
| `media samples` | Adds the sample backgrounds the bin hasn't got (six pictures and a looping video that come with the app), copied into the library's Media folder and gathered in a media playlist called Sample Backgrounds, which opens in the bin; run again, it puts back only the missing ones, into the same playlist. `sp undo` takes the whole add away. They are copied while the window goes on, and `sp` waits for them; when that takes longer than 12 seconds (a slow drive), it says so on the error output and goes on waiting. If SoftPresenter quits first, none go in, and `sp` says so. Not from the remote page |
| `media copy ITEM` | Copies the item's file into the library's Media folder, as Copy into the Library in its menu does, so that it shows without the drive or folder it is in; the original is only read. The item can be shown meanwhile and takes the copy once it is whole. `sp` waits until it is there and says how it went; to a page the reply comes at once, with the job's number (`data.job`) and `data.in_library` false. One in the library already is said to be (`data.in_library` true). While a video or a live input is on the screens nothing is copied: the reply says so, and `sp` doesn't wait. Copies go one after another and leave 2 GB of the disk free (one made by itself 10 GB, or a tenth of the disk if that is less). Another item with the same file has a copy of its own. Refused: a video input, which has no file, and a file in a folder that a media playlist follows; for a file on a share that doesn't answer the reply says so at once, and it is copied when the share is back. What is added from a stick, an outside disk or a share on the network is copied by itself, with no command; more than 20 GB at once is asked about first (`notices answer N copies:copy`) |
| `media show ITEM`, `media next`, `media previous` | A picture or video behind the words; the next or previous one in the bin (it wraps around, and passes over one that can't be shown now; with no other to show it is refused). A picture still being read (one just added, or right after a start), or a video just added whose tile has no picture yet, is read next and goes on the screens once it has been: until then they keep what they show, as they do if it can't be read, and a later show or clear of the media takes its place. The reply waits for it (10 seconds at most) and says why it couldn't be read, or that it isn't shown yet: it still goes on the screens once it has been read, however late, unless something else is shown or the media is cleared; to a page it comes at once, with `{"media": "being_read"}` as its data. `ITEM`, here, in the other media commands and in a macro's `media` and `announce media` steps, is its number in `sp media`, its name, or its id (what the remote page sends, since numbers change when the bin is put in another order) |
| `media set ITEM scaling=fit\|fill\|stretch loop=on\|off` | How an item fills the screen, and whether a video loops. A new video's `scaling` follows its shape (see `media add`) until it is set here or in its menu; the reply says how it is shown |
| `media move ITEM earlier\|later` (or `left\|right`), `media move ITEM to N` | Moves an item one place in the bin's order, which All Media shows and `sp media` lists, or to a place by its number, as dragging its tile does. What is on screen stays on screen. The order is kept |
| `media delete ITEM --yes` | Takes an item out of the bin. The file stays where it is, except one sent from a Remote Control page (in the library's `Media/Uploads`), which is deleted with it unless another item shows it; the reply says which. Where it is still used is said first, and `--dry-run` says it too. A file sent from a page that nothing uses any more (left by an earlier version) is named in the log when SoftPresenter starts: `sp media add FILE` puts it in the bin, and deleting it there deletes the file. Several at once: `media delete 1,3 --yes`, `media delete 2-4 --yes`, `media delete "#3f2a" "#9c1d" --yes`; all are found first, and one not there deletes none |
| `media --ids` | The bin's names as `media` gives them, and `media`: each item's `number`, `id`, `name` and `kind` (`picture`, `video`, `input`), and for a picture or video `in_library` (its file is in the library's folder) and `being_copied` (it is being copied there, or waits to be) |
| `inputs` | The video inputs the Add a video input window offers, numbered in its order: the NDI sources on the network first, then this computer's cameras and capture cards, then AirPlay (an iPhone, iPad or Mac screen). Each says how it comes in (NDI and its computer, or USB, Card, Built in, Camera), the tiles already made for it, and its trouble where it has one (no signal, not sending, in use elsewhere…). Asking looks for them, on the network and on the computer, as the window does while it is open and for ten seconds after: a source found in the meantime is in the next `inputs`, and the reply says when it is still looking. It says too when NDI isn't installed. JSON: `inputs`, each with `number`, `name`, `source` (an NDI source's whole name, a device's name), `kind` (`ndi`, `usb`, `card`, `builtin`, `other`, `airplay`), `computer`, `tiles` and `trouble`; `looking`, `devices_looking`, and `ndi` (`installed`, `not_installed`, `getting_ready`, `failed`) |
| `media input add INPUT` | A tile for a video input at the end of the bin (and of the media playlist shown, if it is arranged by hand), named after it, as a card clicked in Add a video input. INPUT by its number in `inputs`, the id a page gets for it, its whole name (`"STREAM-PC (Camera 1)"`) or its own (`"Camera 1"`). An input with a tile already gets one more, as in the window, and the reply says so; AirPlay has one tile, and making it switches AirPlay on (from a page or a phone not always, and at a Room box never: [AirPlay](#airplay)); it shows the device's screen whole (`scaling=fit`) until `media set` or its menu says otherwise. `media show` of it is refused, saying how to show a screen, until a device does; its picture comes off the screens when that device goes, and another device's is shown only when it is asked for again. The first camera added has a Mac ask whether SoftPresenter may use cameras: the reply says that the computer is asking, or that the camera may not be used (`data.camera_access`, as in `inputs`) |
| `media input set ITEM to INPUT` | Another input for an input tile; the screens follow if it is up. Its name follows only if it was still its old input's |
| `media input rename ITEM [to NAME]` | An input tile's name; without `to NAME`, its input's own name again. A name with the word "to" in it is given in quotes |
| `media input mute ITEM on\|off` | Whether an input tile's sound is heard when it is up, kept with the tile (`video mute` changes the one up now) |
| `backdrop` | The backdrop: the one picture the audience screens show where they would be black, its size (fill the screen, or fit inside it) and whether it always stays up. JSON: `backdrop` with `name`, `size`, `keep` and `missing`, or `null` with none |
| `backdrop set PICTURE [--fit\|--fill] [--keep\|--no-keep]` | Makes a picture the backdrop. `PICTURE` is a picture file on this computer (it does not go into the media bin) or a picture in the media bin by its name; never a video or a video input. SoftPresenter keeps its own copy, so the file can be moved or the bin's item deleted afterwards. The backdrop there is stays until the new one has been copied, and the reply comes then (after 12 seconds `sp` says on the error output that it is still being copied, and goes on waiting; if SoftPresenter quits first, the picture doesn't go in, and `sp` says so). `--fit` shows all of it with black at the sides, `--fill` (the start) fills the screen and may cut the edges; `--no-keep` lets it go when SoftPresenter quits, `--keep` (the start) has it there at every start. The size and whether it stays are kept when the picture changes, and `backdrop set --fit` (options alone) changes them for the backdrop there is. `sp undo` takes a change of picture back. Not from the remote page, and not for AI assistants |
| `backdrop clear` | Takes the backdrop away: the screens are black again when nothing is showing |
| `video play\|pause\|restart`, `video seek SECONDS`, `video loop on\|off`, `video mute on\|off` | The video behind the words. Mute, without `--layer`, mutes what the row's SOUND key mutes: the video the row shows (one on the Announcements layer over the slides first), and with no video there the live NDI media item, saving its mute setting (with `--layer media`, the NDI item only while no video plays behind the words). A program paired to run the show only (the Buttons role, [remote-api.md](remote-api.md#what-buttons-may-send)) is refused `video loop` and muting an NDI item, which are both saved |
| `video status` | The playing video's end action and points and the level every video plays at (`volume`), plus its current place in JSON. On a Mac, a video with sound waits for the sound's output to start (a display or TV asleep): the reply says so, and `waiting_for_sound_output` is true |
| `video … --layer announcements` | Each `video` command above, after what it is to do, for the Announcements layer's video instead (`--layer media`, or nothing, is the media layer's), as the row under the preview has the keys of either: `video pause --layer announcements`. Refused with "No video is playing on the Announcements layer." when it plays none. On that layer `video end next` stops, as `stop` does, so the show behind isn't moved |
| `video level`, `video level 0-100` | Every video's level, on either layer, as VOLUME under the preview and Settings › Sound set it: read (JSON `level`), or set and given at once to every video playing (a muted one stays silent), and kept with the settings |
| `video end stop\|clear\|loop\|next` | Keep the end action with the media item. The reply, and `video loop on\|off`'s, says what will happen at the end: "At the end: clear. The video is taken off." In a media playlist the playlist decides (the video plays to its end and the playlist goes on; as its only item it loops only set to LOOP), so it says the choice is kept for when the video plays by itself, and what the playlist will do. |
| `video starts-at\|ends-at here\|SECONDS\|reset` | Keep or reset a playback point on the media item |
| `media-playlist play NAME`, `media-playlist stop` | Plays a media playlist item after item (behind the words, or over the slides when it is set to always play on the Announcements layer), or stops one behind the words going round: what is on the screens stays up, and what hasn't come yet doesn't come. With none going round there, `stop` ends the one on the Announcements layer that is set to always play there, and clears the layer (`announce stop` clears whatever plays there). The reply says which it stopped, that none was playing, or which one still plays on the Announcements layer. When its first picture can't be read, the playlist goes on to one that can and the command is done all the same (with none it stops, and the command is refused): the reply says so first, with the picture's name and why (`data.media`: `not_read`) |
| `media-playlist new NAME`, `media-playlist add ITEM… to NAME`, `media-playlist remove ITEM… from NAME`, `media-playlist delete NAME --yes` | Makes and fills media playlists |
| `media-playlist items NAME` | What is in a media playlist, in the order it plays: each item with whether it is off and how long it is shown: a picture for its time, a video to its end or, with a time of its own, for that time if its end doesn't come first (JSON: `playlist`, `seconds`, and `items` with `name`, `id`, `kind`, `off`, `seconds`, `own_seconds`; a video's `seconds` is its own time, and null when it plays to its end) |
| `media-playlist off ITEM… in NAME`, `media-playlist on ITEM… in NAME` | Switches items of a media playlist off (they stay in it, and it passes over them when it plays, on the media layer or the Announcements layer) or on again; while it plays, from its next step |
| `media-playlist seconds NAME N\|usual`, `media-playlist item-seconds ITEM… in NAME N\|usual` | How long the playlist shows each picture (8 seconds as usual), and a picture's or a video's own time in it; 1 to 3600. A video plays to its end unless it has a time of its own: then the playlist goes on after that time, or at the video's end if that comes first. `usual` gives a picture the playlist's time again and has a video play to its end |
| `media-playlist announce NAME on\|off` | Always Play on Announcements Layer, in the playlist's menu: however the playlist is started (Play This Playlist, `media-playlist play`, a click on it in a playlist, the keys, `playlist go`), it plays on the Announcements layer, over the slides; a click on a picture or video in it while the media strip shows it plays it there from that item. Kept with the playlist until switched off. It stands over its tiles and on its own tile, and in `media-playlist items` (JSON: `announce`). `media show` still puts its item behind the words. Off, a click still goes there while the playlist plays there, while a macro's step plays it there, or while it follows Canva Sync's folder |
| `media-playlist follow NAME FOLDER\|off` | A media playlist that follows a folder: its pictures and videos come and go with the folder's (each joins the bin a moment later, once it has been read; one the folder brought in leaves the bin with its file unless something else uses it) |

    $ sp media add pics/Blue.png pics/Bars.mp4
    Added 2 to the media bin: Blue.png, Bars.mp4.
    $ sp media samples
    Added 7 sample backgrounds to the media bin, in the playlist Sample Backgrounds.
    $ sp media show bars
    Showing Bars.mp4.
    $ sp video seek 1.5                  # at once
    The video's length isn't known yet (it has only just started); try again in a moment.
    $ sp video seek 1.5                  # a moment later
    The video is at 1.5 seconds.
    $ sp video seek 99
    The video is 3 seconds long.
    $ sp media move bars earlier
    Bars.mp4 is now number 1 in the media bin.
    $ sp inputs
    Video inputs (2):
      1. Camera 1 (NDI · STREAM-PC)
      2. USB Capture HDMI (USB): no signal
    $ sp media input add "Camera 1"
    Added the video input STREAM-PC (Camera 1) to the media bin as Camera 1 (number 3).
    $ sp media input rename "Camera 1" to Pulpit
    Camera 1 is called Pulpit now.
    $ sp media set blue loop=on
    Blue.png is a picture: loop is for videos.
    $ sp media-playlist play walk-in
    The media playlist Walk-in has nothing in it to play.

## Messages, props, timers and macros

| Command | Does |
|---|---|
| `message show NAME`, `message hide [NAME]` | Shows a message over the slides, or takes it off: `message hide` takes off whatever message is up, as the typing field's Take off does, and `message hide NAME` (or its id, as `messages --json` has it) that message only, as its card does (one that isn't up stays as it is, and the reply says so) |
| `message show --text WORDS` | Shows words at once, using the same message as the typing field at the top of the Messages tab ("Quick message" when first made with the window in English). As the field shows them, the words go in a band at the foot of the screens and stay until taken off, whatever look or leave time that message was given. It keeps its name if renamed and is kept outside the tab’s Saved list. |
| `message new NAME [WORDS]`, `message set NAME text=… leaves=SECONDS\|never name=… look=band\|box\|lower_third`, `message delete NAME` | Makes and changes messages (a message deleted goes at once; `sp undo` puts it back). With `--json`, `message new` gives the new message's `id` and `name` in `data.message`. `look=` is the Messages tab's Look: a band across the bottom, a box in the middle, or a lower third; a message on screen shows a new look when it is next shown. A room phone may change all of it |
| `prop show NAME`, `prop hide NAME` | A prop (a logo, a lower third) over the show |
| `prop new NAME [PICTURE]`, `prop delete NAME` | A prop showing a picture, or its name in words. With a picture the prop is made, and the reply comes, once the picture has been copied into the library (after 12 seconds `sp` says on the error output that it is still being copied, and goes on waiting; if SoftPresenter quits first, the prop isn't made, and `sp` says so) (deleted at once; `sp undo` puts it back) |
| `prop rename NAME to NEW`, `prop duplicate NAME`, `prop move NAME up\|down\|N` | Renames a prop, copies it (after it, "… copy"), or moves it one place up or down the list, or to number N. A prop open in the editor stays open; a copy isn't opened |
| `prop set NAME key=value…` | The Props tab's settings: `name=`, `clears=SECONDS\|on\|off` (Clears itself; `on` is 30 seconds, as the switch starts) and `picture=ITEM`, a picture of the media bin that becomes all the prop shows (one step for `sp undo`, as the tab's Picture is). Nothing changes when one setting is wrong; a prop on screen shows the change when it is next shown. Its objects are changed with `object … prop NAME` |
| `prop link PROP OBJECT fields\|picture PATH\|fill PATH [/ PATH]\|show-when PATH\|off [WHAT]` | What live values one of a prop's objects follows, in the same words as `slide link` ([Live values](#live-values)). A prop on screen shows the change at once and keeps its time there; `sp undo` takes it back. `props --json` gives a prop on screen that follows values its `shown_words` and `shown_pictures`, as the screens show them. The object is named as `object … prop PROP` names it: its number, name or `#ID` |
| `timer start\|stop\|reset NAME` | A timer |
| `timer new NAME countdown M:SS \| to HH:MM [on DAYS] \| up [to M:SS]` | A timer counting down from a length (`30` alone is 30 minutes), down to a time of day (`23:00` or `11:00 pm`), or up. With `on` and days of the week (`on sunday`, `on sun,wed`) a countdown to a time of day counts by itself on those days, every week, from midnight to its time (`0:00` is refused with days). It goes on a screen only when it is shown. Replies show the target in the app computer's clock format |
| `timer set NAME countdown …\|to …\|up …\|days DAYS\|off\|overrun on\|off\|clear on\|off\|name NEW`, `timer rename OLD to NEW`, `timer delete NAME` | Changes a timer, or deletes it (at once; `sp undo` puts it back). As its settings in the window: a new length keeps it running, and another kind starts it again, stopped. `days sun,wed` sets the days a countdown to a time of day counts by itself, `days off` none; a new time keeps them. `clear on` is the window's Clear after zero, for a countdown: the message or prop that shows it, or its box on a slide, leaves the screens a second after it reaches zero, and stays when somebody shows it again. A new name goes into every message that shows the timer, in the same change; a name another timer has is refused |
| `macro run NAME` | Runs a macro's steps in turn. A step whose message, prop, timer, song, picture, media playlist or version is gone, or whose picture or video can't be shown now, does nothing: the reply names each (`data.did_nothing`, each with its `step`, what it `does` and, for one that can't be shown, `why`). When a step's picture is still being read, the reply waits for it as `media show`'s does; one that isn't shown after all is said first, before the rest (`data.media`: `not_read`, `not_shown`, or `being_read` when it takes longer), and the macro has run |
| `macro new NAME`, `macro add NAME STEP [then STEP…]`, `macro remove NAME N`, `macro delete NAME` | Makes a macro and gives it steps (deleted at once; `sp undo` puts it back) |
| `macro step NAME N STEP` | Step N does STEP instead, at the same point among the steps (STEP in the words `macro add` takes; one step) |
| `macro move NAME N to M` | Step N becomes step M; the steps between close up |
| `macro startup NAME on\|off` | Runs the macro when SoftPresenter opens, or not (start-up is a macro: Settings has no start-up choice of its own) |
| `announce SONG [--slide N]`, `announce media ITEM`, `announce media-playlist NAME [--from ITEM]`, `announce stop` | Plays something on the Announcements layer, going round until it is cleared: a song's slides in turn (from its first, or from slide N, by its number or id; a disabled one is refused), each for its Go to Next time or 8 seconds, a picture, a video (looping), or a media playlist's pictures and videos in turn, from its first. With `--from ITEM` (one of its own, by name, number or id) it does what a click on that item does: it starts there, and is left as it is if that is what plays. It goes round by itself: `stop` (or `clear announcements`) ends it, and a slide going on screen takes it off every screen that shows slides. A macro's step has no `--slide` or `--from` |

Each entry in `messages --json` has `quick: true` for the message used by the typing field and
`message show --text`, or `quick: false` for a saved message.

Macro steps: `clear all|slide|media|props|messages|audio|announcements`, `show|hide message NAME`,
`show|hide prop NAME`, `start|stop|reset timer NAME`, `audience on|off`, `song SONG`,
`media ITEM`, `announce SONG|media ITEM|media-playlist NAME` (on the Announcements layer),
`canva sync`, `version NAME [keep]|usual` (a [theme version](#theme-versions), kept until switched
back or not, or the usual look). Steps are parted by `then`, or by `;` inside one quoted argument. A macro's name
may hold a number or a step's word ("Macro 1", "Start service"); `macro step` takes the number
just before the step as the step's. `sp macros` marks a macro
that runs when SoftPresenter opens, and says what a step names that has gone, such as "Play on
the Announcements Layer: (a song no longer in the library)" or "Show Prop: (a prop that has been
deleted)".

    $ sp macro new "Before service"
    Made the macro Before service; give it steps with macro add Before service STEP.
    $ sp macro add Before service announce media-playlist Announcements
    Before service: added Play on the Announcements Layer: Announcements.
    $ sp macro startup Before service on
    Before service runs when SoftPresenter opens.

    $ sp message new Parking "Car with lights on: ABC 123"
    Made the message Parking: “Car with lights on: ABC 123”.
    $ sp message set Parking leaves=30
    The message Parking: leaves after 30 s.
    $ sp message show --text "Welcome, everyone"
    Showing “Welcome, everyone” (kept as the message Quick message).
    $ sp timer new Sermon countdown 30:00
    Made the timer Sermon: it counts down from 30:00.
    $ sp timer new Service to 10:30am
    Made the timer Service: it counts down to 10:30.
    $ sp timer set Service days sunday
    The timer Service counts by itself every week on Sunday.
    $ sp timer new Bad countdown abc
    abc isn't a length of time: say 5:00 (minutes and seconds), 1:15:00, or 30 (minutes).
    $ sp prop new Logo pics/Blue.png
    Made the prop Logo, showing a picture.
    $ sp macro new Opening
    Made the macro Opening; give it steps with macro add Opening STEP.
    $ sp macro add Opening clear all then show prop Logo then start timer Sermon then song "Blessed Assurance"
    Opening: added Clear All; Show Prop: Logo; Start Timer: Sermon; Go to Song: Blessed Assurance.
    $ sp macro run opening
    Ran the macro Opening. On screen: Blessed Assurance, slide 1 of 7 (Verse 1).
    $ sp macro step Opening 2 hide prop Logo
    Opening: step 2 is now Hide Prop: Logo (it was Show Prop: Logo).
    $ sp macro move Opening 4 to 1
    Opening: Go to Song: Blessed Assurance is now step 1.
    $ sp macro move Opening 1 to 7
    Opening has 4 steps; there is no step 7.

## Live values

A live value is a piece of data another program changes during a service: a fundraiser's total,
a testimonial with a photo, the list of prayer needs. A text box shows live values through
fields in its words, such as `Raised {fundraiser.raised:money} of {fundraiser.goal:money}`, and
the screens show each change as it comes.

| Command | Does |
|---|---|
| `values`, `value list` | Lists each value: its name, kind, what `{NAME}` shows (for a list, which item of how many), when it was set and whether it is stale |
| `value add NAME [key=value…]` | Makes a value. It starts empty |
| `value edit NAME key=value…` | Changes its settings. `name=NEW` renames it |
| `value set PATH WORDS…` | Sets a value, or a part of one, to the rest of the line |
| `value set-many JSON` | Sets many values and parts at once from one JSON object: all of them, or none if one can't be set |
| `value clear PATH` | Empties a value, or takes a part of one away |
| `value next NAME`, `value prev NAME` | Shows a list's next or previous item. After the last comes the first |
| `value current NAME N` | Shows a list's item N, counted from 1 |
| `value remove NAME` | Removes the value. `sp undo` puts it back |

A name is 1 to 40 letters in any language, digits 0–9, spaces, hyphens and underscores. Upper
and lower case name the same value. Give a name with spaces as one argument.

**Kinds.** `kind=text` is the default. `kind=number` takes a finite number such as `1520`,
`-3.5` or `1e3`. `kind=picture` takes a picture's web address (`http` or `https`) or the file
name of a picture in the Images library; boxes show no words for it. `kind=record` holds named
fields, set as a JSON object. `kind=list` holds items, set as a JSON array, and one of them is
the current item. The items of a list are usually records. The shape inside a record or list is
the data's own: nothing is set up for it beforehand.

**Paths.** A path names a value and then the parts inside it, with dots between:
`fundraiser.raised` is a record's field, `needs.2.name` the name of a list's second item, and
`needs.current.text` the text of its current item. A path has at most 4 parts, the name
included.

**Setting.** `value set` takes the rest of the line as it is for a whole text, number or picture
value, and as JSON for a whole record or list. For a part inside one, words that read as JSON
(`15200`, `{"text": "Rest"}`) are taken as JSON, and other words as text. `value set-many` takes
one JSON object, each key a path and each value what it is set to:

    sp value add fundraiser kind=record 'prefix=$'
    sp value add needs kind=list every=8
    sp value set-many '{"fundraiser": {"raised": 15200, "goal": 50000}, "needs": [{"text": "Healing for Sam"}, {"text": "A job for Lee"}]}'
    sp value set fundraiser.raised 15250.50
    sp value set-many '{"fundraiser.raised": 15400, "needs.current": 2}'

A part set to what it holds already is no change. `value set` and `value set-many` never make a
value or change its kind: values are made at the computer with `value add`. `null` takes a part
away, the same as `value clear`. A list keeps its current item when it is set again, if it
still has that many items.

**Settings.**

- `decimals=0` to `6` and `grouping=on|off` (thousands apart, in the app's language) for numbers.
  The default is no decimals and grouping off.
- `prefix=` and `suffix=`, up to 20 characters each, around a number. Quote the whole setting
  when it has spaces, as in `'suffix= raised'`.
- `stale=SECONDS` is how long a value counts as fresh after it was last set, or after its source
  last said the same again (the same answer, "not modified", an unchanged file, or a stream still
  open, once anything was heard on that connection); `stale=off` is the default. Then `when_stale=keep` (the default) keeps showing it, `when_stale=hide` shows
  nothing in its fields, and `when_stale=text:…` shows up to 100 characters of your own in each.
  Setting a value to what it holds again counts as fresh.
- `pictures=FIELD,…` names the fields of a record (or of a list's records) that hold pictures,
  such as `pictures=photo`.
- `every=SECONDS` (1 to 3600) moves a list to its next item that often; `every=off` is the
  default.

**Fields.** A field in a box's words is `{PATH}` or `{PATH:FORMATS}`, and the box is linked to
Live values (the editors don't offer that link yet). The formats, apart by commas:

| Format | Shows |
|---|---|
| `money` | Thousands apart, and cents only when there are some: `$15,200`, `$15,250.50`. The currency comes from the value's prefix or suffix, or the field's |
| `thousands` | Thousands apart |
| `decimals=N` | N decimal places, 0 to 6 |
| `prefix=…`, `suffix=…` | Words before or after, in place of the value's own (up to 20 characters) |

`{needs}` shows the current item of a list of texts; a field naming a record or a picture shows
nothing. Anything else in braces stays as it is typed, and so does a brace in what a value holds.
A field names its value by name, so renaming a value empties the fields that use the old name
until they are typed again.

**Limits**, each refused with a reason: a JSON document up to 256 KB (and the command socket
takes 64 KB at a time); a list up to 500 items; a record up to 50 fields; texts up to 500
characters and 10 lines, with no control characters except line breaks; finite numbers only; and
a value up to 256 KB in all. The values are kept in `live-values.json` in the data folder, saved
at most every 2 seconds and at quit, and come back when SoftPresenter opens. The screens show a
change at once, and at most 30 times a second while changes keep coming, the latest each time.
What a value is set to is left out of SoftPresenter's log.

`values --json` and `status --json` give each value's `name`, `kind`, `shown`, `stale`,
`set_at` (when it was set to what it holds, in milliseconds since 1970, or `null`) and `value` (what it holds, as JSON). A list adds
`count` and `current` (from 1); `status` gives only its current item as `value`, `values` the
whole list. `value set-many` answers with the paths that changed, and `value next`, `prev` and
`current` with the item now current and how many there are.

**Objects that follow values.** Besides a box's fields, a picture can show a picture value, a
shape can be drawn to a share of its width (a progress bar), and any object can show only while
a value holds something: `slide link` below sets each on a slide's object, `prop link` on a
prop's (a fundraiser's total and bar that stay up over every slide) and `theme link` on a
template's own. A value with a picture changes as a
whole: while its new picture is coming, the screens keep what they showed of it, words and
picture, so a testimonial never shows a new name with the last person's face. Pictures from a
web address are fetched off the screens' thread, and never from this computer or its own
network. `status --json` gives the words of the slide on screen as the screens show them, as
`live.shown_words`, and the pictures values put on it, by what each value names, as
`live.shown_pictures`, when it follows values. [`docs/examples/fundraiser`](examples/fundraiser)
is a fundraiser and a prayer needs lower third, fed by a file, ready to run.

### Sources

A source is where values come from by themselves: a document fetched every few seconds, a
stream held open, or a file another program writes. [Live values: sources](live-values-sources.md)
is the whole guide.

| Command | Does |
|---|---|
| `sources`, `source list` | Each source: its name, kind, address (secrets hidden), and how it is doing (`live`, or why not) |
| `source add NAME fetch\|sse\|websocket\|file ADDRESS [options]` | Adds a source and starts it. `--map FROM=TO` sets the value `TO` from the part `FROM` of what it sends |
| `source edit NAME [options]`, `source remove NAME` | Changes or removes one |
| `source pause NAME`, `source resume NAME` | Pauses it at this computer, or runs it here. A paused source keeps its values and fetches nothing. One set to hide or change once stale (`stale=`) still does so on the screens |
| `source test NAME`, `source test NAME KIND ADDRESS [options]` | Tries once and says what each rule would set, changing nothing. Its reply waits up to 10 s; the window goes on meanwhile |

A source runs only at a computer where it was added or resumed. With a library synced or copied to
a second computer, it is paused there until `source resume`, and a notice says so the first time.

Everything but the list is done at the computer only: never from a remote page, a Stream Deck
or an AI assistant, as a source reads any address or file it is given; their list has each
source's name, kind and state only. A source that isn't there is `not_found` (`data.param`
`"source"`), words or settings written wrong `usage`, and a name already taken or more sources
than there may be `failed` ([codes](#codes-and-exit-codes)). A source's address, headers and
subscription are left out of the log, and its file or address out of `status`.
`status --json` has `sources`: each one's `name`, `kind`, `paused`, `phase` (`connecting`,
`live`, `backoff`, `paused`), `last_update_ms` and `last_contact_ms` (milliseconds since 1970),
`retry_in_ms`, `error` (a code) and `error_text`, `failures`, and `set_error` when what it sent
couldn't be set (a value not made with `value add`, say). A file named by its path alone is
found from the terminal's folder.

## Outputs

An output sends what is on screen to another program as it changes: OSC to a lighting desk,
a sound desk or show control; a folder of text files for a streaming program's "text from file"
source or a scoreboard program; or a webhook, a signed JSON request for each event, to Node-RED,
Home Assistant or a church's own system.

| Command | Does |
|---|---|
| `outputs`, `output list` | Each output: its id, kind, where it sends and how it is doing |
| `output add osc HOST:PORT [--keys KEY,…\|all] [--rate N] [--events NAME,…\|all\|none] [--paused]` | Sends OSC to a program on the local network |
| `output add files FOLDER [--paused]` | Writes text files in a folder on this computer (made if it isn't there) |
| `output add webhook URL [--events NAME,…\|all] [--paused]` | Sends each event as a signed POST. Its secret is shown once, in the reply |
| `output set ID key=value…` | Changes its settings, all of them or none (below) |
| `output remove ID` | Removes it (a webhook's secret is forgotten with it) |
| `output pause ID`, `output resume ID` | Pauses it at this computer, or runs it here. A paused output sends nothing |
| `output test ID` | Sends one sample now and says what happened (below) |

An output's id is its kind and a number (`osc-1`, `files-1`, `webhook-2`), given when it is
added. The settings `output set` takes:

- OSC: `target=HOST:PORT`, `keys=KEY,…|all`, `rate=N`, `events=NAME,…|all|none`;
- files: `folder=FOLDER`;
- webhooks: `url=URL`, `events=NAME,…|all`, and `secret=new`, which makes a new secret in place of
  the old one and shows it once.

`--keys` names the parts of what is on screen an OSC output sends (all of them unless it is
given): `song`, `song_id`, `item`, `item_uid`, `slide`, `slides`, `group`, `label`, `words`,
`lines`, `words_hidden`, `next_kind`, `next_song`, `next_slide`, `next_group`, `next_words`,
`media`, `media_started_at`, `media_duration_ms`, `audio`, `audio_started_at`, `message`, `props`,
`stage_message`, `audience_on`, `stage_on`, `timers` and `values`. `--events` names the events
sent, by name (`slide.changed`) or by the start of one (`timer.*`); all of them unless it is given.
`--rate` is how many times a second an OSC output sends the timers while one runs: 1 to 30, 10
unless it is given.

**Where they may send.** OSC goes to the local network only: an address in the private ranges
(10.x, 172.16–31.x, 192.168.x), link-local (169.254.x), the shared range some networks and VPNs
use (100.64–127.x), this computer, or a name with no dot or ending `.local`, `.lan`, `.internal`
or `.home.arpa`. A webhook's address is `https` anywhere, or `http` to the local network only, so
song words and notices never cross the internet unencrypted. A user name and password can't be
put in a webhook's address.

**Where they run.** An output runs only at a computer where it was added or resumed. With a
library synced or copied to a second computer, it is paused there and sends nothing until `output
resume`, and a notice says so the first time. Its settings are the library's, the same at each.

**Who sets them up.** A files output names a folder on this computer, so it is added, changed,
paused and removed at the computer only. OSC and webhooks are set up at the computer or from a
[remote page](#remote-control) signed in with the password, never by a device paired, whatever
it was paired for (a program paired with editing allowed, a Stream Deck plugin, a room phone, a
program paired to read), nor by a key of a Stream Deck plugged into the computer, whatever its
layout's role ("A paired device or a Stream Deck key can't use …: outputs are set up at the
computer, or from a page signed in with the password."). From a page, an output never sends to
this computer itself: not to an address written so (`localhost`, `127.0.0.1`), nor to a name
that resolves to a loopback address or one of this computer's own addresses. The name is looked
up before the page's `output add` or `output set` is carried out (a name not found by then is
let by), and again as each message is sent, so a name that changes its answer later is refused
then (`trouble` `this_computer`). Sending to a program on this computer is set up at the
computer. Every one of them, and an AI assistant, may list the outputs, and nothing more; their list has each output's
id, kind and state, never where it sends. An output's address, folder and settings are left out of the log: only the command, and
the kind or id, are written there.

Each refusal carries its [code](#codes-and-exit-codes): a device paired or a deck's key setting
one up is `refused_role`, an assistant `refused_assistant`; a files output from a page, or an
output from a page to this computer itself, `refused_here`; an id that isn't there `not_found`
(`data.param` is `"output"`); words written wrong, a bad address or a setting of another kind
among them, `usage`; a test of an output that is being tested already `busy`; and more than 16
outputs `failed`.

**What an OSC output sends.** Each part of what is on screen, when it changes, as
`/softpresenter/now/KEY`: a string as `s`, a whole number as `i` (one too big for 32 bits, such
as a time in milliseconds since 1970, as `s` of its digits), a fraction as `f`, true or false as
`i` 1 or 0, nothing as `s` "", and a list (`lines`, `props`) as one argument for each entry. Each
timer as `/softpresenter/timer/ID/name` (`s`), `…/elapsed_ms` and `…/left_ms` (a countdown, one to a time of day too) as
`i`, and `…/running` (`i` 1 or 0); while one runs, its times are sent `--rate` times a second.
Each live value as `/softpresenter/value/NAME`, `f` for a number and `s` for anything else. Each
event as `/softpresenter/event/NAME`, with the event's JSON as `s`. A part of an address that
isn't a letter, a digit or one of `-._~` is written `%XX` (`Offering total` becomes
`Offering%20total`). What one change sends goes as one OSC bundle, or several of at most 1200
bytes. An OSC output's name is looked up again every 30 seconds, and each address it gives must
be on the local network.

**What a files output writes.** `song.txt`, `slide.txt` (the slide's number), `group.txt`,
`words.txt` (empty while the words are hidden; of a slide that comes click by click, the words
that have come so far), `next.txt` (the words the next click brings and no others, or the next
slide's first ones, or the next song's name when there are none), `message.txt`, `timer-NAME.txt` for each timer (its time as
the window shows it: what is left of a countdown, else the time counted), `value-NAME.txt` for
each live value, and `now.json`, the whole set. A countdown that counts by itself on its days of
the week, while no screen shows it, isn't followed: its file keeps the last time written until a
screen shows it or something else changes. Each is UTF-8 without a byte-order mark, with LF
line ends. A file is written only when what it holds changes (a running timer's once a second),
to a new file beside it that is then renamed over it, so a program reading it never sees half of
one. A name in a file name keeps its letters, digits, `-` and `_` (anything else becomes `-`, so
`Offering total` is `value-Offering-total.txt`), at most 60 characters; two that come out the
same get `-2`, `-3`. A timer or value that goes away leaves its file empty: nothing in the folder
is deleted, and nothing is written outside it.

**What a webhook sends.** Each event it takes, as a `POST` with the body `{"id", "at", "event",
"data", "by"}` (`id` is the same on each try of one event, and unique, so a receiver can drop a
repeat) and the headers `Content-Type: application/json`, `X-SoftPresenter-Event: NAME` and
`X-SoftPresenter-Signature: t=SECONDS,v1=HEX`. `HEX` is HMAC-SHA256, keyed with the whole secret
the reply to `output add` showed (`spwh_…`), of `SECONDS`, a `.` and the body exactly as sent. A
receiver should work out the same HMAC, compare the two in constant time, and refuse a request
whose `SECONDS` (since 1970) is more than a few minutes from its own clock. Any 2xx answer is
done. A 408, 425, 429 or 5xx, or a network failure, is tried again 1, 5 and 30 seconds later and
then given up, said once in the window until one goes through; a redirect is never followed, and
other answers are given up at once. Events wait for a webhook that is behind, at most 256 (past
that the oldest are left out, and that is said once). What the address's name resolves to is
checked as each request connects, on the addresses it connects to: an `http` webhook's must all
be on the local network, and no webhook is sent to the address clouds answer their machines'
questions on (`169.254.169.254` and the like), nor to an unspecified, multicast or broadcast
address. No proxy is used.

**`output test ID`** works on a paused output too, and its reply waits until the test is done.
An OSC output is sent `/softpresenter/test "SoftPresenter"`; OSC never answers, so the reply says
it was sent, or that nothing listens on that port when this computer is told so. A webhook is
sent one signed `output.test` event, tried once, and the reply says what it answered and in how
many milliseconds (never what it sent back). A files output's folder is made if it isn't there
and a file is written in it and taken away again; a running files output also writes all its
files again. The reply never says where the output sends.

At most 16 outputs. They are kept in `outputs.json` in the data folder, which only the
computer's user may read; a webhook's secret is never in it, but in the system's own store of
secrets (the Keychain on a Mac, Credential Manager on Windows, the Secret Service on Linux, which
must be running there to add a webhook). `output list --json` gives each output's `id`, `kind`,
`target` (a webhook's address with what looks like a key hidden), `from_page` (where it sends
was chosen from a page, so it never sends to this computer), `paused`, `state`
(`paused`, `waiting`, `sending` or `trouble`), `state_text`, `trouble` (a code), `sent`,
`dropped` and `last_sent_at` (milliseconds since 1970), and an OSC output's `keys` and `rate`
and an OSC output's or webhook's `events`.

## Audio

| Command | Does |
|---|---|
| `audio` | What plays, where it is in the track and how long the track is (and, while the track asked for waits for the sound output to start, a line saying so); Play through, Shuffle, Loop, the crossfade and the volume; then every track, numbered (`--json`: the tracks' names, as before; `status --json` has the player) |
| `audio play TRACK`, `audio pause [on\|off]`, `audio stop`, `audio next`, `audio previous` | The audio player (next and previous stay in the playing track's playlist; next goes round to the first after the last, and with Shuffle to the next of this time round's order; previous, more than three seconds into a track, starts it again first, as the Audio tab's Previous does). `audio pause` alone is the play/pause button; `audio pause on` pauses the track and `audio pause off` plays it on, and either says so and changes nothing when the track already is (refused when no track is playing or paused). A track that can't be played is refused with why (`ok: false`), and what played goes on. `play`, `next` and `previous` wait up to five seconds for the track to open, and then say that it is still opening. `data.sound` is what the reply knows: `playing` once the track is heard, `opening`, or `waiting_for_output`. If another track or Stop puts it aside while it opens, the reply says so (`ok: false`). If eight socket replies are already waiting for tracks, the next reply confirms that opening started and comes before the outcome. Other commands and the window go on meanwhile. On a Mac, the first track played waits for the sound output to start if it can't yet (a display or TV it goes to asleep, say), and plays once it does: after half a second the reply says it waits, and `status --json` has `waiting_for_sound_output` in `audio`. With only keys on a Room box's displays (a key's display never carries the sound), it says that it waits for a fill to be on one. Meanwhile `audio seek` past the track's end is refused once its length has been read, and a quit before it starts says it didn't start (`ok: false`) |
| `audio volume 0-100`, `audio mute on\|off` (off brings back the level it had, as the Audio tab's Mute does), `audio shuffle on\|off`, `audio through on\|off`, `audio crossfade SECONDS` | Volume; a random order (each track once before any plays again) or the next track after one ends; a crossfade of 0 to 12 seconds |
| `audio loop on\|off` | After the last track, the first again (with Shuffle, a fresh order); with Play through off, the same track again. Off, Play through stops after the last track |
| `audio seek TIME` | Goes to a place in the track playing or paused: `1:23`, `83` (seconds), `+15` or `-15` from where it is (back past the start: the start). Past the end is refused, with the track's length |
| `audio add FILE… [to PLAYLIST]` | Adds sound files: any that can't be played (by the app or FFmpeg) are added all the same, with a warning saying why |
| `audio playlists`, `audio playlist new NAME`, `audio playlist delete NAME` | Audio playlists (deleting one, at once, leaves the files and `sp undo` puts it back; the last one stays; a track of it that is playing plays on to its end) |
| `audio playlist use NAME`, `audio playlist rename NAME to NEW` | The audio playlist the Audio tab shows (its Playlist choice: where Add and the track commands work), and an audio playlist's Rename (a name another one has is refused) |
| `audio track move TRACK to N`, `audio track rename TRACK to NAME`, `audio track remove TRACK` | A track of the playlist the Audio tab shows, by its number or name, as its row does: dragged to place N, renamed, or taken out (the sound file stays; one playing plays on to its end, as in the tab) |

    $ sp audio playlist new Walk-in
    Made the audio playlist Walk-in.
    $ sp audio add Welcome.m4a two.aiff to Walk-in
    Added to Walk-in: Welcome, two.
    $ sp audio play welcome
    Playing Welcome.
    $ sp audio play bought
    Bought is protected by Apple Music or the iTunes Store, and can't be played outside them.
    $ sp audio crossfade 4
    The next track fades in over the last 4 s of the one before.
    $ sp audio loop on
    The playlist goes round: after the last track, the first plays again.
    $ sp audio seek 1:23
    Welcome: at 1:23 of 3:07.
    $ sp audio seek 4:00
    The track is 3:07 long; 4:00 is past its end.
    $ sp audio
    Playing: Welcome, at 1:23 of 3:07
    Play through: on   Shuffle: off   Loop: on   Crossfade: 4 s   Volume: 80
    1. Welcome
    2. two
    $ sp audio volume 150
    The volume goes from 0 to 100, not 150.

## The Bible

| Command | Does |
|---|---|
| `bible REFERENCE` | Looks a passage up on the Bible page, with the translations and options chosen there. The operator's window stays in the view it is in, with its playlist, song and Edit view as they are. With a slide of the Bible page open in the Edit view it is refused: "A Bible slide is open in the Edit view at the computer; try again once the Edit view is closed." (`editing_at_computer`) So it is [while a reference is being typed there](#not-opened) |
| `bible REFERENCE --show` | Puts the passage's first verse on screen, made with the translations and options of the Bible page, and leaves the page as it is: what it shows, what is typed there and a verse picked there (only its History gains the passage, as with any passage that goes on screen). `next` and `previous` then go verse by verse (with a slide a verse, on through the passage's chapter), whatever view the window is in. The passage is from no playlist (`live.item` is null), unless the open item is the same passage in the same translations: then it is that item, and Next goes on from its end into the item after it. `first` and `last` (Home and End too) are the passage's until it is cleared or a song is chosen; once it is cleared they show the last song a command put up, or, with a song chosen in the window since, that one; never the passage or the open item. At the passage's end, Next with the Service view open starts the open item, and with the Bible view open it stays at the last verse. A button that is to stay in the reading sends the verse it wants, `bible John 3:17 --show`. Once it is cleared, Next with the Bible view open puts up the operator's own passage, the one looked up on the Bible page, from its first verse, not the next verse of this one (with nothing looked up there it goes on in this one); with the Service view open it starts the open item |
| `bible REFERENCE --show --expect MARK` | The same, but only while the passage is still read as it was when `bible text REFERENCE --json` gave this `mark`. What the same words name can change in between: "Псалом 22" is Russian and Ukrainian alike, so it goes by the language last typed at the computer, and those number the Psalms differently; and the translations or the options may have been changed. Then, or when the words name nothing any more, nothing goes on screen, and the reply is a refusal with the code `changed`: look the passage up again. A mark is only to be sent back as it came, never made or read |
| `bible REFERENCE --add [to PLAYLIST]` | Keeps the passage in a playlist, as the page's + Add does, and leaves the page as it is; the same passage in the same translations, there already, goes in again and the reply says where both are ("Added John 3:16 to Sunday again: it is items 2 and 5 now."). A playlist that isn't there is said before anything changes, with `--show` too |
| `bible text REFERENCE` | The passage's verses, slide by slide, made with the Bible page's translations and options as looking it up would make them, but leaving the page as it is (what it shows, what is typed in it, and the view the window is in): for a script or an assistant reading a passage while the operator uses the page |
| `bible search WORDS` | Verses with those words, in the Bibles in use written in their alphabet (in the first translation when none is), each named in its Bible's language with its numbers; each line names its Bible when more than one has them. The page's own Search and what it found stay as they are |
| `bible rows [BIBLE…]` | The translations shown, first to last; with names (short or whole), sets them as choosing them on the page does: a row that stays shows its new Bible in the boxes it had, a row added takes its place's boxes where no row uses them (the first's the main box and reference, the second's the translation box and its reference), and a row past the list goes. Four at most, and each Bible once, as the page has them (`bad_request` otherwise) |
| `bible options [verses=on\|off break=on\|off translation=on\|off reference=verse\|passage\|last\|none]` | Verse numbers, a new slide for each verse, the translation's name, where the reference goes |
| `bible history` | The passages looked up |
| `bible view [page\|slides]` | How the Bible page shows a passage: its chapter as a page to read, or its slides (with a slide a verse, the chapter's, the passage's ringed); without a word, says which |
| `bible books [keypad\|lists]` | How the page's left column offers the books: a key for every book, or the book, chapter and verse lists |
| `bible language [auto\|en\|ru\|uk\|de\|es]` | The language the operator reads the page in (book names, the reference, the page, the find box's Bible rows): Auto, or one with a Bible in use; the slides on screen never change with it |
| `bibles` | The Bibles installed, and those that can be downloaded: those in the languages the person uses first, under `Your languages:`, then the rest under `Other languages:`, as the Bibles window lists them (no headings when none are in the person's languages) |
| `bible install NAME\|FILE [--name NAME] [--short SHORT] [--language CODE]`, `bible remove NAME --yes` | Downloads an offered Bible as a job, or installs a Bible file: the app's own `.spbible`, or Zefania, OSIS, Beblia or `<b>`/`<c>`/`<v>` XML, USFM or USX (a file, a zip, or a folder of books), or SoftProjector's `.spb` (which doesn't say its language: give `--language`), told by what it holds and made into the app's own; the reply says what came in (books, verses, empty verses, books left out, how it is numbered). The file is read in the background (as a job; the command waits for it, and says what came in). The flags give what the file doesn't say, or say otherwise; one that doesn't say its name, short name or language is refused with the flags to add. The same Bible installed again replaces the earlier copy, which goes to the Trash ("Replaced your earlier …"). `remove` removes one (the four that come with the app stay) |

References are typed as on the Bible page, in English, Russian or Ukrainian: `John 3:16-18`,
`jn 3:16`, `Psalm 23`, `Genesis 1` (the whole chapter), `Пс 22:1-3`, `Ів 3:16`. Chapter and
verse numbers are read in the numbering of the language typed (English: the King James
numbering; Russian: the Synodal's; Ukrainian: the Ukrainian Bible in use's, else the first
translation's), whichever Bible is first. Replies name the book in the language the reference
was typed in, as the Bible page then names it to the operator, numbered as that language
numbers (in the first translation's language when no Bible in use is in that language); the
slides are made from the translations chosen on the Bible page, whatever the language typed,
and a playlist keeps the passage as it was typed, with its numbering, so it opens as the same
verses later.

    $ sp bible "John 3:16-18"
    Looked up John 3:16-18; it is on the Bible page.
    $ sp bible "jn 3:16" --show
    John 3:16: On screen: John 3:1-36, slide 16 of 36 (John 3:16).
    $ sp bible "John 3:16-18" --add to sunday
    Added John 3:16-18 to Sunday.
    $ sp bible "John 99:1"
    John has 21 chapters.
    $ sp bible rows KJV "Синодальный перевод"
    The Bible page shows KJV, then SYN.
    $ sp bible options verses=on break=off reference=last
    Bible options: verse numbers on, a new slide for each verse off, the translation's name off, the last slide names the passage.
    $ sp bible install ASV --wait
    Installed the American Standard Version.
    $ sp bible install russyn_usfm.zip
    russyn_usfm.zip doesn't say its short name. Give --short too, such as: --name "Синодальный перевод" --short СП --language ru
    $ sp bible install russyn_usfm.zip --short RST
    Installed Синодальный перевод (66 books, 31,169 verses), numbered as the Russian Synodal Bible is, judged by its Psalms.
    $ sp bible install Bible.xml --name "Test Bible" --short TB --language en
    Installed Test Bible (1 book, 2 verses), numbered as English Bibles are (nothing in it tells the ways of numbering apart); 1 verse was empty.
    $ sp bible remove KJV --yes
    The King James Version comes with the app and stays.

With the Russian Synodal first and the King James Version second (as the app starts), a reply
names the passage as it was typed, while the screens and the playlist follow the translations:

    $ sp bible "gen 1 1"
    Looked up Genesis 1:1; it is on the Bible page.
    $ sp bible "Быт 1 1"
    Looked up Бытие 1:1; it is on the Bible page.
    $ sp bible "Ів 3:16"                 # no Ukrainian Bible in use: the first translation's
    Looked up От Иоанна 3:16; it is on the Bible page.
    $ sp bible "jn 3:16" --show
    John 3:16: On screen: От Иоанна 3:1-36, slide 16 of 36 (От Иоанна 3:16).
    $ sp bible "gen 1 1-2" --add
    Added Genesis 1:1-2 to Service.
    $ sp playlist
    Service
      1. Genesis 1:1-2
    $ sp bible "Psalm 23"                # the English 23rd psalm (the Synodal's 22nd)
    Looked up Psalm 23:1-6; it is on the Bible page.
    $ sp bible "Пс 22"                   # the same psalm, typed in Russian
    Looked up Псалом 22:1-6; it is on the Bible page.
    $ sp bible search valley of the shadow
      1. Psalm 23:4: Yea, though I walk through the valley of the shadow of death, …

    $ sp bible language ru
    The Bible page reads in Русский.
    $ sp bible "John 3:16"               # found as typed, named in Russian; the slides are as before
    Looked up От Иоанна 3:16; it is on the Bible page.
    $ sp bible language auto
    The Bible page reads in the language typed (Auto: English now).

## Songs and other presentations

A song is one kind of presentation: one with words to sing. Slides made from pictures, a PDF or a
presentation file are presentations too, and every command here that names a SONG takes any of
them. `sp presentation …` is `sp song …` and `sp presentations` is `sp songs`, whichever reads
better; the replies and the JSON are the same, and the JSON's fields keep their names (`song`,
`songs`). The phone page and assistants send the `song` words.

| Command | Does |
|---|---|
| `song new TITLE --blank` | A new presentation of one blank slide, as New Slides makes |
| `song new TITLE [FILE.txt] [--library NAME\|none]` | A new song, with its words from a [song text](#song-text) file, or one empty slide |
| `song new TITLE --words TEXT` | A new song with its words given as song text in one word (quoted, line breaks and all): for a script or an assistant that has the words but no file. Every other word is the title, and the disk is never looked at |
| `song import FILE… [--playlist PLAYLIST [at N]] [--name NAME] [--theme THEME\|main]` | An import that also puts what came in into a playlist: songs at its end or at place N, in order, without opening them; slides made from a presentation file, a PDF or a folder of pictures are made in the background and go in at its end once made (so `at N` is refused for them); each is a job, and `sp job N`, or `--wait` on the import, says how it went, and how many slides came in when a file has more than the 300 that do. `--name` (one file) and `--theme` are New Presentation › Files' name and theme, for those files only, as the sheet offers them. The window's Import… puts what came in after the playlist's open item instead. Not for song packs |
| `song new TITLE … [--theme THEME\|main] [--blank --template TEMPLATE] [--playlist PLAYLIST [at N]]` | New Song or New Slides in one step, with any of the shapes above: `--theme` is the sheet's Theme (by name; `main` for the main theme), `--template` a blank slide's template among that theme's slide templates (only with `--blank`, as the sheet offers it), and `--playlist` a playlist it goes into too, at its end or at place N (1 to one more than it has), without opening it: the window's sheet puts it after the playlist's open item and opens it there. A theme, template, playlist or place that isn't there makes nothing. From the remote page the title is one word (quoted); the options are read as the command reads them |
| `song import FILE… \| FOLDER… [--library NAME\|none] [--as-written]` | Imports songs from any kind of song file the Import files button takes (formats below). A folder becomes a library of its name (and each folder in it another), unless `--library` says where its songs go. `--as-written` keeps the written layout without pairing languages. A song already in the library is skipped. The files are read while the window goes on, and `sp` waits for them; when that takes longer than 12 seconds (a slow network drive), it says so on the error output and goes on waiting. If SoftPresenter quits first, the songs that came in stay, and `sp` says how many didn't |
| `songs report [--from DATE] [--to DATE] [--csv]` | Lists each song and its use count for the inclusive range. Use `YYYY-MM-DD` in the computer's local calendar. An omitted bound includes all retained dates on that side. `--csv` gives the church's CCLI licence number in a first comment line, followed by title, CCLI Song #, authors and count. Songs without a number come last. Remote Control (Admin/Control) and AI assistants with Prepare may read it. Buttons devices are refused. |
| `songs find [--in FOLDER]…` | Looks for songbooks, libraries and song files on this computer, as Settings › Song files › Find songs on this computer does (it is the same search, and the window shows it): Documents, Downloads, Desktop, SoftProjector's folder, OpenLP's where there is one, and each FOLDER (added to where the window looks too). A job: `sp` waits for it and lists each source found, numbered, as the window shows it, with its songs new and already here, or why it couldn't be read. Nothing comes in. A search that ended before it had looked everywhere says why first. `--json` gives the `places` looked in, whether it was `stopped` before it had looked everywhere and how it `ended` (`everywhere`, `stopped`, `files` for its 200,000 files and folders, `time` for its 90 seconds, or `failed`), the `new` songs in all, and each source's `number`, `name`, `kind` (`library`, `song files`, or `folder` for a place it couldn't look in), `softprojector`, `where`, `path`, `songs`, `new`, `here`, `twice` (songs in it over again, each counted, and brought in, once), `cant_come` (the songs that can't come in, each with its `title` and `why`), `why`, `caution` (copied while SoftProjector had it open, given once, on the first of the database's songbooks, as the window says it; ends part way through a song; or more of its song files are only in the cloud; it can still be brought in, and the list says it under the row), and `cloud` (only in the cloud, not on this computer, so never read: it can't be brought in). After the sources it says which ProPresenter libraries there are, in the places that program keeps them and in each FOLDER, the one changed last first, with what folders and names tell of them; the JSON has them under [`propresenter`](#which-propresenter-library-is-there). At the computer only |
| `songs find --import N…\|NAME [--library NAME…] [--playlists]` | Brings in the new songs of the sources numbered (or the one named) in the last `songs find`'s list, as the window's Import does: each into a library of its name, with only its new songs; a song already in the library stays where it is. A job, waited for: says how many came in, from which, how many were left out as already in the library, and how many were found in more than one place (two of the sources, or twice in one) and came in once, and names each song that could not come in, with why. `--library` takes only the libraries named out of a source that has several (`sp songs find` lists them with their new songs; `--json` has them as `libraries`, each with its `name`, `new` and `left_out`), and the rest stay out; it goes with one source, wants whole names (capitals don't matter), and with several names, one of two words goes in quotes. The reply names the libraries taken. `--playlists` brings all the playlists of those sources too, with every song they name, from a library left out too, each as a new playlist after the others (`sp songs find` says how many a source has); the window can choose among them. Stop in the window ends it, keeping the songs in. One that couldn't be read, or has nothing new, is refused. At the computer only |
| `songs find --report [N] [--names]` | The report of the last import (or, with N, one before it: 2 is the one before the last; the newest five are kept): how many songs came in and from where, how many came in part and want looking at (a picture that isn't on this computer or couldn't be copied, slides marked Check, parts without words), what stayed behind as SoftPresenter has no place for it, by kind and in how many songs, what could not come in, the files that had a problem, and what was taken back since. `--names` lists the songs under each, with what is said of each. A job, waited for; `--json` gives the whole `report`, and how many are `kept`. It stays after a restart. At the computer only |
| `songs find --undo [N]` | Takes that import back, as Undo Import in the window does: its songs come out of the library, their files too, with a library the import made once it is empty and the playlists it made, but for one changed since or open. Only songs that are as they came go: one changed since (in the app or in its file), open in an editor, on the screens, in a playlist or another library, or played by a macro or a slide stays, and is named with why. Nothing on the screens changes. Its pictures and videos stay in the media bin. `redo` puts the songs back until something else is changed; `--undo` again takes those that stayed once nothing holds them. The reply begins with which import it was: what it brought songs from, and when. A pack that came in only in part counts too. Refused when no song can go. A job, waited for. At the computer only |
| `song text SONG` | Prints the song as song text |
| `song words SONG TEXT` | The same with the song text given in one word (quoted, line breaks and all) rather than a file, for a remote page or a script: 32 KB at most. Edit Words' Done, one step to undo. A slide of it on screen changes there at once only with Live Edit on, else when it is next shown, as for `song text SONG FILE`, and it is refused as that is for a slide open in the editor |
| `song text SONG FILE` | Replaces the song's words from a song text file, keeping the song (its id, theme, playlist places) and its slides: each stays with its words, wherever they now are, with its look, pictures, label, notes, actions and timing, and a slide without words (a picture) stays between the same slides. Two slides whose words are put together are one, on if either was; what the second had that one slide can't have twice (a second picture, its own look, timing or label) goes, and the reply names it (`undo` brings it back). A song with a verse and a chorus sings the chorus after each verse, as Edit Words makes it (below). While a slide of the song is open in the editor at the computer, a text that would take that slide away or give it other words is refused (`editing_at_computer`), and nothing is changed; a verse put in before it is not. Slides picked out in the window whose words change are no longer picked |
| `song rename SONG to TITLE`, `song duplicate SONG [as TITLE] [--playlist P [at N]]` | Renames or copies a song (the copy goes just after it in the libraries it is in, and next to it in the window's song list). With `--playlist`, the copy goes in that playlist too: at place N, else just after the song's item there, in the same theme version, as Duplicate on that item does in the window, else at the end |
| `song theme SONG THEME\|main`, `song transition SONG KIND [DIRECTION] [SECONDS]\|none` | The song's theme; its transition (0 to 5 seconds). A transition that moves (Push, Move In, Reveal, Fly In, Zoom In, Wipe, Split, Blinds, Checkerboard, Swap) takes a direction among its words: `from-left`, `from-right`, `from-top` or `from-bottom` (`from left` or `left` too); one not typed is the one it had, as the window's picker keeps it when another kind is chosen, and a direction for a kind that doesn't move is refused |
| `song loop SONG on\|off` | Loop to First Slide, as the song menu's: Next on the song's last slide goes back to the first (for a loop of announcements); `song info` says it. Undone with `undo` |
| `song steps SONG as-made\|at-once` | `at-once`: every slide of the song or presentation has everything on it from the start, so Next goes from slide to slide; what leaves at a click still does. `as-made`: the parts come one click at a time again. The reply says how many slides changed and how many have steps ("12 slides changed; 5 slides have steps.", `steps`, `slides_changed` and `with_steps` in the data). One without steps is left as it is, and the reply says so. The slide on screen never loses what is on it: with `at-once` the rest of it comes, and with `as-made` it stays as it is until it is next shown. `song info` says how many slides have steps. Undone with `undo` |
| `song info SONG [artist=… author=… publisher=… year=… ccli=…]` | Reads or sets the song's details (a year is four digits, a CCLI number digits) |
| `song arrangements SONG`, `song arrangement SONG use NAME\|none`, `song arrangement SONG set NAME GROUP…`, `song arrangement SONG delete NAME` | The song's groups in another order; Next follows the one in use. `song arrangements` marks the one made to sing the chorus after each verse "follows the song's parts" (`"auto": true` in its JSON) while nobody has changed it; `set` makes it the operator's |
| `song arrangement SONG chorus-after` | Chorus After Each Verse, as in the window's Arrangement menu: the arrangement that sings the chorus after each verse, as SoftProjector does, made (named in the app's language) or brought up to date, and used. A song without a verse and a chorus is refused |
| `song delete SONG --yes` | Deletes a song (one made in SoftPresenter goes to the Trash). It comes out of every library and playlist too, and the playlist or library open stays open. Without `--yes` it deletes nothing, and says whether the song is on the screens or the Announcements layer (it comes off), and which playlist it would come out of, or how many |
| `song reload [SONG [--now]]`, `song keep SONG` | [Song files edited outside the app](#song-files-edited-outside-the-app) |
| `song export …`, `song import FILE.sppack …` | [Song packs](#song-packs) |

    $ sp songs find --in ~/Music/Worship
    3 songbooks and libraries found in Documents, Downloads, Desktop, SoftProjector's folder, Worship:
       1  Zpěvník pro zkoušku  —  Library · from SoftProjector · Downloads · 7 songs  —  7 new
       2  spData.sqlite  —  Library · from SoftProjector · Downloads › old laptop  —  couldn’t be read: the file is cut short or damaged (…)
       3  Christmas 2025  —  Song files · Desktop · 3 songs  —  2 new · 1 already here
    sp songs find --import N… brings in the new songs of those numbered (or one by its name): 9 new in all. Nothing comes in until then.
    $ sp songs find --import 1 3
    9 songs came in: Zpěvník pro zkoušku (7), Christmas 2025 (2). 1 already in your library was left out.

#### Which ProPresenter library is there

An upgrade to ProPresenter 22 leaves the old library in Documents, unused, so the folder that is
easy to find may hold last season's songs. `songs find` therefore lists every library of that
program it finds, and says under an older one that a newer one is there. It only looks at folders,
names and times: it opens no file, and brings nothing in.

- `libraries`, the one changed last first. Each has its `kind` (`folder` for versions up to 19, a
  copy or an export; `workspace` for 20 and 21; `database` for 22), `name` (null for a database,
  which keeps it inside), `path`, `usual_place` (where the program keeps one, not a folder given),
  `sure` (false for a place known from one other project only: found there, not confirmed) and
  `changed`, the day of its newest file, media aside.
- What is in it: `songs`, `songs_in_cloud` (how many of them are only in the cloud), `libraries`,
  `themes`, `media` and `playlist_file` (one file holds all the playlists, so they can't be
  counted by name). All are null for a database, and for a folder that couldn't be read.
  `songs_only` means that only the folder of songs was there.
- `needs_export`: true for a database. SoftPresenter can't read it: export it from ProPresenter to a
  folder, then give that folder with `--in`.
- `beside`: `older` (left behind for the one at `beside_path`: that one is a newer kind, in a place
  that is `sure`, with songs or a database in it, and was changed at least 14 days later, and this
  one was seen whole) or `unsure` (another is there and any of that isn't so: only the church can
  tell which it uses).
- What wasn't looked at: `not_read` (folders that couldn't be read), `links` (never followed),
  `folders_in_cloud`, `too_deep`, and `cut` when the look ended before all of it was counted. The
  look goes through 200,000 files and folders at most, and the search for songs waits 20 seconds
  at most for it, then starts without it (a drive that doesn't answer can't hold it); `ended` says
  how it ended, and `not_read` beside it names places that couldn't be read. When it ended early,
  songs from song documents say that a newer library may be there.

New and imported songs go into the library shown in the song list, and the reply says which;
`--library NAME` or `--library none` chooses. The first opens when the song list shows it; while a
playlist is listed, or a library that doesn't have it, what is open stays open. Titles should be
unique: `song new` and `song rename` warn when another song has the title.

**What `song import` reads:** plain text in any common encoding (UTF-8, UTF-16, and the older
Windows encodings for Russian, Ukrainian and Western languages), with section names such as
"Verse 1" or "Chorus" on their own lines; song text; lyric files from song services (the
footer's song number, writers and copyright become the song's details), and text with the
names SoftProjector gives a song's parts ("Куплет 1", "Припев 1.2", "&Куплет", "Вставка"…);
ChordPro (chords taken out); rich text; Word and OpenDocument files; SoftPresenter song files; OpenLyrics
song files (`.xml` whose root is `song` in the OpenLyrics namespace: title, authors, copyright and CCLI
number, verses as groups named as the app names their `name` (`v1`, `c`, `b`…), `verseOrder` as the
song's arrangement, and verses in two languages paired on the same slides unless `--as-written`;
any other XML is refused as not a song file); ProPresenter 7 `.pro`
documents and `.proBundle` bundles (every song in the bundle, in its order, and the pictures
and videos their slides show, which go into the media bin, each once; the reply says how many
pictures and videos came, names any a song shows that the bundle doesn't hold and everything
in the bundle left out, with why, and a bundle over 64 MB is read in the background, with a
job number); SoftProjector databases and songbooks, zipped or not; an EasyWorship song library, its two databases
side by side, `Songs.db` and `SongWords.db`, or `Songs.DB` and `Songs.MB` of version 2009 and older (name the first, with the other beside it; the reply names the
songs left out, with why, and refuses while EasyWorship has changes waiting); an OpenLP song database (`songs.sqlite`, or OpenLP's folder of data),
refused while OpenLP has changes waiting; a Quelea song pack (`.qsp`; Quelea's own database is
refused, saying to export a pack). A `.pptx` (or a `.ppsx`, `.pptm`, `.ppsm` or `.potx`;
macros are never opened) becomes a presentation of editable slides (read from the file, no app started; add `--as pictures` for pictures of
the slides instead, drawn by an app on the Mac that opens it, exactly as that app draws them); a
`.ppt`, `.key` or `.odp` presentation, a PDF, or a folder of pictures becomes a presentation of
picture slides, made in the background (its slides are there at once and their pictures fill
in). Without `--as`, a `.pptx` comes in as slides. `--as slides` on a file that can only come in
as pictures says so. The reply names the
slides to check (a chart or a table that came in as its picture, or didn't come in; an embedded object whose picture couldn't be read; a diagram whose points came in as boxes, or that may look a little different; a shape that couldn't be drawn; words that are missing; an equation that came in as plain letters or a picture; something of a slide's animation that was left out; a slide that goes on by itself in the file and waits for Next here) once the import is done; each of
them is marked "to check" in `slide list` and `slide show` (and has `check` in their JSON) until
`slide checked SONG N` takes the mark off. Anything
else is refused, with the list of what is read.

    $ sp song new "River Song" river.txt
    Made the song River Song.
    $ sp song import "Plain Lyrics.txt" "Morning Star.cho" Harbour.rtf Lanterns.docx
    Imported 4 songs: Plain Lyrics, Morning Star, Harbour Lights, Lanterns.
    $ sp song import "Morning Star.cho"
    Morning Star is already in the library.
    $ sp song import ../lib/Hymns
    Imported 3 songs: Hymn One, Hymn Two, Old Hymn.
    $ sp song text "River Song" river-v2.txt
    River Song now has the words from river-v2.txt: 3 slides.
    $ sp song duplicate "River Song" as "River Song (short)"
    Copied River Song as River Song (short).
    $ sp song transition "River Song" fade black 1.2
    River Song's transition: Fade Black 1.2s.
    $ sp song info "River Song" "artist=QA Band" ccli=12345
    River Song: artist “QA Band”, ccli “12345”.
    $ sp song arrangement "Blessed Assurance" set Short "Verse 1" Chorus "Verse 3" Chorus
    Blessed Assurance: arrangement Short: Verse 1, Chorus, Verse 3, Chorus.
    $ sp song arrangement "Blessed Assurance" chorus-after
    Blessed Assurance: sings the chorus after each verse, in the arrangement Chorus after each verse: Verse 1, Chorus, Verse 2, Chorus, Verse 3, Chorus.
    $ sp song arrangements "Blessed Assurance"
    Blessed Assurance: groups Verse 1, Chorus, Verse 2, Verse 3
      Short: Verse 1, Chorus, Verse 3, Chorus
      Chorus after each verse (in use, follows the song's parts): Verse 1, Chorus, Verse 2, Chorus, Verse 3, Chorus
    $ sp song delete "Old Hymn" --yes
    Deleted Old Hymn.

## The song catalog

Free songs from Worship Leader App, one songbook per language, kept apart from the library until
a song is added to it. A language is downloaded once from the source; about once a month, and never
while anything is on screen, the app asks the source whether it changed (with the ETag and
Last-Modified of the last download, so a check that finds nothing new downloads nothing). In a
development build the window's find box lists its songs too; one shown from there and put on
screen is `"kind": "catalog"` in `status`, and joins the library only when it is added to a
playlist, dragged into one or edited, as `catalog add` does here.

| Command | Does |
|---|---|
| `catalog` | The languages downloaded: songs, the download's size, the room on disk, when fetched and last checked, songs the source dropped, files in the pack left out; how many songs of the catalog are in the library and how many have a newer version waiting. `--json` also gives the ETag and Last-Modified, and how far a download under way has got |
| `catalog search WORDS [--limit N]` | Songs of the catalog whose title, or the first line of a section, holds every word (in Cyrillic or Latin; case, ё and е, stress marks and punctuation make no difference). Titles that are the words come first, then titles that start with them, then titles that hold them, then lines. Songs already in the library are left out. Each hit has its key, language, title, first line, the languages it is also in, and the credit |
| `catalog list LANG [FROM [COUNT]]` | A language's songs in title order |
| `catalog add KEY [--second LANG]` | Puts a song in the library, in a library named Worship Leader App (made the first time), as an ordinary song marked with where it came from. KEY is the key `catalog search` shows, or the start of it when only one song has it. `--second en` puts the song's English version under its words, group by group by the group's name; the reply says which groups the other language has no partner for ("shows one language only") and the app leaves out a group only that language has. A song already joined is not made again |
| `catalog newer` | Songs of the library with a newer version waiting (the church changed the song, so it was not replaced), and songs the source no longer has (the copy stays) |
| `catalog use-newer SONG` | Takes the newer version in place of the church's changed copy: it can be undone with `sp undo`, which brings the church's version back with its note |
| `catalog keep-mine SONG` | Keeps the church's song, and the same newer version is not offered again (a still newer one is) |
| `catalog download LANG` | Downloads a language (a background job: `--wait` waits, or `sp job N`); with the language already here it asks the source whether it changed, as the monthly check does, and downloads only if so. At the computer only |
| `catalog check` | Asks the source now about every language downloaded (a job), then brings the library's copies up to date. At the computer only |
| `catalog remove LANG --yes` | Takes a language off this computer; songs already in the library stay. At the computer only |
| `catalog sizes [LANG…] [--ask]` | For setup: per language the songs, the download's size and the room on disk. A language not downloaded is asked about at the source (a request that downloads nothing) with `--ask`, as a job. At the computer only |

An update never overwrites what the church changed. A song nobody has touched since it was added
(not a word, a title, a detail, a theme, an arrangement or a slide's look) is brought up to date
quietly when the source has newer text, without a step for Undo; a song the church changed only
gets a note that a newer version exists, and one notice for each check says how many of each. A song
the source drops is marked gone in the catalog and noted on its copy, which stays.

    $ sp catalog download uk --wait
    Downloaded the Ukrainian songs: 916 songs. 1 files in the pack could not be read and were left out. (0.1 s)
    $ sp catalog
    Song catalog: songs from Worship Leader App (https://worshipleaderapp.com).
      uk  Ukrainian  916 songs, download 1.3 MB, 1.5 MB on disk, fetched 2026-11-24, checked 2026-11-24, 1 files left out
    $ sp catalog search "благодать" --limit 2
    4 found in the catalog for “благодать” (showing 2):
      uk  Твоя благодать, мені дає, в житті надію  —  …  [uk:твоя-благодать-мені-дає-в-житті-надію~540dc342]  also in pt
      uk  Це благодать Твоя  —  …  [uk:це-благодать-твоя~7197101c]
    $ sp catalog add "uk:чудова-благодать~ef2beb3b.0449" --second ru
    “Чудова благодать” is in your library now, in the library Worship Leader App. With its Russian version below.
    $ sp catalog check --wait
    The Ukrainian songs are up to date (916 songs); nothing was downloaded.
    $ sp catalog newer
      Чудова благодать  has a newer version in Worship Leader App; yours is kept
      Благодаттю Божою  is no longer in Worship Leader App (yours stays)
    $ sp catalog use-newer "Чудова благодать"
    Чудова благодать now has the newer version from Worship Leader App. Undo brings your version back.

The first lines the search shows are the songs' own words, left out here. A song's **key** has
no number in it, because the source gives songs none: the language, the title as a search folds
it, `~` and eight hex letters of the first section's words (`uk:це-благодать-твоя~7197101c`).
Songs of a language with the same title and first section have `.` and four more letters, of
their file's name in the pack. Correcting a song's words after its first section changes neither
the key nor the song's place in the library; changing its title or first section is a new song in
the catalog, and the old one is marked gone.

## Free songbooks

Songbooks shared free by churches (Russian, Ukrainian, Czech, Slovak, German and English), the
same ones the window offers under Free Songbooks… (the library chooser, or the File menu). A songbook is downloaded from
the page that shares it only when it is installed, over HTTPS, and installed only when it is byte
for byte the file this version expects (its size and SHA-256); its songs then come into the
library as `song import` brings a songbook's: a library named after the songbook, each song
with its number before its title. They come in once nothing is on screen, and the window is left
as it is.

| Command | Does |
|---|---|
| `songbooks` | Every songbook offered: its short name, language, name, songs, the download's size, and whether it is installed (with the songs in its library), downloading, or waiting for the screens to clear. `--json` also gives each file's size in bytes and SHA-256. Open to remote pages |
| `songbook install NAME` | Downloads a songbook and brings its songs in (a background job: `--wait` waits, or `sp job N`). NAME is its short name (`pv3300`), its name, or its file's name. A songbook installed already is refused, saying how to remove it first: the file is fixed, so a second download would bring nothing new. A file that isn't the one expected is refused and nothing is written. At the computer only |
| `songbook remove NAME --yes` | Takes a songbook's songs back out of the library, to the Trash (together, in a folder named after it), and its library once empty. A song you changed (in the app, in its file, or with words still being typed in Edit Words), and one a playlist or another library uses, stays as yours. A song of it that goes comes off the screens and the Announcements layer; without `--yes`, `sp` says when one is up. The songs are looked through in the background, so nothing on the screens waits for it; they leave the library and the screens together, and `sp` answers once they are out. At the computer only |

    $ sp songbook install pv3300 --wait
    Installed Песнь Возрождения 3300: 3,301 songs, in the library Песнь Возрождения 3300.
    $ sp songbooks
    Free songbooks shared by churches:
      kancionaly-cb     Czech      Kancionály CB  578 songs, 570 KB  not installed
      …
      pv3300            Russian    Песнь Возрождения 3300  3301 songs, 4.7 MB  installed (3301 songs in its library)
      …
    $ sp songbook install pv3300
    Песнь Возрождения 3300 is installed already (3,301 songs). To install it again, remove it first: Remove in the Free Songbooks window, or sp songbook remove pv3300 --yes.
    $ sp songbook remove pv3300 --yes
    Removed Песнь Возрождения 3300: 3,301 songs taken out of your library.

A song brought in from a songbook carries a mark saying which (`catalog` in the song file, with
`"source": "free-songbooks"`), and a fingerprint of the song as it came, so the app can tell the
songs the church has changed. Songs the library has already, word for word under the same title
(the editions of Песнь Возрождения share many), aren't added twice: the one there goes into the
new songbook's library too, and Remove leaves it while another library uses it.

## Changing a slide

| Command | Does |
|---|---|
| `slide SONG N` | A slide's settings (off, label, hot key, transition, template, actions, notes) and objects: number, name, role, words, place and look, with `*` beside settings that are the slide's own rather than the theme's. Whatever the song is called: a song named Timer, Macro or Text is read too, as every change below takes more words |
| `slide item N SLIDE [in PLAYLIST]` | The same for a slide of a playlist's item N, a saved Bible passage included (read only: a passage's slides are made from the Bible, so `slide text` and the rest don't change them) |
| `slide text SONG N [OBJECT] WORDS` | Sets an object's words (`\n` starts a new line; words that stay keep the looks they have). OBJECT is its number, name or role (`main`, `translation`…), the main text if left out. Saved at once; a slide on screen changes there at once only with Live Edit on (`settings set live_edit=on`), and otherwise when it is next shown, which the reply says (as `slide style`, `slide frame` and `slide link` do) |
| `slide style SONG N\|all [OBJECT] key=value… [--chars FROM-TO]` | An object's look on one slide or every slide; `key=reset`, or `reset` alone, goes back to the theme's. `slide style keys` lists the settings. A setting it doesn't know, or a value it can't take, is `bad_request` (exit 2), and nothing is changed. With `--chars FROM-TO` only those words are styled (characters counted from 0, TO not included, as in the saved file): `font`, `size`, `weight`, `italic`, `underline`, `strike` and `colour` make a styled word, `key=reset` takes one off, `reset` takes them all off; settings of the whole box are refused. `slide SONG N --json` lists a text object's `spans` (`start`, `end`, and the settings that differ there), and `slides` marks slides that have them (`styled_words`) |
| `slide frame SONG N\|all OBJECT x= y= w= h=` | Where an object sits, in the slide's pixels (1920 × 1080); `reset` puts it back. A box partly or wholly off the slide is warned about |
| `slide add SONG [after N] [group NAME] WORDS` | A new slide, at the end unless after N; with a group, only the new slide is in it |
| `slide add SONG [after N] [group NAME] --blank`, `… --media ITEM` | A new slide with no words: `--blank` is empty and laid out like the slide before it (the slide menu's Add Slide); `--media` shows a picture or video from the media bin when it goes on screen, as the media bin's Add to … as a Slide makes it |
| `slide delete SONG N`, `slide duplicate SONG N`, `slide move SONG N to M` | Deletes (at once; `sp undo` puts it back), copies or moves a slide (a moved slide joins the group where it lands). The slide open in the editor at the computer isn't deleted: that is refused (`editing_at_computer`), and nothing is changed. N may be several slides, `1,3,5`, `2-4` or `"#ID"`s, all found before anything changes and changed as one undo step: those deleted go together; the copies go, in order, after the last of them; those moved go together, in order, the first to place M (each joins the group where it lands). `data.changed` lists each slide with its `id` (a copy's new one, with `copy_of`) |
| `slide group SONG N NAME` | Slide N starts a group of that name (or renames the group it starts) |
| `slide label SONG N LABEL\|none`, `slide notes SONG N TEXT\|none`, `slide hotkey SONG N KEY\|none` | A slide's label, operator notes and hot key (one letter or digit) |
| `slide checked SONG N` | Takes the "to check" mark off a slide that came in from a presentation (the menu's Mark as Checked) |
| `slide enable\|disable SONG N` | A switched-off slide is passed over by Next, and by the song going round on the Announcements layer |
| `slide go-next SONG N SECONDS\|none` | The slide goes on to the next by itself after that long (the menu's Go to Next); on the Announcements layer, how long the slide is shown (8 seconds with `none`) |
| `slide transition SONG N KIND [DIRECTION] [SECONDS]\|none`, `slide template SONG N TEMPLATE\|auto`, `slide media SONG N ITEM\|none` | A slide's own transition, template, and the media it puts behind the words |
| `slide macro SONG N MACRO\|none`, `slide timer SONG N TIMER\|none` | A macro the slide runs, or a timer it starts, when it goes on screen (what dropping the macro's or the timer's card on the slide does); one it has already stays as it is. `none` takes them all off, `MACRO off` or `TIMER off` only that one. `slide SONG N` lists them with its actions ("Run Macro: NAME", "Start Timer: NAME") |
| `slide link SONG N\|all OBJECT fields\|picture PATH\|fill PATH [/ PATH]\|show-when PATH\|off [WHAT]` | What live values an object follows. `fields`: a text box's `{PATH}` fields show the values. `picture PATH`: a picture shows that picture value, cut to its mask, and nothing while there is none. `fill PATH` or `fill PATH / PATH`: a shape is drawn to that share of its width (0 to 1, from its left, or its right when flipped), for a progress bar such as `fundraiser.raised / fundraiser.goal`. `show-when PATH`: the object shows only while that part of a value holds something (not empty, `false`, `0`, `no` or `off`). `off` takes them all off, or `off fill` one. `slide SONG N` lists them (`live values: …`; JSON `live_values`). `prop link` and `theme link` do the same for a prop's objects and a template's own |
| `slide web SONG N URL\|off` | A live web page on the slide: the address of its web page box, or a new box filling the slide, behind the words, if it has none (`off` takes it away). Only `https://` addresses (a bare name gets `https://` in front); `sp slide SONG N` lists the box as `Web page: URL`, and its JSON has `"kind": "web"` and `"url"`. Replies label VoxLive live displays and omit their addresses. In the object description's JSON, the label goes in `"page"` |
| (an NDI source box) | `sp slide SONG N` lists an NDI source box as `NDI source: COMPUTER (Source)` (or `no source chosen`), and its JSON has `"kind": "ndi"`, `"source"`, `"scaling"` (`fit`, `fill`, `stretch`), `"quality"` (`full`, `light`) and `"sound"`. There is no command to add one: it is added in the editor (NDI Source), so it is also not available from the remote page |

Every change is saved at once, can be undone step by step, redraws the slide's picture, reloads
it in an editor that has it open, and shows at once on a slide that is on screen.

    $ sp slide "River Song" 1
    River Song, slide 1 of 3 (Verse 1)
     1. Main: "Down by the river the morning is new / Light on the water and grass in the dew"
        at x=120 y=170 w=1680 h=400 (the theme's)
        font SoftPresenter Sans, size 96, weight 700, italic off, colour #ffffff, align Center, scaling TextDown
     2. Translation: "У реки утро снова встаёт / Свет на воде и роса на траве"
        at x=120 y=610 w=1680 h=320 (the theme's)
        font SoftPresenter Sans, size 64, weight 700, italic off, colour #ff9628, align Center, scaling TextDown

    $ sp slide text "River Song" 1 "Down by the river the morning is new\nLight on the water, dew on the grass"
    River Song, slide 1: Main now says "Down by the river the morning is new / Light on the water, dew on the grass".
    $ sp slide text "River Song" 1 nosuch x
    This slide has no object called nosuch. It has: 1 Main, 2 Translation.
    $ sp slide style "Blessed Assurance" all size=90
    Blessed Assurance, every slide: size 90.
    $ sp slide style "River Song" 1 size=0
    size goes from 1 to 1000, not 0.
    $ sp slide style "River Song" 1 weight=bold colour=#c00000 --chars 0-4
    River Song, slide 1: weight bold, colour #c00000, characters 0-4.
    $ sp slide frame "River Song" 1 main x=-5000
    River Song, slide 1: Main at x=-5000 y=170 w=1680 h=400. It is off the slide (1920 x 1080), so it won't show.
    $ sp slide add "Blessed Assurance" after 1 group Pre-Chorus "A new slide"
    Blessed Assurance: added slide 2.
    $ sp slide move "Blessed Assurance" 2 to 5
    Blessed Assurance: moved slide 2 to 5; it is now in Verse 2.
    $ sp slide delete "Blessed Assurance" 5
    Blessed Assurance: deleted slide 5.
    $ sp slide web "Blessed Assurance" 1 http://127.0.0.1:8765/
    Blessed Assurance: slide 1 shows the web page http://127.0.0.1:8765/.
    $ sp slide web "Blessed Assurance" 2 http://example.com
    http://example.com isn't an address SoftPresenter shows: it must start with https://.
    $ sp slide "Blessed Assurance" 1
    Blessed Assurance, slide 1 of 7 (Verse 1)
     1. Web page: http://127.0.0.1:8765/
        at x=0 y=0 w=1920 h=1080 (its own)
     2. Main: "Blessed assurance, Jesus is mine / Oh, what a foretaste of glory divine"
        at x=120 y=240 w=1680 h=600 (the theme's)
        font SoftPresenter Sans, size 96, weight 700, italic off, colour #ffffff, align Center, scaling TextDown
    $ sp slide web "Blessed Assurance" 1 off
    Blessed Assurance: slide 1 has no web page.
    $ sp slide item 4 2 in friday
    Psalms 117:1-2, slide 2 of 2 (Psalms 117:2)
     1. Main: "For his merciful kindness is great toward us: and the truth of the LORD endureth for ever. Praise ye the LORD."
        at x=65 y=18 w=1790 h=378 (the theme's)
        font SoftPresenter Sans, size 96, weight 400, italic off, colour #ffffff, align Left, scaling TextUpOrDown
     2. Translation: "For his loving kindness is great toward us. The LORD’s faithfulness endures forever. Praise the LORD!"
        at x=65 y=540 w=1790 h=378 (the theme's)
        font SoftPresenter Sans, size 96, weight 400, italic off, colour #ffffff, align Left, scaling TextUpOrDown
     3. Reference: "Psalm 117:2"
        at x=65 y=429 w=1790 h=110 (the theme's)
        font SoftPresenter Sans, size 44, weight 700, italic off, colour #ffffff, align Right, scaling TextUpOrDown
     4. Translation reference: "Psalm 117:2"
        at x=65 y=951 w=1790 h=110 (the theme's)
        font SoftPresenter Sans, size 44, weight 700, italic off, colour #ffffff, align Right, scaling TextUpOrDown

The settings `slide style keys` lists (`theme box` takes the same):

    font=NAME            size=1-1000          weight=100-1000|light|regular|medium|semibold|bold|heavy
    italic=on|off        underline=on|off     strike=on|off        shadow=on|off   (yes|no too)
    color=#RRGGBB[AA]    outline=0-100        outline_color=#RRGGBB[AA]
    align=left|center|right|justify           valign=top|middle|bottom
    caps=none|all_caps|lowercase|title_case|start_case
    scaling=none|text_down|text_up|text_up_or_down|container_up_or_down
    line_transform=none|remove_line_returns|replace_line_returns|one_word_per_line|one_character_per_line
    line_height=0.1-10   letter_spacing=-50-200  paragraph_spacing=0-500   baseline=-500-500

A picture slide (from a PDF or a presentation brought in as pictures) has a picture object and no words: `slide` lists
it and `slide frame` moves it, while `slide text` and `slide style` say "The slide has no words."

## Objects on a slide, a prop, a template or a stage layout

`object` reaches the objects of the four things the editors edit, each named the same way
(TARGET), each name one word (quoted, spaces and all):

- `slide SONG N`: a song's slide;
- `prop PROP`: a prop;
- `template THEME TEMPLATE`: one of a theme's templates;
- `stage LAYOUT`: a stage layout.

OBJECT is one of its objects: its number (from 1, the bottom one, as `slide SONG N` numbers
them), its name, its role (`main` is the main words), or its id as `#` and its first 4 or more
characters, or the whole id with or without `#`. Quote a `#ID`: a shell takes `#` for the start of
a comment. A name that fits several objects (a copy keeps its name) is refused with the code
`ambiguous`, and its JSON lists each that fits (`data.candidates`: `id`, `name`, `kind`,
`number`). A name that fits none is `not_found` and lists the objects there are. `slide text`,
`slide style`, `slide frame` and `slide link` find their OBJECT the same way.

| Command | Does |
|---|---|
| `object list TARGET` | Its objects from the bottom up: number, name, kind (`text`, `linked`, `shape`, `media`, `web`, `ndi`, `airplay`, `screen`), box, hidden or locked, and the start of its id. Its JSON: `of` (`kind`, `name`) and `objects`, each with `number`, `id`, `name`, `kind`, `role`, `box` (`x`, `y`, `w`, `h`, and `own`: false where it follows its theme's place), `hidden` and `locked` |
| `object info TARGET OBJECT` | One object: the same, with what it shows and each box setting that isn't the usual; its JSON adds `settings`, everything the object keeps (a VoxLive display's address left out) |
| `object keys` | The settings `object set` and `object add` take |
| `object add TARGET KIND [WHAT] [key=value…]` | An object, made as the editor's Add menu makes it, then given the settings: `text [WORDS]`, `shape [SHAPE]` (a rectangle when none is named), `media ITEM` (a picture or video from the media bin), `web URL` (at the computer only, as `slide web`), `ndi [SOURCE]`, `airplay`, or `linked WHAT`, one of Add › Linked Text's choices there (`Clock`, `Slide Notes`, a timer by its name…; the stage's for a stage layout, a template's own for a template). A text box added to a template holds the main words if no box does (on a Bible template, then the reference), or else is fixed text, as the Theme Editor settles it |
| `object set TARGET OBJECT key=value…` | Changes an object as the inspector's tabs do: its box (`x`, `y`, `w`, `h`, `rotation`, `opacity`, `flip_h`, `flip_v`, `name`, `hidden`, `locked`), fill (`behind`, a shape's `fill`, `gradient`, `gradient_to`, `gradient_angle`), outline (`stroke`, `stroke_color`) and shadow (`box_shadow`, `box_shadow_color`, `_opacity`, `_angle`, `_offset`, `_blur`); a text box's `text` (words that stay keep the looks they have, as with `slide text`) and every `slide style` key, for all of its lines (`align=right` also sets one that stood another way); a shape's `shape` and a rectangle's `corners`; a picture's `fit`; a web page box's `url` (at the computer only); an NDI box's `source`, `scaling`, `quality` and `sound`; and builds (`build_in`, `build_in_side`, `_seconds`, `_delay`, `_start`, `_paragraphs`, and the same for `build_out`; on a slide or a prop only, as the inspector's Animation tab is). Nothing is changed when one setting is wrong |
| `object delete TARGET OBJECT` | Deletes it. A box being typed in or an object picked in the editor at the computer isn't deleted: that is refused (`editing_at_computer`), and nothing is changed |
| `object duplicate TARGET OBJECT` | A copy beside it, as Cmd-D makes one; the copy keeps the name |
| `object order TARGET OBJECT front\|forward\|backward\|bottom\|N` | Bring to Front, Bring Forward, Send Backward, Send to Back (`bottom` or `back`), or number N from the bottom. On a template its boxes for words stay above (or below) its shapes, as the Theme Editor keeps them |
| `object rename TARGET OBJECT NAME` | Renames it (a box named after its role keeps following it) |
| `object hide TARGET OBJECT [on\|off]`, `object lock TARGET OBJECT [on\|off]` | Hides it from the screens or shows it again; locks it, so a click on the canvas leaves it, or unlocks it |
| `object set TARGET OBJECT shows=…` | What a text box shows, as its Shows row and the rows under it do in every editor: `shows=own` (its own words) or `shows=WHAT`, one of Add › Linked Text's choices by name as `object add … linked` takes them (`Clock`, `Date`, `Slide Notes`, `Timer: Sermon`…); then `timer_format=automatic\|hms\|ms\|minutes\|seconds` for a timer, `clock_hours=automatic\|12\|24` and `clock_seconds=on\|off` for the time, `notes_lines=0-40` (0 for all) for the notes, and `songs=all\|main\|translation`, `bible=all\|main` for the next slide's words. Each only where the box has that row: a template's box that holds the slide's words shows nothing else; a stage layout's item (the clock, the words now…) shows what it is made for, its words now choose their words with `songs=` and `bible=`, and its Timer item which timer (`shows=Sermon`) |
| `object builds TARGET` | A slide's or a prop's builds, as the inspector's Animation tab shows them: each object with one, how it comes on and goes off ("Fly In from left, on a click of Next, over 0.6 s"), then the Click order, the order clicks of Next set them going (each build in that waits for a click, one for each paragraph of one that comes a paragraph at a time, from the bottom object up, then each build out). Its JSON: `objects` (as `object list` gives them, with `build_in` and `build_out`: `effect`, `side` for `fly`, `seconds`, `delay`, `start` `slide` or `click`, and `paragraphs` coming in; `null` for none) and `clicks` (`step`, the object's `number`, `id` and `name`, `build` `in`, `out` or `move`, `effect`, or `to` for a move). The order follows the objects' order: `object order` changes it. An object from PowerPoint that has clicks of its own is listed with what it does at them ("comes at click 3 (paragraphs 1–2), leaves at click 5", "moves at click 2 (to 120 right, 0 down of its place)"), and in the JSON has `moments`: each `click` (0 is with the slide), `does` `comes`, `leaves` or `moves` (with `to`: how far to the right and down of its own place it is then, in slide units), `part` `whole`, `box` (a text box without its words), `paragraphs` (with `paragraphs`, the first and the last) or `nothing`, `effect`, `side` for `fly`, `seconds` and `delay`. A click at which nothing is shown here is "4. nothing shown here" in the Click order, `{"step":4,"nothing":true}` in `clicks`. A slide with everything at once (`song steps`) has `"at_once":true` |
| `object build TARGET OBJECT in\|out [none\|dissolve\|fly\|zoom] [key=value…]` | How an object comes on (`in`) or goes off (`out`), as the Animation tab's two rows set it: the effect (a new one starts with the usual settings, a change keeps the ones there; `none` takes it off), then `side=left\|right\|top\|bottom` (for `fly`), `seconds=0-10`, `delay=0-30`, and coming in `start=slide\|click` and, for a text box, `paragraphs=on\|off`. With no effect, the build there takes the settings. A build out always waits for a click. Builds are for a slide's and a prop's objects; a template's and a stage layout's have none, and are refused |

A template's boxes for words have ids that stay the same from one command to the next. `slide
SONG N` and `stage objects LAYOUT` give each object's `id` in their JSON too.

Each change is made with the editor's own steps and is one step for `sp undo`: a song's slide in
the song's history (as `slide text`), a prop, a template or a stage layout in the app's one
history (`sp undo` says "Put the objects of the prop Welcome back as they were."), each undone
only while it is as the change left it. A change reaches the screens as the editor's does: a
song's slide on screen changes there only with Live Edit on (otherwise when it is next shown); a
prop on screen when it is next shown; a template's change, while a slide is on screen, from the
next slide shown; a stage layout's at once. The reply says so when the change waits. Its JSON
has `of`, `object` (as `object info` gives it, the one added for `add` and the copy for
`duplicate`) and `changed` (`kind` `object`, its `id` and `name`, `deleted` for a delete).
Making a web page box, or giving one an address, is for the computer only (a web page runs its
own scripts on the screens); the other changes are open to Control pages, room phones and
agents, not to Buttons pages (a room phone deletes none).

    $ sp object list slide "River Song" 1
    River Song, slide 1, from the bottom up:
     1. Main (text) at x=120 y=170 w=1680 h=400  #6f0b2c41
     2. Translation (text) at x=120 y=610 w=1680 h=320  #c2d95e07
    $ sp object info prop Welcome Bar
    the prop Welcome:
     3. Bar (shape) at x=660 y=340 w=600 h=400  #55556666
        shape Rectangle, fill #c00000
    $ sp object add prop Welcome shape star fill=#ffd400 x=80 y=80 w=200 h=200
    the prop Welcome: Star added (shape), fill #ffd400, at x=80 y=80 w=200 h=200.
    $ sp object order prop Welcome Star bottom
    the prop Welcome: Star is number 1 of 2 from the bottom.
    $ sp undo
    Put the objects of the prop Welcome back as they were. The original change was made from the command line.
    $ sp object build prop Welcome Star in fly side=left start=click
    the prop Welcome: Star build in Fly In, build in From Left, build in on a click.
    $ sp object builds prop Welcome
    the prop Welcome, the objects with builds:
     2. Star: comes on: Fly In from left, on a click of Next, over 0.6 s; goes off: stays until the slide changes.
    Click order:
     1. Star: Fly In (in)

## Playlists and libraries

| Command | Does |
|---|---|
| `playlists`, `playlist list` | Lists the playlists in chooser order |
| `playlist open NAME`, `playlist open NUMBER --rev REV` | Puts a playlist in front |
| `playlist add SONG [at N] [to PLAYLIST]` | Adds a song at the end, or at place N (of the playlist in front if none is named; `at N` counts only when a number follows, so a song called "Live at 5" is still that song); `VoxLive` adds the VoxLive item, once VoxLive is connected. A song the playlist has already goes in again, as another item (a song sung again later), and the reply says where each is: "Added River Song to Sunday again: it is items 2 and 5 now." (so a script run twice adds it twice; `playlist` lists them, each with its own `uid`) |
| `playlist new NAME`, `playlist rename OLD to NEW`, `playlist delete NAME` | Makes, renames or deletes a playlist (the last one stays; deleted at once, `sp undo` puts it back). The playlist in front stays in front with its open item; deleting the one in front brings the one before it (or the next) to the front |
| `playlist move NAME\|NUMBER PLACE\|up\|down` | Moves a playlist in the chooser, counting from 1. The playlist in front and its open item stay open |
| `playlist remove ITEM [from PLAYLIST]`, `playlist move ITEM to N [in PLAYLIST]` | Takes out or moves an item, by number, title or `uid` (from `playlist --json`, which names it exactly wherever it has moved to; `"#"` and its start will do); the open item of the playlist in front stays open (unless it is the one taken out). ITEM may be several, `1,3,5`, `2-4` or `"#ID"`s: all are found first, and one not there changes nothing. Several taken out are one undo step; several moved go together, in order, the first to place N. `data.changed` gives each item's `uid` as `id` |
| `playlist header TEXT [at N] [in PLAYLIST]` | A header that groups the items after it |
| `playlist media ITEM [at N] [in PLAYLIST]` | A picture or video from the media bin (the countdown video) |
| `playlist media-playlist NAME [at N] [in PLAYLIST]` | A media playlist (the announcement loop), to play from the playlist |
| `playlist placeholder NAME [at N] [in PLAYLIST]` | A place kept for something to come (the sermon slides) |
| `playlist passage REFERENCE [at N] [in PLAYLIST]` | A Bible passage, kept as `bible REFERENCE --add` keeps one (the Bible page's translations and options, named in the language typed; the same passage in the same translations there already goes in again, and the reply says where the other is), but leaving the Bible page as it is; the open item stays open |
| `playlist fill PLACEHOLDER with SONG`, `… with media ITEM` `[in PLAYLIST]` | Puts a song, or a picture or video, in a placeholder's place (a song the playlist has elsewhere already goes in too, and stays where it is: "Filled the placeholder Closing in Sunday Evening with River Song; it is at place 4 too."); the open item stays open |
| `playlist item N show-with NAME\|usual [--keep] [in PLAYLIST]` | The theme version a song or passage goes on screen in (see [theme versions](#theme-versions)) |

`playlist go` takes the item's `uid` too. In `playlist header|media|media-playlist|placeholder|passage`, a last `in` names a playlist only when
there is one called that, and a last `at` a place only when a number follows, so either word
can be part of the name: `playlist media Live at Church.mp4`, `playlist placeholder Sermon in
Romans`.

| Command | Does |
|---|---|
| `libraries`, `library list` | Lists the libraries in chooser order, with their song counts |
| `library open NAME\|all` | Shows a library's songs, or every song, in the song list |
| `library new NAME`, `library rename OLD to NEW`, `library delete NAME` | Makes, renames or deletes a library (its songs stay; deleted at once, `sp undo` puts it back) |
| `library move NAME\|NUMBER PLACE\|up\|down` | Moves a library among the named libraries, counting from 1. All Presentations stays above them |
| `library add SONG… to LIBRARY`, `library remove SONG… from LIBRARY` | Puts songs in a library or takes them out (quote each name with spaces) |
| `library tidy [--apply] [--keep-numbers] [--titles-from FOLDER]` | Puts the library's songs right as an import does ([below](#tidying-the-library)): lists every change, and makes them with `--apply`. At the computer only |

Quote a name containing the word `to` when moving a whole playlist. With `--json`, `playlists --rev`
gives the names and their order's `rev`. Send that value as `--rev REV` at the end of a playlist
command that uses a number to have it refused if the order has changed.

With `--rev`, `playlist open` reads a number as a one-based place in the playlist chooser.
The same rule applies to `--aim` in `go`, `next` and `previous`, using the items' revision and
their places in the playlist in front. Without `--rev`, these commands look for an exact
name or title first, then a valid place, then a partial name or title.

    $ sp playlist new Sunday Evening
    Made the playlist Sunday Evening.
    $ sp playlist add "Blessed Assurance" to sunday evening
    Added Blessed Assurance to Sunday Evening.
    $ sp playlist header Opening songs at 1 in sunday evening
    Put the header Opening songs at place 1 in Sunday Evening.
    $ sp playlist "Sunday Evening"
    Sunday Evening
      1. — Opening songs —
      2. Blessed Assurance
      3. John 3:16-18
    $ sp playlist move 3 to 1 in sunday evening
    Moved John 3:16-18 to place 1 in Sunday Evening.
    $ sp playlist remove 9 from sunday evening
    No item called “9”. Sunday Evening has 3 items.
    $ sp library add "Blessed Assurance" "River Song" to Favourites
    Added to Favourites: Blessed Assurance, River Song.

    $ sp playlist media Bars.mp4 at 1 in sunday evening
    Put the video Bars.mp4 at place 1 in Sunday Evening.
    $ sp playlist media-playlist Announcements at 1 in sunday evening
    Put the media playlist Announcements at place 1 in Sunday Evening.
    $ sp playlist placeholder Sermon slides in sunday evening
    Put the placeholder Sermon slides at place 6 in Sunday Evening.
    $ sp playlist "Sunday Evening"
    Sunday Evening
      1. Announcements (media playlist)
      2. Bars.mp4 (video)
      3. John 3:16-18
      4. — Opening songs —
      5. Blessed Assurance
      6. Sermon slides (placeholder)
    $ sp playlist go Announcements 1 in sunday evening
    Playing the media playlist Announcements, round and round.
    $ sp playlist go "Sermon slides" 1 in sunday evening
    Sermon slides is a placeholder; it has nothing to show yet (sp playlist fill Sermon slides with SONG).
    $ sp playlist fill "Sermon slides" with "River Song" in sunday evening
    Filled the placeholder Sermon slides in Sunday Evening with River Song.

A playlist item or library entry whose song no longer exists is kept and listed as
"(missing)"; a picture, video or media playlist that has gone is listed as "(missing picture or
video)" or "(missing media playlist)". A placeholder, once filled, becomes the song, picture or
video that fills it, as in the window, so it is listed as that.

The JSON of `playlist` has an object for each item: its number (`item`), `kind` (`song`,
`passage`, `header`, `media`, `media_playlist`, `placeholder`, or `voxlive`), `title` as the
playlist shows it, `missing`, and `text`, the line above. A song has its `id` and its `number`
in `sp songs`; a picture or video its `number` in `sp media` and `media_type` (`picture` or
`video`); a media playlist its `number` in `sp media-playlist`; a passage the `bibles` it was
kept with:

```json
[
  {"item": 1, "kind": "header", "title": "Worship", "missing": false, "text": "— Worship —"},
  {"item": 3, "kind": "song", "title": "River Song", "missing": false, "text": "River Song",
   "id": "e6985576-8dfd-44d8-b81c-99a7dc6a9b54", "number": 3},
  {"item": 4, "kind": "passage", "title": "Psalms 117:1-2", "missing": false,
   "text": "Psalms 117:1-2", "bibles": ["kjv", "web"]},
  {"item": 5, "kind": "media", "title": "media.png", "missing": false,
   "text": "media.png (picture)", "number": 1, "media_type": "picture"},
  {"item": 6, "kind": "placeholder", "title": "Sermon slides", "missing": false,
   "text": "Sermon slides (placeholder)"}
]
```

### Tidying the library

`library tidy` puts the songs already in the library right, the way an import puts each song
it brings in right ([features.md](features.md) says what that does). Without `--apply` it
changes nothing. It lists every change it would make, by kind: each title before and after,
with titles that are only a number listed apart; each slide it would part, and why; and the
letters and spaces it would put right, song by song. It also lists the slides it would leave
whole (when a translation doesn't part the same way), and songs with the same words, which it
only lists. `--apply` makes the changes. Each song keeps its id, theme, arrangements and
places, and a copy of each song's file as it was goes first into "Backup before tidying" and
the date, in the data folder. `--keep-numbers` leaves the number-only titles as they are.
Songs kept in step with the song catalog or TimelyChurch are left alone, and so is a song
whose file changed outside the app (the reply names it). Run again, it says there is nothing
to tidy. `--json` gives each song with a change (`id`, `title_before`, `title`,
`title_fixes`, `splits`, `left_whole`, `chars`, `libraries`, `from_file`, and with `--apply`
`not_done`), `duplicates`, the `backup` folder and the `counts`. It isn't open to a remote page
or an AI assistant.

`--titles-from FOLDER` names songs brought across from a folder of song documents (`.pro`) as
an import names them now: after their files ("12 - Amazing Grace"), not by the name each
document keeps inside, which earlier imports used. FOLDER is the folder they were imported
from (or the folder holding it), and it is only read. A song is found there by what it was
imported as, its old title and its words; one already named after its file is recognised,
and run again it finds nothing left. Songs found in several files that would name them
differently, and songs not found there (imported from somewhere else, or changed since), are
listed, and the other rules alone name them.

    $ sp library tidy
    Tidying would change 6 of the library's 7 songs. Nothing has changed yet: sp library tidy --apply does it.

    Garbled titles put back (1):
        ╨í╨▓╨╡╤é ╨╜╨░╨┤ ╤Ç╨╡╨║╨╛╨╣  →  Свет над рекой

    “Untitled” titles given the song's first line (1):
        Untitled  →  Lanterns along the road

    File endings taken off titles (1):
        Morning Star (modified).docx  →  Morning Star (modified)

    Number-only titles given the song's first line (--keep-numbers leaves them) (1):
        619  →  619 - Round the harbour lights

    Slides parted (3 slides in 3 songs):
        619 - Round the harbour lights: slide 1 into 2 (at a “* * *” line)
        Harbour Lights: slide 1 into 2 (at a “* * *” line)
        River Song: slide 1 into 2 (12 lines)

    Words put right in 2 songs: 2 “* * *” lines.
        619 - Round the harbour lights: 1 “* * *” line
        Harbour Lights: 1 “* * *” line

    Songs with the same words, listed only (1 set):
        619 - Round the harbour lights  =  Harbour Lights
    $ sp library tidy --apply
    Tidied 6 of the library's 7 songs.
    Their files as they were are kept in /path/to/test-library/Backup before tidying 2026-11-25.
    …
    $ sp library tidy
    Nothing to tidy: the library's 7 songs are as an import leaves them.
    …

## Themes

| Command | Does |
|---|---|
| `themes`, `theme templates THEME` | The themes; a theme's templates, what each is for, and their boxes (font, size, place); then each version's templates (JSON `versions`: `name`, `templates`) |
| `theme main THEME` | The theme songs and Bible slides use unless they set their own |
| `theme duplicate THEME [as NAME]`, `theme rename THEME to NAME`, `theme delete THEME --yes` | Copies, renames or deletes a theme (Built-in stays; the main theme may go, as in the window, and presentations and Bible slides then use the built-in theme) |
| `theme box THEME TEMPLATE BOX key=value…` | A template box's look (the `slide style` keys) and place (`x= y= w= h=`) |
| `theme template THEME TEMPLATE for=songs\|bible\|both\|none` | What a template is for (a theme has one Bible template; `for=bible` takes it off songs, as the Theme Editor's Used For › Bible does, and `for=both` keeps it for songs too). Another Bible template for the main theme points the Bible page's translations at its boxes, as choosing one in Bible Options does |
| `theme template add THEME [after TEMPLATE] [in VERSION] [as NAME]` | A template, as the Theme Editor's Add makes it, after the one named (the last if none is): with that one's main box only, called "Template N", by hand among the usual templates and for songs in a version |
| `theme template duplicate THEME TEMPLATE [in VERSION] [as NAME]` | A copy of a template after it, called "… copy", as the editor's Duplicate |
| `theme template duplicate THEME TEMPLATE to VERSION` | A copy of one of the usual templates in one of the theme's versions, as the version's Add a Copy Of |
| `theme template delete THEME TEMPLATE [in VERSION]` | Deletes a template at once, as the editor's Delete (it asks nothing): `sp undo` puts it back. A theme keeps one usual template; a version's last takes the version out of the theme (undo puts both back). Bible slides that used it use the template that suits them best |
| `theme template rename THEME TEMPLATE [in VERSION] to NAME`, `theme template move THEME TEMPLATE [in VERSION] up\|down\|N` | Renames a template; moves it one place up or down the list, or to number N |
| `theme link THEME TEMPLATE OBJECT fields\|picture PATH\|fill PATH [/ PATH]\|show-when PATH\|off [WHAT]` | What live values one of a template's own objects follows (its shapes, pictures and text; not the boxes for a slide's words, which take their words from each slide), in the same words as `slide link`. Every slide drawn with the template shows it, on every screen with that theme. The object is named as `object … template THEME TEMPLATE` names it: its number (the boxes for words are counted too), name or `#ID`; a box for words is refused |

With `in VERSION` these work on one of the theme's versions' templates (`theme templates` lists
them). A Theme Editor open on the theme keeps the template it has open; while a slide is on
screen, the screens show the change from the next slide shown, as the editor's changes do. Each
reply's JSON has `theme`, `version`, `template` (`name`, `number`, `id`) and `templates`, the
names in order. A theme called one of the verbs is reached by `theme template THEME TEMPLATE
for=…` as before. Adding, copying, renaming and moving are set back by another command, as in
the editor; only a delete is undone.

    $ sp theme templates Built-in
    Built-in
      1. Two languages (for songs)
           box 1: Main — SoftPresenter Sans 96pt, at x=120 y=170 w=1680 h=400
           box 2: Translation — SoftPresenter Sans 64pt, at x=120 y=610 w=1680 h=320
           box 3: Reference — SoftPresenter Sans 44pt, at x=120 y=950 w=1680 h=80
      2. One language (for songs)
           box 1: Main — SoftPresenter Sans 96pt, at x=120 y=240 w=1680 h=600
           box 2: Reference — SoftPresenter Sans 44pt, at x=120 y=950 w=1680 h=80
      3. Bible (for Bible)
           box 1: Main — SoftPresenter Sans 96pt, at x=65 y=18 w=1790 h=378
           …
    $ sp theme duplicate Built-in as Evening
    Copied Built-in as Evening.
    $ sp theme box Evening "One language" main size=90 color=#ffcc00 y=600 h=400
    Evening, One language, Main: size 90, color #ffcc00, at x=120 y=600 w=1680 h=400.
    $ sp theme template duplicate Evening "One language" as Big
    Added a copy, the template Big, number 3.
    $ sp theme template move Evening Big 1
    Big is number 1 of 5 now.
    $ sp theme template delete Evening Big
    Deleted the template Big. Undo puts it back.
    $ sp theme main Evening
    Evening is the main theme: songs that don't set their own use it.
    $ sp theme delete Built-in --yes
    The Built-in theme stays; it can be changed but not deleted.

### Theme versions

A theme can keep a **version**: other templates for a moment in the service, such as the
offering (the words moved up, a giving picture where the translation was). The name is shared:
switching to "Offering" changes every audience screen whose theme has an Offering version, each
in its own way; a screen whose theme has none, or no template of it for the slide's kind (songs
or Bible), keeps the usual look. A version's template wins over one a slide names, and words
it has no box for (the translation, say) are left off. Only the slide changes: props, messages
and the copyright line keep their look.

| Command | Does |
|---|---|
| `version list` (or `version`) | The versions, the themes that have each with their templates, and which is on |
| `version add NAME to THEME [from TEMPLATE…]` | Gives a theme a version, starting from copies of the templates named (each one word, or quoted), or of its song templates. A name another theme's version has makes it that version, so the screens switch together |
| `version rename OLD NEW` | Renames a version in every theme that has it (`version rename OLD to NEW` too) |
| `version remove NAME from THEME` | Takes a version out of a theme, with its templates, at once (`sp undo` puts it back). A version no theme has any more is gone, and playlist items set to it show in the usual look until it is back |
| `version use NAME [--keep]`, `version off` | Shows every screen whose theme has it in that version, until the next item goes on screen (with `--keep`, until switched back); `off` is the usual look. With nothing on screen, it waits for the next item |
| `version keep on\|off` | The version on stays after the next item, or ends with it |
| `playlist item N show-with NAME\|usual [--keep] [in PLAYLIST]` | A song or passage of a playlist brings that version when it goes on screen (and keeps it after, with `--keep`); it is the playlist's, the song itself doesn't change |

    $ sp version add Offering to Built-in from "One language"
    Built-in has the Offering version: copies of One language.
    $ sp version add offering to Evening
    Evening has the Offering version: copies of Two languages, One language.
    $ sp playlist item 3 show-with Offering
    Harbour Lights shows in the Offering version.
    $ sp playlist go 3
    On screen: Harbour Lights, slide 1 of 6 (Verse 1).
    $ sp status
    …
    Theme version: Offering (until the next item)
    $ sp version use Offering --keep
    The screens show the Offering version, kept until switched back.
    $ sp version off
    The screens show the usual look.

A version's templates are added, copied, deleted, renamed and moved with `theme template … in
VERSION` (above), and their objects changed in Edit › Themes; `theme box` and `object … template`
work on the usual ones.

## Screens and settings

| Command | Does |
|---|---|
| `screen add audience\|stage NAME [on display NAME\|window\|ndi NAME\|decklink NAME\|automatic]` | A new screen; as the Screens window's + adds one, it goes nowhere until told where (`on …` here, or `screen set SCREEN output=…`); a DeckLink output by its name or its number in `sp decklink` |
| `screen set SCREEN key=value…` | `name=`, `output=display:NAME\|window\|ndi:NAME\|decklink:NAME\|automatic\|off` (`off` switches the screen off, keeping where it goes: a display or window screen shows nothing, an NDI or DeckLink one sends black; any other output switches it on, there, and naming the one it had brings it back as it was), `mode=FORMAT` (a DeckLink screen's format: `1080i59.94`, `720p50`…; for a screen that fills a display, on a box with no window system, the format its display is driven at: `1080p23.98`, `1080p24`, `1080p60`…, matched by the mode's exact clock, `auto` for the one the device asks for, or `usual` for 1080p60 where it is offered; a key leaves at its fill's format), `keyer=off\|external\|internal` (a DeckLink card's keyer: fill and key on two connectors, or over the card's input; keyed, the screen is see-through and premultiplied unless `alpha=` is given too, and `keyer=off` makes it solid), `kind=audience\|stage`, `layers=slides,media,props,messages,announcements` (or `all`), `voxlive=on\|off` (an audience screen's VoxLive captions: off, it shows nothing in place of the slide while VoxLive's captions are on screen, and the slide as usual otherwise; on unless switched off; refused for a stage screen, which never shows them), `color=#RRGGBB`, `edges=L,T,R,B` (0 to 540 each), `part=WIDE,HIGH,LEFT,TOP\|on\|off` (for an LED wall that shows only a part of what it is sent: the picture is drawn at that part's own size, in the display's pixels, and put there without scaling, with black everywhere else; numbers that don't fit on the display are moved in or made smaller, never dropped; `off` uses the whole display and keeps the numbers for `on`), `picture=whole\|fill` (for a screen that is wider or taller than the slides, such as an LED wall: the whole slide with the rest of the screen empty, as usual, or the screen filled and what doesn't fit cut off; a background as wide as the screen then shows whole), `keep=top\|middle\|bottom\|left\|right` (with `picture=fill`, the part of the slide that stays: top, middle or bottom on a wide screen, left, middle or right on a tall one; the middle unless told), `theme=THEME\|main`, `layout=STAGE-LAYOUT`; for an audience screen `background=solid\|see-through`, `alpha=straight\|premultiplied` (how a see-through screen sends its soft edges; straight unless told), `key=SCREEN\|none` (shows that screen's key); for a screen sent over NDI `sound=on\|off` (whether the sound the app plays goes out with its picture; on unless switched off) and `rate=29.97\|30\|59.94\|60\|25\|50` (how many pictures a second it sends; 29.97 unless another is chosen); `on=on\|off` (the screen's switch, as on its card in Settings › Screens: off keeps where it goes, as `output=off` does, and on brings it back there as it was; refused for a screen with nowhere to go yet, which is told where first with `output=`; from the remote page, an NDI screen is switched back on at the computer, as `output=ndi:` is) |
| `screen SCREEN voxlive on\|off` | The same as `screen set SCREEN voxlive=on\|off`: whether that audience screen shows VoxLive's captions (a livestream that carries the songs and the Bible, say, switched off). SCREEN by its name or number |
| `screen delete SCREEN --yes` | Deletes a screen; there is always one audience screen, as in the Screens window, so the only one is refused (`bad_request`), and so is `screen set … kind=stage` for it |
| `settings set key=value…` | `transition=KIND[:SECONDS]`, `media_transition=…`, `copyright=never\|first\|last\|every`, `ccli_licence=TEXT` (any text on one line, as Settings › Slides' field takes it: `CSPL-12345` too), `continuous=on\|off`, `end_mark=on\|off` (the end of a song's mark, as Settings › Slides › End of a song: a mark (three stars, unless its theme chose another) under the words of a song's last slide as sung, on the audience screens), `view=grid\|words\|table` (Words Only; `easy` too), `slide_size=small\|medium\|large` (the slides' size, as View › Size chooses it: as many go across as fit; `sp settings` names it, `null` in its data when `columns` chose), `columns=2-7` (so many across whatever the window's width, as the slides are drawn two to seven across; it takes the place of a size chosen), `language=auto\|en\|es\|ru\|uk\|de` (the app's own words, as Settings › Language; `auto` follows the computer's; the replies stay in English), `interface_size=auto\|80\|90\|100\|125\|150\|175` (how large the operator's windows draw everything, as Settings › Slides › In your window › Interface size; `auto` draws a window bigger than 1440 × 900 points larger in proportion, up to 125%; a fixed size over 100% goes no larger than the window has room for, which `sp settings` says; 80% and 90% are always what was chosen; a `%` after the number is taken too), `room_name=NAME` (the room's name on the waiting screen of a copy started with `--screens-only`: at most 40 letters, quoted if it has spaces; `room_name=` with nothing after it goes back to the computer's name), `keys_on_buttons=on\|off` (Settings › Keys › Show keys on buttons, the switch at the foot of the key list too: a small tag beside each button with its key, all the time), `live_edit=on\|off` (the Edit view's Live Edit: with it on, a change to a song's slide on screen, from the window, `sp`, a page or an assistant, shows there at once; off, the screens show it when the slide is next shown and the reply says so; off again at every start, as the checkbox is; `sp settings` names it, and its data has `live_edit`), `start_at_login=on\|off` (Settings › About › Start when this computer starts: the computer opens SoftPresenter when someone signs in to it. On a Mac a launch agent, `~/Library/LaunchAgents/com.softpresenter.app.start-at-login.plist`, that opens the app; on Windows the value `SoftPresenter` under the user's `Software\Microsoft\Windows\CurrentVersion\Run` key (one Task Manager's Startup apps turned off counts as off, and on takes Task Manager's mark away); on Linux `~/.config/autostart/softpresenter.desktop`. Off removes that one thing and nothing else. `sp settings` says it as the system has it, read each time (`--json` `start_at_login`, `null` when it can't be read). At the computer only, never from a page or an assistant; refused, with nothing changed, in a test copy (its own data folder or socket) and in a copy run from where it isn't installed (on a Mac, outside Applications)) |

More `settings set` keys: the main theme's end of song look, as Settings › Slides › Change how it looks… sets it, only in that window's own choices: `end_look_mark=star\|dash\|degree\|bullet\|dot\|small-square\|square` (or the mark itself), `end_look_size=40-160` (in tens: the words' size is 100), `end_look_colour=words\|#RRGGBB` (the words' own, or one of the window's eight: `#ffffff`, `#000000`, `#d2cec6`, `#ff4a1a`, `#ffc400`, `#34c56b`, `#4285f4`, `#cc4eb4`), `end_look_place=under\|bottom`, `end_look_under=each\|last` (on a slide in two languages, a mark under each language's words or the last only); `church_languages=CODE,…` (the setup's Languages step: `en`, `es`, `ru`, `uk`, `de`, top first; the Free Songbooks and Bibles windows list them first). `transition=` and `media_transition=` take a direction as a third part (`transition=push:0.6:from-left`): A transition that moves (Push, Move In, Reveal, Fly In, Zoom In, Wipe, Split, Blinds, Checkerboard, Swap) takes a direction among its words: `from-left`, `from-right`, `from-top` or `from-bottom` (`from left` or `left` too); one not typed is the one it had, as the window's picker keeps it when another kind is chosen, and a direction for a kind that doesn't move is refused. `sp settings` says the end look and the church's languages too (`--json`: `end_look`, `church_languages`).

    $ sp screen add stage Band
    Added the stage screen Band. It goes nowhere yet: say where with screen set "Band" output=display:NAME|window|ndi:NAME|decklink:NAME|automatic.
    $ sp screen add stage Choir on window
    Added the stage screen Choir, on a window.
    $ sp screen add audience Stream on ndi Sanctuary
    Added the audience screen Stream, on NDI as Sanctuary.
    $ sp screen add audience Lobby on display "Lobby TV"
    Added the audience screen Lobby, on the display Lobby TV (not connected now; the screen waits for it; connected: Built-in Retina Display).
    $ sp screen set Band "layout=Words Only"
    The screen Band: stage layout Words Only.
    $ sp screen set Lobby layers=media color=#336699
    The screen Lobby: shows media, colour #336699.
    $ sp settings set copyright=last ccli_licence=1234567 view=words columns=4
    Settings: copyright line on a song's last slide, CCLI licence 1234567, Words Only, 4 slides across.
    $ sp settings set columns=40
    columns is 2 to 7.

A screen set to a display that isn't plugged in keeps it by name and waits for it. Displays are
named as the system names them (`sp displays`): on a Mac as System Settings does, on Windows by
the name the monitor gives itself, as Windows' display settings show it ("Mi TV"), or by its
device name (`\\.\DISPLAY2`) where it gives none. A display can still be given by its device
name (`screen add audience Lobby on display \\.\DISPLAY2`), and a screen saved under one before
still finds its display; either is saved under the monitor's name from then on. The main
display, with the menu bar or the taskbar, is never filled.

`sp ndi status` says how NDI stands on this computer, as the NDI card in Settings › Integrations
says it: installed or not, its version, whether a newer one may be available, or how far an
install has got. JSON: `installed`, `version`, `way` (how it is installed here: `sdk`, `package`,
`sdk5` or `installer`), `removable`, and the card's `line` and `under`. NDI is installed, updated
and removed on that card, where its licence is read and accepted; `sp ndi install`, `update` and
`remove` say so. Only at the computer.

### The keys that run the show

Settings › Keys from the command line: what each key that runs the show does, the key layout,
and what puts a slide on screen with the pointer. Each change is kept with the settings, as one
made in the window is, and Settings › Keys shows it at once.

| Command | Does |
|---|---|
| `keys` | Every row of Settings › Keys in its order (the keys added first, then Esc, the F keys off a Mac, Space, → and ←, Page Down and Page Up, Home and End, and "."), each with what it does and, where it was changed, what the layout gives it; the key layout, and how a click shows a slide. `--json` gives each row (`key`, `cap`, `action`, `does`, `default`, `changed`, `added`), `layout`, `click`, `click_chosen`, `keys_on_buttons`, `f_keys` and every action there is (`actions`) |
| `keys set KEY ACTION` | What a key does. KEY by its name (`esc`, `f5`, `space`, `right`, `pagedown`, `period`, `b`, `numpad1`…) or its cap (`Esc`, `→`, `"Page Down"`, `.`); ACTION by its name (`clear_all`, `clear_slide`, `clear_media`, `clear_props`, `clear_audio`, `clear_messages`, `hide_words`, `next`, `previous`, `first`, `last`, `show_selected`, `show_again`, `add_to_playlist`, `remove_from_playlist`, `go_bible`, `go_service`, `nothing`) or as Settings › Keys says it (`"Clear All"`); `stage_layout NAME` switches every stage screen to that layout and `run_macro NAME` runs that macro, each by its name, number or id. Only a key with a row: on a Mac the F keys have none until added |
| `keys add KEY` | A key into the list, at the top, doing Nothing until set (an F key added on a Mac starts at what the layout gives it off one), as Add a Key… does. The keys the app keeps are refused in Add a Key's words: Enter, Tab, ↑, ↓, Delete, Backspace, / and ?. A modifier, a lock key or a key the app doesn't read is no key |
| `keys remove KEY` | A key added, out of the list (its ×). A row every layout lists can't be taken out: `keys set KEY nothing` makes it do nothing |
| `keys reset` | Reset to Defaults: every row back to what the key layout gives it, and the keys added out |
| `keys layout standard\|alternative` | The Key layout switch: `standard` (Esc and F1 clear everything, F2 to F6 one layer each) or `alternative`, the window's second layout (Esc and the full stop clear the slide; F5 shows, F2 adds to the playlist, F1 clears all). Every row does what the layout gives it; the keys added stay, each doing what it was set to. The layout already chosen changes nothing |
| `keys click one\|double` | Show a slide with: one click on any slide, or a double-click (one click within the item already on screen; on the Bible page always two). Chosen, it stays, whatever the layout is set to later; until then it follows the layout (a double-click with `alternative`) |

    $ sp keys set esc clear_slide
    Esc does Clear Slide now (the layout's: Clear All).
    $ sp keys add b
    Added B at the top of the list, doing Nothing: keys set b ACTION says what it does.
    $ sp keys set b next
    B does Next Slide now.
    $ sp keys remove esc
    Esc is one of the rows every layout lists: it can't be taken out (keys set esc nothing makes it do nothing).
    $ sp keys add enter
    Enter always puts the picked slide on screen. Press another.

A key that types / or ? never runs a row, wherever the keyboard's layout puts it (the find box
and the list of keys are theirs), so a `slash` added on a US keyboard does nothing there.

A screen can play out of a Blackmagic Design DeckLink card, where Blackmagic's Desktop Video (16.0 or
later) is installed. `sp decklink` lists the outputs as the driver names them (a DeckLink Duo 2
shows four, one for each SDI connector), with the formats each plays in and whether it can key.
A new DeckLink screen (and `output=decklink:…` without `mode=`) starts in the format set for
that output in Desktop Video Setup, where SoftPresenter offers it there and can play it; else in
1080i59.94, the usual HD format (else 1080i50, else the output's first 1080-line format).
`mode=` sets the format the switcher or projector expects, and a screen keeps the format it has.
`sp decklink`, `sp screens` and the replies to `screen add` and `screen set … output=` say where
the format comes from: as Desktop Video Setup has it, the usual one (and why: Desktop Video
Setup sets none, or one SoftPresenter doesn't offer), or set in SoftPresenter (with what Desktop
Video Setup has). The card's setting is read when the app starts, when a card is plugged in or
taken away, and when `sp decklink` is run. Each output plays one screen. A screen keeps its
output while the card is away and plays out of it again when it is back, never out of another
card. A quiet test copy (`SOFTPRESENTER_QUIET`) never plays out of a card; with
`SOFTPRESENTER_PRETEND_DECKLINK=1` it lists made-up devices that play into nothing, to try this.
On such a test copy (a real card is listed by its own name, "DeckLink Duo (1)"):

    $ sp decklink
      1. Pretend DeckLink (1): SDI, no keying; formats 720p50, 720p59.94, 720p60, 1080i50, 1080i59.94, 1080i60, 1080p23.98, 1080p24, 1080p25, 1080p29.97, 1080p30, 1080p50, 1080p59.94, 1080p60; a new output starts in 1080p30, as Desktop Video Setup has it
      2. Pretend DeckLink (2): SDI, no keying; formats 720p50, …; a new output starts in 1080i59.94, the usual HD format: Desktop Video Setup has NTSC, which SoftPresenter doesn't offer
      3. Pretend DeckLink (3): SDI, no keying; formats 720p50, …; a new output starts in 1080i59.94, the usual HD format: Desktop Video Setup sets none
      …
      5. Pretend DeckLink Keyer: SDI, external and internal keying; formats 720p50, …; a new output starts in 1080p29.97, as Desktop Video Setup has it
    $ sp screen add audience Switcher on decklink 1
    Added the audience screen Switcher, on Pretend DeckLink (1) at 1080p30, as Desktop Video Setup has it.
    $ sp screen set Switcher mode=1080p29.97
    The screen Switcher: in 1080p29.97.
    $ sp screens
      1. Screen 1: In a window
      2. Switcher: Playing at 1080p29.97; format 1080p29.97, set in SoftPresenter: Desktop Video Setup has 1080p30
    $ sp screen set Switcher mode=1080i47
    Pretend DeckLink (1) has no format 1080i47. Its formats: 720p50, 720p59.94, 720p60, 1080i50, 1080i59.94, 1080i60, 1080p23.98, 1080p24, 1080p25, 1080p29.97, 1080p30, 1080p50, 1080p59.94, 1080p60.

Where the card can key (`sp decklink` says so; a DeckLink Duo 2 can once Desktop Video Setup
pairs its connectors), the card itself can send an audience screen's fill and key, in step.
Keying and the background are one choice: `keyer=external` or `keyer=internal` also makes the
screen see-through, so that only the words are keyed, with premultiplied soft edges (what a
switcher's keyer usually expects, such as an ATEM with Pre Multiplied Key on), unless `alpha=` is
given in the same command; `keyer=off` makes it solid again, unless `background=see-through` is
given too. A keyed screen can't be made solid but by turning its keyer off:

    $ sp screen set Switcher keyer=external
    Pretend DeckLink (1) can't do external keying in its card's present profile (it can do no keying).
    $ sp screen set Switcher output=decklink:5
    The screen Switcher: on Pretend DeckLink Keyer at 1080p29.97, as Desktop Video Setup has it.
    $ sp screen set Switcher keyer=external
    The screen Switcher: fill and key from the card's keyer, see-through, premultiplied alpha.
    $ sp screens
      1. Screen 1: In a window
      2. Switcher: Playing at 1080p29.97, fill and key; format 1080p29.97, as Desktop Video Setup has it; see-through, premultiplied alpha
    $ sp screen set Switcher background=solid
    Switcher is keyed by its DeckLink card, so it is see-through; keyer=off makes it solid.
    $ sp screen set Switcher keyer=internal alpha=straight
    The screen Switcher: keyed by the card over its input, see-through, straight alpha.
    $ sp screen set Switcher keyer=off
    The screen Switcher: keyer off, solid.

In `--json`, `sp screens` gives each screen's `picture` (`whole` or `fill`), its `keep` (`null`
while the slide is shown whole), the `part` of its display it uses (`wide`, `high`, `left` and
`top`; `null` for all of it) and its display's or window's `size` in pixels, `[wide, high]`
(`null` while it isn't going out).

A stage screen is never keyed (its picture is always solid): `keyer=external` is refused for one,
and `kind=stage` turns a keyed screen's keyer off. A keyed screen saved solid by an earlier
version, whose key was all white, opens see-through with premultiplied soft edges, once, and the
log says so; a stage screen saved keyed opens with its keyer off.

In `--json`, `sp screens` gives a DeckLink screen's `format`, `format_from` (`card`, `usual` or
`set`) and `format_words`, all `null` for other screens (while the card is away, `format` is
still given and the other two are `null`);
`sp decklink` gives each output's `default_format` with `default_format_from` (`card` or
`usual`) and `default_format_words`, and `card_format`, the format Desktop Video Setup has for
it (`null` when none is set, the driver doesn't say, or the output doesn't list it). The
pretend devices are set as a real card might be: (1) to 1080p30, (2) to NTSC, (3) to none, (4)
doesn't say, and the keyer is set to 1080p29.97, as for a switcher.

Without the driver, `sp decklink` says Desktop Video isn't installed (or is too old) and there
are no DeckLink outputs to choose; a screen saved with one says the same in `sp screens`.

### Checking a DeckLink card

`softpresenter decklink-check` is the app's own program run from a terminal, with no app
needed (on a Mac, `/Applications/SoftPresenter.app/Contents/MacOS/softpresenter decklink-check`,
or wherever the app is). It lists the devices, the formats each plays in (B: 8-bit BGRA, Y: 8-bit
YUV, K: can key) and whether each can key, and with `play` sends a test picture to one device:

    softpresenter decklink-check
    softpresenter decklink-check play 1 --seconds 10
    softpresenter decklink-check play "DeckLink Duo (2)" --format 1080p29.97
    softpresenter decklink-check play 1 --key external --seconds 20

The picture is colour bars with a white bar moving across them, so a freeze or a stutter shows;
with `--key`, the card's keyer is on and the bottom half is clear but for a white ramp from clear
to solid and a soft-edged moving bar, to check the key (`--alpha premultiplied` sends it
premultiplied). Nothing is sent unless a device is named; the check says what it will send
where, and waits for `yes` (or `--yes`), before it does. It plays through the same output the
app uses, stops after the seconds asked for (10 unless told), and says how many frames played,
late and dropped. From the source, `cargo run -p sp-decklink --example decklink_check -- …` is
the same.

The listing says, for each device, the format a new output starts in and where it comes from,
and the format Desktop Video Setup has for it exactly as the driver gives it (the SDK's four
letters, such as `'Hp30'` for 1080p30; `'iunk'` or nothing when none is set). `play` without
`--format` sends in the same format, or with `--key`, in the usual one if the card can't key in
Desktop Video Setup's. With pretend devices:

    1. Pretend DeckLink (1)
       …
       A new output starts in 1080p30, as Desktop Video Setup has it.
       Desktop Video Setup's default format, as the driver gives it: 'Hp30'.

    3. Pretend DeckLink (3)
       …
       A new output starts in 1080i59.94, the usual HD format: Desktop Video Setup sets none.
       Desktop Video Setup's default format, as the driver gives it: 'iunk'.

A see-through screen is clear wherever nothing is drawn, for a video switcher or streaming
software to lay the words over its camera picture: the media, the themes' backgrounds and the
screen's colour are left out (features.md says what stays). Over NDI it carries its clear parts.
For a switcher that takes the words and their shape as two inputs, a second screen is made its
key, on a second display or NDI name of the same kind:

    $ sp screen set Stream background=see-through
    The screen Stream: see-through, straight alpha.
    $ sp screen set Stream alpha=premultiplied
    The screen Stream: premultiplied alpha.
    $ sp screen add audience Stream key on ndi Sanctuary key
    Added the audience screen Stream key, on NDI as Sanctuary key.
    $ sp screen set "Stream key" key=Stream
    The screen Stream key: the key of Stream.
    $ sp screens
      1. Screen 1: Filling "3DTV", 1920 x 1080
      2. Stream: Sending as "Sanctuary" to 1 receiver; see-through, premultiplied alpha
      3. Stream key: Sending as "Sanctuary key" to 1 receiver; key of "Stream"
    $ sp screen set "Stream key" output=window
    The screen Stream key: on a window.
    $ sp screens
      …
      3. Stream key: In a window; key of "Stream" ("Stream" is on NDI. A key goes out beside its fill on two displays or windows, or on two NDI names, so this shows black.)
    $ sp screen set Lobby alpha=straight
    Lobby is solid; add background=see-through to send it see-through with that alpha.
    $ sp screen set "Stream key" key=none
    The screen Stream key: not a key.

A screen sent over NDI sends the sound the app plays (videos, audio playlists) with its picture,
unless it is switched off for that screen:

    $ sp screen set Stream sound=off
    The screen Stream: sound off.
    $ sp screens
      …
      2. Stream: Sending as "Sanctuary" to 1 receiver; see-through, premultiplied alpha; no sound
    $ sp screen set Stream sound=on
    The screen Stream: sound on.
    $ sp screen set "Screen 1" sound=off
    The screen Screen 1: sound off, (sound goes out with a screen sent over NDI; this one isn't).

A screen sent over NDI sends 29.97 pictures a second unless another rate is chosen for it: the
rate the equipment that shows it plays at (29.97, 30, 59.94, 60, 25 or 50). `sp screens` says a
rate other than 29.97, and `sp screens --json` gives each NDI screen's `rate`:

    $ sp screen set Stream rate=59.94
    The screen Stream: 59.94 pictures a second over NDI.
    $ sp screens
      …
      2. Stream: Sending as "Sanctuary" to 1 receiver; 59.94 pictures a second

In the JSON of `screens`, `sound` is `true` or `false` for a screen sent over NDI and null for
any other.

The JSON of `screens` gives each screen's `background` (`solid` or `see-through`), `alpha`
(`straight`, `premultiplied`, or null), `key_of` (the name of the screen whose key it shows, or
null) and `key_trouble` (why a key shows black, or null), beside `name`, `doing` and `shown`;
for a DeckLink screen, `format`, `format_from` and `format_words` ([above](#screens-and-settings)).

### The screens only, for a box behind the TVs

`softpresenter --screens-only` starts SoftPresenter with no window of its own: only the screens
open. It is for a small computer behind a room's TVs (SoftPresenter Room) that someone runs from
a phone, through Remote Control or the room's code (`sp remote room open`), or with `sp`, with
nobody at the computer.

- Every display the computer has is a screen's: none is kept for an operator, not even the only
  one. A screen set to Automatic, as a fresh copy's one screen is, fills the first display, full
  screen, and stays Automatic, so it fills whichever display is there the next time. A further
  display gets a screen of its own with the same picture, added to `sp screens`; to keep one
  dark, switch its screen off (one removed is added again). A screen set to a display that isn't
  connected fills a free one until its own is back.
- Remote Control switches itself on at the first start, with no password, so the code to join by
  is on the screens with nothing set up. Until a password is set (`sp remote password`) nobody
  can sign in with one, so a phone can only join the room. Switched off (`sp remote off`), it
  stays off.
- The screens' windows stay above other windows on desktops that support window levels. They
  never show the pointer or the close button.
- `sp`, Remote Control (on or off as it was left), timers, video and sound go on without the
  window. What needs the window does nothing: a picture of it, a key pressed in it, a menu. The
  phone page's live picture is the audience screen's own picture, made smaller.
- A question the app would ask in a window of its own isn't asked; the log says so.
- An audience screen with nothing on it shows the room's waiting screen in place of black: the
  room's name (`sp settings set room_name="Fellowship Hall"`; the computer's name until one is
  set) and the room's code, which the copy draws itself: its address as a QR code for a phone
  to scan, and written under it to type on a laptop. Once a phone has joined it holds the room:
  the empty screens are black and no code is drawn, until the phone signs out, is released
  (`sp remote room release`) or forgotten, or has been away for 10 minutes; then a new code is
  on the screen. With Remote Control off or listening on this computer only, it says that phone
  control is off; with no address on a network, that there is no network. Whatever is put on the screens takes
  its place until they are cleared. A copy started without `--screens-only` never shows it, and
  a screen sent over NDI or to a DeckLink output never has it.
- It can't be used with `--capture-home`, which saves a picture of the window it doesn't open.
- On Linux with no desktop running (no Wayland or X11 to connect to), it shows the screens on
  the displays themselves, through the graphics card's planes, and needs no compositor: each
  connected display is one a screen can fill. Another program drawing on the card (a compositor
  left running) keeps it from doing so, and the log says so. `SOFTPRESENTER_PLANES=off` in the
  environment keeps to windows, and `=on` asks for the planes even when a desktop is found.

## VoxLive

[VoxLive](https://voxlive.app) translates the sermon live. Connected with an API key made in
VoxLive (Settings › API keys, with the screens permissions), SoftPresenter finds the church's
VoxLive screens.

| Command | Does |
|---|---|
| `voxlive` | Whether VoxLive is connected (the key's first characters, VoxLive's handle for it) and how many screens it has, or in plain words why not; and how the last look save went, until that look is closed or the key changes (a save VoxLive couldn't be reached for, until VoxLive answers again) |
| `voxlive screens` | The church's VoxLive screens: name, language, captions or Scripture (JSON: `id`, `name`, `language`, `mode`, `can_show`; a remote page isn't given the `id`) |
| `voxlive connect` | Connects with a key read from the standard input, never from an argument (an argument would stay in the shell's history): pipe it in or paste it. The key is checked in the background; `voxlive` then says how it went |
| `voxlive show N\|NAME` | Puts that VoxLive screen's captions on the screens, in place of what is there, like clicking Show in the Translation tab. The card's key then reads On screen and clicking it takes the captions off. `go` and `next` move on as usual |
| `voxlive look N\|NAME` | That screen's look: every setting VoxLive describes, with its value and its choices or range (JSON: the look's settings) |
| `voxlive look N\|NAME setting=value …` | Saves those settings of the screen's look to VoxLive (the screen changes at once, wherever it shows). Each is checked against VoxLive's description first: one of its values, a colour such as `#FFE14D`, `on` or `off`, or a number in its range. If the screen changed in VoxLive since it was last found, nothing is written and the screen is taken as VoxLive has it now (so `voxlive look N` shows it, and the same command again saves over it); `voxlive` says how it went |
| `voxlive refresh` | Finds the screens again now (they are also found every 30 seconds) |
| `voxlive disconnect --yes` | Forgets the key on this computer (it stays in VoxLive until revoked there) |
| `voxlive retry` | VoxLive's Try Again: reads the key kept on this computer again, when it couldn't be read (the computer may ask first; `voxlive` then says how it went). Refused when there is no such key to read again, and while something is on the screens and the display with the menu bar is one of them, where macOS would ask. At the computer only |

    $ echo "$VOXLIVE_KEY" | sp voxlive connect
    Checking the key with VoxLive; sp voxlive says how it went.
    $ sp voxlive
    VoxLive: Connected (key vxk_live_abc…), 2 screens.
    $ sp voxlive screens
      1. Spanish captions · ES (captions)
      2. Scripture · RU (Scripture)
    $ sp voxlive show spanish
    On screen: VoxLive, Spanish captions · ES.
    $ sp voxlive look spanish size=72 text=#FFE14D
    Saving the look of Spanish captions · ES to VoxLive; sp voxlive says how it went.
    $ sp voxlive
    VoxLive: Connected (key vxk_live_abc…), 2 screens. Saved the look of Spanish captions · ES to VoxLive.

The screens also show as the slides of the VoxLive item, under LIBRARY in the window; it isn't
in `sp songs`, and `playlist add VoxLive` puts it in a playlist. A screen whose page isn't at
VoxLive's own display is listed with "no page to show" (`"can_show": false` in the JSON), and
`voxlive show` says so. A mode VoxLive adds later shows by its own name in place of captions or
Scripture.

An audience screen can leave the captions out (`screen SCREEN voxlive off`, above): while they are
on screen it shows nothing in place of the slide, and NDI and DeckLink send nothing of them. While
no screen going out shows them, the screen's live display isn't opened at all.

The key is kept in the computer's store for secrets (the Keychain on a Mac, Credential Manager
on Windows, the keyring on Linux, which needs the `secret-tool` command; without one, `voxlive
connect` refuses and says why), and never appears in the log, a reply or a file. A key
VoxLive refuses stops the asking until another is given: VoxLive pauses an address that keeps
trying a wrong key, which would stop the church's other devices too. A test copy (one started
with `SOFTPRESENTER_DATA`) keeps its own key in its own folder and never touches the owner's;
`SOFTPRESENTER_VOXLIVE_API` can point it at a stand-in for VoxLive on this computer (plain http
to 127.0.0.1 or localhost only).

## Canva Sync

Canva Sync keeps the announcements video fresh from the church's Canva presentation: the pages
above a divider page, exported as a 1080p video into `Media/Canva Sync` in the library, which the
media playlist Announcements follows. It uses an integration of the church's own, made in Canva's
developer portal with the scope `design:content:read` and the redirect URL
`http://127.0.0.1:51793/canva-sync`.

| Command | Does |
|---|---|
| `canva`, `canva status` | Whether Canva Sync is signed in (the integration's first characters), the presentation and its divider page, a sync under way, the last video made and the last problem; after the old script's sign-in was taken over, how to switch the old script off |
| `canva sync` | Fetches a fresh video now, in the background (a job: `sp job N`, or add `--wait`, which takes minutes while Canva renders). Only one sync runs at a time; anything that goes wrong leaves the video in the media bin as it was |
| `canva stop` | Stop: the sign-in waiting for the browser, or the sync under way, stops; the video in the media bin stays as it was. Refused when nothing is under way |
| `canva connect` | Signs in with the integration's client ID and secret, read from the standard input (never as arguments): typed at a terminal, the ID and then the secret, which isn't shown (the terminal shows typing again afterwards, and after Ctrl-C or Ctrl-Z too); piped, both on one line. Canva's sign-in page opens in the browser, and `canva` says how it went |
| `canva import` | Takes over the old sync script's sign-in, when it is on this computer: kept in the Mac's Keychain, and its token file taken away so the old script can't refresh it |
| `canva presentation LINK` | The presentation, by its link or id; its pages are read |
| `canva pages`, `canva divider N` | The pages read, and which one is the divider (the pages above it go in the video) |
| `canva disconnect --yes` | Forgets the sign-in on this computer |
| `canva retry` | Canva Sync's Try Again: reads the sign-in kept on this computer again, when the computer wouldn't let SoftPresenter read it (it may ask first). Refused otherwise, and while something is on the screens and the display with the menu bar is one of them. At the computer only |

    $ echo "$CLIENT_ID $CLIENT_SECRET" | sp canva connect
    Canva's sign-in is open in the browser: agree there, then sp canva says how it went.
    $ sp canva presentation https://www.canva.com/design/DAF…/edit
    Reading the presentation's pages; sp canva pages lists them.
    $ sp canva divider 12
    Page 12 is the divider: pages 1 to 11 go in the video.
    $ sp canva sync --wait
    Canva Sync put Friday 6.02 AM - Announcements 11-20-26.mp4 in place.

A macro step, `canva sync` in `macro add` (Sync from Canva in the window), fetches one too: a
"Before service" macro run when SoftPresenter opens has a fresh video ready. Nothing runs while
the app is closed. A video playing when the new one comes takes it over at the end of its pass.

The client secret and the tokens are kept in the computer's store for secrets (the Keychain on a
Mac, Credential Manager on Windows, the keyring on Linux), never in a file, the log or a
reply. Canva's refresh tokens work once, so each new one is stored before anything else is
asked, and two copies of the app never refresh at once. A test copy keeps its sign-in in its own
folder, reads the old script's from `old-canva-sync` there, and never touches the owner's;
`SOFTPRESENTER_CANVA_API` points a test copy (only one: the owner's app ignores it) at a
stand-in for Canva on this computer (plain http to 127.0.0.1 and a port, nothing else), and with
it `SOFTPRESENTER_CANVA_BROWSER=fetch` has the app follow the stand-in's sign-in page itself
instead of opening the browser.

## TimelyChurch

[TimelyChurch](https://timelychurch.com) is a church-management app. Connected to it, SoftPresenter
turns the church's upcoming setlists and service plans into playlists, brings their songs into the
library (in a library named TimelyChurch) with their translations, keeps them up to date during
the week, and tells TimelyChurch which songs were shown in each service. TimelyChurch's address is
built in: a church needs only a pairing code, which an administrator makes in TimelyChurch under
Worship › Setlists › Devices (the Presentation apps card). A code works once, within 15 minutes.

| Command | Does |
|---|---|
| `timelychurch` | Whether TimelyChurch is connected, to which church, when it last checked, how many services are followed and how many songs shown are waiting to be sent, and the last problem (JSON: `status`, `connected`, `church`, `address`, `last_checked`, `checking`, `services`, `uses_waiting`, `uses_counted`, `trouble`) |
| `timelychurch connect` | Connects with a pairing code read from the standard input, never from an argument: pipe it in, or type it at the prompt, with or without its dash, in small letters or capitals (it is sent as `XXXX-XXXX`). The code is exchanged in the background; `timelychurch` then says how it went |
| `timelychurch check` | Asks TimelyChurch for changes now (it is asked every few minutes anyway); while paused, tries again |
| `timelychurch services` | The playlists made from TimelyChurch's services: date, name, songs, and whether each is as TimelyChurch has it, changed here, changed here with a newer version in TimelyChurch, or removed there |
| `timelychurch newer` | The songs and playlists you changed that have a newer version in TimelyChurch, and the songs TimelyChurch no longer has |
| `timelychurch use-newer SONG\|PLAYLIST` | Takes TimelyChurch's newer version of that song or playlist (Undo brings yours back) |
| `timelychurch keep-mine SONG` | Keeps your version; the same newer version isn't offered again |
| `timelychurch disconnect --yes` | Forgets the connection on this computer. The songs and playlists it made stay |

    $ echo "K7QM-2WXD" | sp timelychurch connect
    Connecting to TimelyChurch; sp timelychurch says how it went.
    $ sp timelychurch
    TimelyChurch: connected to Grace Fellowship, last checked 2026-12-06 09:41:12; 2 services followed; 0 song uses waiting to be sent.

The connection's token is kept in the computer's store for secrets (the Keychain on a Mac,
Credential Manager on Windows, the keyring on Linux), never in a file, the log or a reply, and is
sent only to TimelyChurch. Nothing is asked of TimelyChurch, or of the store, until a code is
given. A remote page can't use these commands. A test copy keeps its token in its own folder, and
`SOFTPRESENTER_TIMELYCHURCH_URL` points it (only a test copy: the owner's app ignores it) at a
stand-in in place of TimelyChurch's address, such as the one the tests run
(`http://127.0.0.1:4320/api/v1/worship`, pairing code `DEMO-2026`); a copy paired at one address
asks for a new code at another.

## A sound desk and a video switcher

For a studio: SoftPresenter can hold an Allen & Heath CQ's control connection and read a
Blackmagic ATEM, so that the mics follow the cameras, and so that a Stream Deck or Companion
paired with SoftPresenter (the Buttons role) mutes and unmutes through it. Both are off until
given an address, and both connect again when SoftPresenter starts.

**The desk takes one control connection.** While SoftPresenter holds it no other program can
(Companion's own CQ connection, Allen & Heath's MIDI Control): turn theirs off first. On
connecting, SoftPresenter reads every mute and level, which takes a few seconds, and sends
nothing until it has. Nothing may be sent at all until its kind is allowed (`mixer allow`).
A mute, level or pan sent is shown at once, then asked for again from the desk over the next
few seconds (the desk takes a moment); if it never agrees, `the mixer didn't take` goes in the
log, a mute not taken is said in the notices, and the desk's value is shown. `SOFTPRESENTER_TRACE_MIXER=1` logs every byte sent and read,
for a test on a real desk.

| Command | Does |
|---|---|
| `mixer`, `mixer status` | Who holds the desk's connection, and each strip's mute and level as last read (each level with the desk's own value for it). JSON: `connected`, `holder`, `status`, `automations`, `channels` (`n`, `name`, `muted`, `level_db`), and `strips` (with `linked`, a stereo-linked pair's second), `allow`, `follow` |
| `mixer connect [ADDRESS[:PORT]]` | Holds the desk's connection, now and at each start on this computer. The address is this computer's own: one typed at another computer with the library changes nothing here. An address on this network only, on the mixer's own port (51325) unless another is given; without one, the address and port kept |
| `mixer disconnect --yes` | Lets the connection go for another program, and stays off. The address is kept |
| `mixer mute STRIP…`, `mixer unmute STRIP…` | Mutes or unmutes one strip or several, together or not at all. A STRIP is an input's number (`1`) or `ch1`, `st1`, `usb`, `bt`, `fx1`, `main`, `out1`, `mg1`, `dca1`, or a name given with `mixer name`. The reply waits for the desk to say it has it, a little over a second at most: `Muted ch1.` (`data.confirmed` true), else `Sent the mute for ch1; the mixer hasn't confirmed it.` |
| `mixer toggle STRIP` | The other way round, for a mute that has been read; sent as an explicit mute or unmute, and answered as they are |
| `mixer level STRIP [main\|outN\|fxN] DB\|up\|down\|off` | A level, never above the ceiling (0 dB) |
| `mixer pan STRIP main\|outN left\|right\|centre\|-100..100` | A pan |
| `mixer softkey N [tap\|press\|release]`, `mixer scene N --yes` | A soft key; a scene recalled (it replaces the desk's gains and mutes, and can't be undone). Every mute and level is read again after either, twice, over some seven seconds. Until a mute is read a toggle of it is refused, and until a level is read the second time so is a step up or down; `mute`, `unmute` and an exact level are sent. The same goes for the first seconds of each connection, as a scene may have been recalled just before it |
| `mixer allow mutes\|levels\|pan\|softkeys\|scenes\|masters on\|off` | What may be sent to the desk at all. Each is off until turned on |
| `mixer ceiling [DB]` | The highest level ever sent to the desk, whoever asks: read, or set from -89 to 10. 0 dB unless set |
| `mixer automation on\|off` | Whether rules may mute and unmute by themselves. Kept for the next start on this computer. Off stops them at once |
| `mixer follow` | The follow rule's rows, and whether anything would be sent |
| `mixer follow INPUT unmute CHANNEL… [mute CHANNEL…]` | When the switcher's INPUT goes on program, unmute these channels and mute those. Replaces that input's row. Only a person sets it, at the computer: an assistant is refused, also with Full control, and so is a page |
| `mixer follow INPUT off`, `mixer follow clear` | Takes one camera's row away, or all of them |
| `mixer name STRIP [NAME]` | A strip's name, as buttons and pages show it (the desk's own names can't be read). It can't be a number, a strip's own word (`ch3`, `main`), `mute`, `unmute`, `open`, `close` or another strip's name |
| `mixer link`, `mixer link STRIP [off]` | The stereo-linked pairs, set to match the desk (it can't be asked): `mixer link 7` for ch7+8, `mixer link out1` for out1+2. The desk answers and takes steps only for a pair's first, so a step for ch8 is sent to ch7, and status shows the pair as `ch7+8`. An assistant can't link, or part, a pair that a `mixer follow` row names |
| `atem`, `atem status` | The switcher: its model and video standard, what is on program and preview, its keyers, streaming and recording, and its sound mixer |
| `atem connect ADDRESS` | Connects to it, now and at each start on this computer. It is only read unless a kind of action is allowed |
| `atem off`, `atem on` | Connects to nothing, with the address kept; connects again, now and at each start on this computer, to the address kept for it: one typed at another computer with the library changes nothing here |
| `atem disconnect` | Disconnects and forgets the address |
| `atem check` | Whether its video standard and its keyer suit SoftPresenter's fill and key, and whether the sound sent with the fill goes into the program (only On does: the fill is keyed, never on program, so AFV never opens) |
| `atem allow SWITCH…\|all`, `atem forbid SWITCH…\|all` | Which kinds of action may be sent to it. None, as it comes |
| `atem keyer [N] fill INPUT key INPUT [straight]` | Which of its inputs take SoftPresenter's fill and key, and which keyer (`atem check` reads it back) |
| `atem cut`, `atem auto` | Preview to program, at once or with the switcher's transition (switches `cut`, `auto`) |
| `atem program INPUT`, `atem preview INPUT` | An input on program or preview, by its number or its name (`program`, `preview`) |
| `atem dsk [N] on\|off\|auto` | A downstream keyer on or off air at once, or with its transition (`dsk-on-air`, `dsk-auto`) |
| `atem dsk [N] tie on\|off` | Whether the keyer goes on and off with the next transition (`dsk-tie`) |
| `atem dsk [N] fill\|key INPUT`, `atem dsk [N] premultiplied on\|off` | Where its fill or key comes from; whether its key is premultiplied (`dsk-sources`, `dsk-premultiplied`) |
| `atem usk [N] on\|off` | An upstream keyer on or off air (`usk`) |
| `atem macro run NAME\|NUMBER`, `atem macro stop` | Runs one of its macros, or stops the one running (`macro`) |
| `atem label INPUT NAME [short ABCD]` | An input's name on the switcher, and its four-letter short name (`label`) |
| `atem stream start\|stop`, `atem record start\|stop` | Starts or stops its stream or its recording (`stream`, `record`) |
| `atem audio` | Each input's sound as its mixer (classic or Fairlight) has it: off (muted), on or AFV, and the fader; an input split into mono shows its left and right. JSON: `mixer`, `inputs` (`input`, `name`, `channels` with `source`, `mix`, `offers`, `level` in hundredths of a dB), `fill_sound` |
| `atem audio INPUT on\|off\|afv` | Sets an input's sound in the switcher's mixer, every channel of it; the input by its number or name. Only with the `audio` switch on (`atem allow audio`). It changes nothing else of the input: not its gain, fader or balance. A microphone input can't be set to AFV. An assistant can't set AFV, which would open the input's sound when its camera goes on air |

An action is sent only while its switch (in brackets) is allowed with `atem allow`, and is
refused with the reason when the switcher isn't connected or hasn't the input, keyer or macro
named. `cut`, `auto`, `program`, `preview` and `usk` may end with `me N` for a mix effect other
than the first; a keyer's `N` is the first unless given. The reply says what was sent
(`Sent to the ATEM: …`), without waiting for the switcher.

All that is set of the mixer and the ATEM is kept for each computer: the address, whether it is
connected, whether the rules act, the names, the links, the camera rows, what is allowed, the highest
level and the keyer. So two rooms with one library each keep their own mixer and ATEM. Another
computer with the same library (a synced folder) starts from what was saved last at any of them, with
both off until somebody connects there, and the notices say so once. Check the address before you
connect: it may be another room's. What may be sent and the highest level are never taken from
another computer, so nothing is allowed until somebody there allows it. From the first change made on
that computer its settings are its own.

The follow rule, for two cameras and three mics:

    $ sp mixer follow 1 unmute 1 mute 2 3
    $ sp mixer follow 2 unmute 2 mute 1 3
    $ sp mixer allow mutes on
    $ sp mixer automation on

- It follows the camera on program (the mix effect's own source), not the switcher's tally,
  which also counts a keyer's fill and key.
- It acts on a change of camera. Turning it on, or starting SoftPresenter, sends nothing: the
  mics stay as they are until the next cut.
- It only ever mutes and unmutes channels: never a toggle, never Main LR, an output or a group,
  never a scene.
- A mute changed on the desk itself in the last ten seconds is left alone: the engineer wins,
  and a camera cut to meanwhile doesn't mute it afterwards either. One exception: when the desk had
  never answered for that channel, what it says may be a very late answer and no hand. A camera that
  mutes it then does so when the ten seconds are over, unless the channel was moved since or another
  camera is on program. A channel is never unmuted late. The log says each time why.
- A channel the desk has just said is open when asked again (after connecting, or after a scene) is
  muted up to half a second later than the rest of the row, in case somebody opened it on the desk
  at that very moment: then it stays open.
- An input with no row (full-screen graphics, a wide shot) changes nothing.
- A cut made while the desk's connection is being made, read or found again is made up for
  once it can be sent, with the camera on program then, if that is within 8 seconds of the cut.
  After that the mics stay as they were set by hand, until the next cut. Connecting to the desk
  sends nothing by itself: a cut made before `mixer connect` isn't made up for, nor is one made
  while the ATEM was disconnected.

From a page or a paired device only `mixer status`, `mixer mute` and `mixer unmute` can be
sent, and only for channels (never `main`, an output, a mute group or a DCA); the rest, and all
of `atem`, are done at the computer. An assistant with Full control may also toggle a channel and
set its level and pan, with the same limit: never `main`, an output, a mute group or a DCA, and
never a soft key or a scene, which may change them at the desk. Starting or stopping the ATEM's
stream, running one of its macros and stopping its recording ask the person in SoftPresenter's
window each time an assistant sends one.

Settings › Integrations has a card for each (ATEM, Allen & Heath CQ), and their pages send these same
commands: the address and the connection, what SoftPresenter may do, the level ceiling, and the
follow rule's rows. The ATEM's page sends nothing to the switcher but its connection and
`atem allow` / `atem forbid`.

## A Stream Deck

A Stream Deck plugged into the computer SoftPresenter runs on (Linux, for now) can be lit and read
by SoftPresenter itself. An account that isn't root needs
[the udev rule](../packaging/linux/udev/70-softpresenter-streamdeck.rules), which the Linux package
installs. On a SoftPresenter Room box it is used at once; on any other computer it is
left alone until someone switches it on, as another program may run it. Its keys are built from the show (Previous, Next, Clear, the props and
the macros) until one is set, and then they are the church's own. Settings › Integrations ›
Stream Deck shows the decks and their keys, and sends these same commands.

| Command | Does |
|---|---|
| `deck`, `deck list` | The decks plugged in, those left alone too, and every page's keys with what each does. JSON: `decks` (`model`, `serial`, `on`, and for a deck in use `keys`, `columns`, `rows`, `page`; `used_by`, when another program has it open), `off` (the serials left alone), `automatic`, `brightness`, `pages` |
| `deck page next\|previous\|NUMBER\|NAME` | Turns the decks' page |
| `deck set PAGE KEY LABEL… [--color #RRGGBB] [--on prop NAME\|item N] [--do COMMAND… [--then COMMAND…]] [--when-on COMMAND…]` | A key: its words, its colour, what lights it, and what a press does (and does while it is lit). The first key set makes the pages the church's own; a page one past the last is a new page |
| `deck set PAGE KEY LABEL… --picture FILE` | A key with a picture |
| `deck clear PAGE KEY`, `deck clear` | Empties a key; with nothing after it, the pages are built from the show again |
| `deck brightness PERCENT` | How bright the keys are, 0 to 100 |
| `deck off [SERIAL]`, `deck on [SERIAL]` | Leaves a deck alone, so another program (Companion, the deck's own) can have it, or uses it. One another program has open is taken once that program closes, and the reply names it (a program of another user of the computer can't be seen). Kept for the next start. The serial may be left out while one deck is plugged in |

A key's commands run as a paired device's do (the Buttons role, unless the deck's layout says
otherwise). One refused, or one that fails, is written in the app's log with its
[code](#codes-and-exit-codes), as its reply would carry it (`key 3 (refused_role): …`). From a
page with the password, `deck list`, `page`, `set`, `clear` and `brightness` can be sent; a
device paired to run the show sends `deck list` and `deck page` only. A key's
picture (a file on the computer) and `deck on` / `deck off` are done at the computer.

## Notices

The list under the status button (≡) after the find box: information, trouble and questions.

| Command | Does |
|---|---|
| `notices` | The entries, questions first, then newest first: each with its number, kind (`info`, `trouble`, `ask`), words, whether it is new, and a question's answers (`--json`: id, kind, text, time in seconds since 1970, seen, actions with id and label) |
| `notices answer N ANSWER` | Answers question N with one of its own answers (`outside:reload` reads the file again, `outside:keep` keeps SoftPresenter's version; `reports:off` turns anonymous reports off and `reports:keep` leaves them on, at the computer only; `drop:add` puts the songs of a drop held back into the playlist they were dropped on, `drop:library` leaves them in the library only; for the notice that the screens are drawn without a graphics card or chip, `slow-screens:settings` opens Settings › Screens and `slow-screens:not-again` keeps the notice away until other graphics draw; `copies:copy` copies the many pictures and videos added from a drive into the library, `copies:leave` leaves them on it; `agent:allow` and `agent:deny` answer an AI assistant's question about a command that waits on a yes in the window, at the computer only), as its button does; the reply is what the list then says. `keychain:try-again` is the Try Again on the entry saying macOS kept saved sign-ins from SoftPresenter (`notices` lists it as that entry's answer): each sign-in is read again, one at a time, and the computer may ask for each; at the computer only, and refused while something is on the screens and the display with the menu bar is one of them. `camera:settings` is Open Camera Settings on the notice that SoftPresenter may not use the camera; `camera:restart`, `camera:clear-restart` and `camera:cancel` are its other keys, when it shows them; at the computer only |
| `notices seen` | Marks every entry seen, as closing the list does (a question stays new until answered). From a remote page, entries about security (a new certificate key, wrong passwords or pairing codes coming again and again) stay unseen until the operator sees them in the app |
| `notices clear` | Clear All: the list empties but for questions. From a remote page, entries about security stay until the operator has seen them in the app |

## Anonymous reports

What Settings › About › Anonymous reports does ([PRIVACY.md](../PRIVACY.md)). A remote page and
an AI assistant can't use these: whether a computer sends reports is decided at the computer.

| Command | Does |
|---|---|
| `reports` | Whether anonymous reports are on, whether this copy may send them (a test copy never does), and how many have gone since the app started (`--json`: `on`, `starts_on` (how reports start where the computer is: false in the EU, the EEA and the UK), `told`, `may_send`, `anonymous_id`, `sent`, `saved` (false while the last change couldn't be kept on disk; it is tried again), `deleted` (false while what waited before an Off or a new id couldn't be deleted yet: nothing is sent until it is)) |
| `reports show` | The next regular report as it stands now, as JSON (See what's sent). A crash report, or one already waiting, isn't shown |
| `reports on`, `reports off` | Switches them. Off stops at once and deletes any report that was waiting |
| `reports reset-id` | A new random anonymous id; what waited under the old one is deleted |

## Undo, jobs and the menu bar

| Command | Does |
|---|---|
| `undo`, `redo` | Undoes or redoes the last change to a song or slide, or puts back what was last deleted that Undo brings back (items taken out of a playlist, a playlist, a library, an audio playlist, a timer, message, prop or macro; redo deletes it again), whatever the window shows, and says what it was ("Put the timer Countdown back."). A playlist, library, prop or stage layout put back isn't opened in the window, which stays on what it has open |
| `job N` | How a background job (a pack with videos, a large pack import, a Bible download) went, or "still going". The computer is told what any job said. A page signed in with the password, a paired device and an AI assistant are each told it only of a job started by the same kind of caller; of another, whether it is done, and well or not |
| `menu`, `menu ITEM` | Lists the commands (every one the window has a place for, though the Mac's menu bar holds only a few of them); chooses one by id (`ClearAll`, `NewSong`) or words ("Clear All"), as a click does. `EditView` and the editing commands work on the song open in the window, not on one `go` put on screen: open it first with `select SONG`, or `playlist go ITEM` for a song of the playlist |
| `front` | Asks the window to come to the front, restored first if it was minimised, as starting SoftPresenter again while it runs does: "The window is in front." once the system says it has the keyboard, else "Asked the window to come to the front." A quiet copy's window stays behind everything ("A quiet copy's window stays behind everything."); a copy that is closing refuses ("SoftPresenter is closing."). Closed to remote pages and AI assistants |

    $ sp undo
    Undid a change to River Song, slide 2.
    $ sp slide media "River Song" 1 Bars.mp4
    $ sp song export "River Song" --to river-video
    Writing river-video.sppack, with its videos (1 MB); the window says when it is done. (job 2; sp job 2 says how it went)
    $ sp job 2
    Saved river-video.sppack: 1 song, 1 video (1 MB).
    $ sp job 99
    There is no job 99.
    $ sp menu "Clear All"
    Chose ClearAll from the menu.

Any command that starts a job takes `--wait`, and then prints the job's result and exits with
its code. The app answers it once the job is done (`until job N`), so nothing is asked again
meanwhile. Menu items that open a window or a file chooser open it on the Mac, as a click does.

`sp menu Settings` opens Settings in the operator’s window. `sp menu ConfigureScreens` opens the
selected screen’s editor in Settings › Screens. The live preview and show controls stay available.
`sp menu WhatsNew` opens the What's new window over Settings › About, on every system.

## Updates

Check for Updates from the command line: the same check, and the same answer, as SoftPresenter ›
Check for Updates… on a Mac and the Updates row of Settings › About. A check is made only when
asked, one at a time: asking while one runs waits for that one. A build from the public source
asks GitHub for this repository's releases (pre-releases too, when this copy is one) and gives up after 10 seconds.
`update check` downloads and installs nothing itself; the Updates row's other keys are commands
too, each only while the row offers its key.
None of these can be sent from a remote page, a Stream Deck key or an AI assistant.

| Command | Does |
|---|---|
| `update`, `update status` | What the last check found and when, or "Not checked yet" (`--json`: `version` (this build's, as it shows it), `checking`, `checked` (seconds since 1970), `newer`, `page`, `on_screen`: what is on the screens now, by kind, as the updaters and NDI's installer go by it: `song`, `verse`, `captions`, `video`, `picture`, `announcement`, `prop`, `message`, `stage_message`, `web_page`; empty when nothing is; and `daily`) |
| `update check` | Checks now and waits for the answer: the newest, or the newer version and its download page; exits with 1 when the check couldn't be made. The answer goes in the notices too |
| `update install` | Asks for Update and Restart: the version ready goes in and SoftPresenter starts again in a moment, if the screens are still clear then and the download passes its checks; if not, nothing is changed. Refused, and nothing cleared, while anything is on the screens (the window's key asks then, Clear and Restart or Cancel; a command never does: "Something is on screen: SoftPresenter can't restart now. Clear the screens first, …"), and when no version is ready to put in now |
| `update agree [on\|off]` | Update When I Quit: yes to the version ready, so it goes in when SoftPresenter quits with the screens clear; `off` is Don't Update. Only while the row offers that key |
| `update cancel` | Cancel: the download under way stops, and what came down is deleted. Refused when nothing is downloading |
| `update daily on\|off` | Check once a day (Settings › About): SoftPresenter looks for a newer version by itself, never while anything is on the screens, or only when asked. Kept between runs; `update --json` says it as `daily`. A development build has no daily check, and refuses it |
| `update copies` | The copies of the songs, playlists, themes and settings made before updates, numbered, newest first, each with when and before what it was made and how many songs it has (`--json`: `copies`, each with `name`, `made`, `why` (`update`, `put-back`, `going-back`), `from`, `to`, `songs`, `files` and `bytes`; `before`: the version `update go-back` goes back to, or null) |
| `update put-back N --yes` | Puts copy N back: SoftPresenter closes, copies everything as it is now, puts the copy back and starts again. Without `--yes` it says what it would do, and does nothing. Refused while anything is on the screens |
| `update go-back --yes` | Goes back to the version before this one: fetches it if it isn't kept, checks it as an update is checked, copies the songs and settings, then starts again as that version. The songs and settings stay as they are. Without `--yes` it says what it would do. Refused while anything is on the screens; where SoftPresenter can't replace itself it answers with the system's command or the download page |

    $ sp update check
    SoftPresenter 0.9.0 is the newest.
    $ sp update check
    SoftPresenter 0.9.1 is out. https://github.com/esraell/SoftPresenter/releases/tag/v0.9.1
    $ sp update check
    Couldn’t check: GitHub took too long to answer.
    $ sp update check                    # on a network that checks secure connections
    Couldn’t check: this network checks secure connections and blocked it.
    $ sp update
    SoftPresenter 0.9.0 is the newest. Checked at 2:07

## Remote Control

Remote Control is a web page other devices on the church's network run the show from, served
by the app over HTTPS while switched on (Settings › Phone remote). These commands do from the
command line what its pane does. None of them can be sent from a remote page. The page's API is
in [remote-api.md](remote-api.md).

| Command | Does |
|---|---|
| `remote`, `remote status` | On or off; the address to open on another device (by the computer's name, and as figures; listening on this computer only, `https://127.0.0.1:PORT`, the figures it listens on, and no other: `--json` `address_by_ip` is `null`); where it listens, a line of its own (`--json` `listen`: `network` or `this-computer`); the key's SHA-256 fingerprint (the one the certificate keeps when it is made again); a pairing open, with the seconds its code has left and what a program that types it may do (never the code: `--json` `pairing`, `role` and `seconds_left`, or `null`); whether a password is set; each connected page on its own line under Pages connected, as `page N: NAME (ADDRESS), since HH:MM` in local time (`--json`: `id`, `device`, `name`, `ip`, `since`); and the devices remembered, a line each, `Device ID: NAME`, a paired program's name followed by `(runs the show)` or `(may edit)`, the room phone's by `(room phone)`, one that only reads by `(only reads)`, a main computer by `(main computer)` (`--json`: id, name, first and last seen, address, `role` (`control`, `buttons`, `read`, `room` or `main`) and `paired`: a page signed in with the password is `control` too, and the room phone isn't paired) |
| `remote password` | Sets the password, read from the standard input (unshown when typed at a terminal; never an argument, which would stay in the shell's history); at least 10 long. Every device remembered is forgotten and its pages close: each signs in again |
| `remote on`, `remote off` | Listens (on every network the computer is on, announced there so a program can list the computer in a copy started with `SOFTPRESENTER_REMOTE_ANNOUNCE=1`, the only one that announces for now ([remote-api.md](remote-api.md#finding-the-computer)), or on this computer only once `remote listen this-computer` has chosen that; a quiet test copy on this computer only whichever is chosen, announcing nothing), or stops: every page's connection closes, the announcement is taken back and the port is let go. Needs a password first, but not in a copy started with `--screens-only`. It stays on or off the next time the app opens. When off can't be saved, the reply is an error that says so: it is off all the same, and it is saved again by itself |
| `remote port N` | The port, 1024 up (4316 unless changed); with Remote Control on, it listens on the new one at once |
| `remote listen this-computer` | Listens on this computer only (127.0.0.1), for a remote that runs on it, such as a button panel's plugin: no other device can connect. A program or a browser here opens `https://127.0.0.1:PORT`, never `localhost` ([remote-api.md](remote-api.md#this-computer-only)). Kept: off and on, and the next time the app opens, it listens here still. With Remote Control on, it listens on the new address at once: every connection closes, a page's or a paired program's, and the reply says how many ("1 connection was closed.") |
| `remote listen network` | Listens on every network the computer is on again, as it comes; with Remote Control on, at once, as above |
| `remote forget ID\|all` | Forgets a device (its id from `remote`), or all, a program paired too: it must sign in, or pair, again, and its open pages close now. When that can't be saved, the reply is an error that says so: the device is refused all the same, and it is saved again by itself |
| `remote disconnect N` | Use the page number listed under Pages connected in `sp remote`. Closes that page's connection and removes it from the connected count before replying. Its device stays remembered (the page built in doesn't reconnect by itself after this) |
| `remote certificate new` | Make a New Certificate: a new certificate with a new key, so devices see a new fingerprint, and the browser's warning, again. With Remote Control on, it listens again with it. The reply gives the new fingerprint (`--json`: `fingerprint`) |
| `remote pair` | Opens a pairing: a one-time code of six figures, for two minutes, that a program (a button panel's module or plugin) types in to run the show without the password, and the key fingerprint it is to pin. Running the show only: no command the program may send makes, deletes, renames, moves, edits or sets anything kept, though a macro it runs does the steps the operator gave it ([remote-api.md](remote-api.md#programs-pairing-and-the-buttons-role)). The code works once, five wrong codes close the pairing, and a pairing opened before closes the one open. The code is in this reply only, never in the log (`--json`: `code`, `seconds_left`, `role`, `fingerprint`). Refused while Remote Control is off: "Switch Remote Control on first: sp remote on." |
| `remote pair --editing` | The same, for a program that may also edit, as a page signed in with the password may (`role` `control`); at a SoftPresenter Room box, less what a room phone may not send (settings, the screens' setup, deleting what is kept) |
| `remote pair --read` | The same, for a program that only reads: an overlay, a dashboard, a confidence screen (`role` `read`). It reads the state, the events and the pictures, over the WebSocket or plain HTTP with its token as `Authorization: Bearer`, and sends only the commands that read: `status`, the lists (the outputs among them, without where they send), `slides`, `slide … --json`, the values and `help`; anything else, and `expect`, is refused ("A device paired to read can't use …: it only reads."). Listed among the devices as `(only reads)` ([remote-api.md](remote-api.md#reading-the-show-from-a-program)) |
| `remote pair --main` | At a SoftPresenter Room box: opens the attach for a main computer, the same code with the **key check**, the first 16 figures of the key's fingerprint in four groups (`3FA2-0B1C-9D4E-77AA`), both typed at the main in `sp room attach` ([Rooms](#rooms)). A box has one main computer: a new attach replaces the one before and closes its link. The main computer is listed among the devices as `(main computer)` (`role` `main`) and is forgotten as any device is. Its token opens `/api/room` only: no page, no command (`--json` adds `check`) |
| `remote pair off` | Closes the pairing open: its code lets nobody in. Switching Remote Control off, a new port, a change of where it listens, a new certificate, a new password and Forget All close it too |
| `remote overlays` | Says where the overlay pages are: the address of their list on this computer while their listener is on, their address over Remote Control while that is on, how many pages read now, and whether a corner mark is chosen (`--json`: `local` with `on`, `port`, `address`, `streams`; `remote.address`; `logo`; `pages`). The overlay pages are transparent web pages for a streaming program's browser source ([remote-api.md](remote-api.md#overlay-pages)) |
| `remote overlays on` / `off` | Switches the overlay pages' own listener on or off: plain HTTP on 127.0.0.1 only, port 4317, for a streaming program on this computer. It needs no password and no Remote Control, serves only the overlay pages and what they draw, and is kept across restarts. Any program on this computer can read it |
| `remote overlays port N` | The listener's port, 1024 up; listened on at once while it is on. One in use changes nothing |
| `remote overlays pair` | Opens a pairing to read for a browser source on another computer, and says its code once (never logged) with the address to open there; the code is typed in the page the browser source shows. `remote overlays pair off` closes it. Refused while Remote Control is off |
| `remote overlays logo FILE` / `logo off` | Chooses the corner mark `/overlay/bug` shows: a PNG, a JPEG or a WebP of 2 MB at most, by its full path, copied into the app's own folder; or takes it away |
| `remote overlays custom` | Says where the folder of your own overlay pages is (`overlays` in the data folder) and lists the pages in it, each with its address while the listener is on (`--json`: `folder`, `pages` with `name` and `address`). A page is a folder with an `index.html`; it gets the same live data as the built-in pages, on this computer only ([remote-api.md](remote-api.md#make-your-own-overlay)) |
| `remote overlays custom example` | Writes a small example page as `overlays/example/index.html` to start from: it shows one live value and fades when it changes. Never over a file that is there |
| `remote room open` | Draws the room's code and says the address a phone opens to join the room with it, `https://ADDRESS:PORT/join/CODE` (the computer's address on the network as figures, the port it listens on, and a code of 8 letters and figures written `K7M2-Q9XW`, short enough to type and taken in any case, with or without the hyphen), for a QR code: the phone that opens it while nothing is on the audience screens becomes the **room phone**, which runs the presentation as a page signed in with the password does, but can't change settings (the screens' setup among them), delete what is kept on the box or quit the app ([remote-api.md](remote-api.md#what-room-may-send)). No password is typed on the phone. The code works once; a new one is drawn as a phone joins, and the phone before is forgotten (the last to scan runs the room). After 10 wrong codes a new one is drawn and joining waits 30 seconds. A copy that runs its screens only draws its code itself, and draws none while a phone holds the room (see `remote room status`). Opened again, it draws a new code in place of the one before. The code is in this reply only, never in the log (`--json`: `url`). Refused while Remote Control is off ("Switch Remote Control on first: sp remote on.") or listens on this computer only. Switching Remote Control off, listening on this computer only, a new password and Forget All close the code; a new certificate keeps it, and a new port keeps it with the address changed; quitting the app lets it go |
| `remote room`, `remote room status` | Whether a room code is drawn (never the code), and the room phone remembered: its id, its name, and whether it is connected or when it was last seen (`--json`: `open`, and `phone` with `id`, `name`, `connected`, `last_seen`, `ip`, or `null`). In a copy that runs its screens only, the first line says when the room phone holds the room: "Held by NAME (connected)." or "Held by NAME, away for N minutes." (`--json`: `held` with `connected`, and `away_seconds` when away). It holds the room while its page is connected and for 10 minutes after; while it does, the empty screens are black and no code is drawn. A room phone not seen for 12 hours is let in no more, and is forgotten |
| `remote room release` | Forgets the room phone now and closes its pages: it scans the room's code to join again (`--json`: `released`) |

While Remote Control is on, `remote status` reports where it actually listens. A quiet test copy
reports `this-computer` and offers only `https://127.0.0.1:PORT`. While off it reports the saved
listening option.

    $ echo "$PASSWORD" | sp remote password
    The password is set; every device signs in again with it.
    $ sp remote on
    Remote Control is on: open https://church-mac.local:4316
    By address: https://192.168.1.20:4316 (the browser may warn again if the address changes)
    Remote Control listens on every network this computer is on.
    Key fingerprint (SHA-256): 3F:A2:…:9C
    Pages connected: 0   Devices remembered: 0
    $ sp remote pair
    Pairing is open for 2 minutes: type 482913 into the program being paired. It runs the show only. Key fingerprint (SHA-256): 3F:A2:…:9C
    $ sp remote
    Remote Control is on: open https://church-mac.local:4316
    By address: https://192.168.1.20:4316 (the browser may warn again if the address changes)
    Remote Control listens on every network this computer is on.
    Key fingerprint (SHA-256): 3F:A2:…:9C
    Pages connected: 1   Devices remembered: 2
      page 7: Safari on an iPad (192.168.1.23), since 10:41
    Device x7Kq2Hb9aLmP: Safari on an iPad
    Device Hk3aB9xQzT4w: Companion on studio-pc (runs the show)
    $ sp remote pair off
    Pairing is closed.
    $ sp remote room open
    A phone joins the room by opening https://192.168.1.20:4316/join/K7M2-Q9XW while nothing is on the screens. The code works once; then a new one is drawn.
    $ sp remote room
    A room code is drawn: a phone may join while nothing is on the screens.
    Room phone Qm8rT2vXcN5a: Safari on an iPhone, connected.
    $ sp remote listen this-computer
    Remote Control listens on this computer only: a program here can connect; other devices can't. 1 connection was closed.
    Remote Control is on: open https://127.0.0.1:4316
    Key fingerprint (SHA-256): 3F:A2:…:9C
    Pages connected: 0   Devices remembered: 2
    Device x7Kq2Hb9aLmP: Safari on an iPad
    Device Hk3aB9xQzT4w: Companion on studio-pc (runs the show)

## Rooms

A main computer drives a SoftPresenter Room box's screens: attached once, it takes them over
whenever both are on, until it lets go (`room release`) or the room's admin disconnects it at the
box (`room main disconnect`). Slides only for now: the words, shapes and theme colours, messages, props
without pictures and the copyright line. Pictures, video, NDI, web pages, stage screens and
looks don't travel yet (the box's `status` lists them under `left_out`). None of these can be
sent from a remote page.

| Command | Does |
|---|---|
| `room`, `room list` | Each box attached: its name, its address, whether it is connected and, if not, why (`--json` `rooms`: `name`, `address`, `box_id`, `connected`, `stopped`, `epoch`, `sent_seq`, `state_hash` of the last state sent, and `box` with the `applied_seq`, `epoch` and `state_hash` the box last said it applied, the theme documents it lacked (`missing`), what it left out and the objects of kinds it doesn't know) |
| `room attach ADDRESS:PORT --code NNNNNN --check XXXX-XXXX-XXXX-XXXX` | Attaches a box with the code and key check `sp remote pair --main` gave at it (port 443 when left out, a Room box's). The key check is compared with the key the box shows before the code is sent, so a wrong check sends nothing ("The key check doesn't match …"). The box's address, name and whole key fingerprint are kept in `room/rooms.json` in the data folder, its token in the secure store; from then on this computer connects by itself whenever it runs, checks the key before writing anything, and sends what its screens show. The reply waits for the box's answer (`--json`: `address`, `box_id`, `fingerprint`) |
| `room release NAME` | Lets go of a box, by its name, address or id, while staying attached: its link closes, telling the box, which keeps the picture it has; the room's phone may then run it, as when this computer has gone. No link is made to it again, even when this computer starts again, until `room take` (kept as `let_go` in `room/rooms.json`). `room` lists it as let go (`--json`: `name`, `address`, `let_go`) |
| `room take NAME` | Takes control of a box let go of, or one whose link has stopped (`stopped` in `room --json`): its link is made again, and the box follows this computer's screens as soon as it connects (`--json`: `name`, `address`, `let_go`). Refused for a box this computer is in control of already, and for one it is still trying to reach, with why it isn't connected |
| `room detach NAME` | Lets a box go, by its name, address or id: if it is connected it is told to forget this computer, and its screens go back to its own show; if not, forget this computer at the box too (`--json`: `told_the_box`) |
| `room main` | At the box: the main computer paired with it, and whether it follows it (`--json`: `main`, `main_off`, `connected`). A remote page signed in with the password may send it; a room phone, and a program paired with the box (even with editing allowed), may not |
| `room main disconnect` | At the box, the room's admin: stops following the main computer, and the box's own show is back on its screens. The main stays paired: its link is closed and it is let in no more, saying "The room's admin disconnected this computer from the room" at the main (`room`, `--json` `admin_off`), until `room main connect`. Kept across restarts; a new main attached, or the main forgotten, ends it |
| `room main connect` | At the box, the room's admin: lets the box follow its main computer again, as soon as the main connects (it tries every 15 seconds) |

At the box, `status` gains `room` once a main computer has connected: `following`,
`connected`, `let_go`, `main_off`, `main`, `epoch`, `applied_seq`, `state_hash` and `words`.
While the main is connected it is in control: whatever the room phone sends but reading is
refused with "The main computer is in control of this room.", looks, themes, stage, identify and
the operator's notices (`notices seen|clear|answer`) among it, and so are the pictures and videos
it sends to the media bin. A program paired with the box counts as the room phone, even one paired
with editing allowed: it only watches while the main is in control, may prepare once the main has
gone, as a page signed in with the password may but for what stays with the room's admin (settings,
a screen's setup and a theme a screen has as its own, its versions among it, deleting what is kept), and never sends `room …` (the reply's `data` has `main_in_control: true`; the phone's Leave This Room then leaves
without clearing, and the main keeps the screens). The room's admin, `sp` at the box, an AI assistant set up there (`sp mcp`, within Settings › AI assistants' own rules) or a page signed in with the password, always acts:
a command that changes what the box's own show puts on the screens, or one that puts something
on them or takes it off (`go`, `next`, `clear`, `media show`, `message show`, `prop show`,
`announce`, `backdrop`, `audience`, `bible … --show`, `timer start|stop|reset`,
`video play|pause|restart|seek`, `theme main`, `version use|off`, even the same slide again), puts the box's
own show back on them, and the main's next change takes them again (its link dropping and coming
back, or its Let go then Take control, isn't a change, unless the box's own show was changed while
the main was gone). Preparing (a song made, a playlist added to, a timer or a theme made or changed) leaves
the main's picture there; `identify`, stage screens, a screen's setup and an admin's `test bars|grid|white` go on over it. When the main quits or lets go, the box keeps its last picture; the first command that
shows or clears something at the box (from the room phone, a page or `sp`) puts the box's own show
back. Opening a playlist or preparing leaves the main's picture; so do `stage
on|off`, `identify`, `test` and playing audio, which act beside it and are put back when the main
returns. A stage layout chosen meanwhile stays: the main sends none.
While the box shows the main's picture, nothing of its own show goes on by itself or is heard.
As the main's picture comes, the slide's Go to Next is cancelled (so its next slide's actions
don't run, nor once an admin brings the box's own show back, until a slide is put up again), the
media playlist stops going round, the video is paused, the announcements go, the box's own web
pages on the audience side close (its stage layouts' stay open), its own test pattern goes off, and the slide's
videos and the media layer's live source go quiet until the box's own show is back. Its screens
go by the main's audience switch, not its own, which is switched on again as the main's picture
comes, so one left off before the main came doesn't black out the room later. As the main
connects, the audio playing stops, `identify` goes off and the stage screens are switched on; an
admin may play sound, identify the screens or switch the stage screens off over the main's picture
as ever. No room code is drawn, and no phone joins, while the main is connected ("The main computer is in
control of this room."). Once it lets go or quits, the code is drawn at once, in a corner over its
last picture, and any phone may join; the picture stays until that phone shows something. When the
link is lost without a word (the network, or the computer gone), the code comes after 10 minutes,
so a hiccup doesn't put one on the screens. A phone remembered already, and the admin, don't wait:
their first command that shows or clears something takes the screens.

    $ sp remote pair --main           # at the box
    Attaching is open for 2 minutes: at the main computer, type the code 482913 and the key check 3FA2-0B1C-9D4E-77AA. It drives this room's screens, and nothing else.
    $ sp room attach 192.168.1.50:443 --code 482913 --check 3FA2-0B1C-9D4E-77AA
    Attached to the room at 192.168.1.50:443. It follows this computer's screens while both are on.
    $ sp room
    Fellowship Hall (192.168.1.50:443): connected.

## AirPlay

An iPhone, iPad or Mac can show its screen in an AirPlay box on a slide (its own Screen
Mirroring; unofficial: it isn't made or supported by Apple, and an Apple update may stop it
working). These commands do what Settings › AirPlay does. None of them can be sent from
a remote page, but for `mirror`, `mirror on` and `mirror off` at a Room box, from a page signed in
with the password. The question in the notices is answered at the computer, or at a Room box from
its pages and phones too.

| Command | Does |
|---|---|
| `mirror`, `mirror status` | On or off; the name devices see; who is showing a screen; who is waiting for an answer (`--json`: `on`, `name`, `ask`, `running`, `port`, `video_port`, `announced`, `connected`, `asking` (id and name), `picture` (width, height, codec), `sound` (its codec, once it comes), `heard` (whether it goes to the sound output now), `pictures` (how many have come), `problem`) |
| `mirror on`, `mirror off` | Starts receiving (announced on the network; a quiet test copy listens on this computer only and announces nothing), or stops. Off until switched on, here, in Settings or by adding AirPlay as a video input; it stays on or off the next time the app opens. A tile added from a page or a phone switches it on only while `mirror ask` is on, and never after it was switched off here or in Settings. Off leaves the media bin's tile where it is. The last tile deleted switches it off, unless an AirPlay box is left on a slide, theme, prop or stage layout. At a Room box these two commands are the only switch, for its admin alone (at the box, or on a page signed in with the password): a tile added or deleted there, by anybody, changes nothing, and the reply to one added says that AirPlay is off and who can switch it on |
| `mirror name NAME` | The name devices see |
| `mirror ask on\|off` | Whether each device is asked about before it is let in (on unless changed) |
| `mirror allow [ID]`, `mirror deny [ID]` | Answers a device that is waiting, as Allow and Don't Allow in the notices do (`notices answer N mirror:allow` does the same); the id is needed only when several wait |
| `mirror stop` | Ends the screen being shown now |

    $ sp mirror on
    Switched on: devices see "SoftPresenter — Front Mac" (port 7100). Nobody is connected.
    $ sp mirror allow
    Anna's iPhone may show its screen.

## AI assistants (MCP)

`sp mcp` (or `softpresenter mcp`) is a Model Context Protocol server, for Claude Code, Claude
Desktop and other AI assistants: the assistant starts it, and it passes the assistant's tool
calls to the running app as `sp` commands. It never starts SoftPresenter. Nothing works until
**Settings › AI assistants** lets assistants in (Prepare); changing the screens needs Prepare and
run the screens there and the person's yes each time. Full control, chosen in the window only,
also opens most other commands. [mcp.md](mcp.md) says how to connect each
assistant, what each tool does and what is refused.

With **Prepare**, the assistant's `get_status` can read the figures from `sp status`. Its
words and JSON (`ndi_outputs` and `ndi_inputs`) give each NDI output and each source being
received, with its size and frame rate. An output gives its current receivers and the last
report's pictures sent, repeated, late, skipped, not drawn or lost from the GPU. A source
coming in gives pictures received and dropped since connecting. Only the sender can count
the source's receivers. Counts still unknown are given as `null` in JSON.

With **Prepare and run the screens**, the assistant's `set_screen` asks about the changes to
one screen and goes ahead only on Yes. It can send `screen set SCREEN` with `name=TEXT`,
`rate=29.97|30|59.94|60|25|50` on an existing NDI output,
`mode=FORMAT` on an existing DeckLink output, or `output=off`. Use SoftPresenter's Screens
settings to switch it back on. Without Full control, adding and deleting screens, changing the
display or output kind, any other screen setting, and Settings stay at the computer. An NDI
output's name, Remote Control, keys, sign-ins and files stay there at every level.

These are answered by `sp` itself, in English, with the app open or not, as the card's buttons
are (only when typed; never by an assistant or a remote page):

| Command | Does |
|---|---|
| `sp mcp status [--json]` | Whether assistants are let in and whether they may change the screens (not whether Full control is chosen: `sp agents` says the level), and for each tile (Claude, ChatGPT, Gemini, Grok, then Cursor and VS Code) and each of its apps whether it is found here and has SoftPresenter (not added yet, added, added starting another program). With `--json`: `allowed`, `screens`, `program`, and `tiles`, each with `id`, `name`, `state` (`not_found`, `not_added`, `added`, `partly`, `other_command`, `trouble`), `said` and its `apps` (`id`, `name`, `found`, `place`, `state`, `command`, `said`) |
| `sp mcp connect WHICH [--replace]` | Adds SoftPresenter to every app of a tile found here, as its Add does: `claude` (Claude Desktop and Claude Code), `chatgpt` (Codex), `gemini` (Antigravity), `grok` (Grok Build), `cursor`, `vscode`; or one app alone: `desktop`, `code`, `codex`, `antigravity`, `grok-build`. An entry starting another program is left as it is (exit code 1) unless `--replace` |
| `sp mcp disconnect WHICH` | Takes SoftPresenter's own entries out of those apps again, and nothing else |
| `sp agents log [--last N] [--json]` | What AI assistants changed, and every request of theirs the app refused, from `agent-actions.jsonl` in the data folder: the last 20 lines unless `--last N` (1 to 10000), oldest first, each with the time, the assistant app and its session, the tool, the command's words, the outcome's code and the reply's first words. With `--json`: a list of the records as kept (`at`, `who`, `tool`, `cmd`, `params`, `code`, `asked`, `checked`, `summary`, `changed`). See [mcp.md](mcp.md#the-assistants-log) |

    $ sp mcp connect claude
    Added. Quit and reopen Claude Desktop and Claude Code to use it.
    Claude Desktop: Changed ~/Library/Application Support/Claude/claude_desktop_config.json; the file as it was is beside it, as claude_desktop_config.json.before-softpresenter.
    $ sp mcp connect code
    Claude Code has a “softpresenter” entry that starts another program (/Applications/Old/sp). sp mcp connect code --replace points it at this copy.
    $ sp agents log --last 2
    2026-12-20 09:41:07  Claude Code 3f9a1c22  create_playlist  playlist new Sunday  ok: Made the playlist Sunday.
    2026-12-20 09:42:30  Claude Code 3f9a1c22  run_command  remote password …  refused_assistant: Remote Control and its password are set at the computer, never by an AI assistant.

These are answered by the app, at the computer only (never by an assistant or a remote page,
at any level):

| Command | Does |
|---|---|
| `sp agents [status]` | The level chosen in Settings › AI assistants, whether Hold and Live lock are on, each assistant session now (its id, the name its hello gave, the time it has left), and the sessions whose changes the history keeps, with how many. With `--json`: `level`, `hold`, `live_lock`, `sessions` (`id`, `kind`, `name`, `left_s`) and `history` (`session`, `name`, `steps`) |
| `sp agents hold on\|off` | Hold: while on, an AI assistant changes nothing people see: every command that would, an edit to what is up among them, or that deletes something is refused with `held`, at every level ([mcp.md](mcp.md#what-changes-what-people-see) says which). Reading goes on, and so does editing what neither is up nor comes up by itself (a running slide loop's macros, the playlist it goes on in). Kept until turned off or the app quits |
| `sp agents live-lock on\|off` | Live lock: while on, every AI assistant's command that Hold refuses waits on the person's yes in the window (`needs_confirmation`, then Allow or Don't Allow in the notices; [mcp.md](mcp.md#what-cant-be-undone-a-yes-in-the-window)), at every level. Kept until turned off or the app quits; turned off, its questions end |
| `sp agents stop` | What Stop assistants does: full control ends for every assistant, the level goes back to the one chosen before it (for the next start too), and every session ends (each `sp mcp` says hello again for a new one) |
| `sp agents undo SESSION` | Takes back one assistant session's changes (by its id, or a start of it of 4 characters or more that names one alone), newest first, each as Undo would, until one whose thing someone else (a person, a page or another session) changed after it: that one and older ones stay. Only what Undo can take back is taken: changes to songs, deletions, objects. Settings, screen setup and new things aren't. Redo is emptied after it. `nothing_done` when nothing could be taken back; `editing_at_computer` while a song is open in the Edit view |

    $ sp agents undo 3f9a
    Undid 2 changes of session 3f9a1c22d0e4b517: the playlist Sunday deleted; a change to River, slide 2.

Or by hand:

    claude mcp add --scope user softpresenter -- ~/.local/bin/sp mcp

With `SOFTPRESENTER_DATA` and `SOFTPRESENTER_CONTROL_SOCKET` set, as for `sp`, it reaches that
test copy only.

## Song text

The format `song new`, `song text` and the app's Edit Words use:

    [Verse 1]
    Down by the river the morning is new
    Light on the water and grass in the dew
    --
    У реки утро снова встаёт
    Свет на воде и роса на траве

    [Chorus]
    Sing it again, let the valley reply

- A line in square brackets starts a group. Verse 1–6, Chorus 1–3, Bridge 1–3, Pre-chorus, Tag,
  Intro, Ending and Outro get jump keys (`sp groups` lists them).
- A blank line starts a new slide in the same group.
- A line with only `--` separates a slide's main language from its translation. Leave it out
  for one language.
- A group that comes back (a chorus after every verse) is written out again each time, or kept
  once and put in order with an [arrangement](#songs-and-other-presentations).

## Song files edited outside the app

Each song is a readable JSON file in `~/Documents/SoftPresenter/Songs/`, and a person, a script
or an agent may change one while the app runs:

- **The app never saves over a file that changed outside it.** A change made in the app to
  such a song is held, not written: the reply ends with "Not saved: … sp song reload SONG --now
  takes the file's version; sp song keep SONG saves this one." It exits 0, as the change was
  made; with `--json` the reply is ok, with the warning `not_saved` and `data.applied` true, so
  a script doesn't make the change again. The window asks, with
  Reload and Keep mine, in its notices and under the song's title bar.
- **A changed file is read again by itself** within a few seconds, once it has stayed the same
  for a second and reads properly, and at once when a command names the song or it is opened, unless
  the song is on screen, on the Announcements layer, in the editor, or holding changes not
  saved; then it waits for Reload or Keep mine. `songs` marks it "(changed outside
  SoftPresenter)". Themes follow the same rule. Song and theme files added to the library's folders
  come in by themselves too. To change a file safely from a script, write it under another name and
  rename it into place.
- `sp song reload` reads every changed song (and themes, when the theme editor is closed), and
  adds song files new in the folder; `sp song reload SONG --now` takes the file's version even
  for a song in use (a change in the app not saved yet is saved first; if the
  file changed outside, SoftPresenter's version goes in the Not saved folder and the reply says
  so); `sp song keep SONG` writes the app's version. While a slide of the song is open in the editor
  at the computer, a file without that slide, with other words on it, or without the box being typed
  in there isn't read: `--now` (and the answer Reload by a command) is refused
  (`editing_at_computer`), and nothing is changed.
- A broken file changes nothing: the log says why it can't be read, opening the song reports it,
  and `song keep` writes the app's version back. A song whose file is deleted stays in the library
  and its playlists while the app runs; `song keep` saves it again.
- **Nothing is lost on quitting:** a change still held is written to
  `~/Documents/SoftPresenter/Not saved/TITLE DATE TIME.sppres`.

      $ sp slide text "River Song" 2 "A change"
      River Song, slide 2: Main now says "A change".
      Not saved: River Song's file was changed outside SoftPresenter. sp song reload River Song --now takes the file's version; sp song keep River Song saves this one.
      $ sp song reload
      Waiting on Reload or Keep mine (in use, or with changes not saved): River Song. Their file is gone (Keep mine saves it again): Blessed Assurance.
      $ sp song keep "River Song"
      Saved SoftPresenter's version of River Song over its file.

## Song packs

A song pack (`.sppack`) carries chosen songs, or a playlist with its songs, to another computer
in one file: the songs, the themes they set for themselves, and the pictures and videos they
use, a picture or video set behind a slide's words included. It opens the same on every system
SoftPresenter runs on.

| Command | Does |
|---|---|
| `song export SONG… [--playlist NAME] --to FILE.sppack [--no-videos] [--without SONG…]` | Writes a pack (`.sppack` is added if missing), without the songs of the titles after `--without` (they leave its playlist too; a title it has no song of is refused), in the background as a job: `sp` waits for it, or with videos only when given `--wait` |
| `song import FILE.sppack [--check\|--skip\|--replace\|--keep-both\|--keep-different] [--without SONG…] [--library NAME\|none]` | Opens a pack. `--without` leaves out the songs of these titles, and takes them out of its playlist; a title it has no song of is refused, and it is for one pack at a time. `--check` brings in nothing: it says which songs are new, the same and different here, and what the pack needs that this computer lacks (fonts, Bibles, messages). A song already here (the same id) is skipped, and one that is different is named, unless `--replace` (written over; one in use waits for Reload; each one is copied first into "Backup before replacing" and the date, in the library's folder, which the reply names, while the window goes on and `sp` waits; one that can't be copied isn't replaced, and the reply names it and says why) `--keep-both` (a copy with a new id, of the same ones too; of a pack SoftPresenter closed before all of it was in, the same again brings only the copies still missing) or `--keep-different` (a copy only of those that are different, "Amazing Grace (from home)", as the window does unless another is chosen). `--check` and `--keep-different` are refused, with nothing imported, unless every file is a `.sppack` |

- Songs that use the main theme take on the receiving computer's main theme. A theme a song
  sets for itself comes along if the receiving computer doesn't have it; the receiving
  computer's own themes are never changed.
- A playlist comes in as a new playlist ("Sunday (2)" if the name is taken) unless the same one
  is already there. Its pictures and videos come into the media bin, a video with where it starts
  and ends and what it does at its end (one that is there already keeps its own, and the reply
  names it where they differ), and its media playlists with theirs, the time each is shown and
  which are switched off (a media playlist the receiving computer has already, the same one, is
  used as it is there; a placeholder comes as it is). With `--no-videos`, a video in the playlist
  is left out and its item shows as missing. Pictures go into `Images/`, videos into `Media/`; a
  file already there with the same contents is reused.
- Opened in the window, a pack is asked about first: `sp notices` has the question, and
  `sp notices answer N pack:bring-in` or `pack:cancel` answers it. `pack:look` opens its window
  with the list of its songs. The question comes before the pack's videos are read. The window
  opens by itself only when nothing has been on the screens for ten minutes and nothing else is
  open. Once it is in, the notice says so in a line, with `pack:go-to` (opens its playlist),
  `import:songs` (the window of what came in) and `import:undo`. All there is to say of it is in the
  reply, and in `sp songs find --report`, which has packs too.
- A pack is one step to undo: `sp undo`, `import:undo` or `sp songs find --undo` takes its songs,
  its playlist and its library out again, and puts back the songs it replaced as they were. A song
  that somebody changed since, put in another playlist, or has on the screens stays, and the report
  says which: `sp songs find --undo` again takes that one back once nothing holds it. After a
  restart the songs it replaced stay replaced; as they were they are in the
  "Backup before replacing" folder. Themes, pictures and videos stay.
- Before a pack is written, the disk is asked for room; it is read back before it takes the
  place of one there. That it reads back shows the file was written whole, not that a stick is
  sound: eject it before you take it out.
- A pack whose playlist holds a picture or video, a media playlist or a placeholder is written
  as pack version 2, which an older SoftPresenter refuses with "update SoftPresenter to open
  it"; any other pack is still version 1.
- A pack holds no file paths or user names. It is checked as it is opened: entries outside its
  folders, links, unknown references and oversized files are left out and named in the reply,
  and a pack from a newer SoftPresenter is refused.

      $ sp song export "Blessed Assurance" "River Song" --playlist Sunday --to sunday --wait
      Saved sunday.sppack: 3 songs, and the playlist Sunday.
      $ sp song import sunday.sppack          # here, where they are already
      Skipped, already here: “Blessed Assurance”, “River Song”, “Harbour Lights”. The playlist Sunday is here already.
      $ sp song import sunday.sppack --keep-both
      Imported 3 songs: “Blessed Assurance”, “River Song”, “Harbour Lights”. Added the playlist Sunday (2).

## Recipes

### A song from lyrics someone sent

1. Write the words as [song text](#song-text): a `[Group]` line for each part, two lines to a
   slide with a blank line between slides, and singing directions such as "x2" left out.
2. Check the title isn't taken (`sp search TITLE`), make the song, and look at it:

       $ sp song new "Blessed Assurance" blessed.txt
       Made the song Blessed Assurance.
       $ sp slides "Blessed Assurance"

3. Put it in Sunday's service: `sp playlist add "Blessed Assurance" to sunday`.

A file in another format (a lyric file, ChordPro, Word) goes straight in with
`sp song import FILE`.

### Fixing a slide, even while it is on screen

    $ sp search foretast                 # which song and slide
    $ sp slide "Blessed Assurance" 1     # its objects
    $ sp slide text "Blessed Assurance" 1 "Blessed assurance, Jesus is mine\nO what a foretaste of glory divine"
    $ sp undo                            # if it was wrong

### Text too big, or a line that wraps

    $ sp slide style "Blessed Assurance" all size=90
    $ sp slide style "Blessed Assurance" 1 reset

### Preparing Sunday

    $ sp playlist new Sunday 24 November
    $ sp playlist header Worship in sunday 24 november
    $ sp playlist add "Blessed Assurance" to sunday 24 november
    $ sp playlist add "River Song" to sunday 24 november
    $ sp playlist header Reading in sunday 24 november
    $ sp bible "John 3:16-18" --add to sunday 24 november
    $ sp timer new Sermon countdown 30:00
    $ sp message new Nursery "Parent of child 12, please come to the nursery"

### Running it

    $ sp playlist open sunday 24 november
    $ sp continuous on
    $ sp playlist go 2                   # the first song
    $ sp next                            # …on through the playlist
    $ sp group chorus                    # back to the chorus
    $ sp playlist go 5                   # the reading, on the Bible page
    $ sp bible "John 3:16-18" --show
    $ sp timer start Sermon
    $ sp clear

### Songs prepared at home

    home$   sp song export "Blessed Assurance" "River Song" --playlist "Sunday 24 November" --to sunday --wait
    church$ sp song import sunday.sppack

### Checking from a script

    $ sp status --json | jq -r '.data.live.song // "nothing"'
    $ sp status --json | jq '.data.live | {id, playlist, item}'     # which song exactly, and from where
    $ sp slides "River Song" --json | jq '.data[] | select(.on_screen) | .slide'
    $ sp go "River Song" 9 >/dev/null || echo "refused"

## Replies as JSON

With `--json`, every reply is one JSON object, with the same fields whatever the command:

```json
{ "ok": true, "code": null, "text": "On screen: River Song, slide 2 of 2 (Chorus).", "data": null, "warnings": [] }
```

`ok` is false when the command was refused or not done; `text` then says why and `code` says
what kind of refusal it is, in a word a script can match ([below](#codes-and-exit-codes)).
`warnings` lists what went through but needs attention, each `{code, text}`: `airplay_off` when an
AirPlay tile was made but AirPlay is still off, and `not_saved` when a
change was made in the app but isn't on the disk: its song's file changed outside the app, so it
isn't saved over it, or the settings of the mixer, the switcher, the live values' sources or the
outputs couldn't be saved (a full disk, say), so the change holds for now and SoftPresenter goes on
trying to save it, but the switcher's only with its next change
(the reply is ok, and `data.applied` is true: don't make the change again). A change from the
command line also gives `data.state`: `version`, the number of the last event said (the `seq` of
[Remote Control's events](remote-api.md)), which every change moves on, and `token`, as `status`
gives it. Live values set, cleared or stepped (`value set`, `value next`…) leave it out, as they
may come many times a second. What a change made, changed or removed of the songs, playlists,
themes, screens and stage layouts is named in `data.changed`, each with its revision
([revisions](#revisions-and-if-rev)): `[{"kind": "song", "id": "…", "title": "…", "rev": "…"}]`.

A word that is no command, with `--json`, is answered the same way: `unknown_command`, exit 2.

`data` holds the command's facts where it has any:

| Command | `data` |
|---|---|
| `status` | `token`, for [`--wait --since`](#waiting-for-a-change) (with `--wait`, also `changed`: the parts that changed since the token); `live` (null when nothing is on screen): `song`, `slide`, `slides`, `click` and `clicks` (how many of the slide's clicks are done, and how many it has: both 0 for a slide without any), `words`, `kind` (`song`, `passage`, `voxlive`, or `catalog` for a song of the song catalog shown from the find box and not in the library), the song's `id` and its `number` in `sp songs` (null for a passage or a catalog song), and the `playlist` and `item` number it was opened from (null when it wasn't); `next_slide` (the number of the slide after the one on screen in its song, null at its end; what Next will do is in the reply's words), `words_hidden` (the slide on screen without its words: `words hide`), `picked` (the slide picked for Enter, as `pick` gives it, null with none), `media`, `message`, `props`, `announcements`, `media_playlist`, `timers` (each `name`, `kind`, `shows`, `running`), `audio` (`track`, `paused`, `seconds`, `length`, `volume`, `through`, `shuffle`, `loop`, `waiting_for_sound_output`, and `waiting_for_a_fill`: that is so because only keys are on a Room box's displays), `playlist` (`name`, `item_last_opened` and its number `item`, `listed`), `audience_on`, `stage_on`, `display_kept_awake` (`kept`, and `how` in words), `continuous`, `identify`, `main_theme`, `selected_song` (null when no song is shown in the window); on a box with no window system also `sound_out`: `display` (the connector the sound follows, null with no screen on a display), `screen` (the screen on it), `card` (that display's own sound card, null when ALSA's default is used), `named_by` (what in the box's own settings names a card instead: `ALSA_CARD=…`, `/etc/asound.conf`…), `device` (the ALSA device opened, null while only keys are on displays) and `open` (`device`, `rate`, `channels`, null while nothing plays), with a "Sound:" line in the text |
| `playlists`, `media`, `themes`, `audio` | An array of names, in their numbered order |
| `messages` | An object for each, in their numbered order: `[{"name": "Parking", "text": "Car park full", "showing": false, "leaves_after": 30, "look": "band"}]` (`text` with tokens such as `{Timer: Sermon}` as written; `leaves_after` in seconds, null when it stays until cleared; `look` `band`, `box`, `lower_third`, or for a look saved before, `top_band` or `caption`) |
| `timers` | An object for each, in their numbered order: `name`, `kind`, `shows` (what it shows now), `running` |
| `props` | An object for each, in their numbered order: `name`, `on` (on the screens now), `clears_after` (seconds, null when it stays until cleared) |
| `macros` | An object for each, in their numbered order: `name`, `steps` (what it does, in words), `runs_when_opening` |
| `songs` | `[{"number": 2, "title": "River Song", "id": "829a…", "changed_outside": false}]`: the number is the place in the list, the id is the song's own and stays when the library moves or songs are added |
| `playlist [NAME]` | An object for each item: `item`, `uid` (the item's own id: kept when items are moved, when the playlist is saved and when the app opens again; `--aim` takes it in place of the number), `kind`, `title`, `missing`, `text`, and `id`, `number`, `media_type` or `bibles` by its kind ([above](#playlists-and-libraries)) |
| `libraries` | `[{"name": "Hymns", "songs": 3, "missing": 1}]` |
| `screens` | `[{"name": "Screen 1", "kind": "audience", "doing": "In a window", "shown": true, "on": true}]` (`kind`: `audience` or `stage`; `on`: the screen's own switch, false while switched off with `doing` "Switched off" or "Off · sending black"; `voxlive`: whether an audience screen shows VoxLive's captions, null for a stage screen, and "no VoxLive captions" on its line in the text when off; `sound_out`, on a box with no window system: the ALSA device the sound opens for the screen whose display it goes out of, `"none"` for a key, null for any other screen) |
| `ready [PLAYLIST]` | `playlist` (its name), `items`, `all_good` (every area was seen to be good: nothing found and nothing left unchecked), `all_checked` (nothing left unchecked), `areas` (`playlist`, `screens`, `sound`, `files`, `words`, `saving` and `notices`, each `good`, `wrong` or `not_checked`), `checked_at` (what is said is of that moment), `findings`: `[{"code": "file_missing", "level": "fix", "text": "…", "item": 3, "slide": 2}]` (`level`: `fix`, it will go wrong, or `look`, it may be meant so; `item` and `slide` where there are any, `slide` as the song is written, while `text` has the number on its tile; a `screen` finding also has `reason`, a code such as `display_disconnected`), `checked` and `not_checked`: `[{"code": "videos", "text": "…"}]`, and `took_ms`. The codes stay the same in every language |
| `displays` | `[{"name": "Built-in Retina Display", "width": 3024, "height": 1964, "main": true}]` |
| `stage layouts` | `[{"name": "Words Only", "screens": ["Band"]}]` |
| `stage objects LAYOUT` | `[{"object": 7, "name": "Screen: HDMI main", "shows": "what HDMI main shows", "item": null, "screen": {"chosen": "HDMI main", "shows": "HDMI main", "fell_back": false}, "frame": {"x": 1240, "y": 130, "w": 640, "h": 360}, "hidden": false, "locked": false}]`; `item` is the role of what an item shows (`clock`, `now`…), `screen` is null for anything but a screen picture, and `fell_back` is true when the screen it chose has gone and it shows the main one |
| `groups` | `[{"key": "C", "group": "Chorus", "names": ["chorus", "chorus 1"], "color": "#cc4eb4"}]` |
| `menu` | `[{"id": "ClearAll", "label": "Clear All"}]` |
| `slides [SONG]`, `slides item N` | `[{"slide": 1, "group": "Verse 1", "words": "…", "on_screen": false, "enabled": true, "label": null, "hot_key": null, "steps": 0, "id": "…", "thumb": "/thumb/…/usual/….jpg"}]` (`steps`: how many steps Next goes through on it; `thumb`: where a remote page gets the slide's picture, drawn in the item's theme version if it has one; null for a passage made only to be listed) |
| `slides … --full` | The same array, each slide also with what `slide SONG N` gives (`notes`, `transition`, `template`, `actions`, `advance`, `objects`), all but `song` |
| `slide SONG N`, `slide item N SLIDE` | `song`, `slide`, `group`, `enabled`, `label`, `notes`, `hot_key`, `transition`, `template`, `actions` (what it does when it goes on screen, in words, the macros it runs last), `macros` (their names), `advance`, and `objects`: each with `object` (its number), `name`, `role`, `kind`, `text`, `frame` (`x`, `y`, `w`, `h`, and `own`), `style` (the settings the slide sets itself) and `look` (every setting, the theme's filled in) |
| `song text SONG` | `{"song": "River Song", "text": "[Verse 1]\n…", "rev": "5c1e…"}` (`rev`: the song's revision) |
| `songs report` | `ccli_licence` and `songs`, with `title`, `ccli`, `authors` and `count` for each song |
| `song info SONG` | `id`, `title`, `artist`, `author`, `publisher`, `year`, `ccli`, `slides`, `theme`, `transition`, `loops`, `with_steps` (how many slides have something that comes or leaves at a click) and `at_once` (`song steps SONG at-once`) |
| `search WORDS [--limit N]` | `[{"song": "Blessed Assurance", "number": 1, "id": "e698…", "title": false, "slides": [1]}]` |
| `bible text REFERENCE` | `passage` (as a playlist keeps it), `bibles` (the translations' ids), and `slides`: `[{"slide": 1, "group": "John 3:16", "words": "…"}]`, and `mark` (what the words were read as, for `bible REFERENCE --show --expect MARK`) |
| `bibles` | `installed` (`name`, `short`, `language`, `shipped`), `your_languages` (their codes, in order: `["ru", "uk"]`) and `offered`, in the order listed: `name`, `short`, `language`, `yours` (true in one of the person's languages), `downloading` |
| `bible search WORDS` | `[{"verse": "John 3:16", "chapter": …, "words": "…", "bible": "KJV"}]` |
| `song import` | `imported`, `making` (presentations still being turned into slides; `jobs` has their job numbers, `run` as below, and `so_far` the `ok` and `text` of what was done at once), `opening` (song bundles still being read), `notes` (pictures or videos a bundle's song came without, and what a bundle left out), `pictures` and `videos` (how many a bundle brought into the media bin), `problems` (songs not imported, those already in the library among them) |
| `settings` | Every setting, as the app keeps it |
| `song import` with several files, song packs among them | `jobs`: the numbers of the packs still coming in, `so_far`: `ok` and `text` for what was done at once. `sp` waits for all of them and gives one reply, with the fields of the first (without `so_far`) and `done` |
| A command that starts a job | `job`: its number; `run`: a word the app makes each time it starts (job numbers start again from 1 with the app, so the two together name one job) |
| `job N` | `job`, `run` (as above: a different word means the job is another run's), and `done` (false while it goes on), which is left out when the app has no job N. An import whose slides are still being made as its songs are in has `jobs` and `so_far` too |

The other commands answer in `text` only.

### Codes and exit codes

One table gives each code its exit code, the HTTP status [Remote Control's API](remote-api.md)
answers with, and whether a program may simply ask again later (`retry_after_ms` says when, if
known). `sp help --json` gives it as `codes`. A refusal that names something that isn't there
has `data.param` (`not_found`); one that fits several things has `data.candidates`, each
`{name, kind, number}` and its `id` where it has one (a song's id, a playlist item's `uid`).

| Code | Exit | HTTP | Retry | What it means |
|---|---|---|---|---|
| `failed` | 1 | 500 | no | Tried and failed: a file that can't be read, anything not listed below |
| `usage` | 2 | 400 | no | The command's words don't parse (its text is the usage line) |
| `bad_request` | 2 | 400 | no | Not a request at all: not JSON, the wrong shape, too long |
| `unknown_command` | 2 | 404 | no | The first word is no command |
| `not_found` | 3 | 404 | no | No song, item, playlist… of that name (`data.param`) |
| `ambiguous` | 3 | 409 | no | A name that fits several things (`data.candidates`) |
| `refused_role` | 4 | 403 | no | The way in can't: a device paired to run the show, or to read |
| `refused_here` | 4 | 403 | no | Done at the computer only |
| `refused_assistant` | 4 | 403 | no | AI assistants are switched off for it, or it needs a yes the person didn't give |
| `held` | 4 | 403 | no | The person at the computer has held agents back |
| `signed_out` | 4 | 401 | no | Not signed in: the device was forgotten, its sign-in ran out, or a password or pairing code was wrong |
| `changed` | 5 | 409 | no | What it acts on changed since it was read (`data.moved`) |
| `editing_at_computer` | 5 | 409 | no | The Edit view is open at the computer on what it would change, or on a slide it would take away (`slide delete`, `song words`, `song text`, `song delete`, `catalog use-newer`, `timelychurch use-newer`) or give other words (`song words`, `song text`, `song reload SONG --now`), or on a box being typed in or an object picked there that it would take away (`object delete`, `prop set PROP picture=ITEM`); or the name or the words of what it would delete are being typed (`message delete`, `timer delete`, `macro delete`, `prop delete`), or a view asked for from a page, a button, a deck or an assistant would leave something unfinished (`view service`). The reply says to close it there, then try again |
| `nothing_done` | 5 | 409 | no | Taken, but there was nothing for it to act on (`sp menu Bold` with no slide open in the editor) |
| `needs_confirmation` | 5 | 428 | no | It needs a yes first (`data.ask`; for an AI assistant, `data.confirm`, answered in the window) |
| `not_running` | 6 | 503 | no | SoftPresenter isn't running, or isn't listening for commands |
| `not_ready` | 6 | 503 | yes | SoftPresenter is still starting |
| `busy` | 6 | 503 | yes | Too much is waiting already |
| `rate_limited` | 6 | 429 | yes | Too many requests from this device or program |
| `timeout` | 7 | 504 | yes | No answer in time; it may still be done (a repeat with the same `key` is safe) |

    $ sp go River --json | jq -c '{code, data}'      # two songs start with "River"
    {"code":"ambiguous","data":{"param":"song","candidates":[{"name":"River Alpha","kind":"song","number":1,"id":"…"},{"name":"River Beta","kind":"song","number":2,"id":"…"}]}}

## Not on the command line yet

These need the window for now; some can be reached with `sp menu`.

- Several objects at once (`object` changes one at a time), aligning them, and copying a look
  from one to another.
- A slide's other actions (clearing a layer, a message, a prop, stopping or resetting a
  timer, another song, the audience screens; `slide media` sets only the media, `slide timer`
  only a timer's Start, `slide macro` the macros it runs).
- Which boxes each Bible row's verse and reference go in (`bible rows` chooses the Bibles; a row
  keeps the boxes it has, and one added takes its place's where they are free).

## How it works, and who can use it

- When the app starts it listens on a socket file: on a Mac,
  `~/Library/Caches/SoftPresenter/control/ctl.sock` (outside the library, so `sp` needs no
  Documents permission and works over ssh); with `SOFTPRESENTER_DATA` set,
  `control/ctl.sock` in that folder; `SOFTPRESENTER_CONTROL_SOCKET` names another (keep it
  short: about 100 bytes at most). The folder can be entered, and the socket opened, only by
  the user the app runs as.
- On Windows the socket is the same kind of file, `SoftPresenter\control\ctl.sock` in the
  user's local app data folder (`%LOCALAPPDATA%`, which stays on that computer). The folder
  belongs to the user and has an access list that names only that user and takes nothing from
  the folder above: the app makes it that way, or makes a folder that was already there that
  way, then reads the owner and the list back at each start, and reads the socket file's own
  list once it is made. If any of them can't be set or read, or names anyone but that user, the
  system and the administrators, the app does not listen and its log says why. It does this
  with Windows' own security functions, in the app itself, on the folder held open so that it
  can't be swapped while the socket is made. A folder that is a link or a junction is refused,
  as a linked folder is on a Mac. A folder that was already there with entries for other people
  is not changed: the app says so and does not listen until the folder is deleted (it makes it
  again, for the user alone). The same goes for a socket file already there that others may
  open.
- Two things the app does not check, on any system. The folder above the socket's folder: a
  socket path pointed at a shared place with `SOFTPRESENTER_CONTROL_SOCKET` is only as safe as
  that place, where somebody else may be able to put a folder of their own in the way. And
  `sp` trusts the path it is given: it does not look at the folder before it sends.
- On Windows, a program the same user runs with fewer rights than usual (low integrity, as the
  sandboxed part of a browser is) is not kept out by anything the app sets. Windows keeps it
  out by itself: a test run on Windows shows such a program refused, beside one let into a
  socket marked for it.
- Nothing listens on the network for the socket: no other computer, and no web page in a
  browser, can reach it. A program running as the same user can, which is no more than that
  program could do by changing the app's files. [Remote Control](#remote-control), off unless
  switched on, is the one way in from the network: HTTPS only, behind a password, and the
  commands that reach the computer's files, the services' keys, the menu bar and Remote Control
  itself are refused there.
- A request is one line of JSON, `{"v": 2, "args": ["go", "River Song", "2"]}`, at most 64 KB
  (`sp` refuses a longer one before sending it); the reply is one line of JSON, the envelope
  [above](#replies-as-json) without the fields that are empty. `v` is the protocol's version:
  the app takes 1 to 4, and tells a command line speaking another so. A request from
  [`sp mcp`](#ai-assistants-mcp) also carries `"mcp": {"tool": …, "asked": …, "check": …}`, and the
  app checks it against Settings › AI assistants and its list of what an assistant
  may do before anything is done (version 2 brought that field, so an app from before refuses
  such a request rather than carrying it out unchecked).
- Version 3 adds two fields a program may send. `id`, a number or a word of at most 64
  characters, comes back in the reply as `id`. `key`, a word of at most 128 characters, makes a
  change safe to send again: the same key within ten minutes (the app keeps the last 256) is
  answered with the first one's reply and the warning `repeated`, and nothing is done again;
  while the first is still being carried out, it is answered `busy`; with other words it is
  refused `bad_request`. A refusal isn't kept, so the same key may try again; a read is never
  kept. `sp` itself sends version 2, version 3 for `--if-rev`, and version 4 for `--dry-run`.

      {"v": 3, "id": "r-17", "key": "add-river-0930", "args": ["playlist", "add", "River Song", "to", "Sunday"]}
- Version 3 also takes a command in the **structured form**, in place of `args`: `cmd`, the
  command's id as `sp help --json` gives it, with `params`, an object of its params by the key
  `sp help --json` gives each one. A name or words is a string (words may be a list of strings),
  a number a number, a choice one of its values, a flag by its word (`"--show": true`), and
  settings one object under `settings` (an object has no order: they are typed `shows` first,
  then by key). An option is typed only when it is given: `--yes` left out is asked for, as
  typed words without it are, and another option the command needs is missing. The app turns it
  into the command's words, which then go on exactly as typed words do: the same decision, the
  same handler, the same reply.

      {"v": 3, "id": 4, "cmd": "playlist.go", "params": {"item": 2, "slide": 3, "in": "Sunday"}}

  It is refused before anything is done: `unknown_command` for a `cmd` that is no command (with
  the ids that start the same); `usage`, naming the param in `data.param`, for a param missing,
  one the command hasn't, a value of the wrong kind, or params that make another command's words
  (that command named); `bad_request` for `params` that aren't an object, `args` and `cmd`
  together, or more than 64 words. A file or a secret only the computer's own user gives: from
  [`sp mcp`](#ai-assistants-mcp) it is refused `refused_assistant` before it is put in any words.
- Version 4 adds `"dry_run": true`, [`--dry-run`](#the-basics): the command is only checked. A
  dry run is never kept by its `key`. An app from before version 4 ignored the field and carried
  the command out, so it refuses a version 4 request, and this app refuses a dry run in an older
  version: `bad_request`, never carried out as if it didn't ask. A version 2 request carrying
  `cmd` or `params` is refused the same way. [`sp mcp`](#ai-assistants-mcp) sends an
  assistant's dry run as version 4 too.
- The app answers one command at a time, each within 15 seconds. A
  [`status --wait`](#waiting-for-a-change) is the exception: its connection is held on a thread
  of its own (at most 8 at once, for at most 30 seconds each) while the app carries on.
- A second copy of the app leaves the first one's socket alone and runs without one, unless it
  is given its own with `SOFTPRESENTER_CONTROL_SOCKET`.
- The socket is removed when the app quits. With the app not running, `sp` says so.
- Each command that changes something is logged in the app's log
  (`~/Library/Logs/SoftPresenter/SoftPresenter.log`, or the data folder's `SoftPresenter.log` for
  a copy run with `SOFTPRESENTER_DATA`); commands that only read are not ([the basics](#the-basics)
  lists them).

## Still to come

The whole app in a browser (the design work's page, on [Remote Control's API](remote-api.md)) and a
view-only password. Both will run the same commands as `sp`, as the remote page and
[the MCP server](mcp.md) do.
