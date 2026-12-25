# Getting started

Installing SoftPresenter, the first start, and a service from start to finish. One task a page is in [How to…](help/README.md), every key in [Keys](keys.md).

## Install

The downloads are on the [releases page](https://github.com/esraell/SoftPresenter/releases/latest). The Mac version runs on macOS 11 (Big Sur) or later, Apple silicon or Intel.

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
`~/.local/share/softpresenter`, stay.

## The first start

The first start opens a short setup, in five steps: the languages your church shows, bringing
songs in, which Bibles to show, the screens, and a last page that says what is set, what the
system will ask permission for and why (macOS, or Windows' firewall; nothing asks on Linux) and
how anonymous reports stand. Settings › Set Up SoftPresenter… opens it again.

Three things are optional:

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
   [Bring songs in from another program](help/songs-from-other-programs.md).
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
   ([how to](help/ready-check.md)).
8. **Run it.** Click the playlist's first slide, or press Space. The right arrow and Space go
   forward, the left arrow goes back, and letters jump to a group (A for Verse 1, C for the
   chorus). Escape clears everything; the layer keys under the preview clear one layer at a time
   (on Windows and Linux, F2 to F6 do too). Timers, messages and macros sit in the tabs under
   Clear All.
9. **Afterwards.** There is nothing to save: every change is written as you make it, and the
   playlist is ready for next week.

## Song text files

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

## Where things are kept

Everything lives in `~/Documents/SoftPresenter/`: songs made in the app (`Songs/`), themes
(`Themes/`), pictures (`Images/`), downloaded Bibles (`Bibles/`), playlists, libraries,
screens and a few preferences, where you can see it and back it up. The log is in
`~/Library/Logs/SoftPresenter/`. (On Linux, all of it, the log included, is in
`~/.local/share/softpresenter/`; on Windows, in `%APPDATA%\SoftPresenter`.) Nothing of yours
leaves the computer: SoftPresenter sends only small anonymous reports of how it runs and what
goes wrong, which you can read and turn off in
Settings › About ([PRIVACY.md](../PRIVACY.md)). With every update SoftPresenter copies your songs,
playlists, themes, settings and screens, but not pictures, videos or Bibles. Settings › About puts
a copy back or returns to the last version ([how to](help/safety-copies.md)). A library kept in
`~/Library/Application Support/SoftPresenter/`
by an earlier version is moved to Documents the first time the new one starts; the old folder is
kept beside it as "SoftPresenter (moved to Documents)".
