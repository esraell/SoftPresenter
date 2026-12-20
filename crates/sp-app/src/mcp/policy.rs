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
//! it is looked at and listed here. Each shape is read as its handler goes on to read it, so a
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

/// What the refusal of a Bible that isn't offered says, after the name the assistant gave.
const NOT_OFFERED: &str = "isn't one of the Bibles SoftPresenter offers to download";

/// Why the app refuses a command from an assistant, or what it is: `decide` with the switches
/// and what the server said about the request.
pub fn decide(switches: Switches, args: &[String], call: &McpCall) -> Result<Kind, String> {
    if !switches.allowed {
        return Err(SWITCHED_OFF.to_owned());
    }
    let kind = kind_of(args)?;
    match kind {
        Kind::Live | Kind::SetsUp if !switches.screens => Err(SCREENS_OFF.to_owned()),
        Kind::Live | Kind::SetsUp | Kind::Removes if !call.asked => Err(NO_YES.to_owned()),
        _ => Ok(kind),
    }
}

/// The refusal of a command that can't be undone, while Full control is the choice: the question
/// that will ask for it in SoftPresenter's own window isn't built yet.
pub const NOT_UNDOABLE: &str =
    "This can't be undone, so it is done at the computer, never by an AI assistant, even with full control.";

/// The refusal of a command whose outcome comes later than its reply, while Full control is the
/// choice (the tools' own such commands, a Bible download among them, stay open).
pub const FINISHES_LATER: &str =
    "AI assistants can't send this command yet: its outcome comes after its reply. It is done at the computer.";

/// The refusal of a command only the computer's own user may send.
pub const AT_THE_COMPUTER: &str = "That is done at the computer, never by an AI assistant, even with full control.";

/// What a command is while Full control is the choice in Settings › AI assistants (chosen in the
/// window only, `pane`), or why it is refused even then. No yes is asked for. Refused, in this
/// order:
///
/// - what no agent may ever send (`grant::never_for_agents`);
/// - then, unless it is one of the shapes the tools send (`kind_of`, open as at the levels below):
///   - words that begin no row of the catalog;
///   - a row kept at the computer (`Reach::Computer`), or one that can't be undone, or one whose
///     outcome comes after its reply. Where several rows begin with the same words, the
///     strictest decides, whatever follows the words.
///
/// Files stay closed while the command runs, as at every level (`App::outside_call`).
pub fn decide_full(args: &[String]) -> Result<Kind, (crate::commands::codes::Code, String)> {
    use crate::commands::catalog::{Access, Finishes, Param, Reach, Undo};
    use crate::commands::codes::Code;
    if let Some(never) = super::grant::never_for_agents(args) {
        return Err((never.code, never.text));
    }
    if let Ok(kind) = kind_of(args) {
        return Ok(kind);
    }
    // The menu bar's items open the computer's own windows, and a web page on a slide runs its
    // scripts on the screens: shut until the owner decides.
    let word = |at: usize| args.get(at).map(|w| w.trim().to_lowercase()).unwrap_or_default();
    if word(0) == "menu" || (word(0) == "slide" && word(1) == "web") {
        return Err((Code::RefusedHere, AT_THE_COMPUTER.to_owned()));
    }
    let rows = rows_of(args);
    if rows.is_empty() {
        return Err((Code::RefusedAssistant, refusal(args)));
    }
    // A row that takes a file or a secret is kept at the computer, whatever its reach says.
    let kept = |param: &Param| matches!(param, Param::File { .. } | Param::Secret { .. });
    let takes_kept = |row: &&crate::commands::catalog::Spec| {
        row.params.iter().any(|param| kept(param) || matches!(param, Param::Optional(inner) if kept(inner)))
    };
    if rows.iter().any(|row| row.reach == Reach::Computer) || rows.iter().any(takes_kept) {
        return Err((Code::RefusedHere, AT_THE_COMPUTER.to_owned()));
    }
    // `--yes` is how a command that can't be undone is confirmed: an agent types it as easily.
    let yes = args.iter().any(|word| word.trim().eq_ignore_ascii_case("--yes"));
    if yes || rows.iter().any(|row| row.undo == Undo::Irreversible) {
        return Err((Code::RefusedHere, NOT_UNDOABLE.to_owned()));
    }
    if rows.iter().any(|row| row.finishes != Finishes::Now) {
        return Err((Code::RefusedHere, FINISHES_LATER.to_owned()));
    }
    Ok(if rows.iter().all(|row| row.access == Access::Read) && crate::control::only_reads(args) {
        Kind::Reads
    } else if rows.iter().any(|row| row.access == Access::Live) {
        Kind::Live
    } else {
        Kind::Prepares
    })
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

/// The catalog's rows a command's words begin: those with the most words, each word read as the
/// handlers read the first two (trimmed, in any case).
fn rows_of(args: &[String]) -> Vec<&'static crate::commands::catalog::Spec> {
    let begins = |row: &crate::commands::catalog::Spec| {
        !row.words.is_empty()
            && row.words.len() <= args.len()
            && row.words.iter().zip(args).all(|(word, typed)| typed.trim().eq_ignore_ascii_case(word))
    };
    let rows: Vec<_> = crate::commands::catalog::CATALOG.iter().filter(|row| begins(row)).collect();
    let most = rows.iter().map(|row| row.words.len()).max().unwrap_or(0);
    rows.into_iter().filter(|row| row.words.len() == most).collect()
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
        _ if why.contains(NOT_OFFERED) => "Bible not offered",
        _ => "not open to assistants",
    }
}

