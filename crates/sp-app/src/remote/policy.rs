//! Which commands a remote page may send. The page sends the same commands `sp` does, through
//! the same handler (`control.rs`), but `sp` is the computer's own user, who could change the
//! app's files anyway, and the page is anyone on the church's network who knows the password.
//! So the page runs the show, and nothing that reaches the computer's files, the services'
//! keys, the menu bar or Remote Control itself.
//!
//! Who may send what is decided in one place, from each command's row of the catalog
//! (`commands::policy::allowed`): its `reach`, and what it opens beside it to room phones, to
//! programs paired to read and to the admin alone. Words that are no row are refused, so a new
//! command, or a new shape of one, stays closed to every page until its row says otherwise. The
//! shapes that name a file or folder, take a key, or wait on the main thread are rows of their
//! own, told apart by their words alone: never by looking at the disk, which would tell the page
//! what is there. This module keeps the roles, the parts of the state each is sent, and the
//! functions the server calls, each asking that decision.
//!
//! A refusal is said in the window's language, as everything the app says to the page is.

use serde::{Deserialize, Serialize};

use crate::i18n::t;

/// What a signed-in page, or a paired device, may do (`commands::policy::row_open`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Runs the show: everything `sp` can do but the refused shapes below.
    #[default]
    Control,
    /// Runs the show and keeps nothing: what Control may do, less every shape that makes,
    /// deletes, renames, moves, edits or sets something kept: the rows that reach everyone.
    Buttons,
    /// A room phone: runs the presentation as Control does, less settings, deleting what is kept
    /// on the box, and quitting, restarting or updating the app: the rows open to room phones.
    Room,
    /// A main desk attached to this box (`sp remote pair --main`): it drives the screens over its
    /// own link, `/api/room`, and nothing else. Refused every command, and let in nowhere else
    /// (the server takes its token on `/api/room` only).
    Main,
    /// A program that only reads (`sp remote pair --read`): an overlay, a dashboard, a
    /// confidence screen. It reads the state, the events and the pictures, and sends only the
    /// commands that read, of those Control may send: the rows open to it.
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

/// The part of the state called `name` as a page or program in this role is sent it. A room
/// phone is sent each screen's name, kind and whether it is shown, and whether the audience and
/// stage screens are on and identifying: never what a screen is doing, how it goes out or what
/// is wrong with it, which are for the people who set the computer up ([`ROOM_WITHHELD_PARTS`]).
/// Every other part, and every other role, as it is.
pub fn part_for(role: Role, name: &str, value: std::sync::Arc<str>) -> std::sync::Arc<str> {
    if role != Role::Room || name != "screens" {
        return value;
    }
    let Ok(full) = serde_json::from_str::<serde_json::Value>(&value) else { return std::sync::Arc::from("{}") };
    let keep = |from: &serde_json::Value, keys: &[&str]| -> serde_json::Value {
        keys.iter().filter_map(|key| from.get(key).map(|value| ((*key).to_owned(), value.clone()))).collect()
    };
    let screens: Vec<serde_json::Value> = full
        .get("screens")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().map(|screen| keep(screen, &["name", "kind", "shown", "on"])).collect())
        .unwrap_or_default();
    let mut narrow = keep(&full, &["audience_on", "stage_on", "identify"]);
    narrow["screens"] = serde_json::Value::Array(screens);
    std::sync::Arc::from(narrow.to_string())
}

/// Whether a page or program in this role is sent the event called `name`. A screen's health (how
/// its output is doing, and what is wrong with it) is how each screen goes out, which a room
/// phone is never sent ([`ROOM_WITHHELD_PARTS`]).
pub fn event_open(role: Role, name: &str) -> bool {
    !(role == Role::Room && name == "screen.health")
}

/// Why a page in this role may not send this command, in words to show it; `None` when it may.
/// (Whether it came in signed in with the password is [`admin_refusal`]'s.)
pub fn refusal(role: Role, args: &[String]) -> Option<String> {
    decision(role, Via::Password, args).err().map(|refused| refused.words())
}

/// The kind of refusal `refusal` gives these words, for its reply's code: `refused_here` when no
/// page may send them (done at the computer only), else `refused_role` (this device's role
/// can't). Asked only once `refusal` has refused.
pub fn refusal_code(role: Role, args: &[String]) -> crate::commands::codes::Code {
    decision(role, Via::Password, args).err().map_or(crate::commands::codes::Code::RefusedRole, |refused| refused.code)
}

/// Why a command may not be sent by one who came in `via` this way, though its role may send it:
/// the admin's commands, which set up, change, try, pause, resume or take away an output (OSC and
/// webhooks send song words and notices off the computer, and a files output is the computer's
/// alone already), are a password sign-in's only. `None` when it may.
pub fn admin_refusal(via: Via, args: &[String]) -> Option<String> {
    let parsed = crate::commands::resolve::resolve(args)?;
    (parsed.spec.opens.password && via != Via::Password)
        .then(|| crate::commands::policy::admins_alone(parsed.spec, &parsed.words).words())
}

/// A change to a theme that an audience screen draws with as its own, refused as that screen's
/// setup, with its reply's code (`App::refused_at_a_room_box`).
pub fn refused_as_a_screens_setup(role: Role, args: &[String]) -> (crate::commands::codes::Code, String) {
    use crate::commands::policy::Why;
    let name = args[..2.min(args.len())].join(" ");
    let why = if role == Role::Room { Why::Room(name) } else { Why::RoomAdmin(name) };
    let refused = crate::commands::policy::Refusal { code: crate::commands::codes::Code::RefusedRole, why };
    (refused.code, refused.words())
}

/// Why a page or device in this role, come in `via` this way, may not send this command
/// ([`refusal`], then [`admin_refusal`]), with its reply's code: [`refusal_code`] for a role's
/// refusal, `refused_role` for an admin's command from a paired device or a deck key. `None`
/// when it may.
pub fn refusal_by_coded(role: Role, via: Via, args: &[String]) -> Option<(crate::commands::codes::Code, String)> {
    if let Some(why) = refusal(role, args) {
        return Some((refusal_code(role, args), why));
    }
    admin_refusal(via, args).map(|why| (crate::commands::codes::Code::RefusedRole, why))
}

