//! Who may send a command: one decision, made from the command's row ([`allowed`]).
//!
//! The computer's own user (`sp`) may send anything. A remote page or a paired device is let by
//! what its row's `reach` names and what the row opens beside it (`Spec::opens`): a page with
//! Control everything that reaches no further than a page with editing allowed; a device paired
//! to run the show (Buttons) what reaches everyone; a room phone what Control may, of the rows
//! open to room phones; a program paired to read what Control may, of the rows that only read and
//! are open to it; a main desk nothing. An AI assistant only the exact shapes its tools send, of
//! rows that are never the computer's alone, and only rows whose access says what kind of change
//! it is. Every role is asked after Control, so none is ever let do more than Control.
//!
//! Words that are no row ([`resolve`](super::resolve)) are refused to all but the computer: a new
//! command, or a new shape of one, stays closed until its row says who may send it.

use super::catalog::{Access, CATALOG, Param, Reach, Spec};
use super::codes::Code;
use super::resolve::{Parsed, resolve};
use crate::i18n::{quoted, t, tf};
use crate::remote::policy::{AtComputer, Role, Via};

/// Who sends a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Principal {
    /// The computer's own user: `sp`, the window's own keys.
    Computer,
    /// A remote page or a paired device, in its role, come in this way.
    Page { role: Role, via: Via },
    /// An AI assistant, through `sp mcp`.
    Assistant,
}

/// Why a command is refused, to be said in the window's language ([`Refusal::words`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// No words at all.
    Which,
    /// No page may use the command, named by these words.
    Command(String),
    /// Done at the computer only, for this reason.
    AtComputer(AtComputer),
    /// A page is sent each change; it doesn't wait for one.
    Wait,
    /// A name given as more than one word could end in a file: this command's.
    OneWordName(String),
    /// A song given as more than one word could end in a file.
    OneWordSong,
    /// Every song read again: one at a time from a page.
    ReloadAll,
    /// Letting a device show its screen is decided at the computer.
    Mirror,
    /// Reading the saved sign-ins again may have macOS ask at the computer.
    Keychain,
    /// Anonymous reports are turned on or off at the computer.
    Reports,
    Camera,
    /// The app's language is chosen at the computer.
    Language,
    /// A device paired to run the show can't use this command, named by these words.
    Buttons(String),
    /// A room phone can't use this command.
    Room(String),
    /// A room phone may use this command at a Room box alone, and this computer is none.
    RoomAtABox(String),
    /// A room phone doesn't replace all of a song's words while its page has no Undo (the owner,
    /// 24 Dec 2026).
    RoomSongWords,
    /// A program paired to read can't use this command.
    Read(String),
    /// A main desk sends no commands.
    Main,
    /// Only a page signed in with the password sets up outputs: this command.
    Admin(String),
    /// Only a page signed in with the password disconnects a Room box from its main computer, or
    /// lets it follow again: this command.
    RoomAdmin(String),
    /// Not a shape an AI assistant may send.
    Assistant,
}

/// A command refused: its reply's code, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: Code,
    pub why: Why,
}

impl Refusal {
    fn new(code: Code, why: Why) -> Self {
        Refusal { code, why }
    }

    /// Why, in a whole sentence in the window's language, for a page (an assistant's are said by
    /// `mcp::policy`, in its own words).
    pub fn words(&self) -> String {
        // Each said in a `tf` of its own, so that the language tables' check finds its key.
        let named = |name: &str| quoted(name);
        match &self.why {
            Why::Which => t("remote.refused.which", "Which command?").to_owned(),
            Why::Command(name) => {
                tf("remote.refused.command", "The remote page can't use the command {command}.", &[("command", &named(name))])
            }
            Why::AtComputer(what) => what.words().to_owned(),
            Why::Wait => {
                t("remote.refused.wait", "The remote page is sent each change as it happens; it doesn't wait for one.")
                    .to_owned()
            }
            Why::OneWordName(name) => tf(
                "remote.refused.one_word_name",
                "From the remote page, give the name as one word (quoted, spaces and all): {command} “…”",
                &[("command", name)],
            ),
            Why::OneWordSong => t(
                "remote.refused.one_word_song",
                "From the remote page, give the song as one word (quoted, spaces and all): song text “…”",
            )
            .to_owned(),
            Why::ReloadAll => {
                t("remote.refused.reload_all", "From the remote page, name the song to read again: song reload SONG")
                    .to_owned()
            }
            Why::Mirror => t(
                "remote.at_computer.mirror",
                "Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.",
            )
            .to_owned(),
            Why::Keychain => t(
                "remote.at_computer.keychain",
                "Reading the saved sign-ins again is done at the computer, where macOS may ask, not from the remote page.",
            )
            .to_owned(),
            Why::Camera => crate::camera_access::at_computer().to_owned(),
            Why::Reports => t(
                "remote.at_computer.reports",
                "Anonymous reports are turned on or off at the computer, not from the remote page.",
            )
            .to_owned(),
            Why::Language => {
                t("remote.at_computer.language", "The app's language is chosen at the computer, not from the remote page.")
                    .to_owned()
            }
            Why::Buttons(name) => tf(
                "remote.refused.buttons",
                "A device paired to run the show can't use {command}; pair it again with editing allowed.",
                &[("command", &named(name))],
            ),
            Why::Room(name) => tf(
                "remote.refused.room",
                "A phone joined to the room can't use {command}; sign in with the password for that.",
                &[("command", &named(name))],
            ),
            Why::RoomAtABox(name) => tf(
                "remote.refused.room_at_a_box",
                "A phone joined to the room can use {command} at a room's own box only. Here, do it at the computer, or from a page signed in with the password.",
                &[("command", &named(name))],
            ),
            Why::RoomSongWords => t(
                "remote.refused.room_song_words",
                "A phone joined to the room can't replace a song's words yet, because it has no Undo to bring the old ones back. Change them slide by slide, or replace them on a page signed in with the password.",
            )
            .to_owned(),
            Why::Read(name) => tf(
                "remote.refused.read",
                "A device paired to read can't use {command}: it only reads.",
                &[("command", &named(name))],
            ),
            Why::Main => t(
                "remote.refused.main",
                "The main computer attached to this room drives its screens over its own link; it sends no commands.",
            )
            .to_owned(),
            Why::Admin(name) => tf(
                "remote.refused.admin",
                "A paired device or a Stream Deck key can't use {command}: outputs are set up at the computer, or from a page signed in with the password.",
                &[("command", &named(name))],
            ),
            Why::RoomAdmin(name) => tf(
                "remote.refused.room_admin",
                "Only the room's admin can use {command}: at the room's computer, or from its page signed in with the password.",
                &[("command", &named(name))],
            ),
            Why::Assistant => "AI assistants can't use that in SoftPresenter.".to_owned(),
        }
    }
}