/// The sub-commands of `bible` (a word after it that is none of these is a reference).
const BIBLE_WORDS: &[&str] =
    &["search", "rows", "options", "history", "install", "remove", "view", "books", "language", "text"];

/// The layers `clear` takes.
pub const LAYERS: &[&str] = &["all", "slide", "media", "props", "messages", "audio", "announcements"];

/// What a command is, by its exact shape; a refusal, in words for the assistant, for any shape
/// not open to assistants.
pub fn kind_of(args: &[String]) -> Result<Kind, String> {
    let (args, rev) = crate::control::playlist_order_words(args);
    if rev.is_some_and(|rev| rev.len() != 16 || !rev.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(refusal(args));
    }
    let word = |at: usize| args.get(at).map(|w| w.as_str()).unwrap_or_default();
    // A name, title, reference or words: one word, which is never empty and never a flag.
    let name = |at: usize| args.get(at).is_some_and(|w| !w.trim().is_empty() && !w.trim_start().starts_with("--"));
    let number = |at: usize| args.get(at).is_some_and(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()));
    let count = args.len();
    let shape = match (word(0), count) {
        // Reading.
        ("status" | "screens" | "songs" | "playlists" | "media" | "messages" | "bibles" | "values" | "sources", 1) => {
            Some(Kind::Reads)
        }
        ("value", 2) if word(1) == "list" => Some(Kind::Reads),
        // How the sources are doing; setting one up is the computer's alone.
        ("source", 2) if word(1) == "list" => Some(Kind::Reads),
        // How the outputs are doing (never where they send); setting one up, changing, trying,
        // pausing or removing one is the computer's or the admin's, never an assistant's.
        ("output" | "outputs", 1) => Some(Kind::Reads),
        ("output", 2) if word(1) == "list" => Some(Kind::Reads),
        ("playlists", 2) if word(1) == "--rev" => Some(Kind::Reads),
        ("songs", _) if word(1) == "report" && crate::song_report::valid_options(&args[2..]) => Some(Kind::Reads),
        ("job", 2) if number(1) => Some(Kind::Reads),
        ("search", 2) if name(1) => Some(Kind::Reads),
        ("song", 3) if matches!(word(1), "text" | "info") && name(2) => Some(Kind::Reads),
        ("bible", 3) if matches!(word(1), "text" | "search") && name(2) => Some(Kind::Reads),
        // A song's slides, or a playlist item's (whatever the words, `slides` only reads).
        ("slides", 2) if name(1) && !word(1).trim().eq_ignore_ascii_case("item") => Some(Kind::Reads),
        ("slides", 5) if word(1) == "item" && number(2) && word(3) == "in" && name(4) => Some(Kind::Reads),
        ("playlist", 1) => Some(Kind::Reads),
        // The sound desk as it stands.
        ("mixer", 1) => Some(Kind::Reads),
        ("mixer", 2) if word(1) == "status" => Some(Kind::Reads),
        // The slide picked to go on screen next by Enter.
        ("pick", 1) => Some(Kind::Reads),
        // `playlist NAME`, read only when the name isn't one of the words that change one.
        ("playlist", 2) if name(1) && !changes_a_playlist(word(1)) => Some(Kind::Reads),
        // Making songs and playlists.
        ("song", 5) if word(1) == "new" && name(2) && word(3) == "--words" && name(4) => Some(Kind::Prepares),
        ("playlist", 3) if word(1) == "new" && name(2) => Some(Kind::Prepares),
        ("playlist", 5) if word(1) == "add" && name(2) && word(3) == "to" && name(4) => Some(Kind::Prepares),
        ("playlist", 5)
            if matches!(word(1), "header" | "media" | "placeholder" | "passage")
                && name(2)
                && word(3) == "in"
                && name(4) =>
        {
            Some(Kind::Prepares)
        }
        // A Bible SoftPresenter offers, by its name alone: never a file.
        ("bible", 3) if word(1) == "install" && offered_bible(word(2)) => Some(Kind::Prepares),
        // Taking an item out of a playlist.
        ("playlist", 5) if word(1) == "remove" && name(2) && word(3) == "from" && name(4) => Some(Kind::Removes),
        // The screens.
        ("screen", _) if word(1) == "set" => {
            screen_setup(args)?;
            Some(Kind::SetsUp)
        }
        ("next" | "previous", 1) => Some(Kind::Live),
        // A channel's mute, on or off: what the room and the stream hear, so it is asked first
        // as the screens are. Nothing else of the desk is an assistant's.
        ("mixer", 3..) if matches!(word(1), "mute" | "unmute") && (2..count).all(name) => Some(Kind::Live),
        ("clear", 2) if LAYERS.contains(&word(1)) => Some(Kind::Live),
        // The window's own show moves, each asked first as every change to the screens is.
        ("words", 2) if matches!(word(1), "hide" | "show") => Some(Kind::Live),
        ("pick", 2) if number(1) || matches!(word(1), "next" | "previous") => Some(Kind::Live),
        ("show-picked", 1) => Some(Kind::Live),
        // The video playing, on either layer, and every video's level (`video_shape`).
        ("video", _) => video_shape(args),
        ("go", 2) if name(1) => Some(Kind::Live),
        ("go", 3) if name(1) && number(2) => Some(Kind::Live),
        ("playlist", 5) if word(1) == "go" && name(2) && word(3) == "in" && name(4) => Some(Kind::Live),
        ("playlist", 6) if word(1) == "go" && name(2) && number(3) && word(4) == "in" && name(5) => Some(Kind::Live),
        // `bible REFERENCE --show`: the reference is never one of `bible`'s own words.
        ("bible", 3)
            if name(1) && !BIBLE_WORDS.contains(&word(1).trim().to_lowercase().as_str()) && word(2) == "--show" =>
        {
            Some(Kind::Live)
        }
        // What a value, or a part of one, holds (`fundraiser.raised`): what the screens show.
        ("value", 3) if word(1) == "clear" && sp_model::values::parse_path(word(2)).is_ok() => Some(Kind::Live),
        ("value", 4..) if word(1) == "set" && sp_model::values::parse_path(word(2)).is_ok() => Some(Kind::Live),
        ("message", 3) if word(1) == "show" && name(2) => Some(Kind::Live),
        ("message", 4) if word(1) == "show" && word(2) == "--text" && name(3) => Some(Kind::Live),
        _ => None,
    };
    shape.ok_or_else(|| refusal(args))
}

