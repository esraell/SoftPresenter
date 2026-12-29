//! Which commands an AI assistant may send through `sp mcp`, and what each needs. The server
//! sends the same commands `sp` does, through the same handler (`control.rs`), but `sp` is the
//! computer's own user, and the assistant is a program that reads song words, playlist names and
//! anything else it is given, any of which may be written to steer it. So the app decides, here,
//! not the server or the assistant:
//!
//! - nothing at all unless Settings › AI assistants lets assistants in (Prepare);
//! - reading, and making songs and playlists, once it does;
//! - taking something out only after the person said yes to the server's question;
//! - changing the screens only with the second switch on too, and after a yes.
//!
//! Default deny, by exact shape: only the commands, with the number of words and the flags the
//! server sends, are open; any other (a command added to `sp` later among them) is refused until
//! it is given a shape in `commands::policy`. Each shape is read as its handler goes on to read it, so a
//! name or a reference (one word, whatever it holds) can never become a flag, a sub-command or a
//! file: a word in a place for names that starts with `--` is refused, and the files a handler
//! would look for are closed while the command runs (`App::outside_call`).

use crate::control::McpCall;

/// What a command does, and so what it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Reads, and changes nothing the operator sees.
    Reads,
    /// Makes or adds to songs and playlists, or downloads a Bible offered.
    Prepares,
    /// Takes something out (an item of a playlist; `sp undo` puts it back).
    Removes,
    /// Changes what the audience screens show.
    Live,
    /// Renames a screen, sets its NDI or DeckLink signal, or switches it off.
    SetsUp,
}

/// The switches of Settings › AI assistants (Off, Prepare, Prepare and run the screens).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Switches {
    /// Let AI assistants use SoftPresenter: read, and make songs and playlists.
    #[serde(default)]
    pub allowed: bool,
    /// Let them change what's on the screens (each time after a yes).
    #[serde(default)]
    pub screens: bool,
}

/// The refusal for everything while assistants are switched off.
pub const SWITCHED_OFF: &str = "AI assistants are switched off in SoftPresenter. To let them in, open SoftPresenter's Settings › AI assistants and choose \u{201c}Prepare\u{201d}.";

/// The refusal for a change to the screens while the second switch is off.
pub const SCREENS_OFF: &str = "SoftPresenter doesn't let AI assistants change the screens. To allow it, choose \u{201c}Prepare and run the screens\u{201d} in SoftPresenter's Settings › AI assistants (the assistant still asks you each time).";

/// The refusal for a change to the screens or a removal the person hasn't said yes to.
pub const NO_YES: &str =
    "This needs a yes from the person at the computer first, and it wasn't asked; nothing was done.";

/// How the refusal of a command only Full control opens starts, at the levels below it.
pub const NEEDS_FULL: &str = "This needs Full control, which isn't the level chosen now";

/// Its words: the level chosen now (it may have been Full control a moment ago), and what the
/// person can do.
fn needs_full(switches: Switches) -> String {
    let level = if switches.screens { "Prepare and run the screens" } else { "Prepare" };
    format!(
        "{NEEDS_FULL} (that is \u{201c}{level}\u{201d}); nothing was done. If it worked before, the person has taken Full control back since. Only they can choose it, in SoftPresenter's Settings › AI assistants; else it is done at the computer."
    )
}

/// What the refusal of a Bible that isn't offered says, after the name the assistant gave.
const NOT_OFFERED: &str = "isn't one of the Bibles SoftPresenter offers to download";

/// Why the app refuses a command from an assistant, or what it is: `decide` with the switches
/// and what the server said about the request.
pub fn decide(switches: Switches, args: &[String], call: &McpCall) -> Result<Kind, String> {
    if !switches.allowed {
        return Err(SWITCHED_OFF.to_owned());
    }
    // A shape closed at these levels that Full control opens is refused as that. (`decide_full`
    // never comes back here: it reads the shapes by `kind_of`.)
    let kind = kind_of(args).map_err(|why| if decide_full(args).is_ok() { needs_full(switches) } else { why })?;
    match kind {
        Kind::Live | Kind::SetsUp if !switches.screens => Err(SCREENS_OFF.to_owned()),
        Kind::Live | Kind::SetsUp | Kind::Removes if !call.asked => Err(NO_YES.to_owned()),
        _ => Ok(kind),
    }
}

/// The refusal of a command that can't be undone and that SoftPresenter's window has no question
/// for, while Full control is the choice (one it has a question for waits on the person's yes
/// there: `confirm`).
pub const NOT_UNDOABLE: &str = "This can't be undone, and SoftPresenter's window has no question for it, so it is done at the computer, never by an AI assistant, even with full control.";

/// The refusal of a command whose outcome comes later than its reply, while Full control is the
/// choice (the tools' own such commands, a Bible download among them, stay open, and so do those
/// whose reply the app holds until the outcome is known: [`reply_waits`]).
pub const FINISHES_LATER: &str =
    "AI assistants can't send this command yet: its outcome comes after its reply. It is done at the computer.";

/// The refusal of a command only the computer's own user may send.
pub const AT_THE_COMPUTER: &str = "That is done at the computer, never by an AI assistant, even with full control.";

/// What a command is while Full control is the choice in Settings › AI assistants (chosen in the
/// window only, `pane`), or why it is refused even then. No yes is asked for. Refused, in this
/// order:
///
/// - what no agent may ever send (`grant::never_for_agents`, which holds every row the catalog
///   keeps at the computer alone: `screen set … output=ndi:` among them);
/// - then, unless it is one of the shapes the tools send (`kind_of`, open as at the levels below):
///   - the menu bar and a web page on a slide;
///   - words that are no row of the catalog, read as for every principal
///     (`commands::resolve`);
///   - a row kept at the computer (`Reach::Computer`), one that takes a file or a secret, or one
///     a page with Control may send but the catalog's decision refuses it (`commands::policy`:
///     a files output, by its id);
///   - one that can't be undone (or is confirmed with `--yes`) unless the window has a question
///     for it, whose yes is then asked there, last, and `--yes` is not taken from the assistant
///     (`confirm`); or one whose outcome comes after its reply (`Finishes`), unless the
///     app holds the reply until it is known ([`reply_waits`]).
///
/// Files stay closed while the command runs, as at every level (`App::outside_call`).
pub fn decide_full(args: &[String]) -> Result<Kind, (crate::commands::codes::Code, String)> {
    use crate::commands::catalog::{Access, Param, Reach};
    use crate::commands::codes::Code;
    use crate::commands::policy::{Principal, allowed, row_open};
    use crate::remote::policy::{Role, Via};
    if let Some(never) = super::grant::never_for_agents(args) {
        return Err((never.code, never.text));
    }
    let word = |at: usize| args.get(at).map(|w| w.trim().to_lowercase()).unwrap_or_default();
    // Redo takes again what was undone last, whoever undid it: the person's. An assistant's own
    // `undo` takes back only its session's change and empties Redo (`App::assistant_undo`).
    if word(0) == "redo" {
        return Err((Code::RefusedHere, REDO_IS_THE_PERSONS.to_owned()));
    }
    // What can't be undone is open only to wait on the window's question for it, whatever shape
    // it comes in, a tool's own among them: asked before those go through.
    if !undoable_or_asked(args) {
        return Err((Code::RefusedHere, NOT_UNDOABLE.to_owned()));
    }
    if let Ok(kind) = kind_of(args) {
        return Ok(kind);
    }
    // The menu bar's items open the computer's own windows, and a web page on a slide runs its
    // scripts on the screens: shut until the owner decides.
    if word(0) == "menu" || (word(0) == "slide" && word(1) == "web") {
        return Err((Code::RefusedHere, AT_THE_COMPUTER.to_owned()));
    }
    // The one row these words are, as every page and assistant is judged by: none, refused.
    let Some(parsed) = crate::commands::resolve::resolve(args) else {
        return Err((Code::RefusedAssistant, refusal(args)));
    };
    let row = parsed.spec;
    // A row that takes a file or a secret is kept at the computer, whatever its reach says.
    let kept = |param: &Param| matches!(param, Param::File { .. } | Param::Secret { .. });
    let takes_kept =
        row.params.iter().any(|param| kept(param) || matches!(param, Param::Optional(inner) if kept(inner)));
    // Of the rows a page with Control may send, what the catalog refuses even that page stays
    // shut: Full control is never wider than it there (the rows for an admin go further).
    let control = Principal::Page { role: Role::Control, via: Via::Password };
    let refused_to_control = row_open(Role::Control, row) && allowed(control, row, &parsed).is_err();
    if row.reach == Reach::Computer || takes_kept || refused_to_control {
        return Err((Code::RefusedHere, AT_THE_COMPUTER.to_owned()));
    }
    // `--yes` is how a command that can't be undone is confirmed at the computer: an agent types it
    // as easily, so it is never taken from one. A command the window has a question for goes on,
    // to wait on the person's yes there (`App::window_yes`, after every other check); any other
    // stays at the computer.
    if !undoable_or_asked(args) {
        return Err((Code::RefusedHere, NOT_UNDOABLE.to_owned()));
    }
    if !reply_waits(row.finishes) {
        return Err((Code::RefusedHere, FINISHES_LATER.to_owned()));
    }
    Ok(match row.access {
        Access::Read if crate::control::only_reads(args) => Kind::Reads,
        Access::Live => Kind::Live,
        _ => Kind::Prepares,
    })
}

