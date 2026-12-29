//! One row per command shape: every line of `control::HELP`, split where one line holds shapes
//! that differ in what they do or who may send them.
//!
//! Each row says what the command is meant to be: what it does ([`Access`]), the widest
//! principal it may ever be open to ([`Reach`]), whether it can be undone ([`Undo`]), how it
//! finishes ([`Finishes`]) and what it may change ([`Part`]). Those were set from what each
//! command does (its handler and its help), from the plan's rules (a file makes a shape
//! computer-only; secrets, who can connect, other programs, code from the internet and new egress
//! are never open to a page or an agent), and from the reasons the policy files give. They were
//! not copied from the hand-kept lists those replaced.
//!
//! What only reads, what redraws the window, what the log keeps and who may send each command are
//! made from the rows (`control::only_reads`, `control::redraws_after`, `control::shown_args`,
//! `commands::policy`), and the tests below hold each to its row. `params`, `undo`, `finishes`
//! and `summary` were set by reading; only the words, the first choice and the files of `params`
//! are read so far.

use Access::{Configure, Edit, Live, Machine, Prepare, Read, Remove, Secret, Setup};
use Area::{
    Bible, Import, Macros, Media, Messages, Playlists, Props, Remote, Screens, Settings, Show, Slides, Songs, Stage,
    Themes, Timers, Updates, Values,
};
use Finishes::{Camera, Connection, Job, Output, Track};
use Reach::{Admin, Computer, Everyone, NotButtons};
use Undo::{Irreversible, Undoable};

/// One command shape.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Stable, dotted, never translated: `slide.style`. A second shape of the same words gets a
    /// name after a dash: `slide.web-off`.
    pub id: &'static str,
    /// The part of the window's inventory it belongs to.
    pub area: Area,
    /// The fixed words it starts with, as typed: `["slide", "style"]`.
    pub words: &'static [&'static str],
    /// What follows the words, in order.
    pub params: &'static [Param],
    /// What it does, for policy.
    pub access: Access,
    /// The widest principal it can ever be open to.
    pub reach: Reach,
    pub undo: Undo,
    pub finishes: Finishes,
    /// What it may change. Only [`Part::Redraw`] is filled in so far (from what the command
    /// changes in the window); the others come as each is made from the table.
    pub touches: &'static [Part],
    /// One line for the help and for an assistant's description of it.
    pub summary: Words,
    /// Commands as the app receives them, first the most usual: names with spaces in quotes, and
    /// a secret, which `sp` reads from its standard input, left out.
    pub examples: &'static [&'static str],
    /// The version it first shipped in.
    pub since: &'static str,
    /// How many words after the row's own the log keeps (`control::shown_args`), when the rest may
    /// hold a key: an address with a token in it, a value's words, a pairing code. `None` keeps
    /// them all; a secret is never kept.
    pub logs: Option<usize>,
    /// Written to the log though it only reads: it reaches out (a source's address), or what it
    /// changes wasn't traced (`control::only_reads`).
    pub logged: bool,
    /// Who may send it beside those `reach` names (`commands::policy`): each closed unless the
    /// row opens it, so a new row stays closed to them until it is looked at.
    pub opens: Opens,
    /// How it is carried out when it is in two halves, a plan and that plan carried out
    /// (`commands::perform`): every way in then reaches it through `App::perform`, and a dry run
    /// answers from its plan. `None` for a row whose handler still carries it out at once.
    pub run: Option<&'static super::perform::Run>,
    /// It takes its song as the app has it, whatever the song's file now says: it keeps the app's
    /// version, so the file is never read again for it, carried out or refused (that would drop
    /// the song's undo history). Every other planned row that names a song reads one whose
    /// file changed outside the app again (`commands::songs::read_again_named`).
    pub song_as_is: bool,
    /// What it does to a Room box's screens while they show its main computer's picture
    /// (`room::follow`).
    pub at_a_box: AtABox,
    /// It changes how a theme looks, the theme named by its words: at a Room box that is the
    /// setup of a screen that draws with that theme as its own (`App::edits_a_screens_own_theme`).
    /// It says who may, not whether the picture changes now: renaming a theme's template or
    /// version is marked here and is [`Seen::Never`] for Hold, and both are right.
    pub restyles: bool,
    /// Whether it can change what people see now, for an `Edit`, a `Prepare` or a `Configure` row:
    /// asked of an assistant's command by Hold, Live lock and the rate (`mcp::policy::counts`). A
    /// `Live`, `Remove` or `Setup` row always does. `None`: nobody has said, so it counts as one
    /// that does, and a test fails until somebody has.
    pub seen: Option<Seen>,
}

/// What a command does to a Room box's screens while they show its main computer's picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AtABox {
    /// Nothing by itself: it reads, prepares, opens or sets something. What changes the box's own
    /// show as well (a slide on screen edited) is seen by comparing it before and after.
    #[default]
    Nothing,
    /// Meant for what the room sees: something shown, stepped through, taken off, started or
    /// stopped there. The box's own show takes the screens, even when it had that already. A row
    /// with an optional `--show` only when it is given.
    Shows,
    /// Reaches the box's screens or speakers over the main's picture, and leaves it: Identify, the
    /// stage screens' switch and layouts, a test pattern, the audio. Used while the main is gone,
    /// all but a stage layout is put back as the main returns: the layout stays, as the main sends
    /// none (the owner, 17 Dec 2026). So do a layout's own edits (`stage frame`, `stage picture`,
    /// `stage layout move`), which are kept work, not switches, and have no mark here though they
    /// count for [`Spec::seen`].
    Beside,
}

/// What a command that prepares, edits or sets something may do to what people see now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Nothing: what it makes or changes shows, if ever, once somebody puts something up after it.
    Never,
    /// It may change what is up, or what is up can't be told from its words: another input on a
    /// camera's tile, a theme's look, a running timer, Undo.
    Always,
    /// What is up while the thing of this kind it names is up (`App::is_up`), and else nothing: a
    /// song's words, order or theme, a prop, a message, a media playlist. Or what comes up by
    /// itself (`mcp::by_itself`), nobody pressing a key: those, a macro a slide of a running loop
    /// runs, the playlist a slide or a video goes on in, the order of the tracks playing.
    WhenUp(Kind),
    /// As `WhenUp`, of what an `object …` command names first: the slide's song or the prop. A
    /// theme's template or a stage layout always counts.
    Target,
    /// It may, unless each of its words sets one of these: a key (`view`), or a key to one value
    /// (`live_edit=off`).
    Unless(&'static [&'static str]),
}

/// What a row opens beside its `reach`, each closed unless the row says so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Opens {
    /// A room phone (anyone who scanned the room's code) may send it, as Control may. A room
    /// phone runs the whole presentation and edits what is shown (the owner, 15 and 20 Dec 2026),
    /// but changes no setting, deletes nothing kept but the media bin's items, and has none of the sound desk, the live
    /// values or a Stream Deck.
    pub room: bool,
    /// A room phone may send it to a Room box, never to an ordinary computer room phones have
    /// joined (`App::refused_at_a_room_box`): the media there is the church's own, and the show
    /// moves and the preparing the owner gave phones on 24 Dec 2026 are a Room box's.
    pub room_at_a_box: bool,
    /// Whichever pages and devices may send it, they may to a Room box alone, where nobody sits at
    /// the computer; anywhere else it is the computer's (`App::refused_at_a_room_box`).
    pub only_at_a_box: bool,
    /// A program paired to read may send it: it only reads, asks nothing of the internet, starts
    /// no job and reads none of the computer's folders.
    pub read: bool,
    /// Only a page signed in with the password (the admin) may send it, never a paired device or
    /// a Stream Deck key: it sets up where song words and notices are sent off the computer, or
    /// says whether a Room box follows its main computer, or receives AirPlay.
    pub password: bool,
    /// A device paired to run the show gives it by number only (`playlist 2`): a name might be
    /// one of the command's own words.
    pub by_number: bool,
}

/// Words to show, in English, with their key in the language tables.
#[derive(Clone, Copy, Debug)]
pub struct Words {
    /// The key, under `cmd.` in the language tables: the row's id. The tables get these entries
    /// when the help is made from the table.
    pub key: &'static str,
    pub en: &'static str,
}

/// What follows a command's words, typed.
///
/// A `key` that is one of the joining words (`to`, `in`, `from`, `at`, `as`, `with`, `after`,
/// `group`) or starts with `--` is typed before its value: `in PLAYLIST`, `--to FILE`; so is any
/// other in [`Param::AfterKey`]. The structured form takes each param by its key
/// (`commands::structured`).
#[derive(Clone, Copy, Debug)]
pub enum Param {
    /// One thing, by its id, its number in the list or its name (in part).
    Name {
        key: &'static str,
        of: Kind,
    },
    Number {
        key: &'static str,
        min: f64,
        max: f64,
        unit: Unit,
    },
    Choice {
        key: &'static str,
        values: &'static [&'static str],
    },
    /// `key=value…`, each key typed the same way.
    Settings {
        keys: &'static [Key],
    },
    /// A file or folder on the computer: computer-only.
    File {
        key: &'static str,
        exists: bool,
    },
    /// Read from the standard input by `sp`, never logged, never in an agent's reach.
    Secret {
        key: &'static str,
    },
    /// Free words, as many as `most`.
    Words {
        key: &'static str,
        most: usize,
    },
    /// A fixed word: `--keep`, or `set` after a song's name.
    Flag {
        word: &'static str,
    },
    Optional(&'static Param),
    /// A param typed after its key, as an option is, though its key is neither an option nor a
    /// joining word: `me 2`, `fill 7 key 8`, `on window`.
    AfterKey(&'static Param),
}

/// One `key=value` a [`Param::Settings`] takes.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub key: &'static str,
    pub value: Param,
}

/// What a [`Param::Name`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Song,
    Library,
    Playlist,
    Item,
    Slide,
    Object,
    Group,
    Arrangement,
    Theme,
    Template,
    Version,
    Screen,
    Display,
    Layout,
    Message,
    Prop,
    Timer,
    Macro,
    Step,
    Media,
    MediaPlaylist,
    Track,
    AudioPlaylist,
    Bible,
    Reference,
    Notice,
    Device,
    Page,
    Job,
    Language,
    MenuItem,
    App,
    CatalogSong,
    Songbook,
    VoxLiveScreen,
    Command,
    Token,
    Rev,
    /// A live value, or a part of one (`fundraiser.raised`, `needs.current.text`).
    Value,
    /// A source of live values.
    Source,
    /// One of the sound desk's strips: a channel, an output, a group, by number or name.
    Strip,
    /// A Stream Deck, by its serial.
    Deck,
    /// A SoftPresenter Room box attached to this computer.
    Room,
    /// A key that runs the show (Settings › Keys), by its name or its cap: `esc`, `f5`, `b`.
    ShowKey,
    /// What a show key does: `clear_all`, `next`, `show_again`…
    KeyAction,
    /// A video input: an NDI source on the network, or a camera or capture card on this
    /// computer, as `inputs` lists them.
    Input,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// A place in a list, from 1.
    Place,
    /// A slide of a song: its place, from 1, or its id (`#ID`, see `commands::ids`).
    Slide,
    Count,
    Seconds,
    Percent,
    Pixels,
    Port,
    Decibels,
}

/// What a command does, for policy. This replaces the network roles' "keeps something", the
/// assistants' kinds (`Reads`, `Prepares`, `Removes`, `Live`, `SetsUp`, one for one with `Read`,
/// `Prepare`, `Remove`, `Live` and `Setup`) and the log's `only_reads`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Changes nothing kept, nothing shown and nothing playing.
    Read,
    /// Changes only what is on the screens, what plays, or what the operator's window shows;
    /// nothing kept (the show-running switches, such as Continuous, among it).
    Live,
    /// Makes something new, or adds to a list: a song, a playlist or its items, a library, a
    /// timer, a message.
    Prepare,
    /// Changes something kept: a song, a slide, a theme, a layout, a timer's settings.
    Edit,
    /// The screens: adds one, sets what it shows and where it sends it, or deletes it.
    Setup,
    /// Deletes something, or takes it out of a list.
    Remove,
    /// Changes a choice kept between runs: settings, the Bible page's, an integration's,
    /// Remote Control's, AirPlay's.
    Configure,
    /// Takes a key, a password or a pairing code.
    Secret,
    /// The app and the computer themselves: the menu bar, the window, updates, other programs'
    /// settings.
    Machine,
}

/// The widest principal a shape can ever be open to, narrowest last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    /// Any page, a device paired to run the show (Buttons) too.
    Everyone,
    /// A page with Control (the password, or paired with editing), not Buttons.
    NotButtons,
    /// The computer, and agents given Full control where their own decision lets them
    /// (`mcp::policy::decide_full`: not one that finishes later, say); no page today.
    Admin,
    /// The computer's own user only: never a page, never an agent.
    Computer,
}

/// Whether a change can be taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undo {
    /// The one history (`undo`) takes it back: a change to a song, or something deleted that
    /// it keeps (an item, a playlist, a library, an audio playlist, a timer, a message, a prop,
    /// a macro).
    Undoable,
    /// Nothing takes it back: a deletion confirmed with `--yes`, a key or sign-in forgotten,
    /// the devices forgotten.
    Irreversible,
    /// Nothing to take back: it reads, changes only what is shown or playing, or is set back
    /// the way it was set (a name, a setting).
    Nothing,
}

/// When the command's outcome is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finishes {
    /// In its reply.
    Now,
    /// A job carries on in the background (`job N`, `--wait`).
    Job,
    /// Once a track can be played or not.
    Track,
    /// Once a camera or other input opens.
    Camera,
    /// Once an output (a display, NDI, DeckLink) opens.
    Output,
    /// Once a service on the network answers.
    Connection,
}

/// A part of the app's state a command may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// What the operator's window shows: it is drawn again.
    Redraw,
    /// What the pages and the outputs are sent.
    Publish,
    /// What the screens are expected to show next.
    Expect,
    /// The events sent to whoever listens.
    Events,
    /// The revisions of what it changed.
    Revs,
}

/// The parts of the window's inventory, as the full-control plan counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Show,
    Songs,
    Playlists,
    Slides,
    Themes,
    Props,
    Messages,
    Stage,
    Screens,
    Media,
    Bible,
    Timers,
    Macros,
    Values,
    Settings,
    Remote,
    Import,
    Updates,
}

impl Area {
    /// Its section of the inventory.
    pub const fn section(self) -> &'static str {
        match self {
            Area::Show => "1.3",
            Area::Songs => "1.4",
            Area::Playlists => "1.5",
            Area::Slides => "1.6",
            Area::Themes => "1.7",
            Area::Props => "1.8",
            Area::Messages => "1.9",
            Area::Stage => "1.10",
            Area::Screens => "1.11",
            Area::Media => "1.12",
            Area::Bible => "1.13",
            Area::Timers => "1.14",
            Area::Macros => "1.15",
            Area::Values => "1.16",
            Area::Settings => "1.17",
            Area::Remote => "1.18",
            Area::Import => "1.19",
            Area::Updates => "1.20",
        }
    }
}

/// Every shape in this first table was in 0.9.0-dev.39, the version it was read from.
const SINCE: &str = "0.9.0-dev.39";

/// The shapes added after dev.39 (the studio work: live values and their sources, the sound desk,
/// the video switcher, Stream Decks, Room boxes), not yet in a published build: each takes the
/// version that first ships it.
const UNRELEASED: &str = "unreleased";

const REDRAW: &[Part] = &[Part::Redraw];

/// The playlist rows on plan and apply.
const PLAYLISTS: super::perform::Run = super::playlists::RUN;

/// The show's live moves on plan and apply.
const SHOW: super::perform::Run = super::show::RUN;
/// The song and library rows on plan and apply.
const SONG_ROWS: super::perform::Run = super::songs::RUN;
/// The rows that make a song, `song new`, `song duplicate` and `catalog add`, on plan and apply.
const SONGS_MADE: super::perform::Run = super::songs_made::RUN;
/// The library tidied, on plan and apply.
const TIDY: super::perform::Run = crate::tidy_cli::RUN;
/// A song's slide rows, and Edit Words opened, on plan and apply.
const SLIDE_ROWS: super::perform::Run = super::slides::RUN;
/// The rows that change the objects of a slide, a prop, a template or a stage layout on plan and
/// apply, but `object add … media`.
const OBJECT_ROWS: super::perform::Run = super::object_rows::RUN;
/// The settings rows on plan and apply.
const SETTINGS_ROWS: super::perform::Run = super::settings::RUN;
/// The media rows on plan and apply.
const MEDIA_ROWS: super::perform::Run = super::media::RUN;
/// The timer rows on plan and apply.
const TIMER_ROWS: super::perform::Run = super::timers::RUN;
/// The message rows on plan and apply.
const MESSAGE_ROWS: super::perform::Run = super::messages::RUN;
/// The macro rows but `macro run` on plan and apply.
const MACRO_ROWS: super::perform::Run = super::macros::RUN;
/// The screen rows, the test pattern and `identify` on plan and apply.
const SCREEN_ROWS: super::perform::Run = super::screens::RUN;
/// The Bible page's settings, and the Bibles installed and removed, on plan and apply.
const BIBLE_ROWS: super::perform::Run = super::bible::RUN;
/// The prop rows on plan and apply.
const PROP_ROWS: super::perform::Run = super::props::RUN;
/// The stage rows on plan and apply (the stage screens' switch is the show's).
const STAGE_ROWS: super::perform::Run = super::stage::RUN;
/// The theme and version rows on plan and apply.
const THEME_ROWS: super::perform::Run = super::themes::RUN;
/// The live values, their sources and outputs, and the links on a prop and a theme, on plan and
/// apply.
const VALUE_ROWS: super::perform::Run = super::values::RUN;
/// The updater's keys on plan and apply.
const UPDATE_ROWS: super::perform::Run = super::updates::RUN;
/// Remote Control's password, devices and pairings, and a room let go, on plan and apply.
const REMOTE_ROWS: super::perform::Run = super::remote::RUN;

/// A row with the usual rest: no params, nothing to undo, finished in its reply, and the window
/// drawn again unless it only reads.
const fn row(id: &'static str, area: Area, words: &'static [&'static str], access: Access, reach: Reach) -> Spec {
    Spec {
        id,
        area,
        words,
        params: &[],
        access,
        reach,
        undo: Undo::Nothing,
        finishes: Finishes::Now,
        touches: match access {
            Access::Read => &[],
            _ => REDRAW,
        },
        summary: Words { key: id, en: "" },
        examples: &[],
        since: SINCE,
        logs: None,
        logged: false,
        opens: Opens {
            room: false,
            room_at_a_box: false,
            only_at_a_box: false,
            read: false,
            password: false,
            by_number: false,
        },
        run: None,
        song_as_is: false,
        at_a_box: AtABox::Nothing,
        restyles: false,
        seen: None,
    }
}

impl Spec {
    const fn params(self, params: &'static [Param]) -> Self {
        Spec { params, ..self }
    }

    const fn undo(self, undo: Undo) -> Self {
        Spec { undo, ..self }
    }

    const fn finishes(self, finishes: Finishes) -> Self {
        Spec { finishes, ..self }
    }

    const fn touches(self, touches: &'static [Part]) -> Self {
        Spec { touches, ..self }
    }

    const fn says(self, en: &'static str) -> Self {
        Spec { summary: Words { key: self.id, en }, ..self }
    }

    const fn ex(self, examples: &'static [&'static str]) -> Self {
        Spec { examples, ..self }
    }

    const fn since(self, since: &'static str) -> Self {
        Spec { since, ..self }
    }

    /// The log keeps the row's words and the next `words` only (see [`Spec::logs`]).
    const fn logs_only(self, words: usize) -> Self {
        Spec { logs: Some(words), ..self }
    }

    /// Written to the log though it only reads (see [`Spec::logged`]).
    const fn logged(self) -> Self {
        Spec { logged: true, ..self }
    }

    /// Meant for what the room sees (see [`AtABox::Shows`]).
    const fn shows(self) -> Self {
        Spec { at_a_box: AtABox::Shows, ..self }
    }

    /// Beside a main computer's picture at a Room box (see [`AtABox::Beside`]).
    const fn beside(self) -> Self {
        Spec { at_a_box: AtABox::Beside, ..self }
    }

    /// Changes how a theme looks (see [`Spec::restyles`]).
    const fn restyles(self) -> Self {
        Spec { restyles: true, ..self }
    }

    /// Open to room phones at a Room box alone (see [`Opens::room_at_a_box`]).
    const fn room_at_a_box(self) -> Self {
        Spec { opens: Opens { room: true, room_at_a_box: true, ..self.opens }, ..self }
    }

    /// The computer's own but at a Room box (see [`Opens::only_at_a_box`]).
    const fn only_at_a_box(self) -> Self {
        Spec { opens: Opens { only_at_a_box: true, ..self.opens }, ..self }
    }

    /// Open to room phones (see [`Opens::room`]).
    const fn room(self) -> Self {
        Spec { opens: Opens { room: true, ..self.opens }, ..self }
    }

    /// Open to a program paired to read (see [`Opens::read`]).
    const fn read(self) -> Self {
        Spec { opens: Opens { read: true, ..self.opens }, ..self }
    }

    /// The admin's alone among the pages (see [`Opens::password`]).
    const fn password(self) -> Self {
        Spec { opens: Opens { password: true, ..self.opens }, ..self }
    }

    /// By number only for a device paired to run the show (see [`Opens::by_number`]).
    const fn by_number(self) -> Self {
        Spec { opens: Opens { by_number: true, ..self.opens }, ..self }
    }

    /// Carried out by plan and apply (see [`Spec::run`]).
    const fn runs(self, run: &'static super::perform::Run) -> Self {
        Spec { run: Some(run), ..self }
    }

    /// Never reads its song's file again (see [`Spec::song_as_is`]).
    const fn song_as_is(self) -> Self {
        Spec { song_as_is: true, ..self }
    }

    /// Whether it can change what people see now (see [`Spec::seen`]).
    const fn seen(self, seen: Seen) -> Self {
        Spec { seen: Some(seen), ..self }
    }
}

// The params the rows share.
const SONG: Param = Param::Name { key: "song", of: Kind::Song };
const SONGS: Param = Param::Words { key: "songs", most: usize::MAX };
const TITLE: Param = Param::Words { key: "title", most: 1 };
const NEW_NAME: Param = Param::Words { key: "to", most: 1 };
const PLAYLIST: Param = Param::Name { key: "playlist", of: Kind::Playlist };
const IN_PLAYLIST: Param = Param::Optional(&Param::Name { key: "in", of: Kind::Playlist });
const TO_PLAYLIST: Param = Param::Optional(&Param::Name { key: "to", of: Kind::Playlist });
const AT: Param = Param::Optional(&Param::Number { key: "at", min: 1.0, max: f64::MAX, unit: Unit::Place });
const ITEM: Param = Param::Name { key: "item", of: Kind::Item };
const ITEMS: Param = Param::Words { key: "items", most: usize::MAX };
const ITEM_NUMBER: Param = Param::Number { key: "item", min: 1.0, max: f64::MAX, unit: Unit::Place };
const PLACE: Param = Param::Number { key: "to", min: 1.0, max: f64::MAX, unit: Unit::Place };
const SLIDE: Param = Param::Number { key: "slide", min: 1.0, max: f64::MAX, unit: Unit::Place };
const OPT_SLIDE: Param = Param::Optional(&SLIDE);
/// A slide by its number, or a song's by its id, which stays with it when others move.
const OPT_SLIDE_OR_ID: Param =
    Param::Optional(&Param::Number { key: "slide", min: 1.0, max: f64::MAX, unit: Unit::Slide });
const FROM_SLIDE: Param =
    Param::Optional(&Param::Number { key: "--slide", min: 1.0, max: f64::MAX, unit: Unit::Place });
/// Which layer's video, after what it is to do: the media layer's unless it names the
/// Announcements layer's.
const VIDEO_LAYER: Param = Param::Optional(&Param::Choice { key: "--layer", values: &["media", "announcements"] });
/// A slide's number, or `all`.
const SLIDES: Param = Param::Name { key: "slide", of: Kind::Slide };
const OBJECT: Param = Param::Name { key: "object", of: Kind::Object };
const OPT_OBJECT: Param = Param::Optional(&OBJECT);
/// What `object …` reaches the objects of: `slide SONG N`, `prop PROP`, `template THEME TEMPLATE`
/// or `stage LAYOUT`, each name one word (quoted, spaces and all).
const TARGET: Param = Param::Words { key: "target", most: 3 };
/// The kinds `object add` makes, as the editors' Add menu has them (a web page box is its own
/// row: at the computer only; so is a picture, which is copied into the app's pictures).
const OBJECT_KIND: Param = Param::Choice { key: "kind", values: &["text", "shape", "ndi", "airplay", "linked"] };
const LIBRARY: Param = Param::Name { key: "library", of: Kind::Library };
const THEME: Param = Param::Name { key: "theme", of: Kind::Theme };
const TEMPLATE: Param = Param::Name { key: "template", of: Kind::Template };
const VERSION: Param = Param::Name { key: "version", of: Kind::Version };
const SCREEN: Param = Param::Name { key: "screen", of: Kind::Screen };
const LAYOUT: Param = Param::Name { key: "layout", of: Kind::Layout };
/// `--rev` after a list: each thing's revision too, for `--if-rev`.
const REVS: Param = Param::Optional(&Param::Flag { word: "--rev" });
const MESSAGE: Param = Param::Name { key: "message", of: Kind::Message };
const PROP: Param = Param::Name { key: "prop", of: Kind::Prop };
const TIMER: Param = Param::Name { key: "timer", of: Kind::Timer };
const MACRO: Param = Param::Name { key: "macro", of: Kind::Macro };
const STEP: Param = Param::Words { key: "step", most: usize::MAX };
const MEDIA: Param = Param::Name { key: "item", of: Kind::Media };
const FROM_ITEM: Param = Param::Optional(&Param::Name { key: "--from", of: Kind::Media });
const MEDIA_PLAYLIST: Param = Param::Name { key: "playlist", of: Kind::MediaPlaylist };
const IN_MEDIA_PLAYLIST: Param = Param::Name { key: "in", of: Kind::MediaPlaylist };
const AUDIO_PLAYLIST: Param = Param::Name { key: "playlist", of: Kind::AudioPlaylist };
const REFERENCE: Param = Param::Name { key: "reference", of: Kind::Reference };
const BIBLE: Param = Param::Name { key: "bible", of: Kind::Bible };
const VOXLIVE_SCREEN: Param = Param::Name { key: "screen", of: Kind::VoxLiveScreen };
const ON_OFF: Param = Param::Choice { key: "on", values: &["on", "off"] };
const SHOW_KEY: Param = Param::Name { key: "key", of: Kind::ShowKey };
const INPUT: Param = Param::Name { key: "input", of: Kind::Input };
const YES: Param = Param::Flag { word: "--yes" };
/// Next or Previous only while a slide is on the audience's layer; else nothing starts.
const GOING_ON: Param = Param::Optional(&Param::Flag { word: "--going-on" });
/// `--ids`: a list with each thing's id beside its name.
const IDS: Param = Param::Optional(&Param::Flag { word: "--ids" });
const WAIT: Param = Param::Optional(&Param::Flag { word: "--wait" });
const SECONDS: Param = Param::Number { key: "seconds", min: 0.0, max: f64::MAX, unit: Unit::Seconds };
const WAIT_SECONDS: Param = Param::Number { key: "--wait", min: 0.0, max: 30.0, unit: Unit::Seconds };
const UNTIL_SECONDS: Param = Param::Number { key: "--timeout", min: 0.0, max: 60.0, unit: Unit::Seconds };
const PERCENT: Param = Param::Number { key: "volume", min: 0.0, max: 100.0, unit: Unit::Percent };
const PORT: Param = Param::Number { key: "port", min: 1024.0, max: 65535.0, unit: Unit::Port };
const TEXT: Param = Param::Words { key: "text", most: usize::MAX };
// A kind (its name may be two words), a direction (`from-left`, or `from left`) and seconds.
const TRANSITION: Param = Param::Words { key: "transition", most: 5 };
const ANY_SETTINGS: Param = Param::Settings { keys: &[] };
const STYLE: Param = Param::Settings { keys: STYLE_KEYS };
const FRAME: Param = Param::Settings { keys: FRAME_KEYS };
const STYLE_AND_FRAME: Param = Param::Settings { keys: STYLE_AND_FRAME_KEYS };
const OPTIONAL_FILE: Param = Param::Optional(&Param::File { key: "file", exists: true });