/// A `video` command an assistant may send, by its exact shape, and what it is: what the video
/// is doing read, played, paused, started again, moved to a time or muted, as the preview
/// block's row does, on the media layer or with `--layer media|announcements` at the end; or
/// every video's level read, or set from 0 to 100. Nothing kept with a video's item (its end, its
/// loop, its start and end points) is an assistant's.
fn video_shape(args: &[String]) -> Option<Kind> {
    let (words, layer) = match args {
        [rest @ .., flag, layer] if flag == "--layer" => (rest, Some(layer.as_str())),
        all => (all, None),
    };
    if layer.is_some_and(|layer| !matches!(layer, "media" | "announcements")) {
        return None;
    }
    let word = |at: usize| words.get(at).map(String::as_str).unwrap_or_default();
    let seconds =
        |w: &str| !w.is_empty() && w.parse::<f64>().is_ok_and(|seconds| seconds.is_finite() && seconds >= 0.0);
    let level =
        |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()) && w.parse::<u8>().is_ok_and(|l| l <= 100);
    match (word(1), words.len(), layer) {
        ("status", 2, _) => Some(Kind::Reads),
        ("play" | "pause" | "restart", 2, _) => Some(Kind::Live),
        ("seek", 3, _) if seconds(word(2)) => Some(Kind::Live),
        ("mute", 3, _) if matches!(word(2), "on" | "off") => Some(Kind::Live),
        ("level", 2, None) => Some(Kind::Reads),
        ("level", 3, None) if level(word(2)) => Some(Kind::Live),
        _ => None,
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
                "output" => Err("An assistant can only switch an output off or rename one already on NDI.".to_owned()),
                "rate" => crate::screens::NdiRate::parse(value)
                    .map(ScreenSetting::Rate)
                    .ok_or_else(|| "NDI rate is 29.97, 30, 59.94, 60, 25 or 50.".to_owned()),
                "mode" => Ok(ScreenSetting::Mode(value)),
                _ => {
                    Err("An assistant can only set a screen's name, NDI name or rate, DeckLink mode, or switch it off."
                        .to_owned())
                }
            }
        })
        .collect::<Result<_, _>>()?;
    Ok((screen, settings))
}