/// Whether `who` may send these words: the row they are, or why not. Words that are no row are
/// the computer's only (its handler says what is wrong with them).
pub fn decide(who: Principal, args: &[String]) -> Result<Option<Parsed>, Refusal> {
    match resolve(args) {
        Some(parsed) => allowed(who, parsed.spec, &parsed).map(|()| Some(parsed)),
        None => match who {
            Principal::Computer => Ok(None),
            Principal::Page { role: Role::Main, .. } => Err(Refusal::new(Code::RefusedRole, Why::Main)),
            Principal::Page { .. } => Err(Refusal::new(Code::RefusedHere, no_row(args))),
            Principal::Assistant => Err(Refusal::new(Code::RefusedAssistant, Why::Assistant)),
        },
    }
}

/// The one decision: whether `who` may send `parsed`, a command of the row `spec`.
pub fn allowed(who: Principal, spec: &Spec, parsed: &Parsed) -> Result<(), Refusal> {
    match who {
        Principal::Computer => Ok(()),
        Principal::Assistant => assistant(spec, parsed),
        Principal::Page { role, via } => page(role, via, spec, parsed),
    }
}

/// Whether a row is open to a role, by its row alone (before what its words say).
pub fn row_open(role: Role, spec: &Spec) -> bool {
    let control = matches!(spec.reach, Reach::Everyone | Reach::NotButtons);
    match role {
        Role::Control => control,
        Role::Buttons => spec.reach == Reach::Everyone,
        Role::Room => control && spec.opens.room,
        Role::Read => control && spec.access == Access::Read && spec.opens.read,
        Role::Main => false,
    }
}