/// Whether the reply says what came of the command: at once, or held by the app until it is known.
/// A track is heard, refused with why, or still waits for the sound output
/// (`App::send_audio_reply`); a camera gives a picture, can't be used, was taken off or has given
/// none yet (`App::hold_capture_reply`). The outcome of any other comes after its reply.
fn reply_waits(finishes: crate::commands::catalog::Finishes) -> bool {
    use crate::commands::catalog::Finishes;
    matches!(finishes, Finishes::Now | Finishes::Track | Finishes::Camera)
}

/// Whether a command may go on under Full control as far as undo goes: it can be undone, or the
/// window has a question for it, whose yes is then asked there (`confirm`). `--yes` is how a
/// command that can't be undone is confirmed at the computer; an agent types it as easily, so
/// it counts as a command that can't be undone, never as a yes.
fn undoable_or_asked(args: &[String]) -> bool {
    use crate::commands::catalog::Undo;
    let yes = args.iter().any(|word| word.trim().eq_ignore_ascii_case("--yes"));
    let irreversible =
        crate::commands::resolve::resolve(args).is_some_and(|parsed| parsed.spec.undo == Undo::Irreversible);
    !(yes || irreversible) || crate::remote::asks::asks_in_window(args)
}

/// Why an assistant's `redo` is refused under Full control.
pub const REDO_IS_THE_PERSONS: &str = "Redo is the person's at the computer: an assistant's undo takes back only its own session's change, and empties Redo. To have it back, make the change again.";

/// Whether the first word of a request is `word` (as the app reads it: any case, trimmed).
pub fn first_word_is(args: &[String], word: &str) -> bool {
    args.first().is_some_and(|first| first.trim().eq_ignore_ascii_case(word))
}

/// Whether a request can change what people see now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counts {
    No,
    /// While the thing it names is up (`App::changes_whats_up` finds out).
    WhileUp,
    Yes,
}

/// What an assistant's request changes of what people see, as things are (`App::changes_whats_up`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changes {
    Nothing,
    /// What is up now.
    Up,
    /// What comes up by itself after it, nobody pressing a key (`by_itself`).
    ComesUp,
}

impl Changes {
    fn of(up: bool, comes_up: impl FnOnce() -> bool) -> Changes {
        if up {
            Changes::Up
        } else if comes_up() {
            Changes::ComesUp
        } else {
            Changes::Nothing
        }
    }
}

/// Hold's refusal of a change to what comes up by itself.
pub const HELD_COMES_UP: &str = "AI assistants are on hold, and this would change what comes up by itself: a slide loop, a video set to go on at its end or the audio player is using it now. Once that has stopped, or the operator releases Hold, it can be changed.";

/// Whether Hold, Live lock and the rate are asked of an assistant's request, as far as its words
/// say: what may change what people see now. What puts something up, moves on or takes it off
/// (`Live`), a deletion (a message or a prop deleted while it shows leaves the screens with it),
/// a screen's setup (one switched off goes dark), and an edit or a setting whose row says it can
/// (`Spec::seen`), or says nothing.
pub fn counts(kind: Kind, args: &[String]) -> Counts {
    use crate::commands::catalog::{Access, Seen};
    if matches!(kind, Kind::Live | Kind::Removes | Kind::SetsUp) {
        return Counts::Yes;
    }
    let (args, _) = crate::control::playlist_order_words(args);
    let Some(parsed) = crate::commands::resolve::resolve(args) else {
        return if kind == Kind::Reads { Counts::No } else { Counts::Yes };
    };
    match (parsed.spec.access, parsed.spec.seen) {
        (Access::Read, _) | (_, Some(Seen::Never)) => Counts::No,
        (Access::Live | Access::Remove | Access::Setup, _) | (_, None | Some(Seen::Always)) => Counts::Yes,
        (_, Some(Seen::WhenUp(_) | Seen::Target)) => Counts::WhileUp,
        (_, Some(Seen::Unless(settings))) => {
            let unseen = |word: &String| {
                let word = word.trim().to_lowercase();
                let key = word.split_once('=').map_or(word.as_str(), |(key, _)| key);
                settings.iter().any(|one| *one == word || *one == key)
            };
            if !parsed.rest().is_empty() && parsed.rest().iter().all(unseen) { Counts::No } else { Counts::Yes }
        }
    }
}

impl crate::App {
    /// What an assistant's request changes of what people see ([`counts`]), as things are: what
    /// Hold refuses, Live lock asks about and the rate counts, unless it is nothing. A name that
    /// finds nothing, or words that don't read, count as one that is up.
    pub(super) fn changes_whats_up(&self, kind: Kind, args: &[String]) -> Changes {
        match counts(kind, args) {
            Counts::No => Changes::Nothing,
            Counts::Yes => Changes::Up,
            Counts::WhileUp => {
                let up = self.names_whats_up(args);
                // A name that found nothing noted its refusal: not this command's to say.
                crate::control::forget_noted();
                up.unwrap_or(Changes::Up)
            }
        }
    }

    /// Whether what the words of a `WhenUp` or `Target` row name is up, or comes up by itself;
    /// `None` when they don't say.
    fn names_whats_up(&self, args: &[String]) -> Option<Changes> {
        use crate::commands::catalog::{Kind as Of, Param, Seen};
        use crate::commands::objects::Target;
        let (args, _) = crate::control::playlist_order_words(args);
        let parsed = crate::commands::resolve::resolve(args)?;
        let of = match parsed.spec.seen? {
            Seen::Target => {
                return match Target::parse(parsed.rest())?.0 {
                    Target::Slide { song, .. } => self.is_up(Of::Song, &song),
                    Target::Prop { prop } => self.is_up(Of::Prop, &prop),
                    Target::Template { .. } | Target::StageLayout { .. } => None,
                };
            }
            Seen::WhenUp(of) => of,
            Seen::Never | Seen::Always | Seen::Unless(_) => return None,
        };
        let named = crate::commands::structured::params_of(parsed.spec, &parsed.words).ok()?;
        let key = parsed.spec.params.iter().find_map(|param| match *crate::control::dry::bare(param) {
            Param::Name { key, of: kind } if kind == of => Some(key),
            _ => None,
        })?;
        let typed = named.get(key).and_then(|typed| typed.as_str());
        if of == Of::Playlist {
            return self.changes_the_playlist_it_goes_on_in(typed, key.starts_with("--"));
        }
        self.is_up(of, typed?)
    }

    /// Whether a change to a playlist changes what comes up by itself: the one in front, while a
    /// slide or a video goes on in it. None `typed` is the one in front, unless the command then
    /// puts nothing in any (`none_is_none`: a new song's `--playlist`).
    fn changes_the_playlist_it_goes_on_in(&self, typed: Option<&str>, none_is_none: bool) -> Option<Changes> {
        if !self.comes_by_itself().playlist || (typed.is_none() && none_is_none) {
            return Some(Changes::Nothing);
        }
        let front = self.running.as_ref()?.home_state.services.front_at();
        let named = self.playlist_at_for_cli(typed).ok()?;
        Some(if named == front { Changes::ComesUp } else { Changes::Nothing })
    }

    /// Whether the thing typed by its name, number or id is up now, on the slides or on a layer of
    /// its own, or comes up by itself; `None` when nothing is found, or for a kind whose things
    /// aren't told apart here.
    fn is_up(&self, of: crate::commands::catalog::Kind, typed: &str) -> Option<Changes> {
        use crate::announcements::Announce;
        use crate::commands::catalog::Kind as Of;
        let state = &self.running.as_ref()?.home_state;
        let announced = self.announcing.as_ref().map(|on| on.what);
        let find = |things: Vec<(String, sp_model::Uuid)>| {
            let (names, ids): (Vec<String>, Vec<sp_model::Uuid>) = things.into_iter().unzip();
            crate::commands::ids::find("thing", &names, &ids, typed).ok().map(|at| ids[at])
        };
        match of {
            Of::Song => {
                let at = self.find_song_as_is(typed).ok()?;
                let live = self.show.live().is_some_and(|live| live.presentation == at);
                let up = live || announced == Some(Announce::Song(at));
                Some(Changes::of(up, || self.comes_by_itself().songs.contains(&at)))
            }
            Of::Prop => {
                let id = find(state.props.iter().map(|prop| (prop.name.clone(), prop.id)).collect())?;
                let up = state.props_live.iter().any(|(prop, _)| prop.id == id);
                Some(Changes::of(up, || self.comes_by_itself().props.contains(&id)))
            }
            Of::Message => {
                let id = find(state.messages.iter().map(|message| (message.name.clone(), message.id)).collect())?;
                let up = state.message_live.as_ref().is_some_and(|(message, _)| message.id == id);
                Some(Changes::of(up, || self.comes_by_itself().messages.contains(&id)))
            }
            Of::MediaPlaylist => {
                let id = find(state.media_playlists.iter().map(|list| (list.name.clone(), list.id)).collect())?;
                let plays = self.media_cycle.as_ref().is_some_and(|cycle| cycle.playlist == id);
                let up = plays || announced == Some(Announce::MediaPlaylist(id));
                Some(Changes::of(up, || self.comes_by_itself().media_playlists.contains(&id)))
            }
            Of::Macro => {
                let id = find(state.macros.iter().map(|made| (made.name.clone(), made.id)).collect())?;
                Some(Changes::of(false, || self.comes_by_itself().macros.contains(&id)))
            }
            // Which template or version words are drawn with goes by what every theme has: any
            // words that are up, or come up, may be drawn in another.
            Of::Theme => {
                let up = self.show.live().is_some() || matches!(announced, Some(Announce::Song(_)));
                Some(Changes::of(up, || self.comes_by_itself().words))
            }
            // Not seen but heard: which track comes after the one playing.
            Of::Track => {
                let playing = self.player.playing().track.and_then(|track| state.audio.place_of(track));
                let shown = state.audio.shown().id;
                Some(Changes::of(false, || playing.is_some_and(|(list, _)| list.id == shown)))
            }
            _ => None,
        }
    }
}