const PIXELS: Param = Param::Number { key: "px", min: -100_000.0, max: 100_000.0, unit: Unit::Pixels };
const ON_OFF_VALUE: Param = Param::Choice { key: "value", values: &["on", "off"] };
const COLOUR: Param = Param::Words { key: "colour", most: 1 };
const ANY_WORD: Param = Param::Words { key: "value", most: 1 };

const VALUE: Param = Param::Name { key: "value", of: Kind::Value };
/// A value or a part of one: `NAME`, `NAME.FIELD`, `NAME.2`, `NAME.current.FIELD`.
const VALUE_PATH: Param = Param::Name { key: "path", of: Kind::Value };
const SOURCE: Param = Param::Name { key: "source", of: Kind::Source };
/// An address on the network (`192.168.1.20`, `https://…`) or, for a source of the kind
/// `file`, a file.
const ADDRESS: Param = Param::Words { key: "address", most: 1 };
const SOURCE_KIND: Param = Param::Choice { key: "kind", values: &["fetch", "sse", "websocket", "file"] };
const STRIP: Param = Param::Name { key: "strip", of: Kind::Strip };
const STRIPS: Param = Param::Words { key: "strips", most: usize::MAX };
/// A mix a strip is sent to: `main`, `out1`…, `fx1`….
const BUS: Param = Param::Words { key: "mix", most: 1 };
/// The switcher's number for a camera.
const CAMERA: Param = Param::Number { key: "input", min: 1.0, max: f64::MAX, unit: Unit::Place };
/// Kinds of action (`cut`, `auto`, `program`, `preview`, `dsk-on-air`, `usk`, `macro`, `stream`,
/// `record`, …), or `all`.
const ATEM_SWITCHES: Param = Param::Words { key: "switches", most: usize::MAX };
/// A mix effect other than the first, after the word `me`.
const ATEM_ME: Param =
    Param::Optional(&Param::AfterKey(&Param::Number { key: "me", min: 1.0, max: f64::MAX, unit: Unit::Place }));
/// A switcher's input, by its number or its name.
const ATEM_INPUT: Param = Param::Words { key: "input", most: usize::MAX };
/// One of a switcher's keyers, the first unless said.
const ATEM_KEYER: Param = Param::Optional(&Param::Number { key: "keyer", min: 1.0, max: f64::MAX, unit: Unit::Place });
const DECK_PAGE: Param = Param::Number { key: "page", min: 1.0, max: f64::MAX, unit: Unit::Place };
const DECK_KEY: Param = Param::Number { key: "key", min: 1.0, max: f64::MAX, unit: Unit::Place };

/// A source's settings after its name, each an option before its value.
const SOURCE_OPTIONS: [Param; 9] = [
    Param::Optional(&Param::Choice { key: "--format", values: &["json", "csv", "xml", "rss", "text"] }),
    Param::Optional(&Param::Number { key: "--every", min: 0.0, max: f64::MAX, unit: Unit::Seconds }),
    Param::Optional(&Param::Words { key: "--header", most: 1 }),
    // May hold a token: kept out of the log with every word after the name (`shown_args`), and
    // never shown to a page or an assistant.
    Param::Optional(&Param::Words { key: "--secret-header", most: 1 }),
    Param::Optional(&Param::Words { key: "--map", most: 1 }),
    Param::Optional(&Param::Words { key: "--on", most: 1 }),
    Param::Optional(&Param::Words { key: "--into", most: 1 }),
    Param::Optional(&Param::Words { key: "--subscribe", most: 1 }),
    Param::Optional(&Param::Flag { word: "--paused" }),
];
/// `source add` (or `source add --json {…}`, the same settings as one object) and `source test`
/// with an address.
const SOURCE_NEW: &[Param] = &[
    SOURCE,
    SOURCE_KIND,
    ADDRESS,
    SOURCE_OPTIONS[0],
    SOURCE_OPTIONS[1],
    SOURCE_OPTIONS[2],
    SOURCE_OPTIONS[3],
    SOURCE_OPTIONS[4],
    SOURCE_OPTIONS[5],
    SOURCE_OPTIONS[6],
    SOURCE_OPTIONS[7],
    SOURCE_OPTIONS[8],
];
const SOURCE_CHANGE: &[Param] = &[
    SOURCE,
    SOURCE_OPTIONS[0],
    SOURCE_OPTIONS[1],
    SOURCE_OPTIONS[2],
    SOURCE_OPTIONS[3],
    SOURCE_OPTIONS[4],
    SOURCE_OPTIONS[5],
    SOURCE_OPTIONS[6],
    SOURCE_OPTIONS[7],
    SOURCE_OPTIONS[8],
];
/// An output, by its id (`osc-1`, `files-1`, `webhook-1`): the id names its kind.
const OUTPUT: Param = Param::Words { key: "output", most: 1 };
const PAUSED: Param = Param::Optional(&Param::Flag { word: "--paused" });
/// The parts of the state an output sends, or `all`; the events it sends, or `all`.
const OUTPUT_KEYS: Param = Param::Optional(&Param::Words { key: "--keys", most: 1 });
const OUTPUT_EVENTS: Param = Param::Optional(&Param::Words { key: "--events", most: 1 });
/// `output add osc`: where it sends (`HOST:PORT`), and how.
const OUTPUT_OSC: &[Param] = &[
    Param::Words { key: "address", most: 1 },
    OUTPUT_KEYS,
    Param::Optional(&Param::Number { key: "--rate", min: 1.0, max: f64::MAX, unit: Unit::Count }),
    OUTPUT_EVENTS,
    PAUSED,
];
/// `output add webhook`: the address it posts to, which may hold a key (`shown_args` keeps it
/// out of the log), and the events.
const OUTPUT_WEBHOOK: &[Param] = &[Param::Words { key: "url", most: 1 }, OUTPUT_EVENTS, PAUSED];
/// `deck set`: the key, its words, and its options, each before its value.
const DECK_SET: &[Param] = &[
    DECK_PAGE,
    DECK_KEY,
    Param::Words { key: "label", most: usize::MAX },
    Param::Optional(&Param::Words { key: "--color", most: 1 }),
    // `prop NAME` or `item N`: what lights the key.
    Param::Optional(&Param::Words { key: "--on", most: 2 }),
    Param::Optional(&Param::Words { key: "--do", most: usize::MAX }),
    Param::Optional(&Param::Words { key: "--then", most: usize::MAX }),
    Param::Optional(&Param::Words { key: "--when-on", most: usize::MAX }),
];

/// `slide style`'s keys (`slide_cli::STYLE_KEYS`).
const STYLE_KEYS: &[Key] = &[
    Key { key: "font", value: ANY_WORD },
    Key { key: "size", value: Param::Number { key: "size", min: 1.0, max: 1000.0, unit: Unit::Pixels } },
    Key { key: "weight", value: ANY_WORD },
    Key { key: "italic", value: ON_OFF_VALUE },
    Key { key: "underline", value: ON_OFF_VALUE },
    Key { key: "strike", value: ON_OFF_VALUE },
    Key { key: "shadow", value: ON_OFF_VALUE },
    Key { key: "color", value: COLOUR },
    Key { key: "outline", value: Param::Number { key: "outline", min: 0.0, max: 100.0, unit: Unit::Pixels } },
    Key { key: "outline_color", value: COLOUR },
    Key { key: "align", value: Param::Choice { key: "align", values: &["left", "center", "right", "justify"] } },
    Key { key: "valign", value: Param::Choice { key: "valign", values: &["top", "middle", "bottom"] } },
    Key {
        key: "caps",
        value: Param::Choice { key: "caps", values: &["none", "all_caps", "lowercase", "title_case", "start_case"] },
    },
    Key {
        key: "scaling",
        value: Param::Choice {
            key: "scaling",
            values: &["none", "text_down", "text_up", "text_up_or_down", "container_up_or_down"],
        },
    },
    Key {
        key: "line_transform",
        value: Param::Choice {
            key: "line_transform",
            values: &[
                "none",
                "remove_line_returns",
                "replace_line_returns",
                "one_word_per_line",
                "one_character_per_line",
            ],
        },
    },
    Key { key: "line_height", value: Param::Number { key: "line_height", min: 0.1, max: 10.0, unit: Unit::Count } },
    Key {
        key: "letter_spacing",
        value: Param::Number { key: "letter_spacing", min: -50.0, max: 200.0, unit: Unit::Pixels },
    },
    Key {
        key: "paragraph_spacing",
        value: Param::Number { key: "paragraph_spacing", min: 0.0, max: 500.0, unit: Unit::Pixels },
    },
    Key { key: "baseline", value: Param::Number { key: "baseline", min: -500.0, max: 500.0, unit: Unit::Pixels } },
];

const FRAME_KEYS: &[Key] = &[
    Key { key: "x", value: PIXELS },
    Key { key: "y", value: PIXELS },
    Key { key: "w", value: PIXELS },
    Key { key: "h", value: PIXELS },
];

/// What a template is used for: `for=songs|bible|both|none`.
const TEMPLATE_FOR_KEYS: &[Key] =
    &[Key { key: "for", value: Param::Choice { key: "for", values: &["songs", "bible", "both", "none"] } }];

/// A theme box takes both: its look and its place.
const STYLE_AND_FRAME_KEYS: &[Key] = &[
    Key { key: "font", value: ANY_WORD },
    Key { key: "size", value: Param::Number { key: "size", min: 1.0, max: 1000.0, unit: Unit::Pixels } },
    Key { key: "weight", value: ANY_WORD },
    Key { key: "color", value: COLOUR },
    Key { key: "align", value: Param::Choice { key: "align", values: &["left", "center", "right", "justify"] } },
    Key { key: "x", value: PIXELS },
    Key { key: "y", value: PIXELS },
    Key { key: "w", value: PIXELS },
    Key { key: "h", value: PIXELS },
];

/// `screen set`'s keys, as its help lists them.
const SCREEN_KEYS: &[Key] = &[
    Key { key: "name", value: ANY_WORD },
    Key { key: "output", value: ANY_WORD },
    Key { key: "mode", value: ANY_WORD },
    Key { key: "keyer", value: Param::Choice { key: "keyer", values: &["off", "external", "internal"] } },
    Key { key: "kind", value: Param::Choice { key: "kind", values: &["audience", "stage"] } },
    Key { key: "layers", value: ANY_WORD },
    Key { key: "color", value: COLOUR },
    Key { key: "edges", value: ANY_WORD },
    // For a screen that uses a part of its display, or is of another shape than the slides.
    Key { key: "part", value: ANY_WORD },
    Key { key: "picture", value: Param::Choice { key: "picture", values: &["whole", "fill"] } },
    Key { key: "keep", value: Param::Choice { key: "keep", values: &["top", "middle", "bottom", "left", "right"] } },
    Key { key: "theme", value: ANY_WORD },
    Key { key: "layout", value: ANY_WORD },
    Key { key: "background", value: Param::Choice { key: "background", values: &["solid", "see-through"] } },
    Key { key: "alpha", value: Param::Choice { key: "alpha", values: &["straight", "premultiplied"] } },
    Key { key: "key", value: ANY_WORD },
    Key { key: "sound", value: ON_OFF_VALUE },
    // An NDI screen's pictures a second.
    Key { key: "rate", value: Param::Choice { key: "rate", values: &["29.97", "30", "59.94", "60", "25", "50"] } },
    Key { key: "voxlive", value: ON_OFF_VALUE },
    // The screen's own switch, as on its card in Settings › Screens.
    Key { key: "on", value: ON_OFF_VALUE },
];

/// `settings set`'s keys, as its help lists them.
const SETTINGS_KEYS: &[Key] = &[
    Key { key: "transition", value: ANY_WORD },
    Key { key: "media_transition", value: ANY_WORD },
    Key { key: "copyright", value: Param::Choice { key: "copyright", values: &["never", "first", "last", "every"] } },
    Key { key: "ccli_licence", value: ANY_WORD },
    Key { key: "continuous", value: ON_OFF_VALUE },
    Key { key: "end_mark", value: ON_OFF_VALUE },
    // The main theme's end of song look, as Settings › Slides › Change how it looks… sets it.
    Key {
        key: "end_look_mark",
        value: Param::Choice {
            key: "end_look_mark",
            values: &["star", "dash", "degree", "bullet", "dot", "small-square", "square"],
        },
    },
    Key {
        key: "end_look_size",
        value: Param::Number { key: "end_look_size", min: 40.0, max: 160.0, unit: Unit::Percent },
    },
    Key { key: "end_look_colour", value: ANY_WORD },
    Key { key: "end_look_place", value: Param::Choice { key: "end_look_place", values: &["under", "bottom"] } },
    Key { key: "end_look_under", value: Param::Choice { key: "end_look_under", values: &["each", "last"] } },
    // The church's languages, top first, as the setup's Languages step keeps them.
    Key { key: "church_languages", value: ANY_WORD },
    Key { key: "view", value: Param::Choice { key: "view", values: &["grid", "words", "table"] } },
    // View › Size; or so many across, whatever size the slides are then.
    Key { key: "slide_size", value: Param::Choice { key: "slide_size", values: &["small", "medium", "large"] } },
    Key { key: "columns", value: Param::Number { key: "columns", min: 2.0, max: 7.0, unit: Unit::Count } },
    // Settings › Slides › In your window › Interface size, in %.
    Key {
        key: "interface_size",
        value: Param::Choice { key: "interface_size", values: &["auto", "80", "90", "100", "125", "150", "175"] },
    },
    // The name a screens-only copy shows on its waiting screen.
    Key { key: "room_name", value: ANY_WORD },
    // Settings › Keys › Show keys on buttons, and the switch at the foot of the key list.
    Key { key: "keys_on_buttons", value: ON_OFF_VALUE },
    // The Edit view's Live Edit, off again at every start, as its checkbox is.
    Key { key: "live_edit", value: ON_OFF_VALUE },
];

/// The settings that change nothing people see now: the window's own, and what counts from the next
/// slide on. Live Edit switched on opens the screens to every edit after it; off, it closes them.
const SETTINGS_UNSEEN: &[&str] = &[
    "transition",
    "media_transition",
    "view",
    "slide_size",
    "columns",
    "interface_size",
    "keys_on_buttons",
    "live_edit=off",
];

const BIBLE_OPTIONS_KEYS: &[Key] = &[
    Key { key: "verses", value: ON_OFF_VALUE },
    Key { key: "break", value: ON_OFF_VALUE },
    Key { key: "translation", value: ON_OFF_VALUE },
    Key { key: "reference", value: Param::Choice { key: "reference", values: &["verse", "passage", "last", "none"] } },
];

const SONG_INFO_KEYS: &[Key] = &[
    Key { key: "artist", value: ANY_WORD },
    Key { key: "author", value: ANY_WORD },
    Key { key: "publisher", value: ANY_WORD },
    Key { key: "year", value: ANY_WORD },
    Key { key: "ccli", value: ANY_WORD },
];

const MEDIA_SET_KEYS: &[Key] = &[
    Key { key: "scaling", value: Param::Choice { key: "scaling", values: &["fit", "fill", "stretch"] } },
    Key { key: "loop", value: ON_OFF_VALUE },
];

const MESSAGE_KEYS: &[Key] = &[
    Key { key: "text", value: ANY_WORD },
    Key { key: "leaves", value: ANY_WORD },
    Key { key: "name", value: ANY_WORD },
    Key { key: "look", value: Param::Choice { key: "look", values: &["band", "box", "lower_third"] } },
];

/// A prop's settings in the Props tab (its picture has a row of its own: it can be undone).
const PROP_KEYS: &[Key] =
    &[Key { key: "name", value: ANY_WORD }, Key { key: "clears", value: Param::Words { key: "clears", most: 1 } }];

/// A build's settings, after `object build … in|out [EFFECT]`, as the Animation tab has them.
const BUILD_KEYS: &[Key] = &[
    Key { key: "side", value: Param::Choice { key: "side", values: &["left", "right", "top", "bottom"] } },
    Key { key: "seconds", value: Param::Number { key: "seconds", min: 0.0, max: 10.0, unit: Unit::Seconds } },
    Key { key: "delay", value: Param::Number { key: "delay", min: 0.0, max: 30.0, unit: Unit::Seconds } },
    Key { key: "start", value: Param::Choice { key: "start", values: &["slide", "click"] } },
    Key { key: "paragraphs", value: ON_OFF_VALUE },
];

/// A live value's settings (`live_values::options`); `name=` with `value edit` only.
const VALUE_KEYS: &[Key] = &[
    Key { key: "kind", value: Param::Choice { key: "kind", values: &["text", "number", "picture", "record", "list"] } },
    Key { key: "decimals", value: Param::Number { key: "decimals", min: 0.0, max: f64::MAX, unit: Unit::Count } },
    Key { key: "grouping", value: ON_OFF_VALUE },
    Key { key: "prefix", value: ANY_WORD },
    Key { key: "suffix", value: ANY_WORD },
    // Seconds, or `off`.
    Key { key: "stale", value: ANY_WORD },
    // `keep`, `hide` or `text:…`.
    Key { key: "when_stale", value: ANY_WORD },
    Key { key: "pictures", value: ANY_WORD },
    // Seconds, or `off`.
    Key { key: "every", value: ANY_WORD },
    Key { key: "name", value: ANY_WORD },
];

