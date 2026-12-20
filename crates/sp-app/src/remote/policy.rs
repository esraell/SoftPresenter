//! Which commands a remote page may send. The page sends the same commands `sp` does, through
//! the same handler (`control.rs`), but `sp` is the computer's own user, who could change the
//! app's files anyway, and the page is anyone on the church's network who knows the password.
//! So the page runs the show, and nothing that reaches the computer's files, the services'
//! keys, the menu bar or Remote Control itself.
//!
//! Default deny: a command whose first word isn't listed here is refused, so a new command
//! stays closed to the page until it is looked at and listed (a test reads `control.rs` for
//! every command it knows and fails while one isn't). Within the commands listed, the shapes
//! that name a file or folder, take a key, or wait on the main thread are refused by their
//! words alone: never by looking at the disk, which would tell the page what is there.
//!
//! A device paired only to run the show (a button panel: the Buttons role) may send less
//! still: of what Control may send, only what reads, or changes only what is on the screens,
//! what plays or whether something is shown. Nothing it sends makes, deletes, renames, moves,
//! edits or sets anything kept. Control's refusal is asked first, so Buttons can never be let
//! do more than Control.
//!
//! A room phone (the Room role, let in by scanning the room's one-time code) may send everything
//! Control may for the presentation: songs, the Bible, media, the sound, messages, props, timers,
//! stage messages, looks, layers, screens switched on and off, playlists, and making and editing
//! what is shown. What stays with the admin (signed in with the password) is refused it by a
//! short list of its own (`room_refuses`): settings of any kind (the screens' setup among them),
//! deleting what is kept on the box, and quitting, restarting or updating the app (which no page
//! may). Control's refusal is asked first, so Room can never be let do more than Control. It is
//! not built on Buttons: Room is wider (it edits).
//!
//! A refusal is said in the window's language, as everything the app says to the page is.

use serde::{Deserialize, Serialize};

use crate::i18n::{quoted, t, tf};

/// What a signed-in page, or a paired device, may do: each role is an arm of `refusal`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Runs the show: everything `sp` can do but the refused shapes below.
    #[default]
    Control,
    /// Runs the show and keeps nothing: what Control may do, less every shape that makes,
    /// deletes, renames, moves, edits or sets something kept ([`BUTTONS_OPEN`]).
    Buttons,
    /// A room phone: runs the presentation as Control does, less settings, deleting what is kept
    /// on the box, and quitting, restarting or updating the app (`room_refuses`).
    Room,
    /// A main desk attached to this box (`sp remote pair --main`): it drives the screens over its
    /// own link, `/api/room`, and nothing else. Refused every command, and let in nowhere else
    /// (the server takes its token on `/api/room` only).
    Main,
    /// A program that only reads (`sp remote pair --read`): an overlay, a dashboard, a
    /// confidence screen. It reads the state, the events and the pictures, and sends only the
    /// commands that read, of those Control may send ([`READ_OPEN`]).
    Read,
}

/// How whoever sends a command came in, beside its role. Setting up the outputs that send what
/// is on screen off the computer (OSC and webhooks: `admin_refusal`) asks more than a role: the
/// person at the computer, or a page signed in with the password (the admin), never a device
/// paired, whatever role it was paired in (a program paired with editing allowed is Control too),
/// nor a key of a Stream Deck plugged into the computer, which anyone at the deck may press.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Via {
    /// A page signed in with the password: the admin.
    Password,
    /// A device paired at the computer: a program, a Stream Deck plugin, a room phone, a program
    /// paired to read (its token in a cookie or as a bearer token, alike).
    #[default]
    Paired,
    /// A key of a Stream Deck plugged into the computer, in its layout's role.
    Deck,
}

impl Role {
    pub fn word(self) -> &'static str {
        match self {
            Role::Control => "control",
            Role::Buttons => "buttons",
            Role::Room => "room",
            Role::Main => "main",
            Role::Read => "read",
        }
    }
}

/// The first words of the commands a program paired to read may send, each only in the shapes
/// that change nothing (`control::only_reads`), and only those Control may send: what is on
/// screen (`status`), the lists, a song's slides (`slides`, `slide … --json`), the values, the
/// outputs (`outputs`, `output list`: each one's id, kind and state, never where it sends) and
/// `help`. Nothing here asks the internet, starts a job or reads the computer's folders.
pub const READ_OPEN: &[&str] = &[
    "help",
    "status",
    "songs",
    "slides",
    "slide",
    "object",
    "playlists",
    "playlist",
    "libraries",
    "library",
    "media",
    "media-playlist",
    "themes",
    "screens",
    "timers",
    "values",
    "value",
    "sources",
    "source",
    "outputs",
    "output",
    "messages",
    "props",
    "macros",
    "groups",
    "bibles",
    "bible",
    "version",
    "audio",
    "notices",
];

/// The first words of the commands open to Control. Every command `control.rs` knows is either
/// here or in [`CLOSED`].
pub const OPEN: &[&str] = &[
    "mixer",
    "deck",
    "help",
    "status",
    "songs",
    "slides",
    "slide",
    "object",
    "playlists",
    "libraries",
    "library",
    "playlist",
    "media",
    "media-playlist",
    "voxlive",
    "canva",
    "themes",
    "screens",
    "timers",
    "values",
    "sources",
    "outputs",
    "messages",
    "props",
    "macros",
    "audio",
    "next",
    "previous",
    "prev",
    "back",
    "first",
    "last",
    "go",
    "select",
    "clear",
    "words",
    "pick",
    "show-picked",
    "audience",
    "stage",
    "identify",
    "view",
    "message",
    "prop",
    "timer",
    "value",
    "source",
    "output",
    "macro",
    "announce",
    "bible",
    "song",
    "job",
    "search",
    "group",
    "hotkey",
    "continuous",
    "video",
    "test",
    "bibles",
    "screen",
    "settings",
    "keys",
    "inputs",
    "groups",
    "displays",
    "decklink",
    "theme",
    "version",
    "undo",
    "redo",
    "menu",
    "notices",
    "catalog",
    "songbooks",
    "songbook",
];

/// Commands never open to a page: Remote Control's own (switching it, its password),
/// TimelyChurch's (its connection is made and kept at the computer), the switch that lets
/// devices on the network show their screens, `mcp` (adding SoftPresenter to assistant apps
/// changes their settings on this computer; `sp` answers it itself, so the app never sees it,
/// and it is closed here too), `update` (checking for a newer version asks the internet from
/// the computer, and is the operator's to ask for), `reports` (whether this computer sends
/// anonymous reports is its owner's choice, made at the computer), `front` (bringing the
/// operator's window to the front would take the keyboard from whatever the operator is doing),
/// `backdrop` (what the screens show where they would be black is set at the computer, and
/// can name a file on it), and `atem` (the video switcher is connected, and told what it may be
/// sent, at the computer; pages are sent what it is doing in the `atem` part).
pub const CLOSED: &[&str] =
    &["remote", "room", "timelychurch", "mirror", "mcp", "update", "reports", "front", "backdrop", "atem", "ndi"];

/// For the open commands made of sub-commands, the sub-commands open to Control (`""` for the
/// command alone); any other is closed, so a sub-command added later, or one taking a key, a
/// link or a file, stays closed until it is looked at and listed. (`bible` is not here: a word
/// after it that isn't one of its sub-commands is a reference to look up.)
pub const OPEN_SUBCOMMANDS: &[(&str, &[&str])] = &[
    // The sound desk: how it stands, and a channel's mute on or off. Connecting to it, what may
    // be sent to it, its rules, levels, scenes and soft keys are set at the computer; a toggle
    // is too, since a page can't know the mute it would turn round.
    ("mixer", &["", "status", "mute", "unmute"]),
    // The window's Hide the Words and Show Again.
    ("words", &["hide", "show"]),
    // The objects of a slide, a prop, a template or a stage layout: listed, read and changed as
    // the editors change them (a web page box only at the computer: `control_refusal`).
    (
        "object",
        &[
            "list",
            "info",
            "keys",
            "builds",
            "add",
            "set",
            "delete",
            "duplicate",
            "order",
            "rename",
            "hide",
            "lock",
            "build",
        ],
    ),
    // What values hold, and which item of a list shows; making, changing and removing a value
    // is done at the computer.
    ("value", &["set", "set-many", "clear", "list", "next", "prev", "current"]),
    // How the sources are doing; adding, changing, pausing and trying one (which reads any
    // address or file it is given) is done at the computer.
    ("sources", &[""]),
    ("source", &["", "list"]),
    // Where what is on screen is sent as it changes. A page signed in with the password (the
    // admin) sets up OSC and webhooks; a files output names a folder on the computer, and is
    // refused by its words below (the kind is the word after `add`, and an id names its kind).
    ("outputs", &[""]),
    ("output", &["", "list", "add", "set", "remove", "delete", "pause", "resume", "test"]),
    // A Stream Deck plugged into the computer: its pages and keys, and how bright they are. A
    // key's picture names a file on the computer (refused by its words below), and which decks
    // SoftPresenter uses or leaves to another program is chosen at the computer.
    ("deck", &["", "list", "page", "set", "clear", "brightness"]),
    ("voxlive", &["", "screens", "show", "look", "refresh"]),
    // Stop, while a sign-in or sync is under way (as the window shows it); the sync itself is open.
    ("canva", &["", "status", "sync", "stop", "pages", "divider"]),
    ("catalog", &["", "status", "languages", "search", "list", "add", "newer", "use-newer", "keep-mine"]),
    // Listing the free songbooks is open; installing one (a download from the internet) and
    // removing one are done at the computer.
    ("songbook", &[""]),
    // Listing the library's songs is open; looking through the computer's folders for songs,
    // and bringing them in, are done at the computer.
    ("songs", &["", "report"]),
    ("settings", &["", "set"]),
    // Settings › Keys: what each key that runs the show does, read and set as the settings are.
    ("keys", &["", "set", "add", "remove", "reset", "layout", "click"]),
    ("screen", &["add", "set", "delete"]),
    (
        "song",
        &[
            "new",
            "delete",
            "rename",
            "duplicate",
            "theme",
            "transition",
            "info",
            "loop",
            "words",
            "arrangements",
            "arrangement",
            "text",
            "reload",
            "keep",
        ],
    ),
    ("media", &["", "--ids", "show", "move", "delete", "next", "previous", "prev", "back", "set", "input"]),
    // The video inputs the window's Add a video input offers.
    ("inputs", &[""]),
    // The page's status button mirrors the app's: the list, seen, Clear All, and a question's
    // own answers (which the app checks against the question).
    ("notices", &["", "seen", "clear", "answer"]),
];

/// The sub-commands of those that are closed on purpose, with why (for the test that checks
/// every sub-command `sp help` shows is one or the other).
#[cfg(test)]
pub const CLOSED_SUBCOMMANDS: &[(&str, &[&str])] = &[
    (
        "mixer",
        &[
            "connect",
            "disconnect",
            "toggle",
            "level",
            "pan",
            "softkey",
            "scene",
            "allow",
            "ceiling",
            "automation",
            "follow",
            "name",
            "link",
        ],
    ),
    ("value", &["add", "edit", "remove"]),
    ("source", &["add", "edit", "remove", "delete", "pause", "resume", "test"]),
    ("deck", &["on", "off"]),
    // `retry` reads a key or sign-in kept on this computer again, which may have the computer
    // ask the person at it first.
    ("voxlive", &["connect", "disconnect", "retry"]),
    ("canva", &["connect", "import", "disconnect", "presentation", "retry"]),
    ("catalog", &["download", "check", "remove", "sizes"]),
    ("songbook", &["install", "remove"]),
    ("songs", &["find"]),
    ("song", &["import", "export"]),
    ("media", &["add", "samples"]),
];

/// The commands open to a device paired to run the show (Buttons), by first word, each with the
/// second words open to it: `""` for the command alone, `"#"` for a number (`playlist 2`),
/// `"REFERENCE"` for a word that isn't one of `bible`'s own (a passage to look up), and `"*"`
/// for any. A shape that only reads, or changes only what is on the screens, what plays or
/// whether something is shown, is open; one that makes, deletes, renames, moves, edits or sets
/// anything kept is not.
///
/// Default deny at both words: a first word not here, or a second word not listed, is refused.
/// `"*"` is only for a command whose second word is a free name or words (a song, a group,
/// words to look for) or an option, and none of whose shapes keeps anything; a test lists
/// them. Every command with a set of words of its own lists them, so a sub-command added later
/// stays closed to Buttons until it is looked at. A few shapes of the sub-commands listed keep
/// something, and are refused by their words in `buttons_refusal`. Every word in [`OPEN`] is
/// here or in [`BUTTONS_CLOSED`].
pub const BUTTONS_OPEN: &[(&str, &[&str])] = &[
    // The sound desk as it stands (the command alone, or `status`), and its mutes, on or off (a
    // Stream Deck's or Companion's keys): nothing is kept.
    ("mixer", &["", "mute", "unmute", "status"]),
    // A Stream Deck's keys as they stand, and its page turned: nothing is kept. Setting a key,
    // emptying one and the brightness are kept, and need editing allowed.
    ("deck", &["", "list", "page"]),
    // What is going on.
    ("help", &["*"]),
    ("status", &["*"]),
    ("songs", &[""]),
    ("slides", &["*"]),
    // A slide's objects, of a playlist's item or of a song by its number: a song named could be
    // one of the words that change a slide.
    ("slide", &["item", "#"]),
    // The objects of a slide, a prop, a template or a stage layout, listed and read; changing
    // them keeps something.
    ("object", &["list", "info", "keys", "builds"]),
    ("playlists", &["", "--rev"]),
    ("libraries", &[""]),
    // A library's songs by its number, or shown in the window.
    ("library", &["open", "list", "#"]),
    // The playlist in front's items, or a playlist's by its number; an item opened, or a
    // playlist shown in the window.
    ("playlist", &["", "go", "open", "list", "#"]),
    ("media", &["", "--ids", "show", "next", "previous", "prev", "back"]),
    ("media-playlist", &["", "--ids", "play", "stop"]),
    ("voxlive", &["", "screens", "show", "look", "refresh"]),
    // A sync makes a new announcements video, and the divider page is kept.
    ("canva", &["", "status", "pages"]),
    ("catalog", &["", "status", "languages", "search", "list", "newer"]),
    ("songbooks", &[""]),
    ("songbook", &[""]),
    ("themes", &["", "--ids"]),
    ("screens", &[""]),
    ("timers", &[""]),
    ("messages", &[""]),
    ("props", &[""]),
    ("macros", &[""]),
    // How the tracks follow on (shuffle, through, loop, crossfade) is remembered, but it is one
    // of the window's own show-running switches, as Continuous and a stage screen's layout are:
    // flipped during a service, no content changed, and flipped back the same way. Tracks are
    // added at the computer, audio playlists made and deleted with editing allowed.
    (
        "audio",
        &[
            "",
            "play",
            "pause",
            "stop",
            "seek",
            "volume",
            "mute",
            "next",
            "previous",
            "prev",
            "back",
            "shuffle",
            "through",
            "loop",
            "crossfade",
            "playlists",
        ],
    ),
    // Running the show.
    // A step takes only the options naming the item a page has open.
    ("next", &["", "--aim", "--rev"]),
    ("previous", &["", "--aim", "--rev"]),
    ("prev", &["", "--aim", "--rev"]),
    ("back", &["", "--aim", "--rev"]),
    ("first", &[""]),
    ("last", &[""]),
    ("go", &["*"]),
    ("select", &["*"]),
    // The window's own show moves, nothing kept.
    ("words", &["hide", "show"]),
    ("pick", &["", "#", "next", "previous", "prev"]),
    ("show-picked", &[""]),
    (
        "clear",
        &[
            "",
            "all",
            "slide",
            "slides",
            "media",
            "props",
            "messages",
            "message",
            "audio",
            "announcements",
            "announcement",
        ],
    ),
    ("audience", &["on", "off"]),
    // Which layout a stage screen shows is what is on the screens; where a layout's objects
    // sit, and what its picture shows, are kept in the layout.
    ("stage", &["on", "off", "message", "layouts", "layout", "objects"]),
    ("identify", &["on", "off"]),
    // Which view the operator's window shows; a view switched to keeps what is typed in Edit
    // Words. Not Edit Words itself (`view words`, `view reflow`): opened again, it puts the
    // song's words in place of what the operator has typed there and not finished with Done.
    ("view", &["service", "show", "edit", "bible", "themes"]),
    ("message", &["show", "hide"]),
    ("prop", &["show", "hide"]),
    ("timer", &["start", "stop", "reset"]),
    // What values hold, and which item of a list shows; making, changing and removing a value
    // is done at the computer.
    ("value", &["set", "set-many", "clear", "list", "next", "prev", "current"]),
    ("values", &[""]),
    ("sources", &[""]),
    ("source", &["", "list"]),
    // The outputs, listed; setting one up is the admin's or the computer's.
    ("outputs", &[""]),
    ("output", &["", "list"]),
    ("macro", &["run"]),
    ("announce", &["*"]),
    ("bible", &["REFERENCE", "text", "search", "history"]),
    ("song", &["info", "arrangements", "text"]),
    ("job", &["#"]),
    ("search", &["*"]),
    ("group", &["*"]),
    ("hotkey", &["*"]),
    ("continuous", &["on", "off"]),
    // `video loop` sets the end kept with the item, as `video end` and `media set … loop=` do;
    // a video's sound is its own while it plays and kept nowhere (an NDI item's is kept with the
    // item: `refusal_on_screen`). Every video's level is a show-running switch, as the audio's
    // volume is, though remembered.
    ("video", &["play", "pause", "restart", "seek", "mute", "level"]),
    ("test", &["bars", "colorbars", "colourbars", "grid", "white", "off"]),
    ("bibles", &[""]),
    ("settings", &[""]),
    // The show keys, read: what a key does is kept with the settings.
    ("keys", &[""]),
    // The video inputs there are, read (asking looks for them a while, as the window does). A
    // tile made for one, or changed, is kept in the media bin: that needs Control.
    ("inputs", &[""]),
    ("groups", &[""]),
    ("displays", &[""]),
    ("decklink", &[""]),
    ("theme", &["templates"]),
    // A version switched on or off, now or kept on, is what the screens show; versions are
    // made, renamed and taken off themes with editing allowed.
    ("version", &["", "list", "use", "off", "usual", "keep"]),
    ("menu", &[""]),
    ("notices", &[""]),
];

