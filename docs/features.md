# What SoftPresenter does today

Everything that works now, area by area. The [README](../README.md) gives the overview;
[roadmap.md](roadmap.md) lists what is planned; [app-map.md](app-map.md) shows where each part
of the app is and which command-line command does the same; [cli.md](cli.md) covers the command
line.

SoftPresenter is young: some of this is rough, and file formats may still change. When a
feature changes, this page changes in the same commit.

On a Mac it runs on macOS 11 (Big Sur) and later, on Apple silicon and on Intel: one app, built for
both (`scripts/macos-app.sh --universal`). A build the project shares is signed with its Developer
ID and notarized by Apple (`scripts/macos-sign-notarize.sh`), so macOS opens a downloaded copy
without a warning. It comes as a disk image: open it and drag SoftPresenter onto the Applications
shortcut beside it (the disk image is signed and notarized too). Started from anywhere else (the
disk image itself, the Downloads folder, a USB drive), SoftPresenter offers, over its window as it
starts, to move itself into the Applications folder: Move to Applications, Not Now (asked again
next time) or Don't Ask Again. Move copies it into `/Applications` when the account may add apps
there, otherwise into the account's own `~/Applications`, so nobody is asked for a password, but
only a copy whose signature macOS finds whole and SoftPresenter's own (its team's Developer ID,
notarized), checked before the download's mark comes off it. It replaces a SoftPresenter already
there (that one goes to the Trash; if it is open, perhaps for another account, it asks for it to be
quit first and never closes it itself). SoftPresenter then closes and opens again from there,
ejects the disk image it came from and puts a copy from Downloads in the Trash; the notices say
what was done. macOS asks once before SoftPresenter uses a camera, controls Keynote or PowerPoint
for an import, or uses the local network. On a Mac that ran an earlier build, macOS asks for each
of these once more after the first Developer ID build, and once for each sign-in SoftPresenter kept
in the Keychain.

One copy runs per library. Starting SoftPresenter again while it runs (a second click on its
icon, or several while an update installs) opens no second copy: the copy running comes to the
front, restored if it was minimised, and the new start ends, having opened no window, screen or
NDI source and touched nothing in the library. It holds even for starts made within a moment of
each other, and a copy that crashed or was ended from Task Manager holds nothing. A start made
while the copy running is closing waits for it to close, then opens. One whose copy running
doesn't answer within ten seconds ends, saying so in that copy's log (and on Windows in a
message: wait, or end it in Task Manager). That log says when its copy took hold of the data
folder and how long its log then took to open, when a quit began, and when the program ended,
so such a start can be placed beside them. Files named to
open on such a start aren't opened (`sp song import`, `sp media add` add them). Copies with data
folders of their own (`SOFTPRESENTER_DATA`) run side by side.

On Windows, a small dark window with SoftPresenter's mark and "SoftPresenter is starting…" shows
as soon as SoftPresenter is opened, and goes when its own window is up. It is drawn for the main
display's scale (100 to 250 %), takes no keyboard focus and lets other windows go over it. If
SoftPresenter can't start, only the message saying why shows. If the last start never finished, the
message about it shows first, and the small window once it is answered; if it is left open, the
start goes on after 30 seconds without the small window.

No list, page or menu in the app shows a scroll bar: everything scrolls by the trackpad, the
mouse wheel (with Shift for sideways) or the keys, and the whole width is the content's.

## Running a service
- **Ready for the service?** is a key under Add to Playlist (and in a playlist's menu, for that
  one). It checks everything the playlist needs and says **All good**, or lists what to fix, the
  worst first, each in one line with what to do and a key that goes there: **Go to It** in the
  window, **Sound Settings** and **Open Folder** for what is the computer's own, **Check Again** for
  what is put right in another room. All good is said only when everything it names was really seen
  to be good; with nothing wrong but something it couldn't tell, it says **Nothing wrong found** and
  what that is. It checks:
  - the screens: that one shows the slides to the congregation (a window on this computer isn't
    that, as when the projector is unplugged), displays connected, NDI and DeckLink going out, that
    somebody receives each NDI screen, the audience and stage screens on, nothing left on them, and
    the boxes in other rooms. A test picture on one screen is named with that screen. A screen
    switched off while another in the room shows is only named. The first audience screen in the list
    is the room's own: switched off it is always something to look at, and so is any display while
    only an NDI stream goes out. Screens drawn with no graphics card or chip, and so slowly, are
    something to look at, once for all of them. A screen that uses a part of its display is only named too, unless
    the part doesn't fit there;
  - the sound: that the computer has an output (named) that isn't muted or turned down, and
    SoftPresenter's own music and video levels. An output that never tells its level, as over HDMI,
    is named with the words to listen. On Windows it can't see whether SoftPresenter alone is turned
    down in the computer's own volume mixer;
  - the playlist: that every item is still in the library or the media bin, with its theme and its
    Bibles, and what its slides start: songs, props, messages, media;
  - the files: that each picture and sound file is there and can be read, those of the themes the slides
    and screens use too, what the media bin found of each video, the tracks of the audio playlist
    shown (their beginning is tried), and that those of the other audio playlists are there. One that
    is still being copied is neither good nor bad: it says to check again. So does a video saved again
    under its name, which is then looked at again; and the cameras and NDI sources, by what
    the app already hears from them, and AirPlay where the playlist shows it: that it is switched on
    and runs, and whether a device shows its screen. A camera the computer hasn't asked about yet is said now, with
    **Ask Now**, so the question doesn't come during the service;
  - the words: that they fit on every slide, in the look of each audience screen with a theme of its
    own and on the stage screens too, and that their fonts are on this computer. A long Bible passage
    is looked at in the slides it is split into; one that still doesn't fit has its key go to the
    theme, or to the Stage tab, as its words aren't to be shortened;
  - that it can save, room on the disk, and unread warnings.

  Next, Clear and the other keys that run the show work while its window is open, and so does the
  window beside it; Escape only closes it.

  What it can't tell (a video not looked at yet, whether a source that is there gives a picture, a
  web page, live captions, an NDI screen where NDI can't count who receives it, a drive that doesn't answer) is
  listed under Couldn't be checked. It changes nothing on the screens and plays nothing. It takes a
  few seconds at most, on a thread of its own, resting half the time while something is on the
  screens; Stop ends it. The window says when it checked, and once the screens, the sound or the
  playlist change it takes the answer back and asks to check again. `sp ready [PLAYLIST]` gives the
  same.
- **Notices** come in one place: the NOTICES key in the top bar, between the clock and the
  Audience key, which never changes size or moves anything. It is a named key with a lamp, and
  the lamp says what is waiting, the most pressing first: red, something went wrong; amber, a
  warning or a question to answer; blue, a newer version is out or one is ready to go in;
  white, something new to read; dark, nothing new. With red, amber or blue the key's face takes
  a faint tint and inner glow of that colour, and a number in that colour follows the name: how
  many need a look (trouble, warnings and questions together), or "?" for questions alone; blue
  and white have no number, and the number's room is always kept. A click opens the list under
  it: "Notices" with Clear All, then each entry with its mark in the same colours (a red dot for
  trouble, an amber one for a warning, a blue one for an update, a grey one for information, an
  amber "?" for a question), its whole text, its time and its buttons, questions first, then
  newest first. Closing it (the key, a click elsewhere, or Escape, which then clears nothing and
  closes nothing else) marks everything seen. Repeated wrong passwords for Remote Control raise
  a warning. An update entry comes from Check for Updates finding a newer version or a development
  build having one ready. A Remote Control page gets ordinary warnings as trouble and updates as
  information. Clear All keeps questions that wait for an answer. The list keeps the last 40
  other entries. Entries go in the log too. On a Mac, saved sign-ins are read silently in the
  background. If the Keychain needs permission or is locked, one amber notice names the
  sign-ins that couldn't be read. Try Again lets macOS ask for each in order. Once allowed, the
  signed app moves an older sign-in to its own Keychain entry when it can, so later starts can
  read it silently. While a Keychain question is open, other sign-in changes may need to be
  tried again. If the display with
  the menu bar is set up as an output and something is on screen, the notice asks you to clear
  the screens first. When a saved sign-in is read, including
  through its Settings card, its name leaves the notice. The notice goes when all are read. The show keys (← → Space Enter)
  still run the show while the list is open. `sp notices` lists it, `sp notices answer N ANSWER` answers a
  question as its button does, and `sp notices seen` and `sp notices clear` do what closing the
  list and Clear All do; a Remote Control page mirrors the button with the same commands.
- **The system's windows for choosing files** (Add in the media bin and the Audio tab, the
  Import and Export choices, Install from File…, a folder for a media playlist to follow) never
  stop the app while they are open: the window goes on drawing and taking clicks, `sp` and Remote
  Control are answered, and a picture or video dragged from that window onto the media bin comes in
  at once. On a Mac they open as a sheet on the window; on Windows and Linux as a window of their
  own (on Windows, clicking Add again while one is open brings it back in front, and when one closes
  the operator's window has the keyboard again, not a screen's). One is open at a time. What is
  chosen goes to the slide, theme (by the theme itself, wherever it is in the list) or media
  playlist it was asked for, if that is still open.
- **Resizing the window** redraws the operator's window at its new size as it is dragged, so the
  layout reflows live and nothing is stretched. If setting the window up for a new size ever
  holds the graphics card long enough to risk the audience screens' pictures, the rest of that
  drag falls back to taking the size on once it has stopped changing for a moment.
- **A refusal is a brief cue, not a notice.** When nothing happens and the operator should know
  why ("That is the last slide of the playlist.", "There is nothing to edit yet…"), a small
  dark chip says so for about 2.4 seconds under the place of
  action: under what was clicked, or under the preview's readout when it was a key. It never
  goes in the list (the log keeps it).
- Songs shown as a grid of slides, a words-only view or a table (number, group, words, notes),
  in three sizes (View › Size, in the row over the media: Small, Medium and Large). Click a slide, or use the [keys](keys.md), to put it on the
  audience screen. Set to A Double-Click (Settings › Keys' Show a slide with), a click on a slide
  of the song, passage or presentation on screen still puts it on, but a click on a slide of
  anything else only picks it for Enter, and a double-click (both clicks on that slide) puts it
  on; a double-click on the slide on screen does nothing more. (In the Bible view every verse takes
  two clicks: see [Page](#bible) below.) A click on a verse of a playlist's Bible
  passage not on screen looks it up and picks that verse (Enter puts that verse on), and a
  double-click puts it on. A click on a group an arrangement sings again picks it at that place
  in the order sung, where Enter puts it (and the outline is drawn); the arrangement's pills still
  go on with one click. A slide in the grid is its picture with a strip under it: its number, its
  group's lamp and name (heavier on the group's first slide), small tags for a hot key, a time
  after which it goes on, actions (the macros it runs counted with them), a transition of its own or being switched off, then a pencil
  (the editor) and ⋯ (its menu, as a right-click). The slide on screen has an orange ring and
  orange words; slides picked out have a blue ring. Click the slide again, or put it on with
  Enter, to show its latest edits. If it is already showing that version, there is no new
  transition. The lamp in a slide's strip is lit in its group's colour, with a faint ring and
  glow, on every slide alike; a slide in no group has a dark lamp. While the slide is on screen
  its lamp is the red lamp of a lit layer key, and it changes over the transition in use (at
  once with a cut, or with reduce motion). The views in lines keep a flat dot.
- A playlist's rows have a mark of their kind at the right, in dim lines (in full ink on the
  open row and on the row on screen): a screen with a play mark for a video, a screen with a
  sun and hills for a picture, two arrows going round for a media playlist, an open book for a
  Bible passage, and a dashed square with a plus for an empty place. A song has none. With
  Quick Help on, each mark says its kind.
- In the Service view, ↑ and ↓ open the song above or below in the song list (with Shift, picking
  out the songs on the way), or the item above or below in a playlist (passing over headers);
  ← → and Space go on moving the slides.
- Groups (Verse 1, Chorus, Bridge…) with a dot in the group's colour and one-key jumps. A
  part named in Spanish, Russian or Ukrainian ("Estrofa 2", «Куплет 2», «Приспів») has the key
  and colour of its English name.
- **Renaming in place** (a playlist, a library, a song's title, a header or placeholder, a
  theme, a template, a stage layout, a group, an object, a message, a prop, a macro, an audio
  playlist or track): the name stays as it was shown, in the same letters and colour on the
  same spot, and is typed into there; only a thin grey edge round it says so, and nothing
  beside it moves. A name longer than its room scrolls inside it (it opens at its end, where the
  cursor is), and one cut short with … or set on two lines shows whole on one line while it is
  typed. A box in Edit without a name of its own is listed by its first line of words and is
  renamed from its own name. Return or a click elsewhere keeps it; Escape puts the old name back.
- **Songs and themes changed outside the app** (in a text editor, by a script or an agent, by a
  synced folder) come in by themselves within some seconds, and so do song and theme files added to
  the library's folders; a song also comes in at once when it is opened or named in an `sp` command.
  The folders are looked at every two seconds on a thread of their own (`outside/look.rs`), less
  often with thousands of songs (up to ten seconds apart) or on a slow disk, and a file is taken
  once it has stayed the same for a second and reads properly; one that can't be read changes
  nothing. A song whose file is deleted stays in the library and in every playlist until
  SoftPresenter starts again: a few gone are asked about (Keep mine writes the file again), and when
  more go at once, or the whole folder does, a disk or synced folder is taken to be away and nothing
  is asked. A song file renamed is still the same song, also when a sync tool adds the new name
  before it deletes the old one: a new file of a song already here waits ten seconds before it comes
  in as a copy, with an id of its own. The app never saves over a song or theme file changed since
  it read it: it asks, with **Reload** (the file's version) or **Keep mine** (SoftPresenter's
  written over it), as a question in the notices (the NOTICES key's lamp turns amber, with "?"; the
  list never opens by itself), and for a song also in an amber-tinted strip under its title bar in
  the Service view: "This song was changed outside SoftPresenter. Read it again from its file, or
  keep SoftPresenter's version?". A song on screen, being edited, or holding changes not saved is
  never swapped unasked, nor is a theme drawing one of those; the question offers it instead.
  Answered in either place, it goes, and the answer is noted in the list. File › Reload Songs from
  Their Files (`sp song reload`) reads every changed song and theme again and adds song files put in
  the Songs folder (a copy of one already there gets an id of its own). `sp song reload SONG
  [--now]` and `sp song keep SONG` do the same for one song, and `sp songs` marks a song whose file
  changed. Quitting with a change that couldn't be saved keeps SoftPresenter's version in the
  library's "Not saved" folder, so neither version is lost.
- **A save that fails is tried again** (`writer::Retries`). When a file can't be written
  (another program holds it for a moment: a virus scanner, a sync tool, the search indexer),
  whether a song, a theme, a settings file, the playlists, the libraries, the media bin or the
  note of the theme in use, the notices say so once, and SoftPresenter tries again after a
  second, then twice as long each time up to a minute, until it is written, which the notices
  say too ("“Amazing Grace” is saved now.", "“timers.json” is saved now."); the log has each try.
  Each try is made from what the app has then, so a change made meanwhile goes too. Quitting
  tries each once more, and one that still fails is kept in the library's "Not saved" folder,
  a song or theme named by its title and the time, any other by its own name and the time
  (`timers 2026-11-28 10.15.02.json`), so the change isn't lost. With no room for that either (a
  full disk), quitting is stopped once and the notices say so; quit again within five minutes, the
  app goes without those changes. A log-out or the Dock's Quit isn't stopped. A song deleted, or read again
  from its file, is no longer tried.
  The outputs, the live values' sources, the mixer's settings and AirPlay's go the same way,
  each saved on a thread of its own (`gear::here::Saver`). What another computer with the library
  saved in the meantime is kept beside the file before a later try goes over it, except the
  mixer's: each computer has its own settings of its desk.
  On a Mac and Windows the screens close before SoftPresenter waits for these to be saved, however slow
  the library's folder is. A quit waits until they are, on a Mac the Dock's Quit and a log-out too. After
  ten seconds the log says which it still waits for, and a song, a theme or a list you changed is named
  too, also behind a long import that is still being written: fifty at most, your last changes first, and
  one line ("other changes") for those there is no room for. The import's songs are named one by one only
  once their saving stands still and there are few; otherwise as "songs from an import". With
  SoftPresenter's own Quit a notice names your changes too, once saving stands still, while the Dock's
  Quit and a log-out leave the window no moment to say anything. If the app is ended before they are
  saved, the next start names them.
  When Windows ends the session, or the system tells the app to stop (SIGTERM), it waits ten seconds for
  these four, all together, and the next start names what wasn't saved by then. The next start can name
  them only where this run's note could be written: on Windows and Linux it is in the library's folder,
  as the log is, so nothing is named if that folder is the one that doesn't answer.
- **A settings file that can't be read is kept** (`whole_file.rs`). If the screens, the settings
  (`preferences.json`, with the transition), the playlists, the libraries, the media bin and
  media playlists, the audio playlists, the macros, the timers, the messages, the props, the
  stage layouts, or the Bible page's settings or history are found damaged as the app starts
  (cut short or filled with zeros by a power cut, not text, or made by a newer SoftPresenter),
  the file is kept beside itself as `<name> (could not be read).json` (then `<name> (could not
  be read 2).json` and so on, never over a copy kept before), the app starts with the usual
  ones, and the notices say so once, in trouble's amber, with where the copy is ("SoftPresenter
  couldn't read its screen settings, so it started with new ones. The old file is kept as …");
  the log says why. A file that isn't there yet is the usual settings, and nothing is said. One
  whose bytes the app can't have (another program has it open, a disk that fails for a moment) stays
  where it is, as nothing says that it is damaged; it, and a damaged one that can't be kept aside
  (every name for a copy is taken), is told, and **never saved over until the app
  starts again**, even once the app could write there: what is in it may be the church's real
  settings. So is one the app isn't allowed to open (macOS kept it out of Documents), which only
  the log names at the start, as what keeps the app out is said once; the first change that
  can't be saved then says so, once ("Could not save the screens: the file couldn't be read when
  SoftPresenter started, …"). One over 512 MB is told with what helps: to rename it in the same folder,
  keeping `.json`, then start again (there the daily tidy still sees it, and leaves the pictures it
  may name). A start turned away because another copy has the library, and a
  list of the displays (`--list-displays`), only look at the settings, and leave a damaged file to
  the copy that opens the window. A copy kept aside never stops the library's daily tidy: what it
  names still counts.
- **A settings file changed elsewhere is kept** (`whole_file.rs`). When another computer with the
  library in a synced or shared folder, a person or a script saves the playlists, the libraries,
  the media bin or a settings file (the live values' sources and the outputs too) while the app
  runs, the app's next save of that file first keeps the other version beside it, as
  `services (changed elsewhere 2026-12-23 23.20.05).json`: the newest five of each file, the
  others for 30 days, 50 at most. One that can't be copied gets that name itself. The
  notices say so once a run for each file, with where it is (one found as the app quits, at the
  next start, from `not-told.json` beside the log, or on Windows in the local app data folder);
  the log has each. The app goes on with its own version: nothing is asked or put together, and nothing stops the save. A file a
  sync program only touched, or copied again as it was, says nothing. The sound desk's and the
  switcher's settings are each computer's own already.
- **Going back a version keeps a copy of the settings** (`went_back.rs`). A development build or
  a pre-release notes its version in the library (`.last-used-by`). When an older one starts on
  a library a newer one used last, it first copies the settings files, as they are, into
  `Settings from SoftPresenter <newer>` in the library (then `… 2` the next time), because it
  leaves out the settings it doesn't know when it saves, and the notices say so once, as a
  warning (trouble if they couldn't be copied). Then it opens as usual; nothing is put back by
  itself. Songs, themes and Remote Control's settings aren't copied. Only versions from this one
  on do this, and a build from the source, which has no version of its own, never does.
- **A safety copy before every update** (`safety_copy.rs`). Before a newer version goes in, the
  songs, playlists, themes, settings and the screens' setup are copied into a dated folder in the
  library's `Safety copies`, on a thread of its own, once every change is saved. Pictures, videos
  and Bibles aren't copied, only what refers to them; the library's daily tidy keeps the pictures
  and videos a copy refers to. The last three made before updates are kept, an older one deleted
  only once the new one is whole, and never the one made before a version that has used the
  library since because the same update is made again. Of the copies made before one is put back
  or a version gone back to, the last five are kept; never deleted is one that a putting back or a
  going back under way still needs, nor the newest whole copy that has songs. Settings › About says
  how much room they take. A copy needs the free space its files take and 50 MB more.
  - **Putting a copy back never allows anything again.** Only the songs, themes, playlists,
    libraries, lists (media, audio, messages, timers, macros, props, live values), stage layouts,
    screens, the Bible page and the small choices go back. What phones, paired programs, AI
    assistants, rooms, Stream Decks and AirPlay may do, the sound desk's and the video switcher's
    connections and automations, outputs to other programs, the sources of live values, Canva
    Sync and TimelyChurch's connection stay as they are now, and so does the daily check for
    newer versions when it is off. What was removed since stays removed; the question before, and
    the notice after, say that it must be connected and allowed again. A settings file a later
    version adds stays too, until it is named among those that go back.
  - It is made by Update and Restart, by Update When I Quit as the app quits, and at the first
    start of a version that came another way (the system's updates, an installer, by hand).
    Never while anything is on the screens; what goes on them meanwhile stops it, and nothing
    restarts.
  - **When it can't be made** (a full disk, no rights to write, more than two minutes; half a minute
    at a quit or a first start, which wait for it) the
    Updates row says why and that nothing was changed, with Try Again and, under it, Update
    Anyway. An update that was to go in at quit waits: the app quits all the same, the yes
    to it stays, also one from an earlier run, and the next start says so. At a first
    start it is only said: the new version is in already. A first start that copies for more than a
    moment says so on the screen: on Windows in its starting window, on a Mac and Linux in a message
    of the system's own (on Linux where zenity is installed).
  - A copy stopped half-way is never offered: it gets its name only once it is whole and read
    back, and it is checked again before anything is put back from it.
  - **Settings › About › Safety copies, See the Copies…** lists them, each with Put Back…, which
    says what goes back and what stays before it does anything. SoftPresenter closes, copies
    everything as it is now, puts the copy back and opens again; that copy of the work done since
    is in the list. A damaged copy isn't listed. Everything is
    written and flushed before the first file is replaced, so a full disk changes nothing; a file
    changed meanwhile by another computer is left as it is. If anything fails, or the power goes,
    the library is put back as it was, or the work is finished at the next start. TimelyChurch's
    lists go back only for the church connected now.
  - **Settings › About › Go back to the last version, Go Back…** says which version, what stays
    and what doesn't, then puts the version before in (no older than 1.0.1). The songs and
    settings stay as they are; what the earlier version doesn't know comes back when it is
    updated again, from the copy made before going back: only the fields a newer version added
    (`ADDED` in `safety_copy.rs`), so what was cleared meanwhile stays cleared, and a screen sent
    to another display meanwhile gets neither its part nor its format back. A switch puts them
    back as they were before the update too. The program is the one kept from the last update (the running version
    and the one before it are kept, where the disk has 1 GB free), or else its release's,
    downloaded; either way with every check an update goes through. The version gone back from is
    offered again, saying so, and goes in only when asked. The Linux package shows the command
    for the system instead, and a copy that can't replace itself the version's download page.
  - `sp update copies`, `sp update put-back N --yes` and `sp update go-back --yes` do the same at
    the computer; refused while anything is on the screens, and closed to remote pages, Stream
    Deck keys and AI assistants.
- **Saved whole, never on the window's thread.** Every song, theme and settings file (and the
  note of the theme in use) is written under another name beside it, flushed to the disk, then renamed into place (on Windows by a rename
  written through to the disk), and its folder flushed after (on a Mac and Linux), so a power
  cut leaves the old file or the new one, never an empty or half-written one; a save that fails
  takes its half-written file away. A flush waits for the disk (on an Apple silicon Mac about
  5.4 ms a file, 10.8 ms with its folder), so every one is written on the library's writer's
  thread (`writer.rs`), never the window's or the screens': the writer flushes a folder once
  after a run of files into it (an import's songs flush the Songs folder once), and the small
  settings files are handed to it at most every 300 ms each (`writer::Paced`): the first change
  at once, the last always, so a slider dragged writes a few times, not at every step. Playlist
  edits are saved after a one-second pause, even when the window is minimised. A theme
  deleted goes from the disk after its last save is written, never before. Quitting hands over
  whatever waits, and waits until it is written. A theme's file that can't be read at the start
  is left out (the built-in theme takes its place for the run), said in the log, and never saved
  over until the app starts again.
- **Song packs** (`.sppack`), to carry songs prepared at home to the church computer by
  AirDrop, email or a USB stick. A song's right-click Export… (several picked out go together),
  a playlist's Take to Another Computer…, or `sp song export SONG… [--playlist NAME] --to
  FILE.sppack [--no-videos]` makes one: the songs (or a playlist with its songs), the themes
  they set for themselves, and their pictures and videos (offered with their size, and left out
  on request). From the window all of these, and File › Export Songs…, open the same small window: what
  the file will hold in a line ("Sunday: 3 songs, 1 picture, 1 video (14 MB)"), Save to a File…
  (Return), and Choose Songs…, a list to untick songs in, with their words. It says what the file
  can't hold: fonts, Bibles, messages, props, timers and macros stay behind, and are named, and so,
  over the list, does the main theme. The folder a pack was saved in last is offered for the next,
  and the notice that it is saved has Show in Finder (Show in Folder on Windows and Linux). The disk
  is asked for room first, and a file over 4 GB is refused where it is known not to fit (told once
  the file comes to that on Windows); the file is read back before it takes its place, and a stick
  is to be ejected. The export leaves out VoxLive live display boxes and says how many were left out.
  AirPlay stays behind too, a box or the media bin's tile, as it shows whatever device mirrors to that
  computer: the songs and the playlist that have it are named when the file is made and where it is opened.
  No path or user name from the computer goes in. Opening one (drop it on the
  window, the Import files button or File › Import…, or `sp song import FILE.sppack`) brings the
  songs into the library (into the library listed or aimed at, if any, never into a playlist),
  their pictures into Images and videos into Media, the themes they need as new themes (a song
  using the main theme takes on this computer's), and the playlist as a new playlist, with its
  pictures and videos (into the media bin, a video with where it starts and ends and what it does
  at its end; one that is here already keeps its own, and the window says where they differ) and its
  media playlists (with theirs, the time each is shown and which are switched off, but not a folder
  one follows; one this computer has already is used as it is; such a pack is version 2, which an older SoftPresenter
  asks to be updated to open). A pack opened in the window is asked about in the notices as soon as its
  own list is read, before its videos are, and when nothing has been on the screens for ten minutes
  its window opens by itself. It doesn't during a service (between two songs neither), while a field is
  being typed in, or with Settings, the editor or another window open, so that it never comes over the
  show: Choose Songs… in the notice opens it when the person wants it. With two packs, the second waits
  until the first is in, and is compared with the library again, so a song that is in both comes in
  once. Once it is open the page behind it takes no clicks, and Escape, Return, Space, ← and → are the
  window's own (Escape closes it, Return is its main key), while a clicker's Page Down and Page Up, the
  F rows and the Clear keys do what they always do. The window is small: how many songs, pictures and
  videos there are, how many songs are different here, what of it isn't on this computer or is
  damaged, and **Bring It In**, which works while the pack is still being opened and compared: both are
  kept of what is different. If part of it then proves damaged, nothing comes in, and it asks once more
  whether to bring in the rest. **Choose Songs…** makes the window larger: every song with a tick and
  how it stands (New, Already here, Different), its words when it is pressed, Untick All and Tick All,
  and a field to look for a title with more than twelve. A song unticked stays out, and its playlist
  leaves it out too. One that is different is shown slide by slide beside the one here, with Keep Both
  (chosen; the one from home comes in as "Amazing Grace (from home)"), Use the One from Home and Use the
  One at Church. Songs are compared by all that is in them, pictures too, and one typed on both
  computers is found by its title.
  Once it is in, one notice says so ("Sunday is in: 3 songs."): Go to It opens its playlist (nothing
  else does), See Songs lists what came with the words, and Undo takes all of it back but what was
  changed since.
  Closing the window brings in nothing. A theme or media playlist that is different here comes in
  beside the one here; a theme whose songs are all the same here is left as it is here, and named. The screens and the open playlist stay as they are; Go to It in the notice
  opens the pack's playlist. `sp` doesn't ask: `--check` only says, and `--keep-different`,
  `--replace`, `--keep-both` or `--skip` choose (skipped by default, and those that are different
  are named). Before any is replaced, each one's file
  is copied as it was into a new folder of the library's, "Backup before replacing" and the date,
  which its report names (the song waiting on Reload or Keep mine too), with the song as
  SoftPresenter has it where the file isn't that. The copies are made and written to the disk
  while the window and the screens go on, and the notices say so; only then do the pack's songs
  come in. A song changed meanwhile is copied again first; one that can't be copied isn't
  replaced, and the notice names it. Quitting before the copies are made replaces nothing. A song on screen, open in the editor or with a change not in
  its file yet (one whose save failed too) waits on Reload or Keep mine; one of these whose file
  can't be written stays as it is, and the notice names it. A slide action that points at a
  message, prop, timer or media item this computer doesn't have is kept and counted. A pack
  is said to be saved once it is on the disk or stick itself, not only on its way there, and one
  copied only in part is told as that. A pack is
  untrusted: only its own kinds of entry with plain names are read, within size limits and the
  free disk space; a picture or video a song names must be one the pack holds; the app names every
  file it writes; anything else is left out and named. A pack is the same on every system
  SoftPresenter runs on (macOS, Windows, Linux): zip entries named with `/`, files the app names
  by id, songs and themes in UTF-8 JSON, and videos named inside the library rather than by a
  computer's own paths. Opening a pack again adds nothing twice: a theme the computer has (the
  same id) is used as it is, and a picture or video already in the library (the same contents)
  is reused. Fonts don't travel (their licences rarely allow it): a theme's font missing on the
  other computer falls back to one it has (SoftPresenter Sans, the default, is in every copy of the app). A pack with videos is written or opened in the
  background; `--wait` waits for it, and `sp job N` says how it went.
- Playlists, libraries, macros, the song that starts with the app and slides' "go to song"
  actions find a library song by the id in its file, so they keep working when the library
  folder moves. A song that can't be found is kept and shown as missing (`sp playlist` and
  `sp library NAME` mark it "(missing)"). Playlist song titles follow the library, and a missing
  song keeps its last saved title, repaired if it was garbled. Files from before this named
  songs by path or title; the first start changes those to ids, keeping a copy of each file it changes in
  "Backup before song ids", and a song file copied in the Finder gets an id of its own.
- **Arrangements**: a song's groups in the order to sing them (Verse 1, Chorus, Verse 2, Chorus…),
  from the Arrangement icon at the right of its header or the arrangement's name at the start
  of its row (As written, the song's arrangements, Chorus After Each Verse, New Arrangement,
  Rename…, Duplicate, Delete). Next and Previous follow it, a group can come more than once, and the stage screens
  show what comes next in it. The row under the song's bar has a pill for each piece in the
  order sung: **a group sung several times running is one pill marked ×2, ×3…** (it is saved
  as the group listed that many times, so files are as before), and while it is on screen the
  pill is orange and says which time through it is (2/3). A click on a pill goes to that point;
  its arrow (or a right-click) sets how many times (Once, ×2, ×3, ×4, or More, up to 20), moves
  it left or right, or removes it; a pill dragged along the row goes where the ink line shows;
  + adds a group at the end. **With an arrangement the slides stand in the order sung**:
  a group sung again stands again (the same slides, tagged AGAIN and a little faint), numbered
  in the order sung, and only the tile for where the song is lights up; the groups it leaves
  out wait underneath, under "Not in this arrangement", fainter and still there to click.
  Under an arrangement a slide is dragged only among its own group.
- **The chorus after each verse**, as SoftProjector sings a song. A song made from words pasted
  into New Song, imported as text (a text file, a lyric file, ChordPro, song text, a
  SoftProjector songbook), or whose words are changed in Edit Words or by `sp song text`, that
  has a verse and a chorus comes with the arrangement "Chorus after each verse" (named in the
  app's language when it is made) and plays it, unless another arrangement was chosen. The
  rule (`chorus_after.rs`): a chorus is sung where it is written and again after every verse
  after it; a later chorus, whatever its name or number ("Chorus 2", "[Chorus 1.2]"), takes
  over from where it is written, in place of the earlier one after the verse just before it;
  with an insert, an intro or a bridge between the two, the earlier one stays where it is sung
  and the new one is added after; inserts, slides, intros, endings and bridges are shown where
  they are, with no chorus after them; a pre-chorus is sung just before the chorus that follows
  its verse; a part named "&Куплет" or "&Припев" is more of the verse or chorus before. Verses
  are the groups named Verse, Куплет, Strophe, Vers, Verš or Estrofa, choruses Chorus, Припев,
  Приспів, Refrain, Sbor, Refrén, Coro or Estribillo, pre-choruses Pre-Chorus, Предприпев,
  Передприспів, Precoro, Vorrefrain or Pre-Refrain, with any number. A song whose order
  doesn't change (its chorus written out after every verse) gets none. The arrangement follows
  the song's parts as they change (words edited as text, a group started, renamed or emptied in
  the editor or by `sp`), and goes when the song has no chorus or no verse any more, until it is
  changed by hand (a pill moved, taken out, added or sung more times, a rename, `sp song
  arrangement … set`): from then on it is the operator's, never touched, and no second one is
  made beside it. Other arrangements are never touched. For songs from before, **Chorus After
  Each Verse** in the Arrangement menu (offered for a song with a verse and a chorus) makes it,
  or brings it up to date, and chooses it; an "As sung" a SoftProjector import made before is
  brought up to date rather than a second made. Such an "As sung" still as the import made it
  follows the song's parts like one made now; one changed by hand is left alone. `sp song
  arrangement SONG chorus-after` does the same as the menu.
- Nineteen transitions: Cut, Dissolve, Fade, Fade Black, Fade White, Push, Move In, Reveal,
  Fly In, Zoom In, Door, Flip, Swap, Wipe, Split, Blinds, Iris, Clock and Checkerboard, with
  their direction and time (0 to 5 seconds). One is chosen for all slides from Transitions, in
  the row over the media (Cut, Dissolve, or Another… for every other kind and its time); a song
  (its right-click menu) and a slide can each have their own, and the media bin has its own for
  changing from one picture or video to the next. Whatever has none of its own goes on by the one
  chosen for all: a Bible passage, VoxLive's captions, a clear, an announcement, and a message, a
  prop or the copyright line put over a slide (not by the song's own, then). Hiding the words and
  showing them again, and the end of a song's mark, dissolve whatever is chosen. Dissolve, Fade, Fade Black, Fade White, Wipe,
  Split, Blinds, Iris, Clock and Checkerboard on an ordinary screen draw each slide once and then only
  blend the two (far less work for the graphics card, so a slow one keeps up); the others redraw both
  slides at each step. A slide over a playing video is drawn once and the
  video's pictures laid under it, rather than the slide drawn again for each picture; a Dissolve, Fade,
  Fade Black or Fade White from one slide to the next over the same video blends the two slides over
  the video's pictures, which go on moving, and the other kinds over a video redraw both slides at each step.
- A song is one kind of **presentation**: one with words to sing, or with a song's details (an
  author or CCLI number, an arrangement, the catalog it came from). Slides made from pictures, a
  PDF or a presentation file, and blank slides, are presentations too, kept and listed with the
  songs. A presentation saved without slides opens with no slides and can still have slides added.
- New Song (Command-N) and New Slides, two keys under the library's list and two lines of the
  File menu, open one window: it asks for a name, how to start and a theme. New Song opens it at
  **Song**, New Slides at **Blank slides**, with **Files** beside it. Its title and the name it
  offers go with the card chosen; a name typed stays. A playlist's Add to playlist menu begins
  with New Song… too. While it is open the window behind it is dimmed and takes no clicks; Escape,
  Cancel or its close key put it away. Song and Files start with Main Theme, and Blank slides starts with Blank. A
  theme picked by hand stays selected when switching starts. **Blank** is first in both Theme
  menus, in the sheet and in the left column. It draws on plain black with the built-in text
  styles and keeps that look when the main theme changes. **Song**: words can be typed or pasted in (a line
  in square brackets starts a group, a blank line a new slide; a lyric file pasted in whole
  gives its sections and details, as an import does; a song with a verse and a chorus sings the chorus after each
  verse, see above); once there are words it also asks for the author and the CCLI song number.
  **Blank slides**: one empty slide. With the Blank theme it has no template. Other themes
  offer a template choice with the Blank template first. **Files**:
  two cards, each with its file window. **Slides you can edit** reads a `.pptx`, `.ppsx`, `.pptm`, `.ppsm` or `.potx`; a
  `.key`, `.odp`, `.ppt`, `.pps` or PDF chosen there comes in as pictures. **Slides as pictures**
  takes any presentation file, a PDF or picture files, together if need be, and every slide looks
  exactly as in the original (a presentation needs an app on the computer that opens it; where
  none does, the card says so and what to do instead before a file is chosen). Pictures chosen
  together become one presentation in the order their names number them, and each other file
  its own; one presentation made takes a name typed, and several
  files are each named after their file. Made while the left column
  lists a playlist, the song goes into that playlist too, right after its open item (at its
  end when none is open), and opens there, its slides at the top of the slides, as a file
  dropped below that item does; nothing goes on screen. `sp song new` makes it in the library
  only, unless it is given `--playlist PLAYLIST [at N]` (at its end or at that place, not opened);
  `--theme` and `--blank --template` are the sheet's Theme and template. `sp song import FILE…
  --playlist PLAYLIST [at N] --name NAME --theme THEME` does the same for files.
  A playlist listed stays open on what it had; so it does with `sp song duplicate`, `sp song
  import`, Import Folder… and the first start's song files. With a library listed that has the new
  song, the song opens there.
- **A library with nothing in it** has the ways to begin in the middle, four keys that each say
  what they do: **New Song**, **Find songs on this computer** (Settings › Song files), **Free
  songbooks** and **Import files**. They go away with the first presentation.
- **Importing files.** The **Import files** button and File › **Import…** (on a Mac) open the
  same file chooser. Choose songs, songbooks, song packs, presentations, PDFs, pictures or videos
  together and each comes in according to its format. Imported items go into the playlist listed
  in the left column, after the open item or at the end with no item open. They keep their file
  order, the first is picked and brought into view, and nothing goes on screen. More than 30 songs
  at once wait, as a drop's do: the notices ask "Add 31 songs to the playlist Sunday?", Add or
  Library Only, and they are in the library meanwhile. With a library listed, the imported
  presentations join that library, and the first is picked and brought into view. All
  Presentations works the same way. The left column stays on its list. One Undo removes the
  batch from its destination (songs added later with Add aren't part of it). A song pack is the
  exception: it comes in as it always has, with its own playlist (see Song packs). A file of a
  kind the import doesn't know by its ending is looked into: a Bible is installed, whatever its
  ending. **Import Folder…** (in the chooser under the left column's name, and File › Import
  Folder… on a Mac) brings a whole folder across as libraries.
  It reads plain text in any common encoding
  (UTF-8, UTF-16, and the older Windows ones for Russian, Ukrainian and Western European
  languages), the lyric files song services give (title, sections, and a footer whose song
  number, writers and copyright go into the song's details; a church's own licence number is
  never kept), ChordPro (sections from its directives, chords taken out), SoftPresenter's own
  song text and song files, rich text, and on macOS Word and OpenDocument files. It also reads
  songs in the OpenLyrics format (`.xml` files whose root element is `song` in the OpenLyrics
  namespace, which open-source church tools export; any other XML is no song: the Import files
  button and a drop look into it as a file of no known kind, so a Bible in it is installed, and
  `sp song import` says it can't be read): the
  title (the one in no language, else the first), authors, copyright and CCLI number go into the
  song's details, each verse's `name` (`v1`, `c`, `b`, `p`…) becomes the group the app names that
  part in its language, each `lines` element is a slide with `<br/>` its line breaks, chord names
  and comments left out (the words a chord holds kept), and `verseOrder` becomes the song's **As sung** arrangement. Verses
  that come in two languages (the same name with another `lang`; a transliteration, marked
  `translit`, counts as the second language too) come in as the main words and the translation
  on the same slides, the first verse's language the main one, with **Import as written**
  offering the file's own layout as above. Text whose
  parts start with the names SoftProjector gives them (Куплет, Припев, Приспів, Strophe, Sbor,
  Refrén, Слайд, Вставка, Вступление, Окончание, Закінчення…, in any case, with or without a
  colon, numbered "Припев 1.2" too) comes in with every part named and coloured as a
  SoftProjector songbook's are, and a "&Куплет" or "&Припев" part as more slides of the verse or
  chorus before; a name that is also a word ("Dia", "Ende", "Slide") starts a part only alone
  or with a number. In plain text, English and Russian or Ukrainian lyrics can come in with
  both languages on each slide. The language the words start with goes first, and the next
  run in the other script becomes its translation, even across a blank line. The import
  notice offers **Import as written** to restore the original layout in the same library
  and playlist entries. Use `sp song import FILE --as-written` to keep that layout from the
  start. A named section written out again with the same words shares one group, with the
  **As sung** arrangement playing the sections in the written order.
- **Imported songs are tidied** (every kind above but SoftPresenter's own songs and song packs).
  - **Titles:** when a text song takes its title from a filename with underscores and no spaces,
    the underscores become spaces. A garbled title (UTF-8 read as an older code page and saved that way, such as
    "╨Ñ╨▓╨░╨╗╨░" or "lifeΓÇÖs") is put back, but only when reading it back as bytes gives
    UTF-8 with letters. Right Russian, Ukrainian, Spanish or English titles are never changed.
    A file's ending (".docx", ".txt", ".pro"…) and a comma, semicolon or colon at the end come
    off. "Untitled", or no title, becomes the first line. A title that is only a number (a
    hymnbook's, perhaps with a counter: "100 4") becomes "100 - its first line", so the number
    still finds it.
  - **Words** (the main and translation boxes, and the reference's letters): letters typed as
    a letter and a mark (и and a breve) are joined into one (й), as Unicode's NFC does. Line
    and paragraph separators become line breaks; non-breaking spaces and tabs become plain
    spaces; zero-width characters between letters go. Runs of spaces become one, and lines
    lose the spaces at their start and end. A blank line, or a line of only "* * *", "***" or
    "---", between words parts the slide there, and the line goes; one at a box's start or end
    just goes. A slide of more than eight lines is shared out into slides of at most eight, as
    even as they can be (12 lines make 6 and 6).
  - A slide is parted only when its translation parts the same way, stanza for stanza or line
    for line; otherwise it stays whole. The first part keeps the slide's label, notes, actions
    and hot key; every part has the slide's reference, pictures and shapes. Repeat marks
    ("2x"), group names and presentation slides (boxes with no role) are left as they are.
  - **Songs already in the library:** `sp library tidy` does the same to them (see
    [cli.md](cli.md#playlists-and-libraries)). It lists every change first: each title before
    and after (number-only titles on a list of their own), each slide it would part, and the
    letters and spaces it would put right, song by song. It also lists the slides it leaves
    whole, and songs with the same words (listed only). `--apply` makes the changes through
    the app's own saving: songs keep their ids, themes, arrangements and places in playlists
    and libraries. First, each song's file is copied as it was into "Backup before tidying"
    and the date, in the data folder. `--keep-numbers` leaves number-only titles alone. Songs
    kept in step with the song catalog or TimelyChurch are left alone, and so is a song whose
    file changed outside the app. Run again, it finds nothing left to change. Done at the
    computer only: not from a remote page or an AI assistant.
- **Slides from a presentation file, a PDF or pictures.** Import automatically reads `.pptx`
  (and `.ppsx`, `.pptm`, `.ppsm` and `.potx`; macros in one are never opened) as editable slides. A PDF on macOS or Windows becomes a presentation with a slide
  per page. Pictures selected together become one presentation at the place of the first picture
  selected, one slide per picture in selection order. A legacy presentation format (`.key`,
  `.odp`, `.ppt` or `.pps`) comes in as picture slides when a compatible app can open it.
  `sp song import FILE --as slides|pictures` can specify the presentation format to use. At most
  300 slides, pages or pictures come in from one file, folder or selection; when there are more,
  the notice says so ("The first 300 of 412 slides of “Sermons” came in. Split the file into
  smaller ones to bring in the rest."), and so does the import's job for `sp` (`sp job N`, or
  `--wait` on the import).
  - **As Slides** maps each slide's text boxes (the font, size, bold, italic, underline, colour,
    alignment, line spacing and bullets most of a box's letters have; a small picture that stands
    before a line in place of its dot comes in too), pictures (cropped as the
    slide crops them, and with clear room beside one that fills only part of its box), solid, gradient and picture backgrounds, rectangles, rounded rectangles,
    ellipses and a few other simple shapes with their fill and outline, and lines, in their
    places, scaled from the deck's slide to SoftPresenter's (a 4:3 deck is centred, not
    stretched). What a placeholder leaves unsaid comes from its own style if it has one (its fill,
    line, shadow and its words' colour and typeface), then from its slide layout and master, and
    colours and fonts from the theme; the master's and layout's own pictures and shapes sit
    behind the slide. Speaker notes come into the slide's notes, and hidden slides come in
    disabled. A diagram (SmartArt) comes in as the words it was last drawn with and those of its
    shapes that SoftPresenter can draw, each an object to edit; when the file keeps no drawing of it, it is laid out
    as its layout says (rows, columns, arrows, circles, rings of turned shapes, pyramids, organization charts); a layout SoftPresenter
    can't follow has its main points in even boxes in the diagram's colours, each with what is under it.
    The slide is named, but for the layouts known to come out right. A table comes in as its cells: each cell with words is a
    text box in the cell's place with its fill, margins and look, an empty one its fill alone, and
    the borders are lines on top, one for each run of borders that look alike (dotted, dashed and
    double ones as plain lines). Merged cells, tables from right to left and words up or down a
    cell's side are kept, and what a cell leaves unsaid comes from the table's style, the file's own
    or one PowerPoint has built in. A word wider than its column is made smaller until it fits, and
    so are words a little too large for their row; the slide is named if they come in at less than
    half their size. A table of more than 10,000 cells is left out. A chart of columns, bars,
    lines, points or areas, of columns with a line or points over them, of areas with a line, or a pie or
    doughnut, is drawn from the numbers the file keeps
    for it: each bar, each slice, each area, each piece of a line from one number to the next, and each axis, title, name
    and number is an object to edit (a dashed line is one object; they no longer follow a
    spreadsheet). Columns and bars in 3-D, side by side or stacked, stacked areas in 3-D and
    pies in 3-D come in flat. A chart is drawn
    whole or not at all: a rarer chart (a pie with some of its slices in a second pie or a bar, too),
    3-D columns, bars or areas in rows one
    behind the other, 3-D columns or bars that aren't boxes (cones, pyramids, cylinders), 3-D lines, lying bars
    together with a line or points and any other mixed chart, a pie or doughnut of numbers below zero
    or of nothing but zeros, a doughnut of several rings with slices moved out, areas that are shares of
    numbers below zero, that go on over a missing number, that say their own name or of which a piece
    has a look of its own, one with more than 600 numbers or 64 series, one
    with a trend line, error bars, high-low, drop or series lines, up and down bars or a data table,
    and one of whose numbers or names something is missing or can't be read, comes in as the picture
    the file keeps for it if it keeps one (often beside the object), otherwise it is left out. An
    embedded object comes in as the picture the file keeps of it, which is what the presentation shows
    too. That picture, like others in older files, is often a WMF or EMF: one of
    lines, forms, bitmaps and words is drawn as a PNG. One with something in it that isn't read (a typeface of
    pictures, a pattern, an EMF of the newer kind alone) isn't drawn: the object is left out then, and the slide
    named. Only a shape drawn on top of a chart that the import doesn't know is
    missing from one that is drawn, and the slide is named for it. It is named too when something
    lies on the plot of a chart whose file leaves the plot's place to the program: what it points at
    may be a little beside it here. A slide is named as well, to be compared with the original, when its
    chart is of a kind few originals were at hand for: areas, a pie in 3-D, a doughnut with a slice or a
    label moved, a pie or doughnut of more than six slices whose colours the file leaves to the program,
    and a pie whose labels had to be moved, or made smaller, to be read. The numbers at bars, points and slices
    are made smaller where they would run into each other; if they still do, the picture is taken,
    or the slide is named; a video inside the file comes in as a video in a box, which
    starts with its slide, or at a click where the file has it wait for one, repeats or stays on its last
    picture as in the file, and plays whole at the usual volume (the slide is named where the file has it otherwise), and one this computer can't play, one cropped or one over 1 GB comes in as its
    still picture, with the slide named; sound by itself, and a video the file only links to, aren't
    brought in. A box
    that mixes looks takes the look most of its letters have, and the words whose run differs (bold,
    italic, underline, strike-through, size, colour or typeface) keep their own as styled words. Every
    slide that has a chart or other thing that can't be drawn is named when the import is
    done, and so is one some of whose words are seen to be missing, one whose words are bent in one of the
    rarer forms (they come in bent, and are to be compared with the original; more than 400 letters, words
    on their side and letters that are pictures come in straight), one with an equation (it comes in as
    its picture, or as plain letters in a row), and one whose animation has something that isn't
    followed. What comes and leaves by animation does so here too, press by press as in the file: boxes that
    take turns, a box's paragraphs one by one, what goes with or after another, and as long as it takes there
    (flying in, zooming in, and all else as a dissolve). What moves goes in a straight line to where it
    moves to, and stays there; a bent way, and a move of something a line is fastened to, is named. What is
    left out, and named, is a change of colour or size, a chart or diagram that comes in parts, a press that stops a film, and what waits for
    a click on a thing. A slide that goes on by itself after a time in the file waits for Next here, and is
    named. A press that shows nothing here is one all the same. A picture repeated over the slide
    or a box is drawn repeated, as one picture: "“Sermon” came in as 24 slides. Check slides 3 and 7: a chart came in as its picture;
    an embedded object couldn't come in." Each slide named wears an amber **Check**
    tag in its strip, with its reason as the hover; its menu has **Mark as Checked**, which takes
    the tag off (Undo puts it back; `sp slide checked SONG N` does the same). The reason is kept
    in the slide's saved data, so the tag survives a restart until the slide is marked. The
    file is read with limits: bounded sizes and numbers of parts, overlapping parts refused, no
    document types or entities, bounded nesting, and a picture over 32 MB or 64 million pixels
    left out. A deck that holds far more than any presentation is refused whole, with a notice. It takes a few milliseconds for a text deck, a fraction of a second with pictures.
  - **As Pictures** turns the file into a PDF with an app on the Mac that opens it (up to three
    are tried, best first, by the kind of file), so its slides look exactly as that app draws
    them. The app is started without a window and without coming to the front where it allows
    that; macOS asks once to allow it, an app SoftPresenter started is closed again, and one
    that was already open is left alone. If no compatible app is installed, the notice says which file could not be opened.
    Where two versions of one such app are installed, the newer is asked first. If an app doesn't
    answer within two minutes and no other draws the file, the notice names it: it may be asking something.
    When some slides of a `.pptx` are to be checked and an app here can draw it, the notice that
    names them has a key, **Bring In as Pictures**: the pictures come in as a second presentation,
    "Sermon (as pictures)", with the theme of the first, right after it in its playlist or in the
    same library, as one step of Undo. The slides that came in first are never touched. With
    something on the screens the second presentation isn't opened by itself. The key is pressed at
    the computer only. Where no app can draw the file, the notice says how to have it as it looked.
  - **A PDF or pictures** become one picture slide each, in a new presentation named after the
    file or folder, saved in the Images folder so the deck keeps working when the file moves.
    The presentation appears at once with all its slides; the pages (drawn at up to 1920 × 1080
    on white, turned and cropped as the PDF says, several at a time on background threads) and
    the copied pictures fill in as they are ready, and the window and keys go on working. A
    slide whose page isn't drawn yet reads "Page 3…" in faint on dark in its strip. The pictures
    still to make are written down (in the data folder's "Pictures to draw") before the
    presentation is handed over, so quitting within the first second leaves no blank slides: the
    next start draws the pictures that aren't there (from the same PDF, so it must still be where
    it was), and each picture is written under another name and renamed when whole, so one cut
    short by a quit is never mistaken for a picture.
    Pictures in a folder go in the order people number them (Slide2 before Slide10). A 40-page
    PDF takes about 0.07 seconds where it took 0.4 seconds one page at a time.
- **Bringing songs across from SoftProjector.** Its database (`spData.sqlite`), an exported
  songbook (`.sps`) or a songbook downloaded for it, dropped on the window or chosen with the Import files button (File › Import… on a Mac): the
  songs go into the list shown.
  A songbook brought in through first-start setup or the command line can keep its own library.
  Each song keeps its number before its title (so "123" still
  finds it), its lyricist and composer, its verses, choruses and other parts as groups (a
  "&Куплет" part as more slides of its verse), and the arrangement "Chorus after each verse"
  (see Arrangements; songs imported before were given it as "As sung"), which repeats the
  chorus after every verse as SoftProjector does. It works the same on a Mac, on Windows and on
  Linux: both are SQLite files, and SoftPresenter reads them itself (`sqlite_read.rs`, written
  from SQLite's published description of the file; nothing on the computer is asked to), never
  writes them, and gives the songs in the order SQLite gives them: songbooks by name, songs by
  number. A file that is cut short or damaged is refused in a sentence saying which, and a file
  that isn't a songbook says so. So is one whose songs come to more than any songbook (200,000
  songs, 64 MB of words, counting a songbook's name with each of its songs, 500,000 parts in all,
  or 2,000 in one song),
  and songbooks in one database sharing an id (SoftProjector's never do) give a song once, with
  the first of them, so a small file made to can't fill the computer's memory. A database copied while SoftProjector had it open, with
  changes still waiting in a `-wal` or `-journal` file beside it, comes in from the database
  alone, with a line saying its latest changes may be missing. A songbook kept as text that ends
  part way through a song (SoftProjector writes each song's line with the same parts, so the
  last line has fewer, as a file cut short while it was copied or downloaded does) comes in
  without that song, with a line saying so; one cut just at a line's end can't be told from a
  whole one. Songbooks are passed around
  zipped, and a `.zip` that holds any (`.sps` or `.sqlite`, in folders or not) comes in the same
  ways without being unpacked first: every songbook in it is imported, one that can't be read
  is named with the reason while the others still come in, and a zip with no songbook in it is
  not taken for songs. The zip is read with limits (its size, how many files it lists, how
  much it unpacks to), nothing in it is written to disk, a zip inside it is not opened, and
  names in it written before zips used UTF-8 read as they were written. The songbooks
  SoftProjector offers for download (zips such as `pv3300.zip`) hold an `.sps` of an older kind,
  a text file with a song on each line, and those come in too, zipped or not: the songbook's
  title from its second line, each song's number, title, lyricist, composer and words, in the
  order of their numbers, with the same words, to the letter, as the SQLite songbook of the same
  name gives (so importing both brings each song once). A songbook saved as XML
  is not read yet, and says so. SoftProjector's Bible files (`.spb`) install as other Bible
  files do (see the Bible page).
- **Bringing songs across from EasyWorship**, which keeps them in `Songs.db` and `SongWords.db`
  (6 and later) or in `Songs.DB` and `Songs.MB` (2009 and older). The
  two files are one library, side by side in the program's data folder. Import files, a drop, a folder
  chosen, Find songs on this computer and `sp song import` all take them, by either file. Each song
  comes with its title, author, copyright, slides and parts. A part keeps its name, in any language,
  and one the person made up ("Vamp") stays as they wrote it. Two languages on a slide go to
  its two text boxes, by the import's own rule, and a part written out again word for word gives
  an "As sung" arrangement; so does a part's name with nothing under it, where the part was written
  out before. A name with no words of its own ("Interlude") is left out, and which song it was in is
  said. The song's number comes along where the program says it is the CCLI's, or else only where it
  looks like one (5 to 8 digits) and the two fields that may hold it don't disagree. Both files are only read, whole, into memory, never
  locked or changed, and nothing is left beside them. While version 6 or later has them open with
  changes waiting, or they change as they are read, nothing comes in, and it says to close
  EasyWorship first. Version 2009 and older leave no such sign, so close them before an import. A song that can't come (no words, empty words, letters it can't read) is named with why.
  A library of 2009 or older mostly doesn't say which alphabet its songs are in. Songs with letters
  outside English are then read by their look, each by itself, and the import says how many there
  were; Find songs also shows a line of one to check. No library of that age in an alphabet other
  than the Latin one has been tried yet. Files that are damaged or made to do harm are refused, or read within limits:
  256 MB a file, 200,000 songs, 2 MB of words and 2,000 slides a song. This is shown with files made for
  the tests, two of them by SQLite itself.
- **Bringing songs across from OpenLP and Quelea.** OpenLP keeps its songs in one database,
  `songs.sqlite`, in its folder of data; Quelea saves chosen songs as a song pack (`.qsp`). Import
  files, a drop, Find songs on this computer and `sp song import` take the database, the folder of data
  (`openlp`, or the folder in it) and a pack. Each song comes with its parts, its order, its details and
  its translation; one of OpenLP's goes into a library named after its songbook. What doesn't come is
  counted by kind (chords, notes, themes, Bibles) in a line of the notice, or in the report Find leaves.
  A database with changes waiting beside it, or one that changes while it is read, brings nothing in,
  and it says to close the program first. Quelea's own database can't be read: choosing one of its
  files, or its folder `database_new`, says to export the songs there as a pack. Both files are read
  whole, 256 MB at most, one library at a time, and never changed. This is shown with files made for the
  tests, not with files either program saved.
  Find also takes a folder `Songs` of song files without an ending, whose lyrics are lines with marks
  (`[V1]`, `[C]`), with the sets in the folder `Sets` beside it as playlists. Such a folder dropped or
  chosen brings its songs, and says that Find brings its playlists.
  Two of these libraries in one folder are both read, and what lies beside a library's own files, in
  its folders of songs too, comes as from any folder. When one can't be read, the others come and it
  is said. Find says on its row that a library is from OpenLP or Quelea.
- **Finding the songs already on this computer.** Settings › Song files › Find songs on this
  computer looks, at any time, for what the song import reads: SoftProjector's songbooks
  (`.sps`, zipped or not) and its database `spData.sqlite` (where SoftProjector keeps it on each
  system: beside its program, its VirtualStore copy or ProgramData on Windows, inside the app on
  a Mac), EasyWorship's libraries (above; on Windows also in Public Documents), OpenLP's songs and Quelea's packs
  (above), folders of songs with marks (above),
  folders of `.pro` song documents (a library), and folders of song files (ChordPro and
  lyric files, SoftPresenter's own, and `.txt` whose words name a song's parts). It looks in
  Documents, Downloads, Desktop and SoftProjector's folder, in OpenLP's folder where this computer has one (`openlp` in the user's
  application data; one moved elsewhere has to be added), and in any folder added with Choose
  a Folder… (Search Another Folder… once a search has found nothing), on a thread of its own.
  Before a search the card is one line, Look for songs you already have, whose sentence says
  where it looks, a folder added joining it ("…SoftProjector's folder and Worship songs."), and
  that nothing comes in until you choose, with Choose a Folder… and Find at its right. The
  sentence keeps three lines' room from the start, so choosing a folder moves nothing; with
  three folders or more it names the first two and counts the others ("…, Choir, Youth and 3 more
  folders."). The keys stay beside the words only where one folder of an ordinary name (28
  letters) fits in those three lines beside them. On a narrower Settings page they go under the sentence, at its left, and the sentence has the
  card's whole width. The window's width and the language decide which, never the folders chosen.
  One folder of an ordinary name comes whole; a longer one, or the two named among several, is
  cut in its middle with "…" where the sentence would take more than its three lines, never to
  "…" alone and never at the sentence's end; the folders' whole paths are under the pointer. It
  never
  looks into hidden folders (named with a dot, or
  marked hidden on Windows), app or library bundles, Safari's downloads under way,
  `node_modules` and caches, never through a link (on Windows a junction or a mounted drive is
  one too), eight folders deep, 200,000 files and 90 seconds at most
  (a library or folder found by then is read to its end, however long that takes, unless it is
  stopped), and never in
  SoftPresenter's own library. A file only in the cloud (iCloud Drive's on a Mac, a OneDrive
  placeholder on Windows) is never opened, which would download it: a songbook there is a row
  saying "In the cloud, not on this computer", and a folder's song files there are said under
  its row ("2 more song files here are only in the cloud…"), or make a row of their own when it has
  no other. Each source found is read there and
  then as a dry run and listed as it comes: its name, what and where it is ("Library · from
  SoftProjector · Downloads", the owner's word for what SoftProjector keeps), how many songs, and
  how many are new and already here, by the import's own rule (word for word under the same
  title, after the tidy an import gives; each song is counted as it is read and let go, so a
  file's songs are never all held at once). Stop keeps what was found, and reaches into the file
  being read (between its songs), which is then not listed in part; Find Again waits for the
  stopped search's thread to end, so two never look at once. A search that ended before it had
  looked everywhere (stopped, out of time, past its files, or gone wrong) says which over what it
  found, and `sp` says so too. A source with nothing new is
  dimmed and unticked, so is one that can't be read, with the importer's reason in amber under
  its name, across the row, in two lines at most (the whole of it under the pointer), and a line
  in the log giving the file's ending, size and kind, never its name; one
  cut short says so under its line in amber and can still be ticked, and so does a database
  copied while SoftProjector had it open, once, under the first of its libraries; and a
  place the computer won't let it look in is a row saying so. Import New Songs keeps its words
  and its size whatever is ticked: the line beside it says how many new songs come in, or to
  tick what to bring in, in room for two lines, so nothing moves as rows are ticked. Nothing
  comes in until Import. A source with more than one song has Choose Songs… under its line: its songs by
  title, those that can't come first, each new one with a tick, the others saying why not ("Already
  here", "Found twice, comes in once", "its words are empty"), with a field to search the titles,
  how many are ticked, Tick All and Untick All (of the songs shown) and Done. A song unticked stays
  out of every source it is in. When a source has several libraries (ProPresenter keeps each in a
  folder of its own), its songs stand under their libraries' names, each name with a tick of its own
  and how many of its new songs are ticked: one press leaves a whole library out, an old copy or
  another group's, and its songs go from the list until the next press takes them back. A song that
  is in another of them too then comes from there. The row names what is left out, and says how many
  songs of it come all the same because a playlist ticked has them ("23 songs from Youth come with
  your playlists"). `sp songs find --import N --library NAME…` takes only the libraries named. A
  library with playlists has Choose Playlists… too, none of them
  ticked: each with the folders it is in there, its day, how many items it has and how many of its
  songs come. One ticked comes in with its songs, ticked or not, as a new playlist after
  the others, never in place of one of the same name ("Sunday (2)"); the playlist in front stays in
  front. An item that can't come (a song that isn't there, a picture, a passage) keeps its place as
  a placeholder with its name, and the report counts and names it, as it does a song found by the
  name of its file only, and one with an order of its own there (with the order's name). ProPresenter's folder (up to version 21, or a copy of
  it) is found as one such library, told by its folders Libraries and Playlists: the songs of each
  folder in Libraries still go into a library of that name, with their pictures and videos, and its
  playlists are read from the one file `Playlists/Library`. The playlists of all the libraries a search finds may hold 64 MB
  together (less on a computer with little memory). When that file isn't there, can't be
  read, is only in the cloud or goes past that, the row says so and the songs come all the same. Then
  each ticked source then comes in through the import's own path, as a library of its name with
  only its new songs (a song already here stays where it is), read on a thread of its own and
  taken in a few milliseconds at a time, with a bar, so neither the window nor the screens wait
  (a search or an import whose thread goes wrong ends as failed, keeps what it had, and says so;
  the card lays out only the rows in view, so 200,000 found draw in a few milliseconds);
  a notice and the card say how many came in, from which, and how many were left out, and the
  card lists each song that could not come in, with why. Stop, while songs come in, keeps those in
  and brings no more. Two ticked
  copies of one songbook count their songs once, and so does a source with a song twice in it
  ("2 new · 1 found twice"); what came in says those came in once ("7 found in more than one
  place came in once"), never that they were in the library already. `sp songs find [--in FOLDER]…` lists the same,
  numbered, and `sp songs find --import N…|NAME` brings them in (at the computer only).
  A song file that can't be read is said under its folder's row ("2 more song files here couldn't be
  read, so they won't come in"), and a folder of song documents with nothing in any of them is a row saying that.
- **The report of an import, and Undo Import.** Each import from Find songs on this computer leaves
  a report, on the same card: "23 December 2026, 9:12 PM: 214 songs came in." with Show Report and
  Undo Import, there again after a restart. The report gives counts first: what came in; what came
  in but not all of it (a picture that isn't on this computer or couldn't be copied, slides marked
  Check, parts without words); what stayed behind, by kind ("timers (3)") and in how many songs;
  what could not come in; the files that had a problem; the presentations known by the names of their
  pictures alone. Show Names lists the songs of a count, with
  what is said of each. The newest five are kept, in the data folder's Imports folder, never in the log.
  Undo Import, or Undo right after the import, takes out the playlists it made that nobody changed
  (never the one in front), and the songs that are as they came, their
  files, and a library the import made once it is empty. A song changed since, open, on the
  screens, in a playlist or another library, or played by a macro or a slide stays, and the report
  names it with why; nothing on the screens changes, and Redo puts the others back. While songs
  come in (another import, a song pack) it waits: they pass over the songs that are here already. Its pictures and videos stay in the media
  bin. Its notice has See Songs (the list of what came in, with the words) and Undo, as a song pack's
  has, whose report is kept with these. Files dropped on the window or chosen with the Import files button (File › Import… on a Mac) leave no
  report: they come in at once and go where they were put. Their notice has See Songs too when two
  songs or more came, and that of the Import files button has Undo until something else is changed. It takes back
  what the import brought, by the same rules: its new songs, and its items in the playlist or its songs
  in the library they went into; what is on the screens stays there, a song that stays keeps its place in
  that playlist or library, and the notice says which songs stay and why. (Edit › Undo only takes them off that playlist or library; after an
  import into All Presentations it takes the songs, off the screens too.) An import of more than 30 songs
  into a playlist, which asks first, has no Undo in its notice. `sp songs find
  --report` and `--undo` do the same (`import_report.rs`, `import_report_cli.rs`).
  Songs in an older ProPresenter library say so when a newer one is on the computer, since an upgrade
  to version 22 leaves the old folder where it was; when it isn't certain which of two is in use,
  they say to make sure; for version 22, which SoftPresenter can't
  read, they say to export it to a folder first. `sp songs find` lists every such library with its
  kind, when it was last changed and how much is in it (`which_library.rs`). It opens no file.
- **Bringing a library across from ProPresenter 7.** Import Folder… (in the chooser under the
  left column's name, and File › Import Folder… on a Mac) opens its Libraries folder. Choose one
  library or the folder of all of them. Each folder becomes a library of the same name. Each song is named as its file is ("12 - Amazing Grace", hymn
  number and all), the name kept right in the libraries seen; the name a document keeps inside
  (often its first line as first typed, a name garbled long ago, or another song's) is used
  only when the file's name has no letter or digit. Songs brought across
  before that was so are named after their files by `sp library tidy --titles-from FOLDER`,
  FOLDER being the folder they were imported from, which it only reads (see
  [cli.md](cli.md#tidying-the-library)). Each song keeps its groups, slides, arrangements (and the one
  chosen), slide labels and notes, slides switched off, and its copyright details. A slide's
  text box in the largest type becomes the words, the next the translation, and a line such as
  "Psalm 133:3" the reference. Any other text box with words stays a box of its own, at its place and
  in its size of type, whatever the theme, and the slide is marked Check, saying why (a line that
  stands on slide after slide, on the first of them). A second reference, and a box that only repeats the
  words, stay out. A group keeps the colour it had, unless that is a red, which here means "on screen
  now": then it has the colour its name has. `.pro` files can also be dropped on the window or given to
  `sp song import`. Each slide also brings what the program that made it shows on it: the
  picture or video behind it goes into the media bin and the slide shows it (a video set to loop
  keeps looping), and a box filled with a picture or video, or a web page (https only), keeps
  its place and size under the words, scaled to SoftPresenter's slide. A slide's second picture comes
  in as a box over the whole slide, under the words, and the slide is marked Check. A document with no words
  (a sermon's or a children's programme's slides of pictures and videos) comes in as a
  presentation of its slides, in its order and groups. Each file is looked for where the
  document says it is: at its address, under the program's own folder (the one its libraries
  folder is in) and beside the document (never on another computer, nor through a link), and
  copied into the library's Media folder (each file once), so the library stands on its own;
  the file itself is never moved or changed. One that isn't on this computer is named in the
  notice, marked missing in the bin (with Locate…) or shown as a crossed box; one over 300 MB
  (a long video, which would hold the window up while it copied), or with no room for it, is
  shown from where it is, and so is every file after an import has copied 1 GB, and the notice
  says so. A document makes at most 2,000 slides. A live camera or a timer can't come across, and the notice says
  how many slides showed one. Everything else a document holds that doesn't come across is counted by
  kind and named in the log (chords, sounds, further videos, timelines, macros, hot keys, slides that go
  on by themselves, looks, slides and boxes past the most read, and anything the reader doesn't know);
  no window lists it yet. A document that is empty says so ("Spare.pro is empty: it has no
  slides."; "…its slides have nothing on them"), and the log counts empty files apart. A library
  of 4,372 songs comes across in about a third of a second.
- **Song bundles from ProPresenter 7** (`.proBundle`, one song or several, with their pictures
  and videos) come in wherever a `.pro` document does: the Import files button (File › Import… on a Mac),
  Import Folder…, dropping them on the window, or `sp song import`. Every
  song in a bundle comes across as a `.pro` document does, in the
  order of the bundle's entries (a bundle records no order of its own; the ones seen list their
  songs by name); each picture or video a slide shows is copied into the library's Media folder
  (or found there already, by its contents), added to the media bin once however many of the
  songs show it, and shown behind that slide's words, and a video set to loop keeps looping.
  Dropped on a playlist, all of a bundle's songs go in, in that order, where the line shows (on
  a playlist's row in the chooser, at its end). A song the library has already, word for word
  under the same title, isn't added again; the notice says how many were there. A presentation
  without words is known by what its slides show, in every import: two of one title with other
  pictures are two, and the same one is found again under whatever name its pictures were copied.
  Pictures of one length are told apart by their first and last 64 KB (a BMP, TIFF or PSD by all of
  it). When its pictures can't be looked into, as their folder was moved or they are only in the cloud,
  one of the same title in the library, with as many pictures, one of them of the same name and none
  that can be opened another, is it (of several, the one with the most names the same). How many were
  known so is said on Find's row, in its import's report and in the notice of an import by hand. Bundles
  exported by the program (pictures kept under the paths they had on the computer they came
  from) and ones written by other tools (bare file names) are both read. A picture or video the
  bundle doesn't hold is named in the window's notice and the song's words come in all the same;
  so is everything else in the bundle that doesn't come in, and why: a song that can't be read,
  a PDF (a bundle's PDFs don't come in yet), a picture no song shows, a file of another kind.
  The bundle is read as untrusted: nothing is ever written where an entry's name says, only the
  songs (at most 500, and 256 MB of them together) and the pictures and videos they show are
  taken out, each within a size limit, and nothing in it is run. A bundle larger than 64 MB is
  read in the background; the notice says when its songs are in. Its pictures keep their own
  file names in the Media folder (numbered when the name is taken), so the media bin shows those
  names.
- **The song catalog** (the engine, `sp catalog`, and in development builds the find box):
  free songs from Worship Leader App, a songbook for each language, downloaded from the source
  by each church and kept in `Catalog/worshipleaderapp/<language>/` of the data folder, apart
  from the library. **In development builds only**, until Worship Leader App has answered: the
  setup's Songs step lists, in its Free songbooks card, the songbooks of the four languages
  its Languages step offers and any on this computer, each named in its own language, with the
  download's size as the source gives it and the songs once downloaded; the songbooks of the
  languages the church shows are ticked to start with and marked Recommended (not the
  operator's own language, which says what they read, not what the church sings). The step's
  key downloads what is ticked in the background at once, with a notice when each starts and
  ends; Skip, Back or leaving the setup downloads nothing; with the source out of reach it says
  so, with Try Again, and nothing is ticked. Settings › Integrations › Worship Leader App downloads more
  later or removes one (asking first; songs already in the library stay), the recommended ones
  listed first. The languages are built in, from the source's table of 24 November 2026: it
  publishes no list to fetch. The pack is kept as downloaded (about 1.3 MB for Ukrainian, 16 MB for Russian), with an
  index made once from it: a search of 14,000 songs takes a third of a millisecond, and reading
  the index at a start under twenty. Search finds words in a title or in the first line of a
  section, in Cyrillic or Latin, whatever the case, with ё as е, stress marks and punctuation
  ignored, and leaves out songs already in the library. **In development builds, with a
  songbook on the computer, the find box looks in the songbooks too**, on a thread of its own
  (results come as they are ready, even while the library is still searching): after the church's
  own songs, under a quiet heading "From Worship Leader App", up to as many as the church's own
  leave room for among six songs, and always two, the operator's and the church's languages
  first. Each has its title, its first line as its slide shows it, its songbook's language
  ("Song · Español") and a note mark in a quieter ink than the library's lilac. Return or a
  click shows it in the slides area, from one of two places kept for it (never the one on
  screen, so the screens keep what they show), its first slide picked, with "Worship Leader
  App" by its title and its own tools (Add to the playlist in front, Edit Words, and a menu
  with Edit); it goes on screen like any song, and **looking at it or putting it on screen adds
  nothing to the library**. A song **joins the library** (a library
  named Worship Leader App, made the first time) as an ordinary song, marked with where it came
  from, when it is added to a playlist (Command-Return in the find box, Add on its bar), dragged
  from the find box into a playlist or a library, or edited (Edit Words, its key, or Edit on its
  bar): the song filed then takes the place of the one looked at, and a notice says where it
  went; the monthly check updates it like any other (`sp catalog add` joins one too). From the
  command line its other-language versions can go under its words, group by group by the group's name,
  and the groups with no partner are listed (a group only the other language has is left out).
  The source gives songs no number or id, so a song's key is its language, its title folded for
  searching and eight letters of its first section's words. The songs are untrusted files: the zip
  is bounded, a song file that isn't well-formed XML is left out and counted (one of the 924
  Ukrainian files), and a pack that would empty most of the catalog is not believed. About once a month,
  and never while anything is on screen, the app asks the source whether a language changed (with
  the ETag and Last-Modified of the last download, so no change means no download). Songs
  nobody has touched are brought up to date quietly; **a song the church changed in any way is
  never overwritten**: a newer version is offered (`sp catalog use-newer`, which Undo takes
  back, or `keep-mine`), with one notice for each check. A song the source drops stays in the
  library, noted as gone. Every catalog song carries the credit "From Worship Leader App" and the
  source's site. Downloading, checking and removing are done at the computer, not from the remote
  page. See [cli.md](cli.md#the-song-catalog) and [licences/song-catalog.md](licences/song-catalog.md).
- **Free songbooks shared by churches**, in every build: fifteen songbooks many people have put
  together over the years and share free on a public page (Russian: Песнь Возрождения 3300, 3055
  and 2001, Песнь Возрождения Совета Церквей 2006, Звуки неба 2010; Ukrainian: Євангельські Пісні,
  Пісні Спасенних, Псалмоспіви; Czech: Kancionály CB, Laudate, Vánoce; Slovak: Slovenské chvály;
  German: Gemeinschafts Lieder Buch; English: Christian Hymns, Worship Songs). **Free Songbooks…** in the library chooser or on the Mac’s File menu opens a window
  that lists them by language, the language SoftPresenter speaks and the computer's first (so a
  Czech, Slovak or German computer sees its songbooks after the English ones), each with its songs
  and download size, Install (with how far its download has got), or Remove once installed
  (asking first); under the list, that the songs belong to their writers and a church's licence
  (such as CCLI) covers showing them. The setup's Songs step lists them all too, in every build
  (under the song catalog's in a development build), those of the languages the church shows
  first, with the first songbook of each of those languages ticked and marked Recommended
  (Песнь Возрождения 3300 for Russian, Євангельські Пісні for Ukrainian); the step's key
  installs what is ticked at once, Skip nothing. The Free Songbooks window lists the church's
  languages first afterwards. A
  songbook is downloaded **only when chosen**, straight from the site of the page that shares
  it (SoftPresenter keeps no copy), over HTTPS only (redirects too), on a thread of its own, and
  installed only when it is byte for byte the file this version expects: a length other than the
  one expected is refused before it is read, nothing past it is read, and its SHA-256 is checked
  before anything is written; a file that has changed on the site is refused, saying a copy the
  church trusts can be brought in with Song Files…. Its songs then come in through the songbook
  songbook importer: a library named after the songbook, each song with its number
  before its title, a song the library has already (word for word, under the same title) not added
  twice. They come in once nothing is on screen, without choosing a song or closing anything; a
  notice says how many. Each song is marked with the songbook it came from, so an installed
  songbook isn't downloaded again (it says how to remove it first), and Remove takes back out, to
  the Trash, the songs nobody has changed (in the app, in their files, or with words still in Edit Words)
  and no playlist or other library uses (the rest stay as the church's own), and the songbook's library once empty; one of those songs on a slide or the
  Announcements layer comes off the screens, and the question says so first. `sp songbooks`, `sp songbook install
  NAME` and `sp songbook remove NAME --yes`; installing and removing are done at the computer, not
  from the remote page or by an AI assistant. See [cli.md](cli.md#free-songbooks) and
  [licences/free-songbooks.md](licences/free-songbooks.md).
- **Dropping files on the window** uses the same importer as the Import files button. The listed
  playlist or library gets the files. A playlist or library explicitly aimed at in the chooser
  takes the drop without changing the left column; a song pack still makes its own playlist.
  The chooser shows above the list while songs or presentations are held over the window (on a
  Mac, and where the system says where the pointer is), so they can be dropped on any of them.
  Drop pictures and videos directly on the media strip to add them to the bin, or on a slide in
  the editor to add them there. The target lights up as files are dragged; over the open
  playlist's row in the chooser, that row and the place in its list both do. On a Mac, the system's file chooser lets you choose a dropped
  file that macOS refused to open, such as a file dragged from a chat app's own folder.
  On macOS the window asks the system where the pointer is while files are over it
  (redrawing at most 30 times a second, for at most a minute of one drag), as the window
  library doesn't say. On a Linux Wayland desktop (Ubuntu's default) the window library says
  nothing of dragged files at all, so SoftPresenter hears of them itself, through the
  clipboard its windows share there: files dragged from the file manager, or from any program that hands
  over a list of files, come in there too, and as Wayland says where the pointer is all through
  the drag, they land where the pointer is as on a Mac (seen at display scales of 1 and
  1.5). What was dragged that isn't a file on the computer (a web address, a file on
  another computer) is left out, and the log says how many. On Windows and on Linux under X11
  the window can't tell where the pointer is, so nothing can be aimed at: pictures and videos
  dropped alone go into the media bin (onto the slide in the editor), and the media strip lights
  up for them; anything else goes to the listed playlist or library.
  Sections are found from lines naming them ("Verse 1", "Chorus:", "Bridge", "Куплет 1",
  "Припев", "Приспів", German's "Strophe 1", "Vers 2", "Refrain", "Brücke", "Vorspiel",
  "Zwischenspiel", "Schluss"…; a German name that is also a word starts a part only alone or
  with a number); slides break at blank lines, and more than four lines without one are
  shared out evenly (eight lines make two slides of four). A song the library already has,
  word for word under the same title, isn't added twice.
- The left column lists one thing at a time, a playlist or a library, and says which in a small
  label at its top (with an Import files button). Under the label is the
  name of what is listed (a long one ends in …, and shows whole on hover); a click on it opens
  the **chooser**, which puts the list away and
  shows the playlists first (each with how many items it has), then the
  libraries under a line (All Presentations, then libraries of your own such as Christmas or
  Youth). Drag a playlist or library up or down among its own rows. All Presentations stays
  above the libraries. The order is saved and the phone page shows the same order. Below them,
  **Add Songs** has two keys, **Import Folder…** and **Free Songbooks…**. The playlist or
  library that is open has a lighter row, a heavier name and a tick. + beside the playlists or
  libraries makes a new one. A row's ⋯ (or a right-click, or a double click for Rename) renames,
  exports or deletes it where it is. The playlist in front stays in front with its open item
  (deleting the one in front opens the one before it). Choosing puts the list back, and so
  does Escape, which then clears nothing on the screens. A library lists its songs, each with
  how many slides it has (and, in All Presentations, the library it is in); at the foot are
  **Show** (**All, Songs, Other**: one kind listed alone, offered only where the library has both
  songs and presentations that aren't songs, and for the run only), the order they
  are listed in (**As listed, A–Z, Longest**, kept between runs; As listed is the library's own
  order, a songbook's by number; A–Z goes by each alphabet's own order, Ё with Е, Ґ after Г, Є
  after Е, І and Ї after И, Ñ after N, a letter with an accent with the same letter without),
  **New Song** and **New Slides**, and a filter. The filter, the find box and `sp search` compare words folded:
  case, ё and е, accents and punctuation make no difference (jesus finds Jesús, еще finds ещё),
  while й, ї, є, і and ґ stay letters of their own. In the find box, a hymn number (the number a
  song's title starts with) lists that song first, then those whose numbers begin with it. The filter of a library and the find box look for
  every word typed, in any order, in a song's title and its words, over the end of a line too, and so
  do the pickers of one song (A Presentation, Fill from the Library, Real song), with a line of its words;
  the filter lists those found by their titles first, then those found by their words, whose line shows
  with the pointer on them. In a playlist the filter looks at the items' titles only. **A number typed finds that hymn first**
  (only digits, with a "." or ")" after them allowed): a song's number is the one its title
  starts with ("105. The first Noel", "105 The first Noel": digits, then ".", ")", "-", ":" or a
  space; never its CCLI number). The filter, the find box, a placeholder's Fill from the
  Library and `sp search` list the songs of that number first, then the songs whose number
  begins with it in number order (typed 10: 10, then 100 to 109, then 1000…), then the other
  matches as for any words; of two songs with the same number (two hymnals), the one in the
  library shown comes first. A
  song's ⋯, or a right-click, opens its menu. While songs from the list are dragged the chooser
  shows above it, so they can be dropped on a playlist or a library (a result dragged from the
  find box goes only into the list shown, with no chooser); a new song made while a library
  is shown goes into it, and one made while a playlist is shown into the playlist too. Which
  of the two the column was left listing is kept between runs.
  A song file of the library that can't be read at start (cut short, from a newer version, a
  cloud file not on the computer, or with no slides) is never left out: it is listed after the
  songs (in All Presentations, and in a library that has it), faint and marked **can't be read**, with
  its title when its file still says one; pointing at it says why, and so does a click, in a
  cue. It can't be opened or dragged. A notice at start names the first five with why, and the
  log names each file. Its id (from its file's name) is kept: a song file with the same id
  brought in again is refused as being in the library already (a song pack's is skipped as here
  already), and nothing is ever written over its file (a save that would, the built-in sample's
  say, is refused with a notice). A song of the same title from another kind of file (words, a document) still
  comes in, as a song of its own.
- A playlist lists its items in running order: each with its number, its title, a small mark
  for a Bible passage, a picture or video, a media playlist or a placeholder, an orange number on
  the one on screen (whose row is brought into view when it goes on screen), and ⋯ for its
  menu. A title in the left column's lists takes up to two lines (42 high for one, 48 for two), broken
  where the heavier chosen face breaks it so choosing a row moves nothing, and ends in … if it is
  still too long, when the row's hover text gives it whole; a tag after it (the library's name in
  All Songs) never shortens it: it follows the last line, takes a line of its own, or goes into
  the hover text. The ⋯ is always there, 4 from the row's end. Headers are small capital lines,
  with a ⋯ too. An item has **one menu**, the same from
  its row's ⋯, a right-click on the row, and the ⋯ (or a right-click) on its title bar over the
  slides: Add Slide and Presentation ▸ (its own menu) for a song or other presentation; Play on Announcements Layer
  for a picture, a video or a media playlist, then Show in Finder (Show in Folder) for a picture or a video; Fill from the Library for a placeholder, Open on the
  Bible Page for a passage, Rename for a header or a placeholder; the Version section once a
  theme has a version; Move Up, Move Down and Remove from Playlist; and for a song, Delete Song
  from Library… last. Items
  can be dragged into a new order; Escape stops a drag, leaving them where they were. A click
  on a row only **opens** the item: it becomes the open one and the slides scroll to it; the
  screens don't change, and a Bible passage no longer
  takes the window to the Bible page (Open on the Bible Page, in its menu, does, opening it as the
  page opens any passage). A passage kept in a playlist runs as its own slides, so Next goes on
  into the next item after its last. A click on a
  header scrolls the slides to it. **Add to playlist**, at the foot, adds a song, a header, a
  placeholder, a picture or video, a media playlist or (once VoxLive is connected) the VoxLive
  item after the open item, and opens the Bible page for a passage; under it is the filter.
  **Adding is the same everywhere:** Add to playlist, a song's Add to the playlist in front,
  the find box's Command-Return and the Bible page's + Add put what they add just after the
  open item (at the end with none open), and it becomes the open item; another playlist takes
  it at its end. **A song sung again** (at the start and again at the end) can be in a playlist
  twice, or more, each at its own place, and each is an item of its own: opened, gone through
  with Next and Previous (Next at the end of the first goes on to the item after it, not to the
  second copy), set to a theme version, moved and taken out by itself. The slide on screen is
  from one of them: only that one's number is orange and its tiles lit (the one it was put on
  screen from, else the open one, else the first), and a click on the other copy's slide puts it
  on screen from there. A Bible passage read again is the same. A song's pickers mark the songs
  the playlist has already ("In this playlist" at the right of the song, in Add to playlist ▸ A
  Presentation and Fill from the Library; "· in it already" after a playlist's name in Add to Playlist ▸), and
  adding one again puts it in again, with a quiet entry in the notices, so a second click by
  mistake is noticed (Remove from Playlist takes it out): "Added Two to Sunday again.". Nothing else is said
  for what was added where it is seen; an entry in the notices says where it went only when that
  is out of sight (another playlist, or the playlist in front while a library, the chooser or
  the Bible page is showing): "Added Harbour Lights to Evening.", "Added 2 presentations to Evening.".
  Files dropped together that are the same song go in once.
- **The media panel** under the slides stays put while they scroll. It starts with **one row
  of keys**: the key that says which media the strip shows (**All Media**, or the chosen media
  playlist's name; it is as wide as the longest of those names, so nothing beside it moves),
  **Hide** (it says **Show** while the strip is hidden: the row stays, the tiles go), then at
  the right **Undo** and **Redo**, **Transitions** and **View**. Transitions has three headed
  parts, the choice in use of each ticked: *Slides go on with* (Cut, Dissolve, Another…, which
  opens every other transition with its direction and time, and reads "Wipe, and Others…" while
  another kind is in use), *Media goes on with* (Cut; Dissolve, 0.4 s; Dissolve, 1 s; Fade,
  1 s: how one picture or video gives way to the next; a look kept from before that is none of
  the four stays in force, with none ticked) and *At the end of a song, Next* (Goes On to the
  Next Song, or Stays on the Last Slide: Continuous on and off). View has *Show the slides as*
  (Pictures, Words Only, A Table) and *Size* (Small, Medium, Large: tiles at least 150, 210 or
  280 wide, as many in a row as fit, never fewer than two; a size kept from before the steps
  stays, and ticks the nearest). The theme version switch is no longer in the window: a version
  still comes on with a playlist item set to it, and `sp version use` and `sp version off`
  switch one by hand. Under the row is the media strip: the pictures and videos with their
  names, each
  with ⋯ for its menu, a video with its length in a small dark chip at the lower right of its
  picture, after a play mark, and the repeat mark after it when the video starts again at its
  end ("▶ 0:36", or "1:02:09" from an hour on; a picture has nothing there; a video's tile in a
  playlist has the length alone); the one showing is ringed in orange, and only orange
  while it is also picked out. After the last tile, in All Media and in a media playlist's view,
  is the **Add tile**: an empty frame the size of a picture with a thin plus and ADD under it,
  faint until the pointer is over it; a click opens the window for choosing pictures and
  videos, it has no number and isn't counted or dragged. A tile drags to a new place in the strip, in All Media as in a
  media playlist put together by hand: the tile goes faint, an ink line shows the side of the
  tile it will land beside, no tile moves until it is let go, and what is on screen stays on
  screen with its ring. The tiles are in rows: each keeps its size (128 by 72 and its name, 10
  apart) and they wrap from the left, the right edge ragged, never stretched. The section shows
  one whole row and part of the next, which says there is more, and scrolls up and down by the
  wheel or a swipe, with no scroll bar; its top edge is a grip (a short bar shows under the
  pointer) that gives it a row more or a row fewer when dragged, a whole row at a time, up to
  three rows and a half, remembered on this computer; it never shows more rows than leave the
  slides about two rows' room (224), so in a small window the grip offers fewer and
  a taller choice is shown as what fits (at 1100 by 700, two and a half). At a row's end the same place can be
  shown after the last tile of one row or before the first of the next: the ink line is on
  whichever tile the pointer is over, and the section scrolls while a tile is held near its
  top or bottom edge; the ⋯
  menu's Move Earlier and Move Later move it one place (greyed at either end, and in a media
  playlist that follows a folder, where they say under the pointer "This playlist follows a
  folder; its order is the folder's."), and `sp media move` does the same. All Media's order is the bin's own, kept for the next start, and the one `sp media` and
  the phone list. The slides fade into the panel
  just above it. In a narrow window the row leaves out Undo and Redo rather than squeeze them
  (they are in the Edit menu too), and then the first key narrows, its name cut short with "…".
  Add Slide is in a song's ⋯
  menu on its bar, and in the File menu.
- **Media from a stick is copied into the library.** A picture or video added from a USB stick, an outside
  disk, a memory card or a share on the network is copied into the library's Media folder by itself, so it
  still shows when the drive is gone. It can be shown at once from the drive; when the copy is whole the item
  takes it, with its name and settings as they were. Nothing is copied while a video or a live input is on a
  layer or screen; it goes on by itself afterwards, and after ten minutes of waiting a notice says to leave the
  drive in. The tile says "Copying to the library", or "Not copied
  yet" until its turn comes (one at a time), and when no more is to be copied the notices say so. A song,
  theme, prop or stage layout with the video in a box of its own goes on naming the file on the drive: the
  notices name it. A file on a disk built into the computer stays where it is, unless you choose
  **Copy into the Library** in the item's menu (`sp media copy ITEM`); on Windows only the disk Windows is on
  and the library's count as built in. The original is never changed, and no item leaves the bin: two with
  the same file have a copy each. A file added again from the same place is in the bin already, by its copy (or
  gives the item its picture back, if the copy is gone); one saved again there since comes in as a new item. Copies made by themselves leave 10 GB of the disk free, or a tenth of it if
  that is less (never under 2 GB); with less, a notice says so and the file is shown from its drive. More than 20
  GB at once is asked about first, in the notices: Copy or Leave Them There. If the drive is taken out part way,
  or stops answering, the notices say it, nothing half copied is left, and the copying goes on once the drive is
  back, also after a restart. Another drive of the same name with another file of that name isn't taken for it
  (by the file's size and time), nor is a file saved again while SoftPresenter was closed; the notices say so,
  and Copy into the Library takes the one there now. Files of a folder that a media playlist follows stay in
  that folder.
  (`library_copies.rs`; which drives count: `drives.rs`.)
- **Media whose file isn't there.** An item the media bin had when SoftPresenter last closed
  whose file can't be read at the start is never taken out of the bin (nor out of its file, at
  the next save): its tile shows, in place of its picture and in amber, **Missing** (the file isn't there:
  on a drive not plugged in, a share not reachable, a cloud file not on the computer, a library
  carried to another computer) or **Can't be read** (there, but no picture or video any more, or
  a video while FFmpeg isn't on the computer), and a **Locate…** key, also first in its ⋯ menu,
  which chooses where its file is now: the item keeps its id, so every slide and playlist that
  shows it goes on showing it, and the media playlists that named the old file name the new
  one (a file already in the bin, or one that is no picture or video, is refused). Pointing at
  it says why it can't be shown. It never goes on screen meanwhile: a click, a slide's media,
  `sp media show` (refused, saying why), the phone, a macro or an assistant leave the screens as
  they are, with a cue saying why, and a media playlist plays past it. A command (`sp playlist go`,
  `go --aim`, the phone's) is refused with why. With such an item open, or a media playlist with
  nothing to play, Next and Previous go on in the words on screen; with none on (or hidden), or
  at their end, they say why and the screens stay as they are. For a video input that isn't there
  they always say why, as it may come back. The Announcements layer
  refuses it the same way (`sp announce media` says why; a video input, which can't play there, too),
  and one put there before its file was
  found missing (a macro at the start) leaves the layer. One notice says how many
  items can't be shown, and is changed or taken back as that changes. A missing file is looked
  for every five seconds, on a thread of its own, and the item comes back by itself once the
  file is there again (a drive plugged back in); one that can't be read is read again when
  FFmpeg is ready. A picture added this run that can't be read, or a video whose file is gone,
  leaves the bin, saying so; a video that is there and can't be played stays, marked.
- **A picture's size has a bound** (`picture_reading.rs`). Its size is read from its first bytes, and
  one that would take more memory than the computer can spare is refused before any of it is
  unpacked; so is one of more than 2,000 megapixels. One picture may take half of a Mac's or a
  Windows computer's memory, and three quarters of a Linux computer's, where a very large one must
  also fit in the memory free just then. A notice says why and names a size that works. What counts is
  what unpacking takes: a large PNG is shrunk as it is read and takes little.
- **A PNG that ends too early is told of.** One whose file stops before the picture does, as when it
  wasn't copied whole, is named in the notices (several make one notice with how many), and where the
  part that is there can still be shown its tile says **Looks cut off**. Once the file is whole it is
  read again by itself. Of other kinds, such as JPEG, the file doesn't say, so nothing is said.
- **Videos are checked as they are added** (`media_check.rs`, with `sp_video::check`), whichever
  way they come in: the bin, a followed folder, a song pack or bundle, `sp media add`, or a box
  on a slide, theme, prop or stage layout. A thread of its own decodes a first picture, and the
  start of the sound, the way the video would be played. One that can't be played on this
  computer is told of at once in the notices, by name and with why, and its tile says **Can't
  play here** (or **Needs FFmpeg**, **No picture in it**, or **Not allowed** for a file the app may
  not open) with Locate… in its ⋯ menu. Asked for again, a picture or video that is refused is looked at
  again, as another may have been saved under its name. Its file and its place in the bin are
  kept, as another computer may play it. One whose sound can't be
  played here says **No sound here**, with a notice. While nothing is on the screens it is also
  measured how fast the video decodes, with the decoder playing would use: only when two readings
  half a minute apart are both slower than it plays, with the computer otherwise calm, does its
  tile say **May stutter**, and no notice is given. On Windows, which doesn't say how busy it is,
  nothing is said of speed. A video that did fall behind while it was shown is marked **May stutter** too,
  until it is shown again and keeps up. Both can still be shown. A file that is away is
  never told of as one that can't play; it is looked at again. Nor is one **still being copied**: while
  another program has the file to itself, while it goes on changing and until it has been still for ten
  seconds, a video that has no picture yet says **Still being copied** on its tile and beside its name
  in `sp media`, and asked for on the screens it says so and changes nothing there. Its size and time
  alone are looked at every two seconds (up to five for a long copy); once the file is still for two
  seconds and it plays, its tile gets its picture by itself. A copy broken off, or one that stands still
  for longer than that, says **Can't play here**, until it goes on. Nor is one that FFmpeg says
  nothing against: a check that failed or took too long is made once more later, and at the next
  start. A video that plays for a while loses the mark of one that can't. While a video plays on the
  screens or an NDI source is up, videos just added wait to be checked, all but one that someone
  tries to show, and a playing video isn't said to fall behind for the time others are checked. The library's own videos
  are checked a few seconds after the start, one at a time, with rests, and only while nothing is
  on the screens; several bad ones make one notice with how many. What was found is kept on this
  computer only (`video-checks.json`, beside the log on a Mac), never with the library, and is
  found anew after the app, its FFmpeg or the graphics change; the same thing is never told twice
  of the same file. `sp media` says it beside the name.
- While the left column lists a playlist, the middle shows **the whole playlist as one scroll**,
  item after item, each under a bar with its name that stays at the top while its slides
  scroll under it. Under the last item there is room, as tall as the view less that item, so
  any item, even a short last one, can be scrolled to the top, and a click on it in the
  playlist brings it there as for any other; a faint line across starts that room, so the end
  reads as an end and not as slides still to come. The open item's bar has a dot; a song's bar carries its tools (details,
  Edit Words, arrangement, the theme version button once a theme has a version, notes, and
  ⋯ for the song's menu, Add Slide and its place in the playlist), and a song played in an arrangement has a row of pills under its bar and its
  slides in the order sung (see Arrangements above). Other items say what they are in a small label. A **Bible passage** kept
  in the playlist is shown as its slides, drawn by the Bible theme as the Bible page draws
  them; a click on one looks the passage up as the Bible page would and puts that verse on
  screen, and Next and Previous then go verse by verse. Clicking a slide of any item puts it
  on screen and makes that item the open one. The view goes to the slide that has just gone on
  screen, at once, keeping it clear of the bar at the top and of the fade at the bottom; it
  stays where it was scrolled otherwise. Only what is in view is drawn, so a playlist of
  thousands of slides scrolls like a short one, and each song's slides are drawn with that
  song's own theme. A song chosen that the playlist doesn't have (one
  found with the find box, or chosen with `sp select`) is shown by itself, with the left column back on a library.
- **The keys act on the open item.** While the open item is the one on screen, Next (Space,
  the right arrow) and Previous (the left arrow) step through it. Once ↑, ↓ or a click on a
  row has opened another item, the next Next or Previous starts that item at its first slide:
  a song or Bible passage goes on screen, a picture or video is shown, a media playlist plays.
  The same after a reading from the Bible page, or a song from a library, has been shown and
  cleared; while one of those is still on screen (a reading put up by `sp`, a page or an assistant
  too, with the window in any view), Next and Previous go on with it, so it can be
  finished while the next item waits (Enter starts it), and Next at its last slide starts the
  item opened (Previous at its first slide stays). Next always moves what the audience sees;
  opening an item only lines it up. A picture, video or media playlist opened that is on
  screen already isn't started again: with words on screen, Next and Previous go on with them, and
  with no slide on, to the song or passage after it or before it (with Continuous off they stay).
  After Hide the Words over a picture, Next shows the song's next slide with its words.
  Words cleared while it is up, for an instrumental, are gone on with first, until
  their last slide (Previous: their first); then it is on from the later of the two in the playlist
  (Previous: the earlier). So it is once the video has ended or Clear Media took it off: it isn't
  started again, also when its row has been opened again, which only lines it up; Enter or a click
  on its tile starts it. Clear All forgets them.
  It stays on behind the words. (For one on the Announcements layer they still start it, which
  changes nothing.)
  ↑ and ↓ open the item above or below (passing over headers), and say so at either end;
  Enter puts the open item on screen from its first slide (with a library listed, the song
  chosen). With Continuous on (Transitions › At the end of a song, Next: Goes On to the Next
  Song), Next at the end of a song goes on into the next song or **Bible
  passage**, passing over headers, placeholders, pictures and videos, and Previous at a song's
  first slide goes back into the last slide of the one before; at either end of the playlist,
  or with Continuous off, nothing changes and nothing is said: reaching an end needs no notice (the
  same for ↑ and ↓ at the ends of the playlist, the song list and a passage's verses, and a verse
  longer at either end of a book). The menu
  bar's Next Slide and Previous Slide, and `sp next` and `sp previous`, do the same; a slide
  that goes on by itself goes on into the next song or passage only with Continuous on. A
  page or script that keeps its own open item names it each time (`sp next --aim 3`,
  `sp go --aim 3 2`): the step is worked out from that item, with nothing picked, and the
  window's open item, picks and chosen song stay as they are. Each playlist item has an id of
  its own (`uid`, in `sp playlist --json` and in what a page is sent) that stays with it when
  the items are moved, when the playlist is saved and when the app opens again, and `--aim`
  takes it in place of the item's number, so a page's open item follows a reorder exactly.
  `sp songs --json` gives each song's stable id (which `go`, `slides` and `slide` take in
  place of its title), and each screen says whether it is an audience or a stage screen.
- **A slide picked waits for Enter.** What the find box opens with Return has a slide picked
  (a song's first slide as sung, or the slide whose words were found; a Bible passage's first
  verse: a single verse, typed as a reference or found by its words, is the passage, and with a
  slide a verse its slides are its whole chapter's, so after Enter Next goes on through the
  chapter after it; Command-Return keeps the verse alone), and so does a passage looked up with
  Return in the reference field. In the Bible view, on the page and under Slides alike, ↓ is as
  → and ↑ as ←: with nothing on screen they move the pick to the verse after or before
  (brought into sight; the passage's first when none is picked), putting nothing on; with
  something on screen they go on with it, as → and ← do, and Enter takes the pick. The slide
  picked has a 2-point ink ring and its strip in ink (in Words Only or a table, its row has the chosen grey and a fine dim ring inside); never
  orange, which is only for what is on screen, nor the blue of slides picked out to change several;
  it is brought into view, and the keyboard is the show's again. Enter puts it on screen;
  then Space, → and ← go on from it as from any slide. With nothing on screen, Space puts the
  picked slide on too, and → and ← move the pick to the next or previous slide (in the order
  sung) without putting anything on, so a reading can be looked up and the right verse picked
  by the arrows. With something on screen, Space, → and ← go on with that (a song can be run to
  its end with the reading picked), and Enter takes the pick. A click on a slide takes over from the pick, and the pick goes once a slide of its
  passage or song goes on screen, or another song, passage or view is opened. In the Bible
  view, with nothing on screen and nothing picked, the arrows never put anything on: after a
  verse was on screen and the slides were cleared (the verse outlined grey), → and ← pick the
  verse after or before it, and ↓ and ↑ the verse below or above; with no verse of the passage
  cleared (a song's slide cleared, or the pick gone with another view), they pick the passage's
  first verse. → and ← go by what they are set to in Settings › Keys: set to Previous, → picks
  back. Enter then puts the verse picked on screen. Space, Page Down and Page Up (what a clicker
  sends), and any other key set to Next or Previous, still go on from the verse cleared and put
  the next or previous one on. With no verse of the passage cleared (a passage looked up since,
  or a pick gone with another view), Space, Page Down and any key set to Next put the passage's
  first verse, the one looked up, on screen, never a verse at the place the slide cleared had in
  another passage; Page Up and any key set to Previous do nothing, as going back puts no new
  words on screen. The same passage made again or longer (a verse longer at either end, other options or
  translations, the same passage opened again) keeps the verse cleared, outlined, so Space goes
  on from it; another verse of the same chapter is another passage, and Space shows it. A passage looked up never moves a song's place: a song on its second chorus goes
  on to the verse after it. In the Bible view, Enter with nothing picked puts nothing on
  and says so in a notice. However slowly the window draws (an Intel Mac's
  takes some 60 ms a frame while a song's slide pictures are made), keys act in the order they
  were pressed, each on what the keys before it left: Return in the find box and a quick Enter
  after it put the slide picked on screen, ↓ and a quick Enter in the playlist start the item ↓
  opened, and letters typed straight after `/` go into the find box, never to the show.
- A playlist also holds **pictures and videos** from the media bin (the countdown video),
  **media playlists** (the announcement loop) and **placeholders** (a place kept for the sermon
  slides). A picture or video goes in from its right-click menu (Add to Playlist "Sunday"), by
  dragging it from the bin onto the items (between two, where the line shows) or onto a
  playlist's name in the chooser; a media playlist from the menu of the first key over the media (All Media), or either from Add
  to playlist; a placeholder from Add to playlist, named as it is made. In the slide area each is a bar with one tile: clicking a picture
  or video's tile shows it, a media playlist's plays it round and round; opening one from the
  list only scrolls to it, changing nothing on the screens (Next, Space or Enter then shows
  it), and Continuous passes over them. A placeholder is filled with a presentation chosen from a list (its tile's
  Choose a presentation…, or Fill from the Library in its right-click menu), or with a picture or video dropped
  on it. A song the playlist has elsewhere already goes in all the same (sung again): the one
  there stays where it is, and a quiet entry in the notices says so. One whose picture, video or media playlist has gone is kept and shown faint. A playlist
  holding any of these is saved as version 3 of the services file; one without is still written
  as version 2, which older SoftPresenters open.
- Songs, a playlist's items, slides and media items are picked out as in the Finder (Ctrl in
  place of Command on other computers): a click picks one (and opens it); Command-click adds or
  takes away one and is counted from after; Shift-click picks every row from the one last
  clicked to it, in place of what was picked, and Shift-↑ or Shift-↓ go on picking in the left
  column; Command-A picks everything the left column lists, with nothing being typed; dragging
  across the song list, or a box across the slides or between media items, picks everything it
  touches (picking a slide never puts it on screen). Picked rows have the lighter grey of what
  is chosen, never orange; the open item keeps its heavier name. A plain click on one of several
  picked lets the others go when the button comes up, so they can still be dragged together.
  Picked songs dragged out of the list go into a playlist or library together, in the list's
  order; several playlist items dragged move together, in their order, to the one ink line, and
  stay picked. Delete (or Backspace) acts on the list last clicked: in a playlist it takes the
  items picked (or the one open) out of it at once, asking nothing, as no song is deleted; any
  kind of item, the one on screen too, which stays on screen; only while the keyboard is the left
  column's (in the Service view, not on the Bible page, with the chooser put away). Nothing is said,
  as what went is there to see; Undo (Command-Z) puts them back where they were, picked out
  again; Remove from Playlist in an item's menu does the same, for all the items picked when it
  is one of them ("Remove 2 Items from Playlist"), and Move Up and Move Down move them all one
  place, together, in their order, staying picked ("Move 2 Up", "Move 2 Down"). Slides picked go at once too, asking
  nothing, in one step Undo takes back whole (they come back picked); only the slides picked in one song, the song of the slide
  picked last, never slides of another song. In a song list or a media strip, Delete asks
  first ("This can't be undone."), then deletes what is picked.
- Pictures and videos dropped on the media strip or chosen with its + go into the media bin. In All Media, click the dashed **Add** tile after the last item (as big as a picture,
  16 by 9) or drop files on it.
  A new video that is taller than it is wide (one filmed with a phone held upright) is shown whole, with
  black at its sides, or the backdrop or the theme's colour if there is one; a looping background is no
  exception. Every other video, and every picture, fills the screen. Scaling in the item's menu changes
  it. An item already in the bin keeps the scaling it has, but for a video filmed upright that 1.0.1 or
  before squashed to the screen's shape (on a Mac, laid on its side): it is shown whole, unless it was set
  to something else than Scale to Fill. A scaling chosen from now on stays.
  Files in the bin are kept between runs and can be shown behind the words. Delete, or Delete…
  on an item's right-click menu, takes it out of the bin after asking (the file stays where it is).
  The bin keeps a small copy of each picture for its thumbnail and the Program preview; the
  full-size picture is read when the item goes on screen (a few hundredths of a second, its
  small copy standing in meanwhile), or before, for the next item of a media playlist playing
  and the media of the slide Next would show, and only the last few are kept, so a big bin
  costs little memory. At the start the window does not wait for the bin, which fills in as its
  pictures are read (on Windows the window appears with its first picture in it, once the
  graphics are set up, not empty before that); a file that is gone or can't be read leaves the
  bin.
  Pictures can be PNG, JPEG, WebP, GIF, BMP, and on the Mac also HEIC (iPhone photos), TIFF,
  Photoshop, AVIF and JPEG 2000. A picture is never held at its full size: the bin's small copy
  is 960 pixels on its longer side, and a picture for the screens is 2560, or 3840 once a 4K
  screen has been opened (a smaller picture is never enlarged). On the Mac the system decodes
  straight to that size, so a 6000 x 4000 photo never takes a gigabyte while it loads; on other
  systems the full-size pixels are let go the moment the smaller copy is made. Photos are turned
  the way the camera held them. Videos play with their sound and loop: MP4, MOV and M4V
  (including HEVC and ProRes) through macOS's own player, and everything else (MKV, WebM, AVI,
  WMV, FLV, MPEG, TS and others, or an MP4 or MOV whose pictures or sound the Mac's player can't decode) through FFmpeg,
  played as it is, never converted first. FFmpeg comes inside the app (an LGPL build of FFmpeg
  9.0.2, with its licence and source in the app's Resources), so nothing needs installing; AV1
  is decoded by the video hardware where it can (Macs from M3 on), and otherwise on the processor
  by dav1d, which is built into the app's FFmpeg on the Mac, Windows and Linux (amd64). A video nothing on the
  computer can decode says so in the notices, and one the screens steadily fall behind on (for
  twenty seconds, fewer than two thirds of its pictures, or of 30 a second), or whose pictures come more
  than three seconds late for ten seconds on end, is named there once, with what to do. A video played by
  FFmpeg that is too slow for the computer falls further and further behind its sound: every picture is
  still given, and the sound isn't held for them. Only a Raspberry Pi as a Room box, whose display
  lends its memory for the pictures, keeps them with their sound: it leaves late ones out, and starts
  FFmpeg again decoding lighter when it can't keep up. On Windows every video plays
  through FFmpeg, whose LGPL build (`ffmpeg.exe`, `ffprobe.exe`) sits beside the program in the
  zip `scripts/windows-package.sh` makes. Its home, though, is the user's own
  `%LOCALAPPDATA%\SoftPresenter\ffmpeg`, so it never matters where `SoftPresenter.exe` is (a
  tester ran it on its own from the Desktop, and no video played): at every start, on a thread
  of its own, the app checks that folder holds its own FFmpeg 9.0.2 (the SHA-256 of
  `ffmpeg.exe` and `ffprobe.exe`); where it doesn't, it copies the two programs there from
  beside the program when they are the app's own (with FFmpeg's licence and the note of its
  source from `Licences`), with no network; or else fetches the same build, the zip the
  project's release `ffmpeg-windows-9.0.2-3` publishes, refused unless it has the size and
  SHA-256 the app was built with, of which only its five files are unpacked. Once checked, that
  folder is where FFmpeg is looked for first; then beside the program, then the search path.
  Nothing is ever written beside the program. An older FFmpeg in that folder that is in use just
  then (a video plays, or a second copy of the app runs) is never deleted: it stays and plays
  videos, and one fetched waits beside it in `ffmpeg.next` and goes in its place without being
  fetched again, tried every half minute for five minutes and then at each start. The log says "FFmpeg installed at … (copied from
  the package | fetched | fetched at an earlier start)", or that the older one is in use, and which FFmpeg is used. A video added or played while FFmpeg is
  missing starts a fetch too; the notices say "Getting FFmpeg for videos (25 MB)…", then
  "FFmpeg is ready: videos play again" (or why not), and a video added meanwhile goes in the
  media bin once FFmpeg is ready, and the media on screen plays. One at a time; after a failed
  fetch another is made only when a video is added or at the next start. A test copy never
  copies or fetches (`SOFTPRESENTER_FFMPEG_FETCH_URL` points one at a server on its own
  computer). Every video plays through FFmpeg on Linux too, through the LGPL FFmpeg the `.deb`
  package (`scripts/linux-deb.sh`) puts beside the program in `/usr/lib/softpresenter`, used in
  place of any FFmpeg the system has. FFmpeg decodes on the graphics chip where the codec
  allows: the Mac's video hardware, or Direct3D 11's video decoder on Windows. On Linux it uses
  the decoder of the graphics that draw the app (NVIDIA's through CUDA; Intel's and AMD's
  through VA-API, on that chip's own render node) for videos larger than 1080p, and for AV1; 1080p and smaller, and stills, are decoded on the
  processor, which on the Linux test PC costs less there; software graphics and other makers'
  chips decode everything on the processor; the log says at start which was chosen. A video
  it can't decode that way (no graphics driver, say) plays with FFmpeg's own decoder on the
  processor, and the log says so; once FFmpeg's own decoder has given its first picture, later
  videos (and stills) of the same codec and size go to the processor at once while the app
  runs, and the log says why; on Linux, a decoder whose device isn't there (no driver, no
  render node it may open) isn't asked for again by any video while the app runs, and one whose
  device couldn't be made this time (NVIDIA's memory full, say) is asked for again by the next
  video, and given up only after three such failures in a row. Once FFmpeg has said it went on without
  Linux's chip decoder for a video, that video's later runs are started on the processor, with
  the processor's decoding threads. With the patched FFmpeg build on Windows, limited-range videos decoded on
  the graphics chip and sent as NV12 planes are also shrunk there when larger than
  1920 × 1080. If the scaler fails at startup, FFmpeg switches back to shrinking that
  file on the processor. A moment after each video's first picture, the log says how FFmpeg decoded it,
  as far as FFmpeg shows it: on the processor, as FFmpeg has no decoder on the chip for its
  codec; on the processor, as FFmpeg said the chip's decoder couldn't take it (with FFmpeg's
  words); or that the chip was asked and FFmpeg reported no fallback (FFmpeg doesn't report
  every video it decodes on the processor). On Linux, HEVC playback uses DRM hardware decoding
  when the FFmpeg in use lists DRM and the system exposes an HEVC decoder, as on a Raspberry Pi
  5 with Raspberry Pi OS's FFmpeg. If hardware decoding gives no first picture, playback retries
  from the same point in software. A successful retry disables DRM until SoftPresenter restarts
  and says so in the log. Set `SOFTPRESENTER_VIDEO_HWACCEL=off` to use software decoding from the
  start. A seek to where a video already is (less than a picture away) goes on without starting
  FFmpeg again. Every start of FFmpeg after a video's
  first is said in the log with what asked for it (a seek, looping turned on or off, a new end
  point, Play after the end, the chip's decoder failing, its pictures running out while it
  loops, or a looping video's run reaching its end), up to twenty for a video. A looping video
  goes round from its very first picture: FFmpeg takes it round by itself only on a run from
  its start, so one from part way in (looping turned on while it plays, a seek) plays to its
  end and its next pass is started from the start; so is every pass of a video whose sound
  outlasts its pictures (but is less than twice as long, and the pictures last a second or
  more), its sound cut at the pictures' end so the two start each pass together. When FFmpeg
  takes a looping video round by itself, its sound (between half and twice as long as its
  pictures, the pictures lasting a second or more) is read pass by pass beside it: each pass
  decoded from the start, cut at the pictures' length, a shorter sound followed by silence up to
  it (a pass of up to about 5 s is decoded once and played again for every pass after the first,
  with no FFmpeg started for each, unless that first decoding came short of the file's sound or
  its FFmpeg didn't end well), so each pass of the sound starts where its pictures' pass
  does (FFmpeg taking the sound
  round by itself, a 29.97 fps clip's sound came 10 ms earlier every pass). When FFmpeg can't be
  started for a pass, that pass is silent and FFmpeg is tried again (after a quarter of a second,
  the wait doubling up to 4 s), the log saying so once and again when it starts: the sound comes
  back at the pass after, still in step. A sound twice as long as the pictures or more, or less
  than half as long, goes round by itself. Silence played after
  a video's sound has started because FFmpeg's sound hadn't come is made up for: as much of what
  comes after is skipped, so the sound is back in step with the pictures. A sound decoded from
  its file's start keeps its first packet: in Matroska and WebM files, AAC and Opus sound came
  20 to 23 ms ahead of the pictures, its first packet (timed before 0) dropped. Its time goes
  round where its pictures do. Should FFmpeg stop part way through a video, looping or not, it is
  started again from there, pictures and sound together. The last picture's stand while such a pass is started counts as
  repeated pictures in the log's `[video]` line, as a stand inside FFmpeg's own loop does, and
  as the one does while a Mac's own player goes back to a looping video's start (the stand as a
  video with a start point goes round to it doesn't yet).
  A video FFmpeg plays behind the words, in a slide box or on the Announcements layer can come
  as planes (brightness, and colour at a quarter of the pixels). When FFmpeg is asked to decode
  on the graphics chip it hands over two planes (NV12). When it runs without the chip's decoder,
  as on Linux up to 1080p, it keeps the three separate planes of 8-bit video in YUV420P or
  YUVJ420P.
  The GPU turns either layout into
  colours in the standard and range the video names (BT.601 and limited range where it names
  none, as FFmpeg takes it), and about three eighths as many bytes cross from FFmpeg to the app
  as for RGBA. A video with clear parts, of RGB pixels, or with colour at more than a quarter
  of the pixels comes as RGBA, converted by FFmpeg, as before. Screens, previews and thumbnails
  share the picture the GPU makes from a box video's planes. Nothing waits for FFmpeg: a video
  it plays is opened on a thread of the video's own, which asks FFmpeg what the video is,
  opens the sound output and starts FFmpeg (once, for opening, looping and playing), and carries out what is asked of
  the video after; so on a computer where starting a program takes seconds (a virus scanner
  reading it, a processor kept busy by something else) the operator's window and `sp` go on at
  once, and `sp media show` answers at once. What FFmpeg said a video is, is remembered while
  the app runs (256 files, each by its path, length and time of change; never written down): a
  video played again, its still and its length ask FFmpeg's `ffprobe` once until the file
  changes, and once when two of them ask at the same moment (a video added to the media bin and
  shown at once: the player waits for the answer its still's reader is asking for, five seconds
  at most, instead of starting `ffprobe` a second time). So the first show of a video the bin
  has listed asks nothing; the log's `[video] opened …` line says `(remembered)`, or `(asked
  once, with another reader of the file)`. Each time FFmpeg starts (as a video opens, after a seek, or going round between two
  points), the video's sound waits, silent, for its first picture, two seconds at most: the clock
  both go by starts with that picture put out for the screens, so the pictures after it each wait
  for their time instead of going out together, most of them never shown. FFmpeg decodes
  the sound at the sound output's own sample rate, so it keeps in step with the pictures
  on computers whose sound output runs at 44.1 kHz or another rate. What plays through the app's
  own sound output (audio, live NDI sound, and the videos FFmpeg plays) follows the computer's:
  when another is chosen, or the one in use goes away, the sound goes on through the present one
  (`Keeper` in `sound.rs`), a video's still with its pictures. Until the first
  picture of a video behind the words
  has come, the screens keep what they showed, the video that played before still playing; then
  they go to the new one by the media's transition. They keep it for ten seconds at most: a
  video whose first picture hasn't come by then is named in the notices (on a Mac, which may be
  asking whether SoftPresenter can open the video's folder, the notice says so), the screens go on
  without it (to its still, if it has one), and its pictures go on screen if they come later,
  which takes the notice back; so does showing something else on the layer, or clearing it,
  after which it would no longer show. A media playlist playing goes on to its next item
  instead (see Play, in a media playlist's own view). A file FFmpeg can't play says so in the
  notices a moment after it was shown. A video the Mac's player plays
  behind the words goes to the screens as the decoder's own picture memory, with no copy through
  the processor (a video whose format can carry clear parts, and a video in a box on a slide or
  on the Announcements layer, are still copied).
  In the preview block, a video on screen has its row under the slide's number and name: Play
  or Pause; a groove with a fader cap to click or drag through (the time a click goes to shows
  over it; from the press the cap is under the pointer and follows it, and the video goes where
  it is let go), hatched before the video's start point and after its end point; the time left,
  amber in the last 30 seconds and orange in the last 10 while it plays, unless it loops; and
  SOUND, its lamp lit while the sound plays. Under
  the row, the VIDEO bar has a lamp, green while it plays, what happens at the end (THEN STOPS,
  THEN CLEARS, LOOPS or THEN NEXT; nothing while a media playlist runs it) and CONTROLS, which
  opens a box under it, always at its full height, and moves the layer keys down by that, with the
  preview and the bar where they were (what no longer fits is scrolled to: see The right column),
  in six rows (five while a media playlist runs it, without AT THE END; in a column narrower than
  the usual one, the captions of the rows of keys stand over them): FILE, its name; GONE and
  LENGTH, counted from the start point to the end point; AT THE END (STOP, CLEAR, LOOP, or NEXT,
  which does what the Next key would do as the video ends and takes the video off: with a song's
  slide over the video, the song goes on to its next slide; with the video's own item of the
  playlist open, or once Next or Previous went on from it to another item, it is only taken off,
  and nothing comes on after it by itself), done once as the video reaches its end, so one chosen
  after it has ended is for its
  next end; JUMP (START, −10 S, −1 S, +1 S, +10 S, never past the points; where the column is too
  narrow for that, the caption is JUMP, SECONDS and the keys say −10, −1, +1, +10); VOLUME, one level for
  every video on the media and Announcements layers (dimmed while the video's sound is off, and
  it still moves), the same as the Video sound row of
  Settings › Sound's Routing card (its lamp lit while a video plays, and the level, which can be
  set there with no video playing), and kept with the app's settings, so the next video plays at it
  too (a level a media list from before kept with one video is passed over); and, on one row,
  STARTS AT and ENDS AT, each over its time and followed by START HERE or END HERE, which make
  the place now where the video starts or ends every time it plays; and under them, only while
  either is set, THE WHOLE VIDEO AGAIN, which takes both away. A start past the video's last picture counts as none: it plays from its start. The box stays open or folded for the next video. The end action and the points
  are kept with the media item in `media.json`; a file written without them plays the whole
  video, as before. A video on the Announcements layer has the same keys
  there, acting on its own player; NEXT there stops, as STOP does (its bar says Then stops), so
  the show behind the layer isn't moved
  (while the layer is over the slides it covers the media, so its keys come first; once a slide
  has taken it off and only a lobby screen shows it, the media's video has them). A video input
  on the media layer has its own two rows there: its sound meter and the SOUND key, and the
  bar its stats hang from (with a test pattern on, only its SOUND key, at the row's end). The rows' room is
  always there, empty when nothing plays, so nothing under them moves. A tool
  tab that goes on below what shows fades out at
  its foot. A picture's or a video's
  menu (⋯, or a right-click) is under three headings. *Put it on screen*: Show, and Play on
  Announcements Layer. *Use it in*: Add to Playlist “<the one in front>”, Add to “<the open
  song>” as a Slide, and Media Playlists (the ones it is in, ticked). *This video* or *This
  picture*: Scaling (Scale to Fill, Scale to Fit, Stretch to Fill) and, for a video, At the End
  (Stop, Clear, Loop or Next, as under the playing video's CONTROLS: it is kept with the
  video and takes effect at once where it is playing). Then Move Earlier and Move Later, and
  last Delete… (from the bin, after asking). A video input's menu is its own (This video input:
  Change Input…, Sound, Rename… and Scaling; see Video inputs in the media bin, below).
  A media playlist's own view shows its items in the order it plays them; there an item's menu
  has **Remove from “<playlist>”** (Remove 2 Items from … with several picked) in place of
  Delete…, and Delete does the same: taken out of that playlist only, at once, staying in the
  bin and any other playlist; Undo puts them back where they were. There too, **Turn Off in
  “<playlist>”** keeps an item in the playlist and has the playlist pass over it when it plays
  (on the media layer and on the Announcements layer alike), and Turn On brings it back: its
  tile is dimmed and says OFF meanwhile. **Show For** gives a
  picture a time of its own in that playlist (3 to 60 seconds, or any up to an hour typed on the
  tile with **Another Time…**: Return keeps it, Escape leaves it, and 0 is the
  playlist's time; its tile says it), and a video one too: **To Its End** (as it comes), or a time from the same
  list, after which the playlist goes on, or at the video's end if that comes first, on the
  media layer and the Announcements layer alike (its tile then says the time before its
  length, "30 s · 1:12"; one video alone in a playlist still loops, and when another item is
  switched on its time starts then). A video's time is the time it plays: it starts at its
  first picture on the screens, so a video slow to open loses none of it; it stands still
  while the video is paused; and START under CONTROLS (or `sp video restart`) starts it
  again. When its time is up before its
  end, on the media layer, its sound stops at once and its last picture stays until the next
  item is ready. Its menu says the time
  counts while the playlist plays. Show For works on every item picked out with the one
  clicked that is of its kind, and in a playlist that follows a folder. A video's time is kept
  in `media.json` under a word of its own (`video_seconds`), so an older version reads the
  file and plays the video to its end. The
  playlist's own jobs are in the first key's menu while it is shown, under its name: **Play
  This Playlist**, which plays it round and round on the media layer, behind the words, even
  for a playlist that last played on the Announcements layer (one set to always play there plays
  there; **Stop This Playlist** while it
  does; greyed, with the reason, while nothing in it is on), Play on Announcements Layer,
  **Always Play on Announcements Layer** (see the Announcements layer), Add
  to Playlist, **Each Picture** (the playlist's time for all its pictures, 8 seconds until one
  is chosen; Another Time… types any number of seconds in the key), **Rename** (typed in the key itself: Return keeps it, Escape leaves it), Follow
  a Folder… or Stop Following the Folder, and Delete. The key says under the pointer which
  folder a playlist follows. While the playlist plays, on either layer, every picture's tile says the time it
  gets. A picture clicked on its own stays up, whatever its time: only a playlist playing goes
  on by itself, so a picture put behind a song's words never changes mid-song. A change made while the playlist plays
  counts from its next step: an item switched off while it is on screen has its time first,
  and stays up while no other item is on (one clicked while every item is off too); a video
  switched off while it hasn't started isn't counted toward a round in which nothing played. A
  build from before this reads the same file and plays every item for 8 seconds. Items are dragged into another order there, with the others
  picked out with them, an ink line showing where they go (dragged out of the strip they still
  go onto a slide). A playlist that follows a folder keeps the folder's files in name order (IMG_2 before IMG_10), so
  nothing is moved or taken out of it there. The first key of the row over the media shows All Media or one
  media playlist, and makes (New Media Playlist…, shown at once with its name ready to type),
  renames and deletes them. ("Playlist" alone is the running order.)
- **Video inputs in the media bin.** A video input is a live picture coming in: over NDI (a camera
  or a computer on the network), or from a camera or a capture device connected to this computer
  (see Cameras and capture cards, below). After
  the strip's last tile are two Add tiles: ADD MEDIA, which opens the file picker, and ADD VIDEO
  INPUT, a camera drawn in the same frame, which opens the window that chooses an input; the
  empty bin has an Add Video Input key beside its file picker. Neither tile has a number, can be
  dragged, or counts as media.
  - **The window** is 760 points wide and the same size whatever is found. The page behind it
    is dimmed and takes no clicks, as behind New Song. It has one grid of the
    inputs found, four across; more than two rows scroll. Each card is a key with the input's live
    picture (its light stream, sampled four times a second), its name beside a lamp that is red
    while it has a picture, and "NDI · " with its computer (a device of this computer: how it is
    connected). A card whose input has stopped
    sending is dark and says NO SIGNAL. A card already shown by a tile in the strip has a tick,
    and can still be picked. One click on a card makes its tile, named after the input ("Camera
    1"), scrolls the strip to it and closes the window. The cards' streams are received only
    while the window is open. A stream that only a card or an NDI tile shows has a picture taken
    from it four times a second; one in a slide or on the Media layer has every picture taken. SoftPresenter's own NDI screens are not listed. With nothing found
    it says "No video inputs yet" ("Looking for video inputs…" while it is still looking); without
    NDI it says so, with the Install NDI… key. Close, Cancel and Escape close it. The show runs
    on while it is open: a clicker's Page Down and Page Up, the Clear keys and the F rows do
    what they always do, from the home window and the screens' windows. In the home window,
    Escape, Return, Space, ← and → are the window's own, as under a menu; in a screen's window
    they run the show as always. Find (Command-F) and New Song
    (Command-N) do nothing until it is closed.
  - **An NDI input's tile** shows its live picture while the tile is in sight. Its badge, at the bottom
    left on a dark plate, has a red lamp and NDI, with "· muted" when its sound is off. With no
    picture the tile is dark and the badge says why (Not sending, NDI not installed, Looking…),
    and its hover says it comes back by itself. Its menu has, under This video input, Change
    Input… (the same window, titled with the tile's name, the card in use ringed in orange; if
    its input is gone a line at the top says so), Sound, Rename… (the name is typed under the
    picture) and Scaling. A tile's name follows a changed input only while it is still the old
    input's own name; a typed name is kept in `media.json`.
  - **An item saved with no input chosen** (older versions made these) still loads, with the name
    "NDI Source" (in the app's language; it still counts as no name of its own after the
    language is changed, so the tile takes its input's name once one is chosen). Its tile is
    dark and says No input chosen; a click opens the window to choose one, and puts nothing on
    screen. From a playlist, a macro or `sp` it is refused.
  - Click a tile to put its full-quality picture behind the words with the
  media transition. The Media layer keeps what it was showing (a video plays on) until the
  first full-quality picture comes, for up to two seconds; the tile's light picture is never
  shown on the screens. A playing media playlist receives its next NDI source ahead, picture and
  sound, so it goes on without connecting again, and uses Each Picture or the item's Show For
  time. Clear Media takes the source off. When a
  live source stops sending, its last picture holds for two seconds and fades, and the operator
  gets a notice. While only the media strip needs the sources found, the window looks for them
  once a second; four times a second while one is received.
- **Cameras and capture cards** (Windows and Mac; not Linux). A camera or a capture device that
  the system lists as a camera (a USB capture device, a webcam, a capture card with a camera
  driver) is a video input like an NDI source: the same window, tile, Media layer, playlists and
  Clear Media. It needs no NDI and nothing installed. DeckLink cards are not read this way (their
  inputs need the DeckLink software, and aren't built).
  - **In the window** its card comes after the network's, with its name and, under it, how it is
    connected and which device: "USB · USB Capture HDMI" (Card, Built in or Camera for the others).
    The devices are looked for once a second while the window is open or the media bin is visible, so
    one plugged in shows by itself. With NDI not installed they still show.
  - **When a device opens.** A camera or capture card opens while it is shown on a screen, in the
    Program preview or on a visible card in Add Video Input. A camera box on a live slide needs
    a screen or Program preview showing the Slide layer. The idle tile shows the device's name. A camera or
    capture card in a playing media playlist opens when its turn comes.
  - **Picture only.** A device's sound is not read or played (not built): the tile's badge has
    no "· muted", and the card's hover says its picture comes without its sound. The SOUND key
    and the menu's Sound do nothing for such an input.
  - **How it is read.** On Windows through Media Foundation, on a Mac through AVFoundation, on a
    thread of the device's own. Of a device's formats the largest picture up to 1920 × 1080 is taken (a
    larger one only if it has nothing else), then a smooth one (50 a second or more, else 24 or
    more), and of those an uncompressed one (YUY2, UYVY, NV12) before JPEG, which Windows then
    decodes. Windows delivers NV12 for the GPU to turn into colours. A Mac hands BGRA buffers
    to Metal without a CPU copy where possible and uses NV12 if Metal can't import them.
    If the device can only deliver RGB, the app copies those pixels.
  - **Why a tile is dark**, on its badge, with a sentence in its hover: Not connected (taken
    out, or not plugged in yet), No signal (open, with nothing coming), In use elsewhere (another
    program holds it), Not allowed (the hover says where to allow the camera: System Settings,
    Privacy & Security, Camera on a Mac; Settings, Privacy & security, Camera on Windows), or
    Can't be opened. For a device on the Media layer, the operator gets a notice with the reason
    and `sp media show` reports an opening failure. Cameras not allowed have one notice for all of them
    (below). The device stays selected and is tried again
    every second while it is needed. The notice goes away when the picture arrives or the device
    is no longer needed on the Media layer. A device taken out and plugged into another socket is still
    the tile's, by its name, unless two with that name are connected.
  - **On a Mac** the system asks once whether SoftPresenter may use the camera: the first time
    a device is opened (a camera's card in Add Video Input opens it) or added, never at start.
    The app says why in its Info.plist.
  - **Cameras not allowed.** Once refused, no app can bring the Mac's question up again; only the
    system's settings change the answer. So Add Video Input says it with an **Open Camera
    Settings** key, under the cards or, with none found, in their place, and one notice says the
    same with the same key: when a camera's tile is clicked, one is added, or a camera on the
    screens is refused. There is one notice however many cameras there are; cleared, it comes
    back only when a person tries a camera again. The refused camera's card says NOT ALLOWED.
    The key opens Privacy & Security, Camera on a Mac, and Privacy & security, Camera on Windows
    (where "Let desktop apps access your camera" decides). The answer is looked at again when the
    window comes to the front; allowed, the notice goes and the picture comes by itself, within
    about a second. macOS may want the app quit and opened again first: still refused after a
    visit to the settings, **Restart SoftPresenter** stands beside the key. With something on
    screen it names what is up and asks once (Clear and Restart, or Cancel). Nothing restarts by
    itself. Where whoever manages the Mac doesn't allow it, that is said, with no key; Windows
    gives the same error for both, so there the key is offered and its page says who decides. A
    page or an assistant is told to do it at the computer. Linux has no such question for
    SoftPresenter, and no cameras yet.
  - **The delay is measured.** While a device is on the Media layer the log has two lines every
    ten seconds, under "capture": how long its pictures took from the driver's stamp to the
    program and to be made ready, and how long from being taken to being handed to the screens'
    windows (mean, least, most, and how much of it passed before the screens' thread found the
    picture). A device's new picture wakes that thread, so it is drawn at once.
  - **A test copy and any quiet run list and open no real device** (a camera can see a room),
    unless `SOFTPRESENTER_CAPTURE_ALLOW` names it; `SOFTPRESENTER_PRETEND_CAPTURE` lists made-up
    ones.
- **NDI over Wi-Fi.** While an NDI output is on or an NDI video input is shown, SoftPresenter
  checks the computer's network connections once a minute. If Wi-Fi is in use, the notices list
  says how it can affect NDI video and when a cable can help.
- **A video input on screen** has the playing video's two rows under the preview, in the room
  that is always kept. The row is its sound meter and the SOUND key: a bar for the left channel
  over one for the right, each with its letter. The colours belong to the scale: green to 90%
  of a bar, amber to 59/60, red past it, and a channel's level only uncovers its bar from the
  left. The scale is decibels under full scale, from 60 under at the left end; amber starts 6
  under and red 1 under, so a full mix shows green with some amber, and red means a sample at
  the very top. A bar rises at once and falls back slowly. The meter is dark while the
  sound is off or there is no picture. Under it, the bar says LIVE with a red lamp (NO SIGNAL
  or GONE with a dark one), then "NDI · " and the computer, then STATS or HIDE. Opened, it
  shows Source (the full NDI name), Signal (the picture's size and how many a second, or why
  there is none), On screen (how long since its first picture, counting), Pictures (received and dropped, as NDI counts
  them), Sound (channels and rate) and VOLUME, the one level for all video. A row the stream
  hasn't filled is left out. The meter and the counting rows are read and drawn only while an
  input is on screen and the preview is in sight; the stream's numbers only while the box is
  open.
- **An NDI item's sound.** The live item's sound plays by default and fades when the item
  leaves the screen. It starts once 35 ms of it has come, and starts again so after it runs
  dry, so a packet up to that late makes no gap; it keeps at most 200 ms waiting (more only for
  a sender whose packets are long, which are never cut), dropping the oldest, so it stays close
  to the picture. Use the Sound button under Program, or Mute or Unmute in the item's ⋯ menu;
  a test pattern's line shows beside the Sound button while both are on. Each item remembers
  its setting. The phone remote's Sound button and `sp video mute on|off` also control the
  live item's sound. Thumbnails, boxes on slides and sources lined up in a playlist are silent.
- A picture or video is named by its file's name **without the ending** ("Evening Hills", not
  "Evening Hills.jpg"; the VIDEO badge and the row's mark say what kind it is): on its tile in
  the strip, in its row in a playlist and in the heading over it. Two files in the bin with the
  same name in two formats (Logo.png and Logo.jpg, any case) keep their endings, to be told
  apart. A name too long for its tile is one line ending in "…" (Room Out of Foc…), never cut
  inside an ending; the tile's hover text and every menu and sheet where a file is chosen give
  the whole file name.

![The media bin: three pictures and a video, the picture on screen outlined in red](images/media.png)

- A media playlist can **Follow a Folder**: the pictures and videos in it join the playlist (and
  the bin) as they appear, once each has been read, and one written over (such as a fresh
  announcements export) is read again. A video playing (on the media layer or the
  Announcements layer, looping or not) is not cut or started again: the new file is opened at
  once and takes over at the end of the pass under way, where the video would go round or
  end, so the loop carries on with the new pictures and no black picture between (a video
  one of several in a media playlist going round plays the new file next time round). One that
  leaves the folder leaves the playlist, and the bin too if the folder brought it in and nothing
  else uses it (another media playlist, a slide, a playlist of the service, a macro, or the
  screens, until it is taken off them); one added to the bin by hand stays. **A video swapped
  for one with another name** (a script putting the new one in and deleting the old, in either
  order) never leaves the screens blank, whether the playlist goes round on the media layer or
  the Announcements layer, or a video the folder brought in is shown on its own: a new file
  joins the playlist and plays when its turn comes (a video that was the playlist's only item
  gives way to it at the end of its pass), and when the file on screen leaves the folder the
  next item goes on, at the end of the pass if the video is still playing (through the same
  pictures, as above), otherwise at once. A file lined up to take over that hasn't given its
  first picture ten seconds after it was lined up (FFmpeg slow or stuck opening it) is named in
  the notices, and the video playing goes round again meanwhile (from its start, where it would
  have ended), so the screens stay on its last picture no longer than those ten seconds; the new file takes over at the
  end of a pass once it starts, and the notice goes then, or when another file is lined up in
  its place or the layer goes on to something else. With nothing left, the last picture stays up for 8
  seconds while the folder is looked at every second, and a new file that comes in that time
  takes over; only if none comes does the layer stop, and a notice says why. A file taken out
  just before its turn is passed over without a notice. A file that can't be
  read is tried again only once it changes (pictures this computer can't read, such as an iPhone's HEIC on
  Windows, are named in one notice with how many they are, which goes once they are put right), and a folder that can't be read (a drive not
  plugged in) leaves the playlist as it was. When its drive goes while its pictures go round, on
  either layer, the picture up stays, for as long as it takes (never a grey box with a cross; a picture
  goes on once it has been read, as any media playlist's does, or after ten seconds as the smaller copy the media
  bin keeps, with the whole picture as soon as it comes; one with no such copy is passed over, and named in a
  notice): the folder's files are marked
  Missing, one notice says how many, and once the drive is back they are read again, the notice goes and the
  round goes on. The folder is looked at every few seconds on a
  thread of its own. **Play**, in the playlist's own view, shows its items in turn on the
  media layer (each picture for its time, videos to their end or for a time of their own), round and round, until other
  media is put on or cleared. The tile on screen shows how long it has left before the next
  item, counting down by the second. The phone remote and `sp status` show that time too.
  A video of it that can't play, or whose first picture hasn't
  come ten seconds after it was shown, is passed over: once it has been up as long as a picture
  (its still, or nothing), the next item goes on, and the notices name it and the playlist,
  once however many rounds it doesn't play (taken back once it plays on a later turn). After a
  whole round in which nothing played, the playlist stops going round, on the last item, and a
  notice says none of its videos would play. A media playlist on the Announcements layer does
  the same, and there goes round again by itself once one of its files has been put right. On
  either layer a video that failed says so on its tile while it is up, and asking for it again
  has it tried anew (on the Announcements layer at once; the Media layer says first why it failed).
- **Announcements layer**: anything that loops can play on it, over the slides and media and
  under props and messages, until it is cleared. **Play on Announcements Layer** is in the
  right-click (and ⋯) menu of a song, a picture or video in the media bin, a picture, video or
  media playlist in a playlist, and in the menu of the first key over the media (All Media) for the media playlist shown. A
  song's slides go round by themselves (each for its Go to Next time, or 8 seconds), dissolving
  from one to the next, from the first; **Play on Announcements Layer from This Slide**, last in a
  slide's menu (`sp announce SONG --slide N`), starts at that slide, goes on by itself and comes
  round to the first. Next, the slide on screen and the song itself are as they were: it is
  stopped as any announcement is, by the Announce key, Clear Announcements, Clear All or a slide
  going on screen; a picture stays; a video loops (such as the church's one announcements
  video); a media playlist shows its pictures (each for its time: its own in the playlist, the
  playlist's, or 8 seconds) and videos (to their end, or for a time of their own) in turn, round and round, past the items
  switched off in it, and one video alone loops. To leave a song's slide out of the round
  without deleting it, Disable it; to change how long it is shown, set its Go to Next (with
  several slides picked, for all of them at once). A picture or video fills the screen as its
  media bin item is set to (Scale to Fill, Fit or Stretch), on black. Each screen's Look can
  show or hide the layer (a lobby screen can show only announcements); the Announce key (lit
  while it plays), Presentation › Clear Announcements and Clear All take it off; while it
  plays with no slide on screen, the readout under the preview names it (ANNOUNCEMENTS · its
  name), a video on it has the video keys under the preview (see the media bin), and the same
  menu item reads Stop Announcements. **A slide going on screen** (a song's, a Bible verse, a playlist
  item's: by a click, a key, Enter, `sp`, a macro or a slide's action) takes the announcements
  off every screen that shows slides, and they stay off until someone starts them again
  (Announce, a macro step, `sp announce`): clearing the slide doesn't bring them back. A lobby
  screen showing announcements and no slides keeps them going; with none, the layer stops. A
  picture or video on the media layer, a prop, a message or a timer leaves them on. The first
  time in a run, a notice says so. So a start-up macro's loop plays before the service and goes
  the moment the first song slide goes up. **The announcements play as announcements every
  time**: a picture, video or media playlist that belongs to them, clicked in the media strip or
  in a playlist (or started there by the keys), plays on the Announcements layer, not behind the
  words. It belongs when it is what plays there or last played there this run (on its own, or
  in the media playlist that did; still after a clear or a slide taking it off), when a macro's
  step plays it there (on its own, or a media playlist it is in, such as a start-up macro's
  loop), or when it is in the media playlist that follows the Canva Sync folder. One in a media
  playlist plays that playlist round, from it. A click on what the layer shows already changes
  nothing (a video isn't started again); one that a slide took off goes back over the slides.
  **Always Play on Announcements Layer**, a tick in a media playlist's own menu, has it play there
  however it is started: Play This Playlist, `sp media-playlist play`, a click on the playlist or
  the keys; a click on a picture or video in it while the strip shows it plays it there from that
  one. It is kept with the playlist (an older version
  passes over it), and the playlist says so in words before anybody clicks: over its tiles
  ("Clicks here play on the Announcements layer") and on its tile in the middle ("Plays on
  Announcements"). The same picture in All Media goes where it always went. A pack doesn't carry
  the tick. Switched off, clicks go behind the words again (while it still plays there they go on
  there, and so does its Play, until it has left the layer or a
  slide has taken it off all but a lobby screen). Switched on while it goes round behind
  the words, its next start takes the round to the Announcements layer; the picture behind stays. A video input in it always goes behind the words, and the
  line then says so. `sp media-playlist stop` ends its round there when none goes round behind the
  words. A phone's or browser's media strip says the same line and does the same, and so does its tile in the middle.
  While a picture or video plays there, it is ringed in orange in the media strip and its
  playlist item is lit, as on the media layer. The Play of a media playlist without the tick, `sp
  media show` and a macro's Show a Picture or Video step still put it behind the words.
- **Media slides**: drag pictures or videos from Media into a song's slides. Near a slide's
  edge (the outer 30% of its width among the tiles, of its height in the words and table
  views) and anywhere in the room between two slides, one ink bar in the gap (a line between
  two rows) shows where they will go, and nothing else lights up; each item makes a new slide
  there, in the group of the slide it lands beside, in the order shown in Media, and the new
  slides are ringed for a moment. In the room after a song's last slide they go at its end.
  On a slide's middle the slide is ringed and says "Behind this slide": the item goes behind
  that slide's words, as Media in the slide's menu does. A slide moved among the tiles shows
  its place with the same bar. A
  picture fills the slide, and a video's slide puts the video on screen as its Media item
  plays it, looping or not and fitted as it is set to there. Each slide made is labelled with
  the item's name in Media, without the file's ending. A slide that only shows a
  picture or video from Media (dragged in as a video, added with Add to Song as Slide, or
  imported with no words: it has nothing of its own, and names no template) is drawn with the
  theme's Blank template, in a theme version too, so it looks as it does shown from Media:
  the theme's shade behind the words, its logo and its background don't cover it. Choosing a
  template for the slide by name brings the theme's look back. (A song going round on the Announcements layer shows its
  slides without their media: there such a slide stays the empty slide of the theme it was.)
  One that can't be added is said in the notices, and the others go in.
  Drop them on a song's row in the playlist or library, its bar above the slides, or the space
  under a song shown by itself to add them at the end. One Undo takes back the whole drop.
  Drop between playlist rows to add media as a playlist item. The media item's menu also
  offers Add to Song as Slide.
- A slide's right-click menu: Edit, Cut, Copy, Paste, Duplicate (each with its key), Delete (at once; with several picked in the song, Delete 2 Slides), Move Up, Move Down, Group (mark where a verse, chorus
  or bridge starts; the group the slide is in is ticked), Copy Style and Paste Style, Label (Blank Slide, Instrumental, Repeat, Spoken Word), Transition (its own,
  or Usual: the song's, else the one under the slides, named as "Usual (Dissolve, 0.4 s)"), Media (a picture or video, or None), Hot Key (a letter or digit that puts the slide on screen, shown on its
  picture; or None), Go to Next (after a number of seconds, shown on its picture; or None), Disable, Template (one of
  the theme's, or "Usual (the theme picks)").
  Group and Label offer their names in the language SoftPresenter is set to (in Russian
  Куплет 1, Припев, Мост…; in Spanish Estrofa 1, Coro, Puente…), and a slide takes the name in
  that language; groups and labels already named keep their names as written. The group ticked
  is the part the slide is in, whatever language its name is in ("Verse 1" ticks Куплет 1), and
  so is the label. Insert Group in Edit Words offers the same names, and a new song made with no
  words starts with Verse 1 in that language.
  With several slides of the song picked, the clicked one among them, Group, Media,
  Transition, Go to Next, Hot Key, Label, Disable, Template, Paste Style, Cut, Copy,
  Duplicate and Delete act on all of them, each in one step for Undo (Group makes just them the
  group; Disable gives them all what it offers for the clicked one); never on slides picked in
  another song.
  Command-D (Ctrl-D off a Mac) duplicates what Delete would delete, in the list clicked last: the
  slides picked out of a song shown (or the slide whose menu was opened) get copies just after
  the last of them, as Duplicate does, one step for Undo; the song open in a library or All Presentations
  gets a copy beside it, as its menu's Duplicate does, and the copy is then the song open and the
  one picked out there; the song of the playlist's item open is copied as the item's Song ▸
  Duplicate copies it: into the library beside it, and into the playlist as a new item just after
  the item, in the item's theme version, open, the left column staying on the playlist (with
  several items picked out, still the one open; a picture, video, media playlist, Bible passage,
  header or placeholder has nothing to copy). Nothing goes on screen, and what is on screen
  stays: the copy of the item on screen goes in after it unopened, the item staying open, so
  Next goes on in it. One press makes one copy, however long the key is held. Not while a field
  is being typed in.
  A song's menu has Loop to First Slide, for a loop of announcements (`sp song loop SONG on|off`). Undo and Redo (Command-Z, Shift-Command-Z) step back through
  these changes in the Service view and on the Bible page, and the audience stays on the same slide;
  a group renamed and a slide added with Add Slide are steps too;
  what was deleted takes its turn in the same order.
- **Greyed, not refused:** a control that can't do anything now is greyed, and its hover says why, so
  there is nothing to refuse. Undo and Redo (the buttons under the slides, in the stage layout editor and the
  inspector, and the Edit menu) are greyed with "Nothing to undo" or "Nothing to redo", following the history in
  force (the Service view's, or the Edit view's own order). Paste Style is greyed until a style is copied ("Copy a
  style first"). Remove on the last audience screen ("There is always one audience screen"), Delete on the last
  stage layout, a theme's last usual template and a song's last slide, Move Up and Move Down at the ends of a list
  ("Already at the top", "Already at the bottom"), and the Key choice of a screen with no other audience screen to
  show are greyed the same way. The Delete key, which has no greyed look, still says why with a brief cue, as do
  the keyboard's other refusals (such as Enter with nothing to put on).
- **Deleting, one rule:** what Undo can bring back goes at once, with no question and no
  notice: slides, items taken out of a playlist (or out of a media playlist), playlists,
  libraries, audio playlists, timer,
  message, prop and macro cards (Cut on a message too), and in the Edit view props, stage
  layouts, theme templates and a theme's version. Undo puts it back where it was (a playlist in
  front again, a library shown again, items picked again, a prop, layout or template open
  again; Command-Z in the Edit view takes it back in turn with the changes made there) and Redo deletes it again;
  if what it was in has changed too much since, a brief cue says it can't be undone. What Undo
  can't bring back asks first, and the question always ends "This can't be undone.": songs
  deleted from the library, media bin items, a theme, a screen, and Disconnect for VoxLive and
  Canva Sync.
  A song deleted also comes out of every library and every playlist, each copy of it. When a
  playlist has it, the question says so: "It comes out of the playlist “Sunday” too.", or how
  many playlists when there are several. An item whose song is only missing (its file is on a
  drive that isn't there) stays. The playlist or library open stays open, scrolled where it was.
  When no slide has been shown yet, the next song down opens in place of the one deleted, or the
  one above when there is none below. Once a slide is on screen, or was until it was cleared, no
  other song opens, so Next and Enter never put up a song nobody opened: Next goes on from that
  slide, as after Remove from Playlist. When that slide was of the song deleted, Next puts up
  nothing until a song is opened. Undo and Redo of earlier steps don't bring the song's items
  back; a step whose playlist was renamed before the song was deleted can't be undone, and says so.
  `sp undo` and `sp redo` do the same from the command line whatever the window shows, and say
  which song and slides changed.
- A song's menu (its ⋯, or a right-click): Add to the playlist in front, Add to Playlist (any
  playlist, or a new one; for a song in a playlist, from its item or its title bar, the
  playlist it is in isn't offered; with no other playlist, **Add to New Playlist…** in its
  place), Libraries, Rename, Duplicate (a copy beside it: next in the song list, just after it in
  the libraries it is in, and from a playlist's item a new item just after it, in the item's
  theme version, opened, the left column staying on the playlist, unless the item is on screen,
  which stays open so Next goes on in it; a song arranged is played in the same order; after a
  restart the list is in its usual order; it shows Command-D on the menu of the one Command-D
  copies, the song open in a library or the playlist's item open), Theme (a
  theme of its own, or
  the songs theme), Transition (its own, or Usual: the one under the slides, named), Edit Words, and Delete… (a song made in the app goes to the Trash; one the Trash won't take stays deleted, its file kept in the library's "Removed" folder under its title; one whose file can't be moved at all is in the library again; a notice names the song either way. A slide's "go to song" that names the deleted song goes nowhere. The same song file imported again before SoftPresenter is closed is a new song to it, with an id of its own: choose the song again there). After Export…, **Show in Finder** (on Windows and Linux Show in Folder)
  opens the folder of the song's file with the file picked out; changes not written yet are written first. A
  song that came from a text file and was never changed shows that file. The same row is in the right-click
  menu of a song in the find box's list, and in the menus of a picture, a video (greyed while its file is
  missing) and an audio track. For a file that has gone from its folder the folder is shown; with no folder either, a notice says so. It is
  only in the window at the computer: no command, phone, paired program or assistant can ask for it. In a library,
  Export… and Delete… take the songs picked out with it when it is one of them, and so do Add to
  the playlist in front and Add to Playlist ▸, as dragging them does. Add to Playlist ▸ marks a
  playlist that has the song already ("Sunday · in it already"). From a playlist (an item's
  menu, or its title bar over the slides), Add to Playlist ▸ adds the songs of every item picked
  with it when it is one of several picked; the rest of the menu acts on that song alone, and its
  last choice, after Remove from Playlist, is **Delete Song from Library…**, which deletes the
  song itself after asking. The question says "It's on the screens now; it comes off." when the
  song is on screen ("One of them is on the screens now; it comes off." for several), and "It's
  playing on the Announcements layer; that stops." when it plays there. An import undone with Edit ›
  Undo takes its songs off both the same way (the Undo in its notice doesn't); one with words typed in Edit Words and not yet put in stays, in the
  library and on the screens, and the app says so.
- The tool tabs under Clear All in the right column, each a list of cards. A card's ⋯, or a
  right-click on it, opens what else it can do. The tabs are chosen by keys named in words, in
  two rows (four, then three, each row as wide as the column): Timers, Messages, Props, Macros,
  Stage, Audio and, once VoxLive is connected and has screens, Translation. The chosen key
  stays down, lighter. A small lamp in each key's top right corner is orange while something
  from that tab is on: a timer running, a message up (on the screens or the stage), a prop
  shown, audio playing, captions on screen. In a language where a name is too long for its
  share of the row ("Temporizadores"), each key is as wide as its word needs and they wrap as
  they fall; no name is cut. A tab key carries no tag of its shortcut, even with Show keys on
  buttons on (there is no room beside the name and the lamp): its Quick Help hint says the
  shortcut. A key that has the keyboard (Tab gives it that) has a light ring round it, as a
  card does. A tab's page that starts with its heading keeps it at the top, where it stays put
  while the cards scroll under it and fade out below it; a heading that comes after something
  else (a notice above it) scrolls with the page, and never covers it. At the foot the last
  cards fade while there is more below. Words cut short with "…" in a card's settings say the
  whole of themselves on hover, with Quick Help on or off. With the computer set to reduce
  motion (macOS: System Settings › Accessibility › Display › Reduce motion; Windows: Settings ›
  Accessibility › Visual effects › Animation effects off) every lamp, key and fold changes at
  once; a change of the setting is followed within two seconds. On Linux the setting is not
  read yet. A lamp whose tab was closed while it changed is simply at its new state when the
  tab is opened again: it plays no fade left over.
- Enter and Space leave the live controls alone when those controls have keyboard focus. Click
  to clear a layer, show or hide a message or prop, run a macro, start or stop announcements,
  or use the live video controls. The show's own shortcuts still work.
- **Timers** count down, count down to a time of day, or count up. Each card shows its name
  and a window with its time. A name never breaks inside a word: for a long word all the cards
  set their names a little smaller, and for a longer one on a line over the keys. A name cut
  short shows whole on hover, as on the cards of the other tabs. The lamp and the time turn green while the timer runs. The card
  has Reset and Start or Stop keys, and ⋯ offers Duplicate and Delete. A duplicate starts
  stopped at its beginning. Click the card to open its settings or fold them away. Opening
  another card closes the first. The + makes a timer at once and selects its name for typing.
  A new name is kept on Return or leaving the field. Escape restores the old name, and a cue
  appears if another timer already has the name. Messages that show the timer take the new name
  with it, so a message on the screens keeps showing its time. The commands
  `sp timer rename OLD to NEW` and `timer set NAME name NEW` do the same. A time-of-day target follows the computer's 12- or
  24-hour clock. Type a target such as `10:30`, `1030` or `7 pm`, or use the clock key to
  step by an hour or to the next or previous five-minute mark. Stop holds the time left on
  the card and the screens. Reset holds the time left as of now, and Start updates it to the
  time left until the target. It counts over midnight: to 12:00 AM on New Year's Eve, or to 9:00 AM
  from 9:00 PM the evening before. After its time it stays at zero (or runs over) for 12 hours, or
  for 6 hours when the target is between 6:00 PM and 6:00 AM, then counts to the next day's.
  So a timer to 10:00 AM made on Saturday afternoon shows zero (or runs over) until 10:00 PM,
  then counts down by itself if it is running.
  - **Days** sets the days of the week a countdown to a time of day counts by itself: "Sunday
    10:00" is set once. On such a day it counts from midnight, or from when the app is opened,
    and stands at zero from its time until the day is over (or runs over, with Runs over on). On
    other days, and when the app is opened after its time, it is stopped at zero. Start on
    another day counts to its time that day. Stop or Reset on its day holds until somebody starts
    it, or until its next day. A new time or new days let it count by itself again. A Stop or
    Reset isn't kept when the app closes: opened again that day before its time, the countdown
    counts by itself again. It counts within the day, never over midnight as a countdown without
    days does: on Sunday at 10:00 PM, one to Sunday 10:00 AM stands at zero. One set to 00:10
    counts from midnight only, as its card says, and 00:00 with days is refused, as nothing is
    left to count. (`sp timer new Service to 10:00 on sunday`,
    `sp timer set Service days sun,wed`.)
  - It goes on a screen only when somebody shows it, in a message, a prop, a slide or a stage
    layout that names it. A box set to the first timer running doesn't take it, and the bar
    along the top has it only while a screen shows it. Pressing Stop, then Start, makes it one
    that somebody started.
  - **Clear after zero**, for a countdown, is off at first. With it on, what shows the countdown
    leaves the screens by itself after it has stood at zero for a second: the message or the
    prop with its time in it, or, on the slide on screen, the box that shows it, while the rest
    of the slide stays. Nothing else is taken off, and only what was up while it counted: a
    message, prop or slide shown after zero stays. The countdown itself isn't stopped or reset.
    A box that has left the slide comes back when somebody starts the countdown again or gives
    it more time, and leaves at its next zero. It stays away when the countdown goes on to the next
    day's time by itself. A message or a prop is shown again by hand.
    Its boxes in stage layouts, in a theme's own layout and on the Announcements layer stay.
    (`sp timer set NAME clear on|off`.)
- **Messages**: type words at the top of the tab and press Show or Return. The screens show
  them in a band over the slides until Take off. With a stage screen set up, choose Stage to
  send a note to the people on stage. Each place keeps its own words and both can show at once.
  Change it sends an edit while the message is up. The words typed for the screens are kept as
  Quick message, the same message used by `sp message show --text`.
  Under Saved, + makes a message and selects its name. Each card shows its name, a line of
  its words and its look, with an orange lamp while it is on screen. Click its card to fold out
  the name, words, look and Leaves by itself. The words can include the clock or a timer. Switch
  Leaves by itself on to start at 15 seconds, or type another number. Click a live message's
  card to put its edits on screen. Hide or the card's number takes it off. Its ⋯ menu has
  Duplicate and Delete. Undo puts a deleted message back.
- **Props**: things that stay over the slides until taken off. Press + to make a prop with a
  small box of words. Each card has a small preview, its name, Show or Hide, and an orange
  lamp while it is on screen. Click the card to fold out its name, Open in the editor, its
  picture's file name (or Made in the editor), and Clears itself. Switch Clears itself on to
  start at 30 seconds, or type another number. Double-click the card to open it in the editor
  too. The ⋯ and right-click menus have Edit in the Editor, Duplicate and Delete. Undo puts a
  deleted prop back. Editing a live prop leaves it as it was on screen until you click its
  card. Hide or the card's number takes it off. The Props key (off a Mac, F4 too) takes them
  all off. A timer shown in a prop disappears with it and keeps counting.
  In the Edit view, under Props, they are also made (Add), copied (Duplicate), moved
  (↑ and ↓, or dragged) and deleted (Undo puts the prop back, open again). A prop's
  right-click menu there has Clears Itself, Rename, Duplicate and Delete, and the strip
  under a prop's picture is orange while it shows. With no props, the Edit view's list is
  empty, with Add to make one.
- **Macros**: steps done in turn, which clear layers (all, or the slide, the media, the props,
  the message, the audio or the announcements alone), show or hide messages and props, start,
  stop or reset timers, switch the audience screens, go to songs, show a picture from the
  media bin, play a media playlist, a picture, a video or a song on the Announcements layer, and
  fetch a fresh video from Canva. Each card shows a lamp in the macro's own colour, its name,
  how many steps it has and a Run key. Click Run or use the card's number to run it from this tab.
  A key given the macro in Settings › Keys runs it too, and stands in a small tag beside its name.
  Clicking the card folds out the name field, the key for choosing a colour by name and the
  numbered steps. The + above the list makes a macro and selects its name for typing. Return
  or leaving the name field saves the name, and Escape drops the edit. Each step has a field
  with its words and a chevron, and × to remove it. **Add a step** opens every step in groups
  under the heading ADD A STEP:
  Clear, Messages, Props, Timers, Audience Screens, Go to a Song, Show a Picture or Video,
  Announcements (a media playlist, a picture or video, or a song), and Sync from Canva on its
  own; a slide's Add Action is the same menu. A click on a step (or a right-click) opens the
  same menu headed CHANGE THIS STEP TO, with the step's group and its choice marked: the one
  chosen takes the step's place. A step is **dragged** by its row into a new order: it goes
  faint, its words follow the pointer, and an ink line shows where it will go, above or below
  the step by which half the pointer is over; a press that barely moves is a click, and Escape
  stops the drag. A step whose song, message, prop, timer, picture or media playlist has gone
  says so in amber, as "Play on the Announcements Layer: (a song no longer in the library)", and
  a click on it offers the others. Pointing to a step whose words are cut short shows the
  whole wording. The ⋯ and right-click menus offer Run When SoftPresenter Opens, Duplicate
  and Delete. Macros save as they change, and Undo puts a deleted macro back.
- **Start-up is a macro**: the card says when Run When SoftPresenter Opens is on. That macro
  runs when the app opens, such as one that plays
  the announcement loop before the service. Its step Audience Screens Off takes effect before
  any screen draws, so the audience screens never flash on. Settings no longer has start-up
  choices of its own: the first start of this version turns what an earlier version's
  Settings › Screens › When SoftPresenter Opens played into a macro "When SoftPresenter opens"
  (named in the language set)
  that plays it on the Announcements layer (a media playlist chosen there played on the media
  layer, behind the slides; the layer goes off when a slide goes on screen), and its Start with
  the Audience Screens Off into that macro's first step, Audience Screens Off, and says so once.
- **Audio**: audio playlists for tracks such as walk-in music. The + in the tab's heading makes
  a playlist and selects its name, "New Audio Playlist", ready to type over in the Playlist
  row below the player. Choose a playlist there, or use its ⋯ to rename it in place or delete it.
  The player shows whether it plays and the track's name, a fader to drag through the track
  with the time gone and left, Previous (the
  start of the track first, then the one before), back 15 seconds, Play or Pause, forward 15
  seconds and Next, a volume fader (up to 150%) with Mute and the level in numbers, then Play
  through to the next track, Shuffle (a random order, each track once before any plays again),
  Loop, and a crossfade of up to ten seconds from one track into the next. Loop keeps walk-in
  music going until it is stopped: after the last track the first plays again (with Shuffle, a
  fresh order, never the track that has just played unless it is the only one), crossfading as
  between any two tracks; with Play through off it plays the same track again; a playlist of one
  track goes round on its own. Without Loop, Play through stops after the last track. A playlist
  saved before Loop came takes it from Play through, which went round then. A track that can't
  be played is passed over, each tried once: if none after it can be played the audio stops, and
  the notice says so once however often it comes round. Next and the `sp audio next` command go
  round to the first track after the last whatever Loop says. The track rows are numbered, with
  a green play mark in place of the number for the track playing. The loaded track shows its
  length when known. A click plays a track, a drag moves it, and its ⋯ has Rename, Show in Finder (Show in Folder) and Remove
  (`sp audio track move|rename|remove`; `sp audio playlist use|rename` for the Playlist row).
  Add tracks… is below the rows. Removing the track that is playing (or deleting its playlist)
  lets it play to its end, its name still shown; then, with Play through on, the playlist goes
  on as it now stands, from the place it had (back to the first only with Loop, if it was the
  last; with Play through off nothing follows a track taken out). The Audio key (off a Mac, F5
  too) or Clear All stops it. What plays: MP3, AAC (`.m4a`, `.m4b`, a video's sound in `.mp4`),
  FLAC, WAV, AIFF and Ogg Vorbis by the app itself, so they play where FFmpeg isn't installed;
  everything else FFmpeg can read through the copy in the app (or one on the computer): Apple
  Lossless (ALAC, as Music saves it), Opus, WMA, CAF, AC-3, MP2 and a `.mov`'s sound among them.
  A file neither can play says why when it is played (and `sp audio add` warns, though it adds
  it): one protected by Apple Music or the iTunes Store says so, rather than that it can't be
  read. Each track is decoded a few seconds ahead of where it plays on a thread of its own, made
  stereo at the sound card's rate there once (a windowed-sinc resampler; surround folded with its
  centre and surrounds at -3 dB), and only taken by the sound card's thread, which never waits or
  decodes; the next track is lined up three seconds before the end of the one playing, so it
  starts on the frame after its last (or crossfades, equal in loudness all through), and a
  track chosen, a jump in it, a pause, Stop and the volume all fade over a hundredth of a second.
  A jump is heard within about 50 ms. Each minute something plays, the log says how many 5 ms
  blocks went short because decoding fell behind (0 is right) and the least sound that was
  ready ahead (`[audio] last minute: …`).
  While the computer has no sound output at all (the TV or the mixer is off), a track waits where
  it is, a notice says so after two seconds, and once there is one the track goes on from there
  and the notice goes. The log's `[sound]` lines name each output as it is opened.
- **Stage**: Edit layouts… sits at the right of the heading. With more than one stage screen,
  the chooser starts on All stage screens and can be set to one screen. Layouts are shown two
  across, each with its name, a lamp and a picture of what the stage would show now. The layout
  in use has a green lamp and a light outline. One click switches the chosen screens to that
  layout. A note says when those screens are off. The pictures update when the slide, stage
  message or clock's minute changes. A timer in a picture shows the time it starts from.
  Before the first stage screen is set up, Add a Stage Screen… sits at the right of the heading
  and opens the new screen in Settings › Screens to choose where it goes. The layout tiles are
  previews in this view. Only whole rows that fit are shown. If there is room for only the note,
  it says what a stage screen can show.
- A slide can carry the same actions as a macro, done when it goes on screen (its menu's
  Actions › Add Action offers them in the same groups as a macro's + Add a step).
  A key given a layout in Settings › Keys switches every stage screen to it, and stands in a
  small tag on the layout's tile.
- **A slide can run a macro, and start a timer, when it goes on screen.** Drag a macro's card
  from the Macros tab onto a slide in the Service view (its tile, or its row in the words and
  table views): the slide runs that macro each time it goes on screen, after its own actions,
  with the macro's steps as they are then. Drag a timer's card from the Timers tab onto a slide:
  the slide starts that timer (its own Start action). An outline shows the slide the card would
  land on, and the card's name follows the pointer; a slide that has it already takes nothing
  more. The slide's "N ACT" tag counts its macros with its actions, and its menu's Actions lists
  each with Remove, and has Run a Macro, which lists the macros (ticked when the slide runs
  them). In the editor, a text box that shows a timer has **Auto-start**, a switch on a
  row of its own under Format, green while it is on, with "When the slide is shown" beside it
  (a click on the words switches it too). In a window too short to show that row and the keys
  after it (Copy style, Paste style) without scrolling, the smallest, the switch is at the end
  of the Format row instead, named Auto-start, and a format whose name is too long for the list
  beside it is shown as its pattern, "H:MM:SS" or "M:SS". It is the
  slide's Start action for that timer and nothing more, so it
  is on exactly when the slide has that action, however it got it. When the box is changed to
  another timer the action follows it, and when the box is deleted (or shows its own words
  again) and no other box shows that timer, the action goes; a timer started with no box
  showing it is never touched. From the command line: `sp slide macro SONG N MACRO|none` and
  `sp slide timer SONG N TIMER|none`.
  - **When they are done:** when the slide goes on screen (a click, a key, Next, a hot key, the
    phone, `sp go`, a slide that goes on by itself, each time round a song that loops); not
    again when the slide already on screen is clicked or sent again, so a timer stopped by
    hand stays stopped; and never on the Announcements layer, whose slides run no actions.
    A timer the slide itself starts is started as its Start does: one that is counting is left
    to count, and one stopped part-way goes on from where it stopped. One that has reached its
    end is reset first, so it counts again from the top, when the slide was put on screen by
    the operator (a click, a key, Next, `sp go`, a macro); a slide that goes on by itself (Go to
    Next, as a walk-in loop comes round) leaves it at its end (`Timer::finished`,
    `macros::slide_does`). A macro's own Start Timer step is done as the macro says.
  - **Slides that set each other going** (a slide's macro goes to a song whose first slide's
    macro comes back) stop after three slides, as slides' "go to song" actions always have,
    and the log says so once (`[actions] stopped a chain…`). A macro that goes to the slide it
    was run from ends there: that slide is on screen already.
  - **In the song's file** the macros are a list of their own beside the actions (`macros`,
    by id), so a build from before this still opens the song and only doesn't run them; saved
    there, the song loses them. A macro deleted since is shown as "(a macro that has been
    deleted)" and does nothing.
- **The window** is three round panels on a dark window: the left column, the middle, and a
  right column (the same in the Service and Bible views; in the Edit view the inspector alone).
  Along the top: the views (Service, Bible, Edit), a
  find box (press `/`, or Command-F: it finds songs that have every word typed, in any order and
  over a line's end, each song once: by title first, with its first line under it, then by its words,
  with the line found, a hymn's number typed finding that song first (see the library above), tagged with its group ("Song · Chorus"), its slide being brought into view and
  ringed in ink for a moment once picked, a Bible passage when a reference is typed (named and quoted in the language it was
  typed in), songs of the song catalog's songbooks after the library's in a development build
  (see the song catalog), and verses that hold the words, from the Bibles in use written in the words'
  alphabet, each saying which Bible it is from ("Bible · KJV"); each result has a small mark at its left, so songs and the Bible read apart at a glance: a note in the libraries' lilac for songs, with its tag in lilac too, and an open book in ink for the Bible, with its tag dim so its title reads first (slides the app makes, Bible passages and live captions, have an ink dot too; only the playlist's blue and the libraries' lilac mark a kind by colour); Return opens what is picked without putting anything on the screens,
  with its first slide or verse picked for Enter (see "A slide picked waits for Enter"), and
  Command-Return adds it to the playlist in front. Any result can also be **dragged** (a press
  that barely moves is still a click): its name follows the pointer, its row goes faint and
  the list stays open, and it goes only into what the left column shows. Dropped on the open
  playlist's items it goes in where the ink line shows (above or below a row by which half of
  it the pointer is over), or takes a placeholder's place; on a playlist in the chooser, if it
  is open, at its end, with a notice saying where it went; a song on a library (its row in the
  chooser, or its song list, outlined in ink) goes into it. A song found by a line of its words brings the whole song, as playlists hold songs;
  a passage or verse goes in with the Bible view's translations and choices, as
  Command-Return adds it, and no library takes one (the pointer says so). After a drop the
  search stays, with its words and what they found, for the next one, but the box gives the
  keyboard back: Space, the arrows and a clicker run the show at once, and a click on the box
  or `/` gives it the keyboard again with its words still there. While it rests its words are
  grey and its `/` shows again, the list's rows are dimmed (each at full strength under the
  pointer, and still dragged as before), and the line at the list's foot says "The keys run
  the slides again.", "Drag another in", "/ or a click in the box to search again" and "esc
  Close"; the list stays where it is, and a click anywhere outside it and the box ends the
  search. Escape ends the search, and
  so do clearing the box and Return in it, as before. What went in is not opened: the open item stays open,
  what is picked stays picked, and the slides stay where they were, even when it went in above
  the item at their top. Its row in the playlist flashes orange for 1.2 seconds (held for 0.4,
  then fading) and is brought into view; a click on it opens it. One the playlist has already is refused with a cue under it, and a song dropped on a library
  is neither picked nor opened. Nothing goes on the screens. Dropped anywhere else,
  nothing happens and the search stays open. Library results, Bible matches and catalog songs each stay
  visible until their own results are ready. If Return waits for a search, it opens the result
  that was highlighted if it still matches. If that result is gone, the list stays open with
  its first row highlighted. The find box does not search playlists or media), a
  running timer's name and time just before the clock (in room nothing else uses, so nothing
  moves when timers start or stop). It gives priority to timers on screen, then to the countdown
  with the least time left, then to the timer started first. While several run, a small `2/3`
  before the name says which of them it is (counted in the Timers tab's order), and a click on
  the timer shows the next one running, and after the last the first again. The one clicked to
  stays while it runs; when it stops, the next one running takes its place, and when it is
  deleted the bar picks by itself again. With one running, a click does nothing and no count is
  shown. As space runs out, the count goes first, and the
  minus sign stays visible on a timer that has run over. Point at the timer with Quick Help on,
  or when the readout is cut short, to see every running timer and its time. Beside it is the
  clock in a black window (with seconds, except on a computer that draws the window in software; 12- or 24-hour as the computer is set, with no
  AM or PM), the NOTICES key, the AUDIENCE and STAGE keys (each a lamp, the name and ON or OFF: on, the lamp
  and ON are green and the key's face has a green tint), a `?` (Quick Help, the lighter grey
  while it is on; its own hint says how to switch it on, or, while it is on, off) and Settings.
  Every piece of the bar is 32 points tall on one line: the views are a slider whose chosen
  view is a raised cap, the search is the same pill as the slider's track, and a key in the bar
  does not move when pressed, it dims a little. The search leaves room before the clock for a
  running timer's time where the window is wide enough for both. As the window narrows the
  search shrinks, saying its short words ("Find") once the usual ones no longer fit, down to
  100 points; before it would have less than that, the name SoftPresenter beside the mark is
  left out and the mark stands alone (so the search still shows at 1100 points wide in every
  language); only with less room than that is the search left out, and the name is then back in its
  place. German has no short words of its own yet, and says "Find" there.
- **Quick Help:** the top bar's `?` switches it on and off (off on a new install, and remembered
  after that). On, everything that can be pointed at (every key, field, switch, tab, slide, list
  row and card) says what it does in one plain sentence under it; a switch or key in a row of
  Settings says what its row says. Off, no hover hint shows anywhere except three: why a greyed
  control is greyed, the whole of a name that is cut short, and the `?` key's own ("Quick Help:
  switch it on, then point at anything to see what it does. For every key, press ?"). A hint is
  also the control's description for a screen reader, on or off (and its name where it has
  none, such as an icon key). The first-time setup's last
  step says how to switch it on.
- **Keys for getting around**, the same on every computer (Command on a Mac, Ctrl elsewhere;
  they don't depend on the Mac's menu bar): **Command-1, -2 and -3** go to Service, Bible (with
  the cursor in the reference) and Edit, and Command-B to Bible as well (it stays Bold while
  editing a slide); Command-P
  opens the chooser of playlists and libraries; Command-F (or `/`) finds; Command-comma opens
  Settings; Command-O opens the menu of the slide on screen (a Bible verse or VoxLive caption
  has no menu, and says so). **Option-1 to 7** (Alt on other
  computers) open a tool tab
  (Timers, Messages, Props, Macros, Stage, Audio, VoxLive) and number what is in it, and then
  **1 to 9** start that timer, show that message or prop, run that macro, switch the stage to
  that layout or play that track (a message's number is the one `sp message show N` takes, so
  the quick message, which has no card, keeps its number and no card shows it); **Shift-Command-M** numbers the pictures and videos in the
  media strip, and 1 to 9 shows one. The numbers stay four seconds after the last one is used,
  or until Escape, which then only puts them away. **Shift-Command-1 and -2** switch the
  audience and the stage screens on and off. **Show Keys on Buttons** (in the Help menu on a
  Mac, and a switch at the foot of the list of keys on every computer; kept with the
  preferences, off at first) writes each thing's key beside it in a small amber tag, all the
  time: Command-1, 2 and 3 on the views, Command-P on the playlist and library chooser, and
  Shift-Command-1 and -2 on Audience and Stage. A tool tab has none (Option-1 to 7 are in its
  Quick Help hint). Holding Command or Option no longer shows them. Wherever the window writes a key (hover hints, the list of keys, notices) a Mac gets its symbols in its order, such as ⌘1 or ⇧⌘1 and ⌥1, and other computers get words ("Ctrl+1", "Alt+1"); they are all made in `keys.rs`. `?` lists every key (the top bar's `?` is Quick Help). In an open menu the arrows move
  between its choices, Right opens a group of them, Left goes back, Enter chooses and Escape
  closes; Space and the arrows don't run the show while a menu is open. After a slider or a
  menu is used, the keyboard goes back to running the show. A button that changes what the
  screens show (Clear All and the layer keys, the Audience and Stage keys, a message's or a
  prop's Show, a macro's Run, Play on Announcements Layer, a stage layout) is pressed by a
  click alone, or by its own key: Return or Space on it, if Tab has given it the keyboard, does
  nothing, since during a service those go on to the next slide.
- **Settings › Keys** says what each key that runs the show does, and changes it. Its page
  has three cards: On the buttons (Show keys on buttons, On or Off); Running the show; and
  Always the same, a plain line for each key that can't be changed and for each of the menus'
  shortcuts: what it does at the left, its keys as caps at the right, each group under its
  name in a small line of capitals (the list of keys' own names: Running the slides, Going
  places, The live tools, Menus and windows, Changing things; then each menu's shortcuts under
  the menu's name), so that Move, Choose and Close say where they work.
  - **Running the show** has one row a key: Esc, F1 to F12 (not on a Mac, whose F keys are the
    system's), Space, → and ←, Page Down and Page Up (a clicker's forward and back), Home, End
    and "." (the blank-screen button most clickers send). Each row has the key's cap and a
    chooser of one width listing the actions in three groups (Clear, Slides, Playlist and
    views), then the church's own under Stage ("Switch to Stage Layout: Words Only") and Macros
    ("Run Macro: Opening"), then Nothing. A key given a stage layout switches every stage
    screen to it, and one given a macro runs it: once however long it is held, and never while
    words are typed in a field. Such a key stands in a small tag on the layout's tile and the
    macro's card, and in the list of keys. It goes with the layout or the macro, whatever that is
    renamed to; when it is deleted the key does nothing and its row says so ("This key's macro
    was deleted, so it does nothing."), and Undo brings both back. Version 1.1 and earlier open
    the same settings: there such a key does what the layout gives it. A changed row says what
    it did at first ("Default: Clear All"); choosing that again puts it back. Two keys may do the same thing. When no key is left
    doing Next Slide, Previous Slide, First Slide or Last Slide, a line under the table says
    so.
  - **Key layout** is a switch of two halves, Standard and Like SoftProjector, on the card's
    first line, with a line saying what the layout is. Standard: Esc, F1 and "." clear
    everything and F2 to F6 clear one layer each. Like SoftProjector: Esc and "." clear the
    slide, including its background, while media on its own layer keeps playing. F1 clears
    everything, F2 and F3 add to and take out of the playlist, F4 brings back the cleared slide
    if no other slide has gone up, F5 shows what is picked, and F6 and F7 go to Bible and Service.
    Hide the Words is still available as a key action and leaves the slide's background up.
    Choosing the other layout sets every row; clicking the one already chosen does nothing.
  - **Show a slide with**, under Key layout and drawn the same way, is One Click or A
    Double-Click, with a line saying what the choice does ("A click on any slide puts it on
    screen." or "As in SoftProjector. Within the item already on screen, one click still
    shows; on the Bible page it always takes two."). Until a half is clicked it follows the key layout: A Double-Click with Like
    SoftProjector, One Click with Standard. A half clicked, the one already lit too, is a choice
    that stays whatever the layout is set to later; it is kept with the preferences
    (`slide_click`, `one` or `double`, written only once chosen). Keys, the phone remote and
    `sp` work the same either way.
    **Reset to Defaults**, in the card's head, goes back to the layout chosen; it is greyed
    while nothing differs.
  - **Add a Key…**, beside Reset to Defaults, adds any other key by its place on the keyboard
    (a letter, a digit, a mark, a number pad key, an F key on a Mac): click it, and while it
    reads "Press a key…" the next key pressed by itself joins the top of the list, set to
    Nothing, with a × to take it out. A key already in the list is shown instead. Enter, Tab,
    ↑, ↓, /, ? and Delete are the app's own and a key held with Command, Control or Option
    (Ctrl or Alt) is the menus': each says so in a sentence, and it goes on listening. On a
    Mac the menus' items are greyed while it listens, so Command-Q there only gets its
    sentence. Esc, a
    click anywhere else, or leaving Settings stops it. Reset to Defaults takes the
    added keys out; choosing a layout leaves them.
  - **The list of keys (`?`)** writes these keys as the table has them now: one row for each
    action that has keys, "Button only" for a clear no key does, and one row for the keys set
    to Nothing. The clear buttons' hints (the six layer keys, Clear All, a message's Hide) name
    the keys that do each now, or none.
  - **Always the same** has an **Every key** key in its head, which opens the list of keys in
    the operator's window. Where a sentence names a key that is a mark, the mark is in quotes
    (“.”, “,”), and a list of keys reads "A, B or C".
  - Add a Key's line, right of DOES, says faintly what Add a Key is for until it has something
    to say. It listens only while Settings is open on Keys: a page changed by a command or a
    menu ends it.
  - **A key held with Alt**, on Windows and Linux, never runs the show, in the operator's window
    or a screen's: Alt+F4, Alt+Space and the like are the system's. (Alt+1 to 7 still open the
    tool tabs.) A key already down when a window comes to the front, such as the F4 of an Alt+F4
    that closed another program, does nothing either. Both stay so until they are let go,
    however long they are held. Alt let go in another program (Alt+Tab) leaves no key held back.
  - Nothing on the page changes size when a choice or the layout changes. In a window too
    narrow for a line beside its control, the line goes under it; there a row's note takes two
    lines before it is cut short.
- **Clearing from the keyboard**, as it comes (the Standard layout): Escape clears everything. On a Mac no F key is used (they
  are the system's: brightness, volume, Mission Control), so clearing one layer is its key
  under the preview, and the list of keys says "Button only" for
  it. On Windows and Linux F1 clears everything too, and F2, F3, F4, F5 and F6 clear the slide,
  the media, the props, the audio and the message; the layer keys' tooltips name them there.
  In the Edit view (its slides, themes, props and stage layouts alike) the keyboard is the
  editor's, and only the keys that clear reach the screens: the F keys as anywhere else (not
  while a text box has the keyboard), and Escape only when it has nothing to do in the editor:
  no words being typed in a box (Escape puts them back), no name being retyped, no field in the
  inspector with the keyboard (Escape leaves the field, and the box stays picked), nothing picked
  on the canvas (Escape lets go of it), no menu, question or sheet open (Escape closes it) and
  no drag going on (Escape stops it). So a first Escape lets go of the picked object and a
  second clears the screens; holding Escape down never clears there, so the press that let go
  of a box can't go on to clear as it repeats. Space, the arrows, Home, End, Enter and the letters never run the
  show from the Edit view. The Edit view has no preview or clear keys of its own (see the
  right column), so on a Mac Escape is the one way to clear from it, and it clears everything;
  to clear one layer, go to the Service view (Command-1) and use its key there.
- **The Edit view** edits four kinds of thing, chosen by a switch at the top of its left
  column: a song's Slides, the Themes and their templates, the Props, and the Stage screens'
  layouts. View › Themes, Control-T and `sp view themes` open
  it on the themes. Under Slides, Props and Stage the left column lists them the same way: a
  heading (SLIDES, PROPS, STAGE LAYOUTS), a row of keys that act on the one open (Add,
  Duplicate, Delete, at once, as Undo puts it back,
  and ↑ and ↓ to move it up or down the list), then each as its picture with its number and
  name under it (a template's also says what it is for, "· SONGS", never shortened; a name too
  long for the strip ends in "…" and the picture's hover text has it whole), the one open on a
  lighter grey with a ring round it. A click opens one, a double click retypes its name in place (the name keeps its
  look while it is retyped), a drag moves it to where the ink line is (the one open stays
  open), and a right-click opens its other choices; the objects of the one open stay at the
  foot of the column. Delete with nothing picked on the canvas is the list's Delete key: it
  acts on the slides picked out (or the one open), the prop, the stage layout or the template
  open. In the Theme Editor, a click on a theme in the list gives Delete to that theme (it asks
  first) until a box is picked on the canvas: by a press on the slide, or a box just added (by a
  tool, a key, the menu bar or a paste). Templates and themes are dragged to another place the same way (the built-in theme
  stays first, and the themes' order is kept for the next start). Under Slides, a SONG heading comes first, over the songs to
  choose from as plain rows with a song's mark (those of the playlist the Service view lists, or
  of the library it lists, and the song open), the open one lighter; a long list scrolls in
  its own room.
- **Looking at one screen**: with more than two screens, a small arrow in the preview block's
  head opens a menu of them (What the room sees, each audience screen, the stage screens). What
  the room sees shows VoxLive's captions only when the room's screen (the first audience screen
  going out) shows them, whatever another screen, a stream, shows (`screens::room_look`). The
  preview then shows what that one screen shows, drawn as it draws it (its own theme, layers and
  colour, or a stage screen's own layout), and the readout's second line says "Looking at"
  its name; a screen switched off or whose display is not connected says so over the picture.
  Audience or Stage goes back. For an audience screen the screens' thread draws the same one
  preview picture as before, for the screen chosen. For a stage screen it draws a second one
  beside the audience's (which the phone pages go on being sent), and only while the window
  shows the preview: two small pictures for each drawing of the preview then, one otherwise.
  While media is on screen by itself (no slide over it, the announcements not playing), the
  readout is the media's, and never says "No slide on screen": for a video, its time left as the
  figure, "VIDEO" and its name, and under them how long it is between its start and end points
  and what it does at the end ("1:34 LONG · LOOPS", THEN STOPS, THEN CLEARS, THEN THE NEXT
  ITEM); for a video input (an NDI item), its time on screen counting up from its first
  picture, "VIDEO INPUT" and its name ("--" until that picture comes), or "--" and why it has
  no picture; for a playing media playlist, the item's place
  ("02/05"), the playlist's name and the item's, and "NEXT:" with the item its timer brings;
  for a picture, "--/--", "PICTURE" and its name, and its scaling. The line under them stands
  where a slide's "NEXT:" line stands, and there is no "NEXT:" line for media by itself, but
  for a media playlist and for a video set to go on to the next item (what Next would put on
  screen). The figure keeps one width (64 pt), so the words beside it stand at the same place
  for a slide, a video, an input and a picture. A video input's time is drawn again once a
  second; a picture's readout is not drawn again at all.
- **The preview moves as the screens do**: while its picture is in view, the window is drawn
  for each picture the screens' thread draws for it, a playing video's too: about thirty a
  second, forty at most. Not in view, the window is left asleep: in the Edit view on every
  system; minimised on macOS, Windows and X11; covered by other windows on macOS and X11 only.
  Windows and Wayland don't say when a window is covered, and Wayland doesn't say when it is
  minimised, so there the window goes on being drawn for the preview behind what covers it
  while a video plays. Looking at the
  stage, the picture is a stage screen's own (the one looked at, or the first), drawn by the
  screens' thread as that screen draws it, so a video in a picture of the audience screen on
  its layout plays there, and a fade shows as on the stage; with no stage screen, or with the
  stage screens or that screen off, the window draws the layout itself, and a video in it
  stands on its first picture. While the audience screens are switched off they are black, and
  the preview goes on showing what they would show, a video playing, under the words that say
  they are off. Remote Control's live preview is the audience's picture whatever the preview
  looks at: a stage screen's picture is drawn for the window alone, beside it.
- **The right column**, in the Service and Bible views: the preview block, six layer keys
  (Media, Slide, Announce, Props, Messages, Audio: each is lit while its layer shows, and
  pressing it clears that layer alone), Clear All (orange while anything shows, grey when
  nothing does), and under it the tool tabs. Clear All clears everything, the message on the
  stage screens too (from the key, the keyboard, the menu, `sp clear`, a macro's Clear All and a
  remote page alike), and it is orange and live while a stage message is the only thing up.
  The keys are raised: a key goes down under the press and springs back, and what is left of
  its edge keeps the key's own colour. A lit layer key has its lamp at the left and a faint
  orange glow inside. The lamps that follow the screens (the layer keys', Clear All, the
  preview's lamp and the ring round its picture) come and go with the transition in use: at
  once with a cut, as long as the fade takes otherwise, never longer than two seconds (the
  Media key with the media's transition; the Audio key, which is heard and not seen, as every
  other lamp, lit in a tenth of a second and dark in four tenths). ON SCREEN and CLEAR change
  at once. While words lie over a video with sound (a verse put up as a film plays) WORDS +
  VIDEO stands there instead: only in this window, and nothing on the screens changes. A video
  with no sound or with its sound off, and a picture, have no such mark, nor has the stage's
  picture; and some audience screen (or the one looked at) has to show both. Press Slide or
  Media to take one of the two off. A layer key's name too wide for its key is set smaller, down
  to 8.5 points, and only then gives way to the language's short form, which is set smaller the same way; it is
  never cut. Nothing from the preview
  down to Clear All moves, whatever is on screen, but for a video's box opened or closed.
  In a window too low for all of it, the whole column scrolls as one page, with everything in it
  as large as in a high window; in one high enough, nothing scrolls. Clear All is always in
  sight: it stands at the column's foot while its own place is further down, and stops at the
  top, with the tab keys under it, once that is scrolled past; from there only the open tab's
  list goes on. Back up, the list goes to its top first, then the page. The page scrolls no
  further than what is in it. Opening another tab by its key leaves the page where it is, and
  each tab's list is where it was left; opened from the keyboard, the View menu or the ready sheet, a tab
  comes into sight with its first cards. While the page moves, a tap only stops it, whatever it lands on,
  and a click reaches only what was under the pointer before; Clear All works at once wherever it
  stands still. What has just come under a resting pointer, by scrolling, by a box opened or closed, a
  video that began or ended or timer cards that changed their height, takes no press for a moment (0.4
  seconds); what the pointer moved to does at once. A swipe that begins on VOLUME or on the video's place
  bar and goes up or down does nothing: it neither scrolls nor moves the fader. What
  the keyboard goes to is scrolled into sight. In the Edit view (slides, themes, props and stage layouts) the right
  column is the inspector alone, from the top of the column to its foot, with no preview,
  layer keys or Clear All, so the inspector has their room as well; there the keyboard clears
  (see Clearing from the keyboard). With no props yet, Edit › Props leaves the column empty.
- The preview shows what the audience sees, drawn by the screens' own renderer, so a
  playing video, a fade or a build moves in it as on the screens; or (from the switch at its
  head) what the stage screens show, with the time kept up to date. Under the picture: the
  slide's number in the song as it is played and, beside it, its group and the song; under
  those, still beside the number, a dimmed line saying what Next will put on screen, worked out by the same rules as the key: "Next: Verse 2"
  (the next slide, by its group, or "slide 4"), "Next: John 3:18", "Next: Amazing Grace, slide
  1" (an item opened, or the next one Continuous goes on into), "Next: nothing — end of the
  playlist", "Next: nothing — Continuous is off", or nothing when Next would put nothing new on
  (a click build, a slide picked and waiting for Enter, a reading's last verse with nothing
  opened). Cut short with "…" where it is too long, with the whole of it on hover; `sp status`
  says the same. If a screen cannot draw
  what is live because there is far too much on the slide, or because the GPU did not answer
  in time, it keeps what it last showed, and a warning over the preview's picture says so
  until it draws again. (The warning covers those two cases. It does not see a picture the GPU dropped
  after it was worked out, or a window macOS is not showing.)
- **Stage layouts**: each stage screen shows a layout picked in the Stage tab (Words and Next,
  Words Only, Words and Notes, Clock and Timer, or your own). Edit › Stage (also Screens > Edit
  Stage Layouts… and the Stage tab's Edit layouts…) edits them with the slide editor: each thing
  a layout shows live is an object on the canvas (the current and next slide, the next label,
  the clock, a timer, the slide's notes, the song's title and group, the stage message), beside
  words of its own, shapes, pictures, videos, web pages and screen pictures, all from the Add
  toolbar over the layout (what it shows live under Linked Text, the same list as every editor's
  with the current slide and the next label beside the next slide; the screens under Screen).
  With a slide that comes click by click, Current Slide shows the words that are on the screens
  and Next Slide what the next click brings: this slide one click on, and after its last click
  the slide after it.
  Linked Text adds in the middle of the stage, 800 by 200: an item with its own look, the one it
  has in the first built-in layout that shows it (the clock 64 points and on the right, a timer
  green, the next slide's words yellow); a box linked to the date, the slide's label or the
  copyright line with the plain stage look at 72 points. A video on a stage layout plays there, looping and without its sound (the room hears the
  slide's), and a web page shows live, while a stage screen shows the layout. Objects are picked (Shift or Command for several, or a box dragged round them), moved,
  resized, nudged with the arrows (10 at a time, Shift for one pixel), lined up, spread out,
  brought forward or sent back, duplicated, copied, deleted, hidden and locked, with undo, and
  listed under Objects, front first. The inspector has their place, fill, outline, shadow and
  text look, and under Behind what each item shows and its settings, the same rows as a linked
  box has in every editor: which timer (the first one running, or one chosen by name, running
  or not) and its Format, the clock’s Hours and Seconds, how many lines of the notes, and which
  words the current and next slide show: of a song, both languages, the main language only or
  the translation only; of a Bible passage, every translation or the main translation only
  (with its reference). Layouts saved before read and draw as they did, and keep these settings
  where earlier versions read them too. Words in two languages are
  drawn apart, the main words above the translation, each a block of its own with a gap between
  them; words in one language are drawn as they always were. An item can be on a layout more than once. The layouts are listed on
  the left, each as a live picture of what the stage would show in it now (drawn again only
  when that changes, as in the Stage tab), under Add, Duplicate, Delete, ↑ and ↓; a right-click on
  one offers Rename, Duplicate and Delete, and a double click renames it. Delete goes at once
  (Undo puts it back, open again), and is not offered for the only layout. With nothing picked the inspector names the layout
  and the stage screens that use it. A layout saved by an earlier version opens and looks as it did,
  and keeps what it had (each item's look and place are still written where earlier versions
  read them).
- **Screen pictures on stage**: a stage layout can show, live, what an audience screen shows
  (its slide, media and video, props, messages and announcements, as that screen draws them,
  with its own theme and look), scaled into a box that has a border, round corners and a label
  of its own like any object. Its Corners row, on its Screen tab, is a rounded rectangle's
  slider, from 0% (sharp) to 100% (the short ends fully round); a layout saved by an earlier
  version, with the corners in pixels, keeps them and looks as it did. It shows Audience screens (main), the first audience screen
  whichever that is, or a screen chosen by name and kept by its id, so renaming the screen keeps
  it; a screen that is removed, or made a stage screen, gives way to the main one, and the
  inspector says so. A stage screen is never offered. The stage screens draw it from the very
  picture that screen's window holds (in a fade, the same mix), so it always shows the same
  moment, and fades as that screen fades. In the editor, the Stage tab's pictures and the
  preview, it stands in as a dark box with a screen in it.

![A stage screen: the words on screen in English and Russian, the next slide below them, a sermon timer and the clock](images/stage.png)

## Bible
- The Bible page, in the design's look: on the left, in place of the playlist, **Books | History**
  and Hide; in the middle a bar with the reference field, a verse longer at the start (‹) or the
  end (›), **+ Add** (with ▾ for another playlist), **Page | Slides**, **Аа** (the language the
  page is read in) and Options; under it the
  translations line, the passage's title with the Bibles read, then the passage. The right
  column is the same as in every view. Hide puts the left column away (the middle takes its
  room) and Books, beside the reference field, brings it back; the choice is kept.
- The reference field takes a reference in English, Russian, Ukrainian, German and Spanish (`John 3:16-18`,
  `jn 3:16`, `Psalm 23`, `Пс 22:1-3`, `Ів 3:16`, and as German writes it, `Joh 3,16-18`,
  `1. Mose 1,1`, `Joh 3,16.18` for verses listed (read from the first to the last, as `3:16,18` is),
  `Joh 3,16f` for a verse and the next and
  `Joh 3,16ff` for the rest of the chapter, and as Spanish writes it, `Juan 3:16`, `1 Corintios 13`,
  `Sal 23`, an accent typed or not) or words to find. A short form is read in the
  language of the first translation first ("1 Цар" is 1 Samuel to a Russian Bible, 1 Kings to a
  Ukrainian one), a Ukrainian Bible shows its books' Ukrainian names, and a German Bible its
  books' German names with a comma between chapter and verse (`Johannes 3,16`), a Spanish Bible
  its books' Spanish names (`Juan 3:16`). A Spanish name typed only in part (`Ecles 3`) is read
  when the first translation is Spanish, so words searched for (`can`) aren't taken for a book
  otherwise. With nothing typed to go by, the page reads in the
  language last typed, else SoftPresenter's own when it is set to German, Spanish, Russian or
  Ukrainian, else the computer's. The Spanish and German names haven't been checked by native
  speakers yet.
- As you type a book name, the reference field suggests names in the page's reading language
  and in the languages of the Bibles in use.
- **The passage is what was asked for**, however it was looked up (the reference field, the
  find box, a verse key or row, History): John 3:16 is John 3:16. The title names it (a whole
  chapter by its number alone, `John 3`), + Add keeps exactly it, and only its verses are lit on
  the page and on the verse keys. With a slide a verse (Options), a passage within one chapter
  has its whole chapter's slides, so any verse of the chapter can be put on screen and, after
  Enter, Space and → go on through the chapter after the passage (← back the same way); its
  first verse is the one picked. Made into one slide, or running across two chapters, a passage
  has only its own slides.
- A verse typed past its chapter's end stops at the last verse in the numbering typed, even
  when the first translation numbers it differently. This also holds a range's end and applies
  in the find box. On the Bible page, Return says how many verses the chapter has. A chapter
  past the book's end opens nothing and says how many chapters the book has.
- **A psalm reads as one psalm.** The title, the reference field, History, the find box's Bible
  rows, the verses found and the reference on the slides name one psalm `Psalm 23` (`Psalm 23:1-6`;
  in Russian and in Ukrainian `Псалом 22`, in German `Psalm 23`, in Spanish `Salmo 23`), and a run
  across psalms `Psalms 23–24` (Ukrainian `Псалми`, German `Psalmen`, Spanish `Salmos`; Russian keeps the book's own name,
  `Псалтирь`). What a playlist keeps and each
  slide's name stay as the Bible names the book (`Psalms 23:1-6`, `Псалтирь 22:1-6`); every one
  of these names reads back as the same psalm.
- **Page** (the first look) shows the passage's whole chapter to read: a verse to a row, its
  number at the left, the words in a book face, the same verse in the second Bible under them;
  the passage's verses bright, the rest of the chapter dimmer, the verse on screen tinted orange
  and the verse picked for Enter in a well with a ring. A click on a verse that has a slide (any
  verse of the chapter, with a slide a verse; the passage, made into one slide) puts that slide
  on screen, as a click on the slide does, and the passage stays as it is. Set to A Double-Click
  in Settings › Keys, a verse always takes two clicks, also while the passage is on screen: the
  first picks it (the well and ring, beside the orange of the verse on screen), the second on the
  same verse puts it on, however long after, while it is still the one picked. A click on another
  verse only moves the ring, the click that brings the window to the front only picks, and two
  clicks on the verse on screen do nothing more (with its words hidden, or a change to it held
  back, the second brings them on); the note at the page's foot says so. Slides, the keypad and
  the lists take two clicks in the same way, but the keypad and the lists make the passage anew,
  so there two clicks put the verse on screen up again. A click on a verse
  with none looks that verse up (Shift: the passage from the verse clicked before) and picks it,
  without putting anything on screen. Only the verses in view are drawn, so the longest psalm
  costs no more than a short chapter. **Slides** shows the slides as the Bible theme draws them,
  at the Service view's size: with a slide a verse, the same chapter as the page, the passage's
  slides in a fine faint ring (the verse picked in its ink ring, the verse
  on screen in orange), so any verse can be clicked there too; made into one slide, that slide.
  The reference field and the verses found by their words bring the chosen verse straight to the
  middle in either view. Which view is open is kept between starts.
- **What the operator reads follows the language typed; what the screens show does not.** A
  reference typed with an English book name (`gen 1 1`) is named back in English in the
  reference field (`Genesis 1:1`), and in the find box quoted from the first English Bible in
  use; typed in Russian (`Быт 1 1`), in Russian; in Ukrainian, in Ukrainian. A name spelt alike
  in Russian and Ukrainian (`Пс`, `1 Кор`) stays with whichever of the two the operator was
  reading. A language with no Bible in use falls back to the first translation. The slides are
  the same whatever language the reference was typed in: which Bible goes in which box, and the
  reference on them, are as the translations are set. **Chapter and verse numbers follow the
  language typed**, whichever Bible is listed first: `Psalm 23` typed in English is the English
  (and King James) 23rd psalm, which the Russian Synodal numbers 22, so its slides show the
  Synodal's Пс 22 beside it; `Пс 22` typed in Russian is the Synodal's 22nd, the King James
  Psalm 23. Ukrainian follows the numbering of the Ukrainian Bible in use; with none, the first
  translation's. A verse found by its words is numbered as the Bible it was found in. A name the
  operator reads is numbered as its language numbers (never a Russian name with an English
  number), so it reads back as the same passage. The page reads the operator's language first,
  and the next Bible in use under it.
- **The Bible page uses one numbering: the language it is read in** (the Аа choice, or on Auto
  the language last typed). The keypad's and the lists' chapters and verses (how many verses a
  chapter has too), the page's verse numbers and the title are all numbered as that language's
  Bible numbers them, so the key lit always agrees with the title: `Psalm 23` typed in English
  lights 23; `Пс 22` typed, or Аа on Русский, lights 22 and is titled `Псалом 22`; key 23 clicked
  while reading in English opens the English 23rd psalm. Where the Bible under it numbers a verse
  otherwise, that line begins with its own reference in small faint figures (`Псалом 22:1` under
  Psalm 23:1; `Psalm 51:1` under the Synodal's 50:3, whose title is two verses). Changing the
  language read in numbers the keypad, the lists, the title and the page again for the same
  passage; it never puts anything on screen or changes the passage's verses. The slides, and
  what + Add, Command-Return and History keep, are as before.
- With nothing typed to go by (the Bible page opened fresh, a book or verse clicked, a passage
  from History or a playlist), the operator reads in the language last typed this session; at
  the start of a session, in SoftPresenter's own language when it is set to German, Spanish,
  Russian or Ukrainian, else the computer's: Russian if its first language is Russian,
  Ukrainian if Ukrainian, German if German, Spanish if Spanish, otherwise English (falling back
  to the first translation when that language has no Bible in use).
- **Аа**, between Page | Slides and Options (76 wide, saying Auto, EN, RU, UK or DE, so nothing
  moves), chooses the language the operator reads the Bible page in: Auto (the rule above, as it
  was), English, Русский, Українська or Deutsch; a language with no Bible in use is greyed in its menu
  ("no Bible in use"). A language chosen names the books (keypad and lists), the passage in the
  reference field and the title, reads that language's Bible first on the page, and names and
  quotes the find box's Bible rows and the verses words were found in (tagged with the Bible
  quoted, such as `BIBLE · SYN`). Typing in another language still finds the passage, read in
  the language chosen; the session still follows what is typed, so Auto carries on from the
  language typed last. It never changes the slides: they follow the translations line, and
  choosing a language makes nothing again and puts nothing on screen. The language typed still
  says which verses are meant, and the title and the field name them in the language chosen,
  numbered as it numbers (with English chosen, `Пс 22` typed reads `Psalm 23:1-6`; with Russian
  chosen, `Psalm 23` typed reads `Псалом 22:1-6`). The choice is kept between starts; a language
  chosen whose Bible is taken out of the translations counts as Auto until one is back.
- Words typed in the reference field that are no reference and no book's name begun are looked
  for in the Bibles in use written in their alphabet (Cyrillic words in the Russian and the
  Ukrainian Bibles, the session's language first; Latin letters in the English ones), or in the
  first translation when none is; each verse found is named in its Bible's language and, when
  they come from more than one Bible, says which. Words are compared as the library's search
  compares them: case, ё and е, accents (`cancion` finds canción), stress marks and punctuation
  make no difference; so too in the find box's verses and `sp bible search`. The verses are
  listed in place of the passage as the words are typed (from three letters, found on a thread
  of their own so typing never waits, only the newest words answered), with no need for Return,
  in the view chosen. On the page (and under Slides while the slides are shown as words only or
  as a table) they are a list to read: a click opens a verse, Whole chapter its chapter with the
  verse picked. Under Slides each verse found is its slide, as the Bible theme draws it in the
  translations chosen, in tiles the size the slides are, with its name under its picture and one
  line of its words under that; a click opens the verse among its chapter's slides, picked for
  Enter. In both, the words searched for are a little lighter than the rest of their verse, and a
  line too short for its verse starts a word or two before them (after an ellipsis) rather than
  cut them off. A verse read in another language than it was found in (the Аа button) has no
  words lit unless it has them too. Emptying the words brings the passage back. (The page's
  separate Search field is gone; `sp bible search` still lists verses for words.)
- The page follows what is typed in the reference field a moment after typing stops, without
  waiting for Return (nothing goes on screen until a verse or slide is clicked, or picked and
  Enter pressed). While a book's name is being typed, the books it could be are offered under
  the field (arrows pick, Tab or Return takes one). Return looks the passage up, picks its first
  verse and gives the keyboard back to the show, so Enter puts the verse on screen, Space and →
  go on to the next, ← back, and ↑ and ↓ pick another without putting it on (on the page,
  once something is on screen, ↓ and ↑ go on with it as → and ← do) (a reference not
  understood keeps the keyboard in the field instead). Leaving the field with a reference in it
  (Escape, a click beside it, Tab, a key that clears the screens) picks its first verse just as
  Return does, so the verse marked on the page is the one Enter shows; a verse clicked is picked or
  shown instead, and words, a book without a chapter or a chapter there isn't pick nothing. While the
  verses found for words are listed over the passage, a verse picked in it is out of sight: Enter and
  Next don't show it, and say that no verse is picked, until the list is closed. With something on the
  audience's screens Escape does there what it is set to do in Settings › Keys (Clear All, Clear Slide), leaves the
  field in the same press and keeps the verse picked, so Escape and Enter show the next verse, and
  Show Again brings back the one cleared; set to nothing, or with nothing up but the stage message,
  which stays, it only leaves the field. With the books listed
  under the field it closes the list and nothing else. Held down, there and everywhere in the
  app, Escape does one thing: closing a menu, Settings or the find box never goes on to clear the
  screens until it is pressed again. Return held down answers no question and presses no key of the
  window until it is pressed again; in a text it goes on making lines. In the Bible view a letter or number
  typed with no field taking the keyboard starts the next reference in the field (so "ps 23"
  typed after Return goes there); it never jumps the song on screen to a group, as letters do in
  the Service view. Command-2 or Command-B (Ctrl elsewhere), from anywhere, goes back to the field
  with its words selected, ready for the next reference.
- History, the other side of the left column, lists the passages that were on screen, newest
  first, named in the operator's language, with the time (or the day, for earlier ones): the
  passage asked for, not the chapter its slides were made from. One click brings a passage back,
  its first verse picked. It is kept between starts, holds the last hundred, and Clear
  history empties it.
- Up to four translations on one slide, lined up by verse using the standard versification
  tables. As this is set once and seldom changed, it is folded into one line, TRANSLATIONS with
  each Bible's short name (where it goes, on hover); Change opens it as rows, each a Bible (or
  None), the box its verse goes in and the box its reference goes in, with its licence and ×
  to take it off; + Another translation adds one (up to four), Manage Bibles… opens the Bibles
  window, and Done folds them again. The app remembers which.
- A passage too long for its slide is split where its words fit, measured with the Bible template
  they are drawn with, and never set smaller than 70% of the size the template gives them (or than
  its smallest size, when that is larger). Verses are kept whole while they fit; a verse too long
  for one slide goes on over the next, cut at the end of a sentence, else at a comma, else between
  two words. Two languages are cut into as many parts, so they stay side by side, and each slide
  names its own verses. Next, a clicker, a phone and `sp` go through the parts one by one. Another
  theme splits the passage again, as does a change to its Bible template once it rests; the slide on
  screen keeps its words, and Next goes on from it. The whole passage on slides of several verses
  isn't split again until it is off the screens. The split goes by the main theme's usual Bible
  template only: a theme version, or a screen with a theme of its own, may still be too small for a
  slide. A slide whose words still don't fit has a "!" on its picture, and in place of its dot in
  the slides' two lists; pointed at, it says what to do.
- Options opens a panel: what each slide shows (one verse, or the whole passage), verse numbers,
  the translation's name, where the reference goes (on every slide, the whole passage on every
  slide or the last, or none) and the theme, beside a preview of the first and last slides that
  changes as they are clicked (the passage showing, its own slides, or two sample verses). Manage Bibles… opens
  the Bibles window. ‹ and › make the passage a verse longer at either end.
- The books, two ways, chosen with a small switch at the right of the Book heading (a grid of
  keys, or lines), kept between starts. The **keypad**, the first look: all 66 books as small
  keys, every one a click away, named short in the operator's language (`Gen`, `Exo`…; `Быт`,
  `Исх`…; `Бут`, `Вих`…; the whole name on hover), a little room between the Testaments, those
  the first translation lacks darker; under them the chapters of the book open, then the verses
  of the chapter open ("⇧ for a passage"); the column scrolls. The book and chapter open, and
  the verses of the passage, are lit in the lighter grey every choice that is on has, with its
  faint inner edge. The **lists**: book, chapter and
  verse side by side, each scrolling on its own and opened on what is chosen, the books named in
  full under Old Testament and New Testament (a long name ends in an ellipsis), the chosen row a
  well with a faint ring. Both do the same: a click on a book loads its first chapter, and a
  single click on a chapter that chapter, the whole chapter being the passage; a click on a verse
  then makes that verse alone the passage, and Shift-click makes a passage from the verse clicked
  before. What a click loads has its first verse picked, so Enter puts it on screen and Next goes
  on through its chapter; one click puts nothing on screen. A double-click on a verse is one click and
  Enter: the verse is looked up as one click looks it up (the verse alone is the passage, named
  so in the title, History and Add; with a slide a verse its slides are its chapter's, so Next
  goes on to the next verse), and put on screen as Enter puts the verse picked on. Where another
  Bible numbers the verse in another chapter (Romans 16:25 beside the Synodal) it is still that
  verse, and where there is no such verse it says so, as one click does. Hovering over a verse
  says so ("Click to pick. Double-click to put it on screen."; in the lists, also "Shift-click
  another for a passage."). Two quick clicks on two different keys (a chapter, then a verse; a
  verse and the one beside it) are two clicks, as the clicks are too far apart for a
  double-click; and a double-click counts only when its first click picked the same verse, so a
  key that moved under the pointer as the column scrolled is only picked. The
  passage showing is lit, however it was looked up. Chapters and verses are numbered as the page
  is read (see above), and what a click opens is kept named in that language.
- Four Bibles ship with the app (King James, World English, Berean Standard, Russian Synodal)
  and seventy-seven more can be downloaded, in 29 languages (among them the Russian Open Bible,
  a modern Russian translation, the Chinese Union Version, 개역한글, the Statenvertaling,
  Károli, Biblia Gdańska, Diodati and Riveduta, and twenty-eight in English). Options › Bibles opens the Bibles window: a search box,
  the Bibles installed (each with Remove, but for the four built in), and every Bible that can
  be downloaded, grouped by language and written in it, with its terms and an Install button
  that shows the download going on. **The languages you use come first**, under Your
  languages, then the rest under Other languages, in the order they were: the languages the
  church shows (the setup's Languages step, kept as `church_languages`), the app's language as chosen in Settings › Language (with
  This computer's, the computer's own), the computer's other preferred languages (a Mac's
  preferred languages, Windows' language list, `LANGUAGE` elsewhere), then the languages of the
  Bibles you installed (the four built in don't count, as every copy has them). Languages are
  matched by their codes, so `ru-RU`, `rus` and Russian are one. With none of yours to show
  (all installed, or none matches the search) the list has no headings, as before. `sp bibles`
  lists them in the same order, under the same headings. Removing a Bible a translation row shows takes that row
  away and gives the boxes out again; removing one no row shows leaves every row's boxes as
  they were.
- **A Bible file the church has installs too**, in the formats other programs keep Bibles in:
  Zefania XML, OSIS XML, Beblia XML, XML marking books, chapters and verses with `<b>`, `<c>`
  and `<v>`, USFM (eBible.org's main format: a folder or zip of `.usfm`/`.SFM` books), USX and
  SoftProjector's Bible files (`.spb`), each as a file or zipped, as well as the app's own
  `.spbible`. Drop it on the window, choose
  it with the Bibles window's Install from File…, or `sp bible install FILE`. What it is comes
  from what it holds, not its ending (only a file ending `.spb` is always taken for
  SoftProjector's). It becomes one of the app's own Bibles, kept offline: the
  publisher's words without notes, cross references, Strong's numbers, headings or footnote
  markers, words of Jesus as plain words, a verse split over several parts joined, a psalm's
  title at the start of its first verse. Books are found by the format's codes (or by name, in
  English, Russian or Ukrainian); books beyond the sixty-six are left out and named. The verses
  keep their numbers, and how they are numbered (as English Bibles, the Russian Synodal or the
  Hebrew and Greek) is judged from the chapters' lengths, the Psalms telling the Synodal apart,
  so a Synodal-numbered Bible lines up with English ones as the built-in Synodal does. Where
  the standard numbering tables put a verse beside the wrong words (Proverbs 13:14-25, 2
  Corinthians 13:13-14, Psalm 90:1, Isaiah 64:1 and a few single ones), the app has its own
  short list, used only for a Bible whose chapter is as long as the list says. A Bible that
  divides some chapters as another numbering does (Segond has the English Exodus 21 and 22,
  Kulish's the Synodal 1 Samuel 23 and 24) has those chapters matched in that one, told from
  their lengths when the Bible is read. The
  name, short name, language and terms come from the file (or from eBible's `copr.htm`, a
  Door43 `manifest.yaml` or a Bible bundle's `metadata.xml` beside the books); where the file
  doesn't say, a small sheet asks for them, filled in from the file's name and the alphabet of
  its words. A SoftProjector Bible brings its title, abbreviation and information (shown as its
  copyright) but doesn't say its language, which the sheet fills in from its words and its
  books' names (Ukrainian or Russian by the letters only one of them has) for you to check;
  its books are found by their numbers, 1 (Genesis) to 66 (Revelation), unless their names list
  them in another order. A `.spb` of the older kind, without the line saying its version, which
  SoftProjector itself no longer reads, is refused saying so, as is one of a newer version than 1, and a
  broken line (a verse of a book the file doesn't list, a verse without its numbers) is refused
  naming the line. A notice says what came in: "Installed King James (Authorized) Version (66 books,
  31,102 verses), numbered as English Bibles are, judged by its Psalms; 3 verses were empty."
  The file is read on a thread of its own, so the window never waits on it ("Reading
  bible.zip…" until it is in). The same Bible installed again replaces the copy installed
  before, which goes to the Trash ("Replaced your earlier …"); one never takes the place of a
  built-in or offered Bible, and neither does a `.spbible` file that names one (it is kept
  under a name of its own, unless it is the very file offered, checksum and all). Several files
  dropped together that don't say what they are are asked about one after another. The files
  are read with limits (size, a zip's entries and what they unpack to, how long a verse or a
  book's name may be; a zip whose files overlap is refused), only plain files and folders are
  opened, and nothing a file declares or names is expanded or fetched.
- One click keeps a passage: + Add puts it in the playlist in front (its tooltip names the
  playlist; the ▾ beside it lists the other playlists, then **New Playlist…**, which makes one
  with the passage in it, brings it to the front and opens the Service view with its name ready to
  type), to be brought back with the same settings. The same passage in the same translations
  added again (read again later) goes in again, and the notice says so ("Added John 3:16 to
  Sunday again."), as `sp bible REFERENCE --add` does; the same verses in other translations are
  another passage. It keeps the
  passage asked for (John 3:16), never the chapter round it, named in the language it was typed
  in with that language's numbering, which is kept beside it with the Bible it is counted in, so
  it opens as the same verses
  whatever the Bibles' order or the language chosen (so does the find box's Command-Return, and
  History). A passage kept before this opens in the first translation's numbering, as it did.

![The Bible page: Psalm 23 in the King James Version with the Russian Synodal under each verse (Psalm 22 there), verse 1 highlighted and on screen, beside the list of books, chapters and verses](images/bible.png)

## Editing
- **Edit always opens something.** Command-3, the Edit key in the top bar and View › Edit open
  the song chosen in the Service view (at the slide picked out, or the slide on screen when it is in
  that song). When that song can't be edited (it has no slides, or it is a Bible passage or the
  VoxLive item, which the app makes), Edit opens the song on screen, then the first song of the
  playlist in front, then the first song there is; with no song at all a brief cue says how to make
  one. The song and slide lists open with the chosen song and slide already in view.
  On a Mac, Command-3 had stopped reaching the menu bar's Edit; it does again.
- **Moving slides.** Drag a slide to another place in its song, in the Service view's grid or the
  Edit view's list; an ink line shows where it will go (before or after the slide it is dropped
  on, by which half of it the pointer is over, in that slide's group), the slides being moved go
  faint, and the list scrolls when the drag nears its top or bottom. A press that barely moves
  is a click. Under an arrangement a slide moves only among its own group. Pick out
  several (Command or Shift) and drag one of them to move them all, in their order. In the Edit
  view, what is dragged is named beside the pointer (its number and group, or how many), as
  the playlist's items are; letting go away from the list, or Escape, leaves the slides where
  they were. The slide on screen stays on screen; Undo puts them back. A drag between slides
  still draws a box to pick them out.
- The Edit view lists the song's slides in the order written, as pictures with a strip under
  each: its number, a dot in its group's colour, and its group's name (and label). The slide
  open has a ring round it, the one on screen an orange strip, slides picked out a faint ring,
  and a slide switched off is dimmed. The keys over them act on the slides picked out, or the
  one open: Add puts a new slide just after the one open, laid out like it with its boxes
  empty, and opens it; Duplicate puts copies just after the last of them and opens the first copy;
  Delete goes at once, Undo putting them back (it is off when it would take every slide), and the slide after a deleted
  one opens in its place; ↑ and ↓ move them one place, into the group they move into. A
  double click on a slide, or Rename Group on its right-click menu, retypes its group's name
  in its strip (a group's colour follows its name); the menu also has Duplicate (with its key,
  Command-D, which does the same with no object selected on the slide), Delete,
  Move Up and Move Down. ↑ and ↓ open the slide before or after (with no object selected).
  Shift-click picks out the slides from the one open to the one clicked, Command-click picks
  one out or puts it back, as in the Service view and the lists of songs and media; the slides
  picked out move together when one is dragged, and Cmd-C copies them. While a question is
  open in the Edit view (whether to delete slides, a prop, a stage layout or a template),
  Delete, the arrows and the other keys wait for it and change nothing behind it.
- An editor for a song's slides: move, resize and restyle text boxes, with alignment guides
  and a safe-area edge, multi-select (Shift or Command, or drag a box around them), copy and
  paste, undo, renaming by clicking a name, font search, and typing straight on the slide.
- Character spacing, line height, paragraph spacing, baseline and margins for a text box, in
  the Text tab's Spacing and Margins rows.
- **Styled words inside a text box.** A text box keeps a list of spans beside its words: a range
  of characters and the look that differs there (font, size, weight, italic, underline, strike,
  colour). Offsets count characters (Unicode scalar values), not bytes or UTF-16 units. A span
  overrides the box's own look, which overrides the theme's, so a theme change still reaches
  every setting not made by hand; alignment, line spacing, margins and bullets stay per box.
  Spans are saved only when there are some (an older file is saved unchanged), checked when a
  file is read (sorted, apart, inside the words, at most 512; anything wrong is dropped), follow
  the characters through caps, bullets and line changes, and shrink and grow with the box. Every
  change to a box's words goes through one function that moves, cuts and joins them.
  In the Edit view, a double click on a text box types in its words where they are, drawn as
  the screens draw them (the same font, size, colour, outline, shadow, alignment and line
  breaks), with a caret, a selection and a thin frame added. The arrows, Home, End, Shift to
  select, a drag, a double click for a word, Select All, Copy, Cut, Paste and Undo work on the
  words, and Enter starts a new line.
  Select words while typing in a box and the Text tab's Font, Size, B I U S and
  Colour (and Command-B, I, U, or Control where there is no menu bar) change only those words;
  with only a caret they change the whole box and every word takes the new value. The tab's head
  says "The whole box" or "Selected words" and quotes them; where the words differ a key is
  half lit and Size and Font say "Mixed". The words stay selected, with a soft blue behind them,
  while the inspector is used. Typed words take the look of the words before them, Escape
  puts the words and their looks back, Paste Style and Back to theme leave the words' looks
  alone, and **Clear word styles** takes them all off. A .pptx's bold, italic, sizes and
  colours come in as styled words. `sp slide style SONG N [OBJECT] key=value --chars FROM-TO`
  styles words from a script, and `sp slide SONG N --json` lists a box's spans.
- Text and shape fills can be a colour or a linear (at any angle, 0° to 359°, as a shadow's) or radial gradient to a second
  colour, set in one panel everywhere (Kind, Angle, To), opened from the ramp at the end of the
  colours: the words' Colour, a text box's Behind, a shape's Fill, a picture box's Behind.
  Every colour well opens a grid of swatches with the full colour picker under it.
- Shapes (rectangle, rounded rectangle, ellipse, triangles, rhombus, polygon, star, arrows) from
  Shape in the Add toolbar, each with a small picture of it before its name and the plain
  rectangle first, or a single key. A rectangle's corners are set with Corners on its Shape tab,
  from 0% (sharp, the plain rectangle) to 100% (the short ends fully round); the corner is a
  share of the shape's shorter side, so it looks the same at any size. Fill, stroke, shadow and flip for any object; spreading
  objects out evenly. An object's Opacity slider says how solid it is beside it ("75%", "75 %"
  in Spanish, Russian and Ukrainian), and a percentage can be typed there; the shadows' Opacity
  is written the same way. A large shadow blur fades smoothly around boxes and shapes, and the shadow of words fades evenly.
- **Media** on slides (Media in the Add toolbar, Insert > Media…, Shift-Command-I, or dropped on
  the editor from the Finder, several at once if you like): a picture,
  copied into the app's Images folder, or a video, which stays where it is and plays in its box,
  looping with its sound, while the slide is on screen (several videos on one slide all play); each can fit, fill or stretch to its
  box. A new one goes just above the slide's background (pictures, videos or a full-slide fill
  at the bottom of its layers, such as an imported PowerPoint slide's Background; a fill counts
  when its frame reaches all four edges of the slide), under everything else, at the bottom
  when there is none, so it never covers the words and the background never hides it; several
  dropped together keep their order. Right-click Media in the Add toolbar to place a picture
  or video from the media bin. The Picture or Video tab’s File button shows the original
  filename or the bin’s name. Choose another file there to keep the same box, size, fit and
  effects. Undo restores the previous file. The theme’s background picture can also be
  replaced and undone from its filename button.
  The Insert
  menu also adds a text box or any shape.
- **Web pages** on slides (Web Page in the Add toolbar, or `sp slide web SONG N URL`): a box that
  shows a live web page (added, it covers the whole slide and goes just under the slide's first
  words, over any picture behind them, or on top when there are none, so a click on the words
  still picks the words; it can then be moved, sized and restacked as any box; until it has
  something to show, the Edit view draws it as a dark see-through panel, 62% with a faint
  hatch, so what is behind it shows dimmed and what is in front at full strength, while the
  thumbnails keep a faint blue panel; picked, like any box, it keeps its place in the layers
  and only a thin white outline and its handles are drawn over everything),
  laid out at the box's size and see-through where the page has no
  background, so it can sit over the slide's background or under its words. Adding one picks it
  and gives the address field in the inspector's Shape tab the keyboard, so the address can be
  typed at once; until something is typed there or the field is clicked, Delete, Backspace and
  Undo still take the box away, as for any box picked, and Escape leaves the field with the box
  still picked. Only addresses starting with https:// open. The page of a song open in the window is loaded ahead, so it has
  loaded and drawn by the time its slide goes on screen; nothing shows on the screens until it
  has, and a page shown again isn't loaded again. Once loaded and drawn for the thumbnails, a
  page off the screens rests (no animation, next to no work) until its slide goes on screen,
  when it runs again at once; it keeps running while a slide is being edited. (A VoxLive
  screen's live display isn't kept: it closes as it leaves every screen.) On the screens, a page is
  copied as often as the screens show a picture while it moves, ten times a second once it has
  looked the same for a second (a caption page between lines), and a copy the same as the last
  doesn't make the screens draw again. The editor and the slide thumbnails show it
  too (a see-through globe until it has loaded). A page can't download anything, open a window,
  use the camera or microphone, or keep anything between pages; one whose own process stops is
  loaded again. Outside pages are blocked from reaching local addresses, even after a web
  box leaves a local page. Local addresses include local IP addresses, single-label names
  such as `router`, and names ending in .localhost, .local, .lan, .home.arpa or .internal.
  The rules depend on WebKit normalising IP spellings and do not cover preconnect, WebRTC or
  public names that DNS points to a local address. Songs with
  a web page are saved as version 3 of the song file; older SoftPresenters say to update.
  Pages are drawn by WebKit on the Mac, WebView2 on Windows and WebKitGTK on Linux.
  Moving content such as a scrolling ticker can look uneven on the Mac. Windows needs
  WebView2 Runtime 131 or newer. Linux uses the system's WebKitGTK 4.1 and requires its
  web process sandbox to start. On Windows and Linux, Notices gives one entry per shared
  refusal to open web boxes. The Web Page tab shows the box's refusal and says that a
  page can't open files, print, or use the camera or microphone. The page's sound goes
  to the computer's speakers.
- **NDI sources** on slides (NDI Source in the Add toolbar, in slides,
  props and stage layouts): a box, over the whole slide and under the words when added, and
  see-through until it has a picture, as a web page box is, that shows a live NDI source from the network. It is set up as a web page box is: adding one picks it and gives the inspector's
  Source menu the keyboard. The menu lists the sources found (as "Camera 1 · STREAM-PC"), with
  Look again beside it; SoftPresenter's own NDI outputs are never offered (a source shown in
  a slide would show itself). One line under it says what is so: how many are found, that it is
  still looking, that NDI isn't installed (with Install NDI… under the line, which opens the
  Install NDI window), or, in amber, that the chosen source isn't sending. Then Fits
  (Fit, Fill or Stretch), Quality (Full, or Light: the sender's smaller picture, less network
  and less of the computer) and Sound (Off or On; the setting is kept, and the box says
  "Sound comes later": the app has no way yet to play a source's sound, so none is faked).
  On the screens only the picture shows, with no tag, fitted to the box among the slide's
  objects in their order; in the editor and on thumbnails it has a small tag at its foot
  ("NDI · Camera 1"), a plain dashed box tagged "NDI · choose a source" before one is chosen.
  Always the newest picture: nothing is queued, so it never lags behind the room.
  *Receiving* starts when a slide with the box goes on screen (the slide, its layout behind it,
  a stage layout) or is opened in the editor, and stops when it has left both; a slide that is
  only in a list receives nothing and shows the small copy of the last picture the app saw
  (if any). A source in several boxes is received once, on a thread of its own, never the
  thread that draws the screens; looking for sources runs only while a box is selected in the
  editor or a source is being received, and for ten seconds after. *When a source stops* the
  screens hold its last picture for two seconds (a hiccup passes unseen), fade it out over half
  a second and show the slide without it, never a frozen picture; it fades back in when the
  source returns. The operator gets an amber notice ("NDI "Camera 1" stopped sending. Its
  slides show without it until it is back."), and the editor shows an amber dashed box tagged
  "· not sending". The runtime is the one on the computer (SoftPresenter's own install, or
  NDI's), opened as for sending. The
  remote page shows the box as drawn and can't add one (there is no remote command for it).
  Songs with an NDI box are saved as version 4 of the song file; older SoftPresenters say to
  update. Not yet: sound. `sp object add TARGET ndi` adds one.
- **AirPlay** on slides (AirPlay in the Add toolbar, in slides, props and
  stage layouts): a box, over the whole slide and under the words when added, and see-through
  until a device shows its screen, as a web page box is, that shows the screen of an iPhone, iPad or Mac whose owner chose this computer in Screen Mirroring
  (Control Center on the device). **Unofficial:** it works with Screen Mirroring (AirPlay) from
  an iPhone, iPad or Mac, but isn't made or supported by Apple, and an Apple update may stop it
  working; Settings says so beside the switch, and on Windows that SoftPresenter can't receive AirPlay there yet. It is off until switched on in **Settings ›
  AirPlay** (on a SoftPresenter Room box only its admin switches it on and off, with `mirror on` and
  `mirror off` at the box or from a page signed in with the password; a tile added or deleted there
  changes nothing, and a room phone that adds one is told that AirPlay is off for the room), where the name devices see ("SoftPresenter — " and the computer's name
  unless changed), **Ask me each time** (on unless changed), who is connected (with Stop) and
  the ports are. A device can never put itself on a screen: its picture shows only in a box the
  operator put on a slide, while that slide is on screen (and in the Edit view and thumbnails).
  With Ask me each time, a device that wants to show its screen is a question in the notices,
  “Anna's iPhone” wants to show its screen, with **Allow** and **Don't Allow**, in the
  operator's window only; unanswered for half a minute, the device is turned away and can try
  again; after Don't Allow it is turned away for a minute without another question (a notice
  says so the first time it tries), and one that asks and hangs up three times is turned away for
  a minute or two. With an AirPlay box on the screens the question says that the picture will show
  at once. Several devices can ask; the first allowed shows, and the others are turned away. The box holds
  the last picture for two seconds when the device goes, then fades, as an NDI Source box does;
  a screen that isn't moving stays as it is. Fits as a picture does (Fit, Fill, Stretch). A new
  box and a new tile show the device's screen whole, upright or sideways, and stay so when it is
  turned; Scale to Fill is in the tile's menu, and what the operator chooses is kept.
  The device's **sound** plays on the computer's sound output, in step with the picture, while its
  box is on the audience's screens (a box on a stage screen alone is silent) or its tile is on the
  media layer; it stops when the slide goes or is cleared, or the device leaves. The tile has the
  mute and the level every video input has. The inspector's Sound row turns it off for a box. A new box has
  it on; a box saved before there was any sound has it off until it is turned on. The volume keys
  on the phone change nothing here: the volume is the operator's. Films from streaming apps may
  show black. The device and the computer must be on the same network, and one that keeps
  devices apart (many guest Wi-Fi networks) hides the computer from the device. Everything that
  speaks to the device runs in a separate program beside the app (`softpresenter-mirror`,
  started only while this is switched on, under its own licence:
  [licences/screen-mirroring.md](licences/screen-mirroring.md)), which decodes with FFmpeg. A
  quiet test run never announces itself and listens on this computer only. From the command
  line: `sp mirror` ([cli.md](cli.md#airplay)). A song with such a box is written as
  version 5 of the song format, which earlier builds decline to open rather than lose the box.
  Interface words are in the app's five languages. On a Mac and in the Linux package; the
  Windows package doesn't hold the separate program yet.
- **Builds** (the inspector's Animation tab): an object can come on with a Dissolve, Fly In from
  any side, or Zoom, with the slide (after its transition and a delay) or on a click of Next,
  and leave with a Dissolve, Fly Out or Zoom on a click. Next sets a slide's click builds going
  in order before it moves on; Previous takes them back. Text can be delivered By Paragraph:
  one paragraph each click, or one after another with the slide. The tab is two rows that
  never move, Comes on and Goes off: each an effect (None, Dissolve, Fly, Zoom) and dots, with a
  line under it, two lines high, saying what will happen. The dots (greyed, saying Choose an
  effect first, while the effect is None) open the rest in a small panel over the rows: From
  or To for a fly, Starts (coming on), Lasts and Delay in seconds, and for text By paragraph.
  Click order is listed below. A picked box's white outline on the slide has a thin dark edge
  outside it, so it shows on a light backdrop or slide.
- A plus tile after the last slide adds a slide laid out like the one before it.
- Text can have a band of colour behind its lines (under each line's words, or across the
  box), bullets or numbers before its lines, and can scroll through its box like a ticker
  (left, right, up or down), from the dots on the Text tab's Words row (Lines: Breaks, Bullets,
  Scroll, Band, Covers).
- **The editor's backdrop**: a small swatch key beside Grid chooses what the Edit view draws
  behind the slide being edited: Checkered (the default: two dark greys in squares), As on
  Screen (black), Light (a light grey) or The Media on Screen (the picture on the media layer
  now, a video's still when it has one; greyed, saying No media is on screen, while there is
  none, and Checkered is drawn until media is on again). It shows only where the slide is
  see-through or plain black: a theme's own background colour or picture is drawn as on a
  screen. It is a view of the editor only (the slide, the theme, the small pictures and the
  screens are untouched), and is remembered on this computer.
- **The Text tab fits one screen.** Its rows: Font with Weight beside it, Size, Style, Colour,
  Align, Effects, Spacing, Fitting, Words, Behind, Shows (and Holds in a template). What is set
  once opens from a key on its own row as a small panel laid over the rows under it (or over
  those above it), so no row moves: the gradient of the words' colour from the ramp at the end
  of Colour; Outline's width and colour and Shadow's throw, opacity and colour from the dots
  joined to each switch; the margins, paragraph and baseline spacing and Reset spacing from
  Spacing's dots; Lines from Words' dots. One panel is open at a time; its key again, its ×, a
  click outside it or Escape closes it, and a change in it applies at once. A small dot in the
  accent colour on a dots key says something inside is not as it comes. Behind is the colour of
  the box itself, and the ramp at its end opens that colour's gradient (Kind, Angle, To),
  upward. A text box's own colour and gradient take precedence over its template box's
  background. Clearing the own colour lets the template's background show again.
- **The Font menu remembers what you chose.** The Font menu of the Text tab (the same one in every
  editor: a song's slides, a theme, a stage layout) lists the fonts chosen last at its top, the
  newest first, at most eight, above a line and then every font installed on this computer, as
  before. Choosing a font again moves it to the top. The list is kept with the settings
  (`recent_fonts`, `recent_fonts.rs`), so it is there at the next start; a font uninstalled since
  is left out until it is back. With words typed in the menu's search field the recent fonts are
  not shown, and the whole list is narrowed as before.
- **The inspector follows what is picked.** Its first tab is the object's own, named for what
  it is (Text, Shape, Picture, Web Page, NDI Source, AirPlay, Screen); then Box, the same
  seven rows for every kind: Place, Align (six keys that line it up with the slide, and with
  three or more picked two that spread them out evenly), Rotate with the two flips beside the
  angle, Opacity with its percentage, Effects (Outline and Shadow, each a switch with dots
  beside it that open its look in a small panel over the rows: Outline's width and colour,
  switched on at 4 points; Shadow's throw, opacity and colour; a shape has Shadow alone here,
  its outline being on its own tab, the same switch and panel), Order, and Object (Rename, Duplicate, Delete); then
  Animation, on slides and props. The colour in a box is set in one place: a text box's on the
  Text tab's Behind, a shape's on its Shape tab's Fill, and a box that shows a picture on its
  own tab's Behind. Box and Animation stay open when another
  object is picked. Every row has its name in small capitals at the left; colours are a row of
  swatches with a well for any other colour at its end; and a row that belongs to a switch
  (a build) stays in place, greyed, while the switch is off, so
  nothing moves when a key is clicked. Copy style and Paste style are at the foot of the Text
  tab, with Back to theme and Clear word styles under the dots beside them (on a stage layout,
  Back to stage look, which gives the box the look a new box of its kind starts with: an item
  its look in the first built-in layout that shows it, so a clock goes back to 64 points on the
  right and a timer to green, wherever it is and however big; greyed when the box has that
  look already). A shape's tab has a menu to change which shape it is, with each shape's picture, Fill, ending in the ramp to its gradient, Outline (a switch saying On or Off, with the Box tab's dots and panel), and Corners for a rectangle. In a template, a
  text box's tab has Holds: which of a slide's words it takes (the main language, the
  translation, a reference), or Fixed text, or a new kind of words named there. With nothing picked on a song's slide, the column
  shows the group the slide is in, with its colour and Change… (which opens the groups to choose
  from: the slide and the slides after it in its group become that group, as with Group in the
  slide's own menu, and Undo takes it back), then the slide's own Label, Template and Go to
  Next. A picture's or a video's tab names its
  file. The own tab of a box that shows a picture (a picture, video, web page, NDI source,
  AirPlay or screen) ends with Behind, the colour of the box itself: it shows in the bars beside
  the picture and while it hasn't arrived (for a box saved with a gradient, a ramp at its end
  opens it, as on a shape's Fill). With several objects picked, a row is there only if it applies to
  them all, and a change goes to them all.
- The keys over the Edit view's lists (Add, Duplicate, Delete, ↑, ↓) show their names where the
  three fit the column at the usual size. In a language whose words are too long for that, all
  five are picture keys that say their names under the pointer; the lettering is never made
  smaller to fit.
- **Linked Text**: a text box can show the clock, the date, a timer, the song's title, the
  slide's group, label or notes, the next slide's words, the stage message or the copyright line
  instead of its own words; the screens keep the time and timers up to date. Linked Text in the
  Add toolbar adds a box already linked to what is chosen, with the same choices in the slide,
  prop, theme and stage editors (a stage adds its own item for each where it has one). The box's
  Shows menu in the inspector, under Behind, offers the same, and opens as tall as the window
  has room for, so every choice is in view without scrolling; the timers sit together at the end
  under a Timers heading: the first one running, then each by name. What a link has to set is in
  the rows under Shows, the same in every editor.
  A theme layout's linked text shows each slide's own value (its song's title, its notes, the
  time…), and is never the layout's fixed text.
  For a clock, Hours selects Automatic (the computer’s 12- or 24-hour setting), 12-hour or
  24-hour, and Seconds switches seconds on or off. Every clock keeps its own choices, on
  slides, announcements, props, theme layouts and stage layouts. New clocks start with
  Automatic and seconds off.
  Older slide clocks open with Hours set to 12-hour and seconds off. Older stage layouts
  keep their saved choices.
  For a box linked to a timer, Format under Shows selects Automatic, hours, minutes and seconds,
  minutes and seconds, minutes only or seconds only. Minutes only shows whole minutes, so a
  timer less than a minute past zero still shows 0. Each box keeps its own choice. The box
  shows the timer's time and never its name. On the screens it shows the time now. Where
  nothing is kept up to date (the slides' pictures and words, a prop's picture, the phone
  page's pictures) it shows the time the timer starts from, in the box's Format: a five-minute
  countdown shows 05:00. If the timer has been deleted, the screens show nothing there and
  those pictures show [Timer]. A box set to the first one running shows nothing while no timer
  runs, and [Timer] in those pictures. On the stage, a layout's timer shows its time alone, in the
  Format chosen for it in the layout's editor (the same menu, Automatic to begin with).
  For a box showing the slide's notes, Lines sets how many show, from the top (0, the first,
  shows all of them). For a box showing the next slide, Songs and Bible set which words it
  shows, as for the stage's current and next slide. The
  words of the slide on screen and the next one show their linked text filled in, as the
  screens do, and so does the Announcements layer.
- **The Add toolbar** over the slide, in every editor (a song's slides, props, templates and
  stage layouts): one rounded well floating over the slide, with the caption ADD and
  a flat key for each kind of thing the editor can add, its picture beside its name: Text,
  Shape, Media, Web Page, NDI Source, AirPlay and Linked Text, with Words Box over a template
  and Screen over a stage layout (the full name is what a screen reader says; the tooltip says
  what a click does). One click adds; a key with a small ▾ after its name opens its choice
  under it (which shape, what linked text shows, which box, which screen), and Media asks for
  the file in a file window. Each key is as wide as its name. The well is centred over the
  slide, 34 points above it, the two centred together in the canvas. In a window under about
  1250 points wide the caption is left out and the keys are tighter; where the names still
  don't all fit (a small window, or longer names in another language), every key shows its
  picture alone and says its name under the pointer, never some of each. Which it is depends
  only on the window's size and the language, never on a click. Zoomed in, the well stays at
  the top left of the canvas while the slide moves under it. Undo takes back anything it
  added.
- Copy and Paste work with pictures, videos, shapes, text boxes and mixed selections across
  song slides, templates, props and stage layouts. A box that shows an audience screen can
  only be pasted onto a stage layout. Objects keep their position when pasted into a
  different slide or layout. Another paste on the same canvas moves the copies a little
  down and right, and Undo removes one whole paste.
- In the Edit view: rulers numbered in the slide's pixels, showing the selected object's
  extent; Zoom (Fit, 25% to 200%, or pinch) with two-finger scrolling around a zoomed slide; and
  Grid, which shows a grid that boxes snap to.
- **Edit Words** (Control-R, View › Edit Words, Edit Words in a song's menu, or its button beside a song's title): the song's words as text, to type
  into; the slides are rebuilt from them. Each slide stays with its words, wherever they now
  are, with its look, pictures, label, notes, actions, macros, hot key and timing: a verse put in
  before it, moved or corrected takes nothing from it. A verse parted in two is two slides that
  look the same, the first with the label, notes, actions, macros and hot key; two put together
  are one slide with the look of the first and the notes, actions and macros of both, on if
  either was; when the second had a picture, text boxes, a look, a transition, timing, a label or a
  hot key of its own that goes, a notice names it, and Undo brings it back. A slide
  without words (a picture, a page of an imported deck) isn't in the text and is never taken
  away by it: it stays between the same slides. A song with a verse and a chorus sings the chorus after each verse (see
  Arrangements). Cancel, or
  Escape, closes it without keeping what was typed, and clears nothing on the screens. Done
  with nothing typed changes nothing. Words left there without Done, as another song opened,
  come back when the song's Edit Words opens again. At quit, words typed there and not finished
  are put in the song. If its words were changed some other way since they were opened (in its
  file, from a phone, by `sp` or an assistant), Done and a quit both put the words typed in a copy
  beside it ("Song copy") and the song keeps its own; after Done a notice says so.
- **Cmd+N** makes a new song. HTML character references such as `&#39;` become ordinary
  characters in a new song's title and words, in imported text lyrics, and when pasted into
  a slide's text or Edit Words. Existing library songs are repaired when the app starts.

![The slide editor: a song's slide in English and Russian with the Russian box selected and the inspector's Text tab open](images/editor.png)

## Themes
- A theme decides where each kind of text goes and how it looks. It has any number of
  templates, each a set of named boxes, and each says what it is for: **Songs** (a song's slide
  uses, of these, the one that suits it, two languages or one, unless you pick one from the
  slide's right-click menu) or **Bible** (the one Bible slides use). Right-click a template to
  change what it is for.
- Songs and Bible slides are drawn with the **main theme**, marked MAIN in the list;
  right-click a theme to make it the main one, or to duplicate it.
- **A theme for each screen.** An audience screen (a display, a window or NDI) can draw with a
  theme of its own: the same words, laid out its way (a lower third for the stream, say), with
  that theme's Bible template for Bible slides. Set it in Settings › Screens › Theme, or
  right-click a theme › Use On, which ticks the screens that draw with it; the others use the
  main theme (or a song's own). Under the main theme, the screens that draw with it are ticked
  and greyed, "Follows the main theme", since unticking one would leave it on the main theme;
  one on another theme can be ticked, which puts it back on the main theme.
- **A screen shows only the boxes its theme has.** Words go in the box made for them, by its
  name (Main, Translation, Reference, or one of your own, as a Bible row chooses): words a
  screen's template has no box for are left off that screen, on every kind of slide and every
  screen, rather than drawn in the Main box over its words (a third Bible translation on a
  lower third made for two; a song's translation under a template with only a Main box). A
  text box added to a slide (one with no role) and a box moved to a place of its own show as
  ever, in the Main box's look. Under a template whose Main box was deleted and replaced by one
  of your own, words with no box of their own go in that box, the main words first, if no other
  words have it; never over the translation or the reference. So a template whose only box is
  one of your own (a lower third made with a text box added in the Theme Editor, even one named
  Main) shows the main words in it and leaves a song's translation off, rather than drawing it
  over them (GitHub #3); used for Bible slides, it shows a passage's first translation only,
  without its reference or the other translations, and Not shown with this template's Add a
  Box (below) brings each back. A template with no boxes at all leaves nothing out. The main
  words keep their box (Main, or the one of your own that took its place) even on a slide
  where they were moved to a place of their own, hidden or left empty, so other words never
  fall into it, as under a template with only a Main box. Nothing is saved for it: it works on every theme as it is (`ThemeTemplate::shown`,
  drawn by `sp-render`'s `draw_objects`). The Theme Editor says what a template leaves out: with
  nothing picked, the theme's own rows have Not shown with this template, naming each kind of
  words in use that the template has no box for (as the main theme calls its box: "Spanish
  verse", or Translation), each with Add a Box, which adds a box for them as the Add toolbar's
  A Box for Words does. In use are the boxes the Bible page's translations go in, for the
  template a Bible slide would be drawn with, and a song's two languages when a song has both,
  for the template such a slide would be drawn with (so One language says nothing while Two
  languages is there). A template that leaves nothing out has no such rows, and a version's
  templates are not asked (`left_out.rs`).
- **SoftPresenter Sans** is the default typeface for slides: Regular, Bold, Italic and Bold Italic
  are built into the program (an open licence, [docs/licences/softpresenter-sans.md](licences/softpresenter-sans.md)),
  with Latin, Cyrillic (Russian, Ukrainian) and Greek, so slides wrap the same on a Mac, Windows
  and Linux. New themes, the built-in theme and new stage layouts use it; a saved theme, slide or layout
  that names another font keeps it. It comes first in the Text tab's font list.
- **Calibri and Calibri Light, where the computer hasn't got them:** their words are set in Carlito,
  whose letters are as wide as Calibri's, so the lines of a PowerPoint file break where they did;
  words in Calibri Light come out heavier (an open licence,
  [docs/licences/carlito.md](licences/carlito.md)). It is built into the program and isn't in the
  font list; the slide keeps the typeface's name, and the app still says that the font is missing. A
  Calibri or Calibri Light that is on the computer is used, and other missing fonts are replaced as
  before.
- **A typeface named by one of its faces**, as PowerPoint files do (Calibri Light, Segoe UI Light, Arial
  Black), is that face on Windows and the Mac too, where the computer counts it among the weights of
  Calibri, Segoe UI or Arial. Bold words in it are in the bold of that family, and italic ones in its
  italic, where the face has none of its own. It isn't in the font list by itself. The named weights of
  variable fonts (Bahnschrift Light) are not found so.
- **The window's own typefaces** are built into the program too: Inter for ordinary words and
  JetBrains Mono for numbers, clocks and key labels (open licences,
  [docs/licences/interface-fonts.md](licences/interface-fonts.md)), with Latin and Cyrillic. The
  window is set in the same letters on a Mac, Windows and Linux. A letter neither has (Hebrew
  or Arabic, say) comes from the computer's own interface font, where that has it. The Bible
  page's book typeface is still the computer's own.
- The built-in theme has a template for each: two languages and one for songs, and one for
  Bible slides (the Russian Synodal verse and its reference on top, the King James Version and
  its reference below, in SoftPresenter Sans on black; its settings live in
  `crates/sp-model/themes/bible.sptheme`). The **Blank** template adds no boxes or background.
  It comes first when choosing a template for slides. Choose it for free-form slides. It shows
  the slide's own objects, including text boxes you add or move to a place of their own. The
  built-in theme can be changed and saved, and not deleted.
- The built-in theme's words are white and bold for the main language and a warm light grey
  ("Stone", `#D2CEC6`) for the second, each with a thin black outline (2) and a soft black
  shadow falling straight down, so they hold on a bright or busy picture and stay quiet on a
  dark one. The reference line has the same outline and shadow. Saved themes keep their own look.
- Seven sample backgrounds (five stills, a stand-in for a camera shot and a looping video) come
  with the program, drawn for it and free of any licence ([`assets/backgrounds`](../assets/backgrounds),
  [docs/licences/backgrounds.md](licences/backgrounds.md)). The Mac app carries them in
  `Contents/Resources/Backgrounds`. They are not in anyone's media bin by themselves; the
  media strip offers them (see Media bin). **Add the Sample Backgrounds** is the last item of the
  menu beside MEDIA, after New Media Playlist…, shown only while any of the seven is not in the
  bin; an empty bin offers **Or use the sample backgrounds** as a second button beside its big
  one. The + stays one click to the file picker, and the first-run setup has no step for them.
  Adding copies each missing one into the library's Media folder as any added file is (so it can
  be renamed or deleted, and survives an update), puts it in the bin and gathers them in a media
  playlist called Sample Backgrounds (made if it isn't there), which opens in the bin: Still,
  First Light, Night Blue, Evening Hills, Olive, Room Out of Focus, Drifting Light, the last a
  video with loop on. Each item remembers which sample it is, and the playlist is marked as
  theirs even if renamed, so adding again puts back only the missing ones into the same
  playlist, never a second one. A file of the church's own with a sample's name is never
  written over (the copy is numbered). One Undo takes the whole add away (the files copied, the
  bin items and the playlist, and the strip shows what it showed before); Redo puts it back. The
  remote page refuses it (the sample backgrounds are added at the computer); `sp media samples`
  does it.
- Themes from before templates said what they were for keep working: the template Bible slides
  used is brought into the main theme as its Bible template, looking as it did, the first time
  the app starts.
- The theme editor works as the song editor does: the Add toolbar and pictures or videos
  dragged from the Finder. Its Words Box key adds the main language's, the translation's or a
  reference's box, of those the template has none of yet. A template's shapes, pictures and videos (a logo, a bar, a
  moving background) are drawn behind the words on every slide that uses it, and a video in
  one plays while such a slide is on screen. Dragged above the text boxes in the Objects list
  (or moved there with Bring Forward or Bring to Front), one is drawn in front of the words
  instead, on every such slide: a shape, picture or video sits behind all the text boxes or in
  front of them all, since the words on a slide are the slide's own, so the list's ink line
  shows the nearer of the two, and Bring Forward and Send Backward take it past all the boxes
  at once. A new one starts behind the words.
  **What a box holds is never made from its name.** In the Theme Editor every text box has a
  small grey tag in its top left corner saying what it holds (Main, Translation, Reference, a
  kind of the template's own, or Fixed text); the tag is drawn by the window, never on a screen
  or in a thumbnail. A new text box (the T key, Add Text, a paste, Duplicate) holds the first
  that is free of Main, then Translation (on a template Bible slides are drawn with: Main, then
  Reference). With both taken it is fixed text: words typed into the template itself
  (double-click the box), the same on every slide drawn with it, kept in the theme's file among
  the template's shapes and pictures with a whole look of its own (themes saved before read as
  they did). A pasted or duplicated box keeps what it held when the template has no box for
  that; otherwise it follows the same rule. A kind of the template's own is made only on
  purpose: the Text tab's Holds menu ends with Fixed text and New kind of words…, with a name
  to type. The boxes the Bible page puts each translation in are as they were. A box of a
  template's own whose name is one of the app's boxes' (from a theme saved before) is called
  so wherever it is named by its role ("Main (own box)"). A template saved with such a box
  named Main and no Main box (a copy of the Main box, the original then deleted) has that box
  made its Main box when the theme is read, so a version drawn with it no longer leaves a
  song's main words off the screen. A template Bible slides are drawn with is left as it is,
  since the Bible page keeps the boxes its translations go in by their names.
  **A line under the canvas** says, in plain words, what the open template leaves off the
  screens, with a key that mends it: a template for songs with no Main box ("No Main box: songs
  shown with this template won't show their main words", Add a Main Box, or, where a box of the
  template's own is called as the Main box is, Make "Main (own box)" the Main Box; or, where the usual
  look still puts the main words in another box, which box, with Make It Main), and a version's
  template that leaves out words the usual template for the same slides shows ("This version
  leaves out Translation, which the usual template shows", Add a Box). Each is worked out by the
  functions the screens draw with (`left_out.rs`). The line's room is always there, so nothing
  moves when it has something to say.
  **Real song**, at the right of the status line, shows a slide of a song from the library on
  the canvas, drawn by the function the audience screens draw with, in the version whose
  templates are open: words the template has no box for are missing there as on the screen,
  while the boxes' outlines and tags stay and the template can still be changed. The menu after
  it chooses the song (the song open, or else the first with a translation, until one is
  chosen). The slide is the song's first that the screens would draw with the open template
  (one with a translation, if there is one); when they draw the song with another template,
  the line says which, and the canvas keeps the sample words. A template songs are not drawn
  with has both keys greyed (`theme_preview.rs`).
- Templates can be added, duplicated, renamed and deleted. Changes save as you make them.
- A theme can have a background colour and a picture behind its slides, set when no box is
  selected in the theme editor. The picture shows while no media is on. Blank skips both.
- **Theme versions.** A theme can keep a named version of its templates beside its usual ones,
  for a moment in the service: "Offering", say, with the words moved up and a giving picture
  where the translation was. The name is shared across themes, so one switch changes every
  audience screen whose theme has that version, each its own way (the room's theme and the
  stream's); a screen whose theme has none, or no template of it for the slide's kind (songs or
  Bible), keeps the usual look. While it is on, a version's template wins over one a slide
  names, and words it has no box for are left off. Only the slide changes: props, messages and
  the copyright line keep their look.
  - **Making one**, in Edit › Themes, whose left column has the slides view's look: THEME with
    + and the themes as rows (MAIN on the main one; a right-click has Make It the Main Theme,
    Use On, Rename…, Duplicate and Delete…), then TEMPLATES with a switch, Usual | each version
    the theme has, and + Version. That opens "Add a version to …": a name, offered from the
    versions other themes have ("use the same name so the screens switch together"), and
    copies of which templates it starts from (the song templates, the Bible template); the
    first copy opens on the canvas. With a version picked, a line says it is used while that
    version is on, with ⋯ for Rename… (in every theme), Add a Copy Of ▸ and Remove It From the
    theme (at once, with its templates; Undo puts it back). Add, Duplicate, Delete (at once; Undo
    puts it back, and the last template of a version takes the version with it, and back), ↑ and
    ↓ act on the templates shown; each is a picture
    with a strip (its number, name and what it is for: Songs, Bible, Songs and Bible, or By
    hand), and a right-click has Used For, Rename…, Duplicate and Delete. The canvas is titled
    with the theme, the version and the template.
  - A song or a passage in a playlist can be set to show in a version, from the **version
    button** among its title-bar tools (the theme icon, in the lighter grey while one is set,
    orange while the item is on screen in it), or the **Version** section of its ⋯ and
    right-click menus (in the playlist and on its title bar): the usual look or a version, picked
    with one click, and Keep It After This Item. When it goes on screen it brings
    the version, and its tiles are drawn in it. If you change the setting while the item is on
    screen, the next slide you show from that item takes the new look. Its row in the playlist
    has the version's name in a small pill under its title, lit orange while it is on screen
    in it. This is the
    playlist's; the song itself doesn't change.
  - **By hand**, the button beside Continuous (the theme icon and ▾, lit while a version is on,
    its tooltip naming it) switches the screens to the usual look or a version, keeps it until
    switched back, and has Make or Change Versions… (Edit › Themes).
  - A version can also be switched on by a macro step ("Use the Offering version", "… until
    switched back", "Back to the usual look") or from the command line (`sp version use`).
  - When the next item goes on screen it is back to the usual look, unless the version was kept;
    then it stays until switched back. Switched on with nothing on screen, it waits for the next
    item.
  - Each theme file keeps its versions' names and templates. A version no theme has any more is
    gone, and items set to it show in the usual look, keeping their setting: put back (Undo),
    the version shows them again. An older SoftPresenter opening the file
    draws the usual look.

![The theme editor: the Built-in theme's Two languages template with its main box selected, and a second theme, Lower Third, in the list](images/themes.png)

## Getting started
- The first start (and the first start after updating, on a Mac set up before there was a
  setup) opens a short setup that fills the window: a welcome (with the app's own language, and
  "Coming from SoftProjector?", unanswered on a first start: a Yes or No that differs from how
  things stand sets the key layout, Like SoftProjector or Standard, makes Show a slide with
  follow it again (a double-click, or one click), and sets the end of a song's mark, only when
  the setup is finished on Ready, whose Keys line says what the keys will be),
  then five steps numbered along the top, each fitting a window of 1100 by 700 with nothing to
  scroll, its keys in the same places on every step (Back, Skip, and the way on). **1
  Languages:** which languages the church shows (English, Español, Русский, Українська, Deutsch,
  the computer's own chosen to start with) and which is on top, beside a slide that shows the
  order; the answer is kept (`church_languages`, which `sp settings set church_languages=ru,en` sets
  too) and chooses what the next two steps recommend.
  **2 Songs:** Already on this computer (the search Settings › Song files › Find songs on this
  computer makes, with Look on This Computer and Choose Song Files…; what it finds is listed,
  ticked to bring in) beside Free songbooks (those shared by churches, and in a development
  build the song catalog's, the church's languages' first and marked Recommended); the step's
  key reads Bring In and Continue while found songs are ticked, and nothing comes in before it
  is pressed. **3 Bibles:** the recommended Bible for each of the church's languages (the
  first in it, one on this computer before one to download; for German, Luther 1912, with
  Elberfelder 1905 next under More Bibles) under For your languages, every
  other under More Bibles, by language, the church's first, then Other languages; with two
  languages each row has On top and Below (the two swap; Below again leaves one), with one
  language a plain choice of one; John 3:16 shows beside them (each Bible read for it away from
  the window, the picture waiting, empty, until it is); one not on the computer says
  Downloads with Continue, starts downloading then and takes its row on the Bible page once it
  is here. **4 Screens:** which display the congregation sees (by name, never the main
  display; the screen goes there at once, and Identify shows each screen's name) and an
  optional stage display; with one display, which is where the operator works and is never
  offered, the audience screen shows in a window until a TV or projector is plugged in (it
  then fills it at once), or goes over NDI. **5 Ready:** what is set, a line each with Change
  (Languages, Songs, Bibles, Screens; no screen chosen is said in amber, with Choose; a free
  songbook that didn't download is said in amber, with Try Again, which asks again only for the
  songbooks chosen with the Songs step's key, or Change when none of those is missing; songs found
  on this computer that didn't all come in are said there too, in amber, after how many did and
  in the notices' words, with Change), anonymous
  reports as the last line, and two folds, one open at a time: What macOS will ask (the local
  network, the Documents folder and the app that draws a presentation as pictures) or What
  Windows will ask (the firewall, the first time a screen is sent over NDI or Remote Control is
  switched on: choose Allow for private networks), and What the reports send. Linux asks
  nothing, so it has only the second fold. Its words fit the system: no Mac names or menus
  off a Mac. A step left with Skip or Back changes nothing, except Skip on Bibles on a first
  start with the Bible page as a new install leaves it (none saved before, and the Synodal on
  top, the King James below; a computer set up before there was a setup keeps its own): the
  Bible page then takes
  the recommended Bibles already on the computer (those of the
  church's first two languages, the first on top; one whose Bible is still to download is left
  out; nothing is downloaded, and nothing changes once the step was passed with Continue or when
  none is on the computer, as for a church showing only Spanish, Ukrainian or German, which
  keeps the Synodal and the King James), and Ready's Bibles line ends "(the recommended)". Skip Setup (or
  Escape) says where the setup lives. Settings › About › Set up SoftPresenter… (and Help › Set Up SoftPresenter… on a
  Mac) opens it again, as a sheet over the
  window with the answers as they stand (the languages, where they were never asked, are those of
  the Bibles the Bible page shows; the recommended songbooks are marked but none is ticked);
  closing it, or going through it with Continue and no answer changed, leaves the languages, the
  Bibles, the screens and the keys as they were (songs left ticked in Settings › Song files'
  search still come in with Bring In and Continue; an answer of No to "Coming from
  SoftProjector?" that differs from how things stand switches to the Standard keys and turns the
  end mark off). A later step clicked along the top takes the step's choices as its key does.
  Escape closes an open menu first, and the setup only when none is open. A Bible the setup
  asked for that doesn't download leaves the Bible page's rows as they were (the row below is
  emptied for one translation only once its Bible is here), a notice says so, and Ready's Bibles
  line says it in amber with Try Again; while one is on its way the line ends "downloading".
  Languages skipped with none ever kept shows on Ready as not chosen yet, unticked. In a pre-release (a version with
  a part after its three numbers, such as 0.9.0-dev.16) the welcome says so in a small card
  under the language: "This is a pre-release (0.9.0-dev.16)", then "Things may still change: the
  core of how SoftPresenter works and looks will stay, and bugs will be fixed in the versions
  that come next. Check for updates (Settings › About) tells you when one is out." Settings ›
  About has the same under its Updates row. A release (0.9.0, 1.0.0) says nothing of it.
- **Anonymous reports** ([PRIVACY.md](../PRIVACY.md), every field in
  [anonymous-reports.md](anonymous-reports.md)). SoftPresenter sends the project small reports
  of how it runs and what goes wrong: the app's version, the system, the processor, memory,
  graphics and displays' sizes, how many screens are set up and on, a row for each minute
  (processor and memory, how long the window and the screens took to draw, what kinds of thing
  were on screen as codes such as `song` or `video_1080p30`), events as codes, how many times
  each view and menu command was used, problem lines that can't hold a name, and any crash
  (where in the program, never anything of the builder's or the person's computer). Never the
  words or titles of songs, Bible text, the names of files, folders, displays, screens or
  people, the computer's name, addresses, passwords or the log. On a computer whose region
  (never its language: a Mac's region, Windows' Country or region, the territory of a Linux
  locale) is in the European Union, Iceland, Liechtenstein, Norway or the United Kingdom they
  are **off unless turned on**: the Reports line of the setup's Ready step shows the switch Off with a line inviting to
  turn it on, there is no notice, and nothing is counted or sent until they are switched on.
  Everywhere else, and where the computer doesn't say where it is, they are **on unless turned
  off**: the last line of the setup's last step, Ready, shows them on with the On/Off key (which acts at once) and one line
  on what is and isn't sent, with the next report whole and the way to the privacy page in the fold What the reports send; an install that
  never finished the setup there (one updated from an earlier version, or whose setup was skipped) gets
  a notice once, "Anonymous reports are on…", opened so that it is read, with Turn off and Keep
  on. Nothing is counted, kept or sent until the step has been passed or the notice shown, and
  nothing in the first minute after. Then one report every fifteen minutes, one as the app
  quits (waited for for two seconds at the most) and one for a crash (at the next start if it
  could not go); a freeze brings the next one forward (five minutes after the last at the
  soonest). A run that ends without quitting loses at most its last minute or so: the next report is
  kept on disk as it grows, and the next start sends it with how the run ended (a panic, still
  starting, frozen, or unknown). With no network they wait on disk, 256 KB at the most. A choice made (the
  key, `sp reports on|off`, or Start Using SoftPresenter on the setup's Ready step) is kept and wins over how reports
  start, wherever the computer is taken. At quit the last report goes from its own thread
  while the library's files are saved, and the window still answers. Settings › About ›
  Anonymous reports has the On/Off key (off stops at once and deletes what waited; a choice that can't be saved is said, and tried again), Reset my
  anonymous id (a new random number, made from nothing about the computer) and See what's
  sent: the next regular report as it stands now, with Copy. `sp reports`, `reports show`,
  `reports on|off` and `reports reset-id` do the same; a remote page and an AI assistant can't.
  It all runs on a thread of its own, so the screens and the window never wait for it. A test
  copy (`SOFTPRESENTER_QUIET`, a data folder of its own, or a run that only saves a picture)
  never sends, and says so beside the key.

## Screens
- Any number of audience screens, each sent to a display, a window, the network over NDI, or
  a Blackmagic Design DeckLink card's output (SDI or HDMI), all showing the same picture, set up in the
  screen editor in Settings › Screens (**Option-Command-1**).
- **The backdrop.** One picture that stands where the audience screens would be black: a photo
  at a funeral, the church's own picture before a service. It is under every layer (the
  screen's colour, then the backdrop, then media, the slide, props and messages), so a video
  from the media bin covers it and Clear, Clear All, Escape and a video that ends on Clear come
  back to it. A theme's own background picture covers it while a slide is up, and so does a
  theme's background colour unless that colour is plain black (a theme with no colour of its
  own, or black, lets the words stand on the backdrop). It is not a layer and behaves as black
  does: the ON SCREEN lamp stays dark with the word CLEAR, the MEDIA key stays dark, Clear All
  stays grey, and macros, `sp status` and the remote page still find nothing on screen; the
  readout under the preview reads BACKDROP · its name where it said Nothing on screen (the
  preview shows it when it looks at the audience, never the stage). It shows on audience
  screens that show the media layer and are neither see-through nor a key: never on a keyed
  DeckLink screen, a see-through NDI screen, a screen whose Look leaves media out, a stage
  screen, or the operator's display. A screen switched off, or showing a test pattern, shows
  none. Pictures only: in the media bin a picture's ⋯ (or right-click) menu has **Use as
  Backdrop** after Scaling, and on the picture in use **Stop Using as Backdrop**, ticked; the
  tile in use carries a white BACKDROP tag at the bottom left of its picture. Undo takes a
  change of the backdrop back. `sp backdrop`, `sp backdrop set` and `sp backdrop clear` do the
  same from the command line ([cli.md](cli.md#media-and-video)). SoftPresenter keeps its own
  copy of the picture, in the `Backdrop` folder of its data folder under a name of its own, so
  deleting the bin's item or moving the original leaves the backdrop up; copies no longer in
  use are deleted when SoftPresenter next starts or quits. It is there at every start until it
  is removed; with Always Stays Up switched off (`sp backdrop set --no-keep`) it goes when
  SoftPresenter quits. If its copy is gone at a start the screens are black, the log says so
  once, and `sp status` says its picture is missing. Reading the picture and drawing it ask
  for no redraws of their own: with nothing changing, nothing is drawn.
  **Settings › Screens** has its card under the screens' cards: the picture (the word BLACK
  with none), its name, a line saying where it shows and where not and why ("Shows on Main
  projector. Not on Stream (see-through), Lobby (no media layer). Never on a stage screen."),
  the keys **Change…** and **Remove** (**Choose a Picture…** with none), and, while one is
  set, **Size** (Fill the screen, or Fit inside it) and **After quitting** (the lamp key
  **Always stays up**, lit to begin with), which are kept when the picture changes. With its
  picture missing the card says "The backdrop's picture is missing." and offers Choose a
  Picture… and Remove. **Choose a Backdrop** is the window those keys open: every picture in
  the media bin (never a video or a video input), All Media or one media playlist's pictures
  (only the media playlists that have a picture are offered), a box that leaves the pictures
  whose name has what is typed, and **From This Computer…**, which takes a picture file as
  the backdrop without putting it in the media bin. A click on a picture sets it and closes
  the window; Cancel and Escape close it and change nothing.
- **A screen switched off keeps where it goes.** Its card's On key in Settings › Screens, Off
  under Output in the screen editor in Settings › Screens, the X on a screen that fills a display, closing a
  screen's window and `sp screen set SCREEN output=off` all do the same: the screen stops going
  out but keeps its display or window, its NDI name, sound and rate, and its DeckLink output,
  format and keyer, and On brings it back exactly as it was (in the screen editor in Settings › Screens, choosing
  where it went does too; choosing somewhere else sends it there, switched on). A display or
  window screen switched off shows nothing and closes its window; one on NDI or a DeckLink
  output goes on sending, black (clear for a see-through screen, with no sound), as every
  screen of its kind does while the kind is switched off, so a stream or switcher keeps it as
  a source. Its status says "Switched off", or "Off · sending black". A screen with nowhere to
  go yet (a new one, or one saved going nowhere) is set up in the screen editor in Settings › Screens first; its
  card's On key opens it there. Its − asks before a screen goes ("Remove the screen
  “Lobby”? Nothing more is sent to it, and its settings go. This can't be undone."), as Undo
  can't bring a screen back.
- **The display stays awake while the screens are on.** While a screen is on (it fills a
  display, sends over NDI, plays out of a DeckLink output, or shows in a window, and its kind is
  switched on too), SoftPresenter asks the computer to keep its display on and
  not to go to sleep for want of someone touching it, as a video player does; when every screen
  is off, or SoftPresenter quits, it lets go and the computer's own settings apply again. It
  changes none of the computer's settings, and doesn't stop anyone putting the computer to sleep
  or closing a laptop's lid. An automatic screen shown in a window because there is no other
  display counts too: a laptop mirrored to a projector must not go dark in the middle of a sermon.
  Switch the screens off to let the computer sleep. On a Mac it runs Apple's own `caffeinate -d -i`,
  which `pmset -g assertions` lists and which ends by itself if SoftPresenter does; on Windows it
  makes a power request, which `powercfg /requests` lists under DISPLAY and SYSTEM as "The
  screens are on", and which keeps the screen saver from starting too (tried on a Windows 11 PC
  with a one-minute screen saver: none for three minutes with the screens on, one a minute after
  they went off); on Linux it holds logind's idle lock (`systemd-inhibit --list`), which KDE
  Plasma's own code honours (not yet tried on a KDE desktop), and, where it is installed,
  GNOME's own (`gnome-session-inhibit --list`), which GNOME honours; on GNOME, which takes no
  notice of logind's lock, the display counts as kept awake only while GNOME's own holds. A
  desktop that honours neither isn't kept awake. When the computer can't be
  asked, the log says why (`[power]`), a notice says so once, and it is tried again each minute
  while the screens stay on. `sp status` says "Display kept awake: yes (caffeinate -d -i)" or
  "no (no screen is on)". A quiet run (a test) asks nothing of the computer unless
  `SOFTPRESENTER_KEEP_AWAKE=1` is set.
- **A PC with no graphics driver.** Where Windows has only its own software graphics to
  offer (WARP, "Microsoft Basic Render Driver": a PC whose graphics driver is missing or
  broken, some virtual machines), SoftPresenter still starts and draws, with the processor
  working out each picture and the software graphics only filling in its pixels: slowly (a
  full-screen slide can take a few seconds to appear, and a video behind the words moves
  only as often as that), and the log's `[gpu]` line says so. A slide change and a clear are
  cuts there, on every output, whatever transition is set (Linux's software graphics too): the
  steps of a fade were handed over faster than they were drawn, and the old picture stayed up
  meanwhile. The setting is kept, and the log says so once. The operator is told, never
  over the show: once per start by an amber notice, with **Open Settings** and **Don't Show
  Again**; in amber at the top of Settings › Screens; and by **Ready for the service?** as a
  thing to look at (`drawn_in_software`). The last two say what to install. Closed with Don't
  Show Again or Clear All, the notice stays away on that computer until other graphics draw. A
  copy that only runs its screens (a Room box) and a quiet one don't give it. A slide heavier
  than the renderer's fixed working memory allows there (a 4K screen full of small outlined
  text) is refused as too much to draw, as a slide too heavy for a graphics card is.
- **An Intel Mac.** Its graphics (an AMD Radeon, or Intel's own) are left only the filling in
  of each picture's pixels too, with the processor working out the rest, because an AMD Radeon
  in a 2015 iMac never finished those first stages: macOS restarted its graphics, and the whole
  screen stood still meanwhile. A slide takes a few tens of milliseconds more there (a 5K slide
  of words, about 65 ms on that iMac), the log's `[gpu]` line says so, and the same fixed
  working memory means a slide too heavy for it is refused as too much to draw. Any other
  graphics card, a Mac with Apple silicon and Linux draw as before. Every Mac with
  Intel's own graphics has the shaders that fill in the pixels built another way than other
  Macs (`third_party/wgpu-hal/PROVENANCE.md`), because the compiler of an Intel Iris of 2014
  takes none built the usual way. Only that one was tried, a Mac mini of 2014 (Intel Iris,
  macOS 11.6), in test copies whose windows stay behind the others: the app starts and
  answers in 0.7 to 3.3 seconds and rests at under 1% of a processor, a slide saved from its
  screen is right, a fade between slides draws about 70 pictures a second, and one over a
  playing video about 15, with a fifth to a third of the video's pictures dropped meanwhile.
- **Graphics that can't draw.** When the graphics refuse one of the shaders SoftPresenter
  draws with, the start ends at once (in a test, in under a second): the log's `[gpu]` line
  names the graphics, the shader and what was said of it. When no graphics device can be made
  at all, the log's `[gpu]` line says which graphics were tried, what each said and how long
  it took; that has not been tried, and making the device can itself take seconds (13 on the
  Mac mini above, before the fix). Either way a message window, "SoftPresenter can't
  start", says that this computer's graphics can't run SoftPresenter (with the name of the part
  they refused, when one was), what may fix it on this system (updating macOS, by the path
  that version of macOS has; the graphics driver on Windows; the drivers on Linux) and where to
  tell us, with two keys: Quit, and Report…, which opens a new issue with only the version,
  the system and the first line filled in. A test's copy shows no window and says the same on
  the standard error. The program ends when a key is pressed. The window has not been tried
  on a screen.
- **Any other start that fails.** A start stopped by anything else (a display asked for that
  isn't there, a home window that couldn't be made, the window system refusing) shows the same
  window, saying what went wrong in the system's words, that starting again (or restarting the
  computer) may fix it, and where to tell us. Every failed start, the graphics' too, is said in
  the log (`[start] The start failed: …`) and, on a Mac or Linux (not yet on Windows), where
  anonymous reports are on and the person was told in an earlier run, sent at once in a report: an event (`start_failed`,
  `start_failed_no_gpu`, `start_failed_shader`), and for the graphics' failures the line (the
  others' words are the system's, which may name a display or a file, so only the event goes).
  The program waits up to three
  seconds for it to go. Shown in a test with a stand-in for the reports server; the window
  for the other failures has not been tried on a screen.
- **Installing NDI.** NDI's runtime is NDI's own software, which SoftPresenter never carries.
  Settings › Integrations has an **NDI** card with NDI's logo: not installed, installed with
  its version (asked of the runtime itself), or, in amber, that an update may be out. Its page
  has one row that keeps its height and its key's width: **Install NDI**; "NDI 6.1.1 is
  installed." with **Check for Updates** and when it was last checked; "A newer NDI may be
  available. You have 6.1.1." with an amber **Install Update** (the row keeps room for its
  longest state's lines in the language set, so it never changes height); then Where it's used (a key
  to Screens), Remove NDI (**Remove…**, which asks first) and NDI's trademark line. A screen
  sent over NDI, an NDI Source box in the inspector and the setup's Screens step each have
  **Install NDI…** while NDI isn't installed, opening the same window.
  - **The Install NDI window** is one sheet at one size with a step line (1 Download ·
    2 Licence · 3 Install; on Windows 1 Download · 2 Install). It says what NDI is; downloads
    it over HTTPS from NDI's own server on a thread of its own ("Downloading NDI… 61%",
    "41 of 68 MB", a bar and Cancel); shows NDI's licence; installs; and ends with what was
    installed and the two things it is for. Accept works as soon as the licence shows. Esc puts
    the window away and it carries on: the card's row says so, and Show… brings it back.
    Cancel, a failure, and a finished install all delete the download. A failure says why at
    its step, with Try Again: no internet connection; a network that checks secure connections
    (a certificate the computer doesn't trust); a full disk; a download that isn't what NDI
    usually sends; on Windows, NDI's installer closed before it finished. What fits none of
    those is said as what it is: NDI's server not answering as it should, a download with no
    NDI for this processor, a disk that couldn't be written. What is said once (cancelled,
    updated, removed) shows under the card's rows. With one display the setup's Screens step
    has no Identify row, and so no Install NDI… key; NDI is then installed from Settings.
  - **Linux:** the download is NDI's SDK for Linux (68 MB in November 2026). NDI's licence
    from inside it is shown whole, in a box that scrolls and takes the keyboard. Only Accept
    installs anything: NDI's runtime for the computer's processor (64-bit Intel or AMD; 64-bit
    ARM where the SDK has it), with NDI's licence and the licences the runtime is built with,
    goes into `NDI/` in the data folder, never a system folder, and no password is asked for.
  - **Mac:** the download is NDI's runtime package (5 MB). Its signature is checked with
    macOS's own tools (NDI's Developer ID, on the package and on the library in it), it is
    laid out without installing it, and its library goes into the same `NDI/` folder: no
    installer runs and no password is asked for. NDI's package carries no licence text, so the
    Licence step says that installing NDI accepts NDI's licence and has a key that opens
    NDI's own page for it.
  - **Mac before macOS 13:** NDI 6 doesn't run there, so the download is NDI 5's SDK for Mac
    (419 MB), the one place NDI still offers NDI 5's runtime package. It must be the exact file
    NDI published (its size and SHA-256) before anything reads it. The runtime package is taken
    out of it, the SDK is deleted, and the package goes the Mac's way above (NDI 5.6.1). There
    NDI also installs by itself: when a screen sent over NDI, an NDI source on screen or in the
    media bin, or the window choosing a video input wants NDI and none is found, it is fetched
    and installed in the background, with no window and no Licence step. That happens once a
    run, and not again in a run where NDI was removed or its install cancelled. NDI screens and
    sources start as soon as it is in. A Show of an NDI source asked for meanwhile answers
    "Getting NDI ready…" and is shown once NDI is in, with no second Show; another Show on the
    Media layer, a clear of it, or the item changed or deleted lets it go. Check for Updates asks
    nothing there, because no newer NDI 5 will come.
  - **Windows:** NDI's runtime can only be installed by NDI's own installer, as an
    administrator. SoftPresenter downloads it (12 MB), has Windows check that NDI's company
    signed it, and opens it as it is; NDI's installer shows NDI's licence and Windows asks for
    an administrator's permission (SoftPresenter never asks for a password). The window waits
    for it, with Stop Waiting. Remove… opens NDI's own uninstaller the same way, and only for
    an NDI that NDI's runtime installer put there, never NDI Tools. **It never runs while
    anything is on screen:** NDI's installer resets the computer's network settings, which
    would cut NDI, a stream or the phone remote. What counts as on screen is the one answer the
    updaters go by too: a slide (a song, a Bible verse, live captions), a picture, a video, an
    announcement, a prop, a message, the stage message or a web page on the screens; not the
    Backdrop, the stage layout itself or a screen switched off. The keys that only open the
    Install NDI window or start a download (Install NDI, Install Update, Try Again, and the
    window's Download and Try Again) are never greyed and never clear anything: a download
    changes nothing on the computer. An update whose download ends with nothing on screen all
    the while goes straight on to NDI's installer; if anything came on screen meanwhile it waits
    ("The NDI update is downloaded.", and in the window "NDI is downloaded.") for the operator's
    Install, and nothing ever opens by itself (the screens may clear only between two songs).
    That Install, the one key that opens the installer at once, stays live while anything is on
    screen, and the line under says why and what is up ("NDI's installer resets this computer's
    network settings. A song and a picture are on screen."). Pressed, it asks: in the card's row
    "Clear the screens and install NDI?" with an amber Clear and Install and a quiet Cancel under
    it (beside it where the key is under the words); in the window the same question, with
    Cancel and Clear and Install at its foot (Enter never answers it). Clear and Install does the
    window's Clear All, and the installer opens in the same pass, once the screens are clear; if
    something went on screen again in between, nothing opens and the notices say "Something went
    on screen again, so NDI's installer didn't open." (or, if it can't follow for another reason,
    "The screens were cleared, but NDI's installer didn't open."). The question goes away by
    itself when the screens clear, or after 30 seconds untouched. A double-click never answers
    it: a key that has just changed what it says takes no press for a moment. The installer's signature is checked again right before
    it runs, the file held against any change until it has started.
  - **Updates.** NDI publishes no list of versions, so Check for Updates (and, at most once a
    day, opening the card; never in the background) asks NDI's server only what it says of
    its download: when it was last changed, the mark that changes with its contents, and its
    size. For an NDI SoftPresenter installed, those were noted at the time, and a difference
    means "A newer NDI may be available"; for an NDI installed some other way, the download's
    date is set against the runtime file's. No version number is ever claimed for the newer
    one. Install Update runs in the row with no window ("Updating NDI… 45%", "31 of 68 MB", a
    thin bar, Cancel; then "NDI 6.2.0 is installed." "Updated at 2:07."), unless NDI's licence
    is not the one accepted before, when the window opens at its Licence step. The new runtime
    is unpacked and checked beside the old one and only then takes its place: at once when NDI
    isn't in use, or else the next time SoftPresenter starts, so live NDI screens keep working.
    A failed update leaves the installed NDI as it was, and says so.
  - **Checked each time it is used.** The NDI in SoftPresenter's own folder is never taken on
    trust: that folder is in the library, which other programs and a syncing service can write
    to. Each time before it counts as installed or is opened, a Mac asks macOS whether the
    library's code signature is whole and meets a requirement on its certificates (Apple's
    root, the Developer ID authority, a Developer ID Application certificate of NDI's team:
    `codesign --verify --strict -R`), and Linux, whose NDI library isn't signed, compares the
    file's SHA-256 with the one noted beside it when it was installed (which tells a file
    replaced or damaged, not one changed together with its note). A library that doesn't pass,
    or can't be opened, is passed over: the computer's own NDI is used if it has one, else NDI
    "isn't installed"; the log says why, and Install NDI puts a good one in its place. The
    answer is kept only while the file is the very same one, unchanged, as the system tells it
    (its inode and change time), and is found on a thread of its own, never the window's. On a
    Mac every NDI runtime is held to NDI's signature, wherever it is: the one NDI's runtime
    installer puts in `/usr/local/lib`, the one inside NDI Tools' apps, and one in a folder
    `NDI_RUNTIME_DIR_V6` names. SoftPresenter is signed with library validation off (NDI's
    runtime is signed by NDI's team, not ours), so a library without NDI's signature, wherever
    another program put it, is never opened: the next place is tried and the log says why. The
    app's own NDI is tried first there.
  NDI screens that found no NDI start at once after an install, without a restart.
- **DeckLink outputs** (SoftPresenter for Blackmagic Design DeckLink). With Blackmagic's driver,
  Desktop Video 16.0 or later, installed, each output the card offers is a choice for any
  audience or stage screen, named as the driver names it ("DeckLink Duo (1)": a DeckLink Duo 2
  shows its four SDI connectors as four), with the format it plays in: 720p, 1080i or 1080p at
  every rate the device has. A new DeckLink screen starts in the format the card is set to play
  out in by default in Desktop Video Setup, where SoftPresenter offers that format on the output
  and can play it; else in 1080i59.94, the usual HD format for SDI where power is 60 Hz (else
  1080i50, else the device's first 1080-line format). Set it to what the switcher or projector
  expects; a screen keeps the format it has, whatever Desktop Video Setup is changed to later.
  Under the format, the screen editor in Settings › Screens says where it comes from ("1080p30, as Desktop Video
  Setup has it"; "1080i59.94, the usual HD format: Desktop Video Setup sets none"; or for
  another, "720p50, set in SoftPresenter: Desktop Video Setup sets none"), and so do `sp
  screens`, `sp decklink` and `decklink-check`. Where Desktop Video Setup has another format
  that SoftPresenter can play on the output (and key in, while the card keys), the window says
  so in amber instead ("Desktop Video Setup has 1080p29.97. A switcher usually needs every input
  in its own format.") and offers **Use 1080p29.97** beside the format, which switches to it. The devices, with each one's own default
  format, are found on a thread of their own when the app starts (the driver can be slow), and
  found again when one is plugged in or taken away, or `sp decklink` is run. Adding a DeckLink output requires Desktop Video 16.0 or later. The screen is drawn at 1920 x 1080 with the NDI
  pictures and read back from the GPU once, and handed to the output's own thread, so the card
  never holds up the screens. That thread plays it on the card's own clock, a few frames
  ahead, as 8-bit BGRA (or 8-bit YUV 4:2:2 where a format can't take BGRA), scaled down for
  720p, and gives the card the last picture again whenever no new one has come, so the picture
  never freezes or drops to black because the computer was busy. A new slide fades in as it
  does on the other screens, as it does over NDI, and a video behind it keeps moving through
  the fade. A device that stops, is taken away or has its profile
  changed in Desktop Video Setup is opened again every two seconds until it plays. For each
  configured DeckLink output, a notice and Settings › Screens say why it cannot play and what
  to do, including when its first attempt fails. A notice also says when it goes out again.
  `sp screens` says what each screen is doing, and the log has a line each minute for each
  playing output: frames played, late and dropped, and the new
  pictures it was given. A quiet run (a
  test) never opens a card. Windows has no DeckLink outputs yet.
- **Keying with a DeckLink card.** Where the card can key (a DeckLink Duo 2 can once Desktop
  Video Setup pairs its connectors: one sub-device, full duplex), keying is one choice, the
  first of a DeckLink audience screen's settings in the screen editor in Settings › Screens: **Keyer: Off** (no
  keying: the picture goes out whole, as a display shows it), **Fill and key** (two cables to a
  switcher's keyer: the card sends the picture on one connector and its key on the one paired
  with it, on a Duo 2 fill on SDI 2 and key on SDI 1, in step), or **Over the card's input**
  (the card lays the picture over the video coming into it), with a line under it saying what
  the choice does. Only the choices the card has in its present profile are offered, and the
  window says why when the card can't key that way or in the format chosen. Choosing Fill and
  key or Over the card's input makes the screen see-through, so that only the words are keyed,
  with premultiplied soft edges, what a switcher's keyer usually expects (an ATEM's Pre
  Multiplied Key on); choosing Off makes it solid again. So a keyed screen has no Background
  or Soft edges rows under Look: one small **Soft edges: Premultiplied (usual) / Straight**
  under the keyer is for the rare switcher that wants straight. Its picture goes to the card
  with its alpha, as the soft edges say. A keyed screen saved solid by an earlier version
  (whose key was all white, so the switcher keyed in the whole picture) opens see-through with
  premultiplied soft edges, once, and the log says so (`[screens] "Lyrics" is keyed by its
  DeckLink card but was solid…`). A stage screen is never keyed (its picture is always solid), and one
  saved keyed opens with its keyer off. Without a keyer, another screen on a second
  DeckLink output (or an NDI name) can be the first one's key, as with NDI: the two are made
  from the same picture, read back once, though each output keeps its own clock, so the card's
  own keyer keeps them closer in step. Changing the profile is left to Desktop Video Setup:
  SoftPresenter never changes it, and lists the devices again when asked (`sp decklink`).
- **A DeckLink check from the terminal.** `softpresenter decklink-check` lists the devices,
  their formats and keying and the format Desktop Video Setup has for each (as the driver gives
  it, to check against Desktop Video Setup) without the app, and `decklink-check play DEVICE`
  sends colour bars
  with a moving bar (and with `--key`, a picture with clear parts and soft edges, through the
  card's keyer) to one named device for a few seconds, through the same output the app uses,
  after saying what it will send where and waiting for yes ([cli.md](cli.md#checking-a-decklink-card)).
- Stage screens for the people on stage: the words on screen now, the next slide's words, the
  time, a running timer and the stage message.
- **The frame rate of an NDI screen.** Each screen sent over NDI says how many pictures a second
  it sends, chosen under **Frame rate** in the screen editor in Settings › Screens: 29.97 (as new and existing
  screens are), 30, 59.94, 60, 25 or 50 (`sp screen set SCREEN rate=59.94`; `sp screens` says a
  rate other than 29.97, and its JSON has `rate`), kept in `screens.json`. Choose the rate the
  equipment that shows the screen plays at: a decoder, switcher or television at 59.94 or 29.97
  (most video equipment where the mains are 60 Hz) given 30.000 a second drops a picture about
  every 33 seconds, which is seen as a small pause. The rate goes to NDI as its exact fraction
  (29.97 is 30000/1001), NDI paces the screen's pictures to it, and the log's line each minute
  says it ("at 1920x1080 29.97fps"). Pictures are drawn as the video behind the words gives
  them, so a 59.94 fps video on a 59.94 screen is 59.94 different pictures a second; a video
  with more pictures a second than the screen sends has the extra ones passed over ("skipped"
  in the log), and one with fewer is sent as it comes. Screens that show the same picture are
  drawn once and handed the same pictures, so the slower of two such screens at different rates
  passes over what it cannot send. The log judges a screen's pictures late at the pace they
  come at, found from their steady gaps (a 29.97 fps video on a 59.94 screen is steady, not
  late). The sound's timecodes are the clock's own time, whatever the
  rate. Changing the rate starts the screen's NDI source again.
- **Sound over NDI.** A screen sent over NDI sends what the app plays beside its picture: the
  sound of videos (behind the words, in a box on a slide, on the Announcements layer) and the
  audio playlists, crossfades and all, as loud as the speakers play it, so the operator's
  mute and volume apply to both and a muted video is silent on the stream too. On unless
  switched off: each NDI screen has **Sound: Send what plays** in the screen editor in Settings › Screens
  (`sp screen set SCREEN sound=on|off`; `sp screens` says "no sound" for one switched off),
  kept in `screens.json`. The sound is stereo at 48,000 samples a second, mixed once for all
  NDI screens and sent in blocks of 20 ms, each at the moment its sound is heard and carrying
  that time as its timecode, on the clock NDI stamps the pictures from; while a receiver is connected the blocks never stop
  (silence when nothing plays), and with nobody watching nothing is mixed or sent. The
  speakers' sound is untouched: the samples are copied on their way to the sound card (a
  video the Mac's own player plays hands over the samples that player is about to play,
  through an audio tap, only while a screen sends sound). The mix follows the sound card's
  clock, so sound and pictures stay in step however long something plays; measured on a Mac
  with a clip that beeps on a flash, the beep reaches a receiver within about a picture and a
  half of its flash and does not move over minutes. Not sent: the sound of a web page in a
  Web Page box (the system's web view plays it in a process of its own) and of an NDI Source
  box (only its pictures are received). A video already playing with the Mac's own player
  when the first NDI screen's sound is switched on sends its sound from the next time it is
  put on screen. The log says `[ndi] NAME: sound is going out` when something is heard after
  silence and `[ndi] NAME: sound stopped after N s (silence goes out)` a second after it ends.
- A screen sent over NDI is drawn and sent only while someone is watching it. With no receiver
  connected it costs nothing; when one connects, the picture on the screens is drawn for it,
  and it has it within about a second, in the middle of a dissolve too. It is never shown a
  slide that has gone: if anything changed while nobody was watching, it sees black (all clear,
  for a see-through screen) until its picture comes. That is longer than a second only when
  the GPU is too slow to draw the picture: it is then tried again like any screen's (during a
  dissolve, when the dissolve ends, and NDI is given no more of that dissolve, so that the
  room's fade is never held up for NDI twice), and the
  operator is told if it still cannot be drawn. A picture that was drawn and then lost on its way to NDI is drawn
  once more; if that is lost too, the operator is told, and it is drawn again every five
  seconds until one arrives. A new slide fades in over NDI
  (and out of a DeckLink card) as it does in the room, by the same clock, and a video playing
  behind the words keeps moving through the fade: NDI is given a picture of the fade for each
  picture of the video, or at the screen's own frame rate when nothing else moves, whatever pace the room's
  screens draw it at. A window that shows the same picture at 1920 × 1080 has each step copied
  back as it painted it, so the fade is not drawn twice; otherwise the fade is drawn for NDI
  as for a window (the two slides once each into textures and then blended, over the video's
  pictures while one plays behind them, or from the slides where a window's would be). Stage screens still change at once. The screen editor in Settings › Screens and `sp screens`
  say how many receivers each NDI screen has, or that nobody is watching. The number is NDI's
  own (NDI's monitor app, for one, counts as two receivers); with an NDI too old to count
  them, the screen is drawn and sent all the time.
- **Whoever watches an NDI screen gets a steady run of pictures.** While someone is watching,
  the screen sends at its own frame rate all the time, from a thread of its own on NDI's
  clock: each new picture as it is drawn, and the one it has again at every picture's time
  while nothing new comes (a slide that stays), as a camera would. A receiver, switcher or
  recorder is never left waiting for the next change, and one that joins has its picture
  within a picture's time. It used to send a slide that stays once a second. Sending it again
  costs the computer some work for each watched screen (NDI compresses every picture), and
  nothing while nobody watches. With an NDI too old to count who is watching, a slide that
  stays is still sent once a second (the screen can't know anybody is there, and would
  otherwise work at full rate for good); its fades and videos go out as steadily as any.
- **Quitting never cuts an NDI screen off mid-picture.** As the app closes, each NDI screen
  finishes the picture it is sending and is taken down, all of them together, within two
  seconds at most, before the program ends. On a Mac this, and everything else Quit does
  (saving what was just changed, writing every file still to be written), also happens when
  the app is ended from the Dock, or by logging out, restarting or shutting down; before, those
  ended it on the spot. On Windows too: when Windows signs out, restarts or shuts down, it tells
  the operator's window the session is ending, and the app saves and stops before it answers
  (before, Windows ended it with the last second's changes, and everything still to be written,
  lost). Asked first whether the session may end, the app hands every save to its writer at
  once (harmless if the sign-out is called off), and while the writer has files left to write
  Windows is told why the app keeps it waiting ("Saving…", in the language set), which its
  shut-down screen shows beside the app; taken back once everything is written. When an installer asks the app to close because it needs a file the app uses (Windows'
  Restart Manager, as a driver or NDI update does), the session goes on: the app saves
  everything and waits until it is written, and stays open, so the screens keep going.
- **Told to stop by the system, the app saves first** (`stop_signal.rs`). On Linux (a service
  stopped, a restart, a shut-down) and on a Mac, SIGTERM does what Quit does, and nobody is asked
  anything; before, it ended the app on the spot, with the last second's changes lost. A second one
  ends it at once, and so does one that comes while the app is still starting.
- **A quit ends whatever a driver does** (`quit_watch.rs`). Once everything is saved, letting go of the
  graphics, the sound and the windows may take 8 seconds (it takes well under one); then the log says
  what stood still and the program ends without it, so the next start opens.
- **What a quit couldn't save is named at the next start.** Changes that could be written neither to
  their files nor to the "Not saved" folder are named in a notice when the app opens again.
- **Quit answers while the screens close.** If a screen's window is still being set up on slow
  graphics, the app answers `sp menu Quit` while the screens' thread finishes.
- **The log says how each NDI screen's pictures went out.** Once a minute, for each NDI screen,
  as for each DeckLink output: the pictures sent (and how many a second, against the rate it
  says it sends), sent again, late, skipped, the longest gap between them while a video plays, not
  drawn, lost on the way back from the GPU (and how long they took to come back), the
  receivers, and the longest send; or that nobody watched. For NDI, the line also gives the
  longest unexpected stop over two seconds and logs that minute as a problem even if most
  pictures went out. A minute with no new picture sent though some were wanted says that
  first. When a picture comes more than two
  pictures late while a video plays or a fade runs, which somebody watching could see as a
  stutter (the rest on a slide between two fades is not one, however soon the next fade
  comes), one line
  (at most every five seconds for each screen) says how long, whether NDI or the screens held
  it up, and what the screens were doing then: a fade, the GPU too slow, a picture lost, the
  video standing still, or a long step, with where its time went. It costs a few readings of
  the clock and counts kept in place, nothing for each picture.
- A fault on the thread that draws the screens (a panic in the drawing or in the graphics
  library) no longer ends every screen, NDI source and DeckLink output until the app is started
  again. It is caught: the thread makes its painter, its textures and all it had drawn anew,
  keeps the windows (each set up again), the NDI sources and the DeckLink outputs (receivers and
  switchers never see them go), and draws what is on screen again everywhere, with whatever the
  operator asked for meanwhile; a fade under way is lost, and the screens show the picture it
  was going to; a paused video shows its picture again. The window says nothing of one that
  worked: the log has the fault (`[crash]`, with its place) and a line saying the screens were
  started again, and a crash report is sent where reports are on.
  - A fault that comes again after the thread started over, before it has once drawn every
    screen to the end (or a third within a minute, whatever came between), is most likely made
    by what is on screen: the slide, the media, the announcement and the props are taken off,
    the screens show the theme's background, and the operator gets one notice ("The screens
    could not draw what was on them, so it was taken off. Show a slide to go on."). The window
    clears the same layers on its side, as Clear does, so nothing is marked live there, the
    preview agrees with the screens, and nothing sent to the screens later puts it back. Each
    layer goes by what is on it: one the operator has put something else on meanwhile (Next
    pressed, a video started or a message put on while the screens were starting over) is left
    alone, and that goes on, while the slide that was taken off is left off the screens even
    when the window sends it again with that change. The stage screens keep their timers and
    the stage message. The next thing shown goes on as usual.
  - Only faults with nothing on screen are counted towards a limit: at the third within a
    minute the thread draws no more. It is not ended: every window, NDI source and DeckLink
    output keeps the last picture it was given until the app is closed, the log says so, and
    the window says, as before, that the output has stopped and to restart SoftPresenter.
  - A fault while the app is closing never holds up the quit, and the NDI sources are still
    stopped first.
  - A window being taken in at the very moment of the fault is lost until its screen is
    switched off and on, and a slide being taken in then is not on the screens.
  - A run with no fault pays nothing for each picture: the catch is entered once, as the thread
    starts.
  - The pictures and fonts every drawing thread shares stay usable after a fault on any of them
    (a lock held then used to fail every later use, so pictures were read again from their
    files for every drawing).
- While a video plays, only the screens that show it are drawn again for each of its pictures:
  an audience screen with the media layer on (or with a video in a box on its slide or in its
  announcements), a stage screen that shows a picture of such a screen, and the same screens'
  NDI and DeckLink pictures, which are read back from the GPU and sent only for them. A screen
  without the media layer, or a see-through one, keeps the picture it has, so it costs no
  drawing, no showing in its window and no readback while the video plays. The time on stage
  screens moves once a second and draws only the stage screens (their windows and their own
  NDI pictures; the other NDI screens are sent nothing for it); a message or linked text with
  the time on the audience screens draws them all once a second, and everything is drawn as
  before while a dissolve, a build, scrolling words or the identify wash is under way. The screens' log line
  says how much memory the painter holds (the operator window's, how much the thumbnails'
  painter does). On the DeckLink side, a solid picture is turned into the card's BGRA or YUV
  frame in a fifth to a quarter of the time it took, and one scaled to a card's other size
  (720p, a 4K mode) in about a third.
- **The operator's window is drawn only when what it shows changes.** With nothing moving it is
  drawn once a minute, as the clock in the top bar turns, and once a second while a timer
  runs (one that counts by itself on its day only while it is shown, on a screen or in the open
  Timers tab; with such a countdown the app looks at the date once an hour and at midnight); the displays are looked at every second (on a Mac, which says itself when they change,
  every five) without drawing it, and it is drawn then only if they changed. A playing
  video's new pictures draw it for the Program preview, but not in the Edit view, which has no
  preview.
- **How smoothly a video plays is in the log.** As a video behind the words opens, the log says
  its pictures a second (`30 fps`, `29.97 fps`); for one FFmpeg plays, how long opening took
  and where the time went (FFmpeg saying what the video is, the sound output, starting FFmpeg),
  and how long after it was asked for its first picture came (and, when that was more than the
  ten seconds the screens wait for it, that they went on without it, and when it came after). A video picture that takes a
  tenth of a second or more to hand to the GPU says where that time went (making its texture,
  making the textures its planes go into, handing over their bytes, asking for the colours, and
  of that last the colours' rows, binding the textures, recording the pass and handing it to the
  GPU's queue). On Vulkan and DirectX 12 a `[gpu]` line says the blocks of GPU memory the graphics
  library holds and the largest things in them, the first time they are looked at (when a video
  starts or stops, once a minute, and after a pass of the screens' thread that was held), and
  again whenever a block has come or gone since the last look. A screen's window that says it
  has no size (minimised) is said too. On those graphics the app asks for the graphics
  library's small blocks (8 to 64 MB): with its large ones a PC whose graphics share the
  computer's memory held the screens and the window for up to a second when a 256 MB block
  was first needed, at a video's first picture.
  Once a minute while it plays, and for the part
  of a minute it played as it stops, a `[video]` line says how its pictures reached the screens:
  how many its time playing called for, how many FFmpeg decoded, how many the screens showed,
  dropped (never taken, a newer one there first), with FFmpeg never taken at a start (replaced
  by a newer one before the screens had taken any picture since FFmpeg started, as the video
  opens or FFmpeg starts again: not in dropped), repeated (one left up for more than its time
  because the next wasn't taken yet) and late (taken more than a picture's time after it was
  due), and the longest gap between two. A pause, a seek, a loop going round and the next file
  taking over count as none of these. Whatever reports on the app can take the same counts, in
  all, from `sp_video::take_pace_totals`.
- Screens fill displays by the names System Settings shows ("3DTV", "HP 27f"); on Windows by
  the names the monitors give themselves, as Windows' display settings show them ("Mi TV",
  "Philips FTV"), or by the device name (`\\.\DISPLAY2`) for a monitor that gives none. Two of
  the same name are told apart as "Mi TV" and "Mi TV (2)". A screen saved under the name the
  window system gave the display before ("Monitor #0" on a Mac, `\\.\DISPLAY2` on Windows)
  still finds it, and is saved under the system's name from then on. The main
  display, with the menu bar, is never offered and never filled: it is where SoftPresenter's
  own window is. Nor is a computer's only display, on any system: one display is the
  operator's. Where the window system doesn't say which display is the main one (Linux on
  Wayland), the display SoftPresenter's own window is on stands for it, once that is known; a
  screen chosen for it shows nowhere and says why. A fresh start puts the first screen on the
  first other display that doesn't hold SoftPresenter's own window, or in a window while there
  is none (one display, or not yet knowing which display the window is on), and fills a TV or
  projector the moment one is plugged in.
- A screen takes over its display at once, and gives it back at once, with no animation. On a
  Mac it is a plain borderless window put exactly on the display's frame, above the menu bar
  and Dock on that display, on every Space and staying put when Spaces change, and out of
  Cmd-` and Mission Control; it never makes a full-screen Space (which slides in and out), and
  never changes the Mac's menu bar or Dock on the operator's display. On Windows it is a
  borderless window on the monitor's rectangle, which Windows shows at once and which hides the
  taskbar on that monitor.
- A screen that fills a display can be switched off from that display. When the pointer keeps
  moving over its window for half a second (one only crossing the church's TV shows nothing;
  on a Mac a click on the window does too), a large X fades in at its top-right corner: a
  translucent dark round plate, 72 points across and 24 from the edges, with a faint light ring
  and a light X, brighter under the pointer, and the pointer shows over the window while it
  does. It fades out 3 seconds after the pointer stops (1 second after it leaves the window),
  and stays while the pointer rests on it. Clicking it, once it has been up for 0.4 s, switches
  that screen off (keeping its display, as every switch does), saves the screens and closes the
  window, and the notices say "“Screen 1” was turned off from its own display. Switch it on
  again in Settings › Screens." So a
  screen put on the operator's own display (chosen by mistake, or where the system doesn't say
  which display the operator works on) never leaves the operator stuck. The X is drawn only
  into that window's own picture: never on NDI, DeckLink, a key, a stage screen's picture of
  it, the operator's preview or a capture; screens in an ordinary window (they have a frame to
  close) don't show it.
- Switching the audience (or stage) screens off hides their windows at once, so the display
  shows what is behind them, not black; NDI goes on sending black (all clear, for a see-through
  screen), so a stream keeps its source. A
  screen in a window opens on a display the operator doesn't work on when there is one.
- A screen keeps the display it was set to, by name. If that display isn't connected, the
  screen editor in Settings › Screens shows it as disconnected and the screen shows nothing anywhere (it never
  jumps to another display); it goes back to its display as soon as it is connected again.
- A box that runs its screens only (`--screens-only`, SoftPresenter Room) has no operator, and
  nobody sets its screens up. Its picture fills every display plugged into it, the only one and
  the main one too, at the display's own size, whenever one comes: a second TV gets a screen of
  its own with the same picture (saved with the others). A TV in place of the one a screen was
  set to is filled by that screen, until its own is back. A stage screen keeps the TV it was set
  to, except that an audience screen left to choose for itself never goes without one for it. A
  screen switched off stays dark, and moves no other; only when the room would see no picture at
  all does another screen take its TV. A TV that goes or comes moves no other TV's picture (but of
  two TVs of one model on a Mac, which gives both one name), and all of them off and on again
  changes nothing. An audience screen left with no TV of its own has the stage screen's until its
  own is back. A TV mirroring another, of the same size or not, is one display. The
  computer is kept awake while SoftPresenter runs, its TVs on or off. With displays shown
  straight through the graphics card it is the same.
- A screen never strays onto the operator's display. When a projector is switched off or its
  cable drops, the system moves that screen's window onto the main display; SoftPresenter
  hides the window within a second (at once on a Mac, which says so, and on Windows when the
  window is moved) and keeps a notice: "The audience display (NAME) was disconnected. The
  audience screen will come back when it returns." When the display returns the window goes
  back on it and the notice goes. A window found on the wrong display is put back a few times,
  then hidden. The same holds at start-up, when the main display changes, and when displays
  swap places in the list. (Macs: the system's own word that displays changed; elsewhere the
  displays are looked at once a second.)
  Identify Screens marks each screen with its name, a border and a wash of its own colour that
  breathes a few times to catch the eye (the screen editor in Settings › Screens shows each screen's colour beside
  it). While it is on, however it was started (the menu bar or the screen editor in Settings › Screens), the row
  under the preview says "Identifying the screens: the room sees it" with **Stop**, which ends it,
  before anything else that plays; choosing Identify Screens again ends it too. The Screens menu
  puts a test pattern
  (colour bars, a grid, or white) on the audience screens.
- Each audience screen has a look: which layers it shows (slides, media, props, messages; a
  lobby screen might show only the media), its colour where nothing is drawn, and how much of
  each edge to cover for a screen that cuts them off.
- **Screens of another shape, such as an LED wall.** Each screen, audience or stage, has a
  Picture: **Show the whole slide** (as usual: nothing is cut off, and what the slide doesn't
  cover shows only the screen's colour) or **Fill the screen** (the slide covers all of it, and
  what doesn't fit is cut off), with **Keep** Top, Middle or Bottom for the part that stays on a
  wide screen, and Left, Middle or Right on a tall one. The slide is drawn at the screen's own
  size, never stretched. On a filled screen a background that covers its slide (the media layer's
  picture or video, an NDI source, a theme's or a slide's own background picture, the backdrop)
  covers the screen's own shape instead, so one made as wide as the wall shows whole, and one that
  is shown whole (Scale to Fit) is whole on the wall too, as large as fits; the words
  and everything else placed on the slide stay where the slide has them. The covered edges are
  counted from the slide's edges. The preview is that screen's own picture, with black beside it.
  A line says what the choice does on that very screen, and the little picture there has the
  screen's shape and shows where the slide sits. A screen of the slides' own shape looks the same
  either way. NDI and DeckLink outputs are sent in the slides' own shape, and a key follows the
  screen it is the key of, so there the choice is greyed and says so.
  `sp screen set SCREEN picture=whole|fill keep=top|middle|bottom|left|right`, and `sp screens`
  says it.
- **Only a part of a display.** Many LED walls are sent an ordinary picture and show a part of
  it, at a place their installer set. Each screen, audience or stage, has, under **LED wall or
  other shape**, **Use: The whole display** (as usual) or **Only a part of it**, with four
  numbers in the display's own pixels: Wide, High, From the left and From the top. The picture
  is drawn at the part's own size and copied there pixel for pixel; the rest of the display is
  black. Picture (above) then goes by the part's shape, and the previews and the stage screens
  show the part. The numbers start as the whole display, so nothing changes until one does; a
  typed number is taken when it is finished; they are kept while the whole display is used.
  Numbers that don't fit are kept as typed, and the picture is moved in or made smaller so that
  the audience always has one, with a line saying so. An NDI or DeckLink output takes a part of
  its 1920 × 1080 picture the same way (one played at 720p is made smaller by its card). A key
  follows the screen it is the key of. On a display driven with no window system, a video is
  then painted with the slide, not shown on a plane of its own. `sp screen set SCREEN
  part=1920,384,0,348` (`off`, `on`).
- **A test picture for walls.** Any screen, audience or stage, can show a picture made for
  lining up an LED wall, drawn at the screen's own size and never as a slide: its outermost
  pixels as a white line, a cross through the exact middle, numbered squares counted from the top
  left (nothing but the moving bar covers a number, so a faulty panel can be named by it), a circle that must look round, eleven steps of grey, lines one pixel wide (they blur if
  anything on the way scales the picture), a bar that moves eight pixels at each refresh of a
  60 Hz display, and the screen's name, size and refresh (with a part of a display, the
  display's size too). **Test picture: On this screen** in the screen's own settings puts it on
  that one; **Wall** beside the test patterns in Settings › Screens puts it on every screen. It
  shows only when somebody asks for it, says so under the preview with **Off**, and goes at once.
  A screen switched off shows none, and one test takes the place of another. The preview shows
  it as the screen does, smaller. `sp test wall [SCREEN]`, `sp test off`; the commands count as
  changing what people see, so Hold and the live lock apply to them.
- **VoxLive captions, per screen.** While VoxLive is connected and has screens, each audience
  screen's look has a line of its own under the layers in the screen editor in Settings › Screens: VoxLive captions,
  On or Off, with a sentence saying what it does ("On: this screen shows the captions while
  VoxLive is live." or "Off: while captions are live elsewhere, this screen shows nothing in
  place of the slide."; the line keeps the room of the longer of the two, so switching moves
  nothing). It is on for every screen until
  switched off, screens saved before it included, and is kept with the screen's look; Show
  Everything gives back the layers and leaves it as it is, so it never puts the captions back on
  a stream, and Settings › Screens' Details say "no VoxLive captions" beside the layers. Off (a stream that carries the songs and the Bible, say),
  while VoxLive's captions are on screen (one of the VoxLive item's slides, or a slide whose own
  boxes or layout behind it, in the theme version that is on, show a VoxLive screen's live
  display) that screen shows nothing on the slide layer, as if it alone were cleared, going there with the transition a clear has; its media, props, messages and
  announcements are as ever, and once a verse or anything else is put up it shows that as usual.
  Switched while the captions are up, it changes at once. NDI and DeckLink outputs (fill and key
  too) send nothing of the captions, and a stage screen's picture of such a screen shows what it
  shows. A stage screen has no switch: it shows the words of the slide on screen, and the captions
  have none. `sp screen SCREEN voxlive on|off` (or `screen set SCREEN voxlive=on|off`) sets it,
  and `sp screens` says it.
- A font is opened the first time a slide uses it, once for the screens, the thumbnails and the
  editor together; fonts no slide uses are never opened. A large font costs memory only for the
  letters used: on a Mac the emoji font and the other large fonts the computer comes with are
  used where they are, from its read-only system volume, and another font of 4 MB or more (on a
  Mac or Linux) from a private copy, an instant clone on a Mac's own disk, made in a folder of
  the caches only the user may enter, and nameless as soon as it is opened. Smaller fonts, and
  every font on Windows, are read into memory. A font file that a font manager, an update or an
  installer changes or removes while SoftPresenter runs changes nothing until the next start (it
  could once crash the app in the middle of a song). The screens never open a font file
  themselves: one not opened yet (normally the slide thumbnails have opened it already) is
  opened meanwhile and the slide drawn again once it is there, within a few thousandths of a
  second; until then its words are drawn in fonts already opened, or left out.
- **See-through screens, for a church that streams.** An audience screen's Background can be
  Solid (as usual) or See-through: clear wherever nothing is drawn, for lower thirds over a
  camera, which a video switcher or streaming app lays the words over (the hint over the choice
  says so). A DeckLink screen its card keys is see-through by its Keyer choice (above). A
  see-through screen leaves out whatever would cover the whole picture: the media behind the
  words, every theme's background
  colour and picture (the announcements' too), and its own colour; its covered edges are cut
  away, not coloured. Everything placed on the slides stays: the words, the layout's and the
  slide's own shapes and pictures (a lower third's bar), props, messages, the copyright line and
  the announcements' words. With the audience screens off it is all clear. Its fades are true
  cross-fades (a push or a wipe would leave the old words showing under the new, with nothing
  solid to cover them), and a fade through black or white goes through clear. Over NDI the clear
  parts go with the picture (NDI's RGBA, which NDI's documentation says is not premultiplied);
  Soft edges chooses how a partly solid pixel's colour is sent, Straight (the usual, and NDI's
  own way) or Premultiplied, for whatever the switcher expects. A display or window can't show
  see-through, so there the screen shows its picture solid: the colours as they are, or
  premultiplied (as over black). The screen editor’s small picture of the screen has a
  chequerboard behind it; the Program preview shows the room's picture, not the see-through one.
- **Key and fill.** For a switcher that takes the words and their shape as two inputs, another
  audience screen can be made the Key of a see-through one: it shows how solid each pixel of
  that screen's picture is, white where solid, black where clear, greys at the soft edges, while
  the see-through screen shows the colours (the fill). The key is made from the very picture its
  fill shows, so the two always show the same slide at the same moment, fades and builds
  included: on two displays or windows, from the picture painted for the fill's window as it is
  given it; on two NDI names, from the same pixels read back from the GPU once and handed to
  both together. A key whose fill is not going out, or is on the other kind of output (one NDI,
  one a display), shows black, which keys nothing in, and the screen editor in Settings › Screens and `sp screens`
  say why; the key of a solid screen is all white. Two displays, or two NDI names, still go out
  each on its own clock, so unless the outputs are locked together a switcher may get the two
  up to a frame apart; over NDI, one see-through screen (which carries its own alpha) has no
  such gap.
- **A hold-up of the screens says where it went.** Should the screens ever stand still for a
  tenth of a second or more, the log gets one line saying when, the longest step and what it
  was for (a window, the NDI and DeckLink picture of a screen, the preview), and how long each
  kind of step took: the video's picture, building the picture, painting it, reading it back
  for NDI and DeckLink, handing it over, a window's next picture from the system, showing it,
  and the locks shared with the operator's window. The line each minute counts the passes over
  50 and 100 ms and the pictures the windows showed and didn't; screens' windows being covered
  and uncovered, the displays changing and a slow try at opening a DeckLink device are logged
  too, and the last few hold-ups of a picture's time or more are kept for the line that says
  what held up an NDI picture. All of it costs a few readings of the clock.
- **A screen's window the computer is slow with doesn't hold up the others.** The system lends
  each window the pictures it draws into, and on a Mac can take about a second to give one back
  when it isn't showing the window for a moment. The screens wait for one a twentieth of a
  second at most: that window keeps its picture until its next comes, and NDI, the stage
  screens, DeckLink and the operator's preview go on moving. While an NDI screen somebody
  watches or a DeckLink card is drawn for too, the windows of one drawing are waited for a
  sixtieth of a second in all (16 ms): a display whose pictures come slowly (behind an HDMI
  splitter, on a slow connection, at 24 or 30 Hz) then misses pictures of its own, and the
  stream never waits for it. A window passed over is shown the picture it is owed the moment
  its next one comes, with nothing else drawn for that, so it never keeps a part of a fade or
  the slide before on screen. The log says when a window's picture took a twentieth of a
  second or longer to come, and how long.
- **The screens only, for a box behind a room's TVs.** `softpresenter --screens-only` opens no
  window of SoftPresenter's own, only the screens, for a small computer such as a Raspberry Pi 5
  that someone runs from a phone (Remote Control, or the room's code) or with `sp`, with nobody
  at the computer. Every display it has is a screen's (none is kept for an operator), so a
  screen set to Automatic, as a fresh copy's one screen is, fills the first display, and stays
  Automatic, filling whichever display is there the next time. The screens' windows stay above
  other windows on desktops that support window levels, and show no pointer or close button.
  `sp`, Remote Control, timers, video and sound go on as usual; the phone page's live picture
  is the audience screen's own picture made smaller, and nothing is painted for a window that
  isn't there (no Program preview, thumbnails or media strip). A question the app would ask in
  a window of its own isn't asked; the log says so. See
  [cli.md](cli.md#the-screens-only-for-a-box-behind-the-tvs).
- **A room's TV says how to run it while nothing is on it.** In a screens-only copy, an audience
  screen with nothing on it shows a waiting screen in place of black: the room's name (`sp
  settings set room_name=…`, at most 40 letters; the computer's name until one is set) on a
  dark panel, with a lamp and one word for its state, and on a light card beside it the room's
  code as a QR code with "Scan to run this screen" and the address under it, to type on a
  laptop. A phone on the church's network that scans it joins the room; an iPhone whose
  scanner shows the page inside its own app is told to open it in Safari first, so that it stays
  signed in. Under the name it says
  that the phone must be on the church Wi-Fi, and that a phone which says the page is not
  private should go on. A slide, a video or anything else put on the screens takes its place.
  The phone that joined holds the room: while its page is connected, and for 10 minutes after,
  cleared screens are black and no code is drawn; when it signs out, is released or forgotten,
  or has been away that long, a new code is on the screen. Once that phone has been away 10
  minutes with something still on the screens (a prototype), the code is shown small in the
  bottom right corner over it, on a light card with "Scan to run the screens" and the room's
  code to type, so someone in the room can take over; it goes when a phone holds the room
  again. With no room phone remembered (the box run with the password), nothing is shown over
  what the screens show. With Remote Control off or listening
  on this computer only, it says "Phone control is off"; with no address on a network, "No
  network". It is
  laid out for the screen's own size (wide, 4:3, or standing on its side), in the app's language,
  and is drawn by the screens' own painter, so it looks the same on a Raspberry Pi. Stage
  screens, see-through screens and a screen switched off never show it, and neither does any
  screen of a copy with a window of its own: there an empty screen is black, as ever. The code
  on it lets a phone run the screens, so it stays in the room: a screen sent over NDI or to a
  DeckLink output never has it (it is black while empty), and neither does a stage screen's
  picture of an audience screen.
- **Fill and key from the box's two HDMI outputs.** On a box that shows its screens through the
  display's own planes (below), a screen and its Key on the two outputs are set up together and
  every change is made for both in one commit: the key's planes show the mirrors of the fill's
  (white at each pixel's own alpha) at the same plane alphas, so the key is the fill's alpha at
  every step of a dissolve, and neither is painted again for one. The fill is a solid screen
  (its key all white) or a see-through one sent premultiplied; one sent straight, or two
  displays whose modes differ, are shown each by itself as before, and `sp screens` says why.
  The two outputs do not start in step by themselves, so the key's is lit a measured moment
  after one of the fill's refreshes until the two are within 200 µs (tried again while its start is held up, ten times at most), and no commit is made from
  1.5 ms and one blanking before a refresh until one blanking after it (2.8 ms in all at
  1080p60, 5 ms at 1080p23.976), so both take it at the same one. A Raspberry Pi 4 misses
  refreshes with three planes on each of two outputs above 1080p30, and is given one each
  there (a fade is then painted); a Pi 5 keeps three each. A video on the Announcements layer
  that fills the layer alone goes onto the fill's video plane as it is decoded, under whatever
  is shown over the layer (a message, a prop) painted on clear, and the key's plane under its
  mirror shows white where the video is, at the same plane alpha, set in the same commit: the
  key is solid over the video's rectangle and clear beside a video fitted inside the screen.
  A dissolve in which that video comes or goes fades the video's plane under the mix of the
  two pictures on both outputs. The same holds for a see-through screen with no key. (A
  see-through screen still leaves out the media behind the words. A video in a box on a
  slide or in a prop, one with clear parts, covered edges, and a screen sent straight are
  painted, as before.)
- **A format for each display.** `sp screen set NAME mode=1080p23.98` drives that screen's
  display at that format on such a box, matched by the mode's exact pixel clock (23.976 is
  74.176 MHz, 24 is 74.25); `mode=auto` takes the mode the device asks for, and with none
  chosen it is 1080p60 where offered, as before. A format the display does not offer is said
  in the log and in `sp screens`, and the usual one is used.
- **The sound goes out with the fill.** On such a box a video's sound and the audio's go out of
  the HDMI output of the screen that carries the picture: the first audience screen on a
  display that is not a key (or a stage screen when there is no audience screen), so with a
  fill and its key on the two outputs the fill's cable carries the sound and the key's never
  does. A Raspberry Pi's HDMI-A-1 has the sound card `vc4hdmi0` and HDMI-A-2 `vc4hdmi1`, where
  ALSA's default is the first card (a Pi 4's headphone socket). The card is opened by its ALSA
  name (`sysdefault:CARD=vc4hdmi0`) at 48 kHz, the rate every HDMI sink with sound takes, with
  a buffer of 2048 frames taken 512 at a time, and the sound moves at once when the screen
  moves to the other output. With only keys on displays nothing is played; with no screen on a
  display it is ALSA's default. What the box's own sound settings name always wins
  (`ALSA_CARD`, `ALSA_PCM_CARD`, `/etc/asound.conf`, `~/.asoundrc`). `sp screens` and
  `sp status` say where the sound goes. Measured on a Raspberry Pi 5 (fill and key at
  1080p23.976) and a Pi 4: over two and a half minutes the card's count of samples stayed
  within 6 ms of the computer's clock (4 to 19 parts per million apart), and moving the sound
  to the other output and back left it unplayed for 11 and 13 ms.
- **A main computer in control of a room, and the room's admin above it.** A SoftPresenter
  Room box attached to a main computer (`sp room attach`) follows it whenever both are on, and
  stays attached until the main is forgotten at the box. While the main is connected, the room
  phone, and any program paired with the box (even with editing allowed), only watches: whatever
  it sends but reading, looks, themes, stage, identify and the notices among it, and pictures or
  videos for the media bin, is refused with "The main computer is in control of this room."
  Nothing the phone left behind acts under the main's picture, nor once an admin brings the box's
  own show back: a slide's Go to Next is cancelled, the video is paused, announcements go, the audio
  stops, Identify goes off, and the room's audience and stage screens are on, not left off at the
  box. The room's admin
  (`sp` at the box, an AI assistant set up there, or a page signed in with its password) always acts: what it puts on the
  screens or takes off them (a slide, Clear, media, a message, a prop, a timer started, the
  video played or paused, the main theme or a look chosen) shows the box's own show until the main's next
  change, while preparing a song or a playlist leaves the main's picture where it is. The room
  phone's Leave This Room leaves at once while the main is in control, without clearing, and says
  the main computer keeps the screens. The admin can disconnect the box from the main (`sp room main disconnect`): the
  main stays paired, is told why, and is followed again
  only when the admin says so (`sp room main connect`). The main can let go of the room (`sp room
  release`), so the room phone runs it, and takes control again only with `sp room take`, even
  after a restart. See [cli.md](cli.md#rooms).
- **Screens on the display's own planes, on a Linux box with no desktop.** Started from the
  console or as a service, with no Wayland or X11 desktop running, a screens-only copy shows its
  screens through the display hardware itself (the kernel's mode setting), so the box needs no
  compositor. Each connected display is one a screen can fill, at the display's preferred mode,
  and one plugged in or out is noticed at once. Where the slides are painted on the processor,
  as on a Raspberry Pi, a slide goes to the display with one copy and nothing on the GPU, and a
  dissolve or a fade through black between two slides is the display mixing two pictures at
  each refresh. So is an object of a slide that fades in or out by itself (an imported
  PowerPoint picture, a box with a build): the slide without it and the slide with it are painted
  once each, and the display mixes the two. One that moves too (it flies in, or follows a path) has
  a plane of its own with its picture alone, which the display lays a whole number of pixels on at
  each refresh, under what lies over it on the slide. That holds while one object alone is on its
  way, on one display with nothing else to draw for (no stage screen, NDI or DeckLink),
  and with nothing else moving on it. Over a video, the slide without the object is on a plane
  above the video's and what the object adds is on a third, whose alpha alone changes; where the
  display has no third plane, or the two slides don't come apart so, they are mixed on the
  processor at each step, as in a dissolve. Painted at each step are an object that grows, one that
  moves over a video with something lying over it, one that moves and is larger than the slide
  (with its shadow), and two that are on their way at once. A video behind a slide is read from FFmpeg straight into the display's own
  memory (five buffers, made once and used for every video) and shown from there on a plane of
  its own, scaled and turned into colours by the display hardware, with the slide's words on
  the plane over it: a new picture of the video changes which buffer is shown and touches no
  pixel, and a new slide or a dissolve between two slides changes only the upper plane. That
  holds for a video that is all that is seen behind the slide (one that fills the slide,
  whatever picture or colour it hides, or one fitted inside it on black), in BT.601, BT.709 or
  BT.2020 colours (its pictures are at most 1920 x 1080, as everywhere, and the display scales
  them). How a video's pictures are read is chosen as it starts, from what the screens show
  then: one that no screen would show from the display's memory is asked of FFmpeg as ready
  pixels, which the painter draws from as they are. A phone page's preview of such a screen is a small still put
  together from the video and the slide, twice a second at most. Anything the planes can't show
  that way (a see-through screen sent straight or a key shown by itself, a fade through white, the fade in which a video
  starts or stops, a video with a picture or a colour showing around it, slides painted on the
  GPU) is painted
  as for a window and then handed to the display whole, so the picture is the same; the log
  says which, once for each reason, and when a video goes onto its plane and leaves it. A screen that is switched off stays black on its display,
  which keeps its signal. A screen set to a window, or with no display to fill, isn't shown, and
  the log says so.
  `SOFTPRESENTER_PLANES=off` goes back to windows. See
  [licences/display-planes.md](licences/display-planes.md) for the libraries.

<img src="images/screens.png" alt="Output, theme, layers and background controls for a screen" width="620">

## Copyright and settings
- **The app in other languages** (`i18n.rs`, tables in `crates/sp-app/locales/`; how to add words:
  [docs/translating.md](translating.md)). Settings › Language has the choice as six keys: This
  computer's (a small screen, with the computer's language named in that language under it), then
  English, Deutsch, Español, Русский and Українська, each written in itself with the flag it is best
  known by; the setup's first step has the same choice as a menu ("El idioma del ordenador (Español)"). A choice shows at once, with no restart, and is kept with the preferences (`language`).
  Spanish, Russian, Ukrainian and German are written for the whole window (German not yet read by a
  German speaker): the top bar, the keys sheet, the
  left column (libraries, playlists and their menus), the slides area (with the slide,
  arrangement and times menus), the bar and the media strip under it, the right column (preview,
  layer keys, Clear All, the tool tabs and what is in them), the Bible view, the Bibles window,
  the Edit view (its lists, tools, inspector with its NDI Source section, an NDI box's tag on
  the slide, stage layouts and Edit Words), the Themes view, the
  find box's results, Settings (every page and what each row of its list says), the screen editor in Settings › Screens (the list, each screen's output,
  look, background, key and DeckLink rows, and what each screen is doing, which `sp screens`
  gives in English), the first-start setup, the New Song and New Slides sheet, the confirmation
  sheets, the notices list and everything said in it, and the Mac's menu bar (it changes with the
  language at once; `sp menu` keeps the English names). Still English: what NDI, the DeckLink
  driver or a video file says in its own words when something fails, shown as it comes; a word
  with no translation yet shows in
  English. What the app names is named in the language set: the first playlist of a first start
  (its name follows the language until anything changes the playlists, as the computer's
  language is read after it is made and the setup may choose another), a new arrangement, theme,
  copy of a theme, theme template, screen ("Pantalla 2", "Pantalla del escenario 1"), audio
  playlist ("Audio", "Lista de audio nueva"), message for words shown once and start-up macro,
  and a new
  box on a slide, with the sample words it says ("Texto 2" saying "Texto"; a shape by its shape,
  "Estrella 2"; "Página web", "Fuente NDI"); a name a church gave stays as it
  is in every language, and nothing already saved is renamed. A new box is listed by its name
  until it has words of its own, in whichever language it was made. The built-in theme's name
  (Built-in, "Incluido"), its templates
  (Two languages, One language, Bible, Blank) and the boxes' roles (Main, Translation, Reference) are
  shown in the language set while they keep the name the app gave them, and the Theme Editor's
  boxes say the sample words in it ("Text", "Texto"); their files keep the
  English (a name retyped as the window shows it changes nothing), and the message for words
  shown once and the start-up macro are found by a mark or an
  id, never by their names. German has its number and quotation rules (1.234, 0,4, „…“) and its
  plural forms, speaks to the operator with du, and a computer whose language is German (in
  Germany, Austria, Switzerland or anywhere else) starts the app in it. Off a Mac the
  keys are named as the language's keyboards print them (Strg+Umschalt+1 in German, Ctrl+Mayús+1
  in Spanish). Controls take the width of their words in the language set, and a place
  with a fixed room (a layer key, the find box, All Presentations) uses a short form when the usual word
  is too long. Songs and Bible text stay as they are. The log and the `sp` command line's replies
  stay in English whatever the window speaks (a notice is logged in English, and a reply that
  repeats what the window said gets its English back, `i18n::english_of`); the window, the
  notices list and the remote page speak the language set.
- Each song's Artist, Author, Publisher, Year and CCLI Song # (the Info icon at the right of its header, beside Edit Words, Arrangement and Notes), and a
  copyright line on the screens on a song's first slide, last slide or every slide, with the
  church's CCLI licence number, chosen in **Settings › Slides**. That page shows what the room sees
  with every song: the line drawn on a small slide (the first song whose details are filled in,
  its first two lines and its line as the screens show it), First slide, Last slide, Every slide
  and Nowhere as four keys, each with three small slides marking where the line falls, and the
  licence beside them (under the slide when the window is narrow, so no word is ever broken);
  then End of a song (below); then Between slides, the transition for all slides as the bar under the slides has it (Cut,
  Dissolve and Fade as keys with a picture of each, and More… for every kind with its time and
  direction), and Carry on to the next item (Continuous) On or Off; then In your window, Grid,
  Words only or Table, how a song's slides are laid out in the window, and Interface size.
- **Song Report for CCLI.** A song shown on an audience screen from a playlist is recorded
  once per playlist item per local day. A reprise in its own item counts separately. The local
  history keeps the time, song details and playlist name. On startup, entries older than two
  years are dropped from `song-uses.jsonl` in the data folder. Choose **File › Song Report…** on
  a Mac, or Choose Dates… in **Settings › Slides › Song Report** on Windows and Linux, to save a
  CSV for this month, last month, the last three months or a custom date range. It lists each song's title, CCLI Song
  #, authors and count, with the church's CCLI licence number in the first comment line. Songs
  without a CCLI number appear last.
- **The end of a song's mark** (Settings › Slides › End of a song, or `sp settings set
  end_mark=on|off`; off until switched on): three stars, `*    *    *`, under the words of a
  song's last slide. The card shows a small slide with the first
  song's last words (and the last line of their translation, when it has one) and the mark
  under them (under each language, as the main theme's look has it), beside Mark the end of a
  song, On or Off.
  - **Its look is the theme's.** Which mark (one of seven: `* * *`, `- - -`, `° ° °`,
    `• • •`, `● ● ●`, `▪ ▪ ▪`, `■ ■ ■`), its size (40% to 160% of the words' size in steps of 10,
    80% as it comes), its colour (the words' own, or one of eight), its place (under the
    last line, or the bottom of the screen: as low as it may go, 3% above the bottom or just
    over the copyright line), and on a slide with a translation, **Under**: **Each language**
    (as it comes) or **The last words only** (`EndLook::under`; a theme's file says it only
    when it is the last words only, so a file from before reads as each language). A theme
    that never chose a look draws three stars under each language's words, and its file says
    nothing of it. A song with a theme of its own ends with that
    theme's mark. The mark always takes the words' font, outline and shadow.
  - **One small window** sets it, with a small last slide at its left that shows the mark as
    it will be, and Mark, Size, Colour, Place and Under at its right; a change applies at once
    and Done closes it. Under is greyed while Place is Bottom of the screen (its hint: "At the
    bottom of the screen there is one mark"); its choices' hints say what each does with a
    translation on screen. For a song with a translation, the small slide draws a mark under
    each language while Under is Each language and Place is under the last line: the main
    words' mark in the room kept between the two languages (drawn smaller where it doesn't fit
    there, from about 100% up), in their size and colour, and the translation's under it, in
    its own; otherwise one mark, in the main words' look. A mark with no room for its size at
    the foot of the small slide is drawn smaller too. The words stay where they are whichever
    is chosen. It opens from Settings › Slides' **Change how it looks…** (the main
    theme's, which `sp settings set end_look_mark=… end_look_size=…` sets too) and from **Song end** › Change… among a theme's own rows in Edit › Themes (a song
    template open, nothing picked). Nothing in it moves as choices change. Each mark's chip
    shows three of it, in chips of one width; the window writes the marks in SoftPresenter
    Sans, which has all seven, so it shows the same marks on every computer. A theme's look
    is the window's from the start of the app (`HomeState::list_themes`). A change is written
    to the theme's file once the clicks pause for a second, and at quitting. Opened in the
    Theme Editor, the window holds the keys that run the show only while the editor is there,
    and goes with the editor however it is left (a view asked for by a key, a menu, `sp` or
    the phone).
  - **The Theme Editor put away to show something else** (Go to the Slide on Screen, a
    passage asked for by `sp` or the phone, a find result opened, an import that has finished,
    a new song, Reflow, a song of the song catalog) is closed, and its theme saved; the keys
    that run the show act from that moment, with the window drawn or not. The slide that is up
    is not drawn again with the theme: it reaches the screens with the next slide. Left with
    Done or for another view, the theme is shown at once.
  - **While a last slide is up.** A change of the look dissolves on the screens, as switching
    the mark on does, and the slide's own transition isn't played again; the same on a screen
    with a theme of its own. With the Theme Editor open, the slide that is up is not drawn
    again for it: as with every change made to a theme there, it reaches the screens with the
    next slide, or when the editor is left with Done or for another view.
  - **Which slide.** The last place in the order the song is sung in whose slide has the song's
    words and isn't disabled (`end_mark::last_sung`). The song's words are those in its main
    language's and translation's boxes: a caption, a clock or a title in another box is not.
    Blank slides at a song's end are passed over, so a song brought in with a blank last slide
    is still marked under its last words. With an arrangement it is the slide the order ends
    on, when it is sung last and not when the same slide is sung earlier; a slide clicked takes
    its next place in the order, as Next does.
  - **Where and how.** The mark takes the face, weight, colour, outline and shadow of the
    largest of the song's words on the slide, at 80% of the size those words were fitted to,
    its top half a line of theirs under the last line of the lowest words, centred on that
    box, and no more solid than those boxes are. With two languages (the main language's box
    and the translation's, each with words), under the last line and Under set to Each
    language, there is a **mark under each language's words**, each in the look, colour and
    size of the words it is under (a colour the theme chose goes to both), placed and fitted
    as the one mark is with its own words alone (`each_language_marks`):
    - the lowest words' mark first, against the slide's own floor, as one mark;
    - words with the other language's under them (stacked) have their mark between the two,
      against a floor a quarter of a line of their words over the other's first line as it is
      drawn: their words move up or come out smaller for it, by as much as the mark and its
      two gaps (1.3 lines of theirs) need (four lines filling a box right over the
      translation's came out 22% smaller in a test; fewer lines in a box that tight, more),
      never the other language's; then the mark is drawn smaller, down to
      40%; then it is left out, and the log says so;
    - words side by side each have their mark under them, against the slide's floor: the
      other column is no floor to a mark that clears it across the slide;
    - words with the other language's beside them and reaching lower, where the mark would
      lie, get none: it is left out on purpose, and the log says so (`[screens] the end of a
      song's mark was left out under one language's words of the last slide, on purpose…`);
    - each mark is checked where it will be drawn, at its size and width, against the box
      round the other language's lines, and one that would lie in it is left out, logged the
      same way.
    The Last words only, and the bottom of the screen whichever Under says, keep one mark as
    it always was: in the look of the largest words on the slide (the main language's in the
    built-in theme, and wherever they are the larger), under the lowest. A slide in one
    language is drawn exactly the same under either. It is a
    layer of its own, drawn by the painter after each screen's own theme has laid the words out
    (`sp-render`'s `end_mark_place`), so on a slide with room for it the words keep their size
    and place with it on or off. It comes to the screens with the slide (`Frame::end_mark`), so it goes on and off with
    the slide's own transition. On a slide with builds it comes once every build has played:
    after the last lines a click brings, never over words still coming in.
  - **On a full last slide** the mark has a place wherever there is room for its smallest (the window says so: "On a full last
    slide the mark moves down, as far as the screen allows. If there is still no room, the
    words are made a little smaller for it, or the mark is."), found in this order:
    1. It moves down: under the last line it may lie below the words' box, as far as the
       lowest it may go (3% above the slide's bottom, or the copyright line's top where that
       shows), the gap under the words closing from half a line to a quarter line.
    2. The words make room (`end_mark_shorter_box`): the lowest words are fitted to a box
       taken shorter at its bottom, by the least that gives the mark its room at its own size.
       Words with room to spare in their box only move up in it; words that fill it come out
       a little smaller, as the theme already makes them to fit (eight lines filling a box
       over most of the slide came out 4% smaller in a test, 8% over a copyright line). They
       never spill out of their box for it.
    3. Where the words can't give room (a theme that keeps their size in a box they fill,
       words at their least size, a box that grows round its words), the mark is drawn
       smaller, in the room there is, down to 40% of the words' size.
    4. With less room than that it is left out, and the log says so once for the slide
       (`[screens] the end of a song's mark was left out…`).
    How a slide's marks go and its words make room is worked out once and remembered with the
    fonts (`Fonts::mark_room`: by the words, their looks and places, the mark's look but its
    colour (Under and Place among it) and how low it may go, which together decide where the
    lower language's words are drawn and so the floor of the mark over them; the same for a
    screen of any size), so a slide drawn again and again behind a playing video only looks it
    up. Known and left as it is: on a slide with builds the mark
    comes once every build has played, and where the words then make room for it they take
    their new place and size at once, with no movement of their own.
    The same holds for a mark at the bottom of the screen, which is drawn wherever it clears
    the words (it used to be left out whenever the place under the last line had no room).
  - **Never.** On a song that loops; on what the app makes (a Bible passage, VoxLive's
    captions, a song of the song catalog); on what has no song's words (a deck of text boxes
    or pictures brought in from a presentation file); under words that scroll or sit in a
    turned box; while the words are hidden (it dissolves out and back with them); on stage
    screens and thumbnails. It never reaches into the lowest 3% of the slide, or past the
    copyright line's top on the slides that show one, and never lies over the words.
  - **The copyright line's Last slide** is this same slide, so the line and the stars always
    land together; what has no song's words keeps its written last slide for the line.
- **Interface size** (Settings › Slides › In your window, or `sp settings set interface_size=`):
  how large the operator's windows draw everything. **Automatic**, the usual, draws a window
  bigger than 1440 × 900 points (the size the layout was drawn for) larger in proportion, by the
  side it has least of, in steps of 5% up to 125%: a 1920 × 1080 window draws at 120%, and a
  full-screen window on a 27-inch iMac (2560 × 1440) at 125% (160% in proportion was too much),
  so the library, the preview, the layer keys and the tabs grow instead of thin columns round a
  huge middle;
  from 1440 × 900 down to 1100 × 700 nothing changes. **A window smaller than 1100 × 700 points**
  (the layout's least size; a laptop of 1366 × 768 opens at 1302 × 632, one of 1920 × 1080 at 150%
  at 1232 × 600) is drawn smaller under Automatic, in the same steps, down to 90%: 90% on both of
  those laptops, 95% on a 1440 × 900 MacBook. A size chosen here is never made smaller for it.
  The names on the layer keys, the tool tabs' keys and the top bar's keys stay 10 points or more
  on the screen. Where the layout is still too low for the right column, that scrolls, with Clear
  All in sight (see The right column).
  The window itself is never smaller than 950 × 540 points under
  Automatic (1056 × 600 with 100% or more chosen) where the display has room for that, as it
  opens, when its edge is dragged and after it is moved to another display; on a display that
  hasn't (1920 × 1080 at 175% or 200%) it is as large as the display holds, and every key keeps
  its size. Or a fixed **100%**, **125%**, **150%** or **175%**,
  never more than keeps the window's layout at its least size (1100 × 700 points): the row says
  what it draws at now ("Now 110%, as large as the main window has room for"). Or a smaller
  **80%** or **90%**, for a window where everything looks too big (full screen on a 1080p
  display, say): always what was chosen, whatever the window's size, since the layout then has
  more room (a 1920 × 1080 window at 80% is laid out 2400 × 1350 points); the slides' thumbnails
  and the previews keep their usual size, so the window shows fewer of their pixels than they
  have and they stay sharp. It is the
  toolkit's own zoom: the words are drawn afresh at the new size, never stretched, and the
  slides' thumbnails and both previews are drawn larger with it (up to twice their usual size,
  only on a display that has the pixels for it), so they stay sharp. Settings uses the same
  interface size as the rest of the operator’s window. A new window size takes effect once it has stayed the same for a
  moment, not at every step of a drag. A choice shows at once and is kept with the settings. The
  screens never change; the phone's remote page has its own size. The toolkit's own Command-plus,
  minus and 0 no longer change the size (Command-plus and minus make a slide's words bigger and
  smaller, as the Format menu says).
- **Settings in the main window** (Cmd+, or Ctrl+,), with its pages in four groups down the left
  and each page scrolling in the middle. The top bar, preview, layer keys, Clear All and tool
  tabs stay available. The keys that run the show (Space, the arrows, Enter, the letters, the F
  keys) do nothing while it is open, as when it was a window of its own: it covers the slides.
  Press the Settings key again, or Escape with no field or menu active, to return to the
  previous view. Each section’s row ends in how
  its page stands in the fixed-width face, with a green light when something is on: **The room**
  (Screens, "3 of 4 on"; AirPlay, On or Off; Sound), **On screen** (Slides, with the transition
  for all slides; Groups, each group's colour, name, key and how many slides use it; Language,
  Auto or the language chosen), **Connect** (Integrations, "1
  connected"; AI assistants, Off, Can prepare or Runs screens; Phone remote, Off or how many
  people are connected) and **Advanced** (Keys, Command line, Song files, About), with Set up
  SoftPresenter… under them. There is no General page: its copyright line is in Slides, its
  Language in Language, and its Reload songs in Song files. The sections scroll independently
  of the page at the main window’s minimum size of 1100 × 700.
- **Settings › Screens** is a page of cards: how many screens are going out ("2 of 4 going out"),
  and how many need attention, in amber; the check strip (Identify, and the test patterns Off,
  Colour bars, Grid and White, which everyone watching sees); All audience screens and All stage
  screens, the top bar's two keys, and Details, which adds a technical line to every card (where
  it goes in full: the display's size, NDI's name, size and rate, the DeckLink format and keyer;
  then solid, see-through and its soft edges, or another screen's key; the theme; the layers;
  covered edges; the colour; a stage screen's layout) and is kept with the settings. Then a card
  for each screen, audience screens first, three across where there is room: a picture standing
  for it (its colour or the checks of a see-through screen, where it goes, a green ring while it
  goes out, dimmed with Off or Not plugged in while it doesn't, MAIN on the first audience
  screen, and, while the screens are identified, its colour and name as the screen shows them),
  its colour, its name and an On key, what it is doing (green going out, grey off, amber for
  trouble: never Off's grey), and its kind and where it goes. The On key is the screen's own
  switch, as Off under Output in the screen editor in Settings › Screens is: off, it keeps where it goes, and on, it
  is back as it was (see Screens); a screen with nowhere to go yet has the key open it in the
  screen editor in Settings › Screens to choose where. A screen on a display
  that isn't plugged in has **Use a window for now**. A click on a card opens that screen in the
  editor in the middle column. **All screens** returns to the cards. The dashed **Add a screen** card adds an audience screen that goes nowhere until it is told where,
  opened there to be set up.
- **Integrations** (Settings): the services SoftPresenter works with, each the same card, two
  across where there is room: its logo (VoxLive's and TimelyChurch's, the owner's own; Canva's
  icon for Canva Sync; Worship Leader App's initials), its name and one line, then a light with
  how it stands in the fixed-width face and one key (Connect or Open), and a last, dashed
  card asking which other app or device the church uses, with **Request an Integration…**,
  which opens Report a Problem or Ask for Something (below) at Connect an App or Device. Worship Leader App's card shows only where the song catalog is offered,
  as before. A card opens
  that service's page in place, every one the same way and in the cards and rows of the rest of
  Settings: the way back to Integrations, its logo, name and how it stands with what it brings,
  the long line saying what it does, then its cards, what the service shows first (VoxLive's
  screens, Canva Sync's sync, TimelyChurch's upcoming services), then the presentation or the
  connection, then the account. What its hints said only under the pointer is written on the
  page, and trouble (a key refused, a service out of reach) is an amber line in the card it is
  about. Logos of other companies are
  their owners' trademarks, kept apart and not covered by the GPL
  ([docs/licences/logos.md](licences/logos.md)). **VoxLive** (live translation captions) is connected with an
  API key made in VoxLive (Settings › API keys, with the screens permissions), pasted on its
  page or piped to `sp voxlive connect`. The key is kept in the computer's store for secrets
  (below) and sent only to VoxLive, with redirects off; it never goes
  into a settings file, the log, a command's reply or a song pack, and only its first
  characters (VoxLive's own handle for it) are shown. Connected, the page lists the church's
  VoxLive screens in Your VoxLive screens (a row each: name, then captions or Scripture and
  the language, with Change Look ›), found again every 30 seconds, then Connection: the key's
  first characters with Find Screens Again and Disconnect. With no key, or one VoxLive
  refused, Connect has the field (Return connects too) and where to make a key; a
  key VoxLive refuses stops the asking until another is given, so the church's other devices
  aren't locked out, and a "wait" answer is waited out. A refused key is said in the notices at
  once. When VoxLive can't be reached, Connection says so at once in plain words ("VoxLive can't
  be reached. SoftPresenter keeps trying. Check this computer's internet connection."), and why
  (a lookup that failed, a timeout) goes in the log only. The notices say it only once VoxLive
  has been out of reach for two minutes, or at once while a VoxLive screen is on screen; once
  until VoxLive answers again or refuses the key, when the entry goes by itself, so a Wi-Fi
  change says nothing. A new key given meanwhile goes on with the same outage; Disconnect ends
  it, and its entry goes (nothing is asked then). Two failed answers more than five minutes
  apart (the computer slept) start its two minutes again. Disconnect forgets the key on this computer, after asking ("Disconnect VoxLive? … This can't
  be undone."). A key kept that couldn't be read (the operator said no when macOS asked
  whether SoftPresenter may have it, or a keyring stayed locked) isn't taken for no key: the
  card says "Key not read", its page says so with Try Again (and Connect, to paste another),
  and the notices say it once. The key is read again only when the operator asks, with Try
  Again, a click on VoxLive's card in the list, or `sp voxlive retry` at the computer (Canva
  Sync's: `sp canva retry`; the notice's own Try Again: `sp notices answer N
  keychain:try-again`). Once the saved key is read, its notice goes away.
  On Linux, VoxLive stays disconnected without a notice if the session has no keyring service
  or `secret-tool` is missing.
- **Where keys and sign-ins are kept:** one store for every key and token the app holds
  (VoxLive's key, Canva Sync's secret and sign-in), on every system, never a plain file or the
  log. On a Mac it is the Keychain. On Windows it is the signed-in user's Credential Manager,
  which Windows encrypts with the user's sign-in (a sign-in too long for one entry is laid over
  several, and replaced in a way that leaves the one before whole if the app stops part way).
  On Linux it is the Secret Service (GNOME Keyring, KWallet), reached through libsecret's
  `secret-tool` command, with the secret handed over on its standard input, never as an
  argument other programs can list. On Linux without `secret-tool` or without a keyring that
  answers, connecting is refused with a sentence that says what to install: nothing is ever
  written to a plain file instead. A keyring that waits more than two minutes (for its
  password, say) is given up on. A store that can't be read as the app starts is said in the
  log, and on Canva Sync's page only where Canva Sync was set up, so a church that uses
  neither service is not told about its keyring at every start. No error names the secret. A test copy (one started with
  `SOFTPRESENTER_DATA`) is the one exception, for trying the app only: it keeps its own in
  files in its own data folder that only its user may read (mode 600 on a Mac and on Linux),
  and never reads, changes or asks for anything in the owner's store.
- **Report a Problem or Ask for Something**: one window, 520 × 530 in every state, opened by
  **Report or Request…** under Settings' list and in Settings › About ("Something wrong, or an
  idea?"), both at Something Isn't Working unless words are typed under another kind, and by the
  last card of Settings › Integrations at Connect an App or Device. Three kinds across the top
  (Something Isn't Working, An Idea, Connect an App or Device, each on two lines where a
  language's name needs it) change only the three fields' questions: a few words (needed), what
  happens or what it should do (needed, with an example in it) and what was being done just
  before or how the church uses it (optional); what is typed stays. Send with a needed field
  empty is refused, said under Send. **Include this computer's details and its recent log** is
  ticked unless unticked: then the request also carries the computer as the anonymous reports
  describe it (SoftPresenter's version, commit and channel; the system, its version and
  architecture; the processor and its cores; the memory; the graphics card, its driver, the
  graphics library and its kind; each display's size, scale, refresh rate and which is the
  main one; how many screens are set up, on, and going to a display, a window, NDI and DeckLink;
  whether NDI, DeckLink and FFmpeg are there; the app's language; how long it has been running;
  no name of anything, no install id) and up to the last 200 lines of the app's log that pass
  the anonymous reports' cleaning (only the graphics, the screens' drawing, the window and video
  playing; a line that could hold a name, a quotation, a path, a file's name or a time of day is
  left out whole), each with the seconds since SoftPresenter started instead of the clock.
  **See What's Sent** shows all of that in words, in the fields' place, and Send sends exactly
  what it showed: it is gathered on a thread of its own each time the window opens. Unticked,
  only what was typed goes, with the version and the system, as the line under the tick says. No
  name or email is asked for, and nobody writes back: fixes and new things show in What's new.
  Send makes one HTTPS request (gzip JSON) to the project's own server (`reports.softpresenter.com`,
  the anonymous reports' server, with no redirects), on a thread of its own; the window says
  Sending…, then "Sent. Thank you." with what happens next for the kind, or in amber why it
  couldn't be sent (no internet connection, the server didn't answer, or it didn't take it, with
  "Try again in a minute" when too many came from that network just now) with Try Again. What is
  typed stays until it is sent (or SoftPresenter quits), however the window is left (Cancel, ✕,
  Esc, a failure); once sent, the window opens empty and ticked. **Open an Issue on GitHub ↗**
  opens GitHub's bug form (for a problem) or idea form in the browser with nothing typed in it,
  and the window stays. A test copy sends nothing and says so. What the server keeps is in
  [PRIVACY.md](../PRIVACY.md).
- **Canva Sync** (Settings › Integrations): keeps the announcements video fresh from the
  church's Canva presentation. It connects with an integration of the church's own, made in
  Canva's developer portal (an open-source app can't carry a secret of its own): the client ID
  and secret are typed on its page, and the sign-in happens once in the computer's browser (OAuth
  with PKCE, its answer taken on 127.0.0.1 only, at a fixed redirect URL the page shows to add
  to the integration). Or, on a computer where the old Canva sync script ran, **Use the Sign-in
  from the Old Sync Script** takes over its sign-in: read from its folder by the app itself
  while holding the lock the old script takes when it runs (so it can't refresh meanwhile;
  while it runs, the import waits to be tried again), kept in the Mac's Keychain, and its token file
  taken away so it can't refresh it; the page then says to switch the old script off, with the
  Terminal lines (every path quoted, each job's label read from its file) for the background
  jobs and menu bar plugin it finds that run it (it never removes them itself), until It's
  Switched Off is clicked. If the token file can't be taken away, the page says so and nothing
  is synced until It's Switched Off. The secret and tokens are one item in the computer's store for secrets (above), sent only to Canva, never
  in a file, the log, a notice or a command's reply. Canva's refresh tokens work once: each new
  one is stored and read back before anything else is asked of Canva, under a lock in the
  library folder so two copies of the app never refresh the same one (nothing is refreshed
  without it), and the access token is kept with its expiry and refreshed only when due; a
  sign-in Canva no longer takes stops the asking until the operator signs in again, and a
  refresh Canva answered in a way that can't be read is said to be in doubt ("sign in again if
  the next sync fails"). Quitting closes the screens at once; a refresh under way is then waited
  for with the window still answering ("Keeping the Canva sign-in…"), at most as long as a token
  request may take, and a sign-in that couldn't be kept before is kept. Disconnect forgets it on
  this computer, after asking ("Disconnect Canva Sync? … This can't be undone.").
  Signed in, its page has the cards Sync (when the video was last updated and its file, with
  Sync Now, or what a job is doing with Stop, which `sp canva stop` presses too), The presentation, Where it goes and Account
  (the integration's ID and Disconnect), and, while the old script must be switched off, The
  old sync script first. Signed out, Connect has the redirect URL with Copy, the client ID and
  secret, and Sign In with Canva.
  The presentation is chosen by pasting its link; its pages show as a strip of numbered tiles
  with their pictures (those under the divider dimmed, the divider ringed and named), and a click
  makes one the **divider page**: only the pages above it go in the video (Canva can't tell an
  app which slides are hidden, so volunteers drag old slides below it). If the divider is gone
  from the design, nothing is made and the page says so. **Sync Now** (or a macro's Sync from
  Canva step, or `sp canva sync`) exports those pages as a 1080p video, waits for Canva to render
  it (a few minutes; the page and the top bar show Exporting with the time so far, then
  Downloading with how far), downloads it outside the library, checks it (its size and an MP4
  header), and only then puts it in the library's `Media/Canva Sync` folder, named with its day
  and time ("Friday 6.00 AM - Announcements 11-20-26.mp4"). The media playlist Announcements,
  made to follow that folder when the divider is chosen, brings it into the media bin. The new
  video takes the old one's place in the bin (the same item, so playlists, macros and the
  screens keep finding it), a video playing takes it over at the end of its pass, and the old
  file is deleted once no player has it open (or lined up). Only videos Canva Sync made are ever
  deleted (it keeps their names): one the church put in the folder stays, and so does one a
  media bin item, a media playlist, a slide, a theme or a prop still names. Anything that goes wrong leaves the video as it was and
  says why on the page, as trouble in the notices and in the log; a video put in place is noted
  in the notices too.
  One sync runs at a time, a sync goes on while the window is used, and quitting stops it
  cleanly (a refresh of the sign-in under way is waited out, so its new token is kept). Nothing
  runs while the app is closed; a macro with Sync from Canva and Run When SoftPresenter Opens
  fetches a fresh video at each start.
- **TimelyChurch** (Settings › Integrations; for churches on TimelyChurch's plans that include
  its Worship API). Its address is built in (`https://app.timelychurch.com/api/v1/worship`), so
  Connect to TimelyChurch takes only a pairing code an administrator makes there (Worship ›
  Setlists › Devices, the Presentation apps card; two fours of letters and figures with a dash,
  once, within 15 minutes), or `sp timelychurch connect` with the code on its standard input.
  The Pairing code field is eight cells in two fours with the dash between: typing fills them
  from the left in capitals, the dash is never typed, and a code pasted with or without its
  dash, with spaces or in small letters fills them all; it is sent as `XXXX-XXXX` either way.
  Filling the last cell, typed or pasted, connects by itself, as Connect does, once for a code:
  one sent before (refused, then typed again) waits for Connect, and so does one filled in
  while Connect is greyed. A longer code pasted (up to 12 characters) is in a plain field and
  sent as it is, with Return or Connect. What can't
  be a code is never sent (Connect is greyed until the cells are full, and it stays in its
  field), and neither is any code while TimelyChurch's 429 to pairing lasts (the card says
  until when, and Connect is greyed until then); the store for secrets is shown to work before a code is spent.
  Nothing is asked of the network or the secure store until a
  code is given. The device token goes into the system's
  store for secrets (the Keychain, Credential Manager or the Secret Service; a test copy keeps
  its own in its own folder), only ever in the `Authorization` header, only to the address it
  was paired at, over HTTPS. The church is known by the id TimelyChurch gives it at pairing, so
  two churches never share a song or playlist. Connected, the page lists the upcoming services (a row each,
  its day and songs, and how it stands at the right: Up to date in green, Changed here, or newer
  in TimelyChurch and removed in amber), then Connection: "Connected to <church> · last checked
  …", Check Now and Disconnect (which keeps the songs and playlists made). A test copy can be
  pointed at a stand-in with `SOFTPRESENTER_TIMELYCHURCH_URL`, and its page then shows that
  address; a connection is taken up again only at the address it was made at, and a copy
  paired elsewhere asks for a new code ("This computer's earlier connection to TimelyChurch
  can't be used any more. Connect again with a new pairing code."). The services of the next four weeks are asked for soon
  after the start and then whenever TimelyChurch's answer is stale (its `max-age`: 30 seconds on
  a day with a service today or tomorrow, else five minutes, plus up to a tenth), with the last
  list's ETag, one request at a time and no more than 50 a minute, and nothing at all (a check, a
  song use, Check Now) before a 429's `Retry-After` is over; a song is fetched again when
  the list's `song_updated_at` for it moves; each service becomes a playlist
  (headings, placeholders for readings and other items) and its songs library songs (in a
  library named TimelyChurch), in groups in the order sung, with the published translation
  under each slide. A song or playlist nobody touched is brought up to date; one the church
  changed is kept and the newer version offered (`sp timelychurch newer`, `use-newer`,
  `keep-mine`); a service removed in TimelyChurch leaves its playlist, noted as removed; changes
  to songs wait while anything is on screen, and a playlist isn't made again while it holds the
  song on screen (its row on the card reads Waiting for its song; checks go on meanwhile, the
  newest kept). A system
  store for secrets that can't be read (locked, or its question answered Deny) keeps the
  connection, says so once, and reads it again later while nothing is on screen, or, when the
  question was turned down, only on Check Now or at the next start; meanwhile the card stands
  at Not read yet, with why, Check Now and Disconnect. A TimelyChurch song put on screen from its service's
  playlist on the service's day is told to TimelyChurch once per service, queued on disk with
  its own idempotency key until sent (none for a computer whose pairing didn't allow it, and a
  key longer than TimelyChurch's 8 letters is left out of the use). A computer disconnected in
  TimelyChurch (`device_revoked`, in a 401 or a 403, in any place a code may be) forgets
  the token, says "This computer was disconnected from TimelyChurch" and stops asking. Any other
  401 (`unauthenticated`, or none at all) and any other 403 (the church, its subscription or its
  plan) keeps the token: the card says Paused with TimelyChurch's own message
  ("TimelyChurch says: …", plain text on one line, at most 200 letters, control and
  right-to-left characters taken out, no link made live) or, without one, a sentence of ours for
  its code, and that the connection is kept; the notices and the log say it once. It asks again
  by itself, after the 403's `Retry-After` or `max-age` if it gives one, else about every 15
  minutes, and on Check Now and at the next start; the first answer ends the pause (songs
  shown meanwhile are still counted, to send later). A song use sends `song_id` and `arrangement_id` as JSON numbers when they are whole
  numbers up to 2^53 − 1 (the largest a server reading JSON as JavaScript does keeps exactly),
  as strings otherwise. The church's name from pairing is shown cleaned the same way, 100
  letters at most. A check that can't reach it is said in the
  card at once ("TimelyChurch can't be reached. …", why in the log only), asked again after 30
  seconds, then 60, 120… up to ten minutes, and in the notices, as VoxLive's is, only when a
  check two minutes or more after the first still can't, once until a check reaches it or the computer is
  disconnected (here or there), when the entry goes. Connecting when TimelyChurch can't be reached says
  so plainly too ("… Check this computer's internet connection and try again."). [timelychurch.md](timelychurch.md) has the
  design.
- **A VoxLive screen's look**, changed from Settings › Integrations › VoxLive: Change Look › on a
  screen's row opens its look, with a control for each setting VoxLive describes (a menu, a colour, a tick or
  a slider within VoxLive's range; only those that apply to the screen's mode) and a preview drawn
  by VoxLive's own display page in its free preview mode, so nothing reaches the projector or
  starts a translation while adjusting. **Save to VoxLive** sends only the settings changed, and
  the screen changes at once wherever it is showing. If the screen was changed in VoxLive since
  its look was opened, nothing is written: the page says so and offers VoxLive's look or saving
  over it. If VoxLive can't be reached, it says so plainly ("The look wasn't saved: VoxLive can't
  be reached. Check this computer's internet connection and try again."), why in the log only;
  `sp voxlive` says how the last save went until that look is closed or the key changes (one
  VoxLive couldn't be reached for, until VoxLive answers again). Revert
  lets the changes go; leaving the page or closing Settings closes the preview.
- **The VoxLive item**: once VoxLive is connected and has screens, the church's VoxLive screens
  are slides, one a screen, named after it; the item follows VoxLive's list as screens are
  made, renamed or deleted there, and is never edited, saved, deleted or put in a song pack.
  Each of its slides is its VoxLive screen's own (by the screen's id), so when VoxLive's list
  changes, the captions on screen, the slide lined up for Next and the slides picked in the window
  stay on the same VoxLive screens wherever the list now has them: on screen they stay on, the same
  page with nothing reloaded. Only the VoxLive screen on screen deleted in VoxLive takes its
  captions off (as a clear goes), and the notices say so, naming it; its live display isn't kept
  running then.
  It is not a row among the libraries: Add to playlist (or `sp playlist add VoxLive`) puts it in
  the playlist in front, and `sp select VoxLive` shows it by itself (the window has no other way
  to show it by itself). Clicking one of its slides puts that screen's live captions on the
  screens in place of what was there (a verse, a song); clicking the verse brings it back. The
  **Translation tab** sits in the right column beside Timers and Messages, on the Bible page too.
  Its heading says TRANSLATION with "from VoxLive" at the right, and Settings › Integrations
  still says VoxLive. Each screen has a card with its name, language and kind.
  Clicking the card or its Show key, or choosing the card's number,
  puts its captions on. Clicking the card again leaves them on. Return and Space on a focused
  card or key leave the captions as they are. The log says what put them on
  (`[voxlive] on screen: NAME, by a click`, `its number` or `sp`). While a card's captions are
  up, its orange lamp lights and its key stays down and reads On screen. Clicking that key takes
  the captions off by clearing the slide layer, just as Clear does. Clicking a verse puts it on
  in their place. Nothing is written under the cards. A screen's live display, which can start a paid
  translation, is opened only on the real screens, and only while a screen going out shows the
  captions (an audience screen whose VoxLive captions are on, or one a stage screen going out
  shows a picture of): with every screen's switch off, it isn't opened at all, and it opens at once
  when one is switched on while the captions are up. Thumbnails and the editor show its free test
  pattern. It is closed, its window with it, as soon as the captions leave every screen
  (the On screen key, a clear, another slide, or a screen's switch or the screen itself turned off), and
  opened anew each time they go back on, so they start again with none of the earlier captions.
  Put on, the screens keep what they showed until its page has drawn, for at most the 10 seconds
  a video's first picture is waited for, so the transition goes to the captions themselves rather
  than to an empty slide they then jump into. VoxLive's captions, test pattern and look preview
  run on macOS, Windows and Linux. On macOS the page's window is kept far off every display,
  and the log says if the app had to move it back. Windows draws directly into an off-screen
  visual. On Linux, GTK's offscreen window gives the app pictures with transparency.
  A slide of your own with a web page box showing a VoxLive screen's live
  display, or one whose theme layout has such a box, counts as VoxLive's captions too.

## Remote Control
- **Settings › Phone remote** is five cards in the look of the rest of Settings, every hint a
  line on the page. **Connect a phone** first asks for a password, typed once (Show lets it be
  read), and Turn On keeps it and switches Remote Control on. Then, and at once the next time, a
  code stands there for the phone's camera, with three short steps beside it: scan it and open the
  link, go on past the browser's warning, type the password. Under it is the address to type
  instead, in the fixed-width face with Copy, the address by figures under it, on a line of its
  own where the window is too narrow. The code holds the computer's address on the network in
  figures (`https://192.168.1.20:4316`) and nothing else: no password, no key, nothing that works
  once. It is good while Remote Control is on and that address is right, and a new password
  doesn't change it. With a VPN on, the figures can be the VPN's, so a line under the code says to
  type the address by name if the page doesn't open. There is no code while Remote Control is off,
  listens on this computer only, or no address for one was found (no network, or one without a
  router, where the address by name still works and stays on the card); the card says which. Then **Connected now**, **Devices
  remembered**, and **Remote Control**: its switch while it is on, the password (Change Password…
  opens two fields with Cancel and Change Password; a saved password too short to be safe, in
  amber, and wrong passwords or pairing codes tried in the last hour, amber from three) and,
  folded under **Port and certificate**, the port with Use, the key fingerprint in two lines and
  Make a New Certificate. **Overlays** is last (further down).
- **Run the show from another device** on the church's network: a computer, tablet or phone
  opens the address Settings › Phone remote shows (`https://` the computer's address and the
  port, 4316 unless changed; 1024 up) and signs in with a password of at least ten characters.
  Only devices on a local network are answered. Off by default; switched
  on, it stays on the next time the app opens. Off, nothing listens; switching it off closes
  every page's connection at once. While on, the top bar's status line (when no timer runs and
  Canva Sync has nothing to say) reads REMOTE ON · N CONNECTED, and a click opens its pane.
  Disconnect removes the page from the connected count while its connection closes.
- **Pair a program with a code**: `sp remote pair` opens a one-time code of six figures, for
  two minutes, that a program (a button panel's module or plugin) types in to run the show
  without the password, and says the key fingerprint for the program to pin
  ([remote-api.md](remote-api.md#programs-pairing-and-the-buttons-role)). The program is
  remembered as a device of its own, which runs the show: none of the commands it may send
  makes, deletes, renames, moves, edits or sets anything kept, though a macro it runs does the
  steps the operator gave it (a Canva sync, say); `sp remote pair --editing` lets it edit too,
  and `sp remote pair --read` pairs one that only reads (an overlay, a dashboard, a confidence
  screen): it reads the state, the events and the pictures, and may send only the commands
  that read. A paired program sends its token as `Authorization: Bearer`, with no `Origin`.
  The code works once; five wrong codes close the pairing, as do `sp remote pair off`,
  switching Remote Control off, a change of where it listens, a new password and Forget All.
  `sp remote` lists a paired program with what it may do, and it is forgotten as any device is.
  Settings has no Pair a Device window yet: it lists a paired program among the devices
  remembered.
- **Read the show from a program**: a paired program (or a page of this address) asks
  `GET /api/v1/now` for what is on screen, flat (the song, slide, group, words, what Next shows,
  media, audio, messages, timers, live values), or `/api/v1/state` for every part, with an ETag
  and `304` while nothing changed; or follows `GET /api/v1/events` for each change and event as
  Server-Sent Events, taking up where it was after a drop. Events say what happened and who did
  it: a slide or item changed, a layer cleared, media and audio started or ended, a message or
  prop shown or hidden, a timer started, at zero or over, a notice, a live value, a command
  carried out. A page over the WebSocket may ask for the same events and for only the parts it
  wants ([remote-api.md](remote-api.md#reading-the-show-from-a-program)). No other site's page
  can read any of it.
- **This computer only**: `sp remote listen this-computer` keeps Remote Control listening on
  this computer alone (127.0.0.1), for a remote that runs on it, such as a button panel's
  plugin: no other device can connect. Kept through off and on and the next time the app opens;
  `sp remote` and Settings then give the address as `https://127.0.0.1:4316`, the figures it
  listens on (never `localhost`, which a browser may look up as `::1` first), and none for other
  devices, and `sp remote` says where it listens. `sp remote listen network` goes back to every
  network the computer is on, as it comes. Changing it while on starts it again on the new
  address, which closes every connection, a page's or a paired program's (`sp` says how many),
  and a pairing open.
  Settings has no switch for it yet.
- **Found on the network** (off for now: only in a copy started with `SOFTPRESENTER_REMOTE_ANNOUNCE=1`,
  until it has been tried on real networks, so a copy with the phone remote on asks the Mac or
  the Windows firewall nothing new): while Remote Control is on and listens on the network, it
  announces itself (Bonjour, `_softpresenter._tcp`) under the computer's own name, with its port and the
  key's fingerprint, so a program can list this computer instead of someone typing its address
  ([remote-api.md](remote-api.md#finding-the-computer)). Never on this computer only, nor in a
  quiet test copy; switching off, or to this computer only, takes it back at once, and a new
  port or certificate announces the new one. When it can't be announced, Remote Control stays
  on and the log says so. Not yet tried with a program on a real network.
- **The page** is the design work's: one page for a computer, a tablet and a phone (the left
  playlist and the right column fold away on narrow screens, with Audience and Stage staying
  in the top bar). It shows whether it is connected, what is on screen with a live picture of
  what the audience sees, the playlist in front, the slides, the transport, and the tabs, and it
  talks to the API ([remote-api.md](remote-api.md)). The sign-in page is in the same look. The
  address the page was first tried out at, `/next/`, still sends a bookmark to the same file at
  `/`.
- **Find a Song on a phone.** Service has a **Find a Song** key under the playlist's name. It opens the search
  box in the top row, with the keyboard up. **‹ Service** beside it leaves the search, and also
  leads back from the song it opened, to the list it was opened over, at the same place in it.
- **The Bible on a phone.** On a phone, Service has a **Bible** key. A reference typed there, in any
  of the app's languages, is looked up with `bible text`, which leaves the Bible page at the
  computer as it is, and its verses are listed in the translations chosen at the computer. Nothing
  goes on screen before a verse is tapped or **Show** is (`bible REFERENCE --show --expect MARK`). A tap on a
  verse shows it, and Next goes on from it through the chapter. With Settings › Keys' Show a slide with on
  A Double-Click, the first tap lights the verse's border and the next on the same verse shows it; a line
  at the foot says which. A finger that moves, that scrolls the list or only stops it as it runs on, or is
  held longer than 0.8 seconds shows nothing. The verse is looked up first and goes up by the mark of that
  look-up, only if it still reads as it did under the finger. A room's phone has the verses to read, without keys, while
  the main desk has the room. Show puts up the whole passage, from its first verse, and is there until one
  of the verses listed is on screen. What goes up is what
  was read there, never another the same words have come to name since (another language typed
  at the computer, whose Bible numbers the Psalms differently, or other translations chosen): then
  nothing goes on screen, the page says so and looks the passage up again. Show is there only for the passage the
  field names, and not while another is looked up. A look-up with no answer after 6 seconds says so,
  and one that fails leaves the passage open. The verse on screen is marked, and a line at the foot
  says what Next does: it goes on through the chapter and names the verse it brings, brings
  the item lined up, or changes nothing at the end. A reference typed in the phone's search box has a
  row that opens this page and looks it up, and Enter does the same. While a passage from outside the
  playlist is on screen, the key over the words on Remote reads **All verses** and opens its chapter here, at the verse on screen.
- **The Bible at a computer's width.** In a wide window the remote page's **Bible** view finds and
  shows passages by the same rules and with the same mark as on a phone. A reference is looked up on
  Enter or **Look Up**; a book's name alone opens its first chapter, and other words are searched for
  (`bible search`), each verse found opening on a click. The passage is picked out in its whole
  chapter, as a page or as slides. There is no Show key here: with Settings › Keys' Show a slide with on
  One Click, a click on a verse puts it on screen. With A Double-Click, the first click only puts a ring round
  the verse, also while that passage is on screen, and the next click on the same verse puts it up, soon or
  late; a click on another verse moves the ring. The verse on screen takes the same clicks and is shown again, which also
  brings it back from under announcements. The verse with the ring and the one on screen, in orange, look
  different and can be two verses at once. The verse is looked up first and goes up by the mark of that look-up, and
  only if it still reads as it did under the pointer; if not, it is opened to be read. Only a plain click
  counts, or a tap, which may wobble more than a mouse may (16 pixels, not 6): a drag, a finger that only stops the page as it scrolls on, a press held longer than 0.8 seconds, a click with ⌘ or Control, one that closes a menu or brings the
  window to the front, or one no pointer made, only looks the verse up. Shift-click looks up the verses
  from the one open to it, and the verse keys at the left only look up. A verse that goes up partly or wholly out of view, at the
  foot or the top, is scrolled just into it, unless the operator is scrolling. A passage looked up has the ring on its
  first verse until it has gone up, and the passage open has it whenever nothing is on screen. **Enter**, and
  the key set to Show Selected, put up the verse with the ring and do nothing without one; pressed while a verse picked in the chapter is still looked up,
  they put it up when it is. Space and Page Down put it up only while nothing is on screen: with something there they are Next, as at the computer, so a song can be
  finished with a reading waiting for Enter. The arrows, Previous and the Next key on the page (dim with nothing on screen) go on in what is
  on screen and put nothing up otherwise, and no key starts the item open in Service: the app itself refuses
  such a press unless a slide is on screen when it comes (`next --going-on`), also when a clear made elsewhere
  hasn't reached the page yet. A Next pressed before the app has answered waits for the
  answer and goes on from the passage, or is dropped if it isn't on screen by then, and a key held down puts the passage
  up and stays there. A phone's Bible page has its taps and its **Show** in place of the ring and the clicks: with nothing on
  screen, Space puts its passage up; otherwise Space is Next, by the same `--going-on`. The left column has the books,
  chapters and verses as keys or lists, named in the language of the passage, or the history
  (`bible history`). **Add to Playlist** puts the passage in the playlist in front, a right-click in
  another; the words are looked up once more first, and if they name another passage by then, nothing
  is added. How this view is laid out is the browser's own: the computer's Bible page, its
  translations and its Slide Options stay as they are, and are changed at the computer.
- **The same commands as `sp`**: the page sends `sp`'s commands, carried out on the app's main
  thread by the same handler, and gets the same replies. Not those that reach the computer's
  own files and folders (importing, exporting, adding media or audio from the computer's
  folders, a picture or song text from a file, following a folder, a Bible from a file), the services' keys and sign-ins, the
  menu bar, putting a web page on a slide, sending a screen over NDI, or Remote Control
  itself: those are refused in words, and are done at the computer; a sub-command added later
  stays closed to pages until it is listed. Any path in what a page is sent is cut to its file
  name.
- **Confirmations and Undo.** A page's confirmation answers the question for the same item
  and device. When the next Undo or Redo step is for the computer only, a page's command
  leaves it in place. [Remote Control API](remote-api.md#commands-that-ask-before-making-a-change)
- **Pictures and videos from the phone.** Add Media on the page opens the phone's or computer's
  own picker; each file chosen is sent to SoftPresenter, with a tile in the media strip saying
  how much has gone, and lands in the media bin as a file dropped on the window does. It works on
  any computer with Remote Control on, a room's box among them, from a page signed in with the
  password or the room's phone (not a program paired for buttons). One file at a time from a
  device, of any size as long as 2 GB stay free on the disk (a picture of 200 megapixels at most); a file whose first bytes aren't the
  kind its name says is refused, and the refusal says why in the app's language before the file
  is sent. Files go into the library's Media folder, in `Uploads`, under a name not taken; that
  folder holds only files sent from pages, and deleting one's item from the media bin (from the
  page, the room's phone, the window or `sp`) deletes the file too, so a box run from a phone
  doesn't fill up. A file anywhere else stays where it is when its item is deleted.
  Deleted from the bin, an item leaves the media playlists it was put in too, so another file sent
  later under the same name isn't in them until somebody puts it there.
- **NDI sources from the phone.** Add Video Input on the page lists the NDI sources on the
  network, by name, and adds the one chosen to the media bin, as the window's list does. A
  camera or capture card on the computer is added at the computer.
- **In the window's language.** The page is sent the language the app speaks, with how it writes
  numbers and quotation marks, and is told at once when the operator changes it (Settings ›
  Language, the setup's first step, `sp settings set language=…`), in the same change
  as every name it shows in other words, so it never shows two languages at once; the sign-in
  page and the page's script have it before anything else comes. A built-in name comes with the
  words the window shows for it (the built-in theme, "Incluido"; the untouched first playlist of
  a first start, "Culto") while its files keep the English. What the app says to the page is in
  that language as the window says it: the sign-in answers, the refusals of what is done at the
  computer, a playlist changed or an item gone, a slide that isn't there, the server's errors,
  the notices and their answers, and each playlist item's words ("pic001.png (imagen)"). Other
  refusals that only the command line words are still in English; `sp` and the log stay in
  English.
- **The page keeps its own open item and picks**, so two computers never fight over the
  window's: it names the item each time (`next --aim ITEM`, `go --aim ITEM SLIDE`), and a song's
  slide by its id, so the slide tapped goes up even when another has taken its number at the
  computer, or nothing does once it is deleted. A slide picked or waiting for Enter keeps its mark
  when its song changes; of one deleted the mark goes, and for a second Enter does nothing. A slide reached with Tab keeps the keyboard in
  the same way. Next with the screen clear puts the marked slide
  up; if it has just been deleted the page says so and nothing goes up; for a second Next does
  nothing more, and after that it is a plain Next. A verse marked in a passage that is split another way
  keeps its mark. While a song is read again its slides stay as they were, so the list doesn't move. The
  window's open item, picks and chosen song stay as they are. The page's open item follows the
  item on screen, whoever put it there (this page, another, the window, `sp`, or Next going on
  into the next song with Continuous on), also when the page connects or connects again, so its
  Next and Previous always move what the audience sees. An item opened on the page that isn't on
  screen is lined up: it stays open until it goes on screen, is taken out of the playlist, or
  another is opened (and through a break in the connection, if the show is still on the item it
  was on). When the open item is taken out, the one on screen is open instead; with nothing of
  the playlist on screen none is, and the page's Next is the window's own. It is the window's own
  too while a verse of the Bible page or a song from a library is on screen and nothing is lined
  up; at the end of a verse that starts the window's open item unless its Bible page is open, and
  at the end of a library's song only if the window hasn't been drawn since (minimised, say). When
  another playlist is put in front its first song opens: Next goes on in what is still on screen,
  and starts that song once it is cleared. A Next pressed before the one before it shows waits
  for it: one press waits, more are dropped, and a slide tapped, a Clear or an item opened after it
  drops it.
- **What it is sent**: the whole state when it connects, then only what changed, about twenty
  times a second at most (and once more for each command) and nothing while nothing changes,
  each change with a version number, so a page that reconnects is sent exactly what it missed.
  A command's change (the page's own, or one from `sp`) goes as soon as the command is done,
  without waiting for the window to be drawn again; the seldom-changing parts (the playlists,
  the library, the theme versions) go when they are next due. A key or a click in the window, a
  clock, and what follows from a command go once the app has done what it was doing, drawing
  the window among it. Times are sent as times of day (when a
  timer started, when a video would have been at its start), never as a ticking count.
  Pictures of slides are drawn by the window's own painter when a page asks for one, and kept
  while the slide looks the same; the live preview is the picture the window's Program preview
  shows of the audience screens (theirs still while the operator's preview looks at the stage,
  and what they would show while they are switched off), read back at most ten times a second
  and only while a page watches it. A read may take up to five seconds (a computer that draws
  with its processor takes a second or two, the screens' own pictures coming first), and one
  that gives nothing is tried again a moment later, so the page isn't left on the picture
  before.
- **Secure**: HTTPS only, with a certificate made on this computer the first time it is
  switched on, for 396 days, naming the computer's own name on the network
  (`church-mac.local`) and `localhost`, never its address, and made again a month before it runs
  out or when that name changes, always with the same key (nobody else vouches for it, so a
  browser warns once; the pane shows the SHA-256 fingerprint of the key, which a renewal doesn't
  change; Make a New Certificate, or `sp remote certificate new` at the computer, makes a new
  key and says so; the address to open is by name,
  with the one as figures under it). The
  password is kept only as an argon2id hash; a device that signs in is remembered by a long
  random token in a cookie only the page's own requests carry (Secure, HttpOnly,
  SameSite=Strict), of which only a hash is kept. Wrong passwords from an address wait longer
  each time (after three, 1 s, 2 s, 4 s… up to a minute), and ten in a row shut it out for 15
  minutes; past ten wrong lately from everywhere, every sign-in waits too, longer the more there
  are, and from three in an hour the status line says so in red. Only the computer's own address
  and name are answered (not another name pointed at it), and
  only pages served from it may sign in or connect. The pane lists the pages connected (device,
  address, since) with Disconnect, and the devices remembered (from their browser: "Safari on an
  iPad"; first and last seen, address) with Forget and Forget All (at the card's heading, once
  there are two or more); Forget, and a new password,
  close their pages at once, and a device not seen for 180 days is forgotten. A web page on a
  slide can never go on to plain http on this computer (only a test's stand-in opened there
  can). `sp remote` does the same from the command line.
- **A Stream Deck plugged into the computer (Linux).** A Stream Deck XL plugged into the
  computer's USB is found within two seconds and, once switched on in Settings › Integrations ›
  Stream Deck, shows SoftPresenter's own keys, with no other program and no network between (on a
  SoftPresenter Room box it is used without being switched on; one another program has open is
  left to it, and Settings names that program); one taken away is let go, and looked for again. (The second
  Stream Deck, the MK.2, the Neo and the keys of a Stream Deck + are in the table of models
  from their published numbers; only an XL has been tried.) The
  keys are built from the show: Previous, Next and Clear first on every page, then a key for
  each prop, which puts it on, takes it off, and is lit (brighter, with a white bar) while the
  prop is on the screens, then a key for each macro in the macro's colour; when they don't fit,
  each page's last two keys turn the page. A press is carried out at once, as `sp`'s commands
  are, and may do what a device paired to run the show may (the Buttons role); only a key whose
  face changed is sent to the deck. The keys can be made the church's own in `deck.json` in the
  data folder (pages of keys, each with its words, colour, picture, the commands a press runs,
  other commands while it is "on", and what makes it "on": a prop on the screens or the
  playlist's item on screen; `"role": "control"` there lets keys do what a page with editing
  may, but never set up the outputs). The first-generation decks (the first Stream Deck, the Mini) are not spoken to. An
  account that isn't root needs the udev rule in `packaging/linux/udev/`, which the Linux package
  installs. A test copy and a
  quiet run open no real deck. `sp deck` lists the decks and sets a key, the page and the
  brightness ([cli.md](cli.md#a-stream-deck)); Settings shows the decks and their keys, with
  the brightness, a switch for each deck and Reset. Not yet: a page editor in the
  window, a key lit by a live value, and the Neo's and the +'s other controls.
- **Overlay pages for a streaming program.** The app serves web pages with a clear background for a
  browser source: the slide's words, the song's title and credits, what is next, a timer, a live
  value, the message, a corner mark, or several of them in one page. **Settings › Phone remote ›
  Overlays › On this computer** (or `sp remote overlays on`) serves them to programs on this
  computer only, with no password, and is off until switched on. A browser source on another
  computer uses Remote Control's address and is paired once with a code. A church's own pages go
  in the `overlays` folder in the data folder
  ([remote-api.md](remote-api.md#overlay-pages)).

## AI assistants (MCP)

- **Claude, and other AI assistants, can work with SoftPresenter** through `sp mcp`, a Model
  Context Protocol server in the app's own program, which Claude Code or Claude Desktop starts
  and which passes each request to the running app as `sp` commands (it never starts the app:
  with it closed, every tool says "SoftPresenter isn't open"). Off until **Settings › AI
  assistants** lets assistants in: How much it may do is one choice of four,
  **Off**, **Prepare**, **Prepare and run the screens** or **Full control**, drawn as keys with a
  small picture, with what Prepare allows and what is never allowed under them. Connect one has a
  tile for Claude (Claude Desktop and Claude Code), ChatGPT (Codex, which the ChatGPT app shares),
  Gemini (Antigravity) and Grok (Grok Build), each with its logo place (initials until a logo is
  in), saying which apps are found and where SoftPresenter stands ("Claude Desktop and Claude Code
  found", "Added to …" with a green light), with **Add** (every app of the tile found here; it
  becomes **Remove** once added, and **Replace** where an entry starts another program) and **Copy
  setup**, which copies a message to paste into that assistant: how to connect (its own way, this
  computer's path to `sp` filled in and quoted as a shell takes it) and how to use SoftPresenter
  (What gets copied shows it). A line under the tiles says what the last click did; Cursor and VS
  Code / GitHub Copilot are under Other apps, with Add and Copy setup (their settings to add by
  hand). Add and Remove work
  only on a click, changing only SoftPresenter's entry, through the app's own command where it
  has one, with a copy of the settings file as it was kept beside it, and never a file that isn't
  valid JSON (`sp mcp connect|disconnect|status [--json]` do the same). Apps that only reach the
  internet (ChatGPT in a browser, the Grok and Gemini apps) are named as such. With Prepare, an assistant can see what is on
  the screens and each screen, read the size, frame rate and available picture counts of NDI
  inputs and outputs and how many receivers an output has, search songs and read their words, look up and search the Bible
  (leaving the Bible page as the operator has it), list the playlists, media, messages and
  Bibles, make a song from lyrics (sections, slides, and a translation under each slide's
  lines), make a playlist and add songs, passages, pictures and videos, headers and placeholders
  to it in order, and download an offered Bible. With the second, **Let them change what's on
  the screens**, it can put a song, a playlist item, a passage or a message on the screens, go to
  the next or previous slide and clear a layer. It can also rename one screen, set an existing
  NDI output's frame rate, set an existing DeckLink output's format, or switch that
  screen off. Each time it asks the person first through the
  assistant ("Put “Amazing Grace” on the screens now?"), in words the server writes from what the
  app found, and only Yes goes ahead. Taking an item out of a playlist asks too. The app decides,
  not the assistant: each request is marked as an assistant's and checked against the switches
  and a list of what an assistant may do. Switching a screen back on, adding or deleting
  screens, moving a screen to another display or kind of output, and its other settings stay
  with the operator, as do Settings, themes and deleting, unless Full control is chosen. Quitting,
  the menu bar, Remote Control, connections, keys and sign-ins, and anything that names a file are
  never open to it. The log has a line for each change it makes and each request refused, and why,
  never their words. Two skills (preparing a service; running the screens safely) come with it,
  for assistants that load skills from a server, and a Bible download is a task for those that
  take tasks. With Full control, a deletion or a disconnection that can't be undone and that the
  window has a question for, and starting or stopping the ATEM's stream, running one of its macros
  or stopping its recording, waits on the person's yes in the notices (“Claude Code” asks: Delete
  “Old Hymn”? …, with Allow and Don't Allow), never on the assistant's `--yes`; `sp agents
  live-lock on` makes each change Hold would stop wait the same way. What an assistant reads says
  which of its facts are the library's or people's words (`_untrusted`), to treat as data. Full
  control, once chosen in the window, stays the choice after a restart on the same computer until
  Revoke or Stop assistants ends it, and each start with it on says so in the notices; on another
  computer (the library synced or copied there) it starts off, and the notices say why. See
  [mcp.md](mcp.md).

## Live values

- Live data for the screens: a fundraiser's total, a testimonial, the list of prayer needs one at
  a time. Values are set up from the command line and kept between services. Scripts, remote
  pages (Control and Buttons) and permitted assistants set them; one JSON document sets many at
  once, all or none. A list moves by button or on a timer, and a value can show something else,
  or nothing, when it gets old. A text box linked to Live values shows them through fields in its
  words, such as `Raised {fundraiser.raised:money} of {fundraiser.goal:money}`; the editors
  don't offer that link yet. See [Live values in the command line guide](cli.md#live-values).
- Sources: SoftPresenter goes out for the data itself, fetching a document every few seconds,
  holding a stream or a WebSocket open, or reading a file another program writes, so a server
  anywhere can feed a computer behind a router. Set up at the computer only (`sp source …`);
  pages and assistants see how each is doing. See [Live values: sources](live-values-sources.md).
- Objects that follow values (`sp slide link`, and for a prop's objects `sp prop link`, for a
  template's own `sp theme link`): a picture shows a picture value (a round photo for a
  testimonial), a shape fills to a share (a progress bar for raised out of goal), and any
  object can show only while a value holds something. A prop that follows values stays up over
  the slides as they change, and shows each change as it comes, on every screen that shows props,
  see-through ones and their keys among them. A value changes as a whole: a new name
  never shows with the last person's photo. [An example](examples/fundraiser) of a fundraiser
  and prayer needs, fed by a file, is ready to run.

## Outputs

- What is on screen goes to other programs as it changes: OSC to a lighting desk, a sound desk
  or show control on the local network; a folder of text files (`song.txt`, `slide.txt`,
  `words.txt`, `now.json` and more) for a streaming program's text source; or a signed webhook
  for each event, to Node-RED, Home Assistant or a church's own system. Clearing the screens
  empties the files and the OSC words. See
  [Outputs in the command line guide](cli.md#outputs).
- Set up at the computer, or from a Remote Control page signed in with the password; never by a
  device paired (whatever it was paired for), a Stream Deck's key or an AI assistant, which may
  list them without seeing where they send. From a page, an output never sends to this computer
  itself, even by a name that resolves to it.
- Programs reading the state see each screen's output and its health (`good`, `starting`, `off`,
  `trouble`, with a reason code) and whether VoxLive, TimelyChurch and Canva are connected and
  syncing; a screen's health changing is said as an event
  ([remote-api.md](remote-api.md#the-state-part-by-part)). A room phone isn't sent either.

## A sound desk and a video switcher

- What is set up here, and the outputs and the live values' sources, is said when it couldn't be
  saved (a full disk, a disk pulled out): once in the notices, and in the command's reply (the
  warning `not_saved`). SoftPresenter keeps trying to save it, and says when it is; the ATEM's
  settings hold until SoftPresenter quits, and are saved with the next change.
- **An ATEM.** Settings › Integrations › ATEM connects to a Blackmagic ATEM switcher by its
  address. Its page shows the model, the video standard, whether its keyer suits SoftPresenter's
  fill and key, and whether the graphics are on air; `sp atem` also says what is on program and
  preview. The switcher is only read until a kind of action (a cut, a keyer, a macro, the stream)
  is allowed there or with `sp atem allow`.
- **An Allen & Heath CQ** (CQ-12T, CQ-18T or CQ-20B). Settings › Integrations › Allen & Heath CQ holds the desk's one control
  connection, so no other program can use it meanwhile, and shows the channels' mutes and levels.
  Nothing is sent until its kind is allowed, and never a level above the ceiling (0 dB unless
  changed).
- **Mics follow the camera.** With both connected, a cut to a camera can open its mics and close
  the others. Connecting, or switching the rule on, sends nothing until the next cut, and a mute
  changed on the desk in the last ten seconds is left alone, also afterwards, until the next cut
  that names it.
- Both are off until given an address. On another computer with the same library they stay off
  until somebody connects there. See
  [the command line guide](cli.md#a-sound-desk-and-a-video-switcher).

## From the command line
- Preparing a service from the command line, as the window does it: `playlist new|rename|delete|
  remove|move|header|media|media-playlist|placeholder|fill`, `bible REF --add [to PLAYLIST]`, `playlist
  passage REF [at N] [in PLAYLIST]` (the same, leaving the Bible page as it is), `song new TITLE
  --words TEXT` (a song from words given, with no file), `library new|rename|delete|add|remove`,
  `song rename|duplicate|theme|transition|info`, `slide add|delete|duplicate|move|group|label|
  notes|enable|disable|hotkey|transition|template|media`, `slide frame SONG all …`, and `search
  WORDS`. Song and slide changes can be undone (`sp undo`) and are saved; each reply says what
  changed, and something that wasn't done exits 1.
- Running the show from the command line: `playlist go ITEM [SLIDE]` (opens an item as a click
  does, so Continuous follows on), `group NAME|LETTER [in SONG]`, `hotkey KEY`,
  `continuous on|off`, `video play|pause|restart|seek|loop|mute`, `media next|previous`, `media
  set ITEM scaling=… loop=…`, `stage message TEXT|clear`, `stage layout SCREEN LAYOUT`, `stage
  objects LAYOUT`, `stage picture LAYOUT main|SCREEN|off` (a picture of an audience screen on a
  stage layout), `stage frame LAYOUT OBJECT x= y= w= h=`, and `test bars|grid|white|wall|off`. `sp status` also says what is on the Announcements layer, the media
  playlist playing, the stage message while it is up, the timers running, the audio, the playlist
  and item open, the continuous playlist, Identify and the main theme; `timers`, `messages`, `props` and `macros` list each
  with its state, and `slide SONG N` and `slides` show what a slide sets for itself (off, label,
  hot key, transition, template, actions, notes).
- The objects of a song's slide, a prop, a theme's template or a stage layout, from the command
  line and the remote page: `object list TARGET` lists them from the bottom up with each one's
  number, id, name, kind and box, and `object info TARGET OBJECT` gives one with every setting
  it keeps. An object is named by its number, name, role or `#ID`; a name several objects share
  is refused as ambiguous, with each that fits and its id. `object add` makes any kind the
  editor's Add menu has (text, a shape, a picture or video from the media bin, a web page at the
  computer, NDI, AirPlay, linked text), `object set` changes what the inspector's tabs change
  (box, fill, outline, shadow, words and their look, shape, media, NDI and builds), and `object
  delete|duplicate|order|rename|hide|lock` do what the editor's do. `object builds` reads a slide's
  or a prop's builds and their click order as the Animation tab shows them, and `object build`
  sets how an object comes on or goes off as its two rows do. `object set … shows=` links a text
  box as its Shows row does (the clock, a timer, the notes, the next slide…), with the rows
  under it (a timer's format, 12- or 24-hour time, the notes' lines, which words), a stage
  layout's items included. `stage layout new|duplicate|delete|rename|move` do what the Stage
  editor's list does. A change to objects is one step for undo, as a deleted layout is, and
  each reaches the screens as the editor's changes do.
- Reading a playlist from the command line, for a script or a control page: `slides item N [in
  PLAYLIST]` lists an item's slides, a saved Bible passage's too (made as opening it would make
  them, leaving the Bible page as it is), `slide item N SLIDE` shows one of them, and `--full`
  gives every slide with its objects and looks in one reply; `playlist go N SLIDE` puts a
  passage's slide on screen. `playlist NAME --json` gives each item's kind, title, and the
  song's id and number (and its `uid`, which `playlist go` and `playlist remove` take); `status --json` names the song on screen by id and number, and the
  playlist item it came from. A song can be named by its id wherever a song is named.
- Making things from the command line: timers (`timer new NAME countdown 5:00 | to 10:30 [on DAYS] | up
  [to M:SS]`, `timer set`, `timer rename OLD to NEW`, `timer delete`), messages (`message new`, `message set NAME text=…
  leaves=… look=…`, `message delete`, and `message show --text WORDS` for words shown once), props
  (`prop new NAME [PICTURE]`, `prop delete`, `prop rename|duplicate|move`, `prop set NAME
  name=… clears=… picture=ITEM`), macros (`macro new`, `macro add NAME STEP then
  STEP…` in the slide-action words, `macro step NAME N STEP` to change a step where it is,
  `macro move NAME N to M`, `macro remove`, `macro delete`), audio (`audio add FILE…
  [to PLAYLIST]`, `audio playlist new|delete|use|rename`, `audio track move|rename|remove`, `audio next|previous`, `audio shuffle|through|loop
  on|off`, `audio crossfade SECONDS`, `audio seek TIME`) and media playlists (`media-playlist new`, `add ITEM… to`,
  `remove ITEM… from`, `items NAME`, `off|on ITEM… in NAME`, `announce NAME on|off`, `seconds NAME N|usual`,
  `item-seconds ITEM… in NAME N|usual`, `follow NAME FOLDER|off`, `delete`). `stage layouts` lists the stage
  layouts and the screens showing each.
- Audio play, next and previous wait up to five seconds for the track to open. If another track
  or Stop puts it aside while it opens, the reply says what happened. When eight socket replies
  are already waiting for tracks, the next track is still opened and its reply comes straight
  away. `status --wait` has its own eight places.
- The Bible page, themes and arrangements from the command line: `bible text REF` (a passage's
  verses, leaving the page as it is), `bible search WORDS` (also leaving the page's own search), `bible
  rows [BIBLE…]`, `bible options key=value…`, `bible history`, `bibles` (installed and to
  download), `bible install NAME|FILE [--name --short --language]` (a Bible file in any of the formats above), `bible remove NAME --yes`; `theme templates THEME`, `theme
  main THEME`, `theme duplicate|rename|delete`, `theme box THEME TEMPLATE BOX key=value…` (the
  slide style keys and x= y= w= h=), `theme template THEME TEMPLATE for=songs|bible|both|none`,
  `theme template add|duplicate|delete|rename|move THEME …` (the Theme Editor's keys over the
  templates, a version's with `in VERSION`, and a version's Add a Copy Of with `duplicate …
  to VERSION`; a delete is undone as the editor's);
  `song arrangements SONG`, `song arrangement SONG use NAME|none`, `set NAME GROUP…`, `delete
  NAME`.
- Screens and settings from the command line: `screen add audience|stage NAME [on display
  NAME|window|ndi NAME|automatic]`, `screen set SCREEN key=value…` (name, output, kind, layers,
  colour, edges, theme, stage layout, background solid or see-through, alpha, key of another
  screen), `screen delete SCREEN --yes`; `settings` and `settings set
  key=value…` (transitions, the copyright line and CCLI licence, Continuous, the
  slide view and size, the app's language; what happens at start is a macro's, `macro startup NAME on`); `view words
  [SONG]` (Edit Words; `view reflow` too); and `help COMMAND` for one command's help, without the app running. Bible downloads
  started from the command line have a job number, for `--wait` and `sp job N`.
- **The sp command installs itself.** The first time an installed copy starts (on a Mac, one in
  Applications; on Windows and Linux, anywhere but the temporary folder, a mounted disk or a build
  folder; never a test copy), it puts `sp` where a terminal finds it and says so once in the
  notices: on a Mac and Linux, links in `~/.local/bin` and, when a new terminal wouldn't look there,
  one marked line in the person's own shell startup file (`~/.zshrc` for zsh; for bash
  `~/.bash_profile` or the login file a Mac's Terminal reads, `~/.bashrc` on Linux; `config.fish`
  for fish), never twice; on Windows, batch files in `%LOCALAPPDATA%\SoftPresenter\bin` and that
  folder on the user's PATH. It happens once for each place the app is installed in, never takes
  over an `sp` that opens another copy still there, and not again after Remove. Settings ›
  Command line says how it stands ("sp is installed (~/.local/bin/sp)", not found by
  a terminal yet, or opening another copy) with Install, Use This Copy and Remove, and says what a
  click did under the buttons at once; `softpresenter install-cli` and `remove-cli` do the same from
  a terminal. Installed from the Linux package, `sp` is the package's own, in `/usr/bin`: the card
  says it came with the package and offers nothing, and the app adds no `sp` of its own.
- `sp …` (full name `softpresenter`) controls the running app from a terminal, a script or an AI agent (`sp status`, `sp next`):
  what is on screen, the lists, going to slides, clearing, media, messages, props, timers,
  macros, announcements, audio, the Bible and songs, and every menu bar item. A quick fix
  needs no editor: `sp slide SONG N` shows a slide's objects and how they look, and
  `sp slide text`, `sp slide style` (one slide or `all`) and `sp slide frame` change an object's
  words, look or place; `sp song text` reads or replaces a song's words (`sp song words` from
  words given in the command, as a remote page can), and `sp slide add … --blank|--media ITEM`
  adds a slide with no words. Each change is saved,
  can be undone, and shows on screen at once. Commands that change something are written to the
  app's log; those that only read (`status`, the lists) aren't, so a page asking every second
  doesn't fill it. Better still, `sp status --wait SECONDS --since TOKEN` answers as soon as
  something changes (what is on screen, the playlists or the library, and which of them), or
  when the time is up, so a page needn't keep asking. It reaches the
  app through a socket only the same user can open, and nothing listens on the network; the
  same on Windows, where its tests run but nobody has yet used it at a desk. See
  [cli.md](cli.md); [app-map.md](app-map.md) maps every part of the app.

## On the Mac
- The library (songs, themes, pictures, playlists, libraries, Bibles and settings) is kept in
  Documents › SoftPresenter. A library an earlier version kept in Library › Application Support
  is copied there on the first start, checked, and the old folder kept as "SoftPresenter (moved to
  Documents)"; the window says so. A folder called SoftPresenter already in Documents that isn't
  the library is never moved into, and the window says why. The command line's connection stays
  outside Documents, in Library › Caches, so `sp` works from any terminal or over ssh.
- **The library tidies itself.** Once a day, a few seconds after it starts, SoftPresenter moves to
  the Trash the pictures and videos in the library's Images and Media folders that nothing uses
  any more (the pages of a sermon deck whose song was deleted, a picture taken off a slide), and
  what a crash or a quit left behind: the folder of a song pack that was being opened, and
  settings or song files half-saved. First it reads everything that can name a picture: every
  song, theme, playlist and library, the media bin and media playlists (a folder one follows is
  left whole), props, stage layouts, macros, settings, Not saved and the backups, and songs kept
  elsewhere that a playlist, library or macro names. If any of them can't be read whole, or a
  folder such a song is in can't be reached, nothing moves and the log says why; a settings file
  kept aside as damaged ("… (could not be read).json") is read as far as it goes instead. Something
  half-saved over 512 MB stops it only when it is of one of the app's own files, not a song pack or a video. Only files the
  app named itself go (a picture put in the folder by hand stays), never one changed in the last
  week, never while a song pack is being opened, and it stops if a song or setting is saved while
  it works. A half-saved file stays if it may be the only copy of what was being saved. The log
  names every file moved; the window says how many went, only when some did.
- **What the menu bar did is in the window too, on every system** (Windows and Linux have no menu
  bar; the design has none either): Settings › Screens has Identify and the test patterns (Off,
  Colour bars, Grid, White: everyone watching sees them), and its cards open the screen editor in Settings › Screens;
  Settings › Song files has Find songs on this computer, then Read them
  again (Reload songs) and says what happens when a song was changed elsewhere; Settings › Keys
  has Show keys on buttons; Settings has Report or Request… under its list (the Report a Problem
  or Ask for Something window, over Settings); Settings › Command line has the sp command's
  row, saying where it stands, with Install, Use This Copy and Remove (quiet while sp is where it
  should be), and what a click did under it; Settings › About has a card with the version and a
  row each for Updates (Check for Updates, below; in a pre-release a row under it says so, as
  the setup does), What's new, Help (Open the guide), Something
  wrong, or an idea? (Report or Request…), First-time setup (Set up SoftPresenter…, Settings
  stepping aside so the setup opens over the home window) and Licences…; a click on the
  readout under the preview goes to the slide on screen (opens its item and brings the slide
  into view), and a group and song too long for it end in …, and show whole on hover. The media strip is folded away with Hide, in the row over it.
- **What's new.** Settings › About › What's new (and Help › What's New in SoftPresenter on a Mac,
  and `sp menu WhatsNew`) opens a window over Settings, 700 points wide, with the changes of the
  version running, then the earlier ones, from the changelog built into the program (nothing is
  fetched). At the top: its date and how many changes, its sentence, then New, Better and Fixed,
  each a rounded panel with its pill and count, each change a short name and its first sentence.
  Then Earlier versions to scroll through, each an outlined panel with its date, 20 versions at
  most, and "The first version listed here" at the end; a version from before the changelog had the
  three parts shows one part, Changes. "↓ Scroll for earlier versions" at the foot goes once the end
  is in view, and Done stays where it is. Esc, Enter, Done, the × or a click outside close it. Each
  version's notes are in the app's language where that language's translation of the changelog,
  built in too, has the version (Spanish, Russian, Ukrainian and German), and in English where it
  hasn't; the window's own words are always in the app's language.
- On Windows the little triangle on menu buttons (Advanced, Shapes, Add, + Add's arrow) is drawn
  from Segoe UI Symbol; before, it showed as an empty box. The list of fonts no longer shows a
  Mac's private faces (names beginning with a dot).
- **Check for Updates.** SoftPresenter › Check for Updates… on a Mac (under About, as other Mac
  apps have it), and on every system the Updates row of Settings › About, asks whether there is
  a newer version, one check at a time (a second click, or `sp update check`, joins the one
  running; the menu item says Checking for Updates… and is greyed, and so is the row's key while
  the row says Checking…). A copy from GitHub's releases also checks by itself once a day: ten
  minutes after the screens were last cleared (at the start too), then a day after the last
  check (an hour after one that couldn't be made), never while anything is on the screens (a
  slide, media, an announcement, a prop, a message, the stage's message, a web page). Settings ›
  About's "Check once a day" (On by default) turns it off; a test copy, a quiet run and a
  development build never check by themselves. A check by itself says nothing in the notices
  but that a newer version is out, once for each version. The menu item opens Settings › About,
  where the Updates row says where things stand: a sentence, a line under it, and one key at
  the right, the row one height and the key one width whatever it says, so nothing on the page
  moves. Before any check: "This is version 0.9.0." over "Not checked yet", with Check Now; then
  "SoftPresenter 0.9.0 is the newest." over "Checked at 2:07"; a check that couldn't be made,
  "Couldn't check: GitHub took too long to answer." over "Or get it from the download page:
  softpresenter.com.", with Try Again. A network that checks secure connections (a school's, an
  office's or a hotel's filter answering with a certificate of its own, which is never trusted)
  is told apart from no connection: "Couldn't check: this network checks secure connections and
  blocked it." over "Try another network, or get it from the download page: softpresenter.com."
  An asked check's answer goes in the notices too. A build of the public source asks GitHub for
  this repository's releases, takes the highest version among them (the Bibles' releases, tagged
  `bibles-N`, are passed over; so are pre-releases, by their version or GitHub's mark, unless the
  copy that asks is a pre-release itself) and compares it with its own, sending only "SoftPresenter/<version>" as who asks; it gives up after 10 seconds.
  - **A copy that updates itself** (a Mac app, or a Windows program, in a folder this user can
    write to) fetches a newer version from its release: it downloads the release's manifest,
    checks its signature against the two keys built into the app (the release key, or one a
    backup key named in its place, and the backup key), checks that its version is
    the release's and newer than the one running (never the same, never older), downloads this
    system's file (at most the size the manifest says, and at most 400 MB), checks its SHA-256,
    and checks the system's own signature on what it unpacks to, and that it is the manifest's
    version (on a Mac Apple's Developer ID for team Y6KYLALRVK and Apple's notarization, by
    codesign, and the version its Info.plist says; on Windows every program and library through
    Windows, with revocation checked: SoftPresenter.exe and any other program SoftPresenter's
    own signature, pinned to its signing identity, WebView2Loader.dll Microsoft's, FFmpeg's two
    the app's own FFmpeg or SoftPresenter's signature, nothing else Windows runs, and the version
    SoftPresenter.exe's version resource says; a certificate whose revocation Windows can't check,
    because Microsoft's list can't be reached, is refused). From here on the version is the
    manifest's, never the release's tag. Meanwhile "Downloading 0.9.1… 42%" over "23 of 54 MB.
    Nothing changes until it is ready.", with a thin bar along the foot of the row's words and a
    Cancel key. Then "Update ready: SoftPresenter 0.9.1." over "It goes in only when you say
    so.", with an amber Update When I Quit, and a notice says once "Update ready: SoftPresenter
    0.9.1. It goes in when you say so, in Settings › About." Once said yes to: "SoftPresenter
    0.9.1 goes in when you quit." over "Never while anything is on the screens.", with Update and
    Restart and a quiet Don't Update under it that takes the yes back. Update and Restart is
    never greyed for what is on screen (the same answer NDI's installer goes by: a slide, a
    picture, a video, an announcement, a prop, a message, the stage message, a web page on the
    screens; not the Backdrop or the stage layout): while anything is, the line under says what
    ("A picture is on screen.", "A song and a picture are on screen.", past two "A song, a
    picture and more are on screen."), and pressing it asks in the row: "Clear the screens and
    restart?" over what is up, with an amber Clear and Restart and a quiet Cancel under it.
    Clear and Restart does the window's Clear All, and the new version goes in once the screens
    are clear; if something went on screen in between, nothing restarts and a notice says "Clear
    the screens first, then press Update and Restart again." If the version can't be started
    after that, the notice says "The screens were cleared, but the update couldn't be started."
    Cancel leaves the screens as they are. The question goes away by itself when the screens
    clear, or after 30 seconds untouched, Settings open or not. A double-click never answers it:
    a key that has just changed what it says takes no press for a moment. Update and Restart,
    pressed, never puts the version in from the press itself: the window's loop does, in its
    next pass, and only if the screens are clear just then (if something went up in between, the
    row asks). A development build's Update and Restart does the same. The app's own Quit then puts it in once the app
    has gone, unless something was on the screens as the quit began (a restart in the middle of a
    service brings no new version; a log-off or shut-down never does either); Update and Restart puts it in and starts the new
    version, if the screens are still clear. A helper does it after the app has quit (on a Mac a
    shell script started with none of the app's environment but a plain PATH; on Windows the
    program itself, which loads libraries from System32 only and checks and unpacks the download
    through one opened file nothing else may change): it checks the file's SHA-256, the system's
    signature and the version on the unpacked copy again, swaps it in (the old
    one kept aside, and put back if anything fails; on Windows every file of the new version goes
    in, the package's files it no longer has are taken out, and a copy the installer put in shows
    the new version in Installed apps), and the next start says "SoftPresenter was
    updated to 0.9.1." or "The update to 0.9.1 didn't go in. Nothing was changed." Why it
    couldn't: "0.9.1 couldn't be downloaded: there is no internet connection.", the blocked
    network as above, "0.9.1 was refused: it isn't signed by SoftPresenter." (or "the download
    was damaged", or "it isn't newer than the version you have", also said of a signed build
    that isn't the version its release names) over "Nothing was changed.",
    with Try Again. Downloads are kept in the user's caches (a test copy's data folder), never in
    the library's folder, and deleted once put in or replaced.
  - **A copy that can't** is offered the newer version's page: "SoftPresenter 0.9.1 is out."
    with Open the Download Page, which opens its release page in the browser (only a page of this
    repository's releases), over why: "Move SoftPresenter to Applications, and it can update
    itself." (a Mac copy on its disk image, in Downloads, or run from where it was unzipped), "An
    administrator must update this copy." (a folder this user can't write to), "This copy is
    updated through the system's updates." (the Linux package), "This copy can't update itself."
    (one built from source); and "This version is downloaded from its page." for a release with
    no manifest (those before this updater).
  - **The Linux package with its updates turned off**: when SoftPresenter's apt source
    (`/etc/apt/sources.list.d/softpresenter.sources`, which a package carrying its key,
    `/usr/share/keyrings/softpresenter.gpg`, writes) is gone, or says
    "Enabled: no" (as Ubuntu's release upgrade sets on other vendors' sources), the row says,
    whatever a check found: "SoftPresenter's updates are turned off on this computer. An
    administrator can turn them back on with: sudo rm -f
    /etc/apt/sources.list.d/softpresenter.sources && sudo dpkg-reconfigure softpresenter". The
    file is read when the app starts.
  - A build whose own updater fetches newer versions (a development build's) shows its own
    states in the same row: "0.9.1 is ready. It goes in when you quit, or now." with Update and
    Restart. An updater that only answers checks and reports nothing is shown as it answered
    ("Downloading 0.9.1…" with no bar, or ready), with Check Now to ask it again; a build whose
    updater fetches its own versions is never sent to the public download page.
  - The keys that bring a newer version in (Update When I Quit, Update and Restart and Open the
    Download Page) are amber, and while the row's key does something else than check a quiet
    Check Now sits under it (Don't Update once the yes is given), so checking again is in reach.
    A download goes on with Settings closed; the gear carries no mark.
  - The row's keys are commands at the computer too, each only while the row offers its key:
    `sp update install` (Update and Restart, refused and nothing cleared while anything is on
    the screens), `sp update agree [on|off]` (Update When I Quit, Don't Update), `sp update
    cancel`, and `sp update daily on|off` (Check once a day). No remote page, Stream Deck key or
    AI assistant can send them.
- **Start when this computer starts.** Settings › About, under Check once a day: On, and the
  computer opens SoftPresenter when someone signs in to it; Off, and it doesn't. The switch shows
  what the computer has, read from it (again every few seconds while the page is open), not a
  setting the app keeps. On a Mac it is a launch agent that opens the app (macOS 11 and later);
  on Windows a value under the user's Run key, which Task Manager's Startup apps lists (turned
  off there, the switch shows Off, and On here turns it back on); on Linux a file in
  `~/.config/autostart`. Off takes away that one thing and nothing else. A test copy, and a copy
  run from where it isn't installed (on a Mac, from outside Applications), show the row faint
  with why, and change nothing. `sp settings set start_at_login=on|off` at the computer does the
  same; no page or AI assistant can.
- The version a build shows (the Mac's About panel, Settings › About, the log's first line, a new
  issue's text, `sp update`, the MCP server's name) is a development build's full one,
  0.9.0-dev.15, where it has one; a release shows 0.9.0. The Mac bundle keeps the plain 0.9.0 as
  its version, and the About panel leaves out the bundle's number after it, so it reads 0.9.0-dev.15
  alone.
- A Mac's menu bar has six short menus, only what a Mac user expects: SoftPresenter (About,
  Check for Updates…, Settings…, Services, Hide, Quit), File (New Song…, New Slides…, Import…, Import Folder…, Free Songbooks…,
  Close Window), Edit (Undo, Redo, Cut, Copy, Paste, Paste and Match Style, Delete,
  Select All, Find…), View (Service, Bible, Edit, with ⌘1, ⌘2, ⌘3, and Enter Full Screen), Window
  (the system's) and Help (SoftPresenter Help, What's New in SoftPresenter, Keys…, Report an
  Issue…). Format, Arrange, Insert,
  Presentation and Screens went, and so did the View menu's Control-letter keys (⌃T ⌃C ⌃M ⌃P ⌃⇧M
  ⇧⌘S ⌃A ⌃V): their jobs are in the window (the inspector, Edit's Add, the right column's tabs
  with ⌥1 to ⌥7, the bar under the slides, the media strip's fold button, Settings). Keys that
  stay work in the window itself: ⌘B, I and U (the words typed in, or the picked objects' text), T,
  ⌘D (the picked objects in the editor, else the picked slides or the song open), the arrows, ⇧⌘1
  and ⇧⌘2, ⇧⌘M, ⌘P. Escape in the editor lets go of the picked objects.
  `sp menu` still lists and chooses every command by id, the old ones too, so scripts keep
  working. The key list shows the menu's keys as the computer writes them (Ctrl+N off a Mac).