/// Whether a playlist's name, typed after `playlist`, would be read as one of the words that
/// change a playlist (`playlist new`, `playlist go`…).
fn changes_a_playlist(typed: &str) -> bool {
    let typed = typed.trim().to_lowercase();
    crate::control::PLAYLIST_CHANGES.contains(&typed.as_str())
}

/// Whether a Bible's name is one SoftPresenter offers to download (`bibles` lists them).
fn offered_bible(typed: &str) -> bool {
    crate::bible::offered_named(typed).is_some()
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
            "AI assistants can't use \u{201c}{}\u{201d} in SoftPresenter: only the shapes its tools send are open to them.",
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
        McpCall { tool: "test".to_owned(), asked: true, check: false, screen_setup: None }
    }

    fn not_asked() -> McpCall {
        McpCall { tool: "test".to_owned(), asked: false, check: false, screen_setup: None }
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
        // What can't be undone, however it is confirmed.
        assert_eq!(code(&["song", "delete", "River", "--yes"]), Err(Code::RefusedHere));
        assert_eq!(code(&["timer", "new", "Sermon", "--YES"]), Err(Code::RefusedHere));
        // The menu bar and a web page on a slide.
        assert_eq!(code(&["menu", "Import"]), Err(Code::RefusedHere));
        assert_eq!(code(&["Menu", "Settings"]), Err(Code::RefusedHere));
        assert_eq!(code(&["slide", "web", "River", "1", "https://example.org"]), Err(Code::RefusedHere));
        // No such command.
        assert_eq!(code(&["frobnicate"]), Err(Code::RefusedAssistant));
        assert_eq!(code(&[]), Err(Code::RefusedAssistant));
    }

    /// Every row of the catalog, by its own examples: one kept at the computer, one that can't be
    /// undone and one that finishes later are refused under Full control unless the tools already
    /// send that very shape; and some rows the levels below keep shut are open.
    #[test]
    fn full_control_follows_the_catalog_row_by_row() {
        use crate::commands::catalog::{CATALOG, Finishes, Param, Reach, Undo};
        let kept = |param: &Param| matches!(param, Param::File { .. } | Param::Secret { .. });
        let mut opened = 0;
        for row in CATALOG {
            for example in row.examples {
                let args: Vec<String> = example.split_whitespace().map(str::to_owned).collect();
                let decided = decide_full(&args);
                let tools = kind_of(&args).is_ok() && super::super::grant::never_for_agents(&args).is_none();
                let strict = row.reach == Reach::Computer
                    || row.undo == Undo::Irreversible
                    || row.finishes != Finishes::Now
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
                    if std::env::var_os("SP_PRINT_OPENED").is_some() {
                        eprintln!("OPENED {:?} {}: {example}", row.reach, row.id);
                    }
                }
            }
        }
        assert!(opened > 50, "Full control opens only {opened} examples beyond the tools' own");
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
        let call = McpCall { tool: "song_report".to_owned(), asked: false, check: false, screen_setup: None };
        assert_eq!(decide(Switches { allowed: true, screens: false }, &args, &call), Ok(Kind::Reads));
        assert_eq!(decide(Switches::default(), &args, &call), Err(SWITCHED_OFF.to_owned()));
        assert!(kind_of(&words(&["songs", "report", "--to", "some-file"])).is_err());
    }

    #[test]
    fn screen_setup_needs_both_switches_and_a_yes() {
        let prepare = Switches { allowed: true, screens: false };
        for settings in [
            &["name=Livestream"][..],
            &["output=ndi:Stream"],
            &["output=off"],
            &["rate=29.97"],
            &["rate=30"],
            &["rate=59.94"],
            &["rate=60"],
            &["rate=25"],
            &["rate=50"],
            &["mode=1080i59.94"],
            &["name=Stream", "output=ndi:Livestream", "rate=50"],
        ] {
            let mut args = words(&["screen", "set", "Stage Screen"]);
            args.extend(words(settings));
            assert_eq!(decide(on(), &args, &yes()), Ok(Kind::SetsUp), "{args:?}");
            assert_eq!(decide(prepare, &args, &yes()), Err(SCREENS_OFF.to_owned()), "{args:?}");
            assert_eq!(decide(on(), &args, &not_asked()), Err(NO_YES.to_owned()), "{args:?}");
            assert_eq!(decide(Switches::default(), &args, &yes()), Err(SWITCHED_OFF.to_owned()), "{args:?}");
        }
        assert_eq!(decide(prepare, &words(&["status"]), &not_asked()), Ok(Kind::Reads));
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
        assert!(said(&["undo"]).contains("only the shapes"));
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
        assert!(why.contains("only the shapes"), "{why}");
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