/// The parts of the state a room phone is never sent. How each screen goes out (the displays',
/// NDI's and DeckLink's names, and what is wrong with them) and the services the computer
/// connects to are for the people who set the computer up, not a phone that scanned the room's
/// code. For a room phone they don't exist: left out of every snapshot, change and resume (asked
/// for by name too), `/api/v1/state/{part}` answers that there is no such part, and an `expect`
/// naming one is refused as one naming a part the app doesn't have. Every other role, Read
/// among them, is sent them.
pub const ROOM_WITHHELD_PARTS: &[&str] = &["outputs", "integrations"];

/// Whether a page or program in this role is sent the part of the state called `name`
/// ([`ROOM_WITHHELD_PARTS`]).
pub fn part_open(role: Role, name: &str) -> bool {
    !(role == Role::Room && ROOM_WITHHELD_PARTS.contains(&name))
}

/// The commands open to Control of which no shape is open to Buttons: screens are added, set
/// and deleted, and undo and redo change songs back and again.
pub const BUTTONS_CLOSED: &[&str] = &["screen", "undo", "redo"];

/// `bible`'s own sub-commands (`ctl_bible_more`, which a test reads): any other word after
/// `bible` begins a passage to look up.
const BIBLE_SUBCOMMANDS: &[&str] =
    &["text", "search", "rows", "options", "history", "install", "remove", "view", "books", "language"];

/// Why a page in this role may not send this command, in words to show it; `None` when it may.
pub fn refusal(role: Role, args: &[String]) -> Option<String> {
    let args = as_carried_out(args);
    match role {
        Role::Control => control_refusal(&args),
        // Never more than Control: its refusal first, then what would keep anything.
        Role::Buttons => control_refusal(&args).or_else(|| buttons_refusal(&args)),
        // Never more than Control: its refusal first, in its own words (they say why no page
        // may), then what stays with the admin, in Room's words.
        Role::Room => control_refusal(&args)
            .or_else(|| room_refuses(&args).map(|words| room_refused(&args[..words.min(args.len())].join(" ")))),
        // Never more than Control, and then only what reads.
        Role::Read => control_refusal(&args).or_else(|| read_refusal(&args)),
        // A main desk sends states on its own link, never a command.
        Role::Main => Some(
            t(
                "remote.refused.main",
                "The main computer attached to this room drives its screens over its own link; it sends no commands.",
            )
            .to_owned(),
        ),
    }
}

/// The kind of refusal `refusal` gives these words, for its reply's code: `refused_here` when no
/// page may send them (done at the computer only), else `refused_role` (this device's role
/// can't). Asked only once `refusal` has refused.
pub fn refusal_code(role: Role, args: &[String]) -> crate::commands::codes::Code {
    use crate::commands::codes::Code;
    match role {
        Role::Main => Code::RefusedRole,
        _ if control_refusal(&as_carried_out(args)).is_some() => Code::RefusedHere,
        _ => Code::RefusedRole,
    }
}

/// Why a command may not be sent by one who came in `via` this way, though its role may send it:
/// the admin's commands, which set up, change, try, pause, resume or take away an output (OSC and
/// webhooks send song words and notices off the computer, and a files output is the computer's
/// alone already), are a password sign-in's only. `None` when it may.
pub fn admin_refusal(via: Via, args: &[String]) -> Option<String> {
    if via == Via::Password {
        return None;
    }
    let word = |at: usize| args.get(at).map(|w| w.to_lowercase()).unwrap_or_default();
    let admin = word(0) == "output"
        && matches!(word(1).as_str(), "add" | "set" | "remove" | "delete" | "pause" | "resume" | "test");
    admin.then(|| {
        tf(
            "remote.refused.admin",
            "A paired device or a Stream Deck key can't use {command}: outputs are set up at the computer, or from a page signed in with the password.",
            &[("command", &quoted(&args[..2].join(" ")))],
        )
    })
}

/// Why a page or device in this role, come in `via` this way, may not send this command
/// ([`refusal`], then [`admin_refusal`]), with its reply's code: [`refusal_code`] for a role's
/// refusal, `refused_role` for an admin's command from a paired device or a deck key. `None`
/// when it may.
pub fn refusal_by_coded(role: Role, via: Via, args: &[String]) -> Option<(crate::commands::codes::Code, String)> {
    refusal(role, args).map(|refused| (refusal_code(role, args), refused)).or_else(|| {
        admin_refusal(via, &as_carried_out(args)).map(|refused| (crate::commands::codes::Code::RefusedRole, refused))
    })
}

/// What `refusal` can't tell by the words alone, asked where the command is carried out: with an
/// NDI item on screen, `video mute` sets the sound kept with that item (the window and the pages
/// show it so), so a device paired to run the show may not send it then. `None` when it may.
pub fn refusal_on_screen(role: Role, args: &[String], ndi_on_screen: bool) -> Option<String> {
    let word = |at: usize| args.get(at).map(|w| w.to_lowercase()).unwrap_or_default();
    // The Announcements layer's video (`--layer announcements`) is never the NDI item.
    let announcements = args
        .windows(2)
        .any(|pair| pair[0].eq_ignore_ascii_case("--layer") && pair[1].to_lowercase().starts_with("announcement"));
    let mutes = word(0) == "video" && word(1) == "mute" && !announcements;
    (role == Role::Buttons && ndi_on_screen && mutes).then(|| buttons_refused(&args[..2].join(" ")))
}

/// Of what Control lets by, what a program paired to read may not send: anything but a command
/// on [`READ_OPEN`] in a shape that only reads. Named by its first word.
fn read_refusal(args: &[String]) -> Option<String> {
    let first = args.first().map(|word| word.to_lowercase()).unwrap_or_default();
    // `songs` lists them; its `report` and `find` are for the people who prepare.
    let narrower = first != "songs" || args.len() == 1;
    let reads = READ_OPEN.contains(&first.as_str()) && narrower && crate::control::only_reads(args);
    (!reads).then(|| {
        tf(
            "remote.refused.read",
            "A device paired to read can't use {command}: it only reads.",
            &[("command", &quoted(args.first().map_or("", String::as_str)))],
        )
    })
}

/// What a room phone is told when a command is refused it, named by its words.
fn room_refused(command: &str) -> String {
    tf(
        "remote.refused.room",
        "A phone joined to the room can't use {command}; sign in with the password for that.",
        &[("command", &quoted(command))],
    )
}

/// Of what Control lets by, what stays with the admin (signed in with the password), so a room
/// phone may not send it: how many of its words name the refused command, or `None` when it may.
/// Everything else Control may send, Room may: this is the whole list. Quitting, restarting and
/// updating the app aren't on it, as Control refuses them already (the menu bar's items, `update`),
/// and so are Remote Control itself (`remote`, the room's code among it) and connecting or
/// disconnecting a service.
fn room_refuses(args: &[String]) -> Option<usize> {
    let word = |at: usize| args.get(at).map(|w| w.to_lowercase()).unwrap_or_default();
    match (word(0).as_str(), word(1).as_str()) {
        // Settings: the choices kept between runs; the language the operator reads the Bible page
        // in; the theme every song takes unless it names one; a macro run as the app opens (how it
        // starts, as the settings' start_audience and start_with are). Switching Continuous, a
        // version or a stage screen's layout runs the show, and stays open.
        ("settings", "set") | ("bible", "language") | ("theme", "main") | ("macro", "startup") => Some(2),
        // A service's settings: the looks saved to VoxLive (the screen alone reads them), and Canva
        // Sync's divider page.
        ("voxlive", "look") => args.iter().skip(2).position(|w| w.contains('=')).map(|at| at + 3),
        ("canva", "divider") => Some(2),
        // The screens' setup: adding one, its display, NDI or DeckLink, format, layers and look
        // (the short `screen SCREEN voxlive on|off` among them), deleting one. Switching them on and
        // off (`audience`, `stage`) and clearing a layer run the show, and stay open.
        ("screen", _) => Some(1),
        // The sound desk: its mutes go to a device paired to run the show and to the admin. The
        // room's code is on its screen for anyone to scan, so a room phone gets none of the desk.
        ("mixer", _) => Some(1),
        // Live values: what a lower third, a fundraiser's total or a prayer list shows goes on air.
        // The room's code is on its screen for anyone to scan, so a room phone gets no shape of
        // `value`, not even `value list` (the owner's decision): it reads the values and the
        // sources through `values` and `sources` alone. A device paired to run the show and the
        // admin may set them.
        ("value", _) => Some(1),
        // A Stream Deck plugged into the box is set up by the admin: none of it for a room phone.
        ("deck", _) => Some(1),
        // The window's own show moves, made commands after room phones were given what they have.
        // The room's code is on its screen for anyone to scan, and room phones are kept narrow,
        // so they get none of these.
        ("words" | "pick" | "show-picked", _) => Some(1),
        // The show keys are the operator's, kept with the settings: made a command after room
        // phones were given what they have, and none of it for them, not even the list.
        ("keys", _) => Some(1),
        // The video inputs and the bin's input tiles: made commands after room phones were given
        // what they have, and none of it for them. Showing a tile (`media show`) stays open.
        ("inputs", _) => Some(1),
        ("media", "input") => Some(2),
        // Made commands after room phones were given what they have, and none of it for them: a
        // song's words and its loop, the Audio tab's tracks and its playlist chosen or renamed,
        // and stopping Canva Sync's sign-in or sync. Making a song, a slide or an audio playlist
        // stays open, with the options that do in one step what a room phone could in two.
        ("song", "words" | "loop") | ("audio", "track") | ("canva", "stop") => Some(2),
        ("audio", "playlist") if matches!(word(2).as_str(), "use" | "rename") => Some(3),
        ("video", "level") => Some(2),
        ("video", _) => args.iter().position(|w| w.eq_ignore_ascii_case("--layer")).map(|at| at + 1),
        // The outputs send song words and notices off the box: set up by the admin, listed by all.
        ("output", "add" | "set" | "remove" | "delete" | "pause" | "resume" | "test") => Some(2),
        // Deleting what is kept on the box. A playlist of any kind, an item taken out of one, and
        // a song taken out of a library (it stays on the box) are the presentation's, and stay open.
        ("song" | "media" | "theme" | "library" | "prop" | "message" | "timer" | "macro", "delete")
        | ("bible", "remove") => Some(2),
        // The objects of slides, props, templates and stage layouts: made commands after room
        // phones were given what they have, and changing them is none of theirs. Listing and
        // reading them stay open.
        ("object", "add" | "set" | "delete" | "duplicate" | "order" | "rename" | "hide" | "lock" | "build") => Some(2),
        // The Theme Editor's keys over a theme's templates (adding, copying, deleting, renaming and
        // moving one): made commands after room phones were given what they have, and none of
        // theirs. The shape is read where the handler reads it.
        ("theme", "template") if crate::theme_cli::template_verb(args).is_some() => Some(3),
        // And the Stage editor's over its list of layouts. Choosing the layout a stage screen
        // shows (`stage layout SCREEN LAYOUT`) runs the show, and stays open.
        ("stage", "layout") if crate::stage_editor::layout_verb(args).is_some() => Some(3),
        // And the Props tab's Rename, Duplicate and settings, and the list's moves.
        ("prop", "rename" | "duplicate" | "move" | "set") => Some(2),
        // A message's look, the Messages tab's Look: made a setting after room phones were given
        // what they have. Its words, name and how long it stays remain theirs.
        ("message", "set") => args.iter().skip(2).position(|w| w.to_lowercase().starts_with("look=")).map(|at| at + 3),
        _ => None,
    }
}

/// Whether a command's second word is one of the words a role's list opens for it (`"*"` any,
/// `"#"` a number, `"REFERENCE"` a passage to look up, `""` none).
fn listed(open: &[&str], second: &str) -> bool {
    let number = !second.is_empty() && second.chars().all(|c| c.is_ascii_digit());
    open.iter().any(|allowed| match *allowed {
        "*" => true,
        "#" => number,
        "REFERENCE" => !BIBLE_SUBCOMMANDS.contains(&second),
        word => word == second,
    })
}

/// What a device paired to run the show is told when a command is refused it, named by its words
/// up to the one that makes it keep something.
fn buttons_refused(command: &str) -> String {
    tf(
        "remote.refused.buttons",
        "A device paired to run the show can't use {command}; pair it again with editing allowed.",
        &[("command", &quoted(command))],
    )
}

/// Of what Control lets by, what a device paired to run the show may not send: `None` when it
/// may. The refusal names the command by its words, up to the one that makes it keep something.
fn buttons_refusal(args: &[String]) -> Option<String> {
    buttons_refuses(args).map(|words| buttons_refused(&args[..words.min(args.len())].join(" ")))
}