/// What a request from an assistant is, at the level chosen now: by [`decide_full`] while Full
/// control is the choice (`full`, which only the window's own question sets and Revoke and Stop
/// assistants end), else by [`decide`] and the two switches. Asked before every request, so the
/// first request after Full control ends is judged by the switches again. A refusal comes with
/// its code, its words for the assistant, and a short word for the log.
pub fn decide_at(
    switches: Switches,
    full: bool,
    args: &[String],
    call: &McpCall,
) -> Result<Kind, (crate::commands::codes::Code, String, &'static str)> {
    if full {
        decide_full(args).map_err(|(code, why)| {
            let word = full_refusal_word(&why);
            (code, why, word)
        })
    } else {
        decide(switches, args, call).map_err(|why| {
            let (code, word) = (refusal_code(&why), refusal_word(&why));
            (code, why, word)
        })
    }
}

/// A short word for the log: why a request was refused while Full control is the choice.
pub fn full_refusal_word(why: &str) -> &'static str {
    match why {
        NOT_UNDOABLE => "can't be undone",
        FINISHES_LATER => "finishes later",
        AT_THE_COMPUTER => "the computer's alone",
        _ => "not open to assistants",
    }
}

/// The code of a refusal `decide` gave: a Bible that isn't offered is `not_found`; anything else
/// is `refused_assistant` (switched off, no yes, or a shape not open to assistants).
pub fn refusal_code(why: &str) -> crate::commands::codes::Code {
    use crate::commands::codes::Code;
    if why.contains(NOT_OFFERED) { Code::NotFound } else { Code::RefusedAssistant }
}

/// A short word for the log: why a request was refused (never its words).
pub fn refusal_word(why: &str) -> &'static str {
    match why {
        SWITCHED_OFF => "assistants switched off",
        SCREENS_OFF => "screens switch off",
        NO_YES => "no yes",
        _ if why.starts_with(NEEDS_FULL) => "needs full control",
        _ if why.contains(NOT_OFFERED) => "Bible not offered",
        _ => "not open to assistants",
    }
}

/// The layers `clear` takes.
pub const LAYERS: &[&str] = &["all", "slide", "media", "props", "messages", "audio", "announcements"];

/// What a command is, by its exact shape; a refusal, in words for the assistant, for any shape
/// not open to assistants.
pub fn kind_of(args: &[String]) -> Result<Kind, String> {
    use crate::commands::policy::{Principal, assistant_kind, decide};
    match decide(Principal::Assistant, args) {
        Ok(Some(parsed)) => assistant_kind(parsed.spec.access).ok_or_else(|| refusal(args)),
        // A screen's settings an assistant may not propose are said as the settings' own.
        _ if args.len() > 1 && args[0] == "screen" && args[1] == "set" => {
            screen_setup(args)?;
            Err(refusal(args))
        }
        _ => Err(refusal(args)),
    }
}

