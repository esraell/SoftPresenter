# SoftPresenter

**Free, open-source presentation software for churches: songs, the Bible and media on your screens, in two languages.**

Website: [softpresenter.com](https://softpresenter.com)

[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue)](LICENSE)
[![Checks](https://github.com/esraell/SoftPresenter/actions/workflows/ci.yml/badge.svg?branch=master)](https://github.com/esraell/SoftPresenter/actions/workflows/ci.yml)
![macOS, Windows and Linux](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey)

![The Service view: the Sunday Morning playlist open on Showers of Blessing, its slides in English with the Russian under each, the second verse on screen over a background picture, two timers and the media bin](docs/images/home.png)

> **Version 1.** Churches run their Sunday services with SoftPresenter on Mac and Windows; the Linux version is newer and has had less use. Bug reports and ideas are welcome in [Issues](https://github.com/esraell/SoftPresenter/issues).

## Why churches use it

- **Free.** No licence fee, no account, no subscription.
- **Two languages on every slide.** The main language and its translation, for churches that sing in Russian or Ukrainian and English side by side.
- **The Bible done right.** Type a reference in English, Russian, Ukrainian, German or Spanish, and the translations line up verse by verse, even where they number verses differently.
- **Light on the computer.** Built to run well on a modest laptop; the screens never wait for the operator's window.
- **Works with your stream.** NDI, Blackmagic DeckLink, stage screens, and a screen laid out as a lower third.
- **Brings your songs and slides with you.** SoftProjector, text, ChordPro, Word, and PowerPoint files as editable slides.

> **Coming from SoftProjector?** Its database (`spData.sqlite`), an exported songbook (`.sps`) or a downloaded one, zipped or not, comes straight across. Drop the file on the window to add its songs to the playlist or library you have open. Each song keeps its number, verses, choruses and an arrangement that repeats the chorus after every verse. Its Bibles (`.spb`) install the same way.

## What it looks like

<table>
  <tr>
    <td width="50%"><img src="docs/images/bible.png" alt="The Bible page: Psalm 23 in the King James Version with the Russian Synodal under each verse, numbered Psalm 22 there, verse 1 highlighted and on screen, beside the list of books, chapters and verses"></td>
    <td width="50%"><img src="docs/images/stage.png" alt="A stage screen: the words on screen in English and Russian, the next slide below them in smaller, yellow type, a sermon timer at the top left and the clock at the top right"></td>
  </tr>
  <tr>
    <td align="center">The Bible in two translations, lined up verse by verse even where the numbering differs</td>
    <td align="center">A stage screen, as the band sees it</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/lower-third.jpg" alt="A stream screen laid out as a lower third: two lines of English in white with the Russian under them in grey, low on a blurred picture of a room with soft lights that stands in for the camera"></td>
    <td width="50%"><img src="docs/images/powerpoint.png" alt="A PowerPoint file brought in as five slides, under a Message header in the Sunday Morning playlist, with its second slide on screen"></td>
  </tr>
  <tr>
    <td align="center">A livestream lower third, from a screen of its own (here over a stand-in for the camera picture)</td>
    <td align="center">Sermon slides from a PowerPoint file, brought in as slides you can edit</td>
  </tr>
</table>

**Works with:** NDI, Blackmagic DeckLink, AirPlay from an iPhone, iPad or Mac (unofficial, on a Mac and Linux), Canva Sync,
VoxLive captions, TimelyChurch, a Blackmagic ATEM switcher, an Allen & Heath CQ mixer and a Stream Deck XL
(on Linux), each optional.

## Who it's for

- **A Sunday service** of songs, readings, sermon slides, notices and pictures, run by one
  volunteer with the keyboard.
- **Congregations in two languages:** both languages on every song slide, and up to four Bible
  translations on one slide, lined up verse by verse.
- **Worship teams and livestreams:** stage screens with the words now, the next slide, the clock
  and a timer; any screen sent over NDI, with the sound of what plays, to streaming software or
  a video switcher, laid out its own way if needed (a lower third for the stream).
- **Lobbies:** loops of pictures and videos before and after the service.

## What it does

The full list, area by area, is in [docs/features.md](docs/features.md), and what changed lately in [CHANGELOG.md](CHANGELOG.md), which the app also shows
under Settings › About › What's new. In short:

- **Songs and slides.** Groups (Verse, Chorus, Bridge), arrangements, one-key jumps, playlists
  with headers (dragged into order, as are libraries), and a slide editor with text, shapes, pictures and video. Words can be styled
  inside one box (a bold reference, an italic line, one word in a colour), and you type them on
  the slide as the screens will show them. A slide can run a macro or start a timer when it goes
  on screen, and a timer's box shows the parts of the time you choose. SoftPresenter Sans,
  with Latin, Cyrillic and Greek, is built in, so slides look the same on every computer. A
  song's last slide can end with a mark (`*  *  *`), under each language when a translation
  shows, and part names follow the app's language. Typing a hymn number in the find box lists
  that song first. A song report lists the songs shown in a date range with their CCLI numbers,
  for the church's CCLI report. A playlist's Take to Another Computer… puts its songs, pictures and
  videos in one file, and Ready for the service? checks the open playlist, the screens and the sound.
- **Presentations.** A `.pptx` comes in as slides you can edit. PDFs and pictures
  come in as slides too. Import puts them into the playlist or library you have open.
- **Bible.** Four Bibles come with the app and seventy-seven more, in 29 languages, install from
  its Bibles window; up to four translations on one slide, and book names in English, Russian,
  Ukrainian, German and Spanish. A verse too long for one slide goes on over the next.
- **Media.** Pictures and videos behind the words or on their own, laid out in rows in the media
  bin, and an announcements layer that loops by itself, passing over the items you turn off and
  showing each picture for its own time. One whose file can't be reached stays in
  the bin, marked Missing, with Locate… to find it. Video the Mac plays goes to the screens
  without being copied. A web page
  (on the Mac, on Windows with WebView2 and on Linux with WebKitGTK), an NDI source or an AirPlay
  screen goes on a slide as a box that fills it, behind the words.
  Add Video Input, at the end of the media bin, shows every NDI source on the network with its
  live picture, and on the Mac and Windows the cameras and capture cards on this computer. One
  added goes behind the words like a video, an NDI source with its sound (a camera's sound isn't
  brought in yet), and while it is on
  screen the preview has a sound meter and its stats. Under the preview, a playing video has play/pause, its time left and Sound;
  CONTROLS opens the rest: what happens at its end, jumps, how loud videos play, and where it
  starts and ends.
- **Screens.** Any number of audience screens on displays, in windows, over NDI or out of a
  DeckLink card, each with its own look and theme; stage screens with layouts you design, which
  can show a song in both languages or only one.
  VoxLive captions can be left off any screen, such as the livestream. A backdrop picture can
  stand where the audience screens would be black, so Clear All comes back to it; keyed and
  stage screens never show it. A DeckLink output that isn't going out says why and what to do,
  and a notice says when NDI goes over Wi-Fi. For an LED wall, a screen can fill the
  wall's shape or use only a part of the display, with a test picture to check it; this hasn't been tried on a real wall yet
  ([how to](docs/help/led-walls.md)).
- **Remote Control.** Run the show from a phone, tablet or computer on the church's network: switched
  on in Settings, the app serves a page over HTTPS behind a password
  ([docs/remote-api.md](docs/remote-api.md)). A program, such as a button panel's, can pair with
  a one-time code from `sp remote pair` and then only runs the show. Add Media on the page sends
  pictures and videos from the phone into the media bin. The page's Bible key looks up a passage
  and shows it, and playlists can be arranged there too.
- **Streams and other programs.** Overlay pages with the words, the song's title and timers go
  into a streaming program's browser source. What is on screen can go to other programs over OSC,
  as text files or to a web address, and numbers from other programs can show on the screens;
  those two are set up from the command line for now ([docs/cli.md](docs/cli.md)).
- **Studio gear.** SoftPresenter can connect to a Blackmagic ATEM switcher, an Allen & Heath CQ
  sound desk and, on Linux, a Stream Deck XL. The switcher and the desk are only read until you
  allow more.
- **TimelyChurch.** A church on TimelyChurch's Growth or Pro plan connects in Settings ›
  Integrations › TimelyChurch with a pairing code an administrator makes there. The next four
  weeks of setlists and service plans come in as playlists, with their songs and translations,
  and follow the changes made in TimelyChurch; SoftPresenter tells TimelyChurch which songs were
  shown, for its song use report.
- **Quick Help.** The ? at the top right switches it on: then pointing at anything says what it
  does. Off, hover hints stay out of the way.
- **Languages.** SoftPresenter itself speaks English, Spanish, Russian, Ukrainian and German,
  and its What's new comes in each of them from 0.9.0-dev.30 on.
  Search finds a word with or without ё or its accents, and A–Z follows each alphabet.
- **Report a problem or ask for something.** Settings › About › Report or Request… tells the
  project what isn't working, an idea, or an app or device to connect, with no account and
  nothing about you. It can add the computer's details and a cleaned log, and See What's Sent
  shows all of it first.

## A service from start to finish

1. **Set up the screens.** The first start opens a short setup (your languages, your songs,
   your Bibles, the screens): on its Screens step, choose the display the
   congregation sees (the projector or TV) and a stage display if there is one. The Mac's main
   display, where you work, is never filled; on a Mac with one display, the screen opens in a
   window. Later, Settings › Screens (Option-Command-1) changes them and adds more, including
   screens sent over NDI. Identify Screens shows each screen's name on it.
2. **Bring in the songs.** New Presentation (Command-N) takes the words pasted in: a line in square
   brackets starts a group, a blank line starts a new slide, and a line with only `--`
   separates the main language from the translation. Songs you already have come in with the
   Import files button over the left column (File › Import… on a Mac) or by dropping their files
   on the window: text (see
   [the format](#song-text-files)), ChordPro, OpenLyrics, rich text, Word, lyric-service files, and whole
   libraries from SoftProjector and other presentation software, keeping each song's groups
   and arrangements (and, from other presentation software, the pictures and videos behind its
   words). A song written in two languages (English with Russian or Ukrainian) comes in with each
   slide's translation on the same slide. Settings › Song files › Find songs on this computer
   looks for the songbooks and song files already on the computer and brings in the ones you
   tick. It also imports songs from EasyWorship, tried so far only with files made for testing.
   Undo Import takes the songs out again, except those you have changed or are using. The steps are in
   [Bring songs in from another program](docs/help/songs-from-other-programs.md).
3. **Build the running order.** Make a playlist with the + beside PLAYLISTS (say "Sunday
   Morning"), drag songs into it in order (the find box keeps its search, so you can drag one
   after another), and add headers to group them. Sermon and notice
   slides that arrive as presentation or PDF files come in with the Import files button or by
   dropping them on the window. A `.pptx` becomes editable slides, and a PDF becomes a slide per page.
4. **Add the readings.** Control-B goes to the Bible page from anywhere. Type a reference such
   as `John 3:16-18` and the chapter fills as you type, or click a book, a chapter and a
   verse; nothing goes on screen until you click a verse or press Enter on the one picked. Pick
   a second translation for the next row, and add the passage to the playlist with one click.
5. **Add pictures and videos to the bin.** On a Mac (and a Linux Wayland desktop), drop them on
   the media strip; on Windows and Linux under X11, which don't say where a drop lands, pictures
   and videos dropped by themselves anywhere on the window go into the bin. For a
   loop before the service, group them in a media playlist and press Play in its view, or
   right-click a song, picture or video and choose Play on Announcements Layer.
6. **Choose what the stage sees.** In the Stage tab, give each stage screen a layout: Words and
   Next, Words Only, Words and Notes, Clock and Timer, or one you design.
7. **Check it.** In the Service view (Command-1), open the playlist and press Ready for the service?,
   under Add to Playlist. It lists what to fix and what it couldn't check
   ([how to](docs/help/ready-check.md)).
8. **Run it.** Click the playlist's first slide, or press Space. The right arrow and Space go
   forward, the left arrow goes back, and letters jump to a group (A for Verse 1, C for the
   chorus). Escape clears everything; the layer keys under the preview clear one layer at a time
   (on Windows and Linux, F2 to F6 do too). Timers, messages and macros sit in the tabs under
   Clear All.
9. **Afterwards.** There is nothing to save: every change is written as you make it, and the
   playlist is ready for next week.

## Get started

Downloads for the Mac, Windows and Linux are on the
[releases page](https://github.com/esraell/SoftPresenter/releases). Churches run their Sunday
services with the Mac and Windows versions; the Linux one is newer, with less use so far. The
Mac one runs on any Mac with macOS 11 (Big Sur) or later, Apple silicon or
Intel. On Linux, install the package, as below. To build SoftPresenter from source on a Mac, you
need:

- **The Xcode Command Line Tools:** `xcode-select --install`.
- **Rust through [rustup](https://rustup.rs).** `rust-toolchain.toml` pins the version
  (1.100.1), and rustup installs it by itself.

Then:

    git clone https://github.com/esraell/SoftPresenter
    cd SoftPresenter
    cargo run --release

For a proper `SoftPresenter.app`, named correctly in the menu bar and the Dock:

    scripts/macos-app.sh
    open target/release/SoftPresenter.app

That one is for your own Mac's processor only. One to give to others, which runs on Apple silicon
and Intel Macs alike, is built with `scripts/macos-app.sh --universal` (once, first:
`rustup target add x86_64-apple-darwin`, or `aarch64-apple-darwin` on an Intel Mac). It builds
everything twice, once for each, so it takes about twice as long.

The first build also downloads FFmpeg's source from ffmpeg.org (12 MB, checked against its
SHA-256) and builds the LGPL FFmpeg that plays MKV, WebM, AVI and other videos, for Apple silicon
and Intel both (`scripts/build-ffmpeg.sh`, a few minutes); later builds reuse it. dav1d, the AV1
decoder built into it, and the tools that build dav1d are downloaded and checked the same way. That
needs nasm and pkg-config (`brew install nasm pkgconf`) and Python 3.10 or later. Without them the
app still builds, without an FFmpeg of its own, and uses one installed on the computer.

For a Windows 10 or 11 (64-bit) package, built on a Mac with `brew install mingw-w64` and
`rustup target add x86_64-pc-windows-gnu`:

    scripts/windows-package.sh

It leaves `target/windows-package/SoftPresenter-Windows.zip`: `SoftPresenter.exe`, the LGPL
FFmpeg for Windows (`ffmpeg.exe`, `ffprobe.exe`), the sample backgrounds, the licences and a
READ ME. The FFmpeg is the project's own build, downloaded from its release and checked against
the SHA-256s the app expects (`SP_FFMPEG_LOCAL=1` builds it from source instead, but the app
then fetches its own the first time it starts). A package built this way isn't signed, so Windows asks the first
time ("More info", then "Run anyway"); `scripts/windows-sign.sh` signs the project's own builds.

**On a Mac,** download `SoftPresenter-<version>.dmg` from the releases page, open it and drag
SoftPresenter onto Applications.

**On Windows** (10 or 11, 64-bit), download `SoftPresenter-<version>-setup.exe` from the releases
page and run it. It installs for you alone, with no administrator password, and puts
SoftPresenter in the Start menu. If you would rather not install anything, unzip
`SoftPresenter-<version>-windows.zip` instead and start `SoftPresenter.exe` from its folder. Keep
that folder together: the program uses the files beside it, and updates go into it. Windows
asks once whether SoftPresenter may use the network (for NDI and the phone remote); answer Allow.
Only one SoftPresenter runs at a time on a library: starting it again while it runs brings the
open window to the front.

**On Linux** (64-bit Intel or AMD; Ubuntu 22.04 or later, Linux Mint 21 or later, Debian 12 or
later, and the systems made from them), download `softpresenter_<version>_amd64.deb` from the
releases page and install it with apt, which fetches the few libraries it needs:

    sudo apt install ./softpresenter_*_amd64.deb

SoftPresenter is then in the applications menu, and `sp` works in a terminal. Videos play
through the LGPL FFmpeg that comes in the package, whatever FFmpeg the computer has. To play a
screen out of a DeckLink card, also install Blackmagic Design's Desktop Video for Linux (below).
`sudo apt remove softpresenter` takes it away again; your songs, Bibles and settings, in
`~/.local/share/softpresenter`, stay. To build the package yourself, on Ubuntu 22.04 (the oldest
it is for) with the packages `.github/workflows/linux-package.yml` installs:

    scripts/linux-deb.sh

It leaves `target/linux-deb/softpresenter_<version>_amd64.deb`, with the program, the LGPL FFmpeg
for Linux (`scripts/build-ffmpeg.sh linux`), the sample backgrounds, the menu entry and icons,
and the licences in `/usr/share/doc/softpresenter`.

The first start opens a short setup, in five steps: the languages your church shows, bringing
songs in, which Bibles to show, the screens, and a last page that says what is set, what the
system will ask permission for and why (macOS, or Windows' firewall; nothing asks on Linux) and
how anonymous reports stand. Settings › Set Up SoftPresenter… opens it again.

Two things are optional:

- **NDI** (free, from [ndi.video](https://ndi.video)) to send a screen over NDI, or show a
  camera in a slide. Without it, NDI screens say NDI isn't installed and everything else
  works. Install NDI, in Settings › Integrations, downloads it from NDI's own server once you
  accept NDI's licence: into SoftPresenter's own folder on a Mac and Linux, with no password;
  through NDI's own installer on Windows. On macOS 11 and 12, where NDI 6 doesn't run,
  SoftPresenter fetches NDI 5.6.1 by itself the first time NDI is needed. An NDI already on the
  computer (NDI Tools) is used as it is; on a Mac, only one that carries NDI's own signature.
- **Desktop Video** 16.0 or later (free, from Blackmagic Design) to play a screen out of a
  DeckLink card, on a Mac or Linux. The Windows version has no DeckLink outputs yet. Without
  Desktop Video there are no DeckLink outputs to choose.
- **An app that opens presentation files**, only to bring a presentation in as pictures of its
  slides (a `.key` file needs the app that made it). A `.pptx` can come in as editable slides
  with none installed, and PDFs and pictures need none either.

Song text files can be opened from the command line, such as the sample:
`cargo run --release -- samples/sample-song.txt`. Other options: `--list-displays`,
`--output-display N`. Running from the source, the command line is `cargo run --release --
status` instead of `sp status`.

## Using it

Step by step, one task a page: **[How to…](docs/help/README.md)**

### Keys

| Key | Does |
|---|---|
| Right arrow, Space | next slide; with another playlist item opened, start that item; with a slide picked and nothing on screen, Space puts it on and the arrows move the pick |
| Left arrow | previous slide; with another playlist item opened, start that item |
| Up / Down arrow | open the playlist item above / below; in the Bible view, pick the verse before / after |
| Enter | put the picked slide on screen (the first verse or slide of what the find box or the reference field just opened, or the verse picked); otherwise the open item from its first slide |
| Home / End | first / last slide of the song |
| Escape (off a Mac, F1 too) | clear everything, audio and announcements included |
| F2 / F3 / F4 / F5 / F6 (off a Mac) | clear the slide / the media / the props / the audio / the message; a Mac's F keys are the system's, so there the layer keys under the preview do it |
| A, S, D, F… | jump to Verse 1, 2, 3, 4… |
| C, X, Z | jump to Chorus 1, 2, 3 |
| B, N, M | jump to Bridge 1, 2, 3 |
| P, T, I, E, O | Pre-chorus, Tag, Intro, Ending, Outro |
| Cmd+N | new presentation |
| / or Cmd+F | find a song (title or words) or a Bible passage or verse; after a drag from the results, the keys run the slides again and / (or a click in the box) searches again |
| Cmd+, | Settings |
| Option+Cmd+1 | Screens |
| Shift+Cmd+1 / Shift+Cmd+2 | audience / stage screens on or off |
| Cmd+1, Cmd+2 (or Cmd+B), Cmd+3 | Service, Bible (ready for a reference), Edit (Control+T opens the themes on a Mac) |
| Cmd+P | the playlists and libraries to choose from |
| Option+1 … Option+7, then 1 … 9 | open a tool tab and number what is in it, then start, show, run or play the one with that number |
| Shift+Cmd+M, then 1 … 9 | show that picture or video |
| Cmd+O | the menu of the slide on screen |
| ? | every key, as a list; the switch at its foot (or Help › Show Keys on Buttons on a Mac) writes each button's key beside it |

The letter for each group is shown on its first slide. On Windows and Linux, Ctrl takes the
place of Cmd, and Alt of Option.

Settings › Keys can change what each of these keys does, or switch to a layout like
SoftProjector's. Its Show a slide with row chooses whether one click or a double-click puts a
slide on screen: Like SoftProjector starts with a double-click, and one click still moves within
the item already on screen. On the Bible page a verse then always takes two clicks.

### Song text files

A song can be a plain UTF-8 text file:

    [Verse 1]
    Light rises over the quiet hills
    And the morning sings again
    --
    Свет встаёт над тихими холмами
    И утро снова поёт

    [Chorus]
    ...

- `[Name]` starts a group.
- A blank line starts a new slide.
- A line with only `--` separates the main language from its translation.

Songs made or edited in the app are saved as `.sppres` files (JSON), which also hold where each
box sits and how it looks.

### Where things are kept

Everything lives in `~/Documents/SoftPresenter/`: songs made in the app (`Songs/`), themes
(`Themes/`), pictures (`Images/`), downloaded Bibles (`Bibles/`), playlists, libraries,
screens and a few preferences, where you can see it and back it up. The log is in
`~/Library/Logs/SoftPresenter/`. (On Linux, all of it, the log included, is in
`~/.local/share/softpresenter/`; on Windows, in `%APPDATA%\SoftPresenter`.) Nothing of yours
leaves the computer: SoftPresenter sends only small anonymous reports of how it runs and what
goes wrong, which you can read and turn off in
Settings › About ([PRIVACY.md](PRIVACY.md)). Before every update SoftPresenter copies your songs,
playlists, themes, settings and screens, but not pictures, videos or Bibles. Settings › About puts
a copy back or returns to the last version ([how to](docs/help/safety-copies.md)). A library kept in
`~/Library/Application Support/SoftPresenter/`
by an earlier version is moved to Documents the first time the new one starts; the old folder is
kept beside it as "SoftPresenter (moved to Documents)".

## Where it's heading

SoftPresenter aims to be the presentation app a church never has to pay for and never outgrows:
complete enough for a large Sunday service, simple enough for a volunteer, light enough for an
old laptop, and open to scripts and AI. First on the list: bringing playlists and media across
from a church's existing software, and fixing a slide's words from the Service view. After that
come the whole app in a browser (Remote Control's API is in place; its fuller page is still
being designed) with a phone remote.

The full plan, about 170 features with their size and how much each matters on a Sunday, is in
[docs/roadmap.md](docs/roadmap.md). Nothing in it is promised by a date.

## For developers and AI agents

SoftPresenter is open to scripts and AI: most of what the operator does during a service, a
script or an AI agent can do too. `sp` (full name `softpresenter`) controls the running app from
the command line (`sp status`, `sp next`, `sp clear all`, and slides, media, messages, timers,
macros, the Bible and every command); the app puts it where a terminal finds it as it starts,
and Settings › Command line installs or removes it.
Remote Control sends the same commands from a page, and `sp mcp` is an MCP server through which
Claude and other AI assistants prepare services and, when the operator allows it, run the
screens, with a yes each time or with [full control](docs/help/ai-full-control.md).

- [docs/app-map.md](docs/app-map.md) maps every view, panel and window, what each part does, the
  command-line command that does the same, where the files are, and how to try the app safely.
- [docs/cli.md](docs/cli.md) is the command line's reference.
- [docs/mcp.md](docs/mcp.md) is how to connect an AI assistant, what it can do, and what is
  refused.
- [AGENTS.md](AGENTS.md) is for AI coding agents: running the app without disturbing anyone,
  the testing switches, and the rules.
- [CONTRIBUTING.md](CONTRIBUTING.md) covers sending a change and the commit standard.

The code is a Rust workspace:

    crates/sp-model    slides, groups, themes, the song text parser
    crates/sp-engine   what is live and the commands that change it (no windows)
    crates/sp-render   draws slides on the GPU: screens, thumbnails, preview
    crates/sp-bible    Bible files, references, search, verse numbering
    crates/sp-ndi      NDI output and input
    crates/sp-decklink DeckLink output (a small C++ bridge to Blackmagic's driver)
    crates/sp-video    videos (macOS's AVFoundation, then FFmpeg), system picture formats, and
                       web pages drawn off-screen (macOS's web view, WebView2 on Windows,
                       WebKitGTK on Linux)
    crates/sp-capture  cameras and capture cards (AVFoundation on the Mac, Media Foundation on
                       Windows)
    crates/sp-wayland  files dragged onto the window on a Linux Wayland desktop
    crates/sp-streamdeck  a Stream Deck plugged into the computer, through Linux's HID device files
    crates/sp-kms      screens on Linux with no desktop, through the display hardware
    crates/sp-winapi   the few Windows calls the app makes itself
    crates/sp-app      the app and its windows
    crates/sp-mirror   softpresenter-mirror, a separate program that receives an iPhone, iPad or
                       Mac screen (unofficial; docs/licences/screen-mirroring.md)
    third_party/vello  the vello renderer's main crate, changed to size its GPU memory from
                       what is drawn (outside the workspace; its PROVENANCE.md explains)
    third_party/fontique  the font finder Parley uses, changed to map only font files nothing
                       else can change and read the rest (outside the workspace; its
                       PROVENANCE.md explains)
    third_party/smithay-clipboard  the clipboard on Linux Wayland desktops, changed so that the
                       windows share one thread and one data device (the published crate
                       makes one of each for every window) and to take files dragged onto the
                       window (outside the workspace; its PROVENANCE.md explains)
    third_party/decklink-sdk  the DeckLink SDK's header files, unchanged (its PROVENANCE.md
                       lists them)

[AGENTS.md](AGENTS.md#rules) says where `unsafe` code is allowed. Before sending a change:

    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    SOFTPRESENTER_QUIET=1 cargo test --workspace

The picture tests in `sp-render` need a GPU and the macOS system font. The automatic checks run
the rest on a Mac, on Windows and on Linux (Ubuntu; `.github/workflows/linux.yml` lists the
packages a Linux build needs), with the lints on all three.

Files dragged onto the window on a Linux Wayland desktop, and copy and paste there, depend on
the changed copy of the clipboard crate in `third_party/smithay-clipboard`, which the automatic
checks can't try (they have no desktop). After an update of egui, winit or that copy, run on a
Linux computer with GNOME:

    cargo build -p sp-app
    scripts/wayland-drop-check.sh
    cargo test -p smithay-clipboard --lib

The script makes real drags and real copy and paste in a private headless GNOME Shell, with no
one at the desk and nothing of the desktop's own session used, and says which of its three
runs passed (about three minutes; the script's first lines say what it needs). The last line
runs the copy's own unit test, which `cargo test --workspace` leaves out (the copy is not a
workspace crate).

## Support SoftPresenter

SoftPresenter is free and open source, and it stays that way. It is built and tested in spare time,
on real church services. If it serves your church, you can help keep it going through
[GitHub Sponsors](https://github.com/sponsors/esraell), once a month or once.

What sponsorship pays for:

- **Code signing for Mac and Windows**, so both systems can name who made it when you install it.
- **The servers** that deliver updates and receive problem reports.
- **Test machines**: older Macs and Windows PCs, so it keeps working on the computers churches already have.

Not able to give? Telling another church about it, reporting a problem or translating helps just as much.

## Contributing, security and conduct

Questions go in [Discussions](https://github.com/esraell/SoftPresenter/discussions).
Bug reports, ideas and Bible requests go in [Issues](https://github.com/esraell/SoftPresenter/issues/new/choose);
changes are welcome as pull requests, as [CONTRIBUTING.md](CONTRIBUTING.md) describes. Report
security problems privately, as [SECURITY.md](SECURITY.md) says. What the app sends, and what it
never does, is in [PRIVACY.md](PRIVACY.md). Everyone taking part follows
the [Code of Conduct](CODE_OF_CONDUCT.md).

## Licence

SoftPresenter is free software under the GNU General Public License, version 3 or (at your
option) any later version ([`LICENSE`](LICENSE)), with an additional permission for the NDI and
DeckLink libraries that people install themselves
([`ADDITIONAL-PERMISSION.md`](ADDITIONAL-PERMISSION.md)). Anyone may use it, change it and pass
it on; a version passed on stays under the same licence. [`NOTICE.md`](NOTICE.md) lists the
parts that are not SoftPresenter's own.

The Bibles keep their own terms ([docs/licences/bibles.md](docs/licences/bibles.md)); FFmpeg (an
LGPL build inside the app) runs as a separate program and NDI's runtime is opened at run time, never linked
([docs/licences/ffmpeg.md](docs/licences/ffmpeg.md), [docs/licences/ndi.md](docs/licences/ndi.md)).
NDI® is a registered trademark of Vizrt NDI AB.

AirPlay (showing an iPhone, iPad or Mac screen) is unofficial: a separate program does it
([docs/licences/screen-mirroring.md](docs/licences/screen-mirroring.md)). AirPlay, iPhone, iPad,
Mac and Apple TV are trademarks of Apple Inc. SoftPresenter is not made, licensed or endorsed by
Apple.