/// What `buttons_refusal` refuses, as how many of the command's words name it (up to the one
/// that makes it keep something); `None` when Buttons may send it.
fn buttons_refuses(args: &[String]) -> Option<usize> {
    let word = |at: usize| args.get(at).map(|w| w.to_lowercase()).unwrap_or_default();
    let (first, second) = (word(0), word(1));
    if BUTTONS_CLOSED.contains(&first.as_str()) {
        return Some(1);
    }
    let Some((_, open)) = BUTTONS_OPEN.iter().find(|(word, _)| *word == first) else { return Some(1) };
    if !listed(open, &second) {
        return Some(2);
    }
    match (first.as_str(), second.as_str()) {
        // `--add [to PLAYLIST]` keeps the passage in a playlist: of the options, only `--show`.
        ("bible", _) => args.iter().skip(1).position(|w| w.starts_with("--") && w != "--show").map(|at| at + 2),
        // `message show --text WORDS` keeps the words, as the message "Quick message".
        ("message", "show") => args.iter().skip(2).position(|w| w.starts_with("--")).map(|at| at + 3),
        // `song info SONG key=value…` sets the song's details; the song alone reads them.
        ("song", "info") if args.len() > 3 => Some(4),
        // `voxlive look N setting=value…` saves the settings to VoxLive; the screen alone reads them.
        ("voxlive", "look") => args.iter().skip(2).position(|w| w.contains('=')).map(|at| at + 3),
        // The Stage editor's keys over its list of layouts keep something; choosing the layout a
        // stage screen shows runs the show.
        ("stage", "layout") if crate::stage_editor::layout_verb(args).is_some() => Some(3),
        _ => None,
    }
}

/// A command's words as its handler goes on to read them, where a handler takes words out
/// before it looks at the rest: `song … --library NAME …` is carried out as `song …` without
/// that pair (as many times as it is there), so `song --library X import FILE` is an import.
/// And where it reads them another way: `screen SCREEN voxlive on|off` is carried out as `screen
/// set SCREEN voxlive=on|off`, through the very function the handler uses
/// (`screen_cli::short_form`), so it is weighed as that `screen set`.
pub(super) fn as_carried_out(args: &[String]) -> Vec<String> {
    if let Some(set) = crate::screen_cli::short_form(args) {
        return set;
    }
    let mut args = args.to_vec();
    if args.first().is_some_and(|w| w.eq_ignore_ascii_case("song")) {
        while let Some(at) = args.iter().position(|w| w == "--library") {
            let end = (at + 2).min(args.len());
            args.drain(at..end);
        }
    }
    args
}

/// What is done at the computer only, never from a remote page: refused by the policy's words,
/// and again where each would open a file (`App::only_at_the_computer`), saying so in the
/// window's language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtComputer {
    LiveValues,
    Sources,
    MenuBar,
    AudioTracks,
    FollowFolder,
    BibleFile,
    WebPage,
    Ndi,
    VoxLive,
    Canva,
    Catalog,
    DownloadSongs,
    CheckNewer,
    RemoveSongs,
    ImportSongs,
    ExportPack,
    AddMedia,
    Samples,
    Backdrop,
    PropDesign,
    SongWordsFile,
    TidyLibrary,
    FindSongs,
    DeckPicture,
    OutputFiles,
}

impl AtComputer {
    /// Why a page can't do it: a whole sentence, in the language set.
    pub fn words(self) -> &'static str {
        match self {
            AtComputer::LiveValues => t("live_values.at_computer", "Live values are set up at the computer."),
            AtComputer::Sources => t("sources.at_computer", "Live value sources are set up at the computer."),
            AtComputer::MenuBar => t(
                "remote.at_computer.menu",
                "Choosing from the menu bar is done at the computer, not from the remote page.",
            ),
            AtComputer::AudioTracks => {
                t("remote.at_computer.audio", "Adding audio tracks is done at the computer, not from the remote page.")
            }
            AtComputer::FollowFolder => {
                t("remote.at_computer.folder", "Following a folder is done at the computer, not from the remote page.")
            }
            AtComputer::BibleFile => t(
                "remote.at_computer.bible",
                "Installing a Bible from a file is done at the computer, not from the remote page.",
            ),
            AtComputer::WebPage => t(
                "remote.at_computer.web",
                "Putting a web page on a slide is done at the computer, not from the remote page.",
            ),
            AtComputer::Ndi => t(
                "remote.at_computer.ndi",
                "Sending a screen over NDI is done at the computer, not from the remote page.",
            ),
            AtComputer::VoxLive => {
                t("remote.at_computer.voxlive", "Connecting VoxLive is done at the computer, not from the remote page.")
            }
            AtComputer::Canva => t(
                "remote.at_computer.canva",
                "Canva Sync's sign-in and presentation are set at the computer, not from the remote page.",
            ),
            AtComputer::Catalog => t(
                "remote.at_computer.catalog",
                "Downloading, checking for and removing catalog songs is done at the computer, not from the remote page.",
            ),
            AtComputer::DownloadSongs => {
                t("remote.at_computer.download", "Downloading songs is done at the computer, not from the remote page.")
            }
            AtComputer::CheckNewer => t(
                "remote.at_computer.newer",
                "Checking for newer songs is done at the computer, not from the remote page.",
            ),
            AtComputer::RemoveSongs => {
                t("remote.at_computer.remove", "Removing songs is done at the computer, not from the remote page.")
            }
            AtComputer::ImportSongs => {
                t("remote.at_computer.import", "Importing songs is done at the computer, not from the remote page.")
            }
            AtComputer::ExportPack => t(
                "remote.at_computer.export",
                "Exporting a song pack is done at the computer, not from the remote page.",
            ),
            AtComputer::AddMedia => t(
                "remote.at_computer.media",
                "Adding pictures and videos is done at the computer, not from the remote page.",
            ),
            AtComputer::Samples => t(
                "remote.at_computer.samples",
                "The sample backgrounds are added at the computer, not from the remote page.",
            ),
            AtComputer::DeckPicture => t(
                "remote.at_computer.deck_picture",
                "A picture is put on a Stream Deck key at the computer, not from the remote page.",
            ),
            AtComputer::Backdrop => t(
                "remote.at_computer.backdrop",
                "Changing the backdrop is done at the computer, not from the remote page.",
            ),
            AtComputer::PropDesign => t(
                "remote.at_computer.prop_design",
                "Designing props is done at the computer, not from the remote page.",
            ),
            AtComputer::SongWordsFile => t(
                "remote.at_computer.words_file",
                "Reading a song's words from a file is done at the computer, not from the remote page.",
            ),
            AtComputer::TidyLibrary => {
                t("remote.at_computer.tidy", "Tidying the library is done at the computer, not from the remote page.")
            }
            AtComputer::FindSongs => t(
                "remote.at_computer.find_songs",
                "Looking for songs on the computer is done at the computer, not from the remote page.",
            ),
            AtComputer::OutputFiles => t(
                "outputs.at_computer_files",
                "A files output names a folder on the computer: it is set up there, not from the remote page.",
            ),
        }
    }
}

fn control_refusal(args: &[String]) -> Option<String> {
    let word = |at: usize| args.get(at).map(|w| w.to_lowercase()).unwrap_or_default();
    let first = word(0);
    let second = word(1);
    let after = |at: usize| args.len().saturating_sub(at);
    let at_computer = |what: AtComputer| Some(what.words().to_owned());
    if first.is_empty() {
        return Some(t("remote.refused.which", "Which command?").to_owned());
    }
    if first == "backdrop" {
        return at_computer(AtComputer::Backdrop);
    }
    if CLOSED.contains(&first.as_str()) || !OPEN.contains(&first.as_str()) {
        return Some(tf(
            "remote.refused.command",
            "The remote page can't use the command {command}.",
            &[("command", &quoted(&args[0]))],
        ));
    }
    // Sub-commands: only those listed as open.
    if let Some((_, open)) = OPEN_SUBCOMMANDS.iter().find(|(word, _)| *word == first)
        && !open.contains(&second.as_str())
    {
        return match (first.as_str(), second.as_str()) {
            ("value", "add" | "edit" | "remove") => at_computer(AtComputer::LiveValues),
            ("source", _) => at_computer(AtComputer::Sources),
            ("voxlive", _) => at_computer(AtComputer::VoxLive),
            ("canva", _) => at_computer(AtComputer::Canva),
            ("catalog", _) => at_computer(AtComputer::Catalog),
            ("songbook", "remove") => at_computer(AtComputer::RemoveSongs),
            ("songbook", _) => at_computer(AtComputer::DownloadSongs),
            ("songs", "find") => at_computer(AtComputer::FindSongs),
            ("song", "import") => at_computer(AtComputer::ImportSongs),
            ("song", "export") => at_computer(AtComputer::ExportPack),
            ("media", "add") => at_computer(AtComputer::AddMedia),
            ("media", "samples") => at_computer(AtComputer::Samples),
            _ => Some(tf(
                "remote.refused.command",
                "The remote page can't use the command {command}.",
                &[("command", &quoted(&format!("{} {}", args[0], args.get(1).map_or("", String::as_str))))],
            )),
        };
    }
    match (first.as_str(), second.as_str()) {
        // The page is sent every change as it happens; a wait would hold a place on the app's
        // main thread for nothing.
        ("status", _) if args.iter().any(|w| w == "--wait") => Some(
            t("remote.refused.wait", "The remote page is sent each change as it happens; it doesn't wait for one.")
                .to_owned(),
        ),
        // The menu bar's items include Quit and the ones that open the computer's own windows.
        ("menu", _) if args.len() > 1 => at_computer(AtComputer::MenuBar),
        // Files and folders on the computer: reading them in, following them.
        ("audio", "add") => at_computer(AtComputer::AudioTracks),
        // A files output names a folder on the computer: added, changed, tried, paused and removed
        // at the computer only. The kind is always the word after `add` (only `osc` and `webhook`
        // are open), and an id always names its kind (`files-1`), as the handler reads them. A
        // refusal quotes two words: the third may be an address with a key in it.
        ("output", "add") => match crate::outputs::Kind::from_word(&word(2)) {
            Some(crate::outputs::Kind::Osc | crate::outputs::Kind::Webhook) => None,
            Some(crate::outputs::Kind::Files) => at_computer(AtComputer::OutputFiles),
            None => Some(tf(
                "remote.refused.command",
                "The remote page can't use the command {command}.",
                &[("command", &quoted(&args[..2].join(" ")))],
            )),
        },
        ("output", "set" | "remove" | "delete" | "pause" | "resume" | "test") => {
            match crate::outputs::kind_of_id(&word(2)) {
                Some(crate::outputs::Kind::Osc | crate::outputs::Kind::Webhook) => None,
                Some(crate::outputs::Kind::Files) => at_computer(AtComputer::OutputFiles),
                None => Some(tf(
                    "remote.refused.command",
                    "The remote page can't use the command {command}.",
                    &[("command", &quoted(&args[..2].join(" ")))],
                )),
            }
        }
        // A key's picture is a file on the computer, wherever in the words it is named.
        ("deck", "set") if args.iter().any(|w| w.eq_ignore_ascii_case("--picture")) => {
            at_computer(AtComputer::DeckPicture)
        }
        ("media-playlist", "follow") if !(args.len() == 4 && word(3) == "off") => at_computer(AtComputer::FollowFolder),
        ("bible", "install") if !(args.len() == 3 && offered_bible(&args[2])) => at_computer(AtComputer::BibleFile),
        // Tidying rewrites every song's file (after keeping a copy), and can read the folder the
        // songs were imported from: at the computer only, even to look at what it would do.
        ("library", "tidy") => at_computer(AtComputer::TidyLibrary),
        // A title, name or song given as one word (spaces and all) is never read as a file; more
        // words than that could end in one (`song new TITLE FILE.txt`, `prop new NAME PICTURE`,
        // `song text SONG FILE`).
        ("song", "text") if after(2) > 1 => Some(
            t(
                "remote.refused.one_word_song",
                "From the remote page, give the song as one word (quoted, spaces and all): song text “…”",
            )
            .to_owned(),
        ),
        // `song new`'s options (its words, theme, template, playlist) are read as the command
        // reads them, and only the title is left to be one word.
        ("song", "new") if !crate::one_step_cli::song_new_title_is_one_word(&args[2..]) => Some(tf(
            "remote.refused.one_word_name",
            "From the remote page, give the name as one word (quoted, spaces and all): {command} “…”",
            &[("command", &format!("{first} {second}"))],
        )),
        ("prop", "new") if after(2) > 1 => Some(tf(
            "remote.refused.one_word_name",
            "From the remote page, give the name as one word (quoted, spaces and all): {command} “…”",
            &[("command", &format!("{first} {second}"))],
        )),
        // A web page on a slide runs its own scripts in the computer's web view, on the
        // screens: put up at the computer only. Taking one off is open.
        ("slide", "web")
            if !args
                .last()
                .is_some_and(|word| word.eq_ignore_ascii_case("off") || word.eq_ignore_ascii_case("none")) =>
        {
            at_computer(AtComputer::WebPage)
        }
        // The same for a web page box made or given an address by `object`.
        ("object", "add" | "set") if crate::commands::objects::asks_for_a_web_page(args) => {
            at_computer(AtComputer::WebPage)
        }
        // NDI sends a screen to anyone on the network who asks, with no password: turned on at
        // the computer only.
        ("screen", "add" | "set")
            if args.iter().skip(2).any(|word| {
                let word = word.to_lowercase();
                word == "ndi" || word.starts_with("output=ndi")
            }) =>
        {
            at_computer(AtComputer::Ndi)
        }
        // Letting a device on the network show its screen is decided at the computer: a page
        // can't answer that question.
        ("notices", "answer") if args.iter().skip(3).any(|word| word.to_lowercase().starts_with("mirror:")) => Some(
            t(
                "remote.at_computer.mirror",
                "Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.",
            )
            .to_owned(),
        ),
        // Reading the saved sign-ins again may have macOS ask the person at the computer.
        ("notices", "answer") if args.iter().skip(3).any(|word| word.to_lowercase().starts_with("keychain:")) => Some(
            t(
                "remote.at_computer.keychain",
                "Reading the saved sign-ins again is done at the computer, where macOS may ask, not from the remote page.",
            )
            .to_owned(),
        ),
        // Whether this computer sends anonymous reports is decided at the computer too.
        ("notices", "answer") if args.iter().skip(3).any(|word| word.to_lowercase().starts_with("reports:")) => Some(
            t(
                "remote.at_computer.reports",
                "Anonymous reports are turned on or off at the computer, not from the remote page.",
            )
            .to_owned(),
        ),
        // The window's language is the operator's: a phone never changes it.
        ("settings", "set") if args.iter().skip(2).any(|word| word.to_lowercase().starts_with("language=")) => Some(
            t("remote.at_computer.language", "The app's language is chosen at the computer, not from the remote page.")
                .to_owned(),
        ),
        // Reading every song again from its file: one song at a time from a page. The command
        // reads what is left of the words, less `--now`, as the song's name: nothing, or "all",
        // reads them all (so `--now` alone, a blank word and "ALL" are refused too).
        ("song", "reload")
            if {
                let typed = args.iter().skip(2).filter(|w| *w != "--now").cloned().collect::<Vec<_>>().join(" ");
                typed.trim().is_empty() || typed.trim().eq_ignore_ascii_case("all")
            } =>
        {
            Some(
                t("remote.refused.reload_all", "From the remote page, name the song to read again: song reload SONG")
                    .to_owned(),
            )
        }
        _ => None,
    }
}