/// Every command shape, in the order of `control::HELP`.
pub const CATALOG: &[Spec] = &[
    // What is going on.
    row("status", Show, &["status"], Read, Everyone)
        .read()
        .room()
        .says("What is on screen, what is next, and what is playing.")
        .ex(&["status"]),
    // A page is sent each change as it happens, and a wait holds a place on the app's main thread.
    row("status.wait", Show, &["status"], Read, Admin)
        .params(&[WAIT_SECONDS, Param::Optional(&Param::Name { key: "--since", of: Kind::Token })])
        .says("The same, once something changes, or when the seconds are up.")
        .ex(&["status --wait 5", "status --wait 5 --since 0123456789abcdef"]),
    // Held as a status wait is, so a script asks once: for the command line, as a wait is.
    row("until", Show, &["until"], Read, Admin)
        .params(&[Param::Words { key: "condition", most: usize::MAX }, Param::Optional(&UNTIL_SECONDS)])
        .says("Answered once a job is done, a track, video, screen or connection is as named, or refused with timeout.")
        .ex(&["until job 3", "until audio at 30 --timeout 40", "until screen Main good", "until voxlive connected"]),
    row("songs", Songs, &["songs"], Read, Everyone).read().room().says("Every song in the library.").ex(&["songs"]),
    row("slides", Slides, &["slides"], Read, Everyone)
        .read()
        .room()
        .params(&[SONG])
        .says("A song's slides.")
        .ex(&["slides \"Amazing Grace\"", "slides 3"]),
    row("playlists", Playlists, &["playlists"], Read, Everyone)
        .params(&[REVS])
        .read()
        .room()
        .says("The playlists; with --rev, each one's revision and the order's.")
        .ex(&["playlists", "playlists --rev"]),
    row("playlist", Playlists, &["playlist"], Read, Everyone)
        .by_number()
        .read()
        .room()
        .params(&[Param::Optional(&PLAYLIST)])
        .says("A playlist's items: the one in front, or the one named.")
        .ex(&["playlist", "playlist 2", "playlist Sunday"]),
    row("media", Media, &["media"], Read, Everyone)
        .params(&[IDS])
        .read()
        .room()
        .says("The pictures and videos of the media bin; with --ids, each one's id and kind.")
        .ex(&["media", "media --ids"]),
    row("themes", Themes, &["themes"], Read, Everyone)
        .params(&[REVS, IDS])
        .read()
        .room()
        .says("The themes; with --ids or --rev, each one's number, id and revision.")
        .ex(&["themes", "themes --ids", "themes --rev"]),
    row("screens", Screens, &["screens"], Read, Everyone)
        .read()
        .says("Each screen and what it is doing.")
        .ex(&["screens"]),
    row("ready", Show, &["ready"], Read, NotButtons)
        .read()
        .params(&[Param::Optional(&PLAYLIST)])
        .says("Whether all is well for the service: the screens, the sound, a playlist's files and words, and saving.")
        .since(UNRELEASED)
        .ex(&["ready", "ready Sunday"]),
    row("timers", Timers, &["timers"], Read, Everyone).read().room().says("The timers.").ex(&["timers"]),
    row("messages", Messages, &["messages"], Read, Everyone).read().room().says("The messages.").ex(&["messages"]),
    row("props", Props, &["props"], Read, Everyone).read().room().says("The props.").ex(&["props"]),
    row("macros", Macros, &["macros"], Read, Everyone).read().room().says("The macros.").ex(&["macros"]),
    row("audio", Media, &["audio"], Read, Everyone)
        .read()
        .room()
        .says("What the audio player is playing.")
        .ex(&["audio"]),
    row("menu", Settings, &["menu"], Read, Everyone).room().says("The menu bar's items.").ex(&["menu"]),
    row("slides.item", Slides, &["slides", "item"], Read, Everyone)
        .read()
        .room()
        .params(&[ITEM_NUMBER, IN_PLAYLIST])
        .says("The slides of a playlist's item: a song, or a saved Bible passage.")
        .ex(&["slides item 2", "slides item 2 in Sunday"]),
    row("slides.full", Slides, &["slides"], Read, Everyone)
        .read()
        .room()
        .params(&[SONG, Param::Flag { word: "--full" }])
        .says("Every slide of a song with its objects and looks, in one go.")
        .ex(&["slides \"Amazing Grace\" --full"]),
    // Running the show.
    row("next", Show, &["next"], Live, Everyone).shows()
        .runs(&SHOW)
        .room()
        .params(&[GOING_ON])
        .says("The next slide on screen.")
        .ex(&["next", "next --going-on"]),
    row("previous", Show, &["previous"], Live, Everyone).shows()
        .runs(&SHOW)
        .room()
        .params(&[GOING_ON])
        .says("The slide before on screen.")
        .ex(&["previous", "previous --going-on"]),
    row("first", Show, &["first"], Live, Everyone).shows().runs(&SHOW).room().says("The open item's first slide on screen.").ex(&["first"]),
    row("last", Show, &["last"], Live, Everyone).shows().runs(&SHOW).room().says("The open item's last slide on screen.").ex(&["last"]),
    row("next.aim", Show, &["next"], Live, Everyone).shows()
        .runs(&SHOW)
        .room()
        .params(&[
            Param::Name { key: "--aim", of: Kind::Item },
            Param::Optional(&Param::Name { key: "--rev", of: Kind::Rev }),
            GOING_ON,
        ])
        .says("Next, as if that item of the playlist in front were the open one.")
        .ex(&["next --aim 2", "next --aim 2 --rev 0123456789abcdef", "next --aim 2 --going-on"]),
    row("previous.aim", Show, &["previous"], Live, Everyone).shows()
        .runs(&SHOW)
        .room()
        .params(&[
            Param::Name { key: "--aim", of: Kind::Item },
            Param::Optional(&Param::Name { key: "--rev", of: Kind::Rev }),
            GOING_ON,
        ])
        .says("Previous, as if that item of the playlist in front were the open one.")
        .ex(&["previous --aim 2", "previous --aim 2 --going-on"]),
    row("go.aim", Show, &["go"], Live, Everyone).shows()
        .room()
        .params(&[
            Param::Name { key: "--aim", of: Kind::Item },
            OPT_SLIDE_OR_ID,
            Param::Optional(&Param::Name { key: "--rev", of: Kind::Rev }),
        ])
        .says("A slide of that item of the playlist in front on screen, leaving the window's open item alone.")
        .ex(&["go --aim 2", "go --aim 2 3"]),
    // The window's Hide the Words and Show Again keys, carried out as the keys are.
    row("words.hide", Show, &["words", "hide"], Live, Everyone).shows()
        .room_at_a_box()
        .runs(&SHOW)
        .since(UNRELEASED)
        .says("The words off the slide on screen; its background and media stay.")
        .ex(&["words hide"]),
    row("words.show", Show, &["words", "show"], Live, Everyone).shows()
        .room_at_a_box()
        .since(UNRELEASED)
        .says("The hidden words back on, or else the slide the last clear took off.")
        .ex(&["words show"]),
    // Everything a slide's clicks still bring, in one go (`Command::ShowAll`).
    row("show-all", Show, &["show-all"], Live, Everyone).shows()
        .room()
        .runs(&SHOW)
        .since(UNRELEASED)
        .says("The slide on screen as it is after its last click.")
        .ex(&["show-all"]),
    // The slide picked to go on screen next, as a click set to pick picks one; Enter, and
    // `show-picked`, put it on (one function for both: `App::enter_does`).
    row("pick", Show, &["pick"], Read, Everyone)
        .room_at_a_box()
        .since(UNRELEASED)
        .says("The slide picked to go on screen next.")
        .ex(&["pick"]),
    row("pick.slide", Show, &["pick"], Live, Everyone)
        .room_at_a_box()
        .params(&[SLIDE])
        .since(UNRELEASED)
        .says("Pick a slide of the song the window shows (a verse in the Bible view) to go on screen next.")
        .ex(&["pick 3"]),
    row("pick.step", Show, &["pick"], Live, Everyone)
        .room_at_a_box()
        .params(&[Param::Choice { key: "step", values: &["next", "previous", "prev"] }])
        .since(UNRELEASED)
        .says("Move the pick to the next slide in the order sung, or the one before.")
        .ex(&["pick next", "pick previous"]),
    row("show-picked", Show, &["show-picked"], Live, Everyone).shows()
        .since(UNRELEASED)
        .says("What Enter puts on screen: the slide picked, else the open item from its first slide.")
        .ex(&["show-picked"]),
    row("group", Show, &["group"], Live, Everyone).shows()
        .room()
        .params(&[
            Param::Name { key: "name", of: Kind::Group },
            Param::Optional(&Param::Name { key: "in", of: Kind::Song }),
        ])
        .says("A group's first slide on screen.")
        .ex(&["group C", "group Chorus in \"Amazing Grace\""]),
    row("hotkey", Show, &["hotkey"], Live, Everyone).shows()
        .runs(&SHOW)
        .room()
        .params(&[Param::Words { key: "key", most: 1 }])
        .says("The slide with that hot key on screen.")
        .ex(&["hotkey A"]),
    row("playlist.go", Show, &["playlist", "go"], Live, Everyone).shows()
        .room()
        .params(&[ITEM, OPT_SLIDE, IN_PLAYLIST])
        .says("Open a playlist's item as a click does, and a slide of it on screen.")
        .ex(&["playlist go 2", "playlist go 2 3 in Sunday"]),
    row("continuous", Show, &["continuous"], Live, Everyone)
        .runs(&SHOW)
        .room()
        .params(&[ON_OFF])
        .says("After a song's last slide, go on to the playlist's next item, or not.")
        .ex(&["continuous on"]),
    // The media layer's video, or with `--layer announcements` the Announcements layer's, as
    // the preview block's row has the keys of either.
    row("video.status", Media, &["video", "status"], Read, NotButtons)
        .room()
        .params(&[VIDEO_LAYER])
        .says("The video playing: where it is, how long it is, its sound.")
        .ex(&["video status", "video status --layer announcements"]),
    row("video.play", Media, &["video", "play"], Live, Everyone).shows().runs(&MEDIA_ROWS)
        .room()
        .params(&[VIDEO_LAYER])
        .says("Play the video.")
        .ex(&["video play", "video play --layer announcements"]),
    row("video.pause", Media, &["video", "pause"], Live, Everyone).shows().runs(&MEDIA_ROWS)
        .room()
        .params(&[VIDEO_LAYER])
        .says("Pause the video.")
        .ex(&["video pause", "video pause --layer announcements"]),
    row("video.restart", Media, &["video", "restart"], Live, Everyone).shows().runs(&MEDIA_ROWS)
        .room()
        .params(&[VIDEO_LAYER])
        .says("Play the video from its start.")
        .ex(&["video restart", "video restart --layer media"]),
    row("video.seek", Media, &["video", "seek"], Live, Everyone).shows().runs(&MEDIA_ROWS)
        .room()
        .params(&[SECONDS, VIDEO_LAYER])
        .says("Go to a time in the video.")
        .ex(&["video seek 30", "video seek 30 --layer announcements"]),
    // Kept with the item, as `video end` is.
    row("video.loop", Media, &["video", "loop"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[ON_OFF, VIDEO_LAYER])
        .says("Loop the video, or not.")
        .ex(&["video loop on"]).seen(Seen::Always),
    row("video.mute", Media, &["video", "mute"], Live, Everyone).runs(&MEDIA_ROWS)
        .room()
        .params(&[ON_OFF, VIDEO_LAYER])
        .says("Mute the video's sound, or not.")
        .ex(&["video mute on", "video mute off --layer announcements"]),
    row("video.end", Media, &["video", "end"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[Param::Choice { key: "end", values: &["stop", "clear", "loop", "next"] }, VIDEO_LAYER])
        .says("What the video does at its end.")
        .ex(&["video end next", "video end loop --layer announcements"]).seen(Seen::Always),
    row("video.starts-at", Media, &["video", "starts-at"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[Param::Words { key: "where", most: 1 }, VIDEO_LAYER])
        .says("Where the video starts: here, a time, or its own start.")
        .ex(&["video starts-at 5"]).seen(Seen::Always),
    row("video.ends-at", Media, &["video", "ends-at"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[Param::Words { key: "where", most: 1 }, VIDEO_LAYER])
        .says("Where the video ends: here, a time, or its own end.")
        .ex(&["video ends-at here"]).seen(Seen::Always),
    // Every video's level, on either layer, as VOLUME under the preview and Settings › Sound set
    // it (kept with the settings, as the audio's volume is).
    row("video.level", Media, &["video", "level"], Read, Everyone)
        .room_at_a_box()
        .since(UNRELEASED)
        .says("Every video's level, from 0 to 100.")
        .ex(&["video level"]),
    row("video.level-set", Media, &["video", "level"], Live, Everyone).runs(&MEDIA_ROWS)
        .room_at_a_box()
        .params(&[PERCENT])
        .since(UNRELEASED)
        .says("Every video's level, on either layer, from 0 to 100.")
        .ex(&["video level 80"]),
    row("media.next", Media, &["media", "next"], Live, Everyone).shows().runs(&MEDIA_ROWS)
        .room()
        .says("The next picture or video behind the words.")
        .ex(&["media next"]),
    row("media.previous", Media, &["media", "previous"], Live, Everyone).shows().runs(&MEDIA_ROWS)
        .room()
        .says("The picture or video before behind the words.")
        .ex(&["media previous"]),
    row("media.set", Media, &["media", "set"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[MEDIA, Param::Settings { keys: MEDIA_SET_KEYS }])
        .says("How a picture or video fills the screen, and whether it loops.")
        .ex(&["media set 2 scaling=fill loop=on"]).seen(Seen::Always),
    row("stage.message", Stage, &["stage", "message"], Live, Everyone).shows()
        .runs(&STAGE_ROWS)
        .room()
        .params(&[TEXT])
        .says("Words for the stage screens only.")
        .ex(&["stage message \"Two minutes\""]),
    row("stage.message-clear", Stage, &["stage", "message", "clear"], Live, Everyone).shows()
        .runs(&STAGE_ROWS)
        .room()
        .says("Take the stage screens' words off.")
        .ex(&["stage message clear"]),
    row("stage.layouts", Stage, &["stage", "layouts"], Read, Everyone)
        .room()
        .logged()
        .says("The stage layouts.")
        .ex(&["stage layouts"]),
    row("stage.layout", Stage, &["stage", "layout"], Live, Everyone).beside()
        .runs(&STAGE_ROWS)
        .room()
        .params(&[SCREEN, LAYOUT])
        .says("Which layout a stage screen shows.")
        .ex(&["stage layout Stage Lyrics"]),
    row("stage.objects", Stage, &["stage", "objects"], Read, Everyone)
        .room()
        .logged()
        .params(&[LAYOUT])
        .says("A stage layout's objects, what each shows and where.")
        .ex(&["stage objects Lyrics"]),
    row("stage.picture", Stage, &["stage", "picture"], Edit, NotButtons)
        .runs(&STAGE_ROWS)
        .room()
        .params(&[LAYOUT, Param::Words { key: "shows", most: 1 }])
        .says("A picture of what an audience screen shows, live, on a stage layout.")
        .ex(&["stage picture Lyrics main"]).seen(Seen::Always),
    row("stage.frame", Stage, &["stage", "frame"], Edit, NotButtons)
        .runs(&STAGE_ROWS)
        .room()
        .params(&[LAYOUT, OBJECT, FRAME])
        .says("Where one of a stage layout's objects sits.")
        .ex(&["stage frame Lyrics 1 x=0 y=0 w=960 h=540"]).seen(Seen::Always),
    // The Stage editor's keys over its list of layouts.
    row("stage.layout-new", Stage, &["stage", "layout", "new"], Edit, NotButtons)
        .runs(&STAGE_ROWS)
        .room()
        .params(&[Param::Optional(&TITLE)])
        .since(UNRELEASED)
        .says("A stage layout, as the Stage editor's New makes it.")
        .ex(&["stage layout new", "stage layout new Band"]).seen(Seen::Never),
    row("stage.layout-duplicate", Stage, &["stage", "layout", "duplicate"], Edit, NotButtons)
        .runs(&STAGE_ROWS)
        .room()
        .params(&[LAYOUT, Param::Optional(&Param::Words { key: "as", most: usize::MAX })])
        .since(UNRELEASED)
        .says("A copy of a stage layout, after it.")
        .ex(&["stage layout duplicate Lyrics", "stage layout duplicate Lyrics as Band"]).seen(Seen::Never),
    row("stage.layout-delete", Stage, &["stage", "layout", "delete"], Remove, NotButtons)
        .runs(&STAGE_ROWS)
        .params(&[LAYOUT])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("Delete a stage layout at once, as the Stage editor does; undo puts it back.")
        .ex(&["stage layout delete Band"]),
    row("stage.layout-rename", Stage, &["stage", "layout", "rename"], Edit, NotButtons)
        .runs(&STAGE_ROWS)
        .room()
        .params(&[LAYOUT, NEW_NAME])
        .since(UNRELEASED)
        .says("Rename a stage layout.")
        .ex(&["stage layout rename Lyrics to Words"]).seen(Seen::Never),
    row("stage.layout-move", Stage, &["stage", "layout", "move"], Edit, NotButtons)
        .runs(&STAGE_ROWS)
        .room()
        .params(&[LAYOUT, Param::Words { key: "place", most: 1 }])
        .since(UNRELEASED)
        .says("Move a stage layout up or down the list, or to a place in it.")
        .ex(&["stage layout move Band up", "stage layout move Band 1"]).seen(Seen::Always),
    row("test", Screens, &["test"], Live, Everyone).beside()
        .runs(&SCREEN_ROWS)
        .room()
        .params(&[
            Param::Choice {
                key: "pattern",
                values: &["bars", "grid", "white", "wall", "off", "colorbars", "colourbars"],
            },
            Param::Optional(&SCREEN),
        ])
        .says("A test pattern on the audience screens, the wall test picture on every screen or one, or none.")
        .ex(&["test bars", "test wall", "test wall Main", "test off"]),
    row("go", Show, &["go"], Live, Everyone).shows()
        .runs(&SHOW)
        .room()
        .params(&[SONG, OPT_SLIDE_OR_ID])
        .says("Put a song's slide on screen.")
        .ex(&["go \"Amazing Grace\"", "go \"Amazing Grace\" 2"]),
    row("select", Show, &["select"], Live, Everyone)
        .runs(&SHOW)
        .room()
        .params(&[SONG])
        .says("Show a song's slides in the window without putting anything on screen.")
        .ex(&["select \"Amazing Grace\""]),
    row("clear", Show, &["clear"], Live, Everyone).shows()
        .runs(&SHOW)
        .room()
        .params(&[Param::Optional(&Param::Choice {
            key: "layer",
            values: &[
                "all",
                "slide",
                "media",
                "props",
                "messages",
                "audio",
                "announcements",
                "slides",
                "message",
                "announcement",
            ],
        })])
        .says("Take everything off the screens, or one layer.")
        .ex(&["clear", "clear all", "clear slide"]),
    row("audience", Show, &["audience"], Live, Everyone).shows()
        .runs(&SHOW)
        .room()
        .params(&[ON_OFF])
        .says("Switch the audience screens on or off.")
        .ex(&["audience on"]),
    row("stage", Show, &["stage"], Live, Everyone).beside()
        .runs(&SHOW)
        .room()
        .params(&[ON_OFF])
        .says("Switch the stage screens on or off.")
        .ex(&["stage on"]),
    row("identify", Screens, &["identify"], Live, Everyone).beside()
        .runs(&SCREEN_ROWS)
        .room()
        .params(&[ON_OFF])
        .says("Show each screen's name on it, or stop.")
        .ex(&["identify on"]),
    row("view", Show, &["view"], Live, Everyone)
        .runs(&SHOW)
        .room()
        .params(&[Param::Choice { key: "view", values: &["service", "bible", "edit", "themes", "show"] }])
        .says("Which view the operator's window shows.")
        .ex(&["view service", "view themes"]),
    // Layers and controls.
    row("media.show", Media, &["media", "show"], Live, Everyone).shows()
        .room()
        .params(&[MEDIA])
        .finishes(Camera)
        .says("A picture or video of the media bin behind the words.")
        .ex(&["media show 2", "media show Sunrise"]),
    row("media.add", Media, &["media", "add"], Prepare, Computer)
        .params(&[Param::File { key: "files", exists: true }])
        .says("Add pictures and videos to the media bin.")
        .ex(&["media add sunrise.jpg"]),
    // Adds the backgrounds that come with the app: no file is named, but a page may not.
    row("media.samples", Media, &["media", "samples"], Prepare, Admin)
        .says("Add the sample backgrounds to the media bin.")
        .ex(&["media samples"]).seen(Seen::Never),
    row("media.delete", Media, &["media", "delete"], Remove, NotButtons).runs(&MEDIA_ROWS)
        .room_at_a_box()
        .params(&[MEDIA, YES])
        .undo(Irreversible)
        .says("Delete pictures or videos from the media bin: one, or several (1,3,5, 2-4, #IDs) found first.")
        .ex(&["media delete 2 --yes", "media delete 1,3 --yes"]),
    // The same picture from another place: nothing on the screens changes.
    row("media.copy", Media, &["media", "copy"], Edit, NotButtons)
        .params(&[MEDIA])
        .finishes(Job)
        .since(UNRELEASED)
        .says("Copy a picture's or video's file into the library, so that it shows without its drive.")
        .ex(&["media copy 2"]).seen(Seen::Never),
    row("media.move", Media, &["media", "move"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[MEDIA, Param::Choice { key: "move", values: &["earlier", "later"] }])
        .says("Move a picture or video earlier or later in the media bin.")
        .ex(&["media move 2 earlier"]).seen(Seen::Never),
    row("media.move-to", Media, &["media", "move"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[MEDIA, PLACE])
        .says("Move a picture or video to a place in the media bin.")
        .ex(&["media move 2 to 1"]).seen(Seen::Never),
    // The video inputs, as the window's Add a video input offers them; asking looks for them
    // a while, as that window does. A room phone is offered the network's alone
    // (`App::inputs_with_devices`).
    row("inputs", Media, &["inputs"], Read, Everyone)
        .room()
        .since(UNRELEASED)
        .says("The video inputs to add: NDI sources on the network, this computer's cameras and capture cards, and AirPlay.")
        .ex(&["inputs"]),
    row("media.input.add", Media, &["media", "input", "add"], Prepare, NotButtons)
        .room()
        .since(UNRELEASED)
        .params(&[INPUT])
        .says("A tile for a video input, at the end of the media bin, named after it.")
        .ex(&["media input add \"Camera 1\"", "media input add 2"]).seen(Seen::Never),
    row("media.input.set", Media, &["media", "input", "set"], Edit, NotButtons)
        .room()
        .since(UNRELEASED)
        .params(&[MEDIA, Param::Name { key: "to", of: Kind::Input }])
        .says("Another input for an input tile; on the screens too, if it is up.")
        .ex(&["media input set \"Camera 1\" to \"STREAM-PC (Camera 2)\""]).seen(Seen::Always),
    row("media.input.rename", Media, &["media", "input", "rename"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .since(UNRELEASED)
        .params(&[MEDIA, Param::Optional(&NEW_NAME)])
        .says("An input tile's name; left out, its input's own name again.")
        .ex(&["media input rename \"Camera 1\" to Pulpit", "media input rename Pulpit"]).seen(Seen::Never),
    row("media.input.mute", Media, &["media", "input", "mute"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .since(UNRELEASED)
        .params(&[MEDIA, ON_OFF])
        .says("Whether an input tile's sound is heard when it is up.")
        .ex(&["media input mute Pulpit on"]).seen(Seen::Always),
    row("backdrop", Media, &["backdrop"], Read, Admin)
        .says("The picture the screens show where they would be black.")
        .ex(&["backdrop"]),
    row("backdrop.set", Media, &["backdrop", "set"], Configure, Computer).shows()
        .params(&[
            Param::File { key: "picture", exists: true },
            Param::Optional(&Param::Choice { key: "fit", values: &["--fit", "--fill"] }),
            Param::Optional(&Param::Choice { key: "keep", values: &["--keep", "--no-keep"] }),
        ])
        .says("The backdrop: a picture file or a media bin item.")
        .ex(&["backdrop set sunrise.jpg --fill"]),
    row("backdrop.clear", Media, &["backdrop", "clear"], Configure, Admin).shows().runs(&MEDIA_ROWS)
        .says("Take the backdrop off.")
        .ex(&["backdrop clear"]).seen(Seen::Always),
    // Alone, the media playlists' names, which the help doesn't show apart.
    row("media-playlist", Media, &["media-playlist"], Read, Everyone)
        .read()
        .room()
        .since(UNRELEASED)
        .params(&[IDS])
        .says("The media playlists; with --ids, each one's id.")
        .ex(&["media-playlist", "media-playlist --ids"]),
    row("media-playlist.play", Media, &["media-playlist", "play"], Live, Everyone).shows()
        .room()
        .params(&[MEDIA_PLAYLIST])
        .says("Play a media playlist behind the words, or on the Announcements layer when it is set to always play there.")
        .ex(&["media-playlist play Loop"]),
    row("media-playlist.stop", Media, &["media-playlist", "stop"], Live, Everyone).shows().runs(&MEDIA_ROWS)
        .room()
        .says("Stop the media playlist playing.")
        .ex(&["media-playlist stop"]),
    row("message.show", Messages, &["message", "show"], Live, Everyone).shows()
        .runs(&MESSAGE_ROWS)
        .room()
        .params(&[MESSAGE])
        .says("Show a message.")
        .ex(&["message show Welcome"]),
    row("message.hide", Messages, &["message", "hide"], Live, Everyone).shows()
        .runs(&MESSAGE_ROWS)
        .room()
        .params(&[Param::Optional(&MESSAGE)])
        .says("Take the message that is up off, or that message only.")
        .ex(&["message hide", "message hide Welcome"]),
    row("prop.show", Props, &["prop", "show"], Live, Everyone).shows()
        .runs(&PROP_ROWS)
        .room()
        .params(&[PROP])
        .says("Show a prop.")
        .ex(&["prop show Logo"]),
    row("prop.hide", Props, &["prop", "hide"], Live, Everyone).shows()
        .runs(&PROP_ROWS)
        .room()
        .params(&[PROP])
        .says("Take a prop off.")
        .ex(&["prop hide Logo"]),
    row("timer.start", Timers, &["timer", "start"], Live, Everyone).shows()
        .runs(&TIMER_ROWS)
        .room()
        .params(&[TIMER])
        .says("Start a timer.")
        .ex(&["timer start Countdown"]),
    row("timer.stop", Timers, &["timer", "stop"], Live, Everyone).shows()
        .runs(&TIMER_ROWS)
        .room()
        .params(&[TIMER])
        .says("Stop a timer.")
        .ex(&["timer stop Countdown"]),
    row("timer.reset", Timers, &["timer", "reset"], Live, Everyone).shows()
        .runs(&TIMER_ROWS)
        .room()
        .params(&[TIMER])
        .says("Set a timer back to its start.")
        .ex(&["timer reset Countdown"]),
    row("timer.new", Timers, &["timer", "new"], Prepare, NotButtons)
        .runs(&TIMER_ROWS)
        .room()
        .params(&[TIMER, Param::Words { key: "counts", most: 12 }])
        .says("A new timer: a countdown, to a time of day, or counting up.")
        .ex(&["timer new Countdown countdown 5:00", "timer new Service to 10:30 on sunday", "timer new Elapsed up"]).seen(Seen::Never),
    row("timer.set", Timers, &["timer", "set"], Edit, NotButtons)
        .runs(&TIMER_ROWS)
        .room()
        .params(&[TIMER, Param::Words { key: "settings", most: 12 }])
        .says("A timer's kind and time, the days it counts by itself, whether it runs over or clears after zero, or its name.")
        .ex(&["timer set Countdown countdown 10:00", "timer set Countdown overrun on", "timer set Service days sun,wed", "timer set Countdown clear on"]).seen(Seen::Always),
    row("timer.rename", Timers, &["timer", "rename"], Edit, NotButtons)
        .runs(&TIMER_ROWS)
        .room()
        .params(&[TIMER, NEW_NAME])
        .says("Rename a timer.")
        .ex(&["timer rename Countdown to Walk-in"]).seen(Seen::Never),
    row("timer.delete", Timers, &["timer", "delete"], Remove, NotButtons)
        .runs(&TIMER_ROWS)
        .params(&[TIMER])
        .undo(Undoable)
        .says("Delete a timer.")
        .ex(&["timer delete Countdown"]),
    // Live values. Room phones may set none of them (`Opens::room`): the room's code is on its
    // screen for anyone to scan. What a value holds reaches the boxes linked to it through the
    // event loop's live value tick, not by drawing the window again (`redraws_after`).
    row("values", Values, &["values"], Read, Everyone)
        .read()
        .room()
        .since(UNRELEASED)
        .says("Every live value and what it holds.")
        .ex(&["values"]),
    row("value.list", Values, &["value", "list"], Read, Everyone)
        .read()
        .since(UNRELEASED)
        .says("The same.")
        .ex(&["value list"]),
    // Made, changed and removed by no page today (`AtComputer::LiveValues`).
    row("value.add", Values, &["value", "add"], Prepare, Admin)
        .runs(&VALUE_ROWS)
        .params(&[VALUE, Param::Settings { keys: VALUE_KEYS }])
        .touches(&[])
        .since(UNRELEASED)
        .says("A new live value: text, a number, a picture, a record or a list.")
        .ex(&["value add Offering kind=number prefix=$", "value add needs kind=list"]).seen(Seen::Never),
    row("value.edit", Values, &["value", "edit"], Edit, Admin)
        .runs(&VALUE_ROWS)
        .params(&[VALUE, Param::Settings { keys: VALUE_KEYS }])
        .touches(&[])
        .since(UNRELEASED)
        .says("A live value's settings, or its name.")
        .ex(&["value edit Offering decimals=2", "value edit Offering name=Giving"]).seen(Seen::Always),
    row("value.set", Values, &["value", "set"], Live, Everyone)
        .runs(&VALUE_ROWS)
        .logs_only(1)
        .params(&[VALUE_PATH, TEXT])
        .touches(&[])
        .since(UNRELEASED)
        .says("What a live value, or a part of one, holds.")
        .ex(&["value set fundraiser.raised 15200", "value set Offering 20"]),
    row("value.set-many", Values, &["value", "set-many"], Live, Everyone)
        .runs(&VALUE_ROWS)
        .logs_only(0)
        .params(&[Param::Words { key: "json", most: 1 }])
        .touches(&[])
        .since(UNRELEASED)
        .says("Several live values at once, from one JSON object: all of them or none.")
        .ex(&[r#"value set-many '{"fundraiser.raised":15200,"needs.current":2}'"#]),
    row("value.clear", Values, &["value", "clear"], Live, Everyone)
        .runs(&VALUE_ROWS)
        .params(&[VALUE_PATH])
        .touches(&[])
        .since(UNRELEASED)
        .says("Empty a live value, or a part of one.")
        .ex(&["value clear Offering"]),
    row("value.next", Values, &["value", "next"], Live, Everyone)
        .runs(&VALUE_ROWS)
        .params(&[VALUE])
        .touches(&[])
        .since(UNRELEASED)
        .says("Show a list's next item.")
        .ex(&["value next needs"]),
    row("value.prev", Values, &["value", "prev"], Live, Everyone)
        .runs(&VALUE_ROWS)
        .params(&[VALUE])
        .touches(&[])
        .since(UNRELEASED)
        .says("Show a list's item before.")
        .ex(&["value prev needs"]),
    row("value.current", Values, &["value", "current"], Live, Everyone)
        .runs(&VALUE_ROWS)
        .params(&[VALUE, Param::Number { key: "item", min: 1.0, max: f64::MAX, unit: Unit::Place }])
        .touches(&[])
        .since(UNRELEASED)
        .says("Show a list's item by its number.")
        .ex(&["value current needs 3"]),
    row("value.remove", Values, &["value", "remove"], Remove, Admin)
        .runs(&VALUE_ROWS)
        .params(&[VALUE])
        .undo(Undoable)
        .touches(&[])
        .since(UNRELEASED)
        .says("Remove a live value.")
        .ex(&["value remove Offering"]),
    // Sources. Listing how each is doing is open; no page may do the rest (`AtComputer::Sources`),
    // as a source reads any address or file it is given, and what reaches out is the computer's
    // alone. A page or an assistant is never told where one reads from.
    row("sources", Values, &["sources"], Read, Everyone)
        .read()
        .room()
        .since(UNRELEASED)
        .says("Each source of live values and how it is doing.")
        .ex(&["sources"]),
    row("source.list", Values, &["source", "list"], Read, Everyone)
        .read()
        .room()
        .since(UNRELEASED)
        .says("The same.")
        .ex(&["source list"]),
    // A new outside connection, an address or a file, and headers that may hold a token: the
    // computer's alone. `shown_args` keeps only its verb and name in the log.
    row("source.add", Values, &["source", "add"], Prepare, Computer)
        .runs(&VALUE_ROWS)
        .logs_only(1)
        .params(SOURCE_NEW)
        .touches(&[])
        .finishes(Connection)
        .since(UNRELEASED)
        .says("A new source: an address or file read for live values.")
        .ex(&[
            "source add feed fetch https://example.org/total.json --every 30 --map total=fundraiser.raised",
            r#"source add --json '{"name":"feed","kind":"fetch","address":"https://example.org/total.json"}'"#,
        ]),
    row("source.edit", Values, &["source", "edit"], Edit, Computer)
        .runs(&VALUE_ROWS)
        .logs_only(1)
        .params(SOURCE_CHANGE)
        .touches(&[])
        .since(UNRELEASED)
        .says("A source's settings.")
        .ex(&["source edit feed --every 60"]),
    row("source.remove", Values, &["source", "remove"], Remove, Admin)
        .runs(&VALUE_ROWS)
        .logs_only(1)
        .params(&[SOURCE])
        .undo(Irreversible)
        .touches(&[])
        .since(UNRELEASED)
        .says("Remove a source; its values keep what they last showed.")
        .ex(&["source remove feed"]),
    row("source.pause", Values, &["source", "pause"], Configure, Admin)
        .runs(&VALUE_ROWS)
        .logs_only(1)
        .params(&[SOURCE])
        .touches(&[])
        .since(UNRELEASED)
        .says("Pause a source: its values change no more, and one set to hide or change once stale does so.")
        .ex(&["source pause feed"]).seen(Seen::Always),
    row("source.resume", Values, &["source", "resume"], Configure, Admin)
        .runs(&VALUE_ROWS)
        .logs_only(1)
        .params(&[SOURCE])
        .touches(&[])
        .since(UNRELEASED)
        .says("Run a paused source again.")
        .ex(&["source resume feed"]).seen(Seen::Always),
    // Changes nothing, but hands back what the source's address or file gives: no page may; an
    // agent given Full control may test a source by name, never an address
    // (`mcp::grant::never_kind`).
    row("source.test", Values, &["source", "test"], Read, Admin)
        .logs_only(1)
        .logged()
        .params(&[SOURCE])
        .finishes(Connection)
        .since(UNRELEASED)
        .says("What a source gives now; nothing changes.")
        .ex(&["source test feed"]),
    // Reads any address or file it is given.
    row("source.test-address", Values, &["source", "test"], Read, Computer)
        .logs_only(1)
        .logged()
        .params(SOURCE_NEW)
        .finishes(Connection)
        .since(UNRELEASED)
        .says("What an address would give as a source; nothing changes.")
        .ex(&["source test feed fetch https://example.org/total.json"]),
    // Outputs: where what is on screen is sent as it changes. Listing them (never where they
    // send) is open to every page; a page signed in with the password sets up OSC and webhooks;
    // a files output names a folder on the computer, and is the computer's alone (refused by
    // its kind, or its id's kind). `shown_args` keeps only the verb and the kind or id in the
    // log: an address can hold a key.
    row("outputs", Values, &["outputs"], Read, Everyone)
        .room()
        .read()
        .since(UNRELEASED)
        .says("Where what is on screen is sent as it changes, and how each output is doing.")
        .ex(&["outputs"]),
    row("output.list", Values, &["output", "list"], Read, Everyone)
        .room()
        .read()
        .since(UNRELEASED)
        .says("The same.")
        .ex(&["output list"]),
    row("output.add-osc", Values, &["output", "add", "osc"], Prepare, NotButtons)
        .runs(&VALUE_ROWS)
        .password()
        .logs_only(0)
        .params(OUTPUT_OSC)
        .touches(&[])
        .since(UNRELEASED)
        .says("A new output sending what is on screen over OSC.")
        .ex(&["output add osc 192.168.1.20:8000 --keys song,slide --rate 10"]).seen(Seen::Never),
    row("output.add-files", Values, &["output", "add", "files"], Prepare, Computer)
        .runs(&VALUE_ROWS)
        .logs_only(0)
        .params(&[Param::File { key: "folder", exists: true }, PAUSED])
        .touches(&[])
        .since(UNRELEASED)
        .says("A new output writing what is on screen to text files in a folder.")
        .ex(&["output add files /Volumes/Graphics/now"]),
    row("output.add-webhook", Values, &["output", "add", "webhook"], Prepare, NotButtons)
        .runs(&VALUE_ROWS)
        .password()
        .logs_only(0)
        .params(OUTPUT_WEBHOOK)
        .touches(&[])
        .since(UNRELEASED)
        .says("A new output posting events to a web address; its secret is shown once.")
        .ex(&["output add webhook https://hooks.example.org/now --events slide.changed"]).seen(Seen::Never),
    row("output.set", Values, &["output", "set"], Edit, NotButtons)
        .runs(&VALUE_ROWS)
        .password()
        .logs_only(1)
        .params(&[OUTPUT, Param::Words { key: "settings", most: usize::MAX }])
        .touches(&[])
        .since(UNRELEASED)
        .says("An output's settings.")
        .ex(&["output set osc-1 rate=5"]).seen(Seen::Never),
    row("output.remove", Values, &["output", "remove"], Remove, NotButtons)
        .runs(&VALUE_ROWS)
        .password()
        .logs_only(1)
        .params(&[OUTPUT])
        .undo(Irreversible)
        .touches(&[])
        .since(UNRELEASED)
        .says("Remove an output.")
        .ex(&["output remove webhook-1"]),
    row("output.pause", Values, &["output", "pause"], Configure, NotButtons)
        .runs(&VALUE_ROWS)
        .password()
        .logs_only(1)
        .params(&[OUTPUT])
        .touches(&[])
        .since(UNRELEASED)
        .says("Pause an output; it sends nothing until it is resumed.")
        .ex(&["output pause osc-1"]).seen(Seen::Never),
    row("output.resume", Values, &["output", "resume"], Configure, NotButtons)
        .runs(&VALUE_ROWS)
        .password()
        .logs_only(1)
        .params(&[OUTPUT])
        .touches(&[])
        .since(UNRELEASED)
        .says("Send through a paused output again.")
        .ex(&["output resume osc-1"]).seen(Seen::Never),
    // Changes nothing kept, but sends a sample past the computer.
    row("output.test", Values, &["output", "test"], Setup, NotButtons)
        .password()
        .logs_only(1)
        .params(&[OUTPUT])
        .touches(&[])
        .finishes(Connection)
        .since(UNRELEASED)
        .says("Send one sample through an output now and say what happened.")
        .ex(&["output test webhook-1"]),
    row("message.new", Messages, &["message", "new"], Prepare, NotButtons)
        .runs(&MESSAGE_ROWS)
        .room()
        .params(&[MESSAGE, Param::Optional(&TEXT)])
        .says("A new message.")
        .ex(&["message new Welcome \"Welcome, friends\""]).seen(Seen::Never),
    row("message.set", Messages, &["message", "set"], Edit, NotButtons)
        .room()
        .params(&[MESSAGE, Param::Settings { keys: MESSAGE_KEYS }])
        .says("A message's words, how long it stays, its name, or its look.")
        .ex(&["message set Welcome text=Hello leaves=10", "message set Welcome look=lower_third"]).seen(Seen::WhenUp(Kind::Message)),
    row("message.delete", Messages, &["message", "delete"], Remove, NotButtons)
        .runs(&MESSAGE_ROWS)
        .params(&[MESSAGE])
        .undo(Undoable)
        .says("Delete a message.")
        .ex(&["message delete Welcome"]),
    // Keeps the words, as the message Quick message.
    row("message.show-text", Messages, &["message", "show"], Live, NotButtons).shows()
        .runs(&MESSAGE_ROWS)
        .room()
        .params(&[Param::Flag { word: "--text" }, TEXT])
        .says("Show words once, as Quick message.")
        .ex(&["message show --text \"Parking lot full\""]),
    row("prop.new", Props, &["prop", "new"], Prepare, NotButtons)
        .runs(&PROP_ROWS)
        .room()
        .params(&[PROP])
        .says("A new prop.")
        .ex(&["prop new Logo"]).seen(Seen::Never),
    row("prop.new-picture", Props, &["prop", "new"], Prepare, Computer)
        .params(&[PROP, Param::File { key: "picture", exists: true }])
        .says("A new prop showing a picture file.")
        .ex(&["prop new Logo logo.png"]),
    row("prop.delete", Props, &["prop", "delete"], Remove, NotButtons)
        .runs(&PROP_ROWS)
        .params(&[PROP])
        .undo(Undoable)
        .says("Delete a prop.")
        .ex(&["prop delete Logo"]),
    // The Props tab's Rename, Duplicate and settings, and the Edit view's list moves.
    row("prop.rename", Props, &["prop", "rename"], Edit, NotButtons)
        .runs(&PROP_ROWS)
        .room()
        .params(&[PROP, NEW_NAME])
        .since(UNRELEASED)
        .says("Rename a prop.")
        .ex(&["prop rename Logo to Welcome"]).seen(Seen::Never),
    row("prop.duplicate", Props, &["prop", "duplicate"], Prepare, NotButtons)
        .runs(&PROP_ROWS)
        .room()
        .params(&[PROP])
        .since(UNRELEASED)
        .says("A copy of a prop, after it.")
        .ex(&["prop duplicate Logo"]).seen(Seen::Never),
    row("prop.move", Props, &["prop", "move"], Edit, NotButtons)
        .runs(&PROP_ROWS)
        .room()
        .params(&[PROP, Param::Words { key: "place", most: 1 }])
        .since(UNRELEASED)
        .says("Move a prop up or down the list, or to a place in it.")
        .ex(&["prop move Logo up", "prop move Logo 1"]).seen(Seen::Never),
    row("prop.set", Props, &["prop", "set"], Edit, NotButtons)
        .runs(&PROP_ROWS)
        .room()
        .params(&[PROP, Param::Settings { keys: PROP_KEYS }])
        .since(UNRELEASED)
        .says("A prop's name, and whether it clears itself after a number of seconds.")
        .ex(&["prop set Logo clears=10", "prop set Logo name=Welcome clears=off"]).seen(Seen::WhenUp(Kind::Prop)),
    row("prop.set-picture", Props, &["prop", "set"], Edit, NotButtons)
        .room()
        .params(&[PROP, Param::Settings { keys: &[Key { key: "picture", value: ANY_WORD }] }])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("A picture from the media bin, which becomes all the prop shows.")
        .ex(&["prop set Logo picture=\"Welcome.png\""]).seen(Seen::WhenUp(Kind::Prop)),
    // What live values change on one of a prop's objects, in `slide link`'s words (a prop on
    // screen shows it at once). Not a room phone's, as the values aren't: what the prop then shows
    // goes on air as they change, and the room's code is on its screen for anyone to scan.
    row("prop.link", Values, &["prop", "link"], Edit, NotButtons)
        .runs(&VALUE_ROWS)
        .params(&[PROP, OBJECT, Param::Words { key: "link", most: usize::MAX }])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("What live values change on one of a prop's objects.")
        .ex(&[
            "prop link Fundraiser Raised fields",
            "prop link Fundraiser Bar fill fundraiser.raised / fundraiser.goal",
            "prop link Fundraiser Photo picture testimonial.photo",
            "prop link Fundraiser Bar off",
        ]).seen(Seen::WhenUp(Kind::Prop)),
    row("macro.new", Macros, &["macro", "new"], Prepare, NotButtons)
        .runs(&MACRO_ROWS)
        .room()
        .params(&[MACRO])
        .says("A new macro.")
        .ex(&["macro new Start"]).seen(Seen::Never),
    row("macro.add", Macros, &["macro", "add"], Edit, NotButtons)
        .runs(&MACRO_ROWS)
        .room()
        .params(&[MACRO, STEP])
        .says("Add steps to a macro.")
        .ex(&["macro add Start clear all then show message Welcome"]).seen(Seen::WhenUp(Kind::Macro)),
    row("macro.remove", Macros, &["macro", "remove"], Edit, NotButtons)
        .runs(&MACRO_ROWS)
        .room()
        .params(&[MACRO, Param::Number { key: "step", min: 1.0, max: f64::MAX, unit: Unit::Place }])
        .says("Take a step out of a macro.")
        .ex(&["macro remove Start 2"]).seen(Seen::WhenUp(Kind::Macro)),
    row("macro.delete", Macros, &["macro", "delete"], Remove, NotButtons)
        .runs(&MACRO_ROWS)
        .params(&[MACRO])
        .undo(Undoable)
        .says("Delete a macro.")
        .ex(&["macro delete Start"]),
    row("macro.step", Macros, &["macro", "step"], Edit, NotButtons)
        .runs(&MACRO_ROWS)
        .room()
        .params(&[
            MACRO,
            Param::Number { key: "step", min: 1.0, max: f64::MAX, unit: Unit::Place },
            Param::Words { key: "does", most: usize::MAX },
        ])
        .says("A macro's step does something else, at the same point.")
        .ex(&["macro step Start 1 clear slide"]).seen(Seen::WhenUp(Kind::Macro)),
    row("macro.move", Macros, &["macro", "move"], Edit, NotButtons)
        .runs(&MACRO_ROWS)
        .room()
        .params(&[MACRO, Param::Number { key: "step", min: 1.0, max: f64::MAX, unit: Unit::Place }, PLACE])
        .says("Move a macro's step to another place.")
        .ex(&["macro move Start 2 to 1"]).seen(Seen::WhenUp(Kind::Macro)),
    row("macro.startup", Macros, &["macro", "startup"], Configure, NotButtons)
        .runs(&MACRO_ROWS)
        .params(&[MACRO, ON_OFF])
        .says("Run a macro when SoftPresenter opens, or not.")
        .ex(&["macro startup Start on"]).seen(Seen::Never),
    row("macro.run", Macros, &["macro", "run"], Live, Everyone).shows()
        .room()
        .params(&[MACRO])
        .says("Run a macro.")
        .ex(&["macro run Start"]),
    row("announce", Show, &["announce"], Live, Everyone).shows()
        .room()
        .params(&[SONG, FROM_SLIDE])
        .says("Play a song on the Announcements layer, round and round, from its first slide or the one given.")
        .ex(&["announce Notices", "announce Notices --slide 2"]),
    row("announce.media", Show, &["announce", "media"], Live, Everyone).shows()
        .room()
        .params(&[MEDIA])
        .says("Play a picture or video on the Announcements layer.")
        .ex(&["announce media 2"]),
    row("announce.stop", Show, &["announce", "stop"], Live, Everyone).shows()
        .runs(&SHOW)
        .room()
        .says("Stop what plays on the Announcements layer.")
        .ex(&["announce stop"]),
    row("announce.media-playlist", Show, &["announce", "media-playlist"], Live, Everyone).shows()
        .room()
        .params(&[MEDIA_PLAYLIST, FROM_ITEM])
        .says("Play a media playlist on the Announcements layer, from its first item or the one given.")
        .ex(&["announce media-playlist Loop", "announce media-playlist Loop --from 2"]),
    row("audio.play", Media, &["audio", "play"], Live, Everyone).beside()
        .room()
        .params(&[Param::Name { key: "track", of: Kind::Track }])
        .finishes(Track)
        .says("Play a track.")
        .ex(&["audio play Prelude"]),
    // Bare, the play/pause button.
    row("audio.pause", Media, &["audio", "pause"], Live, Everyone).beside().runs(&MEDIA_ROWS)
        .room()
        .says("Pause the track, or play it on, as the play/pause button does.")
        .ex(&["audio pause"]),
    // `on` and `off` say which, and one already so changes nothing.
    row("audio.pause-set", Media, &["audio", "pause"], Live, Everyone).beside().runs(&MEDIA_ROWS)
        .room()
        .params(&[ON_OFF])
        .since(UNRELEASED)
        .says("Pause the track (on), or play it on (off).")
        .ex(&["audio pause on", "audio pause off"]),
    row("audio.stop", Media, &["audio", "stop"], Live, Everyone).runs(&MEDIA_ROWS).room().says("Stop the track.").ex(&["audio stop"]),
    row("audio.volume", Media, &["audio", "volume"], Live, Everyone).runs(&MEDIA_ROWS)
        .room()
        .params(&[PERCENT])
        .says("The audio player's volume.")
        .ex(&["audio volume 80"]),
    row("audio.mute", Media, &["audio", "mute"], Live, Everyone).runs(&MEDIA_ROWS)
        .room()
        .params(&[ON_OFF])
        .says("Mute the audio player, or not.")
        .ex(&["audio mute on"]),
    row("audio.next", Media, &["audio", "next"], Live, Everyone).beside()
        .room()
        .finishes(Track)
        .says("The next track.")
        .ex(&["audio next"]),
    row("audio.previous", Media, &["audio", "previous"], Live, Everyone).beside()
        .room()
        .finishes(Track)
        .says("The track before.")
        .ex(&["audio previous"]),
    // How the tracks follow on is remembered, but flipped during a service as Continuous is.
    row("audio.shuffle", Media, &["audio", "shuffle"], Live, Everyone).runs(&MEDIA_ROWS)
        .room()
        .params(&[ON_OFF])
        .says("Play the tracks in any order, or in order.")
        .ex(&["audio shuffle on"]),
    row("audio.through", Media, &["audio", "through"], Live, Everyone).runs(&MEDIA_ROWS)
        .room()
        .params(&[ON_OFF])
        .says("Play on through the playlist, or stop after each track.")
        .ex(&["audio through on"]),
    row("audio.crossfade", Media, &["audio", "crossfade"], Live, Everyone).runs(&MEDIA_ROWS)
        .room()
        .params(&[SECONDS])
        .says("How long one track fades into the next.")
        .ex(&["audio crossfade 3"]),
    row("audio.loop", Media, &["audio", "loop"], Live, Everyone).runs(&MEDIA_ROWS)
        .room()
        .params(&[ON_OFF])
        .says("After the last track, the first again, or not.")
        .ex(&["audio loop on"]),
    row("audio.seek", Media, &["audio", "seek"], Live, Everyone).beside().runs(&MEDIA_ROWS)
        .room()
        .params(&[Param::Words { key: "time", most: 1 }])
        .says("Go to a time in the track, or 15 seconds on or back.")
        .ex(&["audio seek 1:23", "audio seek +15"]),
    row("audio.add", Media, &["audio", "add"], Prepare, Computer)
        .params(&[Param::File { key: "files", exists: true }, TO_PLAYLIST])
        .says("Add tracks to the audio player.")
        .ex(&["audio add prelude.mp3", "audio add prelude.mp3 to Walk-in"]),
    row("audio.playlists", Media, &["audio", "playlists"], Read, Everyone)
        .read()
        .room()
        .says("The audio playlists.")
        .ex(&["audio playlists"]),
    row("audio.playlist.new", Media, &["audio", "playlist", "new"], Prepare, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[AUDIO_PLAYLIST])
        .says("A new audio playlist.")
        .ex(&["audio playlist new Walk-in"]).seen(Seen::Never),
    row("audio.playlist.delete", Media, &["audio", "playlist", "delete"], Remove, NotButtons).runs(&MEDIA_ROWS)
        .params(&[AUDIO_PLAYLIST])
        .undo(Undoable)
        .says("Delete an audio playlist.")
        .ex(&["audio playlist delete Walk-in"]),
    // The Audio tab's own controls: its Playlist choice and Rename, and a track's row (dragged,
    // renamed, taken out), always in the playlist the tab shows.
    row("audio.playlist.use", Media, &["audio", "playlist", "use"], Prepare, NotButtons).runs(&MEDIA_ROWS)
        .room_at_a_box()
        .params(&[AUDIO_PLAYLIST])
        .since(UNRELEASED)
        .says("The audio playlist the Audio tab shows, where Add puts tracks.")
        .ex(&["audio playlist use Walk-in"]).seen(Seen::Never),
    row("audio.playlist.rename", Media, &["audio", "playlist", "rename"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room_at_a_box()
        .params(&[AUDIO_PLAYLIST, Param::Words { key: "to", most: usize::MAX }])
        .since(UNRELEASED)
        .says("Rename an audio playlist.")
        .ex(&["audio playlist rename Walk-in to \"Walk-in music\""]).seen(Seen::Never),
    row("audio.track.move", Media, &["audio", "track", "move"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room_at_a_box()
        .params(&[Param::Name { key: "track", of: Kind::Track }, PLACE])
        .since(UNRELEASED)
        .says("Move a track of the audio playlist shown to another place.")
        .ex(&["audio track move Prelude to 1"]).seen(Seen::WhenUp(Kind::Track)),
    row("audio.track.rename", Media, &["audio", "track", "rename"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room_at_a_box()
        .params(&[Param::Name { key: "track", of: Kind::Track }, Param::Words { key: "to", most: usize::MAX }])
        .since(UNRELEASED)
        .says("Rename a track of the audio playlist shown.")
        .ex(&["audio track rename Prelude to \"Prelude in G\""]).seen(Seen::Never),
    row("audio.track.remove", Media, &["audio", "track", "remove"], Remove, NotButtons).runs(&MEDIA_ROWS)
        .params(&[Param::Name { key: "track", of: Kind::Track }])
        .since(UNRELEASED)
        .says("Take a track out of the audio playlist shown (the sound file stays).")
        .ex(&["audio track remove Prelude"]),
    row("media-playlist.new", Media, &["media-playlist", "new"], Prepare, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[MEDIA_PLAYLIST])
        .says("A new media playlist.")
        .ex(&["media-playlist new Loop"]).seen(Seen::Never),
    row("media-playlist.add", Media, &["media-playlist", "add"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[ITEMS, Param::Name { key: "to", of: Kind::MediaPlaylist }])
        .says("Add pictures and videos to a media playlist.")
        .ex(&["media-playlist add 2 3 to Loop"]).seen(Seen::WhenUp(Kind::MediaPlaylist)),
    row("media-playlist.remove", Media, &["media-playlist", "remove"], Remove, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[ITEMS, Param::Name { key: "from", of: Kind::MediaPlaylist }])
        .says("Take pictures and videos out of a media playlist.")
        .ex(&["media-playlist remove 2 from Loop"]),
    row("media-playlist.items", Media, &["media-playlist", "items"], Read, NotButtons)
        .read()
        .room()
        .params(&[MEDIA_PLAYLIST])
        .says("What is in a media playlist, what is off, and how long each is shown.")
        .ex(&["media-playlist items Loop"]),
    row("media-playlist.off", Media, &["media-playlist", "off"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[ITEMS, IN_MEDIA_PLAYLIST])
        .says("Switch items of a media playlist off: it passes over them.")
        .ex(&["media-playlist off 2 in Loop"]).seen(Seen::WhenUp(Kind::MediaPlaylist)),
    row("media-playlist.on", Media, &["media-playlist", "on"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[ITEMS, IN_MEDIA_PLAYLIST])
        .says("Switch items of a media playlist on again.")
        .ex(&["media-playlist on 2 in Loop"]).seen(Seen::WhenUp(Kind::MediaPlaylist)),
    row("media-playlist.seconds", Media, &["media-playlist", "seconds"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[MEDIA_PLAYLIST, Param::Words { key: "seconds", most: 1 }])
        .says("How long a media playlist shows each picture.")
        .ex(&["media-playlist seconds Loop 10"]).seen(Seen::WhenUp(Kind::MediaPlaylist)),
    row("media-playlist.item-seconds", Media, &["media-playlist", "item-seconds"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[ITEMS, IN_MEDIA_PLAYLIST, Param::Words { key: "seconds", most: 1 }])
        .says("A picture's or video's own time in a media playlist.")
        .ex(&["media-playlist item-seconds 2 in Loop 5"]).seen(Seen::WhenUp(Kind::MediaPlaylist)),
    row("media-playlist.announce", Media, &["media-playlist", "announce"], Edit, NotButtons).runs(&MEDIA_ROWS)
        .room()
        .params(&[MEDIA_PLAYLIST, ON_OFF])
        .since(UNRELEASED)
        .says("Whether a media playlist always plays on the Announcements layer.")
        .ex(&["media-playlist announce Loop on"]).seen(Seen::WhenUp(Kind::MediaPlaylist)),
    row("media-playlist.follow", Media, &["media-playlist", "follow"], Configure, Computer).runs(&MEDIA_ROWS)
        .params(&[MEDIA_PLAYLIST, Param::File { key: "folder", exists: true }])
        .says("A media playlist follows a folder: what is put in it plays.")
        .ex(&["media-playlist follow Loop announcements"]),
    row("media-playlist.follow-off", Media, &["media-playlist", "follow"], Configure, NotButtons).runs(&MEDIA_ROWS)
        .params(&[MEDIA_PLAYLIST, Param::Flag { word: "off" }])
        .says("A media playlist stops following its folder.")
        .ex(&["media-playlist follow Loop off"]).seen(Seen::Never),
    row("media-playlist.delete", Media, &["media-playlist", "delete"], Remove, NotButtons).runs(&MEDIA_ROWS)
        .params(&[MEDIA_PLAYLIST, YES])
        .undo(Irreversible)
        .says("Delete a media playlist.")
        .ex(&["media-playlist delete Loop --yes"]),
    // VoxLive.
    row("voxlive", Settings, &["voxlive"], Read, Everyone)
        .room()
        .says("Whether VoxLive is connected, and how many screens it has.")
        .ex(&["voxlive"]),
    row("voxlive.screens", Show, &["voxlive", "screens"], Read, Everyone)
        .room()
        .says("The church's VoxLive screens.")
        .ex(&["voxlive screens"]),
    row("voxlive.connect", Settings, &["voxlive", "connect"], Secret, Computer)
        .params(&[Param::Secret { key: "key" }])
        .finishes(Connection)
        .says("Connect VoxLive with an API key read from the standard input.")
        .ex(&["voxlive connect"]),
    row("voxlive.show", Show, &["voxlive", "show"], Live, Everyone).shows()
        .room()
        .params(&[VOXLIVE_SCREEN])
        .says("A VoxLive screen's captions on screen, in place of a verse.")
        .ex(&["voxlive show 1"]),
    row("voxlive.look", Settings, &["voxlive", "look"], Read, Everyone)
        .room()
        .logged()
        .params(&[VOXLIVE_SCREEN])
        .says("A VoxLive screen's look.")
        .ex(&["voxlive look 1"]),
    row("voxlive.look-set", Settings, &["voxlive", "look"], Configure, NotButtons)
        .runs(&SETTINGS_ROWS)
        .params(&[VOXLIVE_SCREEN, ANY_SETTINGS])
        .finishes(Connection)
        .says("Save settings of a VoxLive screen's look to VoxLive.")
        .ex(&["voxlive look 1 size=48"]).seen(Seen::Always),
    // Asks VoxLive again for the screens and their looks, which replace a look changed here.
    row("voxlive.refresh", Settings, &["voxlive", "refresh"], Live, Everyone)
        .runs(&SETTINGS_ROWS)
        .room()
        .finishes(Connection)
        .says("Find the VoxLive screens again.")
        .ex(&["voxlive refresh"]),
    row("voxlive.disconnect", Settings, &["voxlive", "disconnect"], Configure, Admin)
        .params(&[YES])
        .undo(Irreversible)
        .says("Forget VoxLive's key on this computer.")
        .ex(&["voxlive disconnect --yes"]).seen(Seen::Always),
    // A read of the key kept may have the computer ask the person at it first.
    row("voxlive.retry", Settings, &["voxlive", "retry"], Machine, Computer)
        .finishes(Connection)
        .since(UNRELEASED)
        .says("Read the VoxLive key kept on this computer again, when it couldn't be read (Try Again).")
        .ex(&["voxlive retry"]),
    // Canva Sync.
    row("canva", Settings, &["canva"], Read, Everyone)
        .room()
        .says("Canva Sync: signed in or not, the presentation, a sync under way, the last video made.")
        .ex(&["canva", "canva status"]),
    row("canva.sync", Settings, &["canva", "sync"], Prepare, NotButtons)
        .room()
        .params(&[WAIT])
        .finishes(Job)
        .says("Fetch a fresh announcements video from Canva now.")
        .ex(&["canva sync"]).seen(Seen::Always),
    row("canva.stop", Settings, &["canva", "stop"], Live, NotButtons)
        .runs(&SETTINGS_ROWS)
        .since(UNRELEASED)
        .says("Stop the sign-in or sync under way; the video in the media bin stays as it was.")
        .ex(&["canva stop"]),
    row("canva.connect", Settings, &["canva", "connect"], Secret, Computer)
        .params(&[Param::Secret { key: "client" }])
        .finishes(Connection)
        .says("Sign in to Canva with the integration's client ID and secret, read from the standard input.")
        .ex(&["canva connect"]),
    // Reads the old sync script's sign-in from this computer.
    row("canva.import", Settings, &["canva", "import"], Secret, Computer)
        .says("Take over the old sync script's sign-in on this computer.")
        .ex(&["canva import"]),
    row("canva.presentation", Settings, &["canva", "presentation"], Configure, Admin)
        .params(&[Param::Words { key: "link", most: 1 }])
        .finishes(Connection)
        .says("The Canva presentation to make the announcements video from.")
        .ex(&["canva presentation https://www.canva.com/design/EXAMPLE/view"]).seen(Seen::Always),
    row("canva.pages", Settings, &["canva", "pages"], Read, Everyone)
        .room()
        .logged()
        .says("The presentation's pages.")
        .ex(&["canva pages"]),
    row("canva.divider", Settings, &["canva", "divider"], Configure, NotButtons)
        .runs(&SETTINGS_ROWS)
        .params(&[Param::Number { key: "page", min: 1.0, max: f64::MAX, unit: Unit::Place }])
        .says("The divider page: the pages above it go in the video.")
        .ex(&["canva divider 4"]).seen(Seen::Always),
    row("canva.disconnect", Settings, &["canva", "disconnect"], Configure, Admin)
        .params(&[YES])
        .undo(Irreversible)
        .says("Forget the Canva sign-in on this computer.")
        .ex(&["canva disconnect --yes"]).seen(Seen::Never),
    // A read of the sign-in kept may have the computer ask the person at it first.
    row("canva.retry", Settings, &["canva", "retry"], Machine, Computer)
        .finishes(Connection)
        .since(UNRELEASED)
        .says("Read Canva Sync's sign-in kept on this computer again, when the computer wouldn't let it be read.")
        .ex(&["canva retry"]),
    // TimelyChurch.
    row("timelychurch", Settings, &["timelychurch"], Read, Admin)
        .says("Whether TimelyChurch is connected, to which church, and when it last checked.")
        .ex(&["timelychurch"]),
    row("timelychurch.connect", Settings, &["timelychurch", "connect"], Secret, Computer)
        .params(&[Param::Secret { key: "code" }])
        .finishes(Connection)
        .says("Connect TimelyChurch with a pairing code read from the standard input.")
        .ex(&["timelychurch connect"]),
    row("timelychurch.check", Settings, &["timelychurch", "check"], Prepare, Admin)
        .runs(&SETTINGS_ROWS)
        .finishes(Connection)
        .says("Check TimelyChurch for changes now.")
        .ex(&["timelychurch check"]).seen(Seen::Never),
    row("timelychurch.services", Settings, &["timelychurch", "services"], Read, Admin)
        .says("The playlists made from TimelyChurch's services.")
        .ex(&["timelychurch services"]),
    row("timelychurch.newer", Settings, &["timelychurch", "newer"], Read, Admin)
        .says("What TimelyChurch has newer, waiting.")
        .ex(&["timelychurch newer"]),
    row("timelychurch.use-newer", Settings, &["timelychurch", "use-newer"], Edit, Admin)
        .params(&[Param::Words { key: "song", most: 1 }])
        .says("Take TimelyChurch's newer version of a song or playlist.")
        .ex(&["timelychurch use-newer \"Amazing Grace\""]).seen(Seen::Always),
    row("timelychurch.keep-mine", Settings, &["timelychurch", "keep-mine"], Edit, Admin)
        .runs(&SONG_ROWS)
        .song_as_is()
        .params(&[SONG])
        .says("Keep your version of a song, not TimelyChurch's newer one.")
        .ex(&["timelychurch keep-mine \"Amazing Grace\""]).seen(Seen::Never),
    row("timelychurch.disconnect", Settings, &["timelychurch", "disconnect"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[YES])
        .undo(Irreversible)
        .says("Forget the TimelyChurch connection on this computer.")
        .ex(&["timelychurch disconnect --yes"]).seen(Seen::Never),
    // The sound desk. Pages are open to how it stands and a channel's mute (a page or a paired
    // device mutes channels only, never Main LR, an output, a group or a DCA); the rest is set at
    // the computer. Room phones get none of it (`Opens::room`). The desk isn't in the window, so
    // nothing of it draws the window again (`redraws_after`); Settings › Integrations draws its
    // card when what it shows changes.
    row("mixer", Settings, &["mixer"], Read, Everyone)
        .since(UNRELEASED)
        .says("The sound desk: who holds its control connection, and each channel's mute and level.")
        .ex(&["mixer", "mixer status"]),
    // A new outside connection, kept for each start.
    row("mixer.connect", Settings, &["mixer", "connect"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .params(&[Param::Optional(&ADDRESS)])
        .touches(&[])
        .finishes(Connection)
        .since(UNRELEASED)
        .says("Hold the desk's control connection, now and at each start.")
        .ex(&["mixer connect 192.168.1.20", "mixer connect"]),
    row("mixer.disconnect", Settings, &["mixer", "disconnect"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .params(&[YES])
        .touches(&[])
        .since(UNRELEASED)
        .says("Let the desk's control connection go, and stay off; its address is kept.")
        .ex(&["mixer disconnect --yes"]),
    row("mixer.mute", Settings, &["mixer", "mute"], Live, Everyone)
        .params(&[STRIPS])
        .touches(&[])
        .since(UNRELEASED)
        .says("Mute one channel or several, together or not at all.")
        .ex(&["mixer mute 1", "mixer mute ch1 st1"]),
    row("mixer.unmute", Settings, &["mixer", "unmute"], Live, Everyone)
        .params(&[STRIPS])
        .touches(&[])
        .since(UNRELEASED)
        .says("Unmute one channel or several, together or not at all.")
        .ex(&["mixer unmute 1", "mixer unmute ch1 st1"]),
    // A page can't know the mute it would turn round.
    row("mixer.toggle", Settings, &["mixer", "toggle"], Live, Admin)
        .params(&[STRIP])
        .touches(&[])
        .since(UNRELEASED)
        .says("Turn a mute that has been read the other way round.")
        .ex(&["mixer toggle 1"]),
    row("mixer.level", Settings, &["mixer", "level"], Live, Admin)
        .params(&[STRIP, Param::Optional(&BUS), Param::Words { key: "level", most: 1 }])
        .touches(&[])
        .since(UNRELEASED)
        .says("A level, in dB or a step up or down, never above the ceiling.")
        .ex(&["mixer level 1 0", "mixer level 1 out1 -10", "mixer level main up"]),
    row("mixer.pan", Settings, &["mixer", "pan"], Live, Admin)
        .params(&[STRIP, BUS, Param::Words { key: "pan", most: 1 }])
        .touches(&[])
        .since(UNRELEASED)
        .says("Where a channel sits between left and right in a mix.")
        .ex(&["mixer pan 1 main left", "mixer pan 2 out1 -40"]),
    // What a soft key does is set at the desk, and a scene brings its own mutes and levels: either
    // may change Main LR, so both are the computer's.
    row("mixer.softkey", Settings, &["mixer", "softkey"], Live, Computer)
        .params(&[
            Param::Number { key: "key", min: 1.0, max: f64::MAX, unit: Unit::Place },
            Param::Optional(&Param::Choice { key: "press", values: &["tap", "press", "release"] }),
        ])
        .touches(&[])
        .since(UNRELEASED)
        .says("Press one of the desk's soft keys.")
        .ex(&["mixer softkey 1", "mixer softkey 2 press"]),
    // Replaces the desk's gains, mutes, sends, FX and soft keys with the scene's.
    row("mixer.scene", Settings, &["mixer", "scene"], Live, Computer)
        .params(&[Param::Number { key: "scene", min: 1.0, max: f64::MAX, unit: Unit::Place }, YES])
        .undo(Irreversible)
        .touches(&[])
        .since(UNRELEASED)
        .says("Recall one of the desk's scenes.")
        .ex(&["mixer scene 3 --yes"]),
    // What may be sent to the desk at all: each kind is off until turned on at the computer, so
    // that nothing sent from elsewhere can widen it.
    row("mixer.allow", Settings, &["mixer", "allow"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .params(&[
            Param::Choice { key: "kind", values: &["mutes", "levels", "pan", "softkeys", "scenes", "masters"] },
            ON_OFF,
        ])
        .touches(&[])
        .since(UNRELEASED)
        .says("Whether a kind of change may be sent to the desk at all.")
        .ex(&["mixer allow mutes on", "mixer allow scenes off"]),
    row("mixer.ceiling", Settings, &["mixer", "ceiling"], Read, Admin)
        .since(UNRELEASED)
        .says("The highest level ever sent to the desk.")
        .ex(&["mixer ceiling"]),
    // The limit on every level sent: raising it is the computer's.
    row("mixer.ceiling-set", Settings, &["mixer", "ceiling"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .params(&[Param::Number { key: "db", min: -89.0, max: 10.0, unit: Unit::Decibels }])
        .touches(&[])
        .since(UNRELEASED)
        .says("Set the highest level ever sent to the desk.")
        .ex(&["mixer ceiling -6"]),
    // Whether rules mute and unmute by themselves, with no one pressing anything.
    row("mixer.automation", Settings, &["mixer", "automation"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .params(&[ON_OFF])
        .touches(&[])
        .since(UNRELEASED)
        .says("Whether rules and macros may mute and unmute by themselves, kept.")
        .ex(&["mixer automation on"]),
    row("mixer.follow", Settings, &["mixer", "follow"], Read, Admin)
        .since(UNRELEASED)
        .says("The follow rule: which camera opens which mics.")
        .ex(&["mixer follow"]),
    // A rule that opens a microphone by itself is a person's to set, never an assistant's (the
    // owner, 24 Dec 2026). Taking a camera out of it opens none.
    row("mixer.follow-set", Settings, &["mixer", "follow"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .params(&[CAMERA, Param::Words { key: "channels", most: usize::MAX }])
        .touches(&[])
        .since(UNRELEASED)
        .says("When the switcher puts a camera on program, unmute these channels and mute those.")
        .ex(&["mixer follow 1 unmute 1 2 mute 3"]),
    row("mixer.follow-off", Settings, &["mixer", "follow"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[CAMERA, Param::Flag { word: "off" }])
        .touches(&[])
        .since(UNRELEASED)
        .says("Take a camera's row out of the follow rule.")
        .ex(&["mixer follow 1 off"]).seen(Seen::Always),
    row("mixer.follow-clear", Settings, &["mixer", "follow", "clear"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .touches(&[])
        .since(UNRELEASED)
        .says("Take every camera's row out of the follow rule.")
        .ex(&["mixer follow clear"]).seen(Seen::Always),
    row("mixer.name", Settings, &["mixer", "name"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[STRIP, Param::Optional(&Param::Words { key: "name", most: 1 })])
        .touches(&[])
        .since(UNRELEASED)
        .says("A strip's name, as buttons and pages show it; none without one.")
        .ex(&["mixer name 1 Pastor", "mixer name 1"]).seen(Seen::Never),
    // Which inputs (or outputs) are a stereo pair, set to match the desk, which can't be asked.
    row("mixer.link", Settings, &["mixer", "link"], Read, Admin)
        .since(UNRELEASED)
        .says("The stereo-linked pairs, as set to match the desk.")
        .ex(&["mixer link"]),
    row("mixer.link-set", Settings, &["mixer", "link"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[STRIP, Param::Optional(&Param::Flag { word: "off" })])
        .touches(&[])
        .since(UNRELEASED)
        .says("Link a strip and the next as a stereo pair, or unlink them, to match the desk.")
        .ex(&["mixer link 7", "mixer link out1", "mixer link 7 off"]).seen(Seen::Never),
    // The video switcher: connected, and told what it may be sent, at the computer; pages are
    // sent what it is doing in their `atem` part (`CLOSED`).
    row("atem", Settings, &["atem"], Read, Admin)
        .since(UNRELEASED)
        .says("The video switcher: program and preview, its keyers, and whether it streams and records.")
        .ex(&["atem", "atem status"]),
    // A new outside connection, kept for each start.
    row("atem.connect", Settings, &["atem", "connect"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .params(&[ADDRESS])
        .touches(&[])
        .finishes(Connection)
        .since(UNRELEASED)
        .says("Connect to the switcher, now and at each start; it is only read until an action is allowed.")
        .ex(&["atem connect 192.168.1.240"]),
    // To the address kept. Whether this computer holds the link is a person's choice at it.
    row("atem.switch", Settings, &["atem"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .params(&[ON_OFF])
        .touches(&[])
        .finishes(Connection)
        .since(UNRELEASED)
        .says("Connect to nothing, keeping its address, or connect again.")
        .ex(&["atem off", "atem on"]),
    row("atem.disconnect", Settings, &["atem", "disconnect"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .touches(&[])
        .since(UNRELEASED)
        .says("Disconnect from the switcher and forget its address.")
        .ex(&["atem disconnect"]),
    row("atem.check", Settings, &["atem", "check"], Read, Admin)
        .since(UNRELEASED)
        .says("Whether the switcher's video standard and keyer suit SoftPresenter's fill and key.")
        .ex(&["atem check"]),
    // Each kind is off until allowed at the computer, so that nothing sent from elsewhere can
    // widen it.
    row("atem.allow", Settings, &["atem", "allow"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_SWITCHES])
        .touches(&[])
        .since(UNRELEASED)
        .says("Allow kinds of action to be sent to the switcher.")
        .ex(&["atem allow cut", "atem allow all"]),
    row("atem.forbid", Settings, &["atem", "forbid"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_SWITCHES])
        .touches(&[])
        .since(UNRELEASED)
        .says("Stop kinds of action being sent to the switcher.")
        .ex(&["atem forbid stream record", "atem forbid all"]).seen(Seen::Never),
    row("atem.keyer", Settings, &["atem", "keyer"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[
            Param::Optional(&Param::Number { key: "keyer", min: 1.0, max: f64::MAX, unit: Unit::Place }),
            Param::AfterKey(&Param::Number { key: "fill", min: 1.0, max: f64::MAX, unit: Unit::Place }),
            Param::AfterKey(&Param::Number { key: "key", min: 1.0, max: f64::MAX, unit: Unit::Place }),
            Param::Optional(&Param::Flag { word: "straight" }),
        ])
        .touches(&[])
        .since(UNRELEASED)
        .says("Which of the switcher's inputs take SoftPresenter's fill and key.")
        .ex(&["atem keyer fill 7 key 8", "atem keyer 2 fill 7 key 8 straight"]).seen(Seen::Always),
    // The switcher's own actions, each sent only while its kind is allowed (`atem allow`). What
    // goes on air is a show move; an input's name and where a keyer's pictures come from are
    // kept by the switcher.
    row("atem.cut", Settings, &["atem", "cut"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_ME])
        .touches(&[])
        .since(UNRELEASED)
        .says("Take preview to program at once.")
        .ex(&["atem cut", "atem cut me 2"]),
    row("atem.auto", Settings, &["atem", "auto"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_ME])
        .touches(&[])
        .since(UNRELEASED)
        .says("Take preview to program with the switcher's transition.")
        .ex(&["atem auto"]),
    row("atem.program", Settings, &["atem", "program"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_INPUT, ATEM_ME])
        .touches(&[])
        .since(UNRELEASED)
        .says("Put an input on program, by its number or name.")
        .ex(&["atem program 2", "atem program 2 me 2"]),
    row("atem.preview", Settings, &["atem", "preview"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_INPUT, ATEM_ME])
        .touches(&[])
        .since(UNRELEASED)
        .says("Put an input on preview, by its number or name.")
        .ex(&["atem preview 3"]),
    row("atem.dsk", Settings, &["atem", "dsk"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_KEYER, Param::Choice { key: "on", values: &["on", "off", "auto"] }])
        .touches(&[])
        .since(UNRELEASED)
        .says("A downstream keyer on or off air at once, or with its transition.")
        .ex(&["atem dsk on", "atem dsk 2 off", "atem dsk auto"]),
    row("atem.dsk-tie", Settings, &["atem", "dsk"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_KEYER, Param::Flag { word: "tie" }, ON_OFF])
        .touches(&[])
        .since(UNRELEASED)
        .says("Whether a downstream keyer goes on and off with the next transition.")
        .ex(&["atem dsk tie on", "atem dsk 2 tie off"]),
    row("atem.dsk-sources", Settings, &["atem", "dsk"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_KEYER, Param::Choice { key: "which", values: &["fill", "key"] }, ATEM_INPUT])
        .touches(&[])
        .since(UNRELEASED)
        .says("Where a downstream keyer's fill or key comes from.")
        .ex(&["atem dsk fill 7", "atem dsk 2 key 8"]).seen(Seen::Always),
    row("atem.dsk-premultiplied", Settings, &["atem", "dsk"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_KEYER, Param::Flag { word: "premultiplied" }, ON_OFF])
        .touches(&[])
        .since(UNRELEASED)
        .says("Whether a downstream keyer's key is premultiplied.")
        .ex(&["atem dsk premultiplied on"]).seen(Seen::Always),
    row("atem.usk", Settings, &["atem", "usk"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_KEYER, ON_OFF, ATEM_ME])
        .touches(&[])
        .since(UNRELEASED)
        .says("An upstream keyer on or off air.")
        .ex(&["atem usk on", "atem usk 2 off me 2"]),
    row("atem.macro-run", Settings, &["atem", "macro", "run"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[Param::Words { key: "macro", most: usize::MAX }])
        .touches(&[])
        .since(UNRELEASED)
        .says("Run one of the switcher's macros, by its name or number.")
        .ex(&["atem macro run 3", "atem macro run Intro"]),
    row("atem.macro-stop", Settings, &["atem", "macro", "stop"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .touches(&[])
        .since(UNRELEASED)
        .says("Stop the switcher's macro that is running.")
        .ex(&["atem macro stop"]),
    row("atem.label", Settings, &["atem", "label"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[
            Param::Words { key: "input", most: 1 },
            Param::Words { key: "name", most: usize::MAX },
            Param::Optional(&Param::Words { key: "short", most: 1 }),
        ])
        .touches(&[])
        .since(UNRELEASED)
        .says("An input's name on the switcher, and its short name.")
        .ex(&["atem label 1 Pulpit", "atem label 1 Pulpit short PULP"]).seen(Seen::Never),
    row("atem.stream", Settings, &["atem", "stream"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[Param::Choice { key: "do", values: &["start", "stop"] }])
        .touches(&[])
        .since(UNRELEASED)
        .says("Start or stop the switcher's stream.")
        .ex(&["atem stream start", "atem stream stop"]),
    row("atem.record", Settings, &["atem", "record"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[Param::Choice { key: "do", values: &["start", "stop"] }])
        .touches(&[])
        .since(UNRELEASED)
        .says("Start or stop the switcher's recording.")
        .ex(&["atem record start", "atem record stop"]),
    // Each input's sound in the switcher's mixer; set, like the actions above, only while its
    // kind is allowed (`atem allow audio`). What the room and the stream hear is a show move.
    row("atem.audio", Settings, &["atem", "audio"], Read, Admin)
        .since(UNRELEASED)
        .says("Each input's sound in the switcher's mixer: off, on or following the video, and its fader.")
        .ex(&["atem audio"]),
    row("atem.audio-set", Settings, &["atem", "audio"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[ATEM_INPUT, Param::Choice { key: "mix", values: &["on", "off", "afv"] }])
        .touches(&[])
        .since(UNRELEASED)
        .says("An input's sound on or off in the switcher's mixer, or following the video (AFV).")
        .ex(&["atem audio 7 on", "atem audio 1301 off", "atem audio 2 afv"]),
    // A Stream Deck plugged into this computer. Its keys as they stand and its page are open to
    // a device paired to run the show; setting a key needs editing allowed; a key's picture is a
    // file on the computer; which decks are used is chosen at the computer. Room phones get
    // none of it (`Opens::room`). A deck's own keys draw nothing in the window
    // (`redraws_after`).
    row("deck", Settings, &["deck"], Read, Everyone)
        .since(UNRELEASED)
        .says("The Stream Decks plugged in, and every page's keys with what each does.")
        .ex(&["deck", "deck list"]),
    row("deck.page", Settings, &["deck", "page"], Live, Everyone)
        .params(&[Param::Words { key: "page", most: 1 }])
        .touches(&[])
        .since(UNRELEASED)
        .says("Turn the decks' page: the next, the one before, or one by number or name.")
        .ex(&["deck page next", "deck page 2"]),
    row("deck.set", Settings, &["deck", "set"], Edit, NotButtons)
        .params(DECK_SET)
        .touches(&[])
        .since(UNRELEASED)
        .says("A key's words, its colour, what lights it and what a press does.")
        .ex(&[
            "deck set 1 9 Lower --color #112233 --do prop show Logo --when-on prop hide Logo",
            "deck set 2 1 Next --do next",
        ]).seen(Seen::Never),
    row("deck.set-picture", Settings, &["deck", "set"], Edit, Computer)
        .params(&[
            DECK_PAGE,
            DECK_KEY,
            Param::Words { key: "label", most: usize::MAX },
            Param::Flag { word: "--picture" },
            Param::File { key: "picture", exists: true },
        ])
        .touches(&[])
        .since(UNRELEASED)
        .says("A key with a picture file.")
        .ex(&["deck set 1 9 Logo --picture logo.png"]),
    row("deck.clear", Settings, &["deck", "clear"], Remove, NotButtons)
        .params(&[DECK_PAGE, DECK_KEY])
        .undo(Irreversible)
        .touches(&[])
        .since(UNRELEASED)
        .says("Empty a key.")
        .ex(&["deck clear 1 9"]),
    row("deck.clear-all", Settings, &["deck", "clear"], Remove, NotButtons)
        .undo(Irreversible)
        .touches(&[])
        .since(UNRELEASED)
        .says("Build the pages from the show again, in place of the keys set.")
        .ex(&["deck clear"]),
    row("deck.brightness", Settings, &["deck", "brightness"], Configure, NotButtons)
        .params(&[Param::Number { key: "brightness", min: 0.0, max: 100.0, unit: Unit::Percent }])
        .touches(&[])
        .since(UNRELEASED)
        .says("How bright the keys are.")
        .ex(&["deck brightness 40"]).seen(Seen::Never),
    // Whether SoftPresenter opens a deck or leaves it to another program.
    row("deck.switch", Settings, &["deck"], Configure, Admin)
        .params(&[ON_OFF, Param::Optional(&Param::Name { key: "serial", of: Kind::Deck })])
        .touches(&[])
        .since(UNRELEASED)
        .says("Use a deck, or leave it alone for another program, kept.")
        .ex(&["deck on", "deck off A1B2C3"]).seen(Seen::Never),
    // The Bible.
    row("bible", Bible, &["bible"], Live, Everyone).shows()
        .room()
        .params(&[
            REFERENCE,
            Param::Optional(&Param::Flag { word: "--show" }),
            Param::Optional(&Param::Words { key: "--expect", most: 1 }),
        ])
        .says("Look a passage up on the Bible page, and put its first verse on screen with --show.")
        .ex(&[
            "bible \"John 3:16\"",
            "bible \"John 3:16\" --show",
            "bible \"John 3:16\" --show --expect JOH.3.16-3.16/kjv:english/breaks,verse",
        ]),
    row("bible.add", Bible, &["bible"], Prepare, NotButtons)
        .room()
        .params(&[REFERENCE, Param::Flag { word: "--add" }, TO_PLAYLIST])
        .says("Look a passage up and put it in a playlist, as Add to does.")
        .ex(&["bible \"John 3:16\" --add", "bible \"John 3:16\" --add to Sunday"]).seen(Seen::Never),
    row("bible.text", Bible, &["bible", "text"], Read, Everyone)
        .read()
        .room()
        .params(&[REFERENCE])
        .says("A passage's verses in the page's translations, leaving the page as it is.")
        .ex(&["bible text \"John 3:16\""]),
    row("bible.search", Bible, &["bible", "search"], Read, Everyone)
        .read()
        .room()
        .params(&[TEXT])
        .says("Verses with those words, in the first translation.")
        .ex(&["bible search \"living water\""]),
    row("bible.rows", Bible, &["bible", "rows"], Read, NotButtons)
        .room()
        .logged()
        .says("The translations the Bible page shows, first to last.")
        .ex(&["bible rows"]),
    row("bible.rows-set", Bible, &["bible", "rows"], Configure, NotButtons)
        .runs(&BIBLE_ROWS)
        .params(&[Param::Words { key: "bibles", most: usize::MAX }])
        .says("The translations the Bible page shows.")
        .ex(&["bible rows ASV WEB"]).seen(Seen::Never),
    row("bible.options", Bible, &["bible", "options"], Read, NotButtons)
        .room()
        .logged()
        .says("The Bible page's options.")
        .ex(&["bible options"]),
    row("bible.options-set", Bible, &["bible", "options"], Configure, NotButtons)
        .params(&[Param::Settings { keys: BIBLE_OPTIONS_KEYS }])
        .says("The Bible page's options: verse numbers, breaks, translation names, the reference.")
        .ex(&["bible options verses=on reference=passage"]).seen(Seen::Never),
    row("bible.history", Bible, &["bible", "history"], Read, Everyone)
        .room()
        .logged()
        .says("The passages looked up.")
        .ex(&["bible history"]),
    row("bible.view", Bible, &["bible", "view"], Read, NotButtons)
        .room()
        .logged()
        .says("Whether the Bible page shows the chapter as a page or the slides.")
        .ex(&["bible view"]),
    row("bible.view-set", Bible, &["bible", "view"], Configure, NotButtons)
        .runs(&BIBLE_ROWS)
        .params(&[Param::Choice { key: "view", values: &["page", "slides"] }])
        .says("Show the chapter as a page to read, or the passage's slides.")
        .ex(&["bible view page"]).seen(Seen::Never),
    row("bible.books", Bible, &["bible", "books"], Read, NotButtons)
        .room()
        .logged()
        .says("Whether the Bible page offers the books as a keypad or as lists.")
        .ex(&["bible books"]),
    row("bible.books-set", Bible, &["bible", "books"], Configure, NotButtons)
        .runs(&BIBLE_ROWS)
        .params(&[Param::Choice { key: "books", values: &["keypad", "lists"] }])
        .says("Offer the books as a keypad, or as lists.")
        .ex(&["bible books lists"]).seen(Seen::Never),
    row("bible.language", Bible, &["bible", "language"], Read, NotButtons)
        .logged()
        .says("The language the operator reads the Bible page in.")
        .ex(&["bible language"]),
    row("bible.language-set", Bible, &["bible", "language"], Configure, NotButtons)
        .runs(&BIBLE_ROWS)
        .params(&[Param::Choice { key: "language", values: &["auto", "en", "ru", "uk", "de", "es"] }])
        .says("The language the operator reads the Bible page in (never the slides).")
        .ex(&["bible language en"]).seen(Seen::Never),
    row("bibles", Bible, &["bibles"], Read, Everyone)
        .read()
        .room()
        .says("The Bibles installed, and those offered to download.")
        .ex(&["bibles"]),
    row("bible.install", Bible, &["bible", "install"], Prepare, NotButtons)
        .runs(&BIBLE_ROWS)
        .room()
        .params(&[BIBLE])
        .finishes(Job)
        .says("Download and install a Bible SoftPresenter offers.")
        .ex(&["bible install ASV"]).seen(Seen::Never),
    row("bible.install-file", Bible, &["bible", "install"], Prepare, Computer)
        .params(&[Param::File { key: "file", exists: true }])
        .says("Install a Bible from a file.")
        .ex(&["bible install web.spb"]),
    row("bible.remove", Bible, &["bible", "remove"], Remove, NotButtons)
        .runs(&BIBLE_ROWS)
        .params(&[BIBLE, YES])
        .undo(Irreversible)
        .says("Remove a Bible.")
        .ex(&["bible remove ASV --yes"]),
    // Songs, libraries and playlists.
    row("song.new", Songs, &["song", "new"], Prepare, NotButtons)
        .runs(&SONGS_MADE)
        .room()
        .params(&[TITLE])
        .says("A new presentation.")
        .ex(&["song new \"Morning Song\""]).seen(Seen::Never),
    row("song.new-file", Songs, &["song", "new"], Prepare, Computer)
        .runs(&SONGS_MADE)
        .params(&[TITLE, Param::File { key: "file", exists: true }])
        .says("A new presentation, its words from a song text file.")
        .ex(&["song new \"Morning Song\" morning.txt"]),
    row("song.new-words", Songs, &["song", "new"], Prepare, NotButtons)
        .runs(&SONGS_MADE)
        .room()
        .params(&[TITLE, Param::Flag { word: "--words" }, Param::Words { key: "words", most: 1 }])
        .says("A new presentation, its words given as song text.")
        .ex(&["song new \"Morning Song\" --words \"Wake up, wake up\""]).seen(Seen::Never),
    row("song.new-blank", Songs, &["song", "new"], Prepare, NotButtons)
        .room_at_a_box()
        .runs(&SONGS_MADE)
        .params(&[TITLE, Param::Flag { word: "--blank" }])
        .says("A new presentation of one blank slide.")
        .ex(&["song new \"Morning Song\" --blank"]).seen(Seen::Never),
    // New Presentation in one step: its theme, a blank slide's template, the playlist it goes into.
    row("song.new-into", Songs, &["song", "new"], Prepare, NotButtons)
        .room_at_a_box()
        .runs(&SONGS_MADE)
        .params(&[
            TITLE,
            Param::Optional(&Param::Words { key: "--words", most: 1 }),
            Param::Optional(&Param::Flag { word: "--blank" }),
            Param::Optional(&Param::Name { key: "--theme", of: Kind::Theme }),
            Param::Optional(&Param::Name { key: "--template", of: Kind::Template }),
            Param::Optional(&Param::Name { key: "--playlist", of: Kind::Playlist }),
            AT,
        ])
        .since(UNRELEASED)
        .says("A new presentation with its theme, a blank slide's template, and a playlist it goes into, at a place.")
        .ex(&[
            "song new \"Morning Song\" --words \"Wake up\" --theme Hymns --playlist Sunday at 2",
            "song new Welcome --blank --template Title --playlist Sunday",
        ]).seen(Seen::WhenUp(Kind::Playlist)),
    row("song.import", Import, &["song", "import"], Prepare, Computer)
        .params(&[Param::File { key: "files", exists: true }, Param::Optional(&Param::Flag { word: "--as-written" })])
        .says("Import songs from files, or folders as libraries.")
        .ex(&["song import hymns.txt", "song import hymns"]),
    // New Presentation › Files and a drop on a playlist, in one step.
    row("song.import-into", Import, &["song", "import"], Prepare, Computer)
        .params(&[
            Param::File { key: "files", exists: true },
            Param::Optional(&Param::Name { key: "--playlist", of: Kind::Playlist }),
            AT,
            Param::Optional(&Param::Words { key: "--name", most: 1 }),
            Param::Optional(&Param::Name { key: "--theme", of: Kind::Theme }),
        ])
        .since(UNRELEASED)
        .says("Import into a playlist too, at a place; slides made from a file with a name and theme.")
        .ex(&[
            "song import hymns.txt --playlist Sunday at 2",
            "song import talk.pdf --name \"Sermon slides\" --theme Evening --playlist Sunday",
        ]),
    row("songs.report", Import, &["songs", "report"], Read, NotButtons)
        .room()
        .params(&[
            Param::Optional(&Param::Words { key: "--from", most: 1 }),
            Param::Optional(&Param::Words { key: "--to", most: 1 }),
            Param::Optional(&Param::Flag { word: "--csv" }),
        ])
        .says("Song use totals for inclusive dates.")
        .ex(&["songs report", "songs report --from 2026-11-01 --to 2026-11-30 --csv"]),
    // A job the window shows (Settings › Song files).
    row("songs.find", Import, &["songs", "find"], Read, Computer)
        .params(&[Param::Optional(&Param::File { key: "--in", exists: true })])
        .finishes(Job)
        .touches(REDRAW)
        .says("Look for songbooks, libraries and song files on this computer; nothing comes in.")
        .ex(&["songs find", "songs find --in hymns"]),
    row("songs.find-import", Import, &["songs", "find"], Prepare, Computer)
        .params(&[
            Param::Words { key: "--import", most: usize::MAX },
            Param::Optional(&Param::Words { key: "--library", most: usize::MAX }),
            Param::Optional(&Param::Flag { word: "--playlists" }),
        ])
        .finishes(Job)
        .says("Bring in the new songs of those found, each into a library of its name.")
        .ex(&["songs find --import 1 2", "songs find --import 1 --library Main --playlists"]),
    // The window's card has the last import's; the others kept are for `sp` alone.
    row("songs.find-report", Import, &["songs", "find"], Read, Computer)
        .params(&[
            Param::Flag { word: "--report" },
            Param::Optional(&Param::Words { key: "N", most: 1 }),
            Param::Optional(&Param::Flag { word: "--names" }),
        ])
        .finishes(Job)
        .since(UNRELEASED)
        .says("What the last import of songs found brought, what to look at and what stayed behind.")
        .ex(&["songs find --report", "songs find --report 2 --names"]),
    row("songs.find-undo", Import, &["songs", "find"], Remove, Computer)
        .params(&[Param::Flag { word: "--undo" }, Param::Optional(&Param::Words { key: "N", most: 1 })])
        .finishes(Job)
        .since(UNRELEASED)
        .says("Take that import back: the songs nobody changed or used since.")
        .ex(&["songs find --undo"]),
    row("libraries", Songs, &["libraries"], Read, Everyone)
        .read()
        .room()
        .says("The libraries, with how many songs each has.")
        .ex(&["libraries"]),
    row("library", Songs, &["library"], Read, Everyone)
        .by_number()
        .room()
        .logged()
        .params(&[LIBRARY])
        .says("A library's songs.")
        .ex(&["library 2", "library Hymns"]),
    row("library.open", Songs, &["library", "open"], Live, Everyone)
        .runs(&SONG_ROWS)
        .room()
        .params(&[LIBRARY])
        .says("Show a library's songs in the window, or all songs.")
        .ex(&["library open Hymns", "library open all"]),
    row("song.delete", Songs, &["song", "delete"], Remove, NotButtons)
        .runs(&SONG_ROWS)
        .params(&[SONG, YES])
        .undo(Irreversible)
        .says("Delete a song.")
        .ex(&["song delete \"Morning Song\" --yes"]),
    row("playlist.open", Playlists, &["playlist", "open"], Live, Everyone)
        .runs(&PLAYLISTS)
        .room()
        .params(&[PLAYLIST])
        .says("Show a playlist in the window.")
        .ex(&["playlist open Sunday"]),
    row("playlist.add", Playlists, &["playlist", "add"], Prepare, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[SONG, AT, TO_PLAYLIST])
        .says("Add a song to a playlist: at its end, or at a place.")
        .ex(&[
            "playlist add \"Amazing Grace\"",
            "playlist add \"Amazing Grace\" to Sunday",
            "playlist add \"Amazing Grace\" at 1 to Sunday",
        ]).seen(Seen::WhenUp(Kind::Playlist)),
    row("playlist.new", Playlists, &["playlist", "new"], Prepare, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[TITLE])
        .says("A new playlist.")
        .ex(&["playlist new Sunday"]).seen(Seen::Never),
    row("playlist.rename", Playlists, &["playlist", "rename"], Edit, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[PLAYLIST, NEW_NAME])
        .says("Rename a playlist.")
        .ex(&["playlist rename Sunday to Easter"]).seen(Seen::Never),
    row("playlist.delete", Playlists, &["playlist", "delete"], Remove, NotButtons)
        .runs(&PLAYLISTS)
        .params(&[PLAYLIST])
        .undo(Undoable)
        .says("Delete a playlist.")
        .ex(&["playlist delete Sunday"]),
    row("playlist.remove", Playlists, &["playlist", "remove"], Remove, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[ITEM, Param::Optional(&Param::Name { key: "from", of: Kind::Playlist })])
        .undo(Undoable)
        .says("Take items out of a playlist: one, or several (1,3,5, 2-4, #IDs) found first, as one undo step.")
        .ex(&["playlist remove 2", "playlist remove 2 from Sunday", "playlist remove 1,3 from Sunday"]),
    row("playlist.move", Playlists, &["playlist", "move"], Edit, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[ITEM, PLACE, IN_PLAYLIST])
        .says("Move items of a playlist to another place: one, or several together in their order.")
        .ex(&["playlist move 2 to 1", "playlist move 2 to 1 in Sunday", "playlist move 3-4 to 1"]).seen(Seen::WhenUp(Kind::Playlist)),
    row("playlist.move-in-list", Playlists, &["playlist", "move"], Edit, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[PLAYLIST, Param::Words { key: "place", most: 1 }])
        .says("Move a playlist up or down the list of playlists.")
        .ex(&["playlist move Sunday up", "playlist move 2 1"]).seen(Seen::Never),
    row("playlist.header", Playlists, &["playlist", "header"], Prepare, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[TEXT, AT, IN_PLAYLIST])
        .says("A header in a playlist.")
        .ex(&["playlist header Worship", "playlist header Worship in Sunday"]).seen(Seen::WhenUp(Kind::Playlist)),
    row("playlist.media", Playlists, &["playlist", "media"], Prepare, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[MEDIA, AT, IN_PLAYLIST])
        .says("A picture or video from the media bin in a playlist.")
        .ex(&["playlist media 2", "playlist media 2 in Sunday"]).seen(Seen::WhenUp(Kind::Playlist)),
    row("playlist.media-playlist", Playlists, &["playlist", "media-playlist"], Prepare, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[MEDIA_PLAYLIST, AT, IN_PLAYLIST])
        .says("A media playlist in a playlist, to play round.")
        .ex(&["playlist media-playlist Loop in Sunday"]).seen(Seen::WhenUp(Kind::Playlist)),
    row("playlist.placeholder", Playlists, &["playlist", "placeholder"], Prepare, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[TITLE, AT, IN_PLAYLIST])
        .says("A place kept in a playlist for something to come.")
        .ex(&["playlist placeholder Sermon in Sunday"]).seen(Seen::WhenUp(Kind::Playlist)),
    row("playlist.passage", Playlists, &["playlist", "passage"], Prepare, NotButtons)
        .room()
        .params(&[REFERENCE, AT, IN_PLAYLIST])
        .says("A Bible passage in a playlist, leaving the Bible page as it is.")
        .ex(&["playlist passage \"John 3:16\" in Sunday"]).seen(Seen::WhenUp(Kind::Playlist)),
    row("playlist.fill", Playlists, &["playlist", "fill"], Edit, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[
            Param::Name { key: "placeholder", of: Kind::Item },
            Param::Words { key: "with", most: 2 },
            IN_PLAYLIST,
        ])
        .says("Fill a playlist's placeholder with a song or a media item.")
        .ex(&["playlist fill Sermon with \"Amazing Grace\"", "playlist fill Sermon with media 2"]).seen(Seen::WhenUp(Kind::Playlist)),
    row("library.new", Songs, &["library", "new"], Prepare, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[TITLE])
        .says("A new library.")
        .ex(&["library new Hymns"]).seen(Seen::Never),
    row("library.rename", Songs, &["library", "rename"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[LIBRARY, NEW_NAME])
        .says("Rename a library.")
        .ex(&["library rename Hymns to Classics"]).seen(Seen::Never),
    row("library.delete", Songs, &["library", "delete"], Remove, NotButtons)
        .runs(&SONG_ROWS)
        .params(&[LIBRARY])
        .undo(Undoable)
        .says("Delete a library; its songs stay.")
        .ex(&["library delete Hymns"]),
    row("playlist.list", Playlists, &["playlist", "list"], Read, Everyone)
        .read()
        .room()
        .says("The playlists, as the window lists them.")
        .ex(&["playlist list"]),
    row("library.list", Songs, &["library", "list"], Read, Everyone)
        .read()
        .room()
        .says("The libraries, as the window lists them.")
        .ex(&["library list"]),
    row("library.move", Songs, &["library", "move"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[LIBRARY, Param::Words { key: "place", most: 1 }])
        .says("Move a library up or down the list of libraries.")
        .ex(&["library move Hymns up"]).seen(Seen::Never),
    row("library.add", Songs, &["library", "add"], Prepare, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[SONGS, Param::Name { key: "to", of: Kind::Library }])
        .says("Add songs to a library.")
        .ex(&["library add \"Amazing Grace\" to Hymns"]).seen(Seen::Never),
    row("library.remove", Songs, &["library", "remove"], Remove, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[SONGS, Param::Name { key: "from", of: Kind::Library }])
        .says("Take songs out of a library.")
        .ex(&["library remove \"Amazing Grace\" from Hymns"]),
    // Rewrites every song's file and can read the folder they came from: at the computer, even
    // to look.
    row("library.tidy", Songs, &["library", "tidy"], Read, Computer)
        .logged()
        .params(&[
            Param::Optional(&Param::Flag { word: "--keep-numbers" }),
            Param::Optional(&Param::File { key: "--titles-from", exists: true }),
        ])
        .says("List the changes that would put songs' titles and words right.")
        .ex(&["library tidy"]),
    row("library.tidy-apply", Songs, &["library", "tidy"], Edit, Computer)
        .runs(&TIDY)
        .params(&[
            Param::Flag { word: "--apply" },
            Param::Optional(&Param::Flag { word: "--keep-numbers" }),
            Param::Optional(&Param::File { key: "--titles-from", exists: true }),
        ])
        .says("Put songs' titles and words right, keeping a copy of each file.")
        .ex(&["library tidy --apply"]),
    row("song.rename", Songs, &["song", "rename"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[SONG, NEW_NAME])
        .undo(Undoable)
        .says("Rename a song.")
        .ex(&["song rename \"Morning Song\" to \"Evening Song\""]).seen(Seen::WhenUp(Kind::Song)),
    row("song.duplicate", Songs, &["song", "duplicate"], Prepare, NotButtons)
        .runs(&SONGS_MADE)
        .room()
        .params(&[
            SONG,
            Param::Optional(&Param::Words { key: "as", most: 1 }),
            Param::Optional(&Param::Name { key: "--playlist", of: Kind::Playlist }),
            AT,
        ])
        .says("Make a copy of a song, and put it in a playlist too: just after the song there, or at a place.")
        .ex(&[
            "song duplicate \"Amazing Grace\"",
            "song duplicate \"Amazing Grace\" as \"Grace (short)\"",
            "song duplicate \"Amazing Grace\" --playlist Sunday",
        ]).seen(Seen::WhenUp(Kind::Playlist)),
    row("song.theme", Songs, &["song", "theme"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[SONG, THEME])
        .undo(Undoable)
        .says("The theme a song shows in, or the main one.")
        .ex(&["song theme \"Amazing Grace\" Classic", "song theme \"Amazing Grace\" main"]).seen(Seen::WhenUp(Kind::Song)),
    row("song.transition", Songs, &["song", "transition"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[SONG, TRANSITION])
        .undo(Undoable)
        .says("How a song's slides change, or none.")
        .ex(&[
            "song transition \"Amazing Grace\" fade 1",
            "song transition \"Amazing Grace\" push from-left 0.6",
            "song transition \"Amazing Grace\" none",
        ]).seen(Seen::WhenUp(Kind::Song)),
    row("song.info", Songs, &["song", "info"], Read, Everyone)
        .room()
        .logged()
        .params(&[SONG])
        .says("A song's details: artist, author, publisher, year, CCLI number.")
        .ex(&["song info \"Amazing Grace\""]),
    row("song.info-set", Songs, &["song", "info"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[SONG, Param::Settings { keys: SONG_INFO_KEYS }])
        .undo(Undoable)
        .says("Set a song's details.")
        .ex(&["song info \"Amazing Grace\" author=Newton year=1779"]).seen(Seen::WhenUp(Kind::Song)),
    // Edit Words' Done, with the words given in the request rather than a file at the computer.
    row("song.words", Songs, &["song", "words"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .params(&[SONG, Param::Words { key: "words", most: 1 }])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("Replace a song's words with song text given in the request (32 KB at most).")
        .ex(&["song words \"Amazing Grace\" \"[Verse 1]\\nAmazing grace, how sweet the sound\""]).seen(Seen::WhenUp(Kind::Song)),
    row("song.loop", Songs, &["song", "loop"], Edit, NotButtons)
        .room_at_a_box()
        .runs(&SONG_ROWS)
        .params(&[SONG, ON_OFF])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("Loop to First Slide: Next on the song's last slide goes back to the first.")
        .ex(&["song loop Announcements on", "song loop Announcements off"]).seen(Seen::WhenUp(Kind::Song)),
    row("song.steps", Songs, &["song", "steps"], Edit, NotButtons)
        .room_at_a_box()
        .runs(&SONG_ROWS)
        .params(&[SONG, Param::Choice { key: "steps", values: &["as-made", "at-once"] }])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("Whether a song's slides bring their parts one click at a time, as made, or have everything on them at once.")
        .ex(&["song steps Announcements at-once", "song steps Announcements as-made"]).seen(Seen::WhenUp(Kind::Song)),
    row("search", Songs, &["search"], Read, Everyone)
        .room()
        .params(&[TEXT, Param::Optional(&Param::Number { key: "--limit", min: 1.0, max: 200.0, unit: Unit::Count })])
        .says("Songs with those words in their title or slides. With a limit: the best that many, as the find box finds them.")
        .ex(&["search grace"]),
    row("song.arrangements", Songs, &["song", "arrangements"], Read, Everyone)
        .room()
        .logged()
        .params(&[SONG])
        .says("A song's arrangements.")
        .ex(&["song arrangements \"Amazing Grace\""]),
    row("song.arrangement.use", Songs, &["song", "arrangement"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[SONG, Param::Flag { word: "use" }, Param::Name { key: "arrangement", of: Kind::Arrangement }])
        .undo(Undoable)
        .says("The arrangement a song is sung in, or none.")
        .ex(&["song arrangement \"Amazing Grace\" use Short"]).seen(Seen::WhenUp(Kind::Song)),
    row("song.arrangement.set", Songs, &["song", "arrangement"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[
            SONG,
            Param::Flag { word: "set" },
            Param::Name { key: "arrangement", of: Kind::Arrangement },
            Param::Words { key: "groups", most: usize::MAX },
        ])
        .undo(Undoable)
        .says("Make or change an arrangement: its groups, in order.")
        .ex(&["song arrangement \"Amazing Grace\" set Short V1 C V2 C"]).seen(Seen::WhenUp(Kind::Song)),
    row("song.arrangement.delete", Songs, &["song", "arrangement"], Remove, NotButtons)
        .runs(&SONG_ROWS)
        .params(&[SONG, Param::Flag { word: "delete" }, Param::Name { key: "arrangement", of: Kind::Arrangement }])
        .undo(Undoable)
        .says("Delete an arrangement.")
        .ex(&["song arrangement \"Amazing Grace\" delete Short"]),
    row("song.arrangement.chorus-after", Songs, &["song", "arrangement"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .room()
        .params(&[SONG, Param::Flag { word: "chorus-after" }])
        .undo(Undoable)
        .says("Sing the chorus after each verse.")
        .ex(&["song arrangement \"Amazing Grace\" chorus-after"]).seen(Seen::WhenUp(Kind::Song)),
    // The song catalog.
    row("catalog", Songs, &["catalog"], Read, Everyone)
        .room()
        .says("The catalog's languages downloaded: songs, sizes, when fetched and checked.")
        .ex(&["catalog", "catalog status", "catalog languages"]),
    row("catalog.search", Songs, &["catalog", "search"], Read, Everyone)
        .room()
        .params(&[TEXT, Param::Optional(&Param::Number { key: "--limit", min: 1.0, max: f64::MAX, unit: Unit::Count })])
        .says("Songs of the catalog with those words in their title or first lines.")
        .ex(&["catalog search grace", "catalog search grace --limit 5"]),
    row("catalog.list", Songs, &["catalog", "list"], Read, Everyone)
        .room()
        .params(&[
            Param::Name { key: "language", of: Kind::Language },
            Param::Optional(&Param::Words { key: "range", most: 2 }),
        ])
        .says("A language's songs in title order.")
        .ex(&["catalog list en", "catalog list en 100 20"]),
    row("catalog.add", Songs, &["catalog", "add"], Prepare, NotButtons)
        .runs(&SONGS_MADE)
        .room()
        .params(&[
            Param::Name { key: "key", of: Kind::CatalogSong },
            Param::Optional(&Param::Name { key: "--second", of: Kind::Language }),
        ])
        .says("Put a catalog song in the library.")
        .ex(&["catalog add abc123", "catalog add abc123 --second ru"]).seen(Seen::Never),
    row("catalog.newer", Songs, &["catalog", "newer"], Read, Everyone)
        .room()
        .says("Songs of the library with a newer version waiting, or dropped.")
        .ex(&["catalog newer"]),
    row("catalog.use-newer", Songs, &["catalog", "use-newer"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .song_as_is()
        .room()
        .params(&[SONG])
        .undo(Undoable)
        .says("Take a song's newer version from the catalog.")
        .ex(&["catalog use-newer \"Amazing Grace\""]).seen(Seen::WhenUp(Kind::Song)),
    row("catalog.keep-mine", Songs, &["catalog", "keep-mine"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .song_as_is()
        .room()
        .params(&[SONG])
        .says("Keep your version of a song, and not be offered the newer one again.")
        .ex(&["catalog keep-mine \"Amazing Grace\""]).seen(Seen::Never),
    row("catalog.download", Settings, &["catalog", "download"], Prepare, Admin)
        .params(&[Param::Name { key: "language", of: Kind::Language }])
        .finishes(Job)
        .says("Download a language of the catalog.")
        .ex(&["catalog download en"]).seen(Seen::Never),
    row("catalog.check", Settings, &["catalog", "check"], Prepare, Admin)
        .finishes(Job)
        .says("Ask the catalog's source now whether the languages here changed.")
        .ex(&["catalog check"]).seen(Seen::Never),
    row("catalog.remove", Settings, &["catalog", "remove"], Remove, Admin)
        .params(&[Param::Name { key: "language", of: Kind::Language }, YES])
        .undo(Irreversible)
        .says("Take a language of the catalog off this computer.")
        .ex(&["catalog remove en --yes"]),
    // Decides what to download; --ask asks the source, from the computer.
    row("catalog.sizes", Settings, &["catalog", "sizes"], Read, Admin)
        .params(&[
            Param::Optional(&Param::Words { key: "languages", most: usize::MAX }),
            Param::Optional(&Param::Flag { word: "--ask" }),
        ])
        .says("Songs, download size and room on disk, per language.")
        .ex(&["catalog sizes", "catalog sizes en --ask"]),
    // Free songbooks.
    row("songbooks", Settings, &["songbooks"], Read, Everyone)
        .room()
        .says("Every free songbook offered: language, songs, size, installed or not.")
        .ex(&["songbooks"]),
    row("songbook.install", Settings, &["songbook", "install"], Prepare, Admin)
        .params(&[Param::Name { key: "songbook", of: Kind::Songbook }])
        .finishes(Job)
        .says("Download a free songbook and bring its songs into a library of its own.")
        .ex(&["songbook install Hymnal"]).seen(Seen::Never),
    row("songbook.remove", Settings, &["songbook", "remove"], Remove, Admin)
        .params(&[Param::Name { key: "songbook", of: Kind::Songbook }, YES])
        .undo(Irreversible)
        .says("Take a free songbook's songs back out, but those changed or used.")
        .ex(&["songbook remove Hymnal --yes"]),
    // Themes.
    row("theme.templates", Themes, &["theme", "templates"], Read, Everyone)
        .room()
        .logged()
        .params(&[THEME])
        .says("A theme's templates.")
        .ex(&["theme templates Classic"]),
    row("theme.main", Themes, &["theme", "main"], Configure, NotButtons).shows()
        .runs(&THEME_ROWS)
        .params(&[THEME])
        .says("The main theme.")
        .ex(&["theme main Classic"]).seen(Seen::Always),
    row("theme.duplicate", Themes, &["theme", "duplicate"], Prepare, NotButtons)
        .runs(&THEME_ROWS)
        .room()
        .params(&[THEME, Param::Optional(&Param::Words { key: "as", most: 1 })])
        .says("Make a copy of a theme.")
        .ex(&["theme duplicate Classic", "theme duplicate Classic as Easter"]).seen(Seen::Never),
    row("theme.rename", Themes, &["theme", "rename"], Edit, NotButtons)
        .runs(&THEME_ROWS)
        .room()
        .params(&[THEME, NEW_NAME])
        .says("Rename a theme.")
        .ex(&["theme rename Classic to Plain"]).seen(Seen::Never),
    row("theme.delete", Themes, &["theme", "delete"], Remove, NotButtons)
        .runs(&THEME_ROWS)
        .params(&[THEME, YES])
        .undo(Irreversible)
        .says("Delete a theme.")
        .ex(&["theme delete Easter --yes"]),
    row("theme.box", Themes, &["theme", "box"], Edit, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .room()
        .params(&[THEME, TEMPLATE, OBJECT, STYLE_AND_FRAME])
        .says("A template box's look and place.")
        .ex(&["theme box Classic Lyrics 1 size=80 x=0"]).seen(Seen::Always),
    row("theme.template", Themes, &["theme", "template"], Edit, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .room()
        .params(&[THEME, TEMPLATE, Param::Settings { keys: TEMPLATE_FOR_KEYS }])
        .says("Whether a template is used for songs, for the Bible, both, or neither.")
        .ex(&["theme template Classic Lyrics for=songs"]).seen(Seen::Always),
    // The Theme Editor's keys over the templates shown: the usual ones, or with `in VERSION` a
    // version's.
    row("theme.template-add", Themes, &["theme", "template", "add"], Edit, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .room()
        .params(&[
            THEME,
            Param::Optional(&Param::Name { key: "after", of: Kind::Template }),
            Param::Optional(&Param::Name { key: "in", of: Kind::Version }),
            Param::Optional(&Param::Words { key: "as", most: usize::MAX }),
        ])
        .since(UNRELEASED)
        .says("A template, as the Theme Editor's Add makes it: with the main box of the one it follows.")
        .ex(&["theme template add Classic", "theme template add Classic after Lyrics in Offering as Giving"]).seen(Seen::WhenUp(Kind::Theme)),
    row("theme.template-duplicate", Themes, &["theme", "template", "duplicate"], Edit, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .room()
        .params(&[
            THEME,
            TEMPLATE,
            Param::Optional(&Param::Name { key: "in", of: Kind::Version }),
            Param::Optional(&Param::Words { key: "as", most: usize::MAX }),
        ])
        .since(UNRELEASED)
        .says("A copy of a template, after it.")
        .ex(&["theme template duplicate Classic Lyrics", "theme template duplicate Classic Lyrics as Lyrics big"]).seen(Seen::WhenUp(Kind::Theme)),
    row("theme.template-copy-to", Themes, &["theme", "template", "duplicate"], Edit, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .room()
        .params(&[THEME, TEMPLATE, Param::Name { key: "to", of: Kind::Version }])
        .since(UNRELEASED)
        .says("A copy of a usual template in one of the theme's versions, as the version's Add a Copy Of.")
        .ex(&["theme template duplicate Classic Lyrics to Offering"]).seen(Seen::WhenUp(Kind::Theme)),
    row("theme.template-delete", Themes, &["theme", "template", "delete"], Remove, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .params(&[THEME, TEMPLATE, Param::Optional(&Param::Name { key: "in", of: Kind::Version })])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("Delete a template at once, as the Theme Editor does; undo puts it back.")
        .ex(&["theme template delete Classic \"Lyrics copy\"", "theme template delete Classic Lyrics in Offering"]),
    row("theme.template-rename", Themes, &["theme", "template", "rename"], Edit, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .room()
        .params(&[THEME, TEMPLATE, Param::Optional(&Param::Name { key: "in", of: Kind::Version }), NEW_NAME])
        .since(UNRELEASED)
        .says("Rename a template.")
        .ex(&["theme template rename Classic Lyrics to Words"]).seen(Seen::Never),
    row("theme.template-move", Themes, &["theme", "template", "move"], Edit, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .room()
        .params(&[
            THEME,
            TEMPLATE,
            Param::Optional(&Param::Name { key: "in", of: Kind::Version }),
            Param::Words { key: "place", most: 1 },
        ])
        .since(UNRELEASED)
        .says("Move a template up or down the list, or to a place in it.")
        .ex(&["theme template move Classic Lyrics up", "theme template move Classic Lyrics in Offering 1"]).seen(Seen::WhenUp(Kind::Theme)),
    // What live values change on one of a template's own objects (its shapes, pictures and
    // text, not the boxes for a slide's words), in `slide link`'s words, saved as `theme box`'s
    // changes are. Not a room phone's, for the reason `prop.link` isn't.
    row("theme.link", Values, &["theme", "link"], Edit, NotButtons).restyles()
        .runs(&VALUE_ROWS)
        .params(&[THEME, TEMPLATE, OBJECT, Param::Words { key: "link", most: usize::MAX }])
        .since(UNRELEASED)
        .says("What live values change on one of a template's own objects.")
        .ex(&[
            "theme link Evening Lyrics Total fields",
            "theme link Evening Lyrics Bar fill fundraiser.raised / fundraiser.goal",
            "theme link Evening Lyrics Total show-when fundraiser.raised",
            "theme link Evening Lyrics Bar off",
        ]).seen(Seen::Always),
    row("version.list", Themes, &["version", "list"], Read, Everyone)
        .read()
        .room()
        .says("The theme versions, the themes that have each, and the one on.")
        .ex(&["version list"]),
    row("version.add", Themes, &["version", "add"], Prepare, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .room()
        .params(&[
            TITLE,
            Param::Name { key: "to", of: Kind::Theme },
            Param::Optional(&Param::Words { key: "from", most: usize::MAX }),
        ])
        .says("Give a theme a version, starting from copies of its templates.")
        .ex(&["version add Offering to Classic"]).seen(Seen::WhenUp(Kind::Theme)),
    row("version.rename", Themes, &["version", "rename"], Edit, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .room()
        .params(&[VERSION, TITLE])
        .says("Rename a theme version.")
        .ex(&["version rename Offering Giving"]).seen(Seen::Never),
    row("version.remove", Themes, &["version", "remove"], Remove, NotButtons).restyles()
        .runs(&THEME_ROWS)
        .params(&[VERSION, Param::Name { key: "from", of: Kind::Theme }])
        .says("Take a version off a theme.")
        .ex(&["version remove Offering from Classic"]),
    row("version.use", Themes, &["version", "use"], Live, Everyone).shows()
        .runs(&THEME_ROWS)
        .room()
        .params(&[VERSION, Param::Optional(&Param::Flag { word: "--keep" })])
        .says("Show every screen in that version, until the next item (with --keep, until switched back).")
        .ex(&["version use Offering", "version use Offering --keep"]),
    row("version.off", Themes, &["version", "off"], Live, Everyone).shows()
        .runs(&THEME_ROWS)
        .room()
        .says("Back to the usual look.")
        .ex(&["version off"]),
    row("version.keep", Themes, &["version", "keep"], Live, Everyone)
        .runs(&THEME_ROWS)
        .room()
        .params(&[ON_OFF])
        .says("The version on stays after the next item, or not.")
        .ex(&["version keep on"]),
    row("playlist.item-show-with", Playlists, &["playlist", "item"], Edit, NotButtons)
        .runs(&PLAYLISTS)
        .room()
        .params(&[
            ITEM_NUMBER,
            Param::Flag { word: "show-with" },
            VERSION,
            Param::Optional(&Param::Flag { word: "--keep" }),
            IN_PLAYLIST,
        ])
        .says("A playlist's song or passage goes on screen in that version.")
        .ex(&["playlist item 2 show-with Offering", "playlist item 2 show-with usual in Sunday"]).seen(Seen::Always),
    row("song.text", Songs, &["song", "text"], Read, Everyone)
        .room()
        .logged()
        .params(&[SONG])
        .says("A song as song text.")
        .ex(&["song text \"Amazing Grace\""]),
    row("song.text-file", Songs, &["song", "text"], Edit, Computer)
        .runs(&SONG_ROWS)
        .params(&[SONG, Param::File { key: "file", exists: true }])
        .undo(Undoable)
        .says("Replace a song's words from a song text file; its slides keep their looks.")
        .ex(&["song text \"Amazing Grace\" grace.txt"]),
    row("song.reload", Import, &["song", "reload"], Edit, NotButtons)
        .room()
        .params(&[SONG, Param::Optional(&Param::Flag { word: "--now" })])
        .says("Read a song again from its file, if changed outside the app.")
        .ex(&["song reload \"Amazing Grace\"", "song reload \"Amazing Grace\" --now"]).seen(Seen::WhenUp(Kind::Song)),
    // Every song at once: from a page, one song at a time.
    row("song.reload-all", Import, &["song", "reload"], Edit, Admin)
        .params(&[Param::Optional(&Param::Flag { word: "--now" })])
        .says("Read every song again from its file, and the songs put in the Songs folder.")
        .ex(&["song reload", "song reload all"]).seen(Seen::Always),
    row("song.keep", Import, &["song", "keep"], Edit, NotButtons)
        .runs(&SONG_ROWS)
        .song_as_is()
        .room()
        .params(&[SONG])
        .undo(Irreversible)
        .says("Save SoftPresenter's version over a file changed outside it.")
        .ex(&["song keep \"Amazing Grace\""]).seen(Seen::Never),
    row("song.export", Import, &["song", "export"], Prepare, Computer)
        .params(&[
            SONGS,
            Param::Optional(&Param::Name { key: "--playlist", of: Kind::Playlist }),
            Param::File { key: "--to", exists: false },
            Param::Optional(&Param::Flag { word: "--no-videos" }),
            Param::Optional(&Param::Words { key: "--without", most: usize::MAX }),
        ])
        .says("A song pack of songs, and a playlist, to open on another computer; --without leaves songs out.")
        .ex(&["song export \"Amazing Grace\" --to grace.sppack"]),
    row("song.import-pack", Import, &["song", "import"], Prepare, Computer)
        .params(&[
            Param::File { key: "file", exists: true },
            Param::Optional(&Param::Choice { key: "same", values: &["--check", "--skip", "--replace", "--keep-both", "--keep-different"] }),
            Param::Optional(&Param::Words { key: "--without", most: usize::MAX }),
        ])
        .finishes(Job)
        .says("A song pack's songs; ones already here are skipped unless told, and --without leaves songs out.")
        .ex(&["song import grace.sppack --keep-both", "song import grace.sppack --check", "song import sunday.sppack --without \"Amazing Grace\""]),
    row("job", Import, &["job"], Read, Everyone)
        .room()
        .params(&[Param::Number { key: "job", min: 1.0, max: f64::MAX, unit: Unit::Place }])
        .says("How a job is going, or how it went.")
        .ex(&["job 1"]),
    row("song.import-pptx", Import, &["song", "import"], Prepare, Computer)
        .params(&[
            Param::File { key: "file", exists: true },
            Param::Optional(&Param::Choice { key: "--as", values: &["slides", "pictures"] }),
        ])
        .says("A presentation as editable slides, or as pictures of its slides.")
        .ex(&["song import talk.pptx", "song import talk.pptx --as pictures"]),
    // Changing a slide.
    row("slide", Slides, &["slide"], Read, Everyone)
        .by_number()
        .read()
        .room()
        .params(&[SONG, SLIDE])
        .says("A slide's objects: words, place and look.")
        .ex(&["slide \"Amazing Grace\" 2", "slide 3 2"]),
    row("slide.item", Slides, &["slide", "item"], Read, Everyone)
        .read()
        .room()
        .params(&[ITEM_NUMBER, SLIDE, IN_PLAYLIST])
        .says("The same for a slide of a playlist's item.")
        .ex(&["slide item 2 1", "slide item 2 1 in Sunday"]),
    row("slide.text", Slides, &["slide", "text"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, OPT_OBJECT, TEXT])
        .undo(Undoable)
        .says("An object's words.")
        .ex(&["slide text \"Amazing Grace\" 2 \"New words\""]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.style", Slides, &["slide", "style"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDES, OPT_OBJECT, STYLE])
        .undo(Undoable)
        .says("An object's look, on one slide or all of them.")
        .ex(&["slide style \"Amazing Grace\" 2 size=90", "slide style \"Amazing Grace\" all size=90"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.style.keys", Slides, &["slide", "style", "keys"], Read, NotButtons)
        .room()
        .logged()
        .says("The settings slide style takes.")
        .ex(&["slide style keys"]),
    row("slide.frame", Slides, &["slide", "frame"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDES, OBJECT, FRAME])
        .undo(Undoable)
        .says("Where an object sits, in the slide's pixels.")
        .ex(&["slide frame \"Amazing Grace\" 2 1 x=100 y=100 w=800 h=400"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.add", Slides, &["slide", "add"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[
            SONG,
            Param::Optional(&Param::Number { key: "after", min: 1.0, max: f64::MAX, unit: Unit::Place }),
            Param::Optional(&Param::Name { key: "group", of: Kind::Group }),
            TEXT,
        ])
        .undo(Undoable)
        .says("A new slide, at the end unless after another.")
        .ex(&["slide add \"Amazing Grace\" \"New words\"", "slide add \"Amazing Grace\" after 2 \"New words\""]).seen(Seen::WhenUp(Kind::Song)),
    // A slide with no words: empty, laid out like the one before it (Add Slide), or showing a
    // media bin item (Add to … as a Slide).
    row("slide.add-blank", Slides, &["slide", "add"], Edit, NotButtons)
        .room_at_a_box()
        .runs(&SLIDE_ROWS)
        .params(&[
            SONG,
            Param::Optional(&Param::Number { key: "after", min: 1.0, max: f64::MAX, unit: Unit::Place }),
            Param::Optional(&Param::Name { key: "group", of: Kind::Group }),
            Param::Flag { word: "--blank" },
        ])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("A new empty slide, laid out like the one before it.")
        .ex(&["slide add \"Amazing Grace\" after 2 --blank"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.add-media", Slides, &["slide", "add"], Edit, NotButtons)
        .room_at_a_box()
        .runs(&SLIDE_ROWS)
        .params(&[
            SONG,
            Param::Optional(&Param::Number { key: "after", min: 1.0, max: f64::MAX, unit: Unit::Place }),
            Param::Optional(&Param::Name { key: "group", of: Kind::Group }),
            Param::Name { key: "--media", of: Kind::Media },
        ])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("A new slide that shows a picture or video from the media bin.")
        .ex(&["slide add Announcements --media \"Welcome.png\""]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.delete", Slides, &["slide", "delete"], Remove, NotButtons)
        .runs(&SLIDE_ROWS)
        .params(&[SONG, SLIDES])
        .undo(Undoable)
        .says("Delete slides: one, or several (1,3,5, 2-4, #IDs) found first, as one undo step.")
        .ex(&["slide delete \"Amazing Grace\" 2", "slide delete \"Amazing Grace\" 2,4"]),
    row("slide.duplicate", Slides, &["slide", "duplicate"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDES])
        .undo(Undoable)
        .says("Make a copy of slides: one, or several, the copies after the last of them.")
        .ex(&["slide duplicate \"Amazing Grace\" 2", "slide duplicate \"Amazing Grace\" 2-3"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.move", Slides, &["slide", "move"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDES, PLACE])
        .undo(Undoable)
        .says("Move slides to another place: one, or several together in their order.")
        .ex(&["slide move \"Amazing Grace\" 2 to 1", "slide move \"Amazing Grace\" 3,5 to 1"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.group", Slides, &["slide", "group"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, TITLE])
        .undo(Undoable)
        .says("A slide starts a group of that name, or renames its group.")
        .ex(&["slide group \"Amazing Grace\" 2 Chorus"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.label", Slides, &["slide", "label"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, Param::Words { key: "label", most: 1 }])
        .undo(Undoable)
        .says("A slide's label, or none.")
        .ex(&["slide label \"Amazing Grace\" 2 Ending"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.notes", Slides, &["slide", "notes"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, TEXT])
        .undo(Undoable)
        .says("A slide's notes, or none.")
        .ex(&["slide notes \"Amazing Grace\" 2 \"Slow down\""]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.enable", Slides, &["slide", "enable"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE])
        .undo(Undoable)
        .says("Switch a slide on again.")
        .ex(&["slide enable \"Amazing Grace\" 2"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.disable", Slides, &["slide", "disable"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE])
        .undo(Undoable)
        .says("Switch a slide off: it is passed over.")
        .ex(&["slide disable \"Amazing Grace\" 2"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.checked", Slides, &["slide", "checked"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE])
        .undo(Undoable)
        .says("Take the tag off a slide that came in from a presentation needing a look.")
        .ex(&["slide checked \"Amazing Grace\" 2"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.hotkey", Slides, &["slide", "hotkey"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, Param::Words { key: "key", most: 1 }])
        .undo(Undoable)
        .says("A slide's hot key, or none.")
        .ex(&["slide hotkey \"Amazing Grace\" 2 A"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.transition", Slides, &["slide", "transition"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, TRANSITION])
        .undo(Undoable)
        .says("How a slide comes on, or none.")
        .ex(&["slide transition \"Amazing Grace\" 2 fade 1"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.go-next", Slides, &["slide", "go-next"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, Param::Words { key: "seconds", most: 1 }])
        .undo(Undoable)
        .says("On to the next slide by itself after so long, or not.")
        .ex(&["slide go-next \"Amazing Grace\" 2 8"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.template", Slides, &["slide", "template"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, TEMPLATE])
        .undo(Undoable)
        .says("The template a slide uses, or the automatic one.")
        .ex(&["slide template \"Amazing Grace\" 2 Lyrics"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.media", Slides, &["slide", "media"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, MEDIA])
        .undo(Undoable)
        .says("A picture or video behind a slide, or none.")
        .ex(&["slide media \"Amazing Grace\" 2 Sunrise"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.macro", Slides, &["slide", "macro"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, MACRO])
        .undo(Undoable)
        .says("A macro a slide runs when it goes on screen, or none.")
        .ex(&["slide macro \"Amazing Grace\" 2 Start"]).seen(Seen::WhenUp(Kind::Song)),
    row("slide.timer", Slides, &["slide", "timer"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, TIMER])
        .undo(Undoable)
        .says("A timer a slide starts when it goes on screen, or none.")
        .ex(&["slide timer \"Amazing Grace\" 2 Countdown"]).seen(Seen::WhenUp(Kind::Song)),
    // A web page runs its own scripts on the screens: put up at the computer only.
    row("slide.web", Slides, &["slide", "web"], Edit, Computer)
        .runs(&SLIDE_ROWS)
        .params(&[SONG, SLIDE, Param::Words { key: "url", most: 1 }])
        .undo(Undoable)
        .says("A live web page on a slide.")
        .ex(&["slide web \"Amazing Grace\" 2 example.org"]),
    row("slide.web-off", Slides, &["slide", "web"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDE, Param::Flag { word: "off" }])
        .undo(Undoable)
        .says("Take a slide's web page off.")
        .ex(&["slide web \"Amazing Grace\" 2 off"]).seen(Seen::WhenUp(Kind::Song)),
    // What live values change on an object: its `{value.part}` fields, its picture, how much of a
    // shape is drawn (a progress bar), whether it shows.
    row("slide.link", Values, &["slide", "link"], Edit, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[SONG, SLIDES, OBJECT, Param::Words { key: "link", most: usize::MAX }])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("What live values change on an object of a slide, or on every slide.")
        .ex(&[
            "slide link Fundraiser 1 Total fields",
            "slide link Fundraiser 1 Bar fill fundraiser.raised / fundraiser.goal",
            "slide link Fundraiser all Photo picture testimonial.photo",
            "slide link Fundraiser 1 Bar off",
        ]).seen(Seen::WhenUp(Kind::Song)),
    // The objects of a song's slide, a prop, a theme's template or a stage layout, each named by
    // its number, name, role or id (`commands::objects`).
    row("object.list", Slides, &["object", "list"], Read, Everyone)
        .room()
        .read()
        .params(&[TARGET])
        .since(UNRELEASED)
        .says("The objects of a slide, a prop, a template or a stage layout, with their ids.")
        .ex(&[
            "object list slide \"Amazing Grace\" 2",
            "object list prop Welcome",
            "object list template Evening Lyrics",
            "object list stage Band",
        ]),
    row("object.info", Slides, &["object", "info"], Read, Everyone)
        .room()
        .read()
        .params(&[TARGET, OBJECT])
        .since(UNRELEASED)
        .says("One object and every setting it keeps.")
        .ex(&["object info prop Welcome Title", "object info slide \"Amazing Grace\" 2 \"#3f2a9c1d\""]),
    row("object.keys", Slides, &["object", "keys"], Read, Everyone)
        .room()
        .read()
        .since(UNRELEASED)
        .says("The settings object set and object add take.")
        .ex(&["object keys"]),
    row("object.add", Slides, &["object", "add"], Edit, NotButtons).restyles()
        .room()
        .params(&[
            TARGET,
            OBJECT_KIND,
            Param::Optional(&Param::Words { key: "what", most: usize::MAX }),
            Param::Optional(&ANY_SETTINGS),
        ])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("An object, as the editor's Add menu makes it: text, a shape, NDI, AirPlay or linked text.")
        .ex(&[
            "object add slide \"Amazing Grace\" 2 text \"Welcome\" size=80",
            "object add prop Welcome shape star fill=#c00000 x=100 y=100",
            "object add template Evening Lyrics linked Clock",
            "object add stage Band ndi \"STREAM-PC (Camera 1)\"",
        ]).seen(Seen::Target),
    row("object.add-media", Slides, &["object", "add"], Edit, NotButtons).restyles()
        .room()
        .params(&[TARGET, Param::Flag { word: "media" }, MEDIA, Param::Optional(&ANY_SETTINGS)])
        .undo(Undoable)
        .since(UNRELEASED)
        .says("A picture of the media bin, copied into the app's pictures.")
        .ex(&["object add prop Welcome media \"Welcome.png\""]).seen(Seen::Target),
    // A web page runs its own scripts on the screens: put up at the computer only.
    row("object.add-web", Slides, &["object", "add"], Edit, Computer).restyles()
        .params(&[
            TARGET,
            Param::Flag { word: "web" },
            Param::Words { key: "url", most: 1 },
            Param::Optional(&ANY_SETTINGS),
        ])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("A live web page box.")
        .ex(&["object add prop Welcome web example.org"]),
    row("object.set", Slides, &["object", "set"], Edit, NotButtons).restyles()
        .room()
        .params(&[TARGET, OBJECT, ANY_SETTINGS])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("An object's settings, as the inspector's tabs have them.")
        .ex(&[
            "object set prop Welcome Bar fill=#c00000 corners=20 x=100",
            "object set slide \"Amazing Grace\" 2 main size=90 build_in=dissolve",
            "object set stage Band Clock opacity=80 box_shadow=on",
        ]).seen(Seen::Target),
    row("object.set-url", Slides, &["object", "set"], Edit, Computer).restyles()
        .params(&[TARGET, OBJECT, Param::Settings { keys: &[Key { key: "url", value: ANY_WORD }] }])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("A web page box's address.")
        .ex(&["object set prop Welcome \"Web page\" url=example.org"]),
    row("object.delete", Slides, &["object", "delete"], Remove, NotButtons).restyles()
        .params(&[TARGET, OBJECT])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("Delete an object.")
        .ex(&["object delete prop Welcome Bar"]),
    row("object.duplicate", Slides, &["object", "duplicate"], Edit, NotButtons).restyles()
        .room()
        .params(&[TARGET, OBJECT])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("Make a copy of an object beside it.")
        .ex(&["object duplicate template Evening Lyrics Logo"]).seen(Seen::Target),
    row("object.order", Slides, &["object", "order"], Edit, NotButtons).restyles()
        .room()
        .params(&[TARGET, OBJECT, Param::Words { key: "place", most: 1 }])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("Move an object up or down the stack, or to a place in it.")
        .ex(&["object order prop Welcome Bar front", "object order slide \"Amazing Grace\" 2 \"#3f2a\" 1"]).seen(Seen::Target),
    row("object.rename", Slides, &["object", "rename"], Edit, NotButtons).restyles()
        .room()
        .params(&[TARGET, OBJECT, TITLE])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("Rename an object.")
        .ex(&["object rename stage Band 3 \"Big clock\""]).seen(Seen::Target),
    row("object.hide", Slides, &["object", "hide"], Edit, NotButtons).restyles()
        .room()
        .params(&[TARGET, OBJECT, Param::Optional(&ON_OFF)])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("Hide an object, or show it again.")
        .ex(&["object hide prop Welcome Bar", "object hide prop Welcome Bar off"]).seen(Seen::Target),
    row("object.lock", Slides, &["object", "lock"], Edit, NotButtons).restyles()
        .room()
        .params(&[TARGET, OBJECT, Param::Optional(&ON_OFF)])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("Lock an object so a click on the slide leaves it, or unlock it.")
        .ex(&["object lock template Evening Lyrics Logo", "object lock template Evening Lyrics Logo off"]).seen(Seen::Target),
    // The inspector's Animation tab, which slides and props have (a template's and a stage
    // layout's objects have no builds): its Click order, read, and its two rows.
    row("object.builds", Slides, &["object", "builds"], Read, Everyone)
        .room()
        .read()
        .params(&[TARGET])
        .since(UNRELEASED)
        .says("How each object of a slide or a prop comes on and goes off, and the order clicks set them going.")
        .ex(&["object builds slide \"Amazing Grace\" 2", "object builds prop Welcome"]),
    row("object.build", Slides, &["object", "build"], Edit, NotButtons).restyles()
        .room()
        .params(&[
            TARGET,
            OBJECT,
            Param::Choice { key: "build", values: &["in", "out"] },
            Param::Optional(&Param::Choice { key: "effect", values: &["none", "dissolve", "fly", "zoom"] }),
            Param::Optional(&Param::Settings { keys: BUILD_KEYS }),
        ])
        .undo(Undoable)
        .runs(&OBJECT_ROWS)
        .since(UNRELEASED)
        .says("How an object of a slide or a prop comes on or goes off, as the Animation tab sets it.")
        .ex(&[
            "object build prop Welcome Sun in fly side=left seconds=1 start=click",
            "object build slide \"Amazing Grace\" 2 main out dissolve",
            "object build prop Welcome Sun in delay=0.5",
        ]).seen(Seen::Target),
    // Screens and settings.
    row("displays", Screens, &["displays"], Read, Everyone).says("The displays connected now.").ex(&["displays"]),
    row("decklink", Screens, &["decklink"], Read, Everyone)
        .says("The DeckLink outputs, their formats and keying.")
        .ex(&["decklink"]),
    row("screen.add", Screens, &["screen", "add"], Setup, NotButtons)
        .runs(&SCREEN_ROWS)
        .params(&[
            Param::Choice { key: "kind", values: &["audience", "stage"] },
            TITLE,
            Param::Optional(&Param::AfterKey(&Param::Words { key: "on", most: 2 })),
        ])
        .finishes(Output)
        .says("A new screen, on a display, in a window, or on a DeckLink output.")
        .ex(&["screen add audience Main", "screen add stage Stage on window"]),
    // NDI sends a screen to anyone on the network who asks, with no password.
    row("screen.add-ndi", Screens, &["screen", "add"], Setup, Computer)
        .runs(&SCREEN_ROWS)
        .params(&[
            Param::Choice { key: "kind", values: &["audience", "stage"] },
            TITLE,
            Param::AfterKey(&Param::Words { key: "on", most: 2 }),
        ])
        .finishes(Output)
        .says("A new screen sent over NDI.")
        .ex(&["screen add audience Stream on ndi Stream"]),
    row("screen.set", Screens, &["screen", "set"], Setup, NotButtons)
        .runs(&SCREEN_ROWS)
        .params(&[SCREEN, Param::Settings { keys: SCREEN_KEYS }])
        .finishes(Output)
        .says("A screen's settings: its name, output, format, keyer, layers, theme and more.")
        .ex(&["screen set Main name=Front", "screen set Main output=window"]),
    row("screen.set-ndi", Screens, &["screen", "set"], Setup, Computer)
        .runs(&SCREEN_ROWS)
        .params(&[SCREEN, Param::Settings { keys: SCREEN_KEYS }])
        .finishes(Output)
        .says("Send a screen over NDI, or rename its NDI output.")
        .ex(&["screen set Main output=ndi:Stream"]),
    row("screen.voxlive", Screens, &["screen"], Setup, NotButtons)
        .runs(&SCREEN_ROWS)
        .params(&[SCREEN, Param::Flag { word: "voxlive" }, ON_OFF])
        .says("Whether a screen shows VoxLive's captions in their place, the short way.")
        .ex(&["screen Main voxlive off"]),
    row("screen.delete", Screens, &["screen", "delete"], Remove, NotButtons)
        .runs(&SCREEN_ROWS)
        .params(&[SCREEN, YES])
        .undo(Irreversible)
        .says("Delete a screen.")
        .ex(&["screen delete Stage --yes"]),
    row("settings", Settings, &["settings"], Read, Everyone)
        .room()
        .says("The choices kept between runs.")
        .ex(&["settings"]),
    row("groups", Settings, &["groups"], Read, Everyone)
        .read()
        .room()
        .says("Each group's colour, and the letter key that jumps to it.")
        .ex(&["groups"]),
    row("settings.set", Settings, &["settings", "set"], Configure, NotButtons)
        .runs(&SETTINGS_ROWS)
        .params(&[Param::Settings { keys: SETTINGS_KEYS }])
        .says("Set choices kept between runs: transitions, the copyright line, the end mark, the view.")
        .ex(&[
            "settings set transition=fade:1",
            "settings set copyright=first",
            "settings set transition=push:0.6:from-left",
            "settings set end_look_mark=bullet end_look_size=120",
            "settings set church_languages=ru,en",
            "settings set live_edit=on",
        ]).seen(Seen::Unless(SETTINGS_UNSEEN)),
    // The window's language is the operator's: a page never changes it.
    row("settings.set-language", Settings, &["settings", "set"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[Param::Settings {
            keys: &[Key {
                key: "language",
                value: Param::Choice { key: "language", values: &["auto", "en", "es", "ru", "uk", "de"] },
            }],
        }])
        .says("The app's own language.")
        .ex(&["settings set language=de"]).seen(Seen::Never),
    // Settings › About's Start when this computer starts: the computer's own sign-in items, so
    // the computer's alone.
    row("settings.set-start-at-login", Settings, &["settings", "set"], Machine, Computer)
        .params(&[Param::Settings { keys: &[Key { key: "start_at_login", value: ON_OFF_VALUE }] }])
        .since(UNRELEASED)
        .says("Whether the computer opens SoftPresenter when someone signs in to it.")
        .ex(&["settings set start_at_login=on"]),
    // Settings › Keys: what each key that runs the show does, through the table's own methods.
    row("keys", Settings, &["keys"], Read, Everyone)
        .since(UNRELEASED)
        .says("Every show key and what it does, the key layout and how a click shows a slide.")
        .ex(&["keys"]),
    row("keys.set", Settings, &["keys", "set"], Configure, NotButtons)
        .runs(&SETTINGS_ROWS)
        .since(UNRELEASED)
        .params(&[SHOW_KEY, Param::Name { key: "action", of: Kind::KeyAction }])
        .says("What a key that runs the show does.")
        .ex(&["keys set esc clear_slide", "keys set space next"]).seen(Seen::Never),
    row("keys.add", Settings, &["keys", "add"], Configure, NotButtons)
        .runs(&SETTINGS_ROWS)
        .since(UNRELEASED)
        .params(&[SHOW_KEY])
        .says("A key added to the list, doing nothing until it is set.")
        .ex(&["keys add b"]).seen(Seen::Never),
    row("keys.remove", Settings, &["keys", "remove"], Configure, NotButtons)
        .runs(&SETTINGS_ROWS)
        .since(UNRELEASED)
        .params(&[SHOW_KEY])
        .says("A key added, taken out of the list.")
        .ex(&["keys remove b"]).seen(Seen::Never),
    row("keys.reset", Settings, &["keys", "reset"], Configure, NotButtons)
        .runs(&SETTINGS_ROWS)
        .since(UNRELEASED)
        .says("Every key back to what the key layout gives it, and the keys added out.")
        .ex(&["keys reset"]).seen(Seen::Never),
    row("keys.layout", Settings, &["keys", "layout"], Configure, NotButtons)
        .runs(&SETTINGS_ROWS)
        .since(UNRELEASED)
        .params(&[Param::Choice { key: "layout", values: &["standard", "alternative"] }])
        .says("The key layout: every row does what it gives it; the keys added stay.")
        .ex(&["keys layout alternative", "keys layout standard"]).seen(Seen::Never),
    row("keys.click", Settings, &["keys", "click"], Configure, NotButtons)
        .runs(&SETTINGS_ROWS)
        .since(UNRELEASED)
        .params(&[Param::Choice { key: "click", values: &["one", "double"] }])
        .says("What puts a slide on screen with the pointer: one click, or a double-click.")
        .ex(&["keys click double"]).seen(Seen::Never),
    // NDI here, as Settings › Integrations' card says it. Installing, updating and removing it
    // stay with that card, at the computer: NDI's licence is a person's to read and accept.
    row("ndi.status", Settings, &["ndi", "status"], Read, Computer)
        .since(UNRELEASED)
        .says("NDI on this computer: whether it is installed, its version, and whether a newer one may be available.")
        .ex(&["ndi status"]),
    // Opened again, it puts the song's words in place of what the operator has typed there.
    row("view.words", Slides, &["view", "words"], Live, NotButtons)
        .runs(&SLIDE_ROWS)
        .room()
        .params(&[Param::Optional(&SONG)])
        .says("Edit Words: a song's words as text to change.")
        .ex(&["view words", "view words \"Amazing Grace\""]),
    row("help", Settings, &["help"], Read, Everyone)
        .read()
        .room()
        .params(&[Param::Optional(&Param::Name { key: "command", of: Kind::Command })])
        .says("The help, or the help for one command.")
        .ex(&["help", "help slide"]),
    // Undo.
    row("undo", Show, &["undo"], Edit, NotButtons)
        .room()
        .undo(Undoable)
        .says("Undo the last change to a song, whatever the window shows.")
        .ex(&["undo"]).seen(Seen::Always),
    row("redo", Show, &["redo"], Edit, NotButtons).room().undo(Undoable).says("Do it again.").ex(&["redo"]).seen(Seen::Always),
    // The menu bar's items include Quit.
    row("menu.choose", Settings, &["menu"], Machine, Computer)
        .params(&[Param::Name { key: "item", of: Kind::MenuItem }])
        .says("Choose a menu bar item, as a click on it does.")
        .ex(&["menu ShowLiveSong"]),
    // `--start`, not offered to people, is what a second start of the app sends (`one_copy`).
    row("front", Settings, &["front"], Machine, Computer)
        .params(&[Param::Optional(&Param::Flag { word: "--start" })])
        .says("Bring the window to the front, restored if it was minimised.")
        .ex(&["front"]),
    // Updates.
    row("update", Updates, &["update"], Read, Computer)
        .says("What the last check for a newer version found, and when.")
        .ex(&["update", "update status"]),
    row("update.check", Updates, &["update", "check"], Machine, Computer)
        .finishes(Connection)
        .says("Ask now whether there is a newer version, and wait for the answer.")
        .ex(&["update check"]),
    // The Updates row's own keys, each only while the row offers it.
    row("update.install", Updates, &["update", "install"], Machine, Computer)
        .undo(Irreversible)
        .since(UNRELEASED)
        .says(
            "Put the version ready in and start again (Update and Restart); refused while anything is on the screens.",
        )
        .ex(&["update install"]),
    row("update.agree", Updates, &["update", "agree"], Machine, Computer)
        .runs(&UPDATE_ROWS)
        .params(&[Param::Optional(&ON_OFF)])
        .since(UNRELEASED)
        .says("Say yes to the version ready, so it goes in at quit (Update When I Quit), or take it back.")
        .ex(&["update agree", "update agree off"]),
    row("update.cancel", Updates, &["update", "cancel"], Machine, Computer)
        .runs(&UPDATE_ROWS)
        .since(UNRELEASED)
        .says("Stop the download under way and delete what came down.")
        .ex(&["update cancel"]),
    row("update.daily", Updates, &["update", "daily"], Configure, Computer)
        .runs(&UPDATE_ROWS)
        .params(&[ON_OFF])
        .since(UNRELEASED)
        .says("Check for a newer version once a day by itself, or only when asked.")
        .ex(&["update daily on", "update daily off"]),
    // The copies made before updates, and going back (Settings › About).
    row("update.copies", Updates, &["update", "copies"], Read, Computer)
        .since(UNRELEASED)
        .says("The copies of the songs, playlists, themes and settings made before updates, numbered, newest first.")
        .ex(&["update copies"]),
    row("update.put-back", Updates, &["update", "put-back"], Machine, Computer)
        .params(&[Param::Number { key: "copy", min: 1.0, max: f64::MAX, unit: Unit::Place }, YES])
        .since(UNRELEASED)
        .says("Put one of those copies back and start again, everything as it is now copied first; refused while anything is on the screens.")
        .ex(&["update put-back 1 --yes"]),
    row("update.go-back", Updates, &["update", "go-back"], Machine, Computer)
        .params(&[YES])
        .since(UNRELEASED)
        .says("Put the version before this one back in and start again, the songs and settings staying; refused while anything is on the screens.")
        .ex(&["update go-back --yes"]),
    // Notices.
    row("notices", Settings, &["notices"], Read, Everyone)
        .read()
        .room()
        .says("The notices: information, trouble and questions, each with its answers.")
        .ex(&["notices"]),
    row("notices.answer", Settings, &["notices", "answer"], Edit, NotButtons)
        .room()
        .params(&[Param::Name { key: "notice", of: Kind::Notice }, Param::Words { key: "answer", most: 1 }])
        .says("Answer a question, as its button does.")
        .ex(&["notices answer 1 outside:reload", "notices answer 1 drop:add"]).seen(Seen::Always),
    // Letting a device show its screen is decided at the computer; at a Room box, where nobody
    // sits, by its pages. With an AirPlay box on the screens the picture is seen at once.
    // (Without `.room_at_a_box()` it is the box's admin's alone, not all its phones'.)
    row("notices.answer-mirror", Settings, &["notices", "answer"], Configure, NotButtons)
        .only_at_a_box()
        .room_at_a_box()
        .params(&[Param::Name { key: "notice", of: Kind::Notice }, Param::Words { key: "answer", most: 1 }])
        .says("Let a device show its screen, or not, as the question's button does.")
        .ex(&["notices answer 1 mirror:allow"]).seen(Seen::Always),
    // Reading the saved sign-ins again may have the computer ask the person at it first.
    row("notices.answer-keychain", Settings, &["notices", "answer"], Machine, Computer)
        .params(&[
            Param::Name { key: "notice", of: Kind::Notice },
            Param::Choice { key: "answer", values: &["keychain:try-again"] },
        ])
        .finishes(Connection)
        .since(UNRELEASED)
        .says("Read the saved sign-ins macOS kept from SoftPresenter again, as the entry's Try Again does.")
        .ex(&["notices answer 1 keychain:try-again"]),
    // The computer's own settings open there, and restarting is the person's to choose.
    row("notices.answer-camera", Settings, &["notices", "answer"], Machine, Computer)
        .params(&[
            Param::Name { key: "notice", of: Kind::Notice },
            Param::Choice {
                key: "answer",
                values: &["camera:settings", "camera:restart", "camera:clear-restart", "camera:cancel"],
            },
        ])
        .since(UNRELEASED)
        .says("Open the computer's camera settings, or restart SoftPresenter, as the notice's keys do.")
        .ex(&["notices answer 1 camera:settings", "notices answer 1 camera:restart"]),
    // Whether this computer sends anonymous reports is decided at the computer.
    row("notices.answer-reports", Settings, &["notices", "answer"], Configure, Computer)
        .params(&[Param::Name { key: "notice", of: Kind::Notice }, Param::Words { key: "answer", most: 1 }])
        .since(UNRELEASED)
        .says("Send anonymous reports, or not, as the question's button does.")
        .ex(&["notices answer 1 reports:on"]),
    // An AI assistant's command that waits on the person's yes in the window (`mcp::confirm`) is
    // allowed or not at the computer.
    row("notices.answer-agent", Settings, &["notices", "answer"], Configure, Computer)
        .params(&[
            Param::Name { key: "notice", of: Kind::Notice },
            Param::Choice { key: "answer", values: &["agent:allow", "agent:deny"] },
        ])
        .since(UNRELEASED)
        .says("Allow an AI assistant's command that waits on a yes in the window, or not, as the question's button does.")
        .ex(&["notices answer 1 agent:allow", "notices answer 1 agent:deny"]),
    // As `media copy`, for many at once: not a room phone's.
    row("notices.answer-copies", Settings, &["notices", "answer"], Edit, NotButtons)
        .params(&[
            Param::Name { key: "notice", of: Kind::Notice },
            Param::Choice { key: "answer", values: &["copies:copy", "copies:leave"] },
        ])
        .since(UNRELEASED)
        .says("Copy the many pictures and videos added from a drive into the library, or leave them there.")
        .ex(&["notices answer 1 copies:copy", "notices answer 1 copies:leave"]).seen(Seen::Never),
    row("notices.seen", Settings, &["notices", "seen"], Live, NotButtons)
        .runs(&SETTINGS_ROWS)
        .room()
        .says("Mark every notice seen, as closing the list does.")
        .ex(&["notices seen"]),
    row("notices.clear", Settings, &["notices", "clear"], Live, NotButtons)
        .runs(&SETTINGS_ROWS)
        .room()
        .says("Clear the notices; a question stays until it is answered.")
        .ex(&["notices clear"]),
    // Anonymous reports.
    row("reports", Settings, &["reports"], Read, Admin)
        .says("Whether anonymous reports are on, and how many have gone this run.")
        .ex(&["reports"]),
    row("reports.show", Settings, &["reports", "show"], Read, Admin)
        .says("The next regular report, as it stands now.")
        .ex(&["reports show"]),
    row("reports.switch", Settings, &["reports"], Configure, Computer)
        .params(&[ON_OFF])
        .says("Switch anonymous reports on or off; off deletes what was waiting.")
        .ex(&["reports on", "reports off"]),
    row("reports.reset-id", Settings, &["reports", "reset-id"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .undo(Irreversible)
        .says("A new random anonymous id.")
        .ex(&["reports reset-id"]),
    // Remote Control.
    row("remote", Remote, &["remote"], Read, Admin)
        .says("Remote Control: on or off, its address, the pages connected and the devices remembered.")
        .ex(&["remote", "remote status"]),
    row("remote.switch", Remote, &["remote"], Configure, Computer)
        .params(&[ON_OFF])
        .finishes(Connection)
        .says("Listen for remote pages, or stop.")
        .ex(&["remote on", "remote off"]),
    row("remote.password", Remote, &["remote", "password"], Secret, Computer)
        .runs(&REMOTE_ROWS)
        .params(&[Param::Secret { key: "password" }])
        .undo(Irreversible)
        .says("Set the password, read from the standard input; every device remembered is forgotten.")
        .ex(&["remote password"]),
    row("remote.port", Remote, &["remote", "port"], Configure, Computer)
        .params(&[PORT])
        .says("The port Remote Control listens on.")
        .ex(&["remote port 4316"]),
    row("remote.listen", Remote, &["remote", "listen"], Configure, Computer)
        .params(&[Param::Choice { key: "on", values: &["this-computer", "network"] }])
        .says("Listen on this computer only, or on every network it is on.")
        .ex(&["remote listen this-computer", "remote listen network"]),
    row("remote.forget", Remote, &["remote", "forget"], Remove, Computer)
        .runs(&REMOTE_ROWS)
        .params(&[Param::Name { key: "device", of: Kind::Device }])
        .undo(Irreversible)
        .says("Forget a device, or all of them: it signs in again.")
        .ex(&["remote forget all"]),
    row("remote.disconnect", Remote, &["remote", "disconnect"], Configure, Admin)
        .runs(&REMOTE_ROWS)
        .params(&[Param::Number { key: "page", min: 1.0, max: f64::MAX, unit: Unit::Place }])
        .says("Close a page's connection; its device stays remembered.")
        .ex(&["remote disconnect 1"]).seen(Seen::Never),
    row("remote.certificate-new", Remote, &["remote", "certificate", "new"], Configure, Computer)
        .undo(Irreversible)
        .finishes(Connection)
        .since(UNRELEASED)
        .says("Make a new certificate with a new key: devices see a new fingerprint and the browser's warning again.")
        .ex(&["remote certificate new"]),
    row("remote.pair", Remote, &["remote", "pair"], Configure, Computer)
        .runs(&REMOTE_ROWS)
        .params(&[Param::Optional(&Param::Flag { word: "--editing" })])
        .says("A one-time code, for two minutes, a program types in to run the show.")
        .ex(&["remote pair", "remote pair --editing"]),
    // A program that only reads: an overlay, a dashboard (`Role::Read`).
    row("remote.pair-read", Remote, &["remote", "pair"], Configure, Computer)
        .runs(&REMOTE_ROWS)
        .params(&[Param::Flag { word: "--read" }])
        .since(UNRELEASED)
        .says("A one-time code, for two minutes, for a program that only reads.")
        .ex(&["remote pair --read"]),
    // At a SoftPresenter Room box: who may drive its screens.
    row("remote.pair-main", Remote, &["remote", "pair"], Configure, Computer)
        .runs(&REMOTE_ROWS)
        .params(&[Param::Flag { word: "--main" }])
        .since(UNRELEASED)
        .says("At a SoftPresenter Room box: a one-time code and key check for a main computer to attach with.")
        .ex(&["remote pair --main"]),
    row("remote.pair-off", Remote, &["remote", "pair", "off"], Configure, Computer)
        .runs(&REMOTE_ROWS)
        .says("Close the pairing open.")
        .ex(&["remote pair off"]),
    // The overlay pages for a streaming program's browser source: their own listener on this
    // computer (plain HTTP on 127.0.0.1, no password), set at the computer, and a pairing to read
    // for one on another computer, as `remote.pair-read` is.
    row("remote.overlays", Remote, &["remote", "overlays"], Read, Admin)
        .since(UNRELEASED)
        .says("Where the overlay pages are, on this computer and over Remote Control, and how many read now.")
        .ex(&["remote overlays", "remote overlays status"]),
    row("remote.overlays-switch", Remote, &["remote", "overlays"], Configure, Computer)
        .params(&[ON_OFF])
        .finishes(Connection)
        .since(UNRELEASED)
        .says("Switch the overlay pages' own listener on this computer on or off; kept across restarts.")
        .ex(&["remote overlays on", "remote overlays off"]),
    row("remote.overlays-port", Remote, &["remote", "overlays", "port"], Configure, Computer)
        .params(&[PORT])
        .since(UNRELEASED)
        .says("The port the overlay pages' listener uses on this computer.")
        .ex(&["remote overlays port 4317"]),
    row("remote.overlays-pair", Remote, &["remote", "overlays", "pair"], Configure, Computer)
        .runs(&REMOTE_ROWS)
        .since(UNRELEASED)
        .says("A one-time code, for two minutes, for a browser source on another computer; it only reads.")
        .ex(&["remote overlays pair"]),
    row("remote.overlays-pair-off", Remote, &["remote", "overlays", "pair", "off"], Configure, Computer)
        .runs(&REMOTE_ROWS)
        .since(UNRELEASED)
        .says("Close the pairing opened for an overlay.")
        .ex(&["remote overlays pair off"]),
    row("remote.overlays-logo", Remote, &["remote", "overlays", "logo"], Configure, Computer)
        .params(&[Param::File { key: "picture", exists: true }])
        .since(UNRELEASED)
        .says("The picture the corner mark shows: a PNG, JPEG or WebP of 2 MB at most, copied in.")
        .ex(&["remote overlays logo /Users/Shared/logo.png"]),
    row("remote.overlays-logo-off", Remote, &["remote", "overlays", "logo", "off"], Configure, Computer)
        .runs(&REMOTE_ROWS)
        .undo(Irreversible)
        .since(UNRELEASED)
        .says("Take the corner mark's picture away.")
        .ex(&["remote overlays logo off"]),
    row("remote.overlays-custom", Remote, &["remote", "overlays", "custom"], Read, Admin)
        .since(UNRELEASED)
        .says("Where your own overlay pages go, and those there, each with its address.")
        .ex(&["remote overlays custom"]),
    row("remote.overlays-example", Remote, &["remote", "overlays", "custom", "example"], Configure, Computer)
        .since(UNRELEASED)
        .says("Write a small example page among your own overlay pages to start from, never over a file.")
        .ex(&["remote overlays custom example"]),
    // SoftPresenter Room boxes this computer drives: attached and let go at the computer
    // (`CLOSED`).
    row("room", Remote, &["room"], Read, Admin)
        .since(UNRELEASED)
        .says("Each room attached: connected or not, and what it last applied.")
        .ex(&["room", "room list"]),
    // Who drives a box's screens, with the code and key check it shows. `shown_args` keeps only
    // the address in the log.
    row("room.attach", Remote, &["room", "attach"], Configure, Computer)
        .logs_only(1)
        .params(&[ADDRESS, Param::Words { key: "--code", most: 1 }, Param::Words { key: "--check", most: 1 }])
        .finishes(Connection)
        .since(UNRELEASED)
        .says("Attach a SoftPresenter Room box once; it follows this computer's screens whenever both are on.")
        .ex(&["room attach 192.168.1.50:4316 --code 123456 --check 3FA2-0B1C-9D4E-77AA"]),
    row("room.release", Remote, &["room", "release"], Configure, Admin)
        .params(&[Param::Name { key: "room", of: Kind::Room }])
        .since(UNRELEASED)
        .says("Let go of a room: it keeps its picture, and its phone may run it, until this computer takes control again.")
        .ex(&["room release Hall"])
        .seen(Seen::Always),
    row("room.take", Remote, &["room", "take"], Configure, Admin)
        .params(&[Param::Name { key: "room", of: Kind::Room }])
        .since(UNRELEASED)
        .says("Take control of a room let go: it follows this computer's screens again.")
        .ex(&["room take Hall"])
        .seen(Seen::Always),
    // Attaching again takes the code and key check the box shows, so somebody at the box: no
    // assistant's (`mcp::policy`). `room release` and `room take` need nobody there.
    row("room.detach", Remote, &["room", "detach"], Configure, Admin)
        .runs(&REMOTE_ROWS)
        .undo(Irreversible)
        .params(&[Param::Name { key: "room", of: Kind::Room }])
        .since(UNRELEASED)
        .says("Let a room go; the box forgets this computer if it is connected.")
        .ex(&["room detach Hall"]).seen(Seen::Always),
    // At a Room box: its main computer, and its admin's disconnect from it (the owner, 16 Dec
    // 2026: "should be able to disconnect box from main if admin says so").
    row("room.main", Remote, &["room", "main"], Read, NotButtons)
        .password()
        .since(UNRELEASED)
        .says("At a Room box: the main computer paired with it, and whether it follows it.")
        .ex(&["room main"]),
    row("room.main-disconnect", Remote, &["room", "main", "disconnect"], Configure, NotButtons)
        .password()
        .since(UNRELEASED)
        .says("At a Room box: stop following the main computer and show the box's own screens; it stays paired.")
        .ex(&["room main disconnect"])
        .seen(Seen::Always),
    row("room.main-connect", Remote, &["room", "main", "connect"], Configure, NotButtons)
        .password()
        .since(UNRELEASED)
        .says("At a Room box: let it follow its main computer again.")
        .ex(&["room main connect"])
        .seen(Seen::Always),
    // AirPlay. Who may show a screen is decided at the computer; at a Room box, where nobody
    // sits, its admin's page may switch it on and off too (and so read it), and nobody else's.
    row("mirror", Settings, &["mirror"], Read, NotButtons)
        .only_at_a_box()
        .password()
        .says("AirPlay: on or off, the name devices see, who is showing a screen, who waits.")
        .ex(&["mirror", "mirror status"]),
    row("mirror.switch", Settings, &["mirror"], Configure, NotButtons)
        .only_at_a_box()
        .password()
        .params(&[ON_OFF])
        .finishes(Connection)
        .says("Start receiving screens, or stop.")
        .ex(&["mirror on", "mirror off"]).seen(Seen::Always),
    row("mirror.name", Settings, &["mirror", "name"], Configure, Admin)
        .runs(&SETTINGS_ROWS)
        .params(&[TITLE])
        .says("The name devices see.")
        .ex(&["mirror name Sanctuary"]).seen(Seen::Never),
    row("mirror.ask", Settings, &["mirror", "ask"], Configure, Computer)
        .runs(&SETTINGS_ROWS)
        .params(&[ON_OFF])
        .says("Ask before each device is let in, or not.")
        .ex(&["mirror ask on"]),
    row("mirror.allow", Settings, &["mirror", "allow"], Configure, Computer)
        .params(&[Param::Optional(&Param::Name { key: "device", of: Kind::Device })])
        .says("Let a device that is waiting in.")
        .ex(&["mirror allow"]),
    row("mirror.deny", Settings, &["mirror", "deny"], Configure, Computer)
        .params(&[Param::Optional(&Param::Name { key: "device", of: Kind::Device })])
        .says("Turn a device that is waiting away.")
        .ex(&["mirror deny"]),
    row("mirror.stop", Settings, &["mirror", "stop"], Live, Admin)
        .runs(&SETTINGS_ROWS)
        .says("End the screen being shown now.")
        .ex(&["mirror stop"]),
    // AI assistants: answered by `sp` itself, without the app.
    row("mcp", Settings, &["mcp"], Machine, Computer).says("The MCP server an assistant starts.").ex(&["mcp"]),
    row("mcp.status", Settings, &["mcp", "status"], Read, Computer)
        .says("The assistants' switches, and which assistant apps here have SoftPresenter.")
        .ex(&["mcp status"]),
    row("mcp.connect", Settings, &["mcp", "connect"], Machine, Computer)
        .params(&[Param::Name { key: "app", of: Kind::App }, Param::Optional(&Param::Flag { word: "--replace" })])
        .says("Add SoftPresenter to an assistant app.")
        .ex(&["mcp connect code"]),
    row("mcp.disconnect", Settings, &["mcp", "disconnect"], Machine, Computer)
        .params(&[Param::Name { key: "app", of: Kind::App }])
        .says("Take SoftPresenter out of an assistant app.")
        .ex(&["mcp disconnect code"]),
    row("agents.log", Settings, &["agents", "log"], Read, Computer)
        .since(UNRELEASED)
        .params(&[
            Param::Optional(&Param::Number { key: "--last", min: 1.0, max: 10000.0, unit: Unit::Count }),
            Param::Optional(&Param::Flag { word: "--json" }),
        ])
        .says("What AI assistants changed, and what they were refused, from the data folder's log.")
        .ex(&["agents log", "agents log --last 50"]),
    // The assistants' own controls, at the computer (`agents_cli`).
    row("agents", Settings, &["agents"], Read, Computer)
        .since(UNRELEASED)
        .says("AI assistants: the level, Hold and Live lock, the sessions now, and whose changes the history keeps.")
        .ex(&["agents", "agents status"]),
    row("agents.hold", Settings, &["agents", "hold"], Configure, Computer)
        .since(UNRELEASED)
        .params(&[ON_OFF])
        .says("Refuse AI assistants' commands that put something on the screens, move on, take it off or delete something, or not.")
        .ex(&["agents hold on", "agents hold off"]),
    row("agents.live-lock", Settings, &["agents", "live-lock"], Configure, Computer)
        .since(UNRELEASED)
        .params(&[ON_OFF])
        .says("Ask in the window before each AI assistant's change to what is on the screens, or not.")
        .ex(&["agents live-lock on", "agents live-lock off"]),
    row("agents.stop", Settings, &["agents", "stop"], Configure, Computer)
        .since(UNRELEASED)
        .says("End full control for every AI assistant, as Stop assistants does.")
        .ex(&["agents stop"]),
    row("agents.undo", Settings, &["agents", "undo"], Edit, Computer)
        .since(UNRELEASED)
        .params(&[Param::Words { key: "session", most: 1 }])
        .undo(Irreversible)
        .says(
            "Take back one assistant session's changes, newest first, as far as nobody changed the same things since.",
        )
        .ex(&["agents undo 0a1b2c3d4e5f6071", "agents undo 0a1b"]),
];

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::mcp::policy::Kind as McpKind;
    use crate::remote::policy::Role;

    /// Stands in for a secret `sp` reads from its standard input and sends after the words.
    const SECRET: &str = "secret-kept-out-7f3a";

    /// An example's words as the app receives them: split at spaces, a quoted name kept whole
    /// (in single quotes, as a shell keeps them, with the double quotes of JSON inside), and a
    /// secret (which `sp` reads from its standard input) sent after them.
    fn received(spec: &Spec, example: &str) -> Vec<String> {
        let mut words = Vec::new();
        let mut word = String::new();
        let (mut quoted, mut single, mut started) = (false, false, false);
        for c in example.chars() {
            match c {
                '\'' if !quoted => {
                    single = !single;
                    started = true;
                }
                c if single => word.push(c),
                '"' => {
                    quoted = !quoted;
                    started = true;
                }
                ' ' if !quoted => {
                    if started {
                        words.push(std::mem::take(&mut word));
                    }
                    started = false;
                }
                c => {
                    word.push(c);
                    started = true;
                }
            }
        }
        if started {
            words.push(word);
        }
        if takes_a_secret(spec) {
            words.push(SECRET.to_owned());
        }
        words
    }

    fn takes_a_secret(spec: &Spec) -> bool {
        spec.params.iter().any(|param| matches!(param, Param::Secret { .. }))
    }

    fn takes_a_file(spec: &Spec) -> bool {
        let file = |param: &Param| matches!(param, Param::File { .. });
        spec.params.iter().any(|param| file(param) || matches!(param, Param::Optional(inner) if file(inner)))
    }

    /// The words of a help entry, lower case, without the brackets and marks around them.
    fn help_words(entry: &str) -> Vec<String> {
        entry
            .split(|c: char| c.is_whitespace() || c == '|')
            .map(|word| word.trim_matches(|c: char| "[](),.…:;`\"'".contains(c)).to_lowercase())
            .filter(|word| !word.is_empty())
            .collect()
    }

    /// Whether `words` come in `entry`, in that order (others may come between).
    fn in_order(words: &[&str], entry: &[String]) -> bool {
        let mut entry = entry.iter();
        words.iter().all(|word| entry.any(|seen| seen == &word.to_lowercase()))
    }

    fn row_of(id: &str) -> Option<&'static Spec> {
        CATALOG.iter().find(|spec| spec.id == id)
    }

    /// What an assistant's kind says a command does, in the table's words.
    fn kind_is(kind: McpKind, access: Access) -> bool {
        matches!(
            (kind, access),
            (McpKind::Reads, Access::Read)
                | (McpKind::Prepares, Access::Prepare)
                | (McpKind::Removes, Access::Remove)
                | (McpKind::Live, Access::Live)
                | (McpKind::SetsUp, Access::Setup)
        )
    }

    /// Every place a hand-kept list disagrees with the table, by row and check, with what was
    /// seen.
    fn disagreements() -> BTreeMap<(&'static str, &'static str), Vec<String>> {
        let mut found: BTreeMap<(&'static str, &'static str), Vec<String>> = BTreeMap::new();
        let mut say = |id: &'static str, check: &'static str, seen: String| {
            found.entry((id, check)).or_default().push(seen);
        };
        // `help`: the row's words are in each help line that stands for it.
        for line in crate::commands::render::SECTIONS.iter().flat_map(|section| section.lines) {
            let words = help_words(&format!("{} {}", line.usage, line.about.join(" ")));
            for id in line.rows {
                let Some(spec) = row_of(id) else { continue };
                if !in_order(spec.words, &words) {
                    say(spec.id, "help", format!("{:?} not in “{}”", spec.words.join(" "), line.usage));
                }
            }
        }
        for spec in CATALOG {
            for example in spec.examples {
                let args = received(spec, example);
                let reads = crate::control::only_reads(&args);
                if reads != (spec.access == Access::Read && !spec.logged) {
                    say(spec.id, "only_reads", format!("{example}: only_reads {reads}"));
                }
                let redraws = crate::control::redraws_after(&args);
                if redraws != spec.touches.contains(&Part::Redraw) {
                    say(spec.id, "redraws_after", format!("{example}: redraws_after {redraws}"));
                }
                let control = crate::remote::policy::refusal(Role::Control, &args);
                if control.is_none() != matches!(spec.reach, Everyone | NotButtons) {
                    say(spec.id, "remote_control", format!("{example}: {}", control.as_deref().unwrap_or("let by")));
                }
                let buttons = crate::remote::policy::refusal(Role::Buttons, &args);
                let by_number = !spec.opens.by_number
                    || args.get(spec.words.len()).is_none_or(|n| n.bytes().all(|b| b.is_ascii_digit()));
                if buttons.is_none() != (spec.reach == Everyone && by_number) {
                    say(spec.id, "remote_buttons", format!("{example}: {}", buttons.as_deref().unwrap_or("let by")));
                }
                if let Ok(kind) = crate::mcp::policy::kind_of(&args) {
                    if spec.reach == Computer {
                        say(spec.id, "mcp", format!("{example}: open to assistants as {kind:?}"));
                    }
                    if !kind_is(kind, spec.access) {
                        say(spec.id, "mcp", format!("{example}: an assistant's {kind:?}"));
                    }
                }
                if takes_a_secret(spec) && crate::control::shown_args(&args).iter().any(|word| word.contains(SECRET)) {
                    say(spec.id, "shown_args", format!("{example}: the secret is in the log"));
                }
            }
        }
        found
    }

    #[test]
    fn what_is_made_from_the_table_says_what_the_rows_say() {
        let found = disagreements();
        let mut said = String::new();
        for ((id, check), seen) in &found {
            said.push_str(&format!("    {id} {check}: {}\n", seen.join("; ")));
        }
        assert!(said.is_empty(), "{} rows; what is made from them differs here:\n{said}", CATALOG.len());
    }

    /// A program that asks often costs the window nothing: what only reads never has it drawn again,
    /// but the search for songs, whose card shows how it goes.
    #[test]
    fn what_only_reads_never_draws_the_window_again() {
        let reads = CATALOG.iter().filter(|spec| spec.access == Access::Read);
        let draws: Vec<&str> = reads.filter(|spec| spec.touches.contains(&Part::Redraw)).map(|spec| spec.id).collect();
        assert_eq!(draws, ["songs.find"]);
    }

    #[test]
    fn ids_are_dotted_words_once_each() {
        let mut seen = BTreeSet::new();
        for spec in CATALOG {
            let id = spec.id;
            assert!(seen.insert(id), "{id} twice");
            assert!(
                !id.is_empty()
                    && id.split('.').all(|part| !part.is_empty())
                    && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-'),
                "{id}: lower-case words, dotted"
            );
            assert_eq!(spec.summary.key, id, "{id}'s summary key");
            assert!(!spec.summary.en.is_empty(), "{id} has no summary");
            assert!(!spec.words.is_empty(), "{id} has no words");
            assert!(spec.since == SINCE || spec.since == UNRELEASED, "{id}: since {}", spec.since);
        }
    }

    #[test]
    fn every_example_starts_with_its_rows_words() {
        for spec in CATALOG {
            assert!(!spec.examples.is_empty(), "{} has no example", spec.id);
            for example in spec.examples {
                let args = received(spec, example);
                let starts = spec.words.iter().zip(&args).all(|(word, arg)| arg.eq_ignore_ascii_case(word));
                assert!(starts && args.len() >= spec.words.len(), "{}: “{example}”", spec.id);
            }
        }
    }

    /// A room phone gets none of the sound desk, the Stream Decks or the live values, though
    /// Control may send some of each: the room's code is on its screen for anyone to scan
    /// (`Opens::room`). `reach` has no word for a room phone yet, so this says it for the rows,
    /// for when the policies are made from the table.
    #[test]
    fn room_phones_get_no_desk_deck_or_value() {
        let narrow = CATALOG.iter().filter(|spec| matches!(spec.words[0], "mixer" | "deck" | "value"));
        let mut checked = 0;
        for spec in narrow {
            for example in spec.examples {
                let args = received(spec, example);
                let refused = crate::remote::policy::refusal(Role::Room, &args);
                assert!(refused.is_some(), "{}: “{example}” is open to a room phone", spec.id);
                checked += 1;
            }
        }
        assert!(checked > 40, "{checked} examples");
    }

    /// The window's own show moves made commands (the words hidden and shown again, a slide lined
    /// up, every video's level, any video on the Announcements layer) go to a device paired to run
    /// the show, and to a room phone at a Room box alone (the owner, 24 Dec 2026). Enter
    /// (`show-picked`) is not a room phone's: its page puts a slide on by naming it.
    #[test]
    fn room_phones_get_the_windows_show_moves_at_a_room_box_alone() {
        use crate::commands::policy::refused_by_room_box;
        use crate::remote::policy::{Via, refusal};
        let moves = ["words.hide", "words.show", "pick", "pick.slide", "pick.step", "video.level", "video.level-set"];
        let mut checked = 0;
        for spec in CATALOG {
            for example in spec.examples {
                if !moves.contains(&spec.id) && !(spec.words[0] == "video" && example.contains("--layer")) {
                    continue;
                }
                let args = received(spec, example);
                assert_eq!(refusal(Role::Room, &args), None, "{}: “{example}”", spec.id);
                let at = |room_box| refused_by_room_box(Role::Room, Via::Paired, room_box, &args);
                assert_eq!(at(true), None, "{}: “{example}” at a Room box", spec.id);
                assert!(at(false).is_some(), "{}: “{example}” at an ordinary computer", spec.id);
                if spec.reach == Everyone {
                    assert_eq!(refusal(Role::Buttons, &args), None, "{}: “{example}”", spec.id);
                }
                checked += 1;
            }
        }
        assert!(checked >= 15, "{checked} examples");
        assert!(refusal(Role::Room, &["show-picked".to_owned()]).is_some());
    }

    /// The objects of slides, props, templates and stage layouts are read on a room phone, a
    /// Buttons page and a Read page. They are changed on a Control page and a room phone (a room
    /// phone runs the whole presentation and edits what is shown: the owner, 20 Dec 2026), never
    /// on a Buttons, Read or main desk's link; a web page box only at the computer; and deleting
    /// one, or linking one to a live value, is not a room phone's.
    #[test]
    fn room_phones_edit_objects_and_buttons_only_read_them() {
        use crate::remote::policy::refusal;
        // And the editors' keys over their lists made commands with them: a theme's templates,
        // the stage layouts, the props.
        let lists = |id: &str| {
            ["theme.template-", "stage.layout-", "prop.rename", "prop.duplicate", "prop.move", "prop.set", "prop.link"]
                .iter()
                .any(|start| id.starts_with(start))
        };
        let mut checked = 0;
        for spec in CATALOG.iter().filter(|spec| spec.words[0] == "object" || lists(spec.id)) {
            for example in spec.examples {
                let args = received(spec, example);
                assert!(refusal(Role::Main, &args).is_some(), "{}: “{example}”", spec.id);
                if spec.access == Read {
                    assert_eq!(refusal(Role::Room, &args), None, "{}: “{example}”", spec.id);
                    assert_eq!(refusal(Role::Buttons, &args), None, "{}: “{example}”", spec.id);
                    assert_eq!(refusal(Role::Read, &args), None, "{}: “{example}”", spec.id);
                } else {
                    assert!(refusal(Role::Buttons, &args).is_some(), "{}: “{example}” is open to Buttons", spec.id);
                    assert!(refusal(Role::Read, &args).is_some(), "{}: “{example}” is open to Read", spec.id);
                    let control = refusal(Role::Control, &args);
                    assert_eq!(control.is_some(), spec.reach == Computer, "{}: “{example}”", spec.id);
                    let kept_back = spec.reach == Computer || spec.access == Remove || spec.area == Values;
                    let room = refusal(Role::Room, &args);
                    assert_eq!(room.is_some(), kept_back, "{}: “{example}” for a room phone: {room:?}", spec.id);
                }
                checked += 1;
            }
        }
        assert!(checked >= 40, "{checked} examples");
    }

    #[test]
    fn the_rows_keep_the_plans_rules() {
        for spec in CATALOG {
            // A device paired to run the show keeps nothing.
            if spec.reach == Everyone {
                assert!(matches!(spec.access, Read | Live), "{} is open to Buttons but keeps something", spec.id);
            }
            // Files, secrets and the computer itself are the computer's alone.
            if takes_a_file(spec) || takes_a_secret(spec) || spec.access == Machine || spec.access == Secret {
                assert_eq!(spec.reach, Computer, "{}", spec.id);
            }
            if spec.access == Read {
                assert_eq!(spec.undo, Undo::Nothing, "{} only reads", spec.id);
            }
        }
    }
}