fn page(role: Role, via: Via, spec: &Spec, parsed: &Parsed) -> Result<(), Refusal> {
    if role == Role::Main {
        return Err(Refusal::new(Code::RefusedRole, Why::Main));
    }
    // Control's refusal first: no page may.
    control(spec, parsed).map_err(|why| Refusal::new(Code::RefusedHere, why))?;
    let words = &parsed.words;
    let refused = match role {
        Role::Control | Role::Main => None,
        Role::Buttons => {
            // A playlist, a library or a song's slide by its number: a name might be one of the
            // command's own words.
            let by_number = !spec.opens.by_number
                || parsed.rest().first().is_none_or(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            (!(row_open(role, spec) && by_number)).then(|| Why::Buttons(name_for(role, spec, words)))
        }
        Role::Room => {
            // (What it may send to a Room box alone is [`refused_by_room_box`]'s.)
            (!row_open(role, spec)).then(|| match spec.id {
                "song.words" => Why::RoomSongWords,
                _ => Why::Room(name_for(role, spec, words)),
            })
        }
        Role::Read => (!row_open(role, spec)).then(|| Why::Read(words[0].clone())),
    };
    if let Some(why) = refused {
        return Err(Refusal::new(Code::RefusedRole, why));
    }
    // The outputs that send song words and notices off the computer are set up by the admin, and a
    // Room box is disconnected from its main computer by its own.
    if spec.opens.password && via != Via::Password {
        return Err(admins_alone(spec, words));
    }
    Ok(())
}

/// What is asked before the role: at an ordinary computer a command only a Room box leaves to its
/// pages (`Opens::only_at_a_box`) is refused to every page and device alike, as done at the
/// computer, so that nobody is sent to sign in for it. (A main desk is refused every command.)
pub fn only_a_room_boxs(role: Role, room_box: bool, args: &[String]) -> Option<Refusal> {
    let parsed = resolve(args).filter(|parsed| parsed.spec.opens.only_at_a_box && !room_box && role != Role::Main)?;
    Some(computers_alone(parsed.spec, &parsed.words))
}

/// A command that is the computer's own but at a Room box (`Opens::only_at_a_box`), sent to an
/// ordinary computer by a page or a device, whatever its role.
pub fn computers_alone(spec: &Spec, words: &[String]) -> Refusal {
    Refusal::new(Code::RefusedHere, at_computer(spec, words))
}

/// An admin's command (`Opens::password`) from one who didn't sign in with the password.
pub fn admins_alone(spec: &Spec, words: &[String]) -> Refusal {
    let name = words[..2.min(words.len())].join(" ");
    let of_a_room = spec.words[0] == "room" || spec.opens.only_at_a_box;
    let why = if of_a_room { Why::RoomAdmin(name) } else { Why::Admin(name) };
    Refusal::new(Code::RefusedRole, why)
}

/// Whether a row is the admin's alone at a Room box: closed to room phones, and a setting, the
/// screens' setup, a secret, the app itself, or the deleting of something kept. A program paired
/// with the box (`sp remote pair`, with editing allowed or not) and a key of a Stream Deck
/// plugged into it may not send it there, though elsewhere their role may: they count as phones
/// (the owner, 16 Dec 2026), and one could otherwise switch the room's screen off for good.
/// Reading, running the show and making things stay as their role says.
pub fn admins_at_a_room_box(spec: &Spec) -> bool {
    use Access::{Configure, Machine, Remove, Secret, Setup};
    !row_open(Role::Room, spec) && matches!(spec.access, Configure | Machine | Remove | Secret | Setup)
}

/// Of a row open to room phones anywhere, the words they may send to a Room box alone, named: the
/// video of a layer (the Announcements'), and a transition's direction. (A whole row's is
/// `Opens::room_at_a_box`.)
fn at_a_box_by_its_words(parsed: &Parsed) -> Option<String> {
    let (spec, words) = (parsed.spec, &parsed.words);
    if spec.words[0] == "video" {
        let layer = words.iter().position(|w| w.eq_ignore_ascii_case("--layer"))?;
        return Some(words[..=layer].join(" "));
    }
    let transition = matches!(spec.id, "song.transition" | "slide.transition");
    let directed =
        || crate::service_cli::direction_typed(parsed.rest()).map_or(true, |(_, direction)| direction.is_some());
    (transition && directed()).then(|| spec.words.join(" "))
}

/// Why one let by its role and its way in ([`decide`]) may still not send this, for what the
/// computer is: a Room box (`room_box`) keeps to its admin what [`admins_at_a_room_box`] says, and
/// a room phone may send some rows, and some words, to a Room box alone (`Opens::room_at_a_box`,
/// [`at_a_box_by_its_words`]), as every page and device may some (`Opens::only_at_a_box`). What the state of
/// the app adds is `App::refused_at_a_room_box`'s. `None` when it may.
pub fn refused_by_room_box(role: Role, via: Via, room_box: bool, args: &[String]) -> Option<Refusal> {
    let parsed = resolve(args)?;
    let spec = parsed.spec;
    if spec.opens.only_at_a_box && !room_box {
        return Some(computers_alone(spec, &parsed.words));
    }
    let why = match role {
        Role::Room if !room_box => {
            let named =
                if spec.opens.room_at_a_box { Some(spec.words.join(" ")) } else { at_a_box_by_its_words(&parsed) };
            named.map(Why::RoomAtABox)
        }
        Role::Room => None,
        _ => (room_box && via != Via::Password && admins_at_a_room_box(spec))
            .then(|| Why::RoomAdmin(parsed.words[..2.min(parsed.words.len())].join(" "))),
    };
    why.map(|why| Refusal::new(Code::RefusedRole, why))
}

/// Why a page or device may not have done again, by a Redo, what the row `id` does (deleting
/// something put back by Undo): it may not send that command itself. `None` when it may.
pub fn redo_refused(role: Role, via: Via, at_a_room_box: bool, id: &str) -> Option<Refusal> {
    let spec = super::resolve::by_id(id)?;
    let name = spec.words.join(" ");
    let why = match role {
        Role::Room if !row_open(role, spec) => Why::Room(name),
        Role::Buttons if !row_open(role, spec) => Why::Buttons(name),
        Role::Control | Role::Buttons if at_a_room_box && via != Via::Password && admins_at_a_room_box(spec) => {
            Why::RoomAdmin(name)
        }
        _ => return None,
    };
    Some(Refusal::new(Code::RefusedRole, why))
}

/// Whether a page or device in this role may send files to the media bin (`server::upload`): it
/// goes by the row that makes a tile there, as a file sent is one more.
pub fn sends_files(role: Role) -> bool {
    CATALOG.iter().find(|spec| spec.id == "media.input.add").is_some_and(|spec| row_open(role, spec))
}

/// Of a page with Control, what no page may send, and why.
fn control(spec: &Spec, parsed: &Parsed) -> Result<(), Why> {
    let words = &parsed.words;
    if !row_open(Role::Control, spec) {
        return Err(at_computer(spec, words));
    }
    // An output by its id, which names its kind: a files output names a folder on the computer,
    // and any other word where the id goes is refused. Two words are quoted: the third may be an
    // address with a key in it.
    if spec.words[0] == "output" && spec.words.len() == 2 && spec.id != "output.list" {
        let id = words.get(2).map(|w| w.to_lowercase()).unwrap_or_default();
        return match crate::outputs::kind_of_id(&id) {
            Some(crate::outputs::Kind::Osc | crate::outputs::Kind::Webhook) => Ok(()),
            Some(crate::outputs::Kind::Files) => Err(Why::AtComputer(AtComputer::OutputFiles)),
            None => Err(Why::Command(words[..2].join(" "))),
        };
    }
    Ok(())
}

/// Why no page may send a row's command: the computer's reason for it, or the command by name.
fn at_computer(spec: &Spec, words: &[String]) -> Why {
    use AtComputer as At;
    let at = |what| Why::AtComputer(what);
    match spec.id {
        "status.wait" => Why::Wait,
        "menu.choose" => at(At::MenuBar),
        "audio.add" => at(At::AudioTracks),
        "output.add-files" => at(At::OutputFiles),
        "deck.set-picture" => at(At::DeckPicture),
        "media-playlist.follow" => at(At::FollowFolder),
        "bible.install-file" => at(At::BibleFile),
        "library.tidy" | "library.tidy-apply" => at(At::TidyLibrary),
        "song.text-file" => Why::OneWordSong,
        "song.new-file" | "prop.new-picture" => Why::OneWordName(spec.words.join(" ")),
        "slide.web" | "object.add-web" | "object.set-url" => at(At::WebPage),
        "screen.add-ndi" | "screen.set-ndi" => at(At::Ndi),
        "notices.answer-mirror" | "mirror" | "mirror.switch" => Why::Mirror,
        "notices.answer-keychain" => Why::Keychain,
        "notices.answer-reports" => Why::Reports,
        "notices.answer-camera" => Why::Camera,
        "settings.set-language" => Why::Language,
        "settings.set-start-at-login" => at(At::StartAtLogin),
        "song.reload-all" => Why::ReloadAll,
        "value.add" | "value.edit" | "value.remove" => at(At::LiveValues),
        "songbook.remove" => at(At::RemoveSongs),
        "songbook.install" => at(At::DownloadSongs),
        "songs.find" | "songs.find-import" | "songs.find-report" | "songs.find-undo" => at(At::FindSongs),
        "song.import" | "song.import-into" | "song.import-pack" | "song.import-pptx" => at(At::ImportSongs),
        "song.export" => at(At::ExportPack),
        "media.add" => at(At::AddMedia),
        "media.samples" => at(At::Samples),
        id if id.starts_with("backdrop") => at(At::Backdrop),
        id if id.starts_with("source.") => at(At::Sources),
        id if id.starts_with("voxlive.") => at(At::VoxLive),
        id if id.starts_with("canva.") => at(At::Canva),
        id if id.starts_with("catalog.") => at(At::Catalog),
        _ => Why::Command(command_name(words)),
    }
}

/// Words that are no row, by name: the first alone when no page may use any command it starts,
/// else the first two (`song frob`).
fn no_row(args: &[String]) -> Why {
    match args.first().map(|w| w.trim()) {
        None | Some("") => Why::Which,
        Some(_) => Why::Command(command_name(args)),
    }
}

/// A command no page may use, named: its first word when no row it starts is open to a page with
/// Control, else its first two words as typed.
fn command_name(words: &[String]) -> String {
    let first = words[0].to_lowercase();
    let open = CATALOG.iter().any(|spec| spec.words[0] == first && row_open(Role::Control, spec));
    if open { format!("{} {}", words[0], words.get(1).map_or("", String::as_str)) } else { words[0].clone() }
}

/// A command refused to a role, named by its words: the first alone when the role may use no
/// command it starts; up to the word that makes it the row it is, where a row with the same words
/// is open to the role (`voxlive look 1 size=40`, `bible John 3:16 --add`); else the row's words.
fn name_for(role: Role, spec: &Spec, words: &[String]) -> String {
    let first = words[0].to_lowercase();
    if !CATALOG.iter().any(|row| row.words[0] == first && row_open(role, row)) {
        return words[0].clone();
    }
    let sibling = CATALOG.iter().any(|row| row.words == spec.words && row.id != spec.id && row_open(role, row));
    let flag = |w: &String| {
        spec.params.iter().any(|param| matches!(param, Param::Flag { word } if w.eq_ignore_ascii_case(word)))
    };
    let telling = |w: &String| (w.starts_with("--") && w != "--show") || w.contains('=') || flag(w);
    let rest = &words[spec.words.len().min(words.len())..];
    let at = match spec.id {
        "bible.add" => super::resolve::bible_keeps(&rest.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>()),
        _ => rest.iter().position(telling),
    };
    match at {
        Some(at) if sibling => words[..spec.words.len() + at + 1].join(" "),
        _ => words[..spec.words.len().min(words.len())].join(" "),
    }
}

/// What kind of change a row is, for an assistant's switches: none for what an assistant never
/// sends (an edit of something kept, a setting, a secret, the app itself).
pub fn assistant_kind(access: Access) -> Option<crate::mcp::policy::Kind> {
    use crate::mcp::policy::Kind;
    match access {
        Access::Read => Some(Kind::Reads),
        Access::Prepare => Some(Kind::Prepares),
        Access::Remove => Some(Kind::Removes),
        Access::Live => Some(Kind::Live),
        Access::Setup => Some(Kind::SetsUp),
        Access::Edit | Access::Configure | Access::Secret | Access::Machine => None,
    }
}

/// An assistant: only a row that is never the computer's alone, whose access is a kind of change
/// its switches name, in the exact shape its tools send (the number of words, the flags, and a
/// name that is one word, never empty and never a flag), its words as typed.
fn assistant(spec: &Spec, parsed: &Parsed) -> Result<(), Refusal> {
    let refused = || Err(Refusal::new(Code::RefusedAssistant, Why::Assistant));
    if spec.reach == Reach::Computer || assistant_kind(spec.access).is_none() {
        return refused();
    }
    let (args, rev) = crate::control::playlist_order_words(&parsed.typed);
    if rev.is_some_and(|rev| rev.len() != 16 || !rev.bytes().all(|b| b.is_ascii_hexdigit())) {
        return refused();
    }
    // The row's own words exactly as they are written (`output` alone is `output list`).
    if !args.iter().zip(spec.words).all(|(typed, word)| typed == word) {
        return refused();
    }
    if assistant_shape(spec.id, args) { Ok(()) } else { refused() }
}

/// The shapes an assistant's tools send, by row.
fn assistant_shape(id: &str, args: &[String]) -> bool {
    use crate::mcp::policy::LAYERS;
    let word = |at: usize| args.get(at).map(|w| w.as_str()).unwrap_or_default();
    let name = |at: usize| args.get(at).is_some_and(|w| !w.trim().is_empty() && !w.trim_start().starts_with("--"));
    let number = |at: usize| args.get(at).is_some_and(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()));
    let count = args.len();
    // `playlist NAME`, read only when the name isn't one of the words that change one.
    let changes_a_playlist =
        |typed: &str| crate::control::PLAYLIST_CHANGES.contains(&typed.trim().to_lowercase().as_str());
    match id {
        // Reading.
        "status" | "screens" | "songs" | "media" | "messages" | "bibles" | "values" | "sources" | "outputs"
        | "pick" | "show-picked" | "show-all" | "next" | "previous" => count == 1,
        "value.list" | "source.list" => count == 2,
        "output.list" => count == 1 || count == 2,
        "playlists" => count == 1 || (count == 2 && word(1) == "--rev"),
        "ready" => count == 1 || (count == 2 && name(1)),
        "songs.report" => crate::song_report::valid_options(args.get(2..).unwrap_or_default()),
        "job" => count == 2 && number(1),
        "search" => count == 2 && name(1),
        "song.text" | "song.info" | "bible.text" | "bible.search" => count == 3 && name(2),
        // A song's slides, or a playlist item's (whatever the words, `slides` only reads).
        "slides" => count == 2 && name(1) && !word(1).trim().eq_ignore_ascii_case("item"),
        "slides.item" => count == 5 && number(2) && word(3) == "in" && name(4),
        "playlist" => count == 1 || (count == 2 && name(1) && !changes_a_playlist(word(1))),
        "playlist.list" => count == 2,
        // The sound desk as it stands.
        "mixer" => count == 1 || (count == 2 && word(1) == "status"),
        // Making songs and playlists.
        "song.new-words" => count == 5 && name(2) && word(3) == "--words" && name(4),
        "playlist.new" => count == 3 && name(2),
        "playlist.add" => count == 5 && name(2) && word(3) == "to" && name(4),
        "playlist.header" | "playlist.media" | "playlist.placeholder" | "playlist.passage" => {
            count == 5 && name(2) && word(3) == "in" && name(4)
        }
        // A Bible SoftPresenter offers, by its name alone: never a file.
        "bible.install" => count == 3 && crate::bible::offered_named(word(2)).is_some(),
        // Taking an item out of a playlist.
        "playlist.remove" => count == 5 && name(2) && word(3) == "from" && name(4),
        // A screen's name, an NDI output's rate, a DeckLink mode, or switching it off: the
        // settings themselves are checked as the change is asked (`mcp::policy::screen_setup`).
        "screen.set" => crate::mcp::policy::screen_setup(args).is_ok(),
        // A channel's mute, on or off: what the room and the stream hear. Nothing else of the
        // desk is an assistant's.
        "mixer.mute" | "mixer.unmute" => count >= 3 && (2..count).all(name),
        "clear" => count == 2 && LAYERS.contains(&word(1)),
        // The window's own show moves.
        "words.hide" | "words.show" => count == 2,
        "pick.slide" | "pick.step" => count == 2 && (number(1) || matches!(word(1), "next" | "previous")),
        // The video playing, on either layer, and every video's level.
        "video.status" | "video.play" | "video.pause" | "video.restart" | "video.seek" | "video.mute"
        | "video.level" | "video.level-set" => video_shape(args),
        "go" => (count == 2 && name(1)) || (count == 3 && name(1) && number(2)),
        "playlist.go" => {
            (count == 5 && name(2) && word(3) == "in" && name(4))
                || (count == 6 && name(2) && number(3) && word(4) == "in" && name(5))
        }
        // `bible REFERENCE --show`.
        "bible" => count == 3 && name(1) && word(2) == "--show",
        // What a value, or a part of one, holds (`fundraiser.raised`): what the screens show.
        "value.clear" => count == 3 && sp_model::values::parse_path(word(2)).is_ok(),
        "value.set" => count >= 4 && sp_model::values::parse_path(word(2)).is_ok(),
        "message.show" => count == 3 && name(2),
        "message.show-text" => count == 4 && word(2) == "--text" && name(3),
        _ => false,
    }
}