/// Whether a Bible's name is one SoftPresenter offers to download (`bibles` lists them).
fn offered_bible(typed: &str) -> bool {
    crate::bible::offered_named(typed).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::codes::Code;

    /// [`refusal_by_coded`]'s words alone.
    fn refusal_by(role: Role, via: Via, args: &[String]) -> Option<String> {
        refusal_by_coded(role, via, args).map(|(_, why)| why)
    }

    /// A room phone is kept narrow: the outputs and integrations parts are never sent to it, and
    /// every other role, Read among them, is sent every part.
    #[test]
    fn a_room_phone_alone_is_never_sent_the_outputs_or_integrations_parts() {
        for part in ROOM_WITHHELD_PARTS {
            assert!(!part_open(Role::Room, part), "{part}");
        }
        for role in [Role::Control, Role::Buttons, Role::Read, Role::Main] {
            for part in ["outputs", "integrations", "live", "now", "screens"] {
                assert!(part_open(role, part), "{role:?} {part}");
            }
        }
        for part in ["live", "now", "screens", "playlist", "timers"] {
            assert!(part_open(Role::Room, part), "{part}");
        }
    }

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    fn refused(line: &str) -> bool {
        refusal(Role::Control, &words(line)).is_some()
    }

    #[test]
    fn a_screens_voxlive_captions_are_switched_from_the_page_as_its_other_looks_are() {
        // As `screen set` takes any screen-look setting from the page.
        assert!(!refused("screen set Stream voxlive=off"));
        assert!(!refused("screen Stream voxlive off"));
        assert!(!refused("screen 2 voxlive on"));
        let one = vec!["screen".to_owned(), "Live Stream".to_owned(), "voxlive".to_owned(), "on".to_owned()];
        assert_eq!(refusal(Role::Control, &one), None);
        // The short way carries nothing more: a name holding another setting isn't the short way,
        // and is refused as a sub-command the page can't use; and what `screen set` would refuse
        // (sending over NDI) is refused through it too.
        assert!(refused("screen Front output=ndi:Church voxlive on"));
        assert!(refused("screen output=ndi:Church voxlive on"));
        assert!(refused("screen set Front output=ndi:Church voxlive=on"));
        assert_eq!(
            as_carried_out(&words("screen Stream voxlive off")),
            words("screen set Stream voxlive=off"),
            "weighed as the handler carries it out"
        );
    }

    #[test]
    fn reading_every_song_again_is_refused_however_it_is_worded() {
        let to_args = |list: &[&str]| list.iter().map(|w| (*w).to_owned()).collect::<Vec<String>>();
        for list in [
            &["song", "reload", ""][..],
            &["song", "reload", " "],
            &["song", "reload", "all"],
            &["song", "reload", " All "],
            &["song", "reload", "", "--now"],
            &["song", "reload", "--now", "ALL"],
            &["song", "reload", "--now", ""],
        ] {
            assert!(refusal(Role::Control, &to_args(list)).is_some(), "{list:?}");
        }
        for list in [
            &["song", "reload", "Amazing"][..],
            &["song", "reload", "--now", "Amazing"],
            &["song", "reload", "all", "the"],
        ] {
            assert!(refusal(Role::Control, &to_args(list)).is_none(), "{list:?}");
        }
    }

    /// Lines a Control page may send (`running_the_show_is_open`).
    const RUNNING_THE_SHOW: &[&str] = &[
        "status",
        "next",
        "next --aim 3 --rev 00ff",
        "go --aim 2 4",
        "go Amazing 3",
        "clear all",
        "playlist go 2 1",
        "playlist add Amazing",
        "timer start Walk",
        "message show Welcome",
        "slides item 2",
        "songs",
        "song new Title",
        "song new Title --words x --theme Hymns --playlist Sunday at 2",
        "song new Title --blank --template Words --playlist Sunday",
        "song text Amazing",
        "prop new Banner",
        "bible install ASV",
        "bible John 3:16 --show",
        "media-playlist follow Loop off",
        "slide web Amazing 2 off",
        "screen add audience Front on display Projector",
        "screen set Front output=window",
        "song reload Amazing",
        "settings set continuous=on",
        "settings set end_mark=on",
        "settings set end_look_size=120 church_languages=ru,en",
        "song loop Amazing on",
        "media next",
        "voxlive show 1",
        "notices",
        "notices seen",
        "notices clear",
        "notices answer 3 outside:reload",
        "menu",
        "voxlive",
        "canva sync",
        "canva stop",
        "catalog",
        "catalog search grace",
        "catalog list ru 0 20",
        "catalog add ru:song~1a2b3c4d --second en",
        "catalog newer",
        "catalog use-newer Amazing",
        "catalog keep-mine Amazing",
        "songbooks",
        "songbook",
        "undo",
        "audio loop on",
        "audio seek 1:23",
        "audio seek -15",
        "audio",
    ];

    /// Lines a Control page may not send (`files_keys_the_menu_and_waits_are_closed`).
    const FILES_KEYS_THE_MENU_AND_WAITS: &[&str] = &[
        "song import /etc/hosts",
        "song --library Hymns import /etc/hosts",
        "song --library Hymns --library none export Amazing --to /tmp/x.sppack",
        "song new Title --library Hymns /etc/hosts",
        "SONG IMPORT /etc/hosts",
        "song export Amazing --to /tmp/x.sppack",
        "song new Title /etc/hosts",
        "song new Two words",
        "song new Title --theme Hymns /etc/hosts",
        "song new Title --playlist Sunday at 2 /etc/hosts",
        "song text Amazing /etc/hosts",
        "prop new Banner /tmp/x.png",
        "media add /tmp/x.png",
        "media samples",
        "audio add /tmp/x.mp3",
        "media-playlist follow Loop /Users",
        "bible install /tmp/bible.xml",
        "bible install ASV --name x",
        "voxlive connect KEY",
        "voxlive disconnect --yes",
        "voxlive retry",
        "canva connect ID SECRET",
        "canva import",
        "canva disconnect --yes",
        "canva retry",
        "notices answer 3 keychain:try-again",
        "NOTICES ANSWER 3 Keychain:Try-Again",
        "remote certificate new",
        "update install",
        "update agree",
        "update agree off",
        "update cancel",
        "update daily on",
        "catalog download ru",
        "catalog check",
        "catalog remove ru --yes",
        "catalog sizes --ask",
        "catalog frobnicate",
        "songbook install pv3300",
        "SONGBOOK INSTALL pv3300",
        "songbook remove pv3300 --yes",
        "songbook frobnicate",
        "menu Quit",
        "menu Check for Updates…",
        "update",
        "update check",
        "UPDATE CHECK",
        "status --wait 5",
        "slide web Amazing 2 http://127.0.0.1:8080",
        "slide web Amazing 2 file:///etc/hosts",
        "slide web Amazing 2 https://example.org",
        "slide web Amazing 2 example.org",
        "screen add audience Stream on ndi Church",
        "screen set Front output=ndi:Church",
        "screen set Front OUTPUT=NDI:Church",
        "song reload",
        "song reload --now",
        "song reload all",
        "song reload ALL",
        "song reload --now all",
        "canva presentation https://www.canva.com/design/DAFxxxx/edit",
        "voxlive key",
        "song frobnicate x",
        "media import x",
        "settings reset",
        "settings set language=es",
        "notices answer 3 mirror:allow",
        "notices answer 3 MIRROR:deny",
        "notices answer 3 reports:keep",
        "notices answer 3 Reports:off",
        "reports",
        "reports off",
        "reports show",
        "settings set continuous=on LANGUAGE=en",
        "notices forget 3",
        "remote off",
        "remote password",
        "install-cli",
        "library tidy",
        "library tidy --apply",
        "LIBRARY Tidy --apply --keep-numbers",
        "library tidy --titles-from /Users",
        "mcp connect desktop",
        "mcp disconnect code",
        "mcp connect chatgpt --replace",
        "mcp status",
        "",
    ];

    #[test]
    fn running_the_show_is_open() {
        for line in RUNNING_THE_SHOW {
            assert!(!refused(line), "{line} should be open");
        }
    }

    #[test]
    fn files_keys_the_menu_and_waits_are_closed() {
        for line in FILES_KEYS_THE_MENU_AND_WAITS {
            assert!(refused(line), "{line} should be refused");
        }
    }

    /// `song --library NAME` is the one command whose handler takes words out and reads the
    /// rest again; the policy reads it the same way. A handler that starts doing so too must be
    /// mirrored in `as_carried_out`.
    #[test]
    fn the_only_handler_that_reads_its_words_again_is_mirrored() {
        let mut found = Vec::new();
        for (name, source) in [
            ("control.rs", include_str!("../control.rs")),
            ("make_cli.rs", include_str!("../make_cli.rs")),
            ("service_cli.rs", include_str!("../service_cli.rs")),
            ("show_cli.rs", include_str!("../show_cli.rs")),
            ("slide_cli.rs", include_str!("../slide_cli.rs")),
            ("screen_cli.rs", include_str!("../screen_cli.rs")),
            ("theme_cli.rs", include_str!("../theme_cli.rs")),
        ] {
            for line in source.lines().filter(|line| line.contains("self.ctl_") && line.contains("(&rest)")) {
                found.push(format!("{name}: {}", line.trim()));
            }
        }
        assert_eq!(found, ["control.rs: let result = self.ctl_song(&rest);"]);
        assert!(refusal(Role::Control, &words("song --library Hymns new Title")).is_none());
    }

    #[test]
    fn a_title_sent_as_one_word_is_never_a_file() {
        let args = vec!["song".to_owned(), "new".to_owned(), "Two words /etc/hosts".to_owned()];
        assert_eq!(refusal(Role::Control, &args), None);
    }

    /// Every command `control.rs` dispatches, by its first word, read from its source.
    fn commands_the_app_knows() -> Vec<String> {
        let source = include_str!("../control.rs");
        let from = source.find("let result = match word.as_str() {").expect("the command match");
        let to = from + source[from..].find("other => Err(").expect("the end of the match");
        let mut known = Vec::new();
        for line in source[from..to].lines() {
            let line = line.trim_start();
            if !line.starts_with('"') {
                continue;
            }
            let arm = line.split("=>").next().unwrap_or("");
            let arm = arm.split(" if ").next().unwrap_or("");
            for part in arm.split('|') {
                let word = part.trim().trim_matches('"');
                if !word.is_empty() && part.trim().starts_with('"') {
                    known.push(word.to_owned());
                }
            }
        }
        assert!(known.len() > 40, "found only {known:?}");
        known
    }

    /// Every command `control.rs` dispatches is either open or closed to the page, so a new
    /// one is refused until it is looked at here.
    #[test]
    fn every_command_the_app_knows_is_open_or_closed() {
        for word in commands_the_app_knows() {
            assert!(
                OPEN.contains(&word.as_str()) || CLOSED.contains(&word.as_str()),
                "{word} is neither open nor closed to the remote page"
            );
        }
    }

    #[test]
    fn song_reports_are_readable_by_control_only() {
        for line in ["songs report", "songs report --from 2026-11-01 --to 2026-11-30 --csv"] {
            let args = words(line);
            assert!(crate::control::only_reads(&args));
            assert_eq!(refusal(Role::Control, &args), None);
            assert!(refusal(Role::Buttons, &args).is_some());
        }
    }

    #[test]
    fn pages_may_read_and_set_live_values() {
        for role in [Role::Control, Role::Buttons] {
            let open = [
                "values",
                "value list",
                "VALUE SET Offering 20",
                "value set fundraiser.raised 15200",
                r#"value set-many {"fundraiser.raised":15200,"needs.current":2}"#,
                "value clear Offering",
                "value next needs",
                "value PREV needs",
                "value current needs 3",
            ];
            for line in open {
                assert_eq!(refusal(role, &words(line)), None, "{line}");
            }
            for line in ["value add Offering", "value edit Offering kind=number", "value remove Offering"] {
                assert_eq!(refusal(role, &words(line)).as_deref(), Some(AtComputer::LiveValues.words()), "{line}");
            }
            assert!(refusal(role, &words("value future")).is_some());
        }
    }

    /// A room phone reads the live values through `values`, and the sources, but no shape of
    /// `value`, `value list` among them (the owner's decision): the room's code is on its screen
    /// for anyone to scan.
    #[test]
    fn a_room_phone_reads_the_values_through_values_alone() {
        for line in ["values", "sources", "source", "source list"] {
            assert_eq!(refusal(Role::Room, &words(line)), None, "{line}");
        }
        for line in ["value list", "VALUE LIST", "value set Offering 20", "value next needs", "value clear Offering"] {
            assert!(refusal(Role::Room, &words(line)).is_some(), "{line}");
            assert_eq!(refusal(Role::Buttons, &words(line)), None, "{line} for a paired device");
        }
    }

    /// A page sees how the sources are doing; adding, changing, pausing or trying one (which
    /// reads any address or file it is given, and can hold a token) is the computer's alone.
    #[test]
    fn pages_may_list_sources_and_nothing_more() {
        for role in [Role::Control, Role::Buttons] {
            for line in ["sources", "source", "source list", "SOURCE LIST"] {
                assert_eq!(refusal(role, &words(line)), None, "{line}");
            }
            for line in [
                "source add feed file /etc/passwd",
                "source add feed fetch http://192.168.1.1/",
                "source add --json {}",
                "source edit feed --every 1",
                "source remove feed",
                "source delete feed",
                "source pause feed",
                "source resume feed",
                "source test feed",
                "source test feed fetch https://example.org/",
            ] {
                assert_eq!(refusal(role, &words(line)).as_deref(), Some(AtComputer::Sources.words()), "{line}");
            }
            assert!(refusal(role, &words("sources add feed file /etc/passwd")).is_some());
            assert!(refusal(role, &words("source future")).is_some());
        }
    }

    /// The admin's page (Control) sets up OSC and webhooks; a files output, which names a folder
    /// on the computer, is the computer's alone, however its words are written. A device paired
    /// to run the show and a room phone list them and nothing more.
    #[test]
    fn the_admin_sets_up_osc_and_webhooks_and_a_files_output_stays_at_the_computer() {
        for line in [
            "outputs",
            "output",
            "output list",
            "output add osc 192.168.1.20:8000 --rate 10",
            "OUTPUT ADD WEBHOOK https://hooks.example.org/x",
            "output set osc-1 rate=5",
            "output set webhook-2 secret=new",
            "output remove webhook-1",
            "output delete osc-3",
            "output pause OSC-1",
            "output resume webhook-1",
            "output test webhook-1",
        ] {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line}");
        }
        for line in [
            "output add files /srv/stream",
            "output add FILES /etc",
            "output set files-1 folder=/etc",
            "output remove files-1",
            "output delete FILES-2",
            "output pause files-1",
            "output resume files-1",
            "output test files-1",
        ] {
            assert_eq!(
                refusal(Role::Control, &words(line)).as_deref(),
                Some(AtComputer::OutputFiles.words()),
                "{line}"
            );
        }
        // A refusal never repeats the word where the kind or id goes: it may be an address.
        let refused = refusal(Role::Control, &words("output add https://hooks.example.org/KEY123")).unwrap_or_default();
        assert!(!refused.contains("hooks.example.org"), "{refused}");
        // Any other word where the kind or the id goes is refused, never let through.
        for line in [
            "output add file /etc",
            "output add folder /etc",
            "output add --paused files /etc",
            "output add",
            "output set /etc folder=/x",
            "output set",
            "output remove osc",
            "output frobnicate osc-1",
            "outputs list",
        ] {
            assert!(refusal(Role::Control, &words(line)).is_some(), "{line}");
        }
        for role in [Role::Buttons, Role::Room] {
            for line in ["outputs", "output", "output list"] {
                assert_eq!(refusal(role, &words(line)), None, "{line} for {role:?}");
            }
            for line in [
                "output add osc 192.168.1.20:8000",
                "output add webhook https://hooks.example.org/x",
                "output set osc-1 rate=5",
                "output remove webhook-1",
                "output pause osc-1",
                "output resume osc-1",
                "output test webhook-1",
            ] {
                assert!(refusal(role, &words(line)).is_some(), "{line} for {role:?}");
            }
        }
        assert!(refusal(Role::Main, &words("output list")).is_some());
    }

    /// The library's songs can be listed from a page; looking through the computer's folders
    /// for songs, and bringing them in, can't.
    #[test]
    fn songs_are_listed_from_a_page_but_never_looked_for_on_the_computer() {
        assert_eq!(refusal(Role::Control, &words("songs")), None);
        for asked in ["songs find", "songs find --in /tmp", "songs find --import 1", "songs FIND"] {
            let refused = refusal(Role::Control, &words(asked));
            assert_eq!(refused.as_deref(), Some(AtComputer::FindSongs.words()), "{asked}");
        }
    }

    /// Every sub-command `sp help` shows for the commands made of them is listed as open or
    /// closed, so a new one is looked at before a page can use it.
    #[test]
    fn every_sub_command_the_help_shows_is_open_or_closed() {
        let mut seen = 0;
        for line in crate::control::HELP.lines() {
            if !line.starts_with("  ") || line.starts_with("   ") {
                continue;
            }
            let shape = line.trim_start().split("   ").next().unwrap_or("");
            for one in shape.split(" | ") {
                let mut parts = one.split_whitespace();
                let (Some(first), second) = (parts.next(), parts.next()) else { continue };
                let Some((_, open)) = OPEN_SUBCOMMANDS.iter().find(|(word, _)| *word == first) else { continue };
                let sub = second.unwrap_or("");
                // A placeholder (SONG, N…) or an option isn't a sub-command.
                if sub.chars().any(|c| c.is_ascii_uppercase()) || sub.starts_with('[') || sub.starts_with('-') {
                    continue;
                }
                let sub = sub.split('|').next().unwrap_or("");
                let closed = CLOSED_SUBCOMMANDS.iter().find(|(word, _)| *word == first).map_or(&[][..], |(_, c)| *c);
                assert!(open.contains(&sub) || closed.contains(&sub), "{first} {sub} is neither open nor closed");
                seen += 1;
            }
        }
        assert!(seen >= 20, "only {seen} sub-commands seen");
        // Closed and open never overlap.
        for (word, closed) in CLOSED_SUBCOMMANDS {
            let open = OPEN_SUBCOMMANDS.iter().find(|(have, _)| have == word).map_or(&[][..], |(_, o)| *o);
            assert!(closed.iter().all(|sub| !open.contains(sub)), "{word}");
        }
    }

    /// Each command line `sp help` shows with a FILE, FOLDER or PICTURE in it is refused with
    /// a path in that place.
    #[test]
    fn every_help_line_that_names_a_file_is_refused() {
        let mut checked = 0;
        for line in crate::control::HELP.lines() {
            let shape = line.trim_start();
            if !line.starts_with("  ") || line.starts_with("   ") {
                continue;
            }
            let shape = shape.split("   ").next().unwrap_or("");
            for one in shape.split(" | ") {
                if !(one.contains("FILE") || one.contains("FOLDER") || one.contains("PICTURE")) {
                    continue;
                }
                let filled: Vec<String> = one
                    .split_whitespace()
                    .filter(|w| !w.starts_with('['))
                    .map(|w| match w.trim_end_matches(['…', ']']) {
                        w if w.contains("FILE") || w.contains("FOLDER") => "/etc/hosts".to_owned(),
                        "PICTURE" => "/tmp/x.png".to_owned(),
                        "SONG" | "TITLE" | "NAME" => "Amazing".to_owned(),
                        "N" => "2".to_owned(),
                        w if w.contains('|') => w.split('|').next().unwrap_or(w).to_owned(),
                        w => w.to_owned(),
                    })
                    .collect();
                // `song new TITLE [FILE.txt]` and the like: the file is in brackets, so add it.
                let mut filled = filled;
                if !filled.iter().any(|w| w.starts_with('/')) {
                    filled.push("/etc/hosts".to_owned());
                }
                checked += 1;
                assert!(refusal(Role::Control, &filled).is_some(), "{filled:?} (from \u{201c}{one}\u{201d}) is open");
            }
        }
        assert!(checked >= 6, "only {checked} help lines name a file");
    }

    #[test]
    fn a_refusal_is_said_in_the_windows_language_and_given_back_in_english_for_the_log() {
        use crate::i18n::{Language, english_of, with_language};
        let menu = words("menu Quit");
        let english = with_language(Language::English, || refusal(Role::Control, &menu)).unwrap();
        assert_eq!(english, "Choosing from the menu bar is done at the computer, not from the remote page.");
        let spanish = with_language(Language::Spanish, || refusal(Role::Control, &menu)).unwrap();
        assert_eq!(spanish, "Elegir en la barra de menús se hace en el ordenador, no desde la página remota.");
        assert_eq!(english_of(&spanish), english);
        let unknown = with_language(Language::Spanish, || refusal(Role::Control, &words("frobnicate now"))).unwrap();
        assert_eq!(unknown, "La página remota no puede usar el comando “frobnicate”.");
        let sub = with_language(Language::English, || refusal(Role::Control, &words("song frob x"))).unwrap();
        assert_eq!(sub, "The remote page can't use the command “song frob”.");
        let one_word = with_language(Language::Spanish, || refusal(Role::Control, &words("prop new Big Banner")));
        assert_eq!(
            one_word.as_deref(),
            Some(
                "Desde la página remota, da el nombre como una sola palabra (entre comillas, con espacios y todo): prop new “…”"
            )
        );
        // Every reason a page is sent to the computer has its own Spanish sentence.
        let all = [
            AtComputer::MenuBar,
            AtComputer::AudioTracks,
            AtComputer::FollowFolder,
            AtComputer::BibleFile,
            AtComputer::WebPage,
            AtComputer::Ndi,
            AtComputer::VoxLive,
            AtComputer::Canva,
            AtComputer::Catalog,
            AtComputer::DownloadSongs,
            AtComputer::CheckNewer,
            AtComputer::RemoveSongs,
            AtComputer::ImportSongs,
            AtComputer::ExportPack,
            AtComputer::AddMedia,
            AtComputer::Samples,
            AtComputer::SongWordsFile,
            AtComputer::FindSongs,
            AtComputer::DeckPicture,
        ];
        for what in all {
            let (english, spanish) =
                (with_language(Language::English, || what.words()), with_language(Language::Spanish, || what.words()));
            assert_ne!(english, spanish, "{what:?}");
            assert!(spanish.ends_with("no desde la página remota."), "{what:?}: {spanish}");
        }
    }

    fn buttons(line: &str) -> Option<String> {
        refusal(Role::Buttons, &words(line))
    }

    /// The window's own show moves made commands are open to the admin and a device paired to run
    /// the show, and to no room phone.
    #[test]
    fn the_windows_show_moves_go_to_control_and_buttons_and_no_room_phone() {
        let moves = [
            "words hide",
            "words show",
            "WORDS Hide",
            "pick",
            "pick 3",
            "pick next",
            "pick previous",
            "show-picked",
            "video level",
            "video level 80",
            "video play --layer announcements",
            "video pause --layer announcements",
            "video restart --layer media",
            "video seek 30 --layer announcements",
            "video mute on --layer announcements",
        ];
        for line in moves {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line}");
            assert_eq!(refusal(Role::Buttons, &words(line)), None, "{line} for a paired device");
            assert!(refusal(Role::Room, &words(line)).is_some(), "{line} is open to a room phone");
        }
        // What a room phone has of the video stays as it was; a video's end, kept with its item,
        // stays the admin's on either layer.
        for line in ["video play", "video pause", "video seek 30", "video mute on"] {
            assert_eq!(refusal(Role::Room, &words(line)), None, "{line}");
        }
        for line in
            ["words frobnicate", "words", "pick slide", "show-picked now", "video loop on --layer announcements"]
        {
            assert!(refusal(Role::Buttons, &words(line)).is_some(), "{line} for a paired device");
        }
        assert!(refusal(Role::Control, &words("words frobnicate")).is_some());
        // An NDI item's sound is kept with it, but the Announcements layer's video is never it.
        assert!(refusal_on_screen(Role::Buttons, &words("video mute on"), true).is_some());
        assert_eq!(refusal_on_screen(Role::Buttons, &words("video mute on --layer announcements"), true), None);
    }

    /// The video inputs: a page with Control lists them and makes and changes the bin's input
    /// tiles; a device paired to run the show only lists them; a room phone and a program paired
    /// to read get none of it.
    #[test]
    fn the_video_inputs_are_listed_by_control_and_buttons_and_their_tiles_changed_by_control() {
        let changes = [
            "media input add 2",
            "media input set Camera to \"STREAM-PC (Camera 2)\"",
            "media input rename Camera to Pulpit",
            "media input mute Pulpit on",
        ];
        for line in changes {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line}");
            assert!(refusal(Role::Buttons, &words(line)).is_some(), "{line} for a paired device");
            assert!(refusal(Role::Room, &words(line)).is_some(), "{line} for a room phone");
            assert!(refusal(Role::Read, &words(line)).is_some(), "{line} for a program paired to read");
        }
        assert_eq!(refusal(Role::Control, &words("inputs")), None);
        assert_eq!(refusal(Role::Buttons, &words("inputs")), None, "a paired device lists them");
        assert!(refusal(Role::Room, &words("inputs")).is_some(), "a room phone doesn't");
        assert!(refusal(Role::Read, &words("inputs")).is_some(), "nor a program paired to read");
        assert!(refusal(Role::Buttons, &words("inputs --json")).is_some(), "bare, as the other lists");
        // Showing an input tile stays as it was for each.
        assert_eq!(refusal(Role::Room, &words("media show Camera")), None);
        assert_eq!(refusal(Role::Buttons, &words("media show Camera")), None);
    }

    /// The show keys (Settings › Keys): a page with Control reads and sets them as it does the
    /// settings; a device paired to run the show only reads them; a room phone and a program
    /// paired to read get none of it.
    #[test]
    fn the_show_keys_are_set_by_control_read_by_buttons_and_no_room_phone() {
        let sets = [
            "keys set esc clear_slide",
            "keys set space next",
            "keys add b",
            "keys remove b",
            "keys reset",
            "keys layout alternative",
            "keys click double",
        ];
        for line in sets {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line}");
            assert!(refusal(Role::Buttons, &words(line)).is_some(), "{line} for a paired device");
            assert!(refusal(Role::Room, &words(line)).is_some(), "{line} for a room phone");
            assert!(refusal(Role::Read, &words(line)).is_some(), "{line} for a program paired to read");
        }
        assert_eq!(refusal(Role::Control, &words("keys")), None);
        assert_eq!(refusal(Role::Buttons, &words("KEYS")), None, "a paired device reads them");
        assert!(refusal(Role::Room, &words("keys")).is_some(), "a room phone doesn't");
        assert!(refusal(Role::Read, &words("keys")).is_some(), "nor a program paired to read");
        assert!(refusal(Role::Control, &words("keys frobnicate")).is_some());
    }

    /// The sound desk and the video switcher: a paired device (a Stream Deck or Companion, in
    /// the Buttons role) mutes and unmutes channels and reads how the desk stands, and so does a
    /// page; connecting to either, what may be sent, the rules, levels, scenes and soft keys
    /// are at the computer for every role.
    #[test]
    fn a_paired_device_mutes_and_unmutes_and_nothing_else_of_the_desk() {
        let open = [
            "mixer",
            "mixer status",
            "mixer mute 1",
            "mixer unmute 1",
            "mixer mute 1 2 3 4 5 6",
            "mixer UNMUTE ch1 st1",
        ];
        for line in open {
            for role in [Role::Buttons, Role::Control] {
                assert_eq!(refusal(role, &words(line)), None, "{line} for {role:?}");
            }
            // A phone joined by the room's code mutes nothing and is told why.
            let told = refusal(Role::Room, &words(line)).unwrap_or_default();
            assert!(told.contains("joined to the room") && told.contains("mixer"), "{line} for Room: {told}");
        }
        let closed = [
            "mixer connect 192.168.1.20",
            "mixer connect",
            "mixer disconnect --yes",
            "mixer toggle 1",
            "mixer level 1 0",
            "mixer level main up",
            "mixer pan 1 main left",
            "mixer softkey 1",
            "mixer scene 3 --yes",
            "mixer allow mutes on",
            "mixer allow scenes on",
            "mixer ceiling",
            "mixer ceiling -6",
            "mixer automation on",
            "mixer automations off",
            "mixer follow",
            "mixer follow 1 unmute 1 mute 2 3",
            "mixer follow clear",
            "mixer name 1 Pastor",
            "mixer help",
            "mixer anything",
            "atem",
            "atem status",
            "atem connect 192.168.10.240",
            "atem on",
            "atem off",
            "atem disconnect",
            "atem check",
            "atem allow all",
            "atem cut",
            "atem stream start",
            "atem keyer fill 7 key 8",
        ];
        for line in closed {
            for role in [Role::Buttons, Role::Control, Role::Room, Role::Main] {
                assert!(refusal(role, &words(line)).is_some(), "{line} for {role:?}");
            }
        }
        // The attached main desk drives the screens and nothing else.
        assert!(refusal(Role::Main, &words("mixer mute 1")).is_some());
    }

    /// A Stream Deck plugged into the computer, from a page: a device paired to run the show
    /// (Companion, in the Buttons role) reads its keys and turns its page; setting a key,
    /// emptying one and the brightness need Control; a key's picture (a file on the computer)
    /// and which decks are used or left alone are at the computer for every role; a room phone
    /// gets none of it.
    #[test]
    fn a_decks_page_is_turned_by_buttons_and_its_keys_are_set_by_control() {
        for line in ["deck", "deck list", "deck page next", "deck page 2", "DECK PAGE previous", "deck page Stream"] {
            for role in [Role::Buttons, Role::Control] {
                assert_eq!(refusal(role, &words(line)), None, "{line} for {role:?}");
            }
            let told = refusal(Role::Room, &words(line)).unwrap_or_default();
            assert!(told.contains("joined to the room") && told.to_lowercase().contains("deck"), "{line}: {told}");
        }
        let kept = [
            "deck set 1 9 Lower --color #112233 --do prop show Logo --when-on prop hide Logo",
            "deck set 2 1 Next --do next",
            "deck clear 1 9",
            "deck clear",
            "deck brightness 40",
        ];
        for line in kept {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line}");
            let told = buttons(line).unwrap_or_default();
            assert!(told.contains("editing allowed"), "{line} for Buttons: {told}");
            assert!(refusal(Role::Room, &words(line)).is_some(), "{line} for Room");
        }
        let at_the_computer = [
            "deck set 1 9 Logo --picture /etc/hosts",
            "deck set 1 9 Logo --do next --PICTURE logo.png",
            "deck on",
            "deck off PRETEND",
            "deck ON A1",
            "deck anything",
        ];
        for line in at_the_computer {
            for role in [Role::Buttons, Role::Control, Role::Room, Role::Main] {
                assert!(refusal(role, &words(line)).is_some(), "{line} for {role:?}");
            }
        }
        let picture = refusal(Role::Control, &words("deck set 1 9 Logo --picture /etc/hosts"));
        assert_eq!(picture.as_deref(), Some(AtComputer::DeckPicture.words()));
    }

    /// What a device paired to run the show sends to run it, and to see what is going on.
    const BUTTONS_RUN: &[&str] = &[
        "next",
        "previous --aim 3 --rev r",
        "go \"River Song\" 2",
        "playlist go 3 2",
        "playlist open 1",
        "playlist open 1 --rev 0123456789abcdef",
        "group chorus",
        "clear all",
        "clear media",
        "bible John 3:16 --show",
        "media show 2",
        "media next",
        "video pause",
        "video seek 10",
        "video mute on",
        "audio play",
        "audio volume 50",
        "message show Parking",
        "message hide",
        "prop show Logo",
        "prop hide Logo",
        "timer start Sermon",
        "timer reset Sermon",
        "macro run Opening",
        "audience off",
        "stage on",
        "stage message hello",
        "test bars",
        "continuous on",
        "announce stop",
        // `version Offering` is no command (the handler answers with its usage): a version is
        // switched on with `version use`, and off again.
        "version use Offering",
        "version off",
        "media-playlist play Walk-in",
        "status",
        "songs",
        "slides item 3",
        "playlist 2",
        "macros",
        "timers",
        // The shapes this policy tells apart by their words.
        "playlist",
        "slide item 2 1",
        "slide 3 1",
        "library 2",
        "library open all",
        "bible John 3:16",
        "bible text John 3:16",
        "bible search grace",
        "bible search grace",
        "bible history",
        "song info Amazing",
        "song text Amazing",
        "song arrangements Amazing",
        "voxlive look 1",
        "voxlive show 1",
        "audio shuffle on",
        "audio crossfade 4",
        "stage layouts",
        "stage layout Stage Lyrics",
        "stage objects Lyrics",
        "select Amazing",
        "view bible",
        "version keep on",
        "theme templates Main",
        "catalog search grace",
        "canva",
        "settings",
        "notices",
        "menu",
    ];

    /// What only a device paired with editing allowed sends: each makes, deletes, renames,
    /// moves, edits or sets something kept.
    const BUTTONS_KEEP: &[&str] = &[
        "song delete X --yes",
        "song new X",
        "song rename X Y",
        "slide style X 1 1 weight=bold",
        "playlist add X",
        "playlist remove 2",
        "playlist new Y",
        "playlist delete Y --yes",
        "macro new M",
        "macro add M clear all",
        "macro delete M",
        "message new N",
        "message set N text=hi",
        "prop new P",
        "timer new T countdown 5",
        "timer delete T",
        "theme new Christmas",
        "screen set S output=window",
        "settings set continuous=on",
        "media delete 2 --yes",
        "media set 2 loop=on",
        "video loop on",
        "bible rows KJV",
        "bible options verses=off",
        "stage frame L 1 x=1",
        "stage picture L off",
        "object build prop P Sun in dissolve",
        "theme template add Classic",
        "theme template delete Classic Lyrics",
        "stage layout new Band",
        "stage layout delete Band",
        "stage layout move Band up",
        "prop rename P to Q",
        "prop set P clears=10",
        "undo",
        "redo",
        "notices clear",
        // The shapes this policy tells apart by their words.
        "SONG DELETE X --yes",
        "song --library Hymns delete X --yes",
        "bible John 3:16 --add",
        "bible John 3:16 --show --add to Sunday",
        "bible John 3:16 --ADD",
        "bible view slides",
        "bible language en",
        "message show --text Parking is full",
        "song info Amazing artist=Someone",
        "voxlive look 1 size=40",
        "canva sync",
        "canva divider 3",
        "notices seen",
        "notices answer 3 outside:reload",
        "song reload Amazing",
        "song keep Amazing",
        "song arrangement Amazing use Chorus",
        "library new Hymns",
        "library add Amazing to Hymns",
        "slide text Amazing 1 Hello",
        "slide delete Amazing 1",
        "playlist item 1 show-with Offering",
        "playlist move 1 to 2",
        "playlist move 1 2",
        "library move 1 down",
        "catalog add ru:song~1a2b",
        "catalog use-newer Amazing",
        "audio playlist new Walk-in",
        "audio playlist use Walk-in",
        "audio playlist rename Walk-in to Prelude",
        "audio track move Prelude to 1",
        "audio track rename Prelude to Organ",
        "audio track remove Prelude",
        "song words Amazing x",
        "slide add Amazing --blank",
        "slide add Amazing after 1 --media Welcome",
        "song new Hymn --playlist Sunday at 1",
        "media-playlist new Loop",
        "theme main Christmas",
        "version add Offering to Main",
        "macro startup Opening on",
        // Edit Words opened again puts the song's words in place of what the operator has
        // typed there and not yet finished with Done.
        "view words",
        "view words Amazing",
        "view reflow",
    ];

    #[test]
    fn buttons_run_the_show() {
        for line in BUTTONS_RUN {
            assert_eq!(buttons(line), None, "{line} should be open to Buttons");
        }
    }

    #[test]
    fn buttons_never_make_change_or_delete_what_is_kept() {
        use crate::i18n::{Language, english_of, with_language};
        for line in BUTTONS_KEEP {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line} should be open to Control");
            let refused = with_language(Language::English, || buttons(line)).unwrap_or_default();
            assert!(
                refused.starts_with("A device paired to run the show can't use \u{201c}")
                    && refused.ends_with("\u{201d}; pair it again with editing allowed."),
                "{line}: {refused:?}"
            );
        }
        let english = |line| with_language(Language::English, || buttons(line));
        assert_eq!(
            english("undo").as_deref(),
            Some("A device paired to run the show can't use \u{201c}undo\u{201d}; pair it again with editing allowed.")
        );
        assert_eq!(
            english("song delete X --yes").as_deref(),
            Some(
                "A device paired to run the show can't use \u{201c}song delete\u{201d}; pair it again with editing allowed."
            )
        );
        assert_eq!(
            english("bible John 3:16 --add to Sunday").as_deref(),
            Some(
                "A device paired to run the show can't use \u{201c}bible John 3:16 --add\u{201d}; pair it again with \
                 editing allowed."
            )
        );
        assert_eq!(
            english("Video LOOP off").as_deref(),
            Some(
                "A device paired to run the show can't use \u{201c}Video LOOP\u{201d}; pair it again with editing allowed."
            )
        );
        // Said in the window's language, and given back in English for the log.
        let spanish = with_language(Language::Spanish, || buttons("undo")).unwrap();
        assert_ne!(spanish, english("undo").unwrap());
        assert_eq!(english_of(&spanish), english("undo").unwrap());
    }

    /// The sound of an NDI item on screen is kept with the item, so `video mute` is refused to
    /// Buttons then, however it is typed; a video's sound is kept nowhere, and Control keeps both.
    #[test]
    fn buttons_may_mute_a_video_but_not_an_ndi_item_on_screen() {
        use crate::i18n::{Language, with_language};
        let on_screen = |role, line: &str, ndi| {
            with_language(Language::English, || {
                refusal(role, &words(line)).or_else(|| refusal_on_screen(role, &words(line), ndi))
            })
        };
        for line in ["video mute on", "video mute off", "VIDEO Mute on", "video mute"] {
            assert_eq!(on_screen(Role::Buttons, line, false), None, "{line}: a video's sound");
            assert_eq!(on_screen(Role::Control, line, true), None, "{line}: Control");
            let refused = on_screen(Role::Buttons, line, true).unwrap_or_default();
            let typed = line.split(' ').take(2).collect::<Vec<_>>().join(" ");
            assert_eq!(
                refused,
                format!(
                    "A device paired to run the show can't use \u{201c}{typed}\u{201d}; pair it again with editing allowed."
                )
            );
        }
        // What isn't the NDI item's sound runs the show as before, with an NDI item on screen.
        for line in ["video pause", "video seek 10", "next", "media show 2", "clear media", "audio play"] {
            assert_eq!(on_screen(Role::Buttons, line, true), None, "{line}");
        }
    }

    /// A name typed after `playlist`, `slide` or `library` could be one of the words that make,
    /// change or delete one, so Buttons gives them by number.
    #[test]
    fn buttons_give_a_playlist_a_slide_or_a_library_by_number() {
        for line in ["playlist Sunday", "slide Amazing 1", "library Hymns", "playlist 2a", "version Offering"] {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line} should be open to Control");
            assert!(buttons(line).is_some(), "{line} should be refused to Buttons");
        }
    }

    /// A command with a set of words of its own lists them for Buttons, so a word it doesn't
    /// know yet (a sub-command added later) is refused to Buttons, though Control lets it
    /// through to the handler; any word is open only after a free name, words or an option.
    #[test]
    fn a_word_a_command_doesnt_know_yet_stays_closed_to_buttons() {
        for line in [
            "video frobnicate",
            "test frobnicate",
            "clear frobnicate",
            "view frobnicate",
            "audience frobnicate",
            "identify frobnicate",
            "continuous frobnicate",
            "next frobnicate",
            "first frobnicate",
            "timers frobnicate",
            "job frobnicate",
        ] {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line} should reach the handler from Control");
            assert!(buttons(line).is_some(), "{line} should be refused to Buttons");
        }
        let any: Vec<&str> =
            BUTTONS_OPEN.iter().filter(|(_, open)| open.contains(&"*")).map(|(word, _)| *word).collect();
        assert_eq!(any, ["help", "status", "slides", "go", "select", "announce", "search", "group", "hotkey"]);
    }

    #[test]
    fn buttons_is_never_more_than_control() {
        let lists = [RUNNING_THE_SHOW, FILES_KEYS_THE_MENU_AND_WAITS, BUTTONS_RUN, BUTTONS_KEEP];
        let mut seen = 0;
        for line in lists.into_iter().flatten() {
            if let Some(control) = refusal(Role::Control, &words(line)) {
                assert_eq!(buttons(line), Some(control), "{line} is refused to Control, so to Buttons");
                seen += 1;
            }
        }
        assert!(seen > 70, "only {seen} lines refused to Control");
    }

    /// Every command open to Control is open or closed to Buttons, as every command the app knows
    /// is to Control, so a new one is looked at for Buttons too.
    #[test]
    fn every_open_command_is_open_or_closed_to_buttons() {
        for word in OPEN {
            let open = BUTTONS_OPEN.iter().any(|(have, _)| have == word);
            let closed = BUTTONS_CLOSED.contains(word);
            assert!(open || closed, "{word} is neither open nor closed to Buttons");
            assert!(!(open && closed), "{word} is both open and closed to Buttons");
        }
        for (word, _) in BUTTONS_OPEN {
            assert!(OPEN.contains(word), "{word} is open to Buttons but not to Control");
        }
        for word in BUTTONS_CLOSED {
            assert!(OPEN.contains(word), "{word} is closed to Buttons but isn't open to Control");
        }
    }

    /// `bible`'s own words are read from its handler: a word after `bible` that isn't one of
    /// them is a passage to look up, open to Buttons, so a new one is looked at before then.
    #[test]
    fn bibles_own_words_are_the_ones_the_policy_knows() {
        let source = include_str!("../theme_cli.rs");
        let from = source.find("fn ctl_bible_more(").expect("ctl_bible_more");
        let to = from + source[from..].find("_ => return None").expect("the end of its match");
        let mut known: Vec<&str> = Vec::new();
        for line in source[from..to].lines() {
            let line = line.trim_start();
            if !line.starts_with('"') {
                continue;
            }
            let arm = line.split("=>").next().unwrap_or("");
            known.extend(arm.split('|').map(|part| part.trim().trim_matches('"')));
        }
        known.sort_unstable();
        let mut listed = BIBLE_SUBCOMMANDS.to_vec();
        listed.sort_unstable();
        assert_eq!(known, listed);
    }

    /// The words a function of the app's source tells apart, read from its source: each string
    /// it matches a word on (`"x" =>`, `"x" | "y"`) or compares one with (`Some("x")`, `== "x"`,
    /// `eq_ignore_ascii_case("x")`, `starts_with("x")`…). Its body runs from `fn NAME(` to the
    /// first line that closes it at the indent the `fn` is at, as `cargo fmt` lays it out.
    fn words_told_apart(source: &str, function: &str) -> Vec<String> {
        const COMPARED: [&str; 8] =
            ["Some(", "==", "!=", "eq_ignore_ascii_case(", "starts_with(", "strip_prefix(", "contains(", "matches!("];
        let from = source.find(&format!("fn {function}(")).unwrap_or_else(|| panic!("fn {function}"));
        let line = &source[source[..from].rfind('\n').map_or(0, |at| at + 1)..from];
        let indent = &line[..line.len() - line.trim_start().len()];
        let to = from + source[from..].find(&format!("\n{indent}}}\n")).unwrap_or_else(|| panic!("{function}'s end"));
        let body = &source[from..to];
        let bytes = body.as_bytes();
        let mut words = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            // A string starts at a quote that isn't itself a character ('"').
            if bytes[at] != b'"' || (at > 0 && bytes[at - 1] == b'\'') {
                at += 1;
                continue;
            }
            let mut end = at + 1;
            while end < bytes.len() && bytes[end] != b'"' {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            let end = end.min(bytes.len() - 1);
            let before = body[..at].trim_end();
            let after = body[end + 1..].trim_start();
            let starts_line = body[..at].rsplit('\n').next().is_some_and(|line| line.trim().is_empty());
            let compared = COMPARED.iter().any(|with| before.ends_with(with));
            let arm = (starts_line || before.ends_with('|'))
                && (after.starts_with("=>") || after.starts_with('|') || after.starts_with("if "));
            if compared || arm {
                words.push(body[at + 1..end].to_owned());
            }
            at = end + 1;
        }
        words.sort_unstable();
        words.dedup();
        words
    }

    /// The arms of `control`'s match that take a command's first word, as the source has them,
    /// a line each and their comments left out.
    fn control_arms(source: &str, word: &str) -> Vec<String> {
        const ARM: &str = "            ";
        let from = source.find("pub(crate) fn control(").expect("fn control");
        let to = from + source[from..].find("\n    }\n").expect("control's end");
        let lines: Vec<&str> = source[from..to].lines().collect();
        let starts_arm = |line: &str| {
            line.strip_prefix(ARM).is_some_and(|rest| rest.starts_with('"') || rest.starts_with("other =>"))
        };
        let mut arms = Vec::new();
        for (at, line) in lines.iter().enumerate().filter(|(_, line)| starts_arm(line)) {
            let pattern = line.trim().split("=>").next().unwrap_or("").split(" if ").next().unwrap_or("");
            if !pattern.split('|').any(|one| one.trim().trim_matches('"') == word) {
                continue;
            }
            let rest = lines[at + 1..].iter().take_while(|more| !starts_arm(more) && more.trim() != "};");
            let kept = rest.map(|more| more.trim()).filter(|more| !more.starts_with("//"));
            arms.push(std::iter::once(line.trim()).chain(kept).collect::<Vec<_>>().join("\n"));
        }
        arms
    }

    /// The commands open to Buttons with any words after them (`"*"`) have what their handlers
    /// tell apart pinned here from the source: the one arm of `control` that takes each, and
    /// the words compared by that arm and by each function it hands the words to. A shape added
    /// to one of them later (a word after it that makes, changes or deletes something, a guard
    /// that sends some of its words elsewhere) fails this test, and is looked at for Buttons,
    /// instead of being open to it unseen.
    #[test]
    fn what_the_commands_open_to_any_words_tell_apart_is_pinned() {
        let control = include_str!("../control.rs");
        let arms: [(&str, &str); 9] = [
            ("help", r#""" | "help" => Ok(Reply::done(HELP.trim_end())),"#),
            (
                "status",
                "\"status\" => match wait_for(args) {\nNone => Ok(self.ctl_status()),\nSome(Err(usage)) => \
                 Err(usage),\nSome(Ok((_, since))) => Ok(with_changes(self.ctl_status(), since.as_deref())),\n},",
            ),
            ("slides", r#""slides" => self.ctl_slides(args),"#),
            (
                "go",
                "\"go\" => match aim_words(args.get(1..).unwrap_or_default()) {\nOk((words, Some(aim))) => \
                 self.aimed_item(&aim).and_then(|item| self.go_aimed(item, &words)),\nOk((_, None)) => \
                 self.ctl_go(args),\nErr(usage) => Err(usage),\n},",
            ),
            ("select", r#""select" => self.ctl_select(&rest(args, 1)),"#),
            ("announce", r#""announce" => self.ctl_announce(args),"#),
            ("search", r#""search" => self.ctl_search(&rest(args, 1)),"#),
            ("group", r#""group" => self.ctl_group(args),"#),
            ("hotkey", r#""hotkey" => self.ctl_hotkey(args),"#),
        ];
        let any: Vec<&str> =
            BUTTONS_OPEN.iter().filter(|(_, open)| open.contains(&"*")).map(|(word, _)| *word).collect();
        assert_eq!(any, arms.map(|(word, _)| word), "a command open to any words is pinned here");
        let mut unpinned = Vec::new();
        for (word, pinned) in arms {
            let found = control_arms(control, word);
            if found != [pinned] {
                unpinned.push(format!("control's arms for {word}: {found:#?}"));
            }
        }
        let sources = [
            ("control.rs", control),
            ("show_cli.rs", include_str!("../show_cli.rs")),
            ("service_cli.rs", include_str!("../service_cli.rs")),
            ("slide_cli.rs", include_str!("../slide_cli.rs")),
        ];
        let told: &[(&str, &str, &[&str])] = &[
            ("control.rs", "wait_for", &["--", "--since", "--wait", "status"]),
            ("control.rs", "with_changes", &[]),
            ("control.rs", "aim_words", &["--aim", "--rev"]),
            ("control.rs", "aimed_item", &[]),
            ("control.rs", "go_aimed", &[]),
            ("control.rs", "ctl_go", &[]),
            ("control.rs", "ctl_select", &[]),
            ("control.rs", "ctl_announce", &["media", "media-playlist", "stop"]),
            ("control.rs", "find_media", &[]),
            ("control.rs", "find_song", &[]),
            ("control.rs", "find_song_as_is", &[]),
            ("show_cli.rs", "ctl_group", &["in"]),
            ("show_cli.rs", "ctl_hotkey", &[]),
            ("service_cli.rs", "ctl_search", &[]),
            // `song` is the fact left out of each slide's facts, not a word typed.
            ("slide_cli.rs", "ctl_slides", &["--full", "--json", "song"]),
            ("slide_cli.rs", "item_words", &["in", "item"]),
            ("slide_cli.rs", "read_song", &[]),
            ("slide_cli.rs", "read_item", &[]),
            ("slide_cli.rs", "slide_facts", &[]),
        ];
        for (file, function, pinned) in told {
            let source = sources.iter().find(|(name, _)| name == file).map(|(_, source)| *source).expect("read");
            let found = words_told_apart(source, function);
            if found != *pinned {
                unpinned.push(format!("{file} {function} tells apart {found:?}, not {pinned:?}"));
            }
        }
        // These take the app as it is (`&self`), so they read and change nothing.
        for (file, signature) in [
            ("control.rs", "pub(crate) fn ctl_status(&self) -> Reply {"),
            ("service_cli.rs", "pub(crate) fn ctl_search(&self, typed: &str) -> Result<Reply, String> {"),
            ("slide_cli.rs", "fn slide_facts(&self, read: &Read, index: usize)"),
        ] {
            if !sources.iter().any(|(name, source)| *name == file && source.contains(signature)) {
                unpinned.push(format!("{file} no longer has {signature}"));
            }
        }
        assert!(unpinned.is_empty(), "look at these for Buttons, then pin them:\n{}", unpinned.join("\n"));
    }

    fn room(line: &str) -> Option<String> {
        refusal(Role::Room, &words(line))
    }

    /// What a room phone sends: the show and everything in it, as Control does.
    const ROOM_RUN: &[&str] = &[
        // What is going on, and finding a song or a passage.
        "status",
        "songs",
        "search grace",
        "slides",
        "slides Amazing",
        "slides item 3",
        "playlists",
        "playlist",
        "playlist 2",
        "playlist Sunday",
        "playlist list",
        "libraries",
        "library 2",
        "library open all",
        "screens",
        "displays",
        "decklink",
        "settings",
        "groups",
        "help",
        "menu",
        "job 3",
        "notices",
        "catalog search grace",
        "songbooks",
        // Running the show.
        "next",
        "next --aim 3 --rev r",
        // Live values and sources, listed.
        "values",
        "sources",
        "source list",
        "previous",
        "back",
        "first",
        "last",
        "go \"River Song\" 2",
        "go --aim 2 1",
        "select Amazing",
        "group chorus",
        "hotkey A",
        "playlist go 3 2",
        "playlist open 2 --rev r",
        "bible John 3:16 --show",
        "bible text John 3:16",
        "bible search grace",
        "bible search grace",
        "bible history",
        "continuous on",
        "view bible",
        // Every layer, by itself or all at once.
        "clear",
        "clear all",
        "clear slide",
        "clear media",
        "clear props",
        "clear messages",
        "clear audio",
        "clear announcements",
        // Media and the sound.
        "media show 2",
        "media next",
        "media-playlist play Walk-in",
        "video pause",
        "video mute on",
        "video loop on",
        "video end next",
        "audio play",
        "audio volume 50",
        "audio shuffle on",
        "announce media Bars.mp4",
        "announce stop",
        // Words typed onto the screens, props, timers, stage messages.
        "message show Parking",
        "message show --text Parking is full",
        "message hide",
        "stage message hello",
        "stage message clear",
        "prop show Logo",
        "prop hide Logo",
        "timer start Sermon",
        "timer reset Sermon",
        "macro run Opening",
        // Looks, layers and screens on and off.
        "version use Offering",
        "version keep on",
        "theme templates Main",
        "stage on",
        "stage layout Stage Lyrics",
        "audience off",
        "identify on",
        "test bars",
        "voxlive",
        "voxlive show 1",
        "voxlive look 1",
        "voxlive refresh",
        "canva",
        "canva sync",
        // Making and editing what is shown.
        "song new X",
        "song rename X Y",
        "song duplicate X",
        "song info Amazing artist=Someone",
        "song text Amazing",
        "song arrangement Amazing use Chorus",
        "song arrangement Amazing delete Short",
        "slide text Amazing 1 Hello",
        "slide style Amazing 1 weight=bold",
        "slide delete Amazing 1",
        "playlist new Y",
        "playlist add X",
        "playlist remove 2",
        "playlist move 1 to 2",
        "playlist delete Y --yes",
        "bible John 3:16 --add to Sunday",
        "bible rows KJV RST",
        "bible options verses=off",
        "bible install ASV",
        "library new Hymns",
        "library add Amazing to Hymns",
        "library remove Amazing from Hymns",
        "message new N",
        "message set N text=hi",
        "prop new P",
        "timer new T countdown 5",
        "macro new M",
        "macro add M clear all",
        "macro remove M 2",
        "theme duplicate Main as Christmas",
        "theme box Main Lyrics size=90",
        "version add Offering to Main",
        "version remove Offering from Main",
        "media set 2 loop=on",
        "media move 2 to 1",
        "media-playlist new Loop",
        "media-playlist delete Loop --yes",
        "audio playlist new Walk-in",
        "audio playlist delete Walk-in",
        "slide add Amazing --blank",
        "slide add Amazing after 1 --media Welcome",
        "song new Hymn --playlist Sunday at 1",
        "stage frame L 1 x=1",
        "catalog add ru:song~1a2b",
        "catalog use-newer Amazing",
        "notices seen",
        "notices clear",
        "notices answer 3 outside:reload",
        "undo",
        "redo",
    ];

    /// What stays with the admin, though Control may send it: settings of any kind, the screens'
    /// setup, deleting what is kept on the box, and commands made after room phones were given
    /// what they have. Said in Room's words.
    const ROOM_ADMIN: &[&str] = &[
        "settings set continuous=on",
        "settings set end_mark=off",
        "SETTINGS Set view=grid",
        "settings set room_name=Hall",
        "bible language en",
        "theme main Christmas",
        "macro startup Opening on",
        "voxlive look 1 size=40",
        "canva divider 3",
        "screen add audience Front on display Projector",
        "screen set Front output=window",
        "screen set Front name=Hall",
        "screen set Front layers=slides,media",
        "screen delete Front --yes",
        "screen Stream voxlive off",
        "song delete X --yes",
        "SONG DELETE X --yes",
        "song --library Hymns delete X --yes",
        "media delete 2 --yes",
        "bible remove KJV --yes",
        "theme delete Christmas --yes",
        "library delete Hymns",
        "prop delete Logo",
        "message delete Parking",
        "timer delete Sermon",
        "macro delete Opening",
        "song words Amazing x",
        "song loop Amazing on",
        "SONG LOOP Amazing off",
        "audio track move Prelude to 1",
        "audio track rename Prelude to Organ",
        "audio track remove Prelude",
        "audio playlist use Walk-in",
        "audio playlist rename Walk-in to Prelude",
        "canva stop",
        "object build prop P Sun in dissolve",
        "theme template add Classic",
        "theme template duplicate Classic Lyrics to Offering",
        "theme template delete Classic Lyrics in Offering",
        "theme template rename Classic Lyrics to Words",
        "theme template move Classic Lyrics up",
        "stage layout new",
        "stage layout duplicate Lyrics as Band",
        "stage layout delete Band",
        "stage layout rename Lyrics to Words",
        "stage layout move Band 1",
        "prop rename Logo to Welcome",
        "prop duplicate Logo",
        "prop move Logo up",
        "prop set Logo clears=off",
        "prop set Logo picture=Welcome.png",
    ];

    /// What stays with the admin and no page may send: in Control's words, to Room as to any page.
    const ROOM_ADMIN_NO_PAGE_MAY: &[&str] = &[
        "settings reset",
        "settings set language=es",
        "settings set continuous=on LANGUAGE=en",
        "remote",
        "remote on",
        "remote off",
        "remote password",
        "remote port 4317",
        "remote listen network",
        "remote forget all",
        "remote pair",
        "remote pair --editing",
        "remote pair --read",
        "remote pair --main",
        "remote room open",
        "remote room release",
        "remote overlays",
        "remote overlays on",
        "remote overlays port 4318",
        "remote overlays pair",
        "remote overlays logo /tmp/x.png",
        "remote overlays custom example",
        "voxlive connect KEY",
        "voxlive disconnect --yes",
        "canva connect ID SECRET",
        "canva presentation https://www.canva.com/design/DAFxxxx/edit",
        "canva disconnect --yes",
        "timelychurch connect",
        "timelychurch disconnect --yes",
        "mirror on",
        "mcp connect desktop",
        "reports off",
        "notices answer 3 mirror:allow",
        "screen set Front output=ndi:Church",
        "library tidy --apply",
        "songbook remove pv3300 --yes",
        "catalog remove ru --yes",
        "menu Quit",
        "menu Check for Updates…",
        "update",
        "update check",
    ];

    /// For every command open to Control, the second words Room's own list refuses (`"*"`: the
    /// command whatever follows it); none, open to Room as to Control. Every word in [`OPEN`] is
    /// here once, so a new command is looked at for Room too.
    const ROOM_DECISIONS: &[(&str, &[&str])] = &[
        ("help", &[]),
        ("status", &[]),
        ("songs", &[]),
        ("slides", &[]),
        ("slide", &[]),
        ("object", &["add", "set", "delete", "duplicate", "order", "rename", "hide", "lock", "build"]),
        ("playlists", &[]),
        ("libraries", &[]),
        ("library", &["delete"]),
        ("playlist", &[]),
        ("media", &["delete", "input"]),
        ("inputs", &["*"]),
        ("media-playlist", &[]),
        ("voxlive", &["look"]),
        ("canva", &["divider", "stop"]),
        // The room's code is on its screen: a room phone gets none of the sound desk.
        ("mixer", &["*"]),
        // Nor of a Stream Deck plugged into the box, which the admin sets up.
        ("deck", &["*"]),
        ("themes", &[]),
        ("screens", &[]),
        ("timers", &[]),
        ("messages", &[]),
        ("props", &[]),
        ("macros", &[]),
        // The Audio tab's tracks; its playlist chosen or renamed is in [`ROOM_THIRD_WORDS`].
        ("audio", &["track"]),
        ("next", &[]),
        ("previous", &[]),
        ("prev", &[]),
        ("back", &[]),
        ("first", &[]),
        ("last", &[]),
        ("go", &[]),
        ("select", &[]),
        ("clear", &[]),
        // The window's own show moves: none for a room phone.
        ("words", &["*"]),
        ("pick", &["*"]),
        ("show-picked", &["*"]),
        ("audience", &[]),
        ("stage", &[]),
        ("identify", &[]),
        ("view", &[]),
        ("message", &["delete"]),
        ("prop", &["delete", "rename", "duplicate", "move", "set"]),
        ("timer", &["delete"]),
        ("macro", &["startup", "delete"]),
        ("announce", &[]),
        ("bible", &["language", "remove"]),
        ("song", &["delete", "words", "loop"]),
        ("job", &[]),
        ("search", &[]),
        ("group", &[]),
        ("hotkey", &[]),
        ("continuous", &[]),
        // Every video's level, and (by `--layer`, in its own test) the Announcements layer's video.
        ("video", &["level"]),
        ("test", &[]),
        ("bibles", &[]),
        ("screen", &["*"]),
        ("settings", &["set"]),
        // The show keys: none for a room phone.
        ("keys", &["*"]),
        ("groups", &[]),
        ("displays", &[]),
        ("decklink", &[]),
        ("theme", &["main", "delete"]),
        ("version", &[]),
        ("undo", &[]),
        ("redo", &[]),
        ("menu", &[]),
        ("notices", &[]),
        ("catalog", &[]),
        ("songbooks", &[]),
        ("songbook", &[]),
        // Live values: listed only; setting, clearing and turning them goes to a paired device
        // and the admin (every source command but the list is refused to every page).
        ("values", &[]),
        ("value", &["*"]),
        ("sources", &[]),
        ("source", &[]),
        // The outputs: listed only; set up by the admin.
        ("outputs", &[]),
        ("output", &["add", "set", "remove", "delete", "pause", "resume", "test"]),
    ];

    /// Shapes Room's own list refuses by their third word, which [`ROOM_DECISIONS`] can't say by
    /// the second: the Audio tab's playlist chosen or renamed (making and deleting one stay open),
    /// the Theme Editor's keys over a theme's templates (`theme template THEME TEMPLATE for=…`
    /// stays open), and the Stage editor's over its layouts (`stage layout SCREEN LAYOUT` stays
    /// open).
    const ROOM_THIRD_WORDS: &[(&str, &str, &[&str])] = &[
        ("audio", "playlist", &["use", "rename"]),
        ("theme", "template", &["add", "duplicate", "delete", "rename", "move"]),
        ("stage", "layout", &["new", "duplicate", "delete", "rename", "move"]),
    ];

    /// A message's look is the admin's, set from Control: a room phone keeps a message's words,
    /// name and how long it stays (`message set`), but not its look, however it is written.
    #[test]
    fn a_room_phone_sets_a_messages_words_but_not_its_look() {
        for line in
            ["message set Parking look=band", "message set Parking text=hi LOOK=box", "MESSAGE SET Car park look=box"]
        {
            assert!(room(line).is_some(), "{line}");
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line}");
            assert!(buttons(line).is_some(), "{line}");
        }
        for line in
            ["message set Parking text=hi", "message set Parking leaves=10 name=Car", "message set look text=hi"]
        {
            assert_eq!(room(line), None, "{line}");
        }
    }

    /// The overlay pages, their listener, their pairing, their corner mark and a person's own
    /// pages are set at the computer: `refused_here` to every page and Stream Deck key, in every
    /// role that sends commands, however it came in.
    #[test]
    fn the_overlay_pages_are_set_at_the_computer() {
        for line in [
            "remote overlays",
            "remote overlays status",
            "remote overlays off",
            "remote overlays pair",
            "remote overlays pair off",
            "remote overlays logo off",
            "remote overlays custom",
        ] {
            for role in [Role::Control, Role::Buttons, Role::Room, Role::Read] {
                for via in [Via::Password, Via::Paired, Via::Deck] {
                    let coded = refusal_by_coded(role, via, &words(line)).map(|(code, _)| code);
                    assert_eq!(coded, Some(Code::RefusedHere), "{line}: {role:?} {via:?}");
                }
            }
        }
    }

    #[test]
    fn a_room_phone_runs_the_whole_presentation() {
        for line in ROOM_RUN {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line} should be open to Control");
            assert_eq!(room(line), None, "{line} should be open to Room");
        }
    }

    #[test]
    fn settings_deleting_and_quitting_stay_with_the_admin() {
        use crate::i18n::{Language, english_of, with_language};
        let english = |line| with_language(Language::English, || room(line));
        for line in ROOM_ADMIN {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line} should be open to Control");
            let refused = english(line).unwrap_or_default();
            assert!(
                refused.starts_with("A phone joined to the room can't use \u{201c}")
                    && refused.ends_with("\u{201d}; sign in with the password for that."),
                "{line}: {refused:?}"
            );
        }
        for line in ROOM_ADMIN_NO_PAGE_MAY {
            let control = with_language(Language::English, || refusal(Role::Control, &words(line)));
            assert!(control.is_some(), "{line} should be refused to every page");
            assert_eq!(english(line), control, "{line}: refused to Room as to any page");
        }
        // Named by the words up to the one that makes it the admin's.
        assert_eq!(
            english("settings set continuous=on").as_deref(),
            Some(
                "A phone joined to the room can't use \u{201c}settings set\u{201d}; sign in with the password for that."
            )
        );
        assert_eq!(
            english("screen Stream voxlive off").as_deref(),
            Some("A phone joined to the room can't use \u{201c}screen\u{201d}; sign in with the password for that."),
            "weighed as the `screen set` it is carried out as"
        );
        assert_eq!(
            english("voxlive look 1 size=40 font=Serif").as_deref(),
            Some(
                "A phone joined to the room can't use \u{201c}voxlive look 1 size=40\u{201d}; sign in with the password \
                 for that."
            )
        );
        assert_eq!(
            english("song --library Hymns delete X --yes").as_deref(),
            Some(
                "A phone joined to the room can't use \u{201c}song delete\u{201d}; sign in with the password for that."
            )
        );
        // Said in the window's language, and given back in English for the log.
        for language in [Language::Spanish, Language::Russian, Language::Ukrainian, Language::German] {
            let said = with_language(language, || room("song delete X --yes")).unwrap();
            assert_ne!(said, english("song delete X --yes").unwrap(), "{language:?}");
        }
        let spanish = with_language(Language::Spanish, || room("song delete X --yes")).unwrap();
        assert_eq!(english_of(&spanish), english("song delete X --yes").unwrap());
    }

    /// Room is never let do more than Control (what Control refuses, Room refuses in Control's
    /// own words), and it is wider than Buttons: what a device paired to run the show may send, a
    /// room phone may too.
    #[test]
    fn room_is_never_more_than_control_and_wider_than_buttons() {
        let lists = [
            RUNNING_THE_SHOW,
            FILES_KEYS_THE_MENU_AND_WAITS,
            BUTTONS_RUN,
            BUTTONS_KEEP,
            ROOM_RUN,
            ROOM_ADMIN,
            ROOM_ADMIN_NO_PAGE_MAY,
        ];
        let (mut by_control, mut by_buttons) = (0, 0);
        for line in lists.into_iter().flatten() {
            if let Some(control) = refusal(Role::Control, &words(line)) {
                assert_eq!(room(line), Some(control), "{line} is refused to Control, so to Room in its words");
                by_control += 1;
            }
            if buttons(line).is_none() {
                assert_eq!(room(line), None, "{line} is open to Buttons, so to Room");
                by_buttons += 1;
            }
        }
        assert!(by_control > 100 && by_buttons > 80, "only {by_control} and {by_buttons} lines");
    }

    /// What a program paired to read may send: each a shape that only reads.
    const READ_READS: &[&str] = &[
        "help",
        "status",
        "songs",
        "slides",
        "slides Amazing",
        "slides item 2",
        "slides item 3",
        "slide Grace 2",
        "slide Grace 2 --json",
        "slide 3 1",
        "slide item 2 1",
        "slide item 3 2",
        "playlists",
        "playlist",
        "playlist 2",
        "playlist list",
        "playlist Sunday",
        "libraries",
        "library list",
        "media",
        "media-playlist",
        "media-playlist items Walk-in",
        "themes",
        "screens",
        "timers",
        "values",
        "value list",
        "sources",
        "source",
        "source list",
        "outputs",
        "output",
        "output list",
        "OUTPUT LIST",
        "messages",
        "props",
        "macros",
        "groups",
        "bibles",
        "bible text John 3:16",
        "bible search grace",
        "version",
        "version list",
        "audio",
        "audio playlists",
        "notices",
    ];

    /// What it may not: everything that changes the show or anything kept, and the reads that
    /// ask the internet, start a job or look through the computer.
    const READ_REFUSED: &[&str] = &[
        "next",
        "previous",
        "clear",
        "clear all",
        "go 3",
        "audience off",
        "message show Welcome",
        "prop show Logo",
        "timer start Sermon",
        "value set score 3",
        "value next lyrics",
        "value current lyrics 2",
        "media show 1",
        "media-playlist play Walk-in",
        "playlist add Amazing Grace to Sunday",
        "library 2",
        "slide text Amazing Grace 1 Hello",
        "notices seen",
        "notices clear",
        "audio play",
        "bible John 3:16",
        "version on Youth",
        "macro run Start",
        "undo",
        "song new Hymn",
        "search grace",
        "songs report",
        "songs find",
        "job 1",
        "displays",
        "decklink",
        "catalog search grace",
        "songbooks",
        "voxlive",
        "canva",
        "mixer",
        "deck",
        "remote off",
        "remote pair --read",
        "menu Quit",
        // The outputs are listed, never set up, changed, tried, paused or taken away.
        "output add osc 192.168.1.20:8000",
        "output add webhook https://hooks.example.org/sp",
        "output add files /srv/stream",
        "output set osc-1 rate=5",
        "output remove osc-1",
        "output delete webhook-1",
        "output pause osc-1",
        "output resume osc-1",
        "output test webhook-1",
        "output list osc-1",
        "outputs list",
    ];

    fn read(line: &str) -> Option<String> {
        refusal(Role::Read, &words(line))
    }

    #[test]
    fn a_program_paired_to_read_sends_only_what_reads() {
        for line in READ_READS {
            assert!(crate::control::only_reads(&words(line)), "{line} only reads");
            assert_eq!(read(line), None, "{line} is open to Read");
        }
        for line in READ_REFUSED {
            assert!(read(line).is_some(), "{line} is refused to Read");
        }
        for word in READ_OPEN {
            assert!(OPEN.contains(word), "{word} is open to Read but not to Control");
        }
    }

    /// The admin's commands (setting up OSC and webhooks) are a password sign-in's alone: never a
    /// device paired, in whatever role and however it sends its token, nor a Stream Deck's key in
    /// a Control layout. Every way in may list the outputs.
    #[test]
    fn only_a_password_sign_in_sets_up_osc_and_webhooks() {
        const ADMIN: &[&str] = &[
            "output add osc 192.168.1.20:8000 --rate 10",
            "output add webhook https://hooks.example.org/sp",
            "OUTPUT ADD osc desk.local:9000",
            "output set osc-1 rate=5",
            "output set webhook-2 secret=new",
            "output remove webhook-1",
            "output delete osc-3",
            "output pause osc-1",
            "output resume webhook-1",
            "output test webhook-1",
        ];
        for line in ADMIN {
            assert_eq!(refusal_by(Role::Control, Via::Password, &words(line)), None, "{line}: the admin may");
            for via in [Via::Paired, Via::Deck] {
                let refused = crate::i18n::with_language(crate::i18n::Language::English, || {
                    refusal_by(Role::Control, via, &words(line))
                })
                .unwrap_or_else(|| panic!("{line} {via:?}"));
                assert!(refused.contains("signed in with the password"), "{line} {via:?}: {refused}");
                assert!(refused.contains(&line.split_whitespace().take(2).collect::<Vec<_>>().join(" ")), "{refused}");
                // The way in can't: refused_role, as a role's refusal is.
                assert_eq!(
                    refusal_by_coded(Role::Control, via, &words(line)).map(|(code, _)| code),
                    Some(Code::RefusedRole)
                );
            }
            // The narrower roles refuse it in their own words, however they came in.
            for role in [Role::Buttons, Role::Room, Role::Read, Role::Main] {
                for via in [Via::Password, Via::Paired, Via::Deck] {
                    assert_eq!(
                        refusal_by(role, via, &words(line)),
                        refusal(role, &words(line)),
                        "{line}: {role:?} {via:?}"
                    );
                    assert!(refusal(role, &words(line)).is_some(), "{line}: {role:?}");
                }
            }
        }
        // A files output stays the computer's, even for the admin.
        // No page may: refused_here, done at the computer only.
        for line in ["output add files /srv/stream", "output set files-1 folder=/etc", "output test files-1"] {
            assert!(refusal_by(Role::Control, Via::Password, &words(line)).is_some(), "{line}");
            assert_eq!(
                refusal_by_coded(Role::Control, Via::Password, &words(line)).map(|(code, _)| code),
                Some(Code::RefusedHere),
                "{line}"
            );
        }
        // Listing is open to every way in, in every role that reads.
        for line in ["outputs", "output", "output list"] {
            for via in [Via::Password, Via::Paired, Via::Deck] {
                for role in [Role::Control, Role::Buttons, Role::Room, Role::Read] {
                    assert_eq!(refusal_by(role, via, &words(line)), None, "{line}: {role:?} {via:?}");
                }
            }
        }
        // Nothing else asks how the sender came in.
        for line in RUNNING_THE_SHOW.iter().chain(BUTTONS_KEEP).chain(ROOM_ADMIN) {
            if !line.to_lowercase().starts_with("output ") {
                for via in [Via::Paired, Via::Deck] {
                    assert_eq!(
                        refusal_by(Role::Control, via, &words(line)),
                        refusal(Role::Control, &words(line)),
                        "{line}"
                    );
                }
            }
        }
    }

    /// Read sends no more than Control, and of every command line the tests here know, exactly
    /// those in [`READ_READS`]: a shape opened to Read by a change elsewhere fails here first.
    #[test]
    fn read_is_never_more_than_control_and_only_what_is_listed() {
        let lists = [
            RUNNING_THE_SHOW,
            FILES_KEYS_THE_MENU_AND_WAITS,
            BUTTONS_RUN,
            BUTTONS_KEEP,
            ROOM_RUN,
            ROOM_ADMIN,
            ROOM_ADMIN_NO_PAGE_MAY,
            READ_READS,
            READ_REFUSED,
        ];
        let mut unlisted = Vec::new();
        for line in lists.into_iter().flatten() {
            if let Some(control) = refusal(Role::Control, &words(line)) {
                assert_eq!(read(line), Some(control), "{line} is refused to Control, so to Read in its words");
            }
            match read(line) {
                None if !READ_READS.contains(line) => unlisted.push(*line),
                Some(_) => assert!(!READ_READS.contains(line), "{line} is in READ_READS but refused to Read"),
                None => {}
            }
        }
        assert!(unlisted.is_empty(), "open to Read but not in READ_READS: {unlisted:?}");
    }

    /// Every command open to Control has a decision for Room in [`ROOM_DECISIONS`], and Room's own
    /// list refuses what that says and nothing else: a new command, or a shape of one, is looked at
    /// for Room before a room phone can use it, or loses it.
    #[test]
    fn every_command_has_a_room_decision() {
        for word in OPEN {
            let found = ROOM_DECISIONS.iter().filter(|(have, _)| have == word).count();
            assert_eq!(found, 1, "{word} has {found} decisions for Room");
        }
        for (word, _) in ROOM_DECISIONS {
            assert!(OPEN.contains(word), "{word} has a decision for Room but isn't open to Control");
        }
        // Every command the app knows: open to Control and decided for Room, or refused to every page.
        for word in commands_the_app_knows() {
            assert!(
                ROOM_DECISIONS.iter().any(|(have, _)| *have == word) || room(&word).is_some(),
                "{word} is neither decided for Room nor refused it"
            );
        }
        let refuses = |line: &str| room_refuses(&words(line));
        for (first, second, thirds) in ROOM_THIRD_WORDS {
            assert_eq!(refuses(&format!("{first} {second} frobnicate X")), None, "{first} {second}");
            for third in *thirds {
                assert!(refuses(&format!("{first} {second} {third} X")).is_some(), "{first} {second} {third}");
            }
        }
        for (word, refused) in ROOM_DECISIONS {
            if refused.contains(&"*") {
                assert_eq!(refuses(word), Some(1), "{word}");
                assert_eq!(refuses(&format!("{word} frobnicate X")), Some(1), "{word}");
                continue;
            }
            assert_eq!(refuses(word), None, "{word} alone");
            assert_eq!(refuses(&format!("{word} frobnicate X")), None, "{word} frobnicate");
            for second in *refused {
                assert!(refuses(&format!("{word} {second} X key=value --yes")).is_some(), "{word} {second}");
                let upper = format!("{} {} X key=value --yes", word.to_uppercase(), second.to_uppercase());
                assert!(refuses(&upper).is_some(), "{upper}");
            }
        }
        // And nothing else: of every line here, Room's own list refuses only a shape decided so.
        let lists = [
            RUNNING_THE_SHOW,
            FILES_KEYS_THE_MENU_AND_WAITS,
            BUTTONS_RUN,
            BUTTONS_KEEP,
            ROOM_RUN,
            ROOM_ADMIN,
            ROOM_ADMIN_NO_PAGE_MAY,
        ];
        for line in lists.into_iter().flatten() {
            let carried = as_carried_out(&words(line));
            if room_refuses(&carried).is_none() {
                continue;
            }
            let word = |at: usize| carried.get(at).map(|w| w.to_lowercase()).unwrap_or_default();
            let decided = ROOM_DECISIONS
                .iter()
                .find(|(have, _)| *have == word(0))
                .is_some_and(|(_, refused)| refused.contains(&"*") || refused.contains(&word(1).as_str()))
                || ROOM_THIRD_WORDS.iter().any(|(first, second, thirds)| {
                    word(0) == *first && word(1) == *second && thirds.contains(&word(2).as_str())
                });
            assert!(decided, "{line} is refused by Room's list, but no decision says so");
        }
    }

    #[test]
    fn a_role_is_kept_by_its_word() {
        assert_eq!(Role::default(), Role::Control);
        for (role, word) in [
            (Role::Control, "control"),
            (Role::Buttons, "buttons"),
            (Role::Room, "room"),
            (Role::Main, "main"),
            (Role::Read, "read"),
        ] {
            assert_eq!(role.word(), word);
            assert_eq!(serde_json::to_string(&role).unwrap(), format!("\"{word}\""));
            assert_eq!(serde_json::from_str::<Role>(&format!("\"{word}\"")).unwrap(), role);
        }
    }
}
