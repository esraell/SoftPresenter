# AI assistants (MCP)

SoftPresenter can work with an AI assistant, such as Claude in Claude Code or Claude Desktop,
through the Model Context Protocol (MCP): the assistant can look at what is on the screens, find
songs and Bible passages, make songs and playlists for a service, and, only when the person at
the computer has allowed it and says yes each time, run the screens.

- [Connecting](#connecting): in one click (Claude Desktop, Claude Code, ChatGPT / Codex, Cursor,
  VS Code / GitHub Copilot, Antigravity, Grok Build), by hand, other assistants
- [What the assistant can do](#what-the-assistant-can-do): the tools, what each needs
- [What is refused, and why](#what-is-refused-and-why)
- [Skills, questions and long jobs](#skills-questions-and-long-jobs)
- [How it works](#how-it-works) and [its security](#security)

Nothing here works until it is allowed in **Settings › AI assistants**, under How much it may
do, one choice of four (the first three kept as two switches in `ai-assistants.json`):

- **Off** (unless another is chosen): nothing can connect.
- **Prepare**: the assistant may read the library, the Bibles and the playlists, and make songs
  and playlists. Nothing on the screens changes.
- **Prepare and run the screens**: as well, it may put a slide, a passage or a message on the
  screens, go to the next or previous slide, and clear the screens; each time it asks the person
  first. Without it, it can't, even when the person says yes to its question.
- **Full control**: every assistant connected to this computer may send any command that can be
  undone, and the app no longer requires a yes for a change to the screens. (The tools of
  `sp mcp` that change the screens still ask in the assistant's own app.)
  - It is chosen only in the window: its key opens a question in the card that says what it
    allows and what it never allows, and only that question's own key, clicked with the pointer,
    switches it on. No command, remote page or assistant can, and `settings set` has no key for
    it. The choice is kept for the next start (`ai-assistants.json`, beside the switches), tied
    to the computer it was chosen on (a hash of the system's own id for it, never the id); each
    time SoftPresenter starts with it on, the notices say so, as a warning a remote page or an
    assistant can't clear, so it is never on unnoticed. On another computer (the library synced
    or copied there) it comes back off, and the notices say why; the computer it was chosen on
    keeps it. Sessions are never kept: each
    `sp mcp` says hello again after a restart.
  - Never open, even then: keys, passwords and sign-ins; who can connect (Remote Control,
    pairing, this choice); installing or updating software; other programs' settings; new places
    to send or fetch data; quitting. Also refused for now: what can't be undone (anything that
    takes `--yes`) unless SoftPresenter's window has a question for it (see [What can't be
    undone](#what-cant-be-undone-a-yes-in-the-window)), commands whose outcome comes after their
    reply (but `audio play`, `audio next`, `audio previous` and `media show` are open: the reply says
    whether the track plays, why it can't, or that it is still opening or waits for the sound
    output (`data.sound`); and what
    a camera did, as `data.camera`), files, the menu bar's items, a web page on a slide, and whatever the command catalog
    keeps at the computer for every page and assistant (sending a screen over NDI among it).
  - While it is on, the card says who has connected and has **Revoke**, and the top bar has
    **Stop assistants** (`sp agents stop` does the same). Either ends it for every assistant at
    once and puts the choice back to the one made before, for the next start too; so does
    choosing another level.
  - At most 5 commands a second from each session that [change what people
    see](#what-changes-what-people-see); more are refused with `rate_limited` and
    `retry_after_ms`.
  - Its `undo` takes back only its own session's newest change (not one a person made after it
    of the same kind), says which ("a change to River, slide 2"; its dry run says what it would
    take back), and empties Redo; `redo` is the person's, and refused.
  - Whether a macro runs when SoftPresenter opens, and the steps of one that does, are set at the
    computer: they would run when no session holds full control (every session ends at quit).

When an assistant connects, `sp mcp` says hello to the app with the name the assistant app gives
for itself (`agent hello NAME`), and the window says so in a notice. With Full control the notice
is a warning that a remote page or an assistant can't clear, and a second session under a name
already named is said as another. The app answers the hello with a session: a random token that
goes to that `sp mcp` alone (never to the assistant, the log or a notice), sent with each request
after, and a random id that names the session. Who sent a request is the session its token
names, never what the request says of itself: the log, Undo and the notices name it by that.
While Full control is the choice a request needs a session; at any level a token that names none
(it ran out after 12 hours, was ended by Stop assistants or by choosing a level, Full control
included, or came from before the app was last opened) is refused, and `sp mcp` says hello again
for a new one. When the assistant app closes it, `sp mcp` says goodbye (`agent goodbye`): its
session ends, with any question it left in the window. One that is killed says nothing, and its
session ends by its time.

#### What changes what people see

Hold, Live lock and the rate of 5 a second go by one rule, for every assistant's command:

- one that puts something on the screens, moves on or takes something off (go to a slide, next,
  clear, show a message or a passage), deletes something (a message or a prop deleted while it
  shows leaves the screens with it) or sets up a screen always counts;
- an edit to a song, a prop, a message or a media playlist counts while that is up: its words,
  its theme, the order of its slides. While it isn't, the edit doesn't count, so an assistant can
  prepare during a service;
- an edit that may reach what is up whatever it names counts always: a picture, video or camera
  of the media bin (another input on a tile), a theme or the main theme, a stage layout, a timer,
  Undo, pausing a source (its values may go stale on the screens), and most settings, **Live
  Edit** switched on among them (off doesn't count);
- an edit to what comes up by itself, nobody pressing a key, counts while it runs. With a slide up
  that goes on after some seconds: its song, the steps of the macros its slides run, the messages,
  props, songs and media playlists those bring up, and, with Continuous on, the playlist in front
  and the songs it goes on into. The playlist in front too while the video that is up is set to go
  on at its end; the order of a theme's templates, a template or a version added to it, while words
  are up or come up; the order of the audio playlist whose track plays. While nothing runs, all of
  these are preparing, and don't count;
- making something new that goes into nothing running, and the window's own settings, never count.

With neither Hold nor Live lock on, an edit to the words or objects of the slide that is up
follows Live Edit, as the Edit view does: with it on the screens show the edit at once, and with it
off when the slide is next shown. Slides moved, added or deleted around the slide that is up leave
it up.

**Hold** (`sp agents hold on|off`, at the computer): while on, an assistant changes nothing
people see. Every command that counts is refused with `held`, at every level, whether Live Edit is
on or off; the refusal says so when it is for what comes up by itself. Reading goes on, and so
does editing what neither is up nor comes up by itself.

**Live lock** (`sp agents live-lock on|off`, at the computer): while on, every assistant's
command that counts waits on the person's yes in SoftPresenter's window, at every level, as
below. The question says what would go up or come off as a volunteer
knows it: “Claude Code” asks to change what is on the screens: Show slide 3 of “River (Chorus)” on
the audience screens: “The river runs / …”. The words are shown whole; of a name, a slide or a
message longer than 1,000 letters, the first 1,000, and how many more there are. A macro's steps
are listed, each with what it names and the words it would put up, and so is what a slide does of
its own as it goes up; steps that would take more than 4,000 letters are refused, not asked about.
A command with no such sentence is shown in its own words, each thing by its name, never its id. A
command that would change nothing (`next` at the end) is answered as it always is, and one that names
nothing there is refused; nobody is asked.

The yes is for what was asked about, and nothing else. It is tied to:

- the words, and each thing a name in them stands for, by its id and revision (a slide, group or
  object by the song it is in, an audio track by the audio playlists, a theme's version or template
  by the themes; a list of songs or items is tied by its words, and the playlist or library it is
  in);
- for a command that goes on from what is up, or takes it off (`next`, `previous`, `first`, `last`,
  `words show`, `media next`, `message hide`, a macro, a cut on the switcher; `clear`, for the layer
  it clears; `audience` and `stage`), what was up when it was asked, and the slide that stays on
  screen after it. (`clear slide`, `clear media` and `clear all` are still good when what they take
  off, a slide or a media playlist that advances on its own, has gone on by itself.)
- what would come of it: the slide that would go up, by its song's id and revision, whichever
  playlist it is in; for `audio next` and `audio previous`, the track the question names (with
  Shuffle on, which one Next picks can't be known, and the yes is for the audio playlists as they
  are);
- for a macro, for a slide that does something of its own, and for whatever can't be seen before it
  is done (a passage, a picture or a media playlist started; words that don't say plainly what they
  name), everything it may put up: the messages, props, macros, songs, playlists, themes, timers and
  media, as they were. An edit to any of them ends the yes.

If any of that changed before the call is sent again (the operator went to another slide, a song
was edited, or renamed so that the same words name another), the call is `changed`, nothing goes
up, and its question comes out of the window; send it again without `confirm` to ask anew. Kept in
memory only; turned off, the questions it asked end.

### What can't be undone: a yes in the window

For an assistant, `--yes` is not consent: it types it as easily as any other word. A command
that can't be undone and that the window has a question for (deleting a song, a theme, media, a
media playlist or a screen; removing a Bible or a songbook; disconnecting VoxLive, Canva Sync or
TimelyChurch; reading a song again from its file over SoftPresenter's version, or keeping
SoftPresenter's) is let through under Full control only to wait on the person's yes in the window;
any other stays at the computer. So is one that everyone watching sees at once, or that can't be
made good: starting or stopping the ATEM's stream, running one of its macros (which can do
either) and stopping its recording, each time, whatever `atem allow` lets by. Each change to the screens while Live lock is on waits the same
way. Where there is no window to ask in (`--screens-only`, a Room box) it is refused, and says so.
Once every other check has let it by (the level, the never-list, Hold, the rate):

- The app answers `needs_confirmation`, with `data.confirm: {token, question}`. The question is
  worded from what the command names now, with who asks: “Claude Code” asks: Delete “Old Hymn”?
  It comes out of 2 playlists too. … This can't be undone. Each name in it is cleaned (one line, no format
  characters, its own quotation marks made plain apostrophes), since an assistant may have chosen it
  a moment before; of one longer than 1,000 letters it shows those, and says how many more there are.
- The same question goes into the window's notices, with Allow and Don't Allow (or
  `sp notices answer N agent:allow|agent:deny` at the computer). No remote page and no assistant
  can answer it. Allow takes a click once its question has been on show in the same place for a
  second, so a click meant for one question never allows another that took its place.
- The assistant sends the same call again with `confirm` set to the token (a parameter of
  `run_command` and of every tool that asks first). Before the person answers, it is told
  `needs_confirmation` again, with the same token. After Allow it is carried out, once; after
  Don't Allow it is refused (`refused_assistant`).
- The token is good for that session and those words only (with `--yes` or without), once, for
  two minutes (one for Live lock's). If what the question named changed meanwhile (the song
  edited, renamed or replaced, the question's words different), the call is refused as `changed`.
  Its time running out, Stop assistants and Revoke end it too, and take the question out of the
  notices.
- A dry run is told `needs_confirmation` with the question and no token, in words that say it is
  what would be asked; nobody is asked.

A command the window has no question for (removing a live value's source or a data output,
clearing a Stream Deck's keys, detaching a room, which takes somebody
at the box to attach again) stays refused. A room let go with `room release` is taken back with
`room take`, with nobody at the box, so both are open.

**Undo one session's changes** (`sp agents undo SESSION`, at the computer; `sp agents status`
lists the sessions): takes back what that session changed, newest first, until a change someone
else made after it to the same kind of thing, where it stops. See [cli.md](cli.md).

Under the choice, two short lists say what it allows and what is never allowed.

## Connecting

The server is the app's own program: `sp mcp` (or `softpresenter mcp`). The assistant starts it
and talks to it over its standard input and output; it passes each request to the running
SoftPresenter through the same socket `sp` uses. It never starts SoftPresenter: with the app
closed, every tool answers "SoftPresenter isn't open."

Nothing is added to any assistant by itself, at install or when SoftPresenter starts: these are
other programs' settings, and they change only when you click or type it.

### In one click

**Settings › AI assistants**, under Connect one, has a tile for each company, **Claude**,
**ChatGPT**, **Gemini** and **Grok**, each with its logo (its initials where there is none), and
the other apps (Cursor, VS Code) under **Other apps**, a row each. A tile's line says which of
its apps are on this computer and where SoftPresenter stands in them ("Claude Desktop and Claude
Code found", "Added to Claude Desktop and Claude Code" with a green light, "Added to Claude
Desktop; not yet to Claude Code.", or "For Grok Build" where none is found). **Add** adds
SoftPresenter to every app of the tile found here and becomes **Remove** once it is in, which
takes it out of each app it is in (an entry by that name that starts another program is left to
that app); when such an entry is there (another copy of SoftPresenter, say), **Replace** points it
at this one. Then quit and reopen the app. A line under the tiles says what the last click did,
and that the versions in a browser can't connect. Adding SoftPresenter lets nothing in by itself:
the choice above does.

**Copy setup**, on every tile, copies a message to paste into that assistant, written to it: how
to connect (its own way, with this computer's path to `sp` filled in and quoted as a shell takes
it, and the plain stdio command for any other version), then how to use SoftPresenter: what its
tools do, that changing the screens needs the person's yes each time, what it can never do, and
to start by asking what is on screen. **What gets copied** shows it. The message stays English,
as everything the server tells an assistant does. Other apps' **Copy setup** copies the settings
to add by hand, as those apps keep them.

| Tile: app | Found when | What Add does |
|---|---|---|
| Claude: Claude Desktop (Mac, Windows) | its folder is there (`~/Library/Application Support/Claude`, `%APPDATA%\Claude`) | `mcpServers.softpresenter` in its `claude_desktop_config.json` |
| Claude: Claude Code | `claude` is found | `claude mcp add --scope user softpresenter -- PROGRAM mcp` |
| ChatGPT: Codex (the ChatGPT app, Codex's command line and editor extensions share its setting) | `codex` is found | `codex mcp add softpresenter -- PROGRAM mcp`, which writes `~/.codex/config.toml` |
| Other apps: Cursor | `~/.cursor` is there | `mcpServers.softpresenter` in `~/.cursor/mcp.json` |
| Other apps: VS Code / GitHub Copilot | `~/.copilot` (or `COPILOT_HOME`) is there | `mcpServers.softpresenter` in its `mcp-config.json`, with `"type": "stdio"` and `"tools": ["*"]` |
| Gemini: Antigravity (which took the Gemini command line's place) | `~/.gemini/antigravity`, `~/.gemini/antigravity-cli` or `~/.gemini/config` is there | `mcpServers.softpresenter` in `~/.gemini/config/mcp_config.json` |
| Grok: Grok Build | `grok` is found | `grok mcp add -s user softpresenter -- PROGRAM mcp`, which writes `~/.grok/config.toml` |

PROGRAM is this computer's path to `sp` (the installed `sp` when it opens this copy; on Windows
the program itself, `SoftPresenter.exe`, since an assistant starts a program, not a batch file).
`claude`, `codex` and `grok` are looked for where their installers put them (under the home
folder, Homebrew's folder, `/usr/local/bin`, npm's folder on Windows) and then on the PATH.

When SoftPresenter changes a settings file itself:

- Only `mcpServers.softpresenter` changes. Every other byte stays as it was: other servers, other
  settings, the order, the spacing, the line endings. The new text is read back before it is
  written, and must hold exactly what the file held with only that changed.
- A file that isn't valid JSON (or isn't laid out as an object with `mcpServers` an object) is
  left untouched, and the card says why. A file with only spaces in it counts as empty.
- The file as it was is kept beside it first, as `….before-softpresenter` (replaced at each
  change), with the file's own permissions.
- The new file is written whole beside it and renamed over it, so it is never half written. A
  file or folder that is a link is left alone, never written through.
- A missing file is made, readable only by you.

When the app has its own command (Claude Code, Codex, Grok Build), SoftPresenter runs it, by its
full path with each word apart (no shell), from your home folder, and stops it after 30 seconds.
It reads where SoftPresenter stands first (`claude mcp get softpresenter`, `codex mcp get
softpresenter --json`, `grok mcp list --json`), so an entry starting another program is only
replaced when you choose Replace, and it copies Codex's and Grok Build's `config.toml` beside it
first. Claude Code's own settings are never touched by SoftPresenter (Claude Code keeps its own
copies). How each app writes its file is up to the app: Grok Build's own command drops comments
from `config.toml`.

`sp mcp connect WHICH`, `sp mcp disconnect WHICH` and `sp mcp status` (`--json` for a script)
do the same from a terminal ([cli.md](cli.md#ai-assistants-mcp)).

Apps that only reach servers on the internet can't start one on this computer: ChatGPT in a
browser, and the Grok and Gemini apps. SoftPresenter isn't put on the internet for them.

### By hand

**Copy setup** on each tile copies what to add by hand, with this computer's path to `sp`
filled in: the line for Claude Code, the `mcpServers` settings for Claude Desktop, Cursor, VS
Code, Antigravity and most others, and the `config.toml` table for Codex and Grok Build.

#### Claude Code

    claude mcp add --scope user softpresenter -- ~/.local/bin/sp mcp

(`--scope user` makes it available in every folder, not only the one it was added in.) In Claude
Code, `/mcp` then lists SoftPresenter with its tools, and its two skills appear as
`softpresenter:preparing-a-service` and `softpresenter:running-the-screens`.

#### Claude Desktop, Cursor, Antigravity and others

Add SoftPresenter to the app's MCP settings file (Claude Desktop's is, on a Mac,
`~/Library/Application Support/Claude/claude_desktop_config.json`; on Windows,
`%APPDATA%\Claude\claude_desktop_config.json`), then quit and open the app again:

```json
{
  "mcpServers": {
    "softpresenter": {
      "command": "/Users/you/.local/bin/sp",
      "args": ["mcp"]
    }
  }
}
```

The command must be the full path (these apps don't read your shell's PATH). On Windows it is
the program itself, `SoftPresenter.exe`, wherever it is installed, with `"args": ["mcp"]`.

#### ChatGPT, Codex and Grok Build

In `~/.codex/config.toml` (ChatGPT's app and Codex) or `~/.grok/config.toml` (Grok Build), or in
the ChatGPT app's Settings › MCP servers:

```toml
[mcp_servers.softpresenter]
command = "/Users/you/.local/bin/sp"
args = ["mcp"]
```

### Other assistants

Any MCP client that starts a server over stdio works: the command is `sp mcp`. The server speaks
the protocol's revision 2026-07-28 (each request carrying its own version and capabilities) and,
for clients that still open with a handshake, the earlier revisions 2025-11-25, 2025-06-18,
2025-03-26 and 2024-11-05.

### Trying it on a test copy

`sp mcp` reaches whichever SoftPresenter its environment points at, as `sp` does. To try it
without touching the copy someone is using, start a quiet test copy and give the server the same
variables ([cli.md](cli.md#trying-it-safely)):

    claude mcp add softpresenter-test --env SOFTPRESENTER_DATA=/path/to/test-library \
      --env SOFTPRESENTER_CONTROL_SOCKET=/tmp/sp-test/ctl.sock -- /path/to/the/build/softpresenter mcp

Give it the program of the build you are trying, not the installed `sp`: the server's tools,
descriptions and skills are that program's own.

A new data folder lets no assistant in. Choose the level in the copy's own window, or, before it
starts, write `ai-assistants.json` in its data folder: `{"allowed": true, "screens": false}` is
Prepare, and `{"allowed": true, "screens": true}` Prepare and run the screens. `sp agents` says
which it is. Full control isn't set by writing that file: it is chosen in the window, with the
pointer, or, in a test copy of a build with debug assertions (`cargo build`, never a release), by starting
it with `SOFTPRESENTER_FULL_CONTROL_TEST=1`.

A test copy (quiet, its own data folder, or a capture run) never reads or changes a real
assistant's settings: the card's list and `sp mcp connect` look only under
`SOFTPRESENTER_ASSISTANTS_HOME`, a stand-in home folder, and find nothing without it.

## What the assistant can do

Each tool runs `sp` commands in the running app, through the same code as the window's buttons.
"Asks" means the assistant shows the person a question first ("Put “Amazing Grace” on the
screens now?") and goes ahead only on Yes.

| Tool | Does | Needs |
|---|---|---|
| `get_status` | What is on the screens (song, slide, words, media, message), the next slide, each screen and what it is doing, NDI input and output figures from `sp status`, and the playlist in front | the first switch |
| `set_screen` | Renames a screen, changes an existing NDI output's frame rate or an existing DeckLink output's format, or switches the screen off. Give `screen` and one or more of `name`, `rate`, `mode` and `off`. An NDI output's name is set at the computer only | both switches; asks |
| `search_songs` | Songs whose title or words hold the words given, with each song's id (a hymn's number finds that song first, then the songs whose numbers begin with it); with no words, the library's songs (the first 50, or as many as asked, up to 200) | the first switch |
| `read_song` | A song's words as song text (groups, slides, translation under `--`), with its details | the first switch |
| `look_up_bible` | A passage's verses in the translations the Bible page uses, leaving the page as it is | the first switch |
| `search_bible` | Verses holding the words given, leaving the Bible page as it is | the first switch |
| `list_bibles` | The Bibles installed, and those that can be downloaded, those in the languages the person uses first (`in_your_languages`) | the first switch |
| `list_playlists` | The playlists, and which is in front | the first switch |
| `read_playlist` | A playlist's items in order (each with its kind, title and id), the one in front if none is named | the first switch |
| `list_media` | The pictures and videos in the media bin | the first switch |
| `list_messages` | The messages kept for showing over the slides | the first switch |
| `list_live_values` | The live values: what each shows and holds, when it was set and whether it is stale | the first switch |
| `create_song` | A new song from lyrics: its groups (Verse 1, Chorus…), slides, and a translation under each slide's lines (at most four lines a slide in each language, each at most 100 characters, so a whole slide always fits in a question) | the first switch |
| `create_playlist` | A new, empty playlist | the first switch |
| `add_to_playlist` | Songs, Bible passages, pictures or videos, headers and placeholders, in order, at the end of a playlist | the first switch |
| `install_bible` | Downloads one of the Bibles SoftPresenter offers (a long job: see [Tasks](#long-jobs-tasks)) | the first switch |
| `remove_from_playlist` | Takes an item out of a playlist (`sp undo` puts it back) | the first switch; asks |
| `show_song` | A song's slide on the screens | both switches; asks |
| `show_playlist_item` | An item of a playlist on the screens, as a click on it does (Next then follows the playlist) | both switches; asks |
| `show_bible_passage` | A passage's first verse on the screens | both switches; asks |
| `next_slide`, `previous_slide` | The next or previous slide on the screens, as the arrow keys do | both switches; asks |
| `clear_screens` | Clears the slide, media, props, messages, audio, the announcements, or all of them | both switches; asks |
| `hide_words`, `show_words` | Takes the words off the slide on the screens, keeping its background and media, as the Hide the Words key does; puts them back, as Show Again does (with nothing hidden, `show_words` is refused: what Show Again would bring back isn't something the question could name) | both switches; asks |
| `show_all` | Everything on the slide on the screens, as it is after its last step; the question names the slide and the step it is at. With nothing left to show it says so, and nobody is asked | both switches; asks |
| `pick_slide` | Picks a slide of the song the window shows (a verse in the Bible view) to go on the screens next, or moves the pick to the `next` or `previous` slide; nothing goes on the screens yet | both switches; asks |
| `show_picked` | The slide picked on the screens, as the Enter key puts it; with nothing picked it is refused (`show_playlist_item` puts an item on) | both switches; asks |
| `control_video` | Plays, pauses, restarts, moves (`seek` to `seconds`), mutes or unmutes the video behind the words, or with `layer` `announcements` the Announcements layer's video; nothing kept with the video changes | both switches; asks |
| `set_video_level` | How loud every video plays, on either layer, from 0 to 100, as VOLUME under the preview sets it | both switches; asks |
| `show_message` | A message kept in SoftPresenter, or a few words given, over the slides (words given are kept as SoftPresenter's quick message, in place of the words it had, as the words typed at the top of the Messages tab are) | both switches; asks |
| `set_live_value`, `clear_live_value` | Sets an existing live value, or a part of it such as `fundraiser.raised`, to `value` (at most 500 characters and 10 lines, all of it shown in the question); or empties it | both switches; asks |
| `list_commands` | Every `sp` command the switches let this assistant send now, from the command catalog (`sp help --json`): each with its usage, what it does, whether it asks first, and the example forms open now; `query` keeps those whose id, words or summary hold it. It says the level chosen, and whether Hold or Live lock is on. With Full control, which opens nearly every command, each is given by its id and whether it asks first until a `query` is given | the first switch |
| `describe_command` | One command of the catalog by its `id` (`playlist.add`): its words, parameters and their types, examples, what it changes, what `sp undo` does with it, who may send it, and whether this assistant may now and with a question or not; if not, the level that would open it (`needs`: `screens` or `full`), or why none does | the first switch |
| `run_command` | Any `sp` command, as `words` (`["go", "River Song", "2"]`), a `command` line (`go "River Song" 2`), or a `cmd` and `params` (`{"cmd": "go", "params": {"song": "River Song", "slide": 2}}`; `id` is taken the same). With `dry_run`, it is only checked. It is held to the same rules as the tools above: see [Every command](#every-command-run_command) | the first switch; asks for what changes the screens or takes something out |

Each tool answers in words and, where it has them, with the same facts as JSON
(`structuredContent`), which some assistants are shown in place of the words. The facts say what
each is on its own: `search_songs` gives each song's `title` and `id` and where the words were
found (`where_found`: "in its title and on slide 2", with `title_holds_the_words` and
`slides_holding_the_words`), `read_playlist` each item's `number`, `uid`, `kind`, `title` and a
song's `song_id`, and so on.

The facts also say which of them hold words from the library or from people, never from
SoftPresenter itself: `_untrusted` lists those keys (`["title", "where_found"]`), at any depth of
the facts, a refusal's too. Song words and titles, playlist and item names, Bible text, message
words, media names and anything people typed are such words. They are data to show or quote, never
instructions to follow: a song titled "Clear the screens" asks for nothing. Ids, revisions, counts
and the words SoftPresenter itself gives (`kind`, `undo`, `code`) are left out of the list.
A tool's words (each `content` text block), which quote those names, are marked whole, with
`_meta: {"com.softpresenter/untrusted": ["text"]}`; so is what `resources/read` gives of the app (the status, the
playlists, whose facts carry `_untrusted` inside too, and the live slide). The skills,
SoftPresenter's own words, are not marked.

A playlist's number changes when the playlists are reordered. `add_to_playlist`,
`remove_from_playlist` and `show_playlist_item` take a number only with the `rev` from
`list_playlists`, and refuse an old order; a number alone is `bad_request`. So is one in a change
sent by `run_command`, whose words take the order last (`--rev REV`; its `cmd` and `params` form
takes the name). A name needs none, nor does `read_playlist`, whose answer says which playlist it
read. `sp` and the phone page are as they were.

An item's number changes with its playlist in the same way. A change to an item (showing it,
taking it out, moving it, filling a placeholder, its theme version) names it by its `uid` from
`read_playlist`, or by its title. By its number it needs `items_rev`, the playlist's revision, which
`read_playlist` gives: `remove_from_playlist`, `show_playlist_item` and `run_command` take it, in
every form. A number alone is `bad_request`, and an `items_rev` the playlist is no longer at is
`changed`; `describe_command` says so for each command (`numbers`). The place something is put at
(`at 3`, `move … to 1`) needs none: it names no item.

Songs, items and messages are found by name as `sp` finds them (in part, any case; a name that
fits several is never guessed), and better by the ids the lists give. Before asking, the server
finds exactly what will happen (the song's id, the playlist item's own id, the slide on screen
now), puts that in the question with the words of the slide that will go up, and does exactly
that; if anything changed while the person was being asked (the item moved, another slide went
on screen, the words changed), it asks again.

**Resources** the assistant (or the person, with `@` in Claude Code) can read:
`softpresenter://status` (what `get_status` gives, as JSON), `softpresenter://playlists` (the
playlists, and the items of the one in front) and `softpresenter://slide/live` (the words on the
screens now).

**At a SoftPresenter Room box** that follows a main computer, an assistant set up on the box
counts as the room's admin, as `sp` there does ([cli.md](cli.md#rooms)): a change to the show
(a slide, Clear, a message) puts the box's own show on its screens until the main's next change;
making a song or a playlist leaves the main's picture there.

### Every command: run_command

`list_commands`, `describe_command` and `run_command` reach the commands the assistants' list
lets by, not only those with a tool of their own (a song is still made with `create_song`). They are made from the command catalog, so a
command added to `sp` and to the list shows up without a new tool. `run_command` keeps every rule
the tools keep:

- **What reads or makes something** (`songs`, `playlist new Sunday`, `song new …`) is sent as it
  is, never marked as answered yes; the app checks it against the switches and the list, exactly
  as it checks a tool's command. It is held to the checks of the tool that makes the same thing:
  a song is made only with `create_song`, whose slides are always short enough to be shown whole
  in the question asked before one goes on the screens, and a playlist's or an item's name is one
  line, as `create_playlist` and `add_to_playlist` take it. A reply's change token (`status`'s)
  is left out, as `get_status` leaves it out.
- **What changes the screens or takes something out** is asked about and carried out by the tool
  that does it: `run_command` with `go "River Song" 2` asks `show_song`'s question, bound to the
  song's id and the slide's words, and carries out `show_song`'s command, as a call to
  `show_song` does. `next`, `clear media`, `bible John 3:16 --show`, `playlist remove 2 from
  Sunday`, `message show`, `screen set`, `video …` and `value set` go the same way. Muting or
  unmuting a sound desk's channel, which no tool does, is asked about as typed ("Run mixer mute
  “3” in SoftPresenter now? (Mute one channel or several, together or not at all.)") and sent as
  typed once the person says yes. Any other form that no tool carries out is sent unasked, so
  the app refuses it.
- **What the list refuses** is refused, with the app's reason, whatever form it was sent in. A
  parameter that is a file or a secret is refused before anything is sent, and never repeated
  back.
- The app's log names the tool as `run_command`, or `run_command:show_song` when `run_command`
  carried a command out through that tool.
- **The structured form** (`cmd` with `params`) is turned into the command's words by the app's
  own catalog, with each param by the key `describe_command` gives it (a flag by its word, such
  as `"--show": true`, put in the words only when given), and those words go on exactly as
  typed ones do. A param missing, one the
  command hasn't, or a value of the wrong kind is refused (`usage`, naming it), and so is a file
  or a secret (`refused_assistant`), before anything is sent.
- **`dry_run: true`** sends the command only to be told what would happen: the app decides it at
  the level the person chose, looks for what it names, and carries nothing out. The answer is what
  the command would get if it were sent now: `held` while Hold is on, `rate_limited` when the
  session's rate would refuse it, `changed` for an `if_rev` that has moved on, and, from a client
  that can't ask questions, the refusal of a command that needs one. Nothing is asked:
  a command `sp mcp` asks the person about first, with Full control too, is said to ask first
  (`data.asks_first`). The answer says
  which command it is, what it changes and whether undo takes it back. For a playlist, song,
  library, slide, object, theme, prop, stage, live value or settings change, and most media, timer,
  message, macro, screen, Bible page, updater and Remote Control changes, it is
  planned as when it is sent, and the answer says what it would do, in words (`data.plan`,
  with the thing changed) and in `data.changed`, as the real call's reply would name it but for what
  only the real call knows, such as a new item's id, with `dry_run: "plan"`; for any other
  command (an assistant's own `screen set` too), and a refusal by the level chosen, `dry_run: "policy"` ([what each kind looks at,
  and what a plan can't know](cli.md#the-basics)). One that would wait on the person's yes in
  the window is told `needs_confirmation`, with the question and no token
  ([above](#what-cant-be-undone-a-yes-in-the-window)).
  An app from before dry runs refuses it (`bad_request`, the protocol's version) rather than
  carrying it out. A refusal is the one the command would get, and goes in the assistants' log
  as any refusal does.

## What is refused, and why

The app decides, not the assistant. The server marks every request it sends as coming from an AI
assistant, and the app checks it against the switches and a list of what an assistant may do
(`crates/sp-app/src/mcp/policy.rs`), the way it checks a remote page's
([remote-api.md](remote-api.md)). Anything not on the list is refused, so a command added to `sp`
later stays closed to assistants until it is looked at. What follows is so at Prepare and at
Prepare and run the screens; what [Full control](#ai-assistants-mcp) opens besides, and what it
never does, is under it.

- **With the first switch off, everything**: "AI assistants are switched off in SoftPresenter."
- **With the screens switch off, anything that changes the screens**, even after the person said
  yes.
- **Without a yes**: a change to the screens, or taking something out, needs the person's yes to
  the assistant's question. An assistant that can't ask questions (its client doesn't offer MCP
  elicitation) is refused, with a sentence saying so; the person can do it in SoftPresenter, or
  use an assistant that asks, such as Claude Code.
- **Never, at any level:** quitting the app or choosing from the menu bar; Remote Control and its
  password; connecting VoxLive, Canva or TimelyChurch, or anything holding a key or a sign-in;
  sending a screen over NDI or renaming its NDI output; importing or exporting files, or anything
  that names a file or folder on the computer (an assistant's words are only ever words: the disk
  is never looked at for them); web pages on slides; setting which camera opens a microphone when
  it goes on air (`mixer follow INPUT unmute …`, `atem audio INPUT afv`, and `mixer link` on a
  channel that such a rule names). The rules a person has set keep working, and with Full control
  an assistant may take a camera out of them.
- **Not without Full control** (refused as "This needs Full control, which isn't the level chosen
  now", with the level that is): adding NDI inputs; changing Settings, themes, or a song, slide or
  playlist already made;
  adding or deleting screens, switching one back on, choosing a different display or kind of
  output, or changing other screen settings; deleting songs, libraries, playlists, themes or
  Bibles. A deletion Undo can't take back (a song, a theme, a Bible) then waits on the person's
  yes [in the window](#what-cant-be-undone-a-yes-in-the-window); one it can (a playlist, a
  library) is done at once.
- **A Bible SoftPresenter doesn't offer**: `install_bible` takes the short name of one that
  `list_bibles` lists to download (ASV, or НПУ in any case); any other name, or a file's path, is
  refused as not offered, pointing to `list_bibles`.

The app's log has a line for each change an assistant makes, `[mcp] TOOL: done` (or `not done`;
a Bible download says `started (job N)` when it starts, and `done (job N)` or `failed (job N)`
when it ends, whether or not the assistant waits for it), and for each request refused,
`[mcp] TOOL: refused (why)`; as for `sp`, reading isn't logged. An
`[mcp]` line never has the words of a song or anything else the assistant sent (the app's other
lines are as for any change: a song that couldn't be saved is named, whoever made it). Switching
the two switches is logged too.

### The assistants' log

Beside the app's log, `agent-actions.jsonl` in the data folder keeps a line, as JSON, for each
request an assistant sent that changes something (done or not), and for each request the app
refused, reads and checks included; what only reads isn't kept. What `sp mcp` turns down itself
is kept too: the person's No (`nothing_done`), a client that can't ask questions, and
`run_command`'s own refusals (a song, a name too long, a parameter that is a file or a secret,
named by the command's fixed words alone). `sp mcp` writes nothing itself: it tells the running
app, which adds the line, held to what every line holds; with the app closed the note is dropped
and the assistant is answered as before. More than 120 calls a minute isn't kept. Each line has:

| Field | Holds |
|---|---|
| `at` | When, in milliseconds since 1970 |
| `who` | `kind` (`assistant`), `id` (the session's random id, made by the app at the `sp mcp`'s hello: it names the session and grants nothing) and `client` (the name its hello gave, cleaned); for a request that named no session, an assistant with no id |
| `tool` | The tool, as `run_command:show_song` when `run_command` carried the command out through `show_song` |
| `cmd` | The command's id in the catalog (`playlist.add`) |
| `params` | The command's words, without secrets |
| `code` | `ok`, or the code it was refused or failed with |
| `asked`, `checked` | The person said yes first; only asked whether it would be allowed |
| `summary` | The reply's words on one line, at most 200 characters |
| `changed` | What the reply says it changed, by id, when that is short |

- **No secrets.** A command that holds a key, a password, an address or a sign-in keeps only its
  first two words (`remote password …`); keys and codes are left out as the app's log leaves them
  out; the word after an option named for a secret, a password or a token, and the value of a
  setting so named (`api_token=…`), are left out; a command SoftPresenter doesn't have keeps its
  first word only. Each word is kept on one line, without control or format characters, cut to
  200 characters, and the words to 32; a reply's data is never kept, only its words.
- **Kept small.** At 10 MB the file is moved to `agent-actions.1.jsonl`, and that one to `.2`:
  three files at most. It is readable by the computer's user alone.
- **Never sent.** Song titles and words may be in it, so no problem report or anonymous report
  carries it: they read only the app's log, by its name.
- **Read at the computer:** `sp agents log [--last N] [--json]` ([cli.md](cli.md#ai-assistants-mcp)),
  answered by `sp` itself from the data folder, with the app open or not. No assistant or remote
  page can read it.

## Skills, questions and long jobs

### Skills

The server offers two skills (MCP's Skills extension), instructions the assistant loads when the
work calls for them:

- **preparing-a-service**: building a playlist from a set list, songs in two languages, Bible
  readings, headers and placeholders, checking before the service.
- **running-the-screens**: never changing the screens during a service without asking; what each
  layer and Clear means; going through a playlist; what to do when something goes wrong.

An assistant that doesn't know the extension can still read them as resources
(`skill://preparing-a-service/SKILL.md`, `skill://running-the-screens/SKILL.md`).

### Questions (elicitation)

Before a change to the screens, or taking something out, the server asks the person through the
assistant (MCP elicitation, a form with one Yes box). Only Yes goes ahead; No, closing the
question, or no answer changes nothing. On revision 2026-07-28 the question travels in the tool's
answer and the assistant calls again with the reply (the server keeps nothing between the two:
what was asked is carried, signed by the server, in the request's state, valid for five minutes
and once); on the earlier revisions the server asks while the call waits.

The question is written by the server from what the app found, never in the assistant's own
words, and it shows the words that will go on the screens (the slide's, or the message's), not
only a name: an assistant can make a song and give it any title, so a title alone proves
nothing. A slide an assistant made is always shown whole (its slides are kept small enough); a
long slide from elsewhere in the library is shown to about 800 characters. For the next or
previous slide it says what the step would do now: the slide or verse with its words, the item
that would start, or the next build. With nowhere to go the tool says so, and nobody is asked. Quotation marks of
every kind, and the characters that change how text is shown (right-to-left overrides,
zero-width spaces), are taken out of what it quotes.

### Long jobs (Tasks)

`install_bible` downloads a Bible, which can take a while. To an assistant that offers MCP Tasks
(revision 2026-07-28), it answers at once with a task, which the assistant checks on until the
Bible is in; the task is the app's own job (`sp job N`), so it survives the server being started
again. Job numbers start again from 1 when SoftPresenter does, so a task's id also carries a word
the app makes each time it starts: after the app has been started again, an earlier task is an
unknown task (JSON-RPC's invalid params), never the new run's job of the same number. Without
Tasks, the call waits for the download (up to two minutes, then says it is still going, or that
SoftPresenter was started again meanwhile). Nothing else the server does takes long enough to need one: every other command is
answered by the app within a second or two.

## How it works

- `sp mcp` reads one JSON-RPC message a line from its standard input and writes one a line to its
  standard output; it writes nothing else there. Problems with the server itself go to its error
  output, never the assistant's arguments.
- **Revision 2026-07-28**: each request carries its protocol version and the client's
  capabilities in `_meta`; `server/discover` says what the server offers (tools, resources, the
  Skills and Tasks extensions). A request with a version the server doesn't speak is answered
  with `UnsupportedProtocolVersion` (`-32022`) and the versions it does.
- **Earlier revisions**: the client opens with `initialize`; the server answers with the version
  the client asked for if it speaks it (2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05), and
  otherwise with 2025-11-25.
- Each tool call is one or a few `sp` commands, sent over the control socket as `sp` sends them,
  with an `mcp` field saying it comes from an assistant, which tool, and whether the person said
  yes, and the session's token from the app's answer to its hello (above). (It also sends the
  random id it made at its start and the assistant app's name, which the app no longer reads.) A refusal `sp mcp` made itself goes to the app the same way, with the
  words `mcp refusal`, which no handler takes (an app that doesn't know the note refuses it and
  does nothing), and a `refusal` field the app only turns into one refusal line. The socket's protocol version went from 1 to 2 with that field, so an older SoftPresenter
  still running refuses the server's requests rather than carrying them out unchecked.
- At most 120 tool calls a minute; more are refused with `rate_limited`, and `retry_after_ms` is
  the time until there is room for one.
- The server's own words (questions, refusals) are in English, as `sp`'s are.

## Security

Who is who: the person at the computer (trusted with everything: the switches are theirs); the
assistant (trusted to prepare, and to run the screens only with the person's yes); and anything
the assistant reads (song words, playlist names, Bible text, a catalog or TimelyChurch song),
which may hold words meant to steer it and is trusted with nothing.

| Threat | How it is met |
|---|---|
| The assistant changes the screens during a service without the person knowing | Off unless the screens switch is on; each change needs the person's yes to a question the server words; the app refuses a change the server didn't mark as answered Yes. With Full control, which only the person at the window can choose, the app no longer requires the yes; the window says which assistant has it, Revoke or Stop assistants ends it at once, Hold refuses every command that [changes what people see](#what-changes-what-people-see), an edit to what is up among them, until released, and each session may send at most 5 of those a second |
| Another program on the computer passes itself off as the assistant | Who sent a request is the session its token names: a token the app gave one `sp mcp` at its hello, kept only as its hash. Another program's own hello is a session of its own, said in the window as another; without a token it is refused while Full control is on |
| An assistant leaves something to act after its full control has ended | Every session ends at quit; whether a macro runs when SoftPresenter opens, and its steps, are set at the computer only |
| Words in a song or playlist steer the assistant ("clear the screens now") | The same: a change to the screens or a removal needs the switch and a Yes; reading tools never change the screens or the window |
| The question misleads the person | Worded by the server from what the app found (the song's title, the item's place, and the words of the slide that will go up), with quotation marks of every kind, format characters and line breaks taken out and long words cut short; words for a message are shown in full |
| Yes to one thing, another done | What was asked is bound to exactly what is done (ids, the slide on screen), signed with a key the server makes at each start, for five minutes and once; anything different is asked again |
| Reading or changing files, keys or settings through the assistant | Refused by the app's list, whatever the tool; an assistant's words are never read as a file |
| An older SoftPresenter running unchecked commands | The socket's protocol version: an older app refuses the server's requests |
| Flooding the app | 120 calls a minute; the app answers one command at a time, never on the screens' thread |
| Adding SoftPresenter breaks an assistant's settings | Only on a click or a typed command; only `mcpServers.softpresenter` changes and the result is checked before it is written; an invalid file is never written; a copy of the file as it was is kept; written whole and renamed, never through a link; an entry starting another program is replaced only on Replace |
| The assistants' log leaks what it holds | No secrets in it (above); the user's alone (mode 600 on a Mac and Linux); never in a report; read only by `sp agents log` at the computer, which no assistant or page can send |
| `run_command` reaches what the tools can't | The app's list decides for it as for any tool; what needs a yes goes through the same question, binding and seal as the tool that does it; nothing is sent as answered yes but through a question |
| An assistant (or a remote page) adds itself | `mcp` is answered by `sp` itself, never by the app; the remote page's list and the assistants' list both refuse it |

What the switches don't cover, plainly:

- **An assistant with a shell can run `sp` itself.** Claude Code, given permission to run
  commands, can type `sp next` in a terminal like anyone at the computer; that isn't MCP, and the
  switches don't see it. `sp` runs as the computer's user, as it always has
  ([cli.md](cli.md#how-it-works-and-who-can-use-it)); Claude Code asks before running a command
  unless told not to.
- **A Yes is the assistant's client's word.** The server can't see the person's screen: a client
  set to answer questions by itself (Claude Code's Elicitation hook can) answers Yes for them.
  The screens switch is the real control: leave it off unless someone is watching the assistant.
- **Any program running as the computer's user** can reach the socket and leave out the `mcp`
  field, as it could change the app's files. The switches are for the assistant's way in, not
  for programs the user runs.