/// The only settings an assistant can propose. The app also checks the current output.
pub(crate) enum ScreenSetting<'a> {
    Name(&'a str),
    NdiName(&'a str),
    Off,
    Rate(crate::screens::NdiRate),
    Mode(&'a str),
}

/// The question must show the exact value the app would keep.
pub(crate) fn check_screen_value(value: &str) -> Result<(), String> {
    if super::quoted_name(value, usize::MAX) == format!("“{value}”") {
        Ok(())
    } else {
        Err("Use single spaces between words, with no spaces at either end. Use straight apostrophes in place of other quotation marks."
            .to_owned())
    }
}

pub(crate) fn screen_setup(args: &[String]) -> Result<(&str, Vec<ScreenSetting<'_>>), String> {
    let [command, sub, screen, settings @ ..] = args else {
        return Err("Give one screen and at least one setting.".to_owned());
    };
    let valid = |value: &str| {
        !value.is_empty()
            && !value.starts_with("--")
            && value.chars().count() <= 200
            && !value.chars().any(|c| c.is_control() || super::tools::formats_text(c))
    };
    if command != "screen" || sub != "set" || screen.contains('=') || !valid(screen.trim()) || settings.is_empty() {
        return Err("Give one screen and at least one setting.".to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    let settings = settings
        .iter()
        .map(|setting| {
            let (key, value) = setting.split_once('=').ok_or("Each screen setting needs a key and a value.")?;
            if !seen.insert(key) {
                return Err(format!("Give {key} only once in a screen change."));
            }
            let text = if key == "output" { value.strip_prefix("ndi:").unwrap_or(value) } else { value };
            if !valid(text) {
                return Err("Give a value on one line, up to 200 characters, without starting with --.".to_owned());
            }
            check_screen_value(text)?;
            match key {
                "name" => Ok(ScreenSetting::Name(value)),
                "output" if value == "off" => Ok(ScreenSetting::Off),
                "output" if value.starts_with("ndi:") => Ok(ScreenSetting::NdiName(text)),
                "output" => Err("An assistant can only switch an output off.".to_owned()),
                "rate" => crate::screens::NdiRate::parse(value)
                    .map(ScreenSetting::Rate)
                    .ok_or_else(|| "NDI rate is 29.97, 30, 59.94, 60, 25 or 50.".to_owned()),
                "mode" => Ok(ScreenSetting::Mode(value)),
                _ => Err("An assistant can only set a screen's name, NDI rate or DeckLink mode, or switch it off."
                    .to_owned()),
            }
        })
        .collect::<Result<_, _>>()?;
    Ok((screen, settings))
}

/// Why a command an assistant may not send is refused, in words for it.
fn refusal(args: &[String]) -> String {
    let first = args.first().map(|w| w.to_lowercase()).unwrap_or_default();
    let second = args.get(1).map(|w| w.to_lowercase()).unwrap_or_default();
    let at_computer = |what: &str| format!("{what} at the computer, never by an AI assistant.");
    match (first.as_str(), second.as_str()) {
        ("", _) => "Which command?".to_owned(),
        ("menu", _) => at_computer("Quitting SoftPresenter and choosing from the menu bar are done"),
        ("settings" | "screen" | "theme" | "version" | "audience" | "stage" | "identify" | "test", _) => {
            at_computer("Settings, the screens' setup and themes are changed")
        }
        ("remote", _) => at_computer("Remote Control and its password are set"),
        ("room", _) => at_computer("Rooms are attached to this computer and detached"),
        ("update", _) => at_computer("Checking for a newer version of SoftPresenter is done"),
        ("voxlive" | "canva" | "timelychurch" | "catalog", _) => {
            at_computer("Connections to other services, and their keys and sign-ins, are made")
        }
        ("mixer" | "atem", _) => at_computer(
            "The sound desk and the video switcher are connected, set up, and sent anything but a channel's mute",
        ),
        ("deck", _) => at_computer("A Stream Deck's keys and brightness are set, and its decks switched on and off,"),
        ("songbooks" | "songbook", _) => at_computer("Free songbooks are looked at, installed and removed"),
        ("song" | "library" | "playlist" | "bible" | "media" | "media-playlist", "delete" | "remove")
            if !(first == "playlist" && second == "remove") =>
        {
            at_computer("Deleting songs, libraries, playlists, Bibles and media is done")
        }
        ("song", "import" | "export") | ("media", "add" | "samples") | ("audio", "add") | ("prop", "new") => {
            at_computer("Files on the computer are opened")
        }
        ("songs", "find") => {
            at_computer("Looking through the computer's folders for songs, and bringing them in, are done")
        }
        ("slide", "web") => at_computer("Web pages are put on slides"),
        ("library", "tidy") => at_computer("The library's songs are tidied"),
        // A Bible named alone that isn't offered (a file's path among them): which are.
        ("bible", "install") if args.len() == 3 => {
            let typed: String = args[2].chars().filter(|c| !c.is_control()).take(60).collect();
            format!(
                "\u{201c}{}\u{201d} {NOT_OFFERED}. list_bibles names those it does, and install_bible takes the short name it gives (such as ASV).",
                typed.trim()
            )
        }
        _ => format!(
            "AI assistants can't send \u{201c}{}\u{201d} to SoftPresenter in this form: list_commands gives the commands open to them now, and describe_command the forms of each.",
            args.iter().take(2).cloned().collect::<Vec<_>>().join(" ")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|w| (*w).to_owned()).collect()
    }

    fn on() -> Switches {
        Switches { allowed: true, screens: true }
    }

    fn yes() -> McpCall {
        McpCall { tool: "test".to_owned(), asked: true, check: false, screen_setup: None, ..McpCall::default() }
    }

    fn not_asked() -> McpCall {
        McpCall { tool: "test".to_owned(), asked: false, check: false, screen_setup: None, ..McpCall::default() }
    }

    /// Full control: no yes is asked for, the never-list holds, and whatever later steps haven't
    /// built (a confirmation in the window, replies that come later) stays at the computer.
    #[test]
    fn full_control_opens_what_can_be_undone_and_nothing_on_the_never_list() {
        use crate::commands::codes::Code;
        let code = |line: &[&str]| decide_full(&words(line)).map_err(|(code, _)| code);
        // The tools' own shapes, with no yes.
        assert_eq!(code(&["next"]), Ok(Kind::Live));
        assert_eq!(code(&["status"]), Ok(Kind::Reads));
        assert_eq!(code(&["playlist", "remove", "3", "from", "Sunday"]), Ok(Kind::Removes));
        // More than the tools send: a row of the catalog that can be undone.
        assert_eq!(code(&["timer", "new", "Sermon", "30:00"]), Ok(Kind::Prepares));
        assert_eq!(code(&["themes"]), Ok(Kind::Reads));
        // Never, whatever is chosen.
        for never in [
            &["remote", "on"][..],
            &["remote", "password"],
            &["mcp", "connect", "claude"],
            &["update"],
            &["menu", "Quit"],
            &["voxlive", "connect"],
            &["notices", "answer", "3", "mirror:allow"],
            &["settings", "set", "ai_assistants=full"],
            &["agents", "grant"],
            &["agent", "grant", "full"],
            &["source", "add", "feed", "https://example.org/x.json"],
            &["reports", "off"],
        ] {
            assert_eq!(code(never), Err(Code::RefusedHere), "{never:?}");
        }
        // What can't be undone goes on to wait on a yes in the window when it has a question
        // there, `--yes` or not; else it stays at the computer, however it is confirmed.
        assert!(code(&["song", "delete", "River", "--yes"]).is_ok());
        assert!(code(&["song", "delete", "River"]).is_ok());
        assert_eq!(code(&["timer", "new", "Sermon", "--YES"]), Err(Code::RefusedHere));
        // The menu bar and a web page on a slide.
        assert_eq!(code(&["menu", "Import"]), Err(Code::RefusedHere));
        assert_eq!(code(&["Menu", "Settings"]), Err(Code::RefusedHere));
        assert_eq!(code(&["slide", "web", "River", "1", "https://example.org"]), Err(Code::RefusedHere));
        // Sending a screen over NDI, or renaming its NDI output: the catalog keeps it at the
        // computer, at every level.
        for settings in [&["output=ndi:Stream"][..], &["name=Stream", "output=ndi:Livestream", "rate=50"]] {
            let mut args = words(&["screen", "set", "Stage Screen"]);
            args.extend(words(settings));
            assert_eq!(decide_full(&args).map_err(|(code, _)| code), Err(Code::RefusedHere), "{args:?}");
        }
        // A web page box, and a files output by its id (a folder on the computer), as the
        // catalog's decision keeps them from every page; an output that isn't one is open.
        assert_eq!(code(&["object", "add", "prop", "Welcome", "web", "example.org"]), Err(Code::RefusedHere));
        assert_eq!(code(&["object", "set", "prop", "Welcome", "Web page", "url=example.org"]), Err(Code::RefusedHere));
        assert_eq!(code(&["output", "resume", "files-1"]), Err(Code::RefusedHere));
        assert_eq!(code(&["output", "resume", "osc-1"]), Ok(Kind::Prepares));
        // No such command, nor words the catalog's rows don't tell apart.
        assert_eq!(code(&["frobnicate"]), Err(Code::RefusedAssistant));
        assert_eq!(code(&["slide", "frob", "River", "1"]), Err(Code::RefusedAssistant));
        assert_eq!(code(&[]), Err(Code::RefusedAssistant));
    }

    /// Every row of the catalog, by its own examples: one kept at the computer, one that can't be
    /// undone and one that finishes later (but for a track or a camera, whose reply is held) are refused
    /// under Full control unless the tools already send that very shape; and some rows the levels below keep shut are open.
    #[test]
    fn full_control_follows_the_catalog_row_by_row() {
        use crate::commands::catalog::{CATALOG, Finishes, Param, Reach, Undo};
        let kept = |param: &Param| matches!(param, Param::File { .. } | Param::Secret { .. });
        let mut opened = 0;
        for row in CATALOG {
            for example in row.examples {
                let args = crate::commands::resolve::tests::received(row, example);
                let decided = decide_full(&args);
                let tools = kind_of(&args).is_ok() && super::super::grant::never_for_agents(&args).is_none();
                // One that can't be undone is open only to wait on the window's question for it,
                // in a tool's own shape too.
                let asked = crate::remote::asks::asks_in_window(&args);
                if row.undo == Undo::Irreversible && !asked {
                    assert!(decided.is_err(), "{}: {example} can't be undone, has no question, and is open", row.id);
                }
                let strict = row.reach == Reach::Computer
                    || (row.undo == Undo::Irreversible && !asked)
                    || !matches!(row.finishes, Finishes::Now | Finishes::Track | Finishes::Camera)
                    || row
                        .params
                        .iter()
                        .any(|param| kept(param) || matches!(param, Param::Optional(inner) if kept(inner)))
                    || matches!(row.words, ["menu", ..] | ["slide", "web", ..]);
                if strict && !tools {
                    assert!(decided.is_err(), "{}: {example} is open under Full control", row.id);
                }
                if decided.is_ok() && !tools {
                    opened += 1;
                }
            }
        }
        assert!(opened > 50, "Full control opens only {opened} examples beyond the tools' own");
    }

    /// Playing a track, the next or the one before, and media put up, are open under Full control only:
    /// the levels below refuse it and say which level opens it. Hold, Live lock and the rate are
    /// asked of it, as it is `Live`. No other command that finishes later came open with it.
    #[test]
    fn a_track_and_media_are_put_on_under_full_control_only() {
        use crate::commands::catalog::{CATALOG, Finishes};
        use crate::commands::codes::Code;
        for line in [
            &["audio", "play", "Prelude"][..],
            &["Audio", "PLAY", "Prelude"],
            &["audio", "next"],
            &["audio", "previous"],
            &["audio", "prev"],
            &["audio", "back"],
            &["media", "show", "Sunrise"],
            &["media", "show", "2"],
        ] {
            let args = words(line);
            assert_eq!(decide_full(&args), Ok(Kind::Live), "{line:?}");
            assert_eq!(counts(Kind::Live, &args), Counts::Yes, "{line:?}");
            for level in [on(), Switches { screens: false, ..on() }] {
                let (code, why, _) = decide_at(level, false, &args, &yes()).expect_err("refused below Full control");
                assert_eq!(code, Code::RefusedAssistant, "{line:?}");
                assert!(why.starts_with(NEEDS_FULL), "{line:?}: {why}");
            }
            let off = decide_at(Switches::default(), false, &args, &yes());
            assert_eq!(off.map_err(|(_, why, _)| why), Err(SWITCHED_OFF.to_owned()), "{line:?}");
        }
        for row in
            CATALOG.iter().filter(|row| !matches!(row.finishes, Finishes::Now | Finishes::Track | Finishes::Camera))
        {
            for example in row.examples {
                let args = crate::commands::resolve::tests::received(row, example);
                assert!(kind_of(&args).is_ok() || decide_full(&args).is_err(), "{}: {example} is open", row.id);
            }
        }
    }

    /// Under Full control a command that can't be undone is open only when SoftPresenter's window
    /// has a question for it, to wait on the person's yes there (`confirm`): every other such
    /// row of the catalog stays refused, so none goes on with no question to ask. In every shape,
    /// the tools' own among them (which `decide_full` takes as they are, `kind_of`), and with
    /// `--yes` added to a command that can be undone.
    #[test]
    fn what_cant_be_undone_is_open_only_with_a_question_in_the_window() {
        use crate::commands::catalog::{CATALOG, Undo};
        let mut asked = Vec::new();
        let mut tools_shapes = 0;
        // A tool's own shape for what can't be undone, with no question in the window: open
        // before what can't be undone was asked about ahead of the tools' shapes, refused now.
        let mut refused_tools_shapes = Vec::new();
        for row in CATALOG.iter() {
            for example in row.examples {
                let mut args = crate::commands::resolve::tests::received(row, example);
                if row.undo != Undo::Irreversible {
                    // `--yes` from an assistant is no yes: the same as a command that can't be
                    // undone.
                    if kind_of(&args).is_ok() {
                        tools_shapes += 1;
                    }
                    args.push("--yes".to_owned());
                    if !crate::remote::asks::asks_in_window(&args) {
                        assert!(decide_full(&args).is_err(), "{}: {example} --yes is open with no question", row.id);
                    }
                    continue;
                }
                if kind_of(&args).is_ok() && !crate::remote::asks::asks_in_window(&args) {
                    refused_tools_shapes.push(format!("{}: {example}", row.id));
                }
                if decide_full(&args).is_ok() {
                    assert!(
                        crate::remote::asks::asks_in_window(&args),
                        "{}: {example} is open with no question",
                        row.id
                    );
                    asked.push(row.id);
                }
            }
        }
        for id in ["song.delete", "theme.delete", "media.delete", "screen.delete"] {
            assert!(asked.contains(&id), "{id} waits on the window's question: {asked:?}");
        }
        assert!(tools_shapes > 20, "the tools' own shapes were looked at too: {tools_shapes}");
        assert!(refused_tools_shapes.is_empty(), "no tool sends these any more: {refused_tools_shapes:#?}");
        // A room detached takes somebody at the box to attach again; one let go is taken back from
        // here.
        assert_eq!(
            decide_full(&words(&["room", "detach", "Hall"])),
            Err((crate::commands::codes::Code::RefusedHere, NOT_UNDOABLE.to_owned()))
        );
        for line in [&["room", "release", "Hall"][..], &["room", "take", "Hall"]] {
            assert!(decide_full(&words(line)).is_ok(), "{line:?}");
        }
        // With `--yes` or without, and whatever the case of the words: the same question.
        for line in [&["song", "delete", "River", "--yes"][..], &["Song", "Delete", "River"]] {
            assert!(decide_full(&words(line)).is_ok(), "{line:?}");
        }
    }

    /// Hold and the rate are asked of every command that changes what is up by its kind: each
    /// row the catalog marks `Live` is, under Full control, `Kind::Live` or refused, never a kind
    /// that would slip past them.
    #[test]
    fn every_live_row_is_live_under_full_control() {
        use crate::commands::catalog::{Access, CATALOG};
        let mut live = 0;
        for row in CATALOG.iter().filter(|row| row.access == Access::Live) {
            for example in row.examples {
                let args = crate::commands::resolve::tests::received(row, example);
                if let Ok(kind) = decide_full(&args) {
                    assert_eq!(kind, Kind::Live, "{}: {example}", row.id);
                    live += 1;
                }
            }
        }
        assert!(live > 20, "only {live} changes to the screens open under Full control");
    }

    /// Hold and the rate are asked of every deletion and every screen's setup an assistant may
    /// send, as of every `Live` row: a message or a prop deleted while it shows leaves the
    /// screens with it, and a screen switched off goes dark. A read never is, and anything else as
    /// its row says.
    #[test]
    fn deletions_and_a_screens_setup_are_held_as_live_rows_are() {
        use crate::commands::catalog::{Access, CATALOG, Seen};
        let mut held_rows = 0;
        for row in CATALOG.iter() {
            for example in row.examples {
                let args = crate::commands::resolve::tests::received(row, example);
                let Ok(kind) = decide_full(&args) else { continue };
                let expected = matches!(row.access, Access::Live | Access::Remove | Access::Setup);
                if expected {
                    assert_eq!(counts(kind, &args), Counts::Yes, "{}: {example}", row.id);
                }
                if row.access == Access::Read || row.seen == Some(Seen::Never) {
                    assert_eq!(counts(kind, &args), Counts::No, "{}: {example}", row.id);
                }
                if expected && row.access != Access::Live {
                    held_rows += 1;
                }
            }
        }
        assert!(held_rows > 10, "only {held_rows} deletions open under Full control");
        for shape in [&["message", "delete", "Welcome"][..], &["prop", "delete", "Logo"]] {
            let args = words(shape);
            assert!(decide_full(&args).is_ok_and(|kind| counts(kind, &args) == Counts::Yes), "{shape:?}");
        }
    }

    /// Every row an assistant may ever send that prepares, edits or sets something says whether it
    /// can change what people see now (`Spec::seen`): a new one fails here until somebody has
    /// said, and until then Hold refuses it. One that names what it changes only while it is up
    /// has a param for that name.
    #[test]
    fn every_edit_says_whether_it_can_change_what_is_up() {
        use crate::commands::catalog::{Access, CATALOG, Param, Reach, Seen};
        let asked = |row: &&crate::commands::catalog::Spec| {
            matches!(row.access, Access::Edit | Access::Prepare | Access::Configure) && row.reach != Reach::Computer
        };
        let unsaid: Vec<&str> =
            CATALOG.iter().filter(asked).filter(|row| row.seen.is_none()).map(|row| row.id).collect();
        assert!(unsaid.is_empty(), "say whether each can change what is up (`.seen(…)`): {unsaid:?}");
        for row in CATALOG.iter() {
            match row.seen {
                Some(Seen::WhenUp(of)) => assert!(
                    row.params.iter().any(|param| {
                        matches!(crate::control::dry::bare(param), Param::Name { of: kind, .. } if *kind == of)
                    }),
                    "{} names no {of:?}",
                    row.id
                ),
                Some(_) => assert!(asked(&row), "{} always counts, or never does, by its access", row.id),
                None => {}
            }
        }
    }

    /// What a command's words say of what people see: another input, order, look or theme for what
    /// is up counts, and so does Live Edit switched on; a new song or a setting of the window
    /// doesn't.
    #[test]
    fn an_edit_that_can_change_what_is_up_counts() {
        for (line, counted) in [
            (&["media", "input", "set", "Camera 1", "to", "Camera 2"][..], Counts::Yes),
            (&["settings", "set", "live_edit=on"], Counts::Yes),
            (&["settings", "set", "view=grid", "Live_Edit=ON"], Counts::Yes),
            (&["settings", "set", "ccli_licence=1"], Counts::Yes),
            (&["settings", "set", "live_edit=off", "view=grid"], Counts::No),
            (&["theme", "main", "Plain"], Counts::Yes),
            (&["stage", "frame", "Lyrics", "1", "x=0"], Counts::Yes),
            (&["undo"], Counts::Yes),
            (&["slide", "move", "River", "1", "to", "3"], Counts::WhileUp),
            (&["slide", "text", "River", "1", "Downstream"], Counts::WhileUp),
            (&["song", "theme", "River", "Plain"], Counts::WhileUp),
            (&["song", "new", "River"], Counts::No),
            // What comes up by itself, while something does.
            (&["playlist", "move", "1", "to", "2"], Counts::WhileUp),
            (&["playlist", "move", "1", "to", "2", "--rev", "0123456789abcdef"], Counts::WhileUp),
            (&["macro", "add", "Start", "clear", "all"], Counts::WhileUp),
            (&["theme", "template", "move", "Classic", "Lyrics", "up"], Counts::WhileUp),
            (&["source", "pause", "feed"], Counts::Yes),
            (&["playlist", "rename", "Sunday", "to", "Easter"], Counts::No),
            (&["status"], Counts::No),
        ] {
            let args = words(line);
            assert_eq!(counts(decide_full(&args).expect("open"), &args), counted, "{line:?}");
        }
    }

    /// Under Full control an assistant's `undo` is let through (to take back its own session's
    /// change, `App::assistant_undo`); its `redo` is refused, as Redo is the person's.
    #[test]
    fn an_assistants_redo_is_refused_and_its_undo_is_its_own() {
        assert_eq!(decide_full(&words(&["undo"])), Ok(Kind::Prepares));
        for shape in [&["redo"][..], &["Redo"], &[" redo "]] {
            assert_eq!(
                decide_full(&words(shape)),
                Err((crate::commands::codes::Code::RefusedHere, REDO_IS_THE_PERSONS.to_owned())),
                "{shape:?}"
            );
        }
        assert!(first_word_is(&words(&[" UNDO "]), "undo") && !first_word_is(&words(&["undone"]), "undo"));
    }

    #[test]
    fn nothing_is_open_while_assistants_are_switched_off() {
        let off = Switches { allowed: false, screens: true };
        for shape in [&["status"][..], &["songs"], &["next"], &["playlist", "new", "Sunday"]] {
            assert_eq!(decide(off, &words(shape), &yes()), Err(SWITCHED_OFF.to_owned()), "{shape:?}");
        }
    }

    #[test]
    fn the_screens_need_their_switch_and_a_yes_and_removing_needs_a_yes() {
        let reading = Switches { allowed: true, screens: false };
        assert_eq!(decide(reading, &words(&["next"]), &yes()), Err(SCREENS_OFF.to_owned()));
        assert_eq!(decide(reading, &words(&["status"]), &not_asked()), Ok(Kind::Reads));
        assert_eq!(decide(on(), &words(&["next"]), &not_asked()), Err(NO_YES.to_owned()));
        assert_eq!(decide(on(), &words(&["next"]), &yes()), Ok(Kind::Live));
        let remove = words(&["playlist", "remove", "3", "from", "Sunday"]);
        assert_eq!(decide(reading, &remove, &not_asked()), Err(NO_YES.to_owned()));
        assert_eq!(decide(reading, &remove, &yes()), Ok(Kind::Removes));
        // Making things needs neither.
        let make = words(&["playlist", "new", "Sunday"]);
        assert_eq!(decide(reading, &make, &not_asked()), Ok(Kind::Prepares));
    }

    #[test]
    fn assistant_live_values_need_screens_and_yes_to_change() {
        let reading = Switches { allowed: true, screens: false };
        for args in [&["values"][..], &["value", "list"]] {
            assert_eq!(decide(reading, &words(args), &not_asked()), Ok(Kind::Reads));
        }
        let changes: [&[&str]; 4] = [
            &["value", "set", "Offering", "20"],
            &["value", "clear", "Offering"],
            &["value", "set", "needs.current.text", "Healing", "for", "Sam"],
            &["value", "clear", "testimonial.photo"],
        ];
        for args in changes {
            assert_eq!(decide(on(), &words(args), &yes()), Ok(Kind::Live));
            assert_eq!(decide(reading, &words(args), &yes()), Err(SCREENS_OFF.to_owned()));
            assert_eq!(decide(on(), &words(args), &not_asked()), Err(NO_YES.to_owned()));
        }
        for sub in ["add", "edit", "remove"] {
            assert!(decide(on(), &words(&["value", sub, "Offering"]), &yes()).is_err());
        }
        // Only the commands its tools send: not a bad path, nor many at once.
        for args in [&["value", "set", "a.b.c.d.e", "1"][..], &["value", "set-many", "{}"], &["value", "next", "x"]] {
            assert!(decide(on(), &words(args), &yes()).is_err(), "{args:?}");
        }
    }

    /// Linking an object to live values is editing a slide, a prop or a theme, which no tool of
    /// an assistant's sends: refused, with or without a yes and the screens' switch.
    #[test]
    fn assistant_never_links_objects_to_live_values() {
        for args in [
            &["prop", "link", "Fundraiser", "Raised", "fields"][..],
            &["prop", "link", "Fundraiser", "Bar", "fill", "fundraiser.raised", "/", "fundraiser.goal"],
            &["prop", "link", "Fundraiser", "Bar", "off"],
            &["theme", "link", "Main", "Lyrics", "Total", "show-when", "fundraiser.raised"],
            &["slide", "link", "Amazing", "1", "Raised", "fields"],
        ] {
            assert!(decide(on(), &words(args), &yes()).is_err(), "{args:?}");
            assert!(kind_of(&words(args)).is_err(), "{args:?}");
        }
        assert!(
            kind_of(&words(&["theme", "link", "Main", "Lyrics", "Total", "off"]))
                .expect_err("refused")
                .contains("at the computer")
        );
    }

    /// An assistant reads how the sources are doing, and never sets one up or tries one: a
    /// source reads any address or file it is given.
    #[test]
    fn assistant_reads_sources_and_never_sets_one_up() {
        let reading = Switches { allowed: true, screens: false };
        for args in [&["sources"][..], &["source", "list"]] {
            assert_eq!(decide(reading, &words(args), &not_asked()), Ok(Kind::Reads));
        }
        for args in [
            &["source", "add", "feed", "file", "/etc/passwd"][..],
            &["source", "edit", "feed", "--every", "1"],
            &["source", "remove", "feed"],
            &["source", "pause", "feed"],
            &["source", "resume", "feed"],
            &["source", "test", "feed"],
            &["source"],
            &["sources", "list"],
        ] {
            assert!(decide(on(), &words(args), &yes()).is_err(), "{args:?}");
        }
    }

    /// An assistant lists the outputs, and never sets one up, changes, tries, pauses or removes
    /// one: they send song words and notices off the computer.
    #[test]
    fn assistant_lists_outputs_and_never_sets_one_up() {
        let reading = Switches { allowed: true, screens: false };
        for args in [&["outputs"][..], &["output"], &["output", "list"]] {
            assert_eq!(decide(reading, &words(args), &not_asked()), Ok(Kind::Reads), "{args:?}");
        }
        for args in [
            &["output", "add", "osc", "192.168.1.20:8000"][..],
            &["output", "add", "webhook", "https://hooks.example.org/x"],
            &["output", "add", "files", "/etc"],
            &["output", "set", "osc-1", "rate=5"],
            &["output", "remove", "webhook-1"],
            &["output", "pause", "osc-1"],
            &["output", "resume", "osc-1"],
            &["output", "test", "webhook-1"],
            &["outputs", "list"],
            &["output", "list", "--json"],
        ] {
            assert!(decide(on(), &words(args), &yes()).is_err(), "{args:?}");
        }
    }

    #[test]
    fn song_reports_need_prepare_and_are_read_only() {
        let args = words(&["songs", "report", "--from", "2026-11-01", "--csv"]);
        let call = McpCall {
            tool: "song_report".to_owned(),
            asked: false,
            check: false,
            screen_setup: None,
            ..McpCall::default()
        };
        assert_eq!(decide(Switches { allowed: true, screens: false }, &args, &call), Ok(Kind::Reads));
        assert_eq!(decide(Switches::default(), &args, &call), Err(SWITCHED_OFF.to_owned()));
        assert!(kind_of(&words(&["songs", "report", "--to", "some-file"])).is_err());
    }

    #[test]
    fn screen_setup_needs_both_switches_and_a_yes() {
        let prepare = Switches { allowed: true, screens: false };
        for settings in [
            &["name=Livestream"][..],
            &["output=off"],
            &["rate=29.97"],
            &["rate=30"],
            &["rate=59.94"],
            &["rate=60"],
            &["rate=25"],
            &["rate=50"],
            &["mode=1080i59.94"],
            &["name=Stream", "rate=50"],
        ] {
            let mut args = words(&["screen", "set", "Stage Screen"]);
            args.extend(words(settings));
            assert_eq!(decide(on(), &args, &yes()), Ok(Kind::SetsUp), "{args:?}");
            assert_eq!(decide(prepare, &args, &yes()), Err(SCREENS_OFF.to_owned()), "{args:?}");
            assert_eq!(decide(on(), &args, &not_asked()), Err(NO_YES.to_owned()), "{args:?}");
            assert_eq!(decide(Switches::default(), &args, &yes()), Err(SWITCHED_OFF.to_owned()), "{args:?}");
        }
        assert_eq!(decide(prepare, &words(&["status"]), &not_asked()), Ok(Kind::Reads));
        // Sending a screen over NDI, or renaming its NDI output, is the computer's (the catalog
        // keeps every NDI output at it), whatever the switches.
        for settings in [&["output=ndi:Stream"][..], &["name=Stream", "output=ndi:Livestream", "rate=50"]] {
            let mut args = words(&["screen", "set", "Stage Screen"]);
            args.extend(words(settings));
            assert!(decide(on(), &args, &yes()).is_err(), "{args:?}");
        }
    }

    #[test]
    fn assistant_screen_setup_refuses_repeated_keys() {
        for settings in [["name=A", "name=B"], ["output=ndi:Livestream", "output=off"]] {
            let mut args = words(&["screen", "set", "Stage Screen"]);
            args.extend(words(&settings));
            assert!(decide(on(), &args, &yes()).unwrap_err().contains("only once"));
        }
    }

    #[test]
    fn assistant_policy_refuses_screen_values_the_question_would_change() {
        for setting in ["name=Live  Stream", "output=ndi:Live \"Stream\"", "name= Stream "] {
            let args = words(&["screen", "set", "Stage Screen", setting]);
            assert!(decide(on(), &args, &yes()).unwrap_err().contains("Use single spaces"), "{args:?}");
        }
    }

    #[test]
    fn other_screen_changes_are_refused_as_a_whole() {
        for setting in [
            "background=solid",
            "alpha=straight",
            "key=none",
            "key_of=none",
            "key-of=none",
            "sound=off",
            "format=1080p30",
            "keyer=off",
            "kind=stage",
            "layers=all",
            "voxlive=off",
            "color=#123456",
            "colour=#123456",
            "edges=1,2,3,4",
            "mask=1,2,3,4",
            "part=1920,384,0,348",
            "picture=fill",
            "keep=top",
            "theme=main",
            "layout=Words Only",
            "output=display:Second Display",
            "output=window",
            "output=automatic",
            "output=auto",
            "output=decklink:5",
            "output=on",
            "rate=24",
            "name=--yes",
            "mode=--yes",
            "output=--yes",
            "output=ndi: --yes",
            "rate=--yes",
            "name=",
            "--yes",
        ] {
            for prefix in [&["screen", "set", "Stage"][..], &["screen", "set", "Stage", "name=Band"]] {
                let mut args = words(prefix);
                args.push(setting.to_owned());
                assert!(decide(on(), &args, &yes()).is_err(), "{args:?}");
            }
        }
        for shape in [
            &["screen", "add", "stage", "Stage"][..],
            &["screen", "delete", "Stage", "--yes"],
            &["screen", "Stage", "voxlive", "off"],
            &["screen", "set", "--yes", "name=Stage"],
            &["screen", "set", "Stage", "Other", "name=Band"],
            &["screen", "set", "Stage=Other", "name=Band"],
            &["screen", "set", "Stage"],
        ] {
            assert!(decide(on(), &words(shape), &yes()).is_err(), "{shape:?}");
        }
    }

    #[test]
    fn each_shape_the_tools_send_has_its_kind() {
        let cases: &[(&[&str], Kind)] = &[
            (&["status"], Kind::Reads),
            (&["screens"], Kind::Reads),
            (&["ready"], Kind::Reads),
            (&["ready", "Sunday Evening"], Kind::Reads),
            (&["songs"], Kind::Reads),
            (&["search", "grace"], Kind::Reads),
            (&["song", "text", "Amazing Grace"], Kind::Reads),
            (&["song", "info", "e6985576-8dfd-44d8-b81c-99a7dc6a9b54"], Kind::Reads),
            (&["bible", "text", "John 3:16-18"], Kind::Reads),
            (&["bible", "search", "valley of the shadow"], Kind::Reads),
            (&["bibles"], Kind::Reads),
            (&["playlists"], Kind::Reads),
            (&["playlist"], Kind::Reads),
            (&["playlist", "2"], Kind::Reads),
            (&["slides", "e6985576-8dfd-44d8-b81c-99a7dc6a9b54"], Kind::Reads),
            (&["slides", "item", "3", "in", "Sunday"], Kind::Reads),
            (&["playlist", "Sunday Evening"], Kind::Reads),
            (&["media"], Kind::Reads),
            (&["messages"], Kind::Reads),
            (&["job", "4"], Kind::Reads),
            (&["song", "new", "River Song", "--words", "[Verse 1]\nDown by the river"], Kind::Prepares),
            (&["playlist", "new", "Sunday"], Kind::Prepares),
            (&["playlist", "add", "River Song", "to", "Sunday"], Kind::Prepares),
            (&["playlist", "header", "Worship", "in", "Sunday"], Kind::Prepares),
            (&["playlist", "media", "Bars.mp4", "in", "Sunday"], Kind::Prepares),
            (&["playlist", "placeholder", "Sermon slides", "in", "Sunday"], Kind::Prepares),
            (&["playlist", "passage", "John 3:16", "in", "Sunday"], Kind::Prepares),
            (&["bible", "install", "ASV"], Kind::Prepares),
            (&["bible", "install", "asv"], Kind::Prepares),
            (&["bible", "install", "ukronpu"], Kind::Prepares),
            // A short name in another alphabet, in any case.
            (&["bible", "install", "НПУ"], Kind::Prepares),
            (&["bible", "install", "нпу"], Kind::Prepares),
            (&["playlist", "remove", "7d2c6f2e-0000-4000-8000-000000000001", "from", "Sunday"], Kind::Removes),
            (&["next"], Kind::Live),
            (&["previous"], Kind::Live),
            (&["clear", "all"], Kind::Live),
            (&["clear", "messages"], Kind::Live),
            (&["go", "e6985576-8dfd-44d8-b81c-99a7dc6a9b54", "2"], Kind::Live),
            (&["playlist", "go", "7d2c6f2e-0000-4000-8000-000000000001", "in", "Sunday"], Kind::Live),
            (&["playlist", "go", "7d2c6f2e-0000-4000-8000-000000000001", "3", "in", "Sunday"], Kind::Live),
            (&["bible", "John 3:16", "--show"], Kind::Live),
            (&["message", "show", "Parking"], Kind::Live),
            (&["message", "show", "--text", "Welcome, everyone"], Kind::Live),
            (&["mixer"], Kind::Reads),
            (&["mixer", "status"], Kind::Reads),
            (&["mixer", "mute", "1"], Kind::Live),
            (&["mixer", "unmute", "1", "2", "ch3"], Kind::Live),
            (&["words", "hide"], Kind::Live),
            (&["words", "show"], Kind::Live),
            (&["pick"], Kind::Reads),
            (&["pick", "3"], Kind::Live),
            (&["pick", "next"], Kind::Live),
            (&["pick", "previous"], Kind::Live),
            (&["show-picked"], Kind::Live),
            (&["show-all"], Kind::Live),
            (&["video", "status"], Kind::Reads),
            (&["video", "status", "--layer", "announcements"], Kind::Reads),
            (&["video", "play"], Kind::Live),
            (&["video", "pause", "--layer", "announcements"], Kind::Live),
            (&["video", "restart", "--layer", "media"], Kind::Live),
            (&["video", "seek", "12.5", "--layer", "announcements"], Kind::Live),
            (&["video", "mute", "on"], Kind::Live),
            (&["video", "level"], Kind::Reads),
            (&["video", "level", "80"], Kind::Live),
        ];
        for (shape, kind) in cases {
            assert_eq!(kind_of(&words(shape)), Ok(*kind), "{shape:?}");
        }
    }

    /// Of the sound desk and the video switcher an assistant reads the desk and mutes or unmutes
    /// channels, asked first; never anything else of either.
    #[test]
    fn the_desk_is_read_and_muted_and_nothing_else() {
        for shape in [
            &["mixer", "mute"][..],
            &["mixer", "mute", "--yes"],
            &["mixer", "mute", "1", ""],
            &["mixer", "toggle", "1"],
            &["mixer", "connect", "192.168.1.20"],
            &["mixer", "disconnect", "--yes"],
            &["mixer", "allow", "scenes", "on"],
            &["mixer", "automation", "on"],
            &["mixer", "follow"],
            &["mixer", "follow", "1", "unmute", "1"],
            &["mixer", "scene", "3", "--yes"],
            &["mixer", "level", "1", "0"],
            &["mixer", "status", "extra"],
            &["atem"],
            &["atem", "status"],
            &["atem", "cut"],
            &["atem", "connect", "192.168.10.240"],
            &["atem", "allow", "all"],
            &["atem", "audio"],
            &["atem", "audio", "7", "on"],
            &["atem", "allow", "audio"],
        ] {
            let refused = kind_of(&words(shape)).expect_err("refused");
            assert!(refused.contains("at the computer"), "{shape:?}: {refused}");
        }
        // A mute waits for the person's yes and the screens' switch, as a slide does.
        let mute = words(&["mixer", "mute", "1"]);
        assert_eq!(decide(on(), &mute, &yes()), Ok(Kind::Live));
        assert!(decide(on(), &mute, &not_asked()).is_err(), "no yes, no mute");
    }

    /// The show keys, the video inputs and the bin's input tiles have no tool: an assistant is
    /// refused every shape of them, reading ones too.
    #[test]
    fn the_show_keys_and_the_video_inputs_stay_closed_to_assistants() {
        for shape in [
            &["keys"][..],
            &["keys", "set", "esc", "clear_slide"],
            &["keys", "add", "b"],
            &["keys", "reset"],
            &["keys", "layout", "alternative"],
            &["keys", "click", "double"],
            &["inputs"],
            &["media", "input", "add", "2"],
            &["media", "input", "set", "Camera", "to", "Wide"],
            &["media", "input", "rename", "Camera"],
            &["media", "input", "mute", "Camera", "on"],
            &["audio", "pause", "on"],
            &["settings", "set", "keys_on_buttons=on"],
            &["ndi", "status"],
            &["ndi", "install"],
            // A screen's switch: an assistant switches one off with `output=off` only.
            &["screen", "set", "Main", "on=on"],
            &["screen", "set", "Main", "on=off"],
        ] {
            assert!(kind_of(&words(shape)).is_err(), "{shape:?} should be refused");
        }
    }

    /// A name, title or reference is one word in its place; whatever it holds, it is never read
    /// as a flag, a sub-command or a file, and a reading or making shape never becomes one that
    /// changes the screens or takes something out.
    #[test]
    fn hostile_names_never_turn_a_shape_into_another() {
        for hostile in ["--yes", "--aim", "--show", "--library", "--now", "--wait", " --yes", ""] {
            for shape in [
                &["search", hostile][..],
                &["song", "text", hostile],
                &["song", "info", hostile],
                &["bible", "text", hostile],
                &["playlist", hostile],
                &["song", "new", hostile, "--words", "[Verse 1]\nWords"],
                &["song", "new", "Title", "--words", hostile],
                &["playlist", "new", hostile],
                &["playlist", "add", hostile, "to", "Sunday"],
                &["playlist", "add", "River Song", "to", hostile],
                &["go", hostile],
                &["message", "show", hostile],
                &["bible", hostile, "--show"],
            ] {
                assert!(kind_of(&words(shape)).is_err(), "{shape:?} should be refused");
            }
        }
        // A playlist's name that is one of the words that change one is not read as a name.
        for word in ["new", "go", "remove", "delete", "add", "passage", "GO", " go "] {
            assert!(kind_of(&words(&["playlist", word])).is_err(), "playlist {word}");
        }
        // A reference that is one of `bible`'s own words is never shown as a passage.
        for word in ["remove", "install", "search", "TEXT"] {
            assert!(kind_of(&words(&["bible", word, "--show"])).is_err(), "bible {word} --show");
        }
        // Words with spaces, keywords or quotes in one word stay one name.
        for name in ["O Come to the Altar", "to", "in", "from", "at", "\u{201c}Amazing\u{201d} Grace", "3; clear all"] {
            assert_eq!(kind_of(&words(&["playlist", "add", name, "to", "Sunday"])), Ok(Kind::Prepares), "{name}");
            assert_eq!(kind_of(&words(&["search", name])), Ok(Kind::Reads), "{name}");
        }
    }

    #[test]
    fn extra_words_or_flags_close_a_shape() {
        for shape in [
            &["status", "--wait", "5"][..],
            &["song", "text", "Amazing", "/etc/hosts"],
            &["song", "info", "Amazing", "ccli=1"],
            &["song", "new", "Title", "/etc/hosts"],
            &["song", "new", "Title"],
            &["song", "new", "Title", "--words", "x", "--library", "Hymns"],
            &["song", "--library", "Hymns", "new", "Title", "--words", "x"],
            // Making things in one step is a page's that edits, never an assistant's.
            &["song", "new", "Title", "--words", "x", "--playlist", "Sunday"],
            &["song", "new", "Title", "--words", "x", "--theme", "Hymns"],
            &["song", "new", "Title", "--blank", "--template", "Blank"],
            &["song", "words", "Amazing", "[Verse 1]"],
            &["slide", "add", "Amazing", "--blank"],
            &["slide", "add", "Amazing", "--media", "Welcome.png"],
            &["audio", "playlist", "use", "Prelude"],
            &["audio", "playlist", "rename", "Prelude", "to", "Walk-in"],
            &["audio", "track", "remove", "Bells"],
            &["audio", "track", "move", "Bells", "to", "1"],
            &["song", "import", "hymns.txt", "--playlist", "Sunday"],
            &["playlist", "add", "River Song"],
            &["playlist", "remove", "3"],
            &["playlist", "go", "3"],
            &["playlist", "go", "3", "1", "in", "Sunday", "extra"],
            &["go", "Amazing", "--aim", "2"],
            &["go", "--aim", "2"],
            &["go", "Amazing", "two"],
            &["next", "--aim", "3"],
            &["clear"],
            &["clear", "everything"],
            &["bible", "John 3:16", "--add"],
            &["bible", "John 3:16", "--show", "--add"],
            &["bible", "install", "/tmp/bible.xml"],
            &["bible", "install", "ASV", "--name", "x"],
            &["message", "show", "--text"],
            &["job", "x"],
            &["words"],
            &["words", "hide", "--yes"],
            &["pick", "slide"],
            &["pick", "3", "4"],
            &["pick", "-3"],
            &["show-picked", "now"],
            &["show-all", "now"],
            // What is kept with a video's item, a layer that isn't one, a level out of range, and
            // a layer named where the level is every video's.
            &["video", "loop", "on"],
            &["video", "end", "next"],
            &["video", "starts-at", "here"],
            &["video", "play", "--layer"],
            &["video", "play", "--layer", "stage"],
            &["video", "--layer", "announcements", "play"],
            &["video", "seek", "-4"],
            &["video", "seek", "NaN"],
            &["video", "seek", "inf"],
            &["video", "mute", "yes"],
            &["video", "level", "101"],
            &["video", "level", "+5"],
            &["video", "level", "80", "--layer", "announcements"],
        ] {
            assert!(kind_of(&words(shape)).is_err(), "{shape:?} should be refused");
        }
    }

    /// Below Full control, what only it opens is refused as that, with the level chosen now, never
    /// as something no assistant may do; what it doesn't open either keeps its own words.
    #[test]
    fn what_full_control_would_open_says_so() {
        let said = |switches, shape: &[&str]| decide(switches, &words(shape), &yes()).unwrap_err();
        let prepare = Switches { allowed: true, screens: false };
        for (switches, level) in
            [(prepare, "\u{201c}Prepare\u{201d}"), (on(), "\u{201c}Prepare and run the screens\u{201d}")]
        {
            for shape in [
                &["slide", "style", "River", "1", "size=90"][..],
                &["undo"],
                &["theme", "rename", "Evening", "to", "Night"],
                &["song", "delete", "River"],
            ] {
                let why = said(switches, shape);
                assert!(why.starts_with(NEEDS_FULL) && why.contains(level), "{shape:?}: {why}");
                assert!(!why.contains("never by an AI"), "{shape:?}: {why}");
                assert_eq!(refusal_word(&why), "needs full control");
                assert_eq!(refusal_code(&why), crate::commands::codes::Code::RefusedAssistant);
            }
            for shape in [&["remote", "password"][..], &["menu", "Quit"], &["song", "import", "x.txt"], &["frobnicate"]]
            {
                let why = said(switches, shape);
                assert!(!why.contains("Full control"), "{shape:?}: {why}");
            }
            assert!(said(switches, &["bible", "install", "NIV"]).contains(NOT_OFFERED));
        }
        // With the screens switch off, what the tools send there still says that switch.
        assert_eq!(said(prepare, &["next"]), SCREENS_OFF);
        assert_eq!(said(Switches::default(), &["undo"]), SWITCHED_OFF);
    }

    #[test]
    fn what_is_never_open_says_why() {
        let said = |shape: &[&str]| kind_of(&words(shape)).unwrap_err();
        assert!(said(&["menu", "Quit"]).contains("menu bar"));
        assert!(said(&["menu"]).contains("menu bar"));
        assert!(said(&["settings", "set", "continuous=on"]).contains("Settings"));
        assert!(said(&["settings", "set", "end_mark=on"]).contains("Settings"));
        assert!(said(&["remote", "password"]).contains("Remote Control"));
        assert!(said(&["remote", "pair", "--read"]).contains("Remote Control"));
        assert!(said(&["update", "check"]).contains("newer version"));
        assert!(said(&["update"]).contains("newer version"));
        assert!(said(&["timelychurch", "connect"]).contains("Connections"));
        assert!(said(&["voxlive", "connect"]).contains("Connections"));
        assert!(said(&["song", "delete", "Amazing", "--yes"]).contains("Deleting"));
        assert!(said(&["library", "delete", "Hymns"]).contains("Deleting"));
        assert!(said(&["theme", "delete", "Evening", "--yes"]).contains("themes"));
        assert!(said(&["playlist", "delete", "Sunday"]).contains("Deleting"));
        assert!(said(&["bible", "remove", "KJV", "--yes"]).contains("Deleting"));
        assert!(said(&["song", "import", "/etc/hosts"]).contains("Files"));
        assert!(said(&["song", "export", "Amazing", "--to", "/tmp/x"]).contains("Files"));
        assert!(said(&["slide", "web", "Amazing", "1", "https://example.org"]).contains("Web pages"));
        assert!(said(&["library", "tidy"]).contains("tidied"));
        assert!(said(&["library", "tidy", "--apply"]).contains("tidied"));
        assert!(said(&["library", "Tidy", "--titles-from", "/Users"]).contains("tidied"));
        assert!(said(&["undo"]).contains("list_commands gives"));
        // Adding SoftPresenter to assistant apps (another program's settings) is the person's,
        // at the computer: `sp` answers it itself, and an assistant's request for it is refused.
        for shape in [&["mcp", "connect", "desktop"][..], &["mcp", "disconnect", "code"], &["mcp", "status"]] {
            assert!(kind_of(&words(shape)).is_err(), "{shape:?} should be refused");
        }
    }

    /// A Bible that isn't offered is refused as that, pointing to the list, not as a command
    /// closed to assistants; a file's path is refused the same way, and never looked for.
    #[test]
    fn a_bible_not_offered_is_refused_as_not_offered() {
        for typed in ["NIV", "niv", "/tmp/bible.xml", "Новый перевод"] {
            let why = kind_of(&words(&["bible", "install", typed])).unwrap_err();
            assert!(why.contains(&format!("\u{201c}{typed}\u{201d} isn't one of the Bibles")), "{why}");
            assert!(why.contains("list_bibles"), "{why}");
            assert_eq!(refusal_word(&why), "Bible not offered");
        }
        let long = "N".repeat(500);
        let why = kind_of(&words(&["bible", "install", &long])).unwrap_err();
        assert!(why.chars().count() < 250, "the name is cut short: {why}");
        // With anything more than the name, it is a shape not open, as before.
        let why = kind_of(&words(&["bible", "install", "ASV", "--name", "x"])).unwrap_err();
        assert!(why.contains("list_commands gives"), "{why}");
        assert_eq!(refusal_word(&why), "not open to assistants");
    }

    /// Every command `control.rs` knows is closed to assistants unless one of its shapes is
    /// listed above: a new command stays closed until it is looked at here.
    #[test]
    fn a_command_the_app_knows_is_closed_unless_a_shape_of_it_is_listed() {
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
        // The commands with a shape open to assistants; each of the others is refused however
        // it is worded (alone, or with a word after it).
        let listed = [
            "status",
            "screens",
            "ready",
            "songs",
            "playlists",
            "media",
            "messages",
            "value",
            "values",
            "source",
            "sources",
            "output",
            "outputs",
            "bibles",
            "job",
            "search",
            "song",
            "bible",
            "playlist",
            "next",
            "previous",
            "clear",
            "go",
            "message",
            "slides",
            "mixer",
            "words",
            "pick",
            "show-picked",
            "show-all",
            "video",
        ];
        for word in known {
            if listed.contains(&word.as_str()) {
                continue;
            }
            for shape in [vec![word.clone()], vec![word.clone(), "x".to_owned()], vec![word.clone(), "on".to_owned()]] {
                assert!(kind_of(&shape).is_err(), "{shape:?} is open to assistants without being listed");
            }
        }
    }
}