/// [`refusal_by_coded`], for what this computer is: what only a Room box leaves to its pages is
/// refused first at any other (`commands::policy::only_a_room_boxs`).
pub fn refusal_here(
    role: Role,
    via: Via,
    room_box: bool,
    args: &[String],
) -> Option<(crate::commands::codes::Code, String)> {
    crate::commands::policy::only_a_room_boxs(role, room_box, args)
        .map(|refused| (refused.code, refused.words()))
        .or_else(|| refusal_by_coded(role, via, args))
}

/// The one decision (`commands::policy::decide`), for a page in this role come in this way.
fn decision(role: Role, via: Via, args: &[String]) -> Result<(), crate::commands::policy::Refusal> {
    crate::commands::policy::decide(crate::commands::policy::Principal::Page { role, via }, args).map(|_| ())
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
    (role == Role::Buttons && ndi_on_screen && mutes).then(|| {
        crate::commands::policy::Refusal {
            code: crate::commands::codes::Code::RefusedRole,
            why: crate::commands::policy::Why::Buttons(args[..2].join(" ")),
        }
        .words()
    })
}

/// A command's words as its handler goes on to read them (`commands::resolve::carried_out`).
pub(super) fn as_carried_out(args: &[String]) -> Vec<String> {
    crate::commands::resolve::carried_out(args)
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
    StartAtLogin,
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
            AtComputer::StartAtLogin => t(
                "remote.at_computer.start_at_login",
                "Starting SoftPresenter with the computer is set at the computer, not from the remote page.",
            ),
        }
    }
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
        for part in ["live", "now", "screens", "playlist", "passages", "timers"] {
            assert!(part_open(Role::Room, part), "{part}");
        }
    }

    /// A room phone is sent each screen's name, kind and whether it is shown and on, and whether
    /// the audience and stage screens are on and identifying: never what a screen is doing, how
    /// it goes out or what is wrong with it. Every other role, and every other part, as it is.
    #[test]
    fn a_room_phone_is_sent_the_screens_without_how_each_goes_out() {
        let full = serde_json::json!({
            "screens": [{"name": "Main", "kind": "audience", "shown": true, "on": true, "doing": "On NDI · Stream",
                "output": {"type": "ndi", "name": "Stream"}, "tone": "trouble", "key_trouble": "no fill", "display": "LG"}],
            "audience_on": true, "stage_on": false, "identify": false, "outputs": ["ndi"],
        })
        .to_string();
        let narrow: serde_json::Value =
            serde_json::from_str(&part_for(Role::Room, "screens", std::sync::Arc::from(full.as_str()))).unwrap();
        assert_eq!(
            narrow,
            serde_json::json!({
                "screens": [{"name": "Main", "kind": "audience", "shown": true, "on": true}],
                "audience_on": true, "stage_on": false, "identify": false,
            })
        );
        for role in [Role::Control, Role::Buttons, Role::Read, Role::Main] {
            assert_eq!(&*part_for(role, "screens", std::sync::Arc::from(full.as_str())), full, "{role:?}");
        }
        assert_eq!(&*part_for(Role::Room, "now", std::sync::Arc::from(full.as_str())), full, "other parts");
        // A part that isn't what it should be gives a room phone nothing of it.
        assert_eq!(&*part_for(Role::Room, "screens", std::sync::Arc::from("not json")), "{}");
    }

    /// A screen's health is never sent to a room phone; every other event is, and every role
    /// but a room phone's is sent a screen's health.
    #[test]
    fn a_room_phone_alone_is_never_sent_a_screens_health() {
        assert!(!event_open(Role::Room, "screen.health"));
        for name in ["slide.changed", "timer.done", "screen.added", "video.ended"] {
            assert!(event_open(Role::Room, name), "{name}");
        }
        for role in [Role::Control, Role::Buttons, Role::Read, Role::Main] {
            assert!(event_open(role, "screen.health"), "{role:?}");
        }
    }

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    /// What the remote page sends (`remoteSend` in page/app.js and the prototype's remote.js):
    /// each a row a page signed in with the password may send, and a room phone too, whose page
    /// is the same less Settings. Words that are no row are refused, so the page's own words must
    /// stay rows.
    #[test]
    fn the_remote_pages_own_commands_are_rows() {
        let rev = "00ff00ff00ff00ff";
        let sent = [
            &["next"][..],
            &["previous"],
            &["next", "--aim", "item-uid"],
            &["previous", "--aim", "3", "--rev", rev],
            &["next", "--going-on"],
            &["previous", "--going-on"],
            &["next", "--aim", "item-uid", "--going-on"],
            &["previous", "--aim", "item-uid", "--going-on"],
            &["go", "1", "2"],
            &["go", "Amazing Grace", "2"],
            &["go", "--aim", "item-uid", "2"],
            &["go", "--aim", "item-uid", "#5e3ef509-315c-4805-bd8c-66638fb8308c"],
            &["go", "song-uid", "#5e3ef509-315c-4805-bd8c-66638fb8308c"],
            &["go", "--aim", "3", "--rev", rev, "2"],
            &["clear", "all"],
            &["clear", "media"],
            &["clear", "slide"],
            &["clear", "messages"],
            &["songs"],
            &["slides", "item", "2"],
            &["slides", "song-uid"],
            &["slides", "3"],
            &["library", "Hymns"],
            &["playlist", "open", "Sunday"],
            &["playlist", "open", "2", "--rev", rev],
            &["audio"],
            &["audio", "pause"],
            &["audio", "play", "Prelude"],
            &["audio", "next"],
            &["audio", "previous"],
            &["audio", "crossfade", "3"],
            &["audio", "mute", "on"],
            &["audio", "seek", "+15"],
            &["audio", "seek", "83"],
            &["audio", "volume", "80"],
            &["audio", "through", "on"],
            &["audio", "shuffle", "off"],
            &["audio", "loop", "on"],
            &["message", "hide"],
            &["message", "show", "Welcome"],
            &["message", "show", "--text", "Welcome all"],
            &["stage", "message", "Two minutes"],
            &["stage", "message", "clear"],
            &["timer", "start", "Countdown"],
            &["timer", "stop", "Countdown"],
            &["timer", "reset", "Countdown"],
            &["video", "play"],
            &["video", "pause"],
            &["video", "restart"],
            &["video", "seek", "30"],
            &["video", "mute", "on"],
            &["video", "loop", "on"],
            &["video", "loop", "off"],
            &["video", "end", "loop"],
            &["video", "ends-at", "here"],
            &["video", "ends-at", "reset"],
            &["video", "starts-at", "here"],
            &["video", "starts-at", "reset"],
            &["version", "use", "Offering", "--keep"],
            &["version", "off"],
            &["audience", "off"],
            &["stage", "on"],
            &["identify", "on"],
            &["continuous", "on"],
            &["test", "off"],
            &["test", "bars"],
            &["groups"],
            &["macro", "run", "Start"],
            &["media-playlist", "play", "Loop"],
            &["media", "show", "2"],
            &["prop", "show", "Logo"],
            &["prop", "hide", "Logo"],
            &["notices", "answer", "3", "outside:reload"],
            &["notices", "clear"],
            &["notices", "seen"],
            &["announce", "song-uid"],
            &["announce", "media", "media-uid"],
            &["version", "keep", "on"],
            &["version", "keep", "off"],
            // The playlists, arranged from the page
            &["playlist", "new", "Friday Evening"],
            &["playlist", "rename", "Friday Evening", "to", "Friday at 7"],
            &["playlist", "rename", "4", "to", "Friday at 7", "--rev", rev],
            &["playlist", "add", "song-uid", "at", "3"],
            &["playlist", "add", "song-uid", "to", "Friday Evening"],
            &["playlist", "header", "Worship", "at", "3"],
            &["playlist", "placeholder", "Sermon slides", "in", "Friday Evening"],
            &["playlist", "media", "media-uid", "at", "3"],
            &["playlist", "media-playlist", "list-uid", "at", "3"],
            &["playlist", "move", "item-uid", "to", "2"],
            &["playlist", "move", "#item-uid", "#other-uid", "to", "2"],
            &["playlist", "fill", "item-uid", "with", "song-uid"],
            &["playlist", "fill", "item-uid", "with", "media", "media-uid"],
            &["playlist", "remove", "item-uid"],
        ];
        let owned = |line: &[&str]| line.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
        for line in sent {
            assert_eq!(refusal(Role::Control, &owned(line)), None, "{line:?}");
            assert_eq!(refusal(Role::Room, &owned(line)), None, "{line:?} for a room phone");
        }
        // Deleting a playlist: a page signed in with the password only, so a room phone isn't offered it.
        for line in [&["playlist", "delete", "Friday Evening"][..], &["playlist", "delete", "4", "--rev", rev]] {
            assert_eq!(refusal(Role::Control, &owned(line)), None, "{line:?}");
            assert!(refusal(Role::Room, &owned(line)).is_some(), "{line:?} for a room phone");
        }
    }

    /// What the page offers only when the app says it is a Room box (`you.room_box`): the admin may
    /// send it anywhere, and a room phone at the box. Elsewhere a room phone is refused all but
    /// what its row gives it at any computer.
    #[test]
    fn the_remote_pages_commands_for_a_room_box_are_a_room_phones_there() {
        use crate::commands::policy::{Why, refused_by_room_box};
        let at_a_box_alone = [
            &["video", "level"][..],
            &["video", "level", "80"],
            &["song", "new", "Morning Song", "--blank"],
            &["song", "new", "Morning Song", "--words", "Wake up", "--theme", "theme-uid"],
            &["song", "new", "Morning Song", "--words", "Wake up", "--playlist", "Sunday", "at", "2"],
            &["song", "loop", "song-uid", "on"],
            &["song", "loop", "song-uid", "off"],
            &["song", "steps", "song-uid", "at-once"],
            &["song", "steps", "song-uid", "as-made"],
        ];
        let anywhere = [
            &["song", "new", "Morning Song", "--words", "Wake up"][..],
            &["song", "info", "song-uid"],
            &["song", "info", "song-uid", "author=John Newton", "ccli=22025"],
            &["song", "theme", "song-uid", "main"],
            &["song", "theme", "song-uid", "theme-uid"],
            &["song", "transition", "song-uid", "fade", "0.7"],
            &["song", "transition", "song-uid", "none"],
            &["library", "add", "song-uid", "to", "Hymns"],
            &["audio", "playlists"],
            &["audio", "playlist", "new", "Walk-in"],
            &["themes", "--ids"],
        ];
        let lines = at_a_box_alone.map(|line| (line, true)).into_iter().chain(anywhere.map(|line| (line, false)));
        for (line, box_alone) in lines {
            let sent = line.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
            let at = |role, via, room_box| refused_by_room_box(role, via, room_box, &sent);
            assert_eq!(refusal(Role::Control, &sent), None, "{line:?}");
            assert_eq!(refusal(Role::Room, &sent), None, "{line:?} for a room phone");
            for room_box in [true, false] {
                assert_eq!(at(Role::Control, Via::Password, room_box), None, "{line:?} with the password");
            }
            assert_eq!(at(Role::Room, Via::Paired, true), None, "{line:?} for a phone at a Room box");
            let elsewhere = at(Role::Room, Via::Paired, false).map(|refused| refused.why);
            if box_alone {
                assert!(matches!(elsewhere, Some(Why::RoomAtABox(_))), "{line:?} at another computer: {elsewhere:?}");
            } else {
                assert_eq!(elsewhere, None, "{line:?} for a phone at another computer");
            }
        }
    }

    /// What the Companion module sends, as a device paired to run the show (its controller.ts
    /// and main.ts): the slides, a layer cleared, the sound desk's readout and its mutes, and the
    /// live values.
    #[test]
    fn the_companion_modules_commands_are_a_paired_devices() {
        let sent = [
            "next",
            "previous",
            "clear all",
            "clear slide",
            "clear media",
            "clear props",
            "clear messages",
            "clear audio",
            "clear announcements",
            "mixer status",
            "mixer mute 3",
            "mixer mute 1 2 16",
            "mixer unmute 3",
            "mixer unmute 1 2",
            "value set fundraiser.raised 15200",
            r#"value set-many {"fundraiser.raised":15200}"#,
            "value clear Offering",
            "value next needs",
            "value prev needs",
            "value current needs 3",
        ];
        for line in sent {
            assert_eq!(refusal_by(Role::Buttons, Via::Paired, &words(line)), None, "{line}");
        }
        // A value's text is sent as one word, spaces and all.
        let text = ["value", "set", "Offering", "Twenty pounds, given today"].map(str::to_owned);
        assert_eq!(refusal_by(Role::Buttons, Via::Paired, &text), None);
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
        "bible John 3:16 --show --expect PSA.22.1-22.6/syn:synodal,kjv:english/breaks,verse",
        "media-playlist follow Loop off",
        "slide web Amazing 2 off",
        "screen add audience Front on display Projector",
        "screen set Front output=window",
        "song reload Amazing",
        "settings set continuous=on",
        "settings set end_mark=on",
        "settings set end_look_size=120 church_languages=ru,en",
        "song loop Amazing on",
        "song steps Amazing at-once",
        "media next",
        "voxlive show 1",
        "notices",
        "notices seen",
        "notices clear",
        "notices answer 3 outside:reload",
        "notices answer 3 mirror:allow",
        "notices answer 3 MIRROR:deny",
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
        "notices answer 3 camera:settings",
        "notices answer 3 camera:restart",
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
        "notices answer 3 reports:keep",
        "notices answer 3 Reports:off",
        "reports",
        "reports off",
        "reports show",
        "settings set continuous=on LANGUAGE=en",
        "settings set start_at_login=on",
        "settings set continuous=on START_AT_LOGIN=off",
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

    /// Every command `control.rs` dispatches has a row (or is another word for one), so who may
    /// send it is its row's to say.
    #[test]
    fn every_command_the_app_knows_has_a_row() {
        for word in commands_the_app_knows() {
            let row = crate::commands::catalog::CATALOG.iter().any(|spec| spec.words[0] == word);
            assert!(row || crate::commands::resolve::is_alias(&word), "{word} has no row");
        }
    }

    /// A video input found on the network is added from a page that runs the show (Control) and
    /// from a room phone, never from a device paired for buttons; an AI assistant's list is its
    /// own (`mcp::policy`), and doesn't have it.
    #[test]
    fn video_inputs_are_added_from_control_and_room_only() {
        for line in ["media input add STREAM-PC (Camera 1)", "media input add in0123456789abcdef"] {
            let args = words(line);
            assert_eq!(refusal(Role::Control, &args), None, "{line}");
            assert_eq!(refusal(Role::Room, &args), None, "{line}");
            assert!(refusal(Role::Buttons, &args).is_some(), "{line}");
        }
    }

    /// At a Room box, the admin signed in with the password may read the main computer paired
    /// with it and disconnect the box from it, or let it follow again (owner, 16 Dec); a room
    /// phone and a program paired to run the show may not. Attaching, letting go of and taking
    /// boxes, and detaching them, are done at the main computer, never from a page.
    #[test]
    fn only_the_admins_page_disconnects_a_room_from_its_main() {
        for line in ["room main", "room main disconnect", "room main connect"] {
            let args = words(line);
            assert_eq!(refusal(Role::Control, &args), None, "{line}");
            assert!(refusal(Role::Room, &args).is_some(), "{line}");
            assert!(refusal(Role::Buttons, &args).is_some(), "{line}");
            assert!(refusal(Role::Main, &args).is_some(), "{line}");
        }
        for line in [
            "room",
            "room list",
            "room attach 192.168.1.50:443 --code 482913 --check 3FA2-0B1C-9D4E-77AA",
            "room release Hall",
            "room take Hall",
            "room detach Hall",
        ] {
            assert!(refusal(Role::Control, &words(line)).is_some(), "{line}");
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

    /// A device paired to run the show (Companion, a Stream Deck: the Buttons role) sets a
    /// picture value to a web address, as a page signed in with the password does. The fetch
    /// keeps its own guards whoever set it: never this computer or its local network, and its
    /// size and time limits (`pictures::remote`). A phone joined by the room's code sets no value.
    #[test]
    fn a_paired_device_may_set_a_picture_value_to_a_web_address() {
        let lines = [
            "value set speaker https://example.org/ann.jpg",
            "value set testimonial.photo http://example.org/faces/bob.png",
            r#"value set-many {"testimonial.photo":"https://example.org/cy.jpg","speaker":"https://example.org/d.jpg"}"#,
            "value set needs.current.photo https://example.org/needs/1.jpg",
        ];
        for line in lines {
            for role in [Role::Buttons, Role::Control] {
                assert_eq!(refusal(role, &words(line)), None, "{line} for {role:?}");
            }
            assert!(refusal(Role::Room, &words(line)).is_some(), "{line} for Room");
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
        for asked in [
            "songs find",
            "songs find --in /tmp",
            "songs find --import 1",
            "songs find --report",
            "songs find --undo",
            "songs FIND",
        ] {
            let refused = refusal(Role::Control, &words(asked));
            assert_eq!(refused.as_deref(), Some(AtComputer::FindSongs.words()), "{asked}");
        }
    }

    /// A command, or a shape of one, that is no row of the catalog, so a new one is looked at before a page can use it: refused to
    /// every page, as done at the computer only.
    #[test]
    fn words_that_are_no_row_are_refused_to_every_page() {
        for line in [
            "frobnicate",
            "song frobnicate X",
            "media frobnicate",
            "playlists frobnicate X --yes",
            "next frobnicate",
            "clear everything",
            "test frobnicate",
            "view frobnicate",
            "audience frobnicate",
            "timers frobnicate",
            "outputs frobnicate",
            "songbook",
        ] {
            for role in [Role::Control, Role::Buttons, Role::Room, Role::Read] {
                let coded = refusal_by_coded(role, Via::Password, &words(line)).map(|(code, _)| code);
                assert_eq!(coded, Some(Code::RefusedHere), "{line}: {role:?}");
            }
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
    /// the show, and to a room phone at a Room box alone (the owner, 24 Dec 2026). Enter
    /// (`show-picked`) is a room phone's nowhere.
    #[test]
    fn the_windows_show_moves_go_to_control_and_buttons_and_to_a_room_phone_at_a_room_box_alone() {
        use crate::commands::policy::{Principal, Why, decide, refused_by_room_box};
        let moves = [
            "words hide",
            "words show",
            "WORDS Hide",
            "pick",
            "pick 3",
            "pick next",
            "pick previous",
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
            assert_eq!(refusal(Role::Room, &words(line)), None, "{line} for a room phone");
            let at = |room_box| refused_by_room_box(Role::Room, Via::Paired, room_box, &words(line));
            assert_eq!(at(true), None, "{line} for a phone at a Room box");
            let elsewhere = at(false).unwrap_or_else(|| panic!("{line} is open to a phone at an ordinary computer"));
            assert!(matches!(elsewhere.why, Why::RoomAtABox(_)), "{line}: {elsewhere:?}");
        }
        // Refused by its row, before where the phone is joined is asked.
        let enter = words("show-picked");
        assert_eq!(refusal(Role::Control, &enter), None);
        assert_eq!(refusal(Role::Buttons, &enter), None);
        let refused = decide(Principal::Page { role: Role::Room, via: Via::Paired }, &enter).err();
        assert!(matches!(refused.map(|refused| refused.why), Some(Why::Room(_))), "at a Room box or not");
        // Show All moves only the slide that is up, so it goes wherever Next does.
        for (role, via) in [(Role::Control, Via::Paired), (Role::Buttons, Via::Paired), (Role::Room, Via::Paired)] {
            for (line, given) in [("next", true), ("show-all", true), ("show-all now", false)] {
                assert_eq!(refusal(role, &words(line)).is_none(), given, "{line} for {role:?}");
            }
            assert!(refused_by_room_box(role, via, false, &words("show-all")).is_none(), "{role:?} at any computer");
        }
        for role in [Role::Read, Role::Main] {
            let same = ["next", "show-all"].map(|line| refusal(role, &words(line)).is_some());
            assert_eq!(same, [true, true], "{role:?}");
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
    /// tiles, and so does a room phone (owner, 16 Dec: what the presentation needs, but its list
    /// is of what comes over the network); a device paired to run the show only lists them; a
    /// program paired to read gets none of it.
    #[test]
    fn the_video_inputs_are_listed_by_control_room_and_buttons_and_changed_by_the_first_two() {
        let changes = [
            "media input add 2",
            "media input set Camera to \"STREAM-PC (Camera 2)\"",
            "media input rename Camera to Pulpit",
            "media input mute Pulpit on",
        ];
        for line in changes {
            assert_eq!(refusal(Role::Control, &words(line)), None, "{line}");
            assert!(refusal(Role::Buttons, &words(line)).is_some(), "{line} for a paired device");
            assert_eq!(refusal(Role::Room, &words(line)), None, "{line} for a room phone");
            assert!(refusal(Role::Read, &words(line)).is_some(), "{line} for a program paired to read");
        }
        assert_eq!(refusal(Role::Control, &words("inputs")), None);
        assert_eq!(refusal(Role::Buttons, &words("inputs")), None, "a paired device lists them");
        assert_eq!(refusal(Role::Room, &words("inputs")), None, "a room phone does");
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
            "atem audio",
            "atem audio 7 on",
            "atem allow audio",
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
        "show-all",
        "previous --aim 3 --rev r",
        "go \"River Song\" 2",
        "playlist go 3 2",
        "playlist open 1",
        "playlist open 1 --rev 0123456789abcdef",
        "group chorus",
        "clear all",
        "clear media",
        "bible John 3:16 --show",
        "bible John 3:16 --show --expect PSA.22.1-22.6/syn:synodal,kjv:english/breaks,verse",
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
        "media input add Camera 1",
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
        "prop link P Raised fields",
        "theme link Main Lyrics Bar fill fundraiser.raised",
        "timer new T countdown 5",
        "timer delete T",
        "theme duplicate Christmas",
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
        "bible John 3:16 --expect PSA.22.1-22.6/syn:synodal,kjv:english/breaks,verse",
        "bible John 3:16 --show --expect PSA.22.1-22.6/syn:synodal,kjv:english/breaks,verse --add",
        "bible John 3:16 --show --expect --add",
        "bible John 3:16 --show --expect --add to Sunday",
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
        // Named up to the option that keeps something, not up to the mark, which only refuses.
        let kept = english("bible John --show --expect M --add").unwrap_or_default();
        assert!(kept.contains("\u{201c}bible John --show --expect M --add\u{201d}"), "{kept}");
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
        for line in ["playlist Sunday", "slide Amazing 1", "library Hymns", "playlist 2a"] {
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
        ] {
            assert!(buttons(line).is_some(), "{line} should be refused to Buttons");
        }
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

    /// `bible`'s own words are read from its handler: each is a row's (a word after `bible` that
    /// is none of them is a passage to look up, open to Buttons), so a new one is looked at
    /// before then.
    #[test]
    fn bibles_own_words_are_rows() {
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
        assert!(known.len() > 5, "{known:?}");
        for word in known {
            let row = crate::commands::catalog::CATALOG
                .iter()
                .any(|spec| spec.words.len() > 1 && spec.words[0] == "bible" && spec.words[1] == word);
            assert!(row, "bible {word} has no row");
        }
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

    /// The commands open to Buttons whose rows take any words after them have what their handlers
    /// tell apart pinned here from the source: the one arm of `control` that takes each, and
    /// the words compared by that arm and by each function it hands the words to. Words a row on
    /// plan and apply fits (`go`, `select`, `hotkey`) are told apart by its plan instead
    /// (`commands::show`), which is pinned too, with what it hands them to; the arm then takes
    /// only the words no such row fits (`go --aim`, and words the command doesn't take, which it
    /// refuses with how it is used). A shape added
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
        for (word, _) in arms {
            let open = crate::commands::catalog::CATALOG
                .iter()
                .any(|spec| spec.words[0] == word && crate::commands::policy::row_open(Role::Buttons, spec));
            assert!(open, "{word} is pinned here, but no row of it is open to Buttons");
        }
        let mut unpinned = Vec::new();
        for (word, pinned) in arms {
            let found = control_arms(control, word);
            if found != [pinned] {
                unpinned.push(format!("control's arms for {word}: {found:#?}"));
            }
        }
        // The rows whose plans are pinned below (`commands::show`, its `RUN` named `SHOW` in the
        // catalog): their words go there, not to `control`'s arm.
        let catalog = include_str!("../commands/catalog.rs");
        for id in ["go", "select", "hotkey"] {
            let from = catalog.find(&format!("row(\"{id}\", ")).unwrap_or_else(|| panic!("the row {id}"));
            let row = &catalog[from + 4..];
            let row = &row[..row.find("row(").unwrap_or(row.len())];
            if !row.contains(".runs(&SHOW)") {
                unpinned.push(format!("{id} is no longer planned by commands::show"));
            }
        }
        let sources = [
            ("control.rs", control),
            ("show.rs", include_str!("../commands/show.rs")),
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
            ("control.rs", "aimed_slide", &[]),
            ("control.rs", "slide_named", &[]),
            ("control.rs", "ctl_go", &[]),
            ("control.rs", "go_words", &[]),
            ("control.rs", "go_slide", &[]),
            ("show.rs", "go_plan", &[]),
            ("show.rs", "select_plan", &[]),
            ("show.rs", "hotkey_plan", &[]),
            ("control.rs", "ctl_select", &[]),
            ("control.rs", "ctl_announce", &["--from", "--slide", "media", "media-playlist", "stop"]),
            ("control.rs", "announce_from_slide", &[]),
            ("control.rs", "announce_from_item", &["media-playlist"]),
            ("control.rs", "media_playlist_named", &[]),
            ("control.rs", "find_media", &[]),
            ("control.rs", "find_song", &[]),
            ("control.rs", "find_song_as_is", &[]),
            ("show_cli.rs", "ctl_group", &[]),
            ("show_cli.rs", "group_words", &["in"]),
            ("show_cli.rs", "ctl_hotkey", &[]),
            ("show_cli.rs", "hotkey_slide", &[]),
            ("service_cli.rs", "ctl_search", &[]),
            // How many songs are listed.
            ("service_cli.rs", "search_limit", &["--limit"]),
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
        "bible John 3:16 --show --expect PSA.22.1-22.6/syn:synodal,kjv:english/breaks,verse",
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
        "inputs",
        "media input add STREAM-PC (Camera 1)",
        "media delete 2 --yes",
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
        "slide text Amazing 1 Hello",
        "slide style Amazing 1 weight=bold",
        "playlist new Y",
        "playlist add X",
        "playlist remove 2",
        "bible rows",
        "bible options",
        "playlist move 1 to 2",
        "bible John 3:16 --add to Sunday",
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
        "media set 2 loop=on",
        "media move 2 to 1",
        "media-playlist new Loop",
        "audio playlist new Walk-in",
        "stage frame L 1 x=1",
        // Editing what is shown, as the editors do (the owner, 20 Dec 2026): objects, builds,
        // props, a theme's templates, stage layouts and a message's look; none deleted.
        "object add slide Amazing 1 text Welcome",
        "object set prop Logo Bar fill=#c00000",
        "object duplicate template Classic Lyrics Logo",
        "object order prop Logo Bar front",
        "object rename stage Band 3 Clock",
        "object hide prop Logo Bar",
        "object lock template Classic Lyrics Logo off",
        "object build prop P Sun in dissolve",
        "theme template add Classic",
        "theme template duplicate Classic Lyrics",
        "theme template duplicate Classic Lyrics to Offering",
        "theme template rename Classic Lyrics to Words",
        "theme template move Classic Lyrics up",
        "stage layout new",
        "stage layout duplicate Lyrics as Band",
        "stage layout rename Lyrics to Words",
        "stage layout move Band 1",
        "prop rename Logo to Welcome",
        "prop duplicate Logo",
        "prop move Logo up",
        "prop set Logo clears=off",
        "prop set Logo picture=Welcome.png",
        "message set N look=lower_third",
        "message set N text=hi look=box",
        "catalog add ru:song~1a2b",
        "catalog use-newer Amazing",
        "notices seen",
        "notices clear",
        "notices answer 3 outside:reload",
        "notices answer 3 mirror:allow",
        "notices answer 3 MIRROR:deny",
        "undo",
        "redo",
    ];

    /// What stays with the admin, though Control may send it: settings of any kind, the screens'
    /// setup, deleting what is kept on the box, and what the owner kept from room phones. Said in
    /// Room's words.
    const ROOM_ADMIN: &[&str] = &[
        // Deleting what is kept, and the Bible page's settings and a folder followed (18 and 23
        // Dec 2026): taking an item out of a list, and media, stay a room phone's.
        "playlist delete Y --yes",
        "media-playlist delete Loop --yes",
        "audio playlist delete Walk-in",
        "slide delete Amazing 1",
        "song arrangement Amazing delete Short",
        "version remove Offering from Main",
        "bible rows KJV RST",
        "bible options verses=off",
        "bible view slides",
        "bible books lists",
        "media-playlist follow Loop off",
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
        "bible remove KJV --yes",
        "theme delete Christmas --yes",
        "library delete Hymns",
        "prop delete Logo",
        "prop link Fundraiser Raised fields",
        "prop link Fundraiser Bar fill fundraiser.raised / fundraiser.goal",
        "theme link Evening Lyrics Total show-when fundraiser.raised",
        "message delete Parking",
        "timer delete Sermon",
        "macro delete Opening",
        "audio track remove Prelude",
        "canva stop",
        "theme template delete Classic Lyrics in Offering",
        "stage layout delete Band",
    ];

    /// What stays with the admin and no page may send: in Control's words, to Room as to any page.
    const ROOM_ADMIN_NO_PAGE_MAY: &[&str] = &[
        "settings reset",
        "settings set language=es",
        "settings set continuous=on LANGUAGE=en",
        "settings set start_at_login=on",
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
        "mirror ask off",
        "mcp connect desktop",
        "reports off",
        "screen set Front output=ndi:Church",
        "library tidy --apply",
        "songbook remove pv3300 --yes",
        "catalog remove ru --yes",
        "menu Quit",
        "menu Check for Updates…",
        "update",
        "update check",
    ];

    /// The rows open to Control that a room phone may not send, by id: settings, deleting what
    /// is kept on the box, the window's Enter, the sound desk, a Stream Deck, the show keys, live
    /// values (a prop or a theme linked to one among them), how each screen goes out, and all of a
    /// song's words replaced. Editing objects, props, a theme's templates and stage layouts is a
    /// room phone's (the owner, 20 Dec 2026), and at a Room box so are the window's other show
    /// moves and all it takes to prepare (24 Dec 2026). Pinned, so a row
    /// closed or opened to room phones is a decision made here.
    const ROOM_CLOSED: &[&str] = &[
        "screens",
        "ready",
        "show-picked",
        "stage.layout-delete",
        "media.copy",
        "timer.delete",
        "value.list",
        "value.set",
        "value.set-many",
        "value.clear",
        "value.next",
        "value.prev",
        "value.current",
        "output.add-osc",
        "output.add-webhook",
        "output.set",
        "output.remove",
        "output.pause",
        "output.resume",
        "output.test",
        "message.delete",
        "prop.delete",
        "prop.link",
        "macro.delete",
        "macro.startup",
        "audio.playlist.delete",
        "audio.track.remove",
        "media-playlist.follow-off",
        "media-playlist.delete",
        "voxlive.look-set",
        "canva.stop",
        "canva.divider",
        "mixer",
        "mixer.mute",
        "mixer.unmute",
        "deck",
        "deck.page",
        "deck.set",
        "deck.clear",
        "deck.clear-all",
        "deck.brightness",
        "bible.rows-set",
        "bible.options-set",
        "bible.view-set",
        "bible.books-set",
        "bible.language",
        "bible.language-set",
        "bible.remove",
        "song.delete",
        "playlist.delete",
        "library.delete",
        "song.words",
        "song.arrangement.delete",
        "theme.main",
        "theme.delete",
        "theme.template-delete",
        "theme.link",
        "version.remove",
        "slide.delete",
        "object.delete",
        "displays",
        "decklink",
        "screen.add",
        "screen.set",
        "screen.voxlive",
        "screen.delete",
        "settings.set",
        "keys",
        "keys.set",
        "keys.add",
        "keys.remove",
        "keys.reset",
        "keys.layout",
        "keys.click",
        "notices.answer-copies",
        "room.main",
        "room.main-disconnect",
        "room.main-connect",
        "mirror",
        "mirror.switch",
    ];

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

    /// The rows open to a device paired to run the show that a room phone lost when room phones
    /// were kept narrow: how each screen goes out (the screens, the displays, the DeckLink
    /// outputs).
    const BUTTONS_NOT_ROOM: &[&str] = &["screens", "displays", "decklink"];

    /// Room is never let do more than Control (what Control refuses, Room refuses in Control's
    /// own words), and of every line here, it is wider than Buttons: what a device paired to run
    /// the show may send, a room phone may too, but [`BUTTONS_NOT_ROOM`].
    #[test]
    fn room_is_never_more_than_control_and_wider_than_buttons() {
        for id in BUTTONS_NOT_ROOM {
            let spec = crate::commands::resolve::by_id(id).unwrap();
            assert!(crate::commands::policy::row_open(Role::Buttons, spec), "{id}");
            assert!(!crate::commands::policy::row_open(Role::Room, spec), "{id}");
        }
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
            // How each screen goes out is a device paired to run the show's and not a room
            // phone's ([`BUTTONS_NOT_ROOM`]).
            let row = crate::commands::resolve::resolve(&words(line)).map(|parsed| parsed.spec.id);
            if buttons(line).is_none() && !row.is_some_and(|id| BUTTONS_NOT_ROOM.contains(&id)) {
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
        "show-all",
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
        // At a box, only its admin's page tells it to follow its main computer or not, or to receive
        // AirPlay, however a paired program's role reads.
        for line in ["room main", "room main disconnect", "room main connect", "mirror on", "mirror off"] {
            assert_eq!(refusal_by(Role::Control, Via::Password, &words(line)), None, "{line}");
            for via in [Via::Paired, Via::Deck] {
                assert!(refusal_by(Role::Control, via, &words(line)).is_some(), "{line}: {via:?}");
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

    /// At a room's box, a program paired to control the show or a Stream Deck's key is no admin:
    /// what a room phone may not send and changes how the room is set up, or deletes, is refused
    /// to it there, as the room's admin's. What runs the show and prepares it stays theirs.
    #[test]
    fn at_a_room_box_setting_up_and_deleting_is_the_admins_alone() {
        use crate::commands::policy::{admins_at_a_room_box, refused_by_room_box, row_open};
        let refusal_at_a_room_box = |args: &[String]| refused_by_room_box(Role::Control, Via::Paired, true, args);
        use crate::i18n::{Language, with_language};
        for line in [
            "screen set Front name=Hall",
            "screen add audience Front on display Projector",
            "screen delete Front --yes",
            "settings set continuous=on",
            "theme main Christmas",
            "song delete X --yes",
            "library delete Hymns",
            "room main disconnect",
            "room main connect",
            "mirror on",
        ] {
            let refused = refusal_at_a_room_box(&words(line)).unwrap_or_else(|| panic!("{line} is the admin's"));
            let said = with_language(Language::English, || refused.words());
            assert_eq!(refused.code, Code::RefusedRole, "{line}");
            assert!(said.starts_with("Only the room's admin can use \u{201c}"), "{line}: {said}");
        }
        for line in [
            "next",
            "status",
            "clear all",
            "stage off",
            "audience off",
            "playlist new Evening",
            "song new X",
            "media delete 2 --yes",
            "media input add Camera 1",
            "value set Raised 5",
        ] {
            assert_eq!(refusal_at_a_room_box(&words(line)), None, "{line}");
        }
        // Never what a room phone may send.
        for spec in crate::commands::catalog::CATALOG {
            assert!(!(admins_at_a_room_box(spec) && row_open(Role::Room, spec)), "{}", spec.id);
        }
    }

    /// Of everything that deletes something, takes it out of a list, or changes a choice kept
    /// between runs, a room phone may do these alone: delete media, and take an item out of a
    /// list (the owner: no settings, and no other deletes of what is kept). And answer a device
    /// that asks to show its screen: nobody sits at a box. A new row of these
    /// kinds opened to room phones fails here until it is decided.
    #[test]
    fn a_room_phone_deletes_media_and_takes_things_out_of_lists_alone() {
        use crate::commands::catalog::{Access, CATALOG};
        const MAY: [&str; 5] =
            ["media.delete", "media-playlist.remove", "playlist.remove", "library.remove", "notices.answer-mirror"];
        let open: Vec<&str> = CATALOG
            .iter()
            .filter(|spec| matches!(spec.access, Access::Remove | Access::Configure))
            .filter(|spec| crate::commands::policy::row_open(Role::Room, spec))
            .map(|spec| spec.id)
            .collect();
        assert_eq!(
            open.iter().collect::<std::collections::BTreeSet<_>>(),
            MAY.iter().collect::<std::collections::BTreeSet<_>>()
        );
    }

    /// A Redo that deletes again what Undo put back is refused to whoever may not delete it: a
    /// room phone, and at a Room box a program paired with it; never to the box's admin.
    #[test]
    fn a_redo_deletes_only_what_its_sender_may_delete() {
        use crate::commands::policy::{Why, redo_refused};
        let why = |role, via, at_a_box, id| redo_refused(role, via, at_a_box, id).map(|refused| refused.why);
        for id in ["prop.delete", "timer.delete", "macro.delete", "playlist.delete", "slide.delete", "object.delete"] {
            assert!(matches!(why(Role::Room, Via::Paired, true, id), Some(Why::Room(_))), "{id}");
            assert!(matches!(why(Role::Control, Via::Paired, true, id), Some(Why::RoomAdmin(_))), "{id}");
            assert_eq!(why(Role::Control, Via::Paired, false, id), None, "{id}");
            assert_eq!(why(Role::Control, Via::Password, true, id), None, "{id}");
        }
        for id in ["playlist.remove", "media-playlist.remove"] {
            assert_eq!(why(Role::Room, Via::Paired, true, id), None, "{id}");
        }
    }

    /// Files are sent (`POST /api/media/upload`) by whoever may add to the media bin: a page with
    /// Control and a room phone.
    #[test]
    fn files_are_sent_by_control_and_room_alone() {
        use crate::commands::policy::sends_files;
        assert!(sends_files(Role::Control) && sends_files(Role::Room));
        assert!(!sends_files(Role::Buttons) && !sends_files(Role::Read) && !sends_files(Role::Main));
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

    /// The rows closed to room phones are those [`ROOM_CLOSED`] names, and Room refuses each of
    /// their examples as a room phone's.
    #[test]
    fn the_rows_closed_to_room_phones_are_pinned() {
        use crate::commands::catalog::CATALOG;
        use crate::commands::policy::row_open;
        let closed: Vec<&str> = CATALOG
            .iter()
            .filter(|spec| row_open(Role::Control, spec) && !row_open(Role::Room, spec))
            .map(|spec| spec.id)
            .collect();
        assert_eq!(closed, ROOM_CLOSED, "the rows closed to room phones");
        for spec in CATALOG.iter().filter(|spec| ROOM_CLOSED.contains(&spec.id)) {
            for example in spec.examples {
                let refused = refusal_code(Role::Room, &crate::commands::resolve::tests::received(spec, example));
                assert_eq!(refused, Code::RefusedRole, "{}: “{example}”", spec.id);
                assert!(room(example).is_some(), "{}: “{example}”", spec.id);
            }
        }
        // All of a song's words: why, and what to do instead (the owner, 24 Dec 2026).
        use crate::i18n::{Language, with_language};
        let said = with_language(Language::English, || room("song words Amazing x")).unwrap_or_default();
        assert!(said.contains("no Undo") && said.contains("slide by slide"), "{said}");
        for language in [Language::Spanish, Language::Russian, Language::Ukrainian, Language::German] {
            assert_ne!(with_language(language, || room("song words Amazing x")).as_deref(), Some(said.as_str()));
        }
        // What a room phone had stays: a transition with no direction, a song with its words.
        for line in [
            "song transition Hymn fade 1",
            "slide transition Hymn 2 none",
            "audio pause",
            "audio pause on",
            "song new Hymn",
        ] {
            assert_eq!(room(line), None, "{line}");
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