/// `video …` as an assistant may send it: on the media layer or the Announcements', its level
/// and its sound; nothing kept with the item (its loop, its start and end points).
fn video_shape(args: &[String]) -> bool {
    let (words, layer) = match args {
        [rest @ .., flag, layer] if flag == "--layer" => (rest, Some(layer.as_str())),
        all => (all, None),
    };
    if layer.is_some_and(|layer| !matches!(layer, "media" | "announcements")) {
        return false;
    }
    let word = |at: usize| words.get(at).map(String::as_str).unwrap_or_default();
    let seconds =
        |w: &str| !w.is_empty() && w.parse::<f64>().is_ok_and(|seconds| seconds.is_finite() && seconds >= 0.0);
    let level =
        |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()) && w.parse::<u8>().is_ok_and(|l| l <= 100);
    match (word(1), words.len(), layer) {
        ("status" | "play" | "pause" | "restart", 2, _) => true,
        ("seek", 3, _) => seconds(word(2)),
        ("mute", 3, _) => matches!(word(2), "on" | "off"),
        ("level", 2, None) => true,
        ("level", 3, None) => level(word(2)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::catalog::Param;
    use crate::commands::resolve::tests::received;

    const PAGES: [Role; 4] = [Role::Control, Role::Buttons, Role::Room, Role::Read];

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    /// An example as the app receives it, less the secret `sp` reads from its standard input.
    fn example_args(spec: &Spec, example: &str) -> Vec<String> {
        let mut args = received(spec, example);
        if spec.params.iter().any(|param| matches!(param, Param::Secret { .. })) {
            args.pop();
        }
        args
    }

    /// The top of `rights.txt`.
    const RIGHTS_HEAD: &str = "\
# Who may send what: every example of every row of the command catalog, for every sender.
# Made by a test in commands/policy.rs from the decisions themselves; don't edit it by hand. A
# change here is a change to somebody's rights: look at each line, then run that test with
# PC_UPDATE_GOLDEN=1 to write the file again, and name each change in the commit.
#
#   yes   may send it
#   ask   may, after the person's yes
#   here  refused: done at the computer
#   role  refused: this kind of device can't
#   no    refused: not an AI assistant's, or not at this level
#   (any other word is the refusal's code)
#
# computer  the computer's own user      room      a phone joined to the room by its code
# page      signed in with the password  read      a program paired to read
# paired    with editing allowed         main      a main desk attached to a Room box
# deck      a Stream Deck key, editing   prepare   an assistant at Prepare
# buttons   paired to run the show       screens   at Prepare and run the screens
#                                        full      with Full control
# paired-box, deck-box, buttons-box, room-box and read-box: the same, sent to a Room box. The
# others may send there what they may elsewhere.
#
# Not here, as it isn't told by the words: a redo, refused to who may not send what it does again;
# a room phone's undo or redo of a change no such phone made, or its redo of one undone elsewhere;
# a box its main computer drives, where phones and paired programs only watch; the picture's mute
# with NDI on screen; media on the screens, not deleted by a room phone; a theme an audience screen
# draws with as its own; what an operator has open in an editor; two channels linked where a
# camera's rule names one, refused to an assistant; the sound desk's Main LR, outputs
# and groups, which the mixer itself refuses to all but the computer, whatever the row says. Other
# shapes than the examples' may be refused.
#
";

    /// Shapes no example shows, whose rights are their own.
    const MORE_SHAPES: &[(&str, &str)] = &[
        ("output.set", "output set files-1 rate=5"),
        ("video.play", "video play --layer announcements"),
        ("video.loop", "video loop on --layer announcements"),
        ("song.transition", "song transition Hymn push from-left 0.6"),
        ("slide.transition", "slide transition Hymn 2 push left 1"),
        ("song.new-into", "song new Hymn --theme Classic"),
        ("song.new-into", "song new Hymn --blank --template Words"),
        ("song.new-into", "song new Hymn --playlist Sunday"),
    ];

    /// Every example of every row, for every sender: what each decision answers today is kept in
    /// `rights.txt`, so that no change to a row or to a check opens or shuts anything unseen.
    #[test]
    fn who_may_send_every_row_is_as_written() {
        use crate::control::McpCall;
        use crate::mcp::policy::{Switches, decide_at};
        use crate::remote::asks::{asked_of, asks_in_window};
        use crate::remote::policy::refusal_by_coded;
        let refused = |code: Code| match code {
            Code::RefusedHere => "here",
            Code::RefusedRole => "role",
            Code::RefusedAssistant => "no",
            other => other.word(),
        };
        let page = |role: Role, via: Via, room_box: bool, args: &[String]| {
            let no = only_a_room_boxs(role, room_box, args)
                .map(|no| no.code)
                .or_else(|| refusal_by_coded(role, via, args).map(|(code, _)| code))
                .or_else(|| refused_by_room_box(role, via, room_box, args).map(|no| no.code));
            match no {
                Some(code) => refused(code),
                None if asked_of(role) && asks_in_window(args) => "ask",
                None => "yes",
            }
        };
        let assistant = |screens: bool, full: bool, args: &[String]| {
            let switches = Switches { allowed: true, screens };
            let decided = |asked: bool| decide_at(switches, full, args, &McpCall { asked, ..McpCall::default() });
            match (decided(true), decided(false)) {
                (Err((code, ..)), _) => refused(code),
                (Ok(_), Err(_)) => "ask",
                // What can't be undone waits on the window's own question under Full control.
                (Ok(_), Ok(_)) if full && asks_in_window(args) => "ask",
                (Ok(_), Ok(_)) => "yes",
            }
        };
        let names = [
            "computer",
            "page",
            "paired",
            "deck",
            "buttons",
            "room",
            "read",
            "main",
            "paired-box",
            "deck-box",
            "buttons-box",
            "room-box",
            "read-box",
            "prepare",
            "screens",
            "full",
        ];
        let line = |cells: [&str; 16], what: &str| {
            let cells: String = cells.iter().map(|cell| format!("{cell:<12}")).collect();
            format!("{cells}{what}\n")
        };
        let mut made = format!("{RIGHTS_HEAD}{}", line(names, "row: example"));
        for spec in CATALOG {
            let more = MORE_SHAPES.iter().filter(|(id, _)| *id == spec.id).map(|(_, shape)| (*shape, args(shape)));
            let examples = spec.examples.iter().map(|example| (*example, example_args(spec, example)));
            for (example, args) in examples.chain(more) {
                let cells = [
                    if decide(Principal::Computer, &args).is_ok() { "yes" } else { "no" },
                    page(Role::Control, Via::Password, false, &args),
                    page(Role::Control, Via::Paired, false, &args),
                    page(Role::Control, Via::Deck, false, &args),
                    page(Role::Buttons, Via::Paired, false, &args),
                    page(Role::Room, Via::Paired, false, &args),
                    page(Role::Read, Via::Paired, false, &args),
                    page(Role::Main, Via::Paired, false, &args),
                    page(Role::Control, Via::Paired, true, &args),
                    page(Role::Control, Via::Deck, true, &args),
                    page(Role::Buttons, Via::Paired, true, &args),
                    page(Role::Room, Via::Paired, true, &args),
                    page(Role::Read, Via::Paired, true, &args),
                    assistant(false, false, &args),
                    assistant(true, false, &args),
                    assistant(true, true, &args),
                ];
                made.push_str(&line(cells, &format!("{}: {example}", spec.id)));
            }
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/commands/rights.txt");
        if std::env::var_os("PC_UPDATE_GOLDEN").is_some() {
            std::fs::write(path, &made).expect("rights.txt written");
        }
        let kept = std::fs::read_to_string(path).unwrap_or_default().replace("\r\n", "\n");
        let (was, now): (Vec<&str>, Vec<&str>) = (kept.lines().collect(), made.lines().collect());
        let gone: Vec<&&str> = was.iter().filter(|line| !now.contains(line)).collect();
        let new: Vec<&&str> = now.iter().filter(|line| !was.contains(line)).collect();
        assert!(kept == made, "somebody's rights changed ({path}).\nWas:\n{gone:#?}\nNow:\n{new:#?}");
    }

    /// The sound desk and the switcher, whatever `rights.txt` says: every row that changes one, or
    /// what is kept of it (a camera's row moves mics later), is no page's, phone's, deck key's or
    /// lesser assistant's, but for a channel's mute; and what they may be sent, whether they are
    /// connected, and a soft key or a scene, which may change Main LR, belong to the computer.
    #[test]
    fn the_mixer_and_the_switcher_are_moved_only_from_the_computer_or_with_full_control() {
        use crate::commands::resolve::by_id;
        use crate::control::McpCall;
        use crate::mcp::policy::{Switches, decide_at};
        // A rule that opens a microphone when a camera goes on air is the computer's too.
        let computers = ["mixer.connect", "mixer.disconnect", "mixer.allow", "mixer.ceiling-set", "mixer.automation"]
            .into_iter()
            .chain(["mixer.softkey", "mixer.scene", "mixer.follow-set"])
            .chain(["atem.connect", "atem.switch", "atem.disconnect", "atem.allow"]);
        let computers: Vec<&Spec> = computers.map(|id| by_id(id).expect(id)).collect();
        // By the row itself, not only by the list of what no agent may do.
        assert!(computers.iter().all(|spec| spec.reach == Reach::Computer));
        let changes = |spec: &&Spec| matches!(spec.words[0], "mixer" | "atem") && spec.access != Access::Read;
        let mutes = |spec: &&Spec| matches!(spec.id, "mixer.mute" | "mixer.unmute");
        let rows: Vec<&Spec> = CATALOG.iter().filter(changes).filter(|spec| !mutes(spec)).collect();
        assert!(computers.iter().all(|spec| rows.iter().any(|row| row.id == spec.id)) && rows.len() > 20);
        for (spec, example) in rows.iter().flat_map(|spec| spec.examples.iter().map(move |example| (spec, example))) {
            let args = example_args(spec, example);
            for (role, via) in
                PAGES.into_iter().flat_map(|role| [Via::Password, Via::Paired, Via::Deck].map(|via| (role, via)))
            {
                assert!(decide(Principal::Page { role, via }, &args).is_err(), "{example}: {role:?} {via:?}");
            }
            let assistant = |full: bool| {
                let call = McpCall { asked: true, ..McpCall::default() };
                decide_at(Switches { allowed: true, screens: true }, full, &args, &call).is_ok()
            };
            assert!(!assistant(false), "{example}: an assistant below Full control");
            let computers = computers.iter().any(|kept| kept.id == spec.id);
            assert!(!computers || !assistant(true), "{example}: Full control");
        }
    }

    /// No role is ever let do more than Control, and none but the computer any row kept at it.
    #[test]
    fn no_role_is_wider_than_control() {
        for spec in CATALOG {
            let control = row_open(Role::Control, spec);
            for role in [Role::Buttons, Role::Room, Role::Read, Role::Main] {
                assert!(!row_open(role, spec) || control, "{} is open to {role:?} but not to Control", spec.id);
            }
            if spec.reach == Reach::Computer {
                assert!(!control, "{}", spec.id);
            }
            if row_open(Role::Read, spec) {
                assert_eq!(spec.access, Access::Read, "{} is open to Read but changes something", spec.id);
            }
            assert!(!spec.opens.room || control, "{} is open to room phones but not to Control", spec.id);
            assert!(
                !spec.opens.read || spec.access == Access::Read,
                "{} is opened to Read but changes something",
                spec.id
            );
        }
    }

    /// The admin's rows (a password sign-in's alone) are the outputs that send song words and
    /// notices off the computer, and Buttons takes a name by number only where a name might be
    /// one of the command's own words.
    #[test]
    fn the_rows_that_ask_more_than_a_role_are_these() {
        let password: Vec<&str> = CATALOG.iter().filter(|spec| spec.opens.password).map(|spec| spec.id).collect();
        assert_eq!(
            password,
            [
                "output.add-osc",
                "output.add-webhook",
                "output.set",
                "output.remove",
                "output.pause",
                "output.resume",
                "output.test",
                "room.main",
                "room.main-disconnect",
                "room.main-connect",
                "mirror",
                "mirror.switch"
            ]
        );
        let by_number: Vec<&str> = CATALOG.iter().filter(|spec| spec.opens.by_number).map(|spec| spec.id).collect();
        assert_eq!(by_number, ["playlist", "library", "slide"]);
    }

    /// Every example of every row: the computer may send it; a page may only when its row is open
    /// to its role; an assistant never one kept at the computer.
    #[test]
    fn every_example_is_decided_by_its_row() {
        let mut checked = 0;
        for spec in CATALOG {
            for example in spec.examples {
                let args = example_args(spec, example);
                assert!(decide(Principal::Computer, &args).is_ok(), "{}: “{example}”", spec.id);
                for role in PAGES {
                    if !row_open(role, spec) {
                        let refused = decide(Principal::Page { role, via: Via::Password }, &args);
                        assert!(refused.is_err(), "{}: “{example}” is open to {role:?}", spec.id);
                    }
                }
                let main = decide(Principal::Page { role: Role::Main, via: Via::Password }, &args);
                assert_eq!(main.map(|_| ()), Err(Refusal::new(Code::RefusedRole, Why::Main)), "{}", spec.id);
                if spec.reach == Reach::Computer || assistant_kind(spec.access).is_none() {
                    let refused = decide(Principal::Assistant, &args).map(|_| ());
                    assert_eq!(refused, Err(Refusal::new(Code::RefusedAssistant, Why::Assistant)), "{}", spec.id);
                }
                checked += 1;
            }
        }
        assert!(checked > 550, "only {checked} examples");
    }

    /// Words that are no row: the computer's handler says what is wrong with them; every page
    /// is refused them as done at the computer only, a main desk as it is every command, and an
    /// assistant as any shape its tools don't send.
    #[test]
    fn words_that_are_no_row_are_the_computers() {
        for line in ["frobnicate", "song frobnicate", "next frobnicate", "clear everything", "songbook"] {
            let args = args(line);
            assert!(decide(Principal::Computer, &args).is_ok_and(|parsed| parsed.is_none()), "{line}");
            for role in PAGES {
                let refused = decide(Principal::Page { role, via: Via::Paired }, &args).map(|_| ());
                assert_eq!(refused.map_err(|refused| refused.code), Err(Code::RefusedHere), "{line}: {role:?}");
            }
            let main = decide(Principal::Page { role: Role::Main, via: Via::Password }, &args).map(|_| ());
            assert_eq!(main, Err(Refusal::new(Code::RefusedRole, Why::Main)), "{line}");
            let assistant = decide(Principal::Assistant, &args).map(|_| ());
            assert_eq!(assistant, Err(Refusal::new(Code::RefusedAssistant, Why::Assistant)), "{line}");
        }
        assert_eq!(
            decide(Principal::Page { role: Role::Control, via: Via::Password }, &[]).unwrap_err().why,
            Why::Which
        );
    }

    /// Where the old lists and the catalog disagreed, the stricter answer: each of these is
    /// refused to the role named, though the role sends others of the same command.
    #[test]
    fn where_the_lists_and_the_rows_disagreed_the_stricter_answer_holds() {
        let page = |role| Principal::Page { role, via: Via::Password };
        let refused = |who, line: &str| decide(who, &args(line)).is_err();
        // Control: the backdrop and TimelyChurch's reading and choices are set up at the computer.
        for line in [
            "backdrop",
            "timelychurch",
            "timelychurch newer",
            "timelychurch services",
            "timelychurch use-newer Hymn",
            "timelychurch keep-mine Hymn",
        ] {
            assert!(refused(page(Role::Control), line), "{line}: Control");
        }
        // Every page: words that are no row's (a word after a command that takes none, `--json`
        // too; yes or no for a switch's on or off; a `slide WORD …` that is no change's row, which
        // a program paired to read never takes for reading a slide).
        for line in [
            "playlists --json",
            "screens --json",
            "audience yes",
            "continuous no",
            "next foo",
            "songbook",
            "slide zzz text Hymn 2 x",
            "slide Hymn",
        ] {
            for role in [Role::Control, Role::Buttons, Role::Room, Role::Read] {
                assert!(refused(page(role), line), "{line}: {role:?}");
            }
            assert!(!refused(Principal::Computer, line), "{line}: the computer");
        }
        assert!(!refused(page(Role::Read), "slide Hymn 2"), "reading a slide");
        // Buttons: the Bible page's settings, a media playlist's items, the song reports, the
        // video's state and the slide style's keys are read by Control.
        for line in [
            "bible books",
            "bible language",
            "bible options",
            "bible rows",
            "bible view",
            "media-playlist items Walk-in",
            "songs report",
            "ready",
            "ready Sunday",
            "video status",
            "slide style keys",
        ] {
            assert!(refused(page(Role::Buttons), line), "{line}: Buttons");
            assert!(!refused(page(Role::Control), line), "{line}: Control");
        }
        // Room phones: what they prepare at a Room box alone (the owner, 24 Dec 2026).
        for line in [
            "song new Hymn --theme Classic",
            "song new Hymn --blank --template Words",
            "song new Hymn --playlist Sunday",
            "song new Hymn --blank",
            "slide add Hymn --blank",
            "slide add Hymn --media Walk-in",
            "song transition Hymn push from-left 0.6",
            "slide transition Hymn 2 push left 1",
            "song loop Hymn on",
            "song steps Hymn at-once",
            "audio playlist use Walk-in",
            "audio playlist rename Walk-in to Before",
            "audio track move Prelude to 1",
            "audio track rename Prelude to Organ",
        ] {
            let at = |room_box| refused_by_room_box(Role::Room, Via::Paired, room_box, &args(line));
            assert!(!refused(page(Role::Room), line) && at(true).is_none(), "{line}: a phone at a Room box");
            let elsewhere = at(false).unwrap_or_else(|| panic!("{line}: a phone at an ordinary computer"));
            assert!(matches!(elsewhere.why, Why::RoomAtABox(_)) && elsewhere.code == Code::RefusedRole, "{line}");
            assert!(refused(page(Role::Buttons), line), "{line}: Buttons");
        }
        // What has no direction, names no layer, or only makes a song, stays a room phone's anywhere.
        for line in
            ["song transition Hymn fade 1", "slide transition Hymn 2 push", "video play", "song new Hymn", "show-all"]
        {
            let elsewhere = refused_by_room_box(Role::Room, Via::Paired, false, &args(line));
            assert!(!refused(page(Role::Room), line) && elsewhere.is_none(), "{line}");
        }
        // And what they never send, of each screen's state.
        for line in ["screens", "displays", "decklink"] {
            assert!(refused(page(Role::Room), line), "{line}: Room");
            assert!(!refused(page(Role::Control), line), "{line}: Control");
        }
        // Assistants: an NDI output renamed, and the shapes kept at the computer.
        for line in ["screen set Main output=ndi:Stream", "ndi status", "song import hymns.txt --playlist Sunday"] {
            assert!(refused(Principal::Assistant, line), "{line}: assistants");
        }
        assert!(!refused(Principal::Assistant, "screen set Main name=Stream"));
        // What an assistant read before, it reads still.
        for line in ["playlist list", "playlist Sunday", "playlist 2", "playlists --rev", "output", "output list"] {
            assert!(!refused(Principal::Assistant, line), "{line}: assistants");
        }
    }

    /// What the owner decided on 24 Dec 2026 and what stayed as it was, for a phone at a Room box
    /// and the programs paired with one: the phone links what a slide shows to a live value, and
    /// adds a camera; it reads no list of values, sets none, and never replaces a song's words; a
    /// program paired with the box, or a deck's key, deletes nothing there but media and sets
    /// nothing up.
    #[test]
    fn the_owners_seven_answers_hold_at_a_room_box() {
        let at_the_box = |role: Role, via: Via, line: &str| {
            let args = args(line);
            decide(Principal::Page { role, via }, &args).err().or_else(|| refused_by_room_box(role, via, true, &args))
        };
        let phone = |line: &str| at_the_box(Role::Room, Via::Paired, line).map(|refused| refused.why);
        for line in [
            "slide link Hymn 1 Total show-when fundraiser.raised",
            "media input add STREAM-PC",
            "words hide",
            "pick 3",
            "video level 40",
            "video pause --layer announcements",
            "media delete 2 --yes",
        ] {
            assert_eq!(phone(line), None, "{line}");
        }
        for line in ["value list", "value set score 3", "show-picked", "mixer mute 1", "audio track remove Prelude"] {
            assert!(matches!(phone(line), Some(Why::Room(_))), "{line}: {:?}", phone(line));
        }
        assert_eq!(phone("song words Hymn New"), Some(Why::RoomSongWords));
        for (role, via) in [(Role::Control, Via::Paired), (Role::Control, Via::Deck), (Role::Buttons, Via::Paired)] {
            for line in ["song delete Hymn --yes", "slide delete Hymn 1", "settings set continuous=on", "theme main X"]
            {
                assert!(at_the_box(role, via, line).is_some(), "{line}: {role:?} {via:?}");
            }
        }
        assert_eq!(at_the_box(Role::Control, Via::Paired, "media delete 2 --yes"), None);
    }

    /// AirPlay's switch: at a Room box its admin's page may use it, and no phone, paired program,
    /// deck key or assistant; at an ordinary computer no page at all. Whether each device is asked
    /// about, and the name, stay at the computer everywhere.
    #[test]
    fn airplay_is_switched_by_a_room_boxs_admin_alone() {
        let refused = |role: Role, via: Via, room_box: bool, line: &str| {
            let args = args(line);
            only_a_room_boxs(role, room_box, &args)
                .or_else(|| decide(Principal::Page { role, via }, &args).err())
                .or_else(|| refused_by_room_box(role, via, room_box, &args))
                .map(|refused| refused.why)
        };
        for line in ["mirror", "mirror status", "mirror on", "mirror off"] {
            assert_eq!(refused(Role::Control, Via::Password, true, line), None, "{line}: the admin at a box");
            for via in [Via::Paired, Via::Deck] {
                let why = refused(Role::Control, via, true, line);
                assert!(matches!(why, Some(Why::RoomAdmin(_))), "{line}: {via:?}, {why:?}");
            }
            for role in [Role::Buttons, Role::Room, Role::Read, Role::Main] {
                assert!(refused(role, Via::Paired, true, line).is_some(), "{line}: {role:?}");
            }
            // Elsewhere nobody is pointed to the password's page, which is refused it too.
            for role in [Role::Control, Role::Buttons, Role::Room, Role::Read] {
                for via in [Via::Password, Via::Paired, Via::Deck] {
                    assert_eq!(refused(role, via, false, line), Some(Why::Mirror), "{line}: {role:?} {via:?}");
                }
            }
            assert!(decide(Principal::Assistant, &args(line)).is_err(), "{line}: an assistant");
        }
        for line in ["mirror ask off", "mirror ask on", "mirror name Hall", "mirror allow", "mirror stop"] {
            assert!(refused(Role::Control, Via::Password, true, line).is_some(), "{line}: at the box itself");
        }
    }

    /// Forms of one command: the rows of the same words, those that read and those that change apart
    /// (a change may be narrower than reading), and `X list` with the plural that lists the same.
    fn forms() -> Vec<(&'static Spec, &'static Spec)> {
        let first = |spec: &Spec| {
            let same = |other: &&Spec| {
                other.words == spec.words && (other.access == Access::Read) == (spec.access == Access::Read)
            };
            CATALOG.iter().find(same).expect("itself at least")
        };
        let of_same_words = CATALOG.iter().map(|spec| (first(spec), spec)).filter(|(first, spec)| first.id != spec.id);
        let lists = CATALOG.iter().filter_map(|spec| {
            let [name, "list"] = spec.words else { return None };
            let plurals = [format!("{name}s"), format!("{}ies", name.trim_end_matches('y')), (*name).to_owned()];
            let bare = plurals.iter().find_map(|plural| CATALOG.iter().find(|row| row.words == [plural.as_str()]))?;
            Some((bare, spec))
        });
        of_same_words.chain(lists).collect()
    }

    /// Two forms of one command may be sent by the same people, unless the reason they aren't is
    /// written here. So a form added later (`on|off`, `list`, a flag) isn't closed, or opened, to
    /// somebody by an oversight.
    #[test]
    fn the_forms_of_a_command_have_the_same_rights_or_a_reason() {
        const FILE: &str = "it takes a file, or a page's address, of the computer's";
        const SETTING: &str = "it answers for this computer, or sets it up";
        const AT_A_BOX: &str = "the owner's decision of 24 Dec 2026: a room phone's at a Room box alone";
        const REASONS: &[(&str, &str)] = &[
            ("status.wait", "a wait holds a place on the app's main thread; a page is sent each change"),
            ("message.show-text", "its words are kept, as Quick message: no button's to write"),
            ("value.list", "the owner's decision: a room phone reads the values through `values` alone"),
            ("source.test-address", "it reads any address or file it is given"),
            ("prop.new-picture", FILE),
            ("media-playlist.follow-off", "following a folder is the computer's; stopping it takes no folder"),
            ("deck.set-picture", FILE),
            ("mixer.follow-off", "taking a camera out of the rule opens no microphone; setting one is a person's"),
            ("bible.add", "it adds to a playlist: no button's"),
            ("bible.install-file", FILE),
            ("song.new-file", FILE),
            ("song.new-blank", AT_A_BOX),
            ("song.new-into", AT_A_BOX),
            ("song.arrangement.delete", "a room phone deletes nothing kept"),
            ("song.reload-all", "every song at once: from a page, one song at a time"),
            ("slide.add-blank", AT_A_BOX),
            ("slide.add-media", AT_A_BOX),
            ("slide.web-off", "a web page is put on a slide at the computer; taking it off opens none"),
            ("object.add-web", FILE),
            ("object.set-url", FILE),
            ("screen.add-ndi", "NDI outputs are set up at the computer"),
            ("screen.set-ndi", "NDI outputs are set up at the computer"),
            ("settings.set-language", "the language of the whole app, the person's own window too"),
            ("settings.set-start-at-login", SETTING),
            (
                "notices.answer-mirror",
                "the computer answers for itself, and at a Room box, where nobody sits, its pages do",
            ),
            ("notices.answer-keychain", SETTING),
            ("notices.answer-camera", SETTING),
            ("notices.answer-reports", SETTING),
            ("notices.answer-agent", "an assistant's question is the person's to answer"),
            ("notices.answer-copies", "as `media copy`: a room phone adds media, but doesn't fill the computer's disk"),
        ];
        let rights =
            |spec: &Spec| (spec.reach, spec.opens.room, spec.opens.room_at_a_box, spec.opens.read, spec.opens.password);
        let forms = forms();
        assert!(forms.iter().any(|(bare, form)| (bare.id, form.id) == ("values", "value.list")), "lists are looked at");
        let differ: Vec<&str> =
            forms.iter().filter(|(bare, form)| rights(bare) != rights(form)).map(|(_, form)| form.id).collect();
        let unsaid: Vec<&&str> = differ.iter().filter(|id| !REASONS.iter().any(|(said, _)| said == *id)).collect();
        assert!(unsaid.is_empty(), "give each the rights of its command's first form, or say why not: {unsaid:?}");
        let stale: Vec<&str> = REASONS.iter().map(|(id, _)| *id).filter(|id| !differ.contains(id)).collect();
        assert!(stale.is_empty(), "these have the same rights now: {stale:?}");
        // What a changing form lets a sender do, the form that reads tells them.
        for reads in CATALOG.iter().filter(|spec| spec.access == Access::Read) {
            for changes in CATALOG.iter().filter(|spec| spec.words == reads.words && spec.access != Access::Read) {
                for role in [Role::Control, Role::Buttons, Role::Room] {
                    assert!(!row_open(role, changes) || row_open(role, reads), "{}: {role:?}", changes.id);
                }
            }
        }
    }
}
