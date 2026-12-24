//! What the check says: each fault as one plain line with what to do, in the app's language, and
//! a code that never changes for the command line and pages.

use crate::i18n::{quoted, t, tf, tk, tn};

/// How much a fault matters. The worse one first: the lines are listed in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// It will go wrong in the service.
    Fix,
    /// It may be meant so, or only looks bad.
    Look,
}

impl Level {
    pub fn word(self) -> &'static str {
        match self {
            Level::Fix => "fix",
            Level::Look => "look",
        }
    }
}

/// What was found wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    NoScreens,
    AudienceOff,
    StageOff,
    /// A screen that can't show, by its name and [`crate::screens::Health`]'s reason.
    Screen {
        name: String,
        reason: &'static str,
    },
    RoomNotConnected {
        name: String,
    },
    /// Something is on the screens already: what, in the words the updater's key uses.
    StillOn {
        what: String,
    },
    TestPattern,
    Identify,
    NoSound,
    SoundMuted {
        output: Option<String>,
    },
    SoundDown {
        output: Option<String>,
    },
    AppSoundOff,
    VideoSoundOff,
    PlaylistEmpty,
    SongGone {
        name: String,
    },
    MediaGone {
        name: String,
    },
    ListGone {
        name: String,
    },
    ListEmpty {
        name: String,
    },
    NothingToShow {
        name: String,
    },
    PlaceLeft {
        name: String,
    },
    /// A slide of this song starts something that was deleted.
    StartsGone {
        name: String,
    },
    BibleGone {
        name: String,
        bible: String,
    },
    PassageNotMade {
        name: String,
        why: String,
    },
    FileMissing {
        name: String,
    },
    FileBroken {
        name: String,
    },
    FileInCloud {
        name: String,
    },
    /// With the whole line the video check says of it.
    VideoCantPlay {
        name: String,
        said: String,
    },
    /// The video plays, but not as it should (slow for this computer, or with no sound).
    VideoPoor {
        name: String,
        said: String,
    },
    InputGone {
        name: String,
    },
    WordsTooLong {
        name: String,
        slides: Vec<usize>,
    },
    DiskFull {
        free: String,
    },
    DiskLow {
        free: String,
    },
    CantSave {
        why: String,
    },
    NotSaved,
    Notices {
        count: u64,
    },
    DeskOff,
    SwitcherOff,
}

impl Fault {
    pub fn code(&self) -> &'static str {
        match self {
            Fault::NoScreens => "no_screens",
            Fault::AudienceOff => "audience_off",
            Fault::StageOff => "stage_off",
            Fault::Screen { .. } => "screen",
            Fault::RoomNotConnected { .. } => "room_not_connected",
            Fault::StillOn { .. } => "still_on_screen",
            Fault::TestPattern => "test_pattern",
            Fault::Identify => "identify",
            Fault::NoSound => "no_sound_output",
            Fault::SoundMuted { .. } => "sound_muted",
            Fault::SoundDown { .. } => "sound_down",
            Fault::AppSoundOff => "app_sound_off",
            Fault::VideoSoundOff => "video_sound_off",
            Fault::PlaylistEmpty => "playlist_empty",
            Fault::SongGone { .. } => "song_gone",
            Fault::MediaGone { .. } => "media_gone",
            Fault::ListGone { .. } => "media_playlist_gone",
            Fault::ListEmpty { .. } => "media_playlist_empty",
            Fault::NothingToShow { .. } => "nothing_to_show",
            Fault::PlaceLeft { .. } => "placeholder_empty",
            Fault::StartsGone { .. } => "action_gone",
            Fault::BibleGone { .. } => "bible_gone",
            Fault::PassageNotMade { .. } => "passage_not_made",
            Fault::FileMissing { .. } => "file_missing",
            Fault::FileBroken { .. } => "file_unreadable",
            Fault::FileInCloud { .. } => "file_in_cloud",
            Fault::VideoCantPlay { .. } => "video_cant_play",
            Fault::VideoPoor { .. } => "video_poor",
            Fault::InputGone { .. } => "input_gone",
            Fault::WordsTooLong { .. } => "words_dont_fit",
            Fault::DiskFull { .. } => "disk_full",
            Fault::DiskLow { .. } => "disk_low",
            Fault::CantSave { .. } => "cant_save",
            Fault::NotSaved => "not_saved",
            Fault::Notices { .. } => "notices",
            Fault::DeskOff => "sound_desk_off",
            Fault::SwitcherOff => "switcher_off",
        }
    }

    pub fn level(&self) -> Level {
        match self {
            Fault::Screen { reason: "switched_off" | "no_output" | "sending_black", .. }
            | Fault::StageOff
            | Fault::StillOn { .. }
            | Fault::NothingToShow { .. }
            | Fault::PlaceLeft { .. }
            | Fault::StartsGone { .. }
            | Fault::VideoPoor { .. }
            | Fault::WordsTooLong { .. }
            | Fault::DiskLow { .. }
            | Fault::Notices { .. }
            | Fault::DeskOff
            | Fault::SwitcherOff => Level::Look,
            _ => Level::Fix,
        }
    }

    /// The one line, with what to do.
    pub fn text(&self) -> String {
        let named = |(key, english), name: &str| tf(key, english, &[("name", &quoted(name))]);
        match self {
            Fault::NoScreens => {
                t("ready.no_screens", "No screen is set up. Choose in Settings where the slides go.").to_owned()
            }
            Fault::AudienceOff => {
                t("ready.audience_off", "The audience screens are off. Press Audience to turn them on.").to_owned()
            }
            Fault::StageOff => t("ready.stage_off", "The stage screens are off. Turn them on in Settings.").to_owned(),
            Fault::Screen { name, reason } => screen(name, reason),
            Fault::RoomNotConnected { name } => named(
                tk("ready.room_off", "{name}, the box in the other room, isn't connected. Check that it is on."),
                name,
            ),
            Fault::StillOn { what } => {
                tf("ready.still_on", "{what} If it shouldn't be, press Clear All.", &[("what", what)])
            }
            Fault::TestPattern => {
                t("ready.test_pattern", "The test pattern is on the screens. Take it off at the right of the window.")
                    .to_owned()
            }
            Fault::Identify => {
                t("ready.identify", "The screens are showing their names. Turn that off at the right of the window.")
                    .to_owned()
            }
            Fault::NoSound => {
                t("ready.no_sound", "This computer has no sound output. Connect the speakers or the sound desk.")
                    .to_owned()
            }
            Fault::SoundMuted { output: Some(output) } => named(
                tk(
                    "ready.sound_muted_named",
                    "This computer's sound is muted ({name}). Turn it on in the computer's settings.",
                ),
                output,
            ),
            Fault::SoundMuted { output: None } => {
                t("ready.sound_muted", "This computer's sound is muted. Turn it on in the computer's settings.")
                    .to_owned()
            }
            Fault::SoundDown { output: Some(output) } => named(
                tk("ready.sound_down_named", "This computer's sound is turned all the way down ({name}). Turn it up."),
                output,
            ),
            Fault::SoundDown { output: None } => {
                t("ready.sound_down", "This computer's sound is turned all the way down. Turn it up.").to_owned()
            }
            Fault::AppSoundOff => {
                t("ready.app_sound_off", "Music is muted in SoftPresenter. Turn it up in the Audio tab.").to_owned()
            }
            Fault::VideoSoundOff => {
                t("ready.video_sound_off", "Videos play with no sound: their level is at 0 in Settings.").to_owned()
            }
            Fault::PlaylistEmpty => {
                t("ready.playlist_empty", "The playlist is empty. Add the songs and media for the service.").to_owned()
            }
            Fault::SongGone { name } => named(
                tk(
                    "ready.song_gone",
                    "{name} isn't in the library any more. Add it again, or take it out of the playlist.",
                ),
                name,
            ),
            Fault::MediaGone { name } => named(
                tk(
                    "ready.media_gone",
                    "{name} isn't in the media bin any more. Add it again, or take it out of the playlist.",
                ),
                name,
            ),
            Fault::ListGone { name } => named(
                tk(
                    "ready.list_gone",
                    "The media playlist {name} was deleted. Choose another, or take it out of the playlist.",
                ),
                name,
            ),
            Fault::ListEmpty { name } => {
                named(tk("ready.list_empty", "The media playlist {name} is empty. Add pictures or videos to it."), name)
            }
            Fault::NothingToShow { name } => named(
                tk("ready.nothing_to_show", "{name} has no slide to show. Turn its slides on, or add words."),
                name,
            ),
            Fault::PlaceLeft { name } => named(
                tk("ready.place_left", "Nothing is in the place kept for {name} yet. Fill it, or take it out."),
                name,
            ),
            Fault::StartsGone { name } => named(
                tk(
                    "ready.starts_gone",
                    "A slide of {name} starts something that was deleted. Open the slide and choose again.",
                ),
                name,
            ),
            Fault::BibleGone { name, bible } => tf(
                "ready.bible_gone",
                "{name} needs the Bible {bible}, which isn't on this computer. Install it, or look the passage up again.",
                &[("name", &quoted(name)), ("bible", bible)],
            ),
            Fault::PassageNotMade { name, why } => {
                tf("ready.passage_not_made", "{name} can't be shown: {why}", &[("name", &quoted(name)), ("why", why)])
            }
            Fault::FileMissing { name } => named(
                tk("ready.file_missing", "{name} isn't where it was. Plug in its drive, or choose the file again."),
                name,
            ),
            Fault::FileBroken { name } => {
                named(tk("ready.file_broken", "{name} can't be opened. Add a good copy of the file."), name)
            }
            Fault::FileInCloud { name } => named(
                tk("ready.file_in_cloud", "{name} is only in the cloud. Open it once now, so it is on this computer."),
                name,
            ),
            Fault::VideoCantPlay { said, .. } | Fault::VideoPoor { said, .. } => said.clone(),
            Fault::InputGone { name } => {
                named(tk("ready.input_gone", "{name} gives no picture. Check that it is on, and its cable."), name)
            }
            Fault::WordsTooLong { name, slides } => match slides.as_slice() {
                [slide] => tf(
                    "ready.words_dont_fit",
                    "{name}, slide {slide}: the words don't fit. Shorten them, or split the slide.",
                    &[("name", &quoted(name)), ("slide", &crate::i18n::count(*slide as u64))],
                ),
                _ => tn(
                    "ready.words_dont_fit_many",
                    slides.len() as u64,
                    "{name}: the words don't fit on {n} slide. Shorten them, or split the slide.",
                    "{name}: the words don't fit on {n} slides. Shorten them, or split the slides.",
                    &[("name", &quoted(name))],
                ),
            },
            Fault::DiskFull { free } => tf(
                "ready.disk_full",
                "The disk is almost full: {free} left. Delete what isn't needed.",
                &[("free", free)],
            ),
            Fault::DiskLow { free } => {
                tf("ready.disk_low", "The disk is getting full: {free} left.", &[("free", free)])
            }
            Fault::CantSave { why } => {
                tf("ready.cant_save", "SoftPresenter can't save to its folder: {why}", &[("why", why)])
            }
            Fault::NotSaved => {
                t("ready.not_saved", "Some changes couldn't be saved yet. The notices say which.").to_owned()
            }
            Fault::Notices { count } => tn(
                "ready.notices",
                *count,
                "{n} notice is waiting. Read it before the service.",
                "{n} notices are waiting. Read them before the service.",
                &[],
            ),
            Fault::DeskOff => {
                t("ready.desk_off", "The sound desk isn't connected. Check that it is on and on the same network.")
                    .to_owned()
            }
            Fault::SwitcherOff => t(
                "ready.switcher_off",
                "The video switcher isn't connected. Check that it is on and on the same network.",
            )
            .to_owned(),
        }
    }

    /// One line for `n` faults of this kind, this one the first; `None` for a kind whose faults
    /// are each said alone.
    pub fn text_of_many(&self, n: u64) -> Option<String> {
        match self {
            Fault::SongGone { name } | Fault::MediaGone { name } | Fault::ListGone { name } => Some(tn(
                "ready.many.gone",
                n,
                "{n} item was deleted: {name}. Add it again, or take it out of the playlist.",
                "{n} items were deleted, {name} first. Add them again, or take them out of the playlist.",
                &[("name", &quoted(name))],
            )),
            Fault::NothingToShow { name } => Some(tn(
                "ready.many.nothing_to_show",
                n,
                "{n} song has no slide to show: {name}.",
                "{n} songs have no slide to show, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::PlaceLeft { name } => Some(tn(
                "ready.many.place_left",
                n,
                "{n} place is still empty: {name}.",
                "{n} places are still empty, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::StartsGone { name } => Some(tn(
                "ready.many.starts_gone",
                n,
                "{n} song starts something that was deleted: {name}.",
                "{n} songs start something that was deleted, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::BibleGone { name, .. } => Some(tn(
                "ready.many.bible_gone",
                n,
                "{n} passage needs a Bible that isn't on this computer: {name}.",
                "{n} passages need Bibles that aren't on this computer, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::PassageNotMade { name, .. } => Some(tn(
                "ready.many.passage_not_made",
                n,
                "{n} passage can't be shown: {name}.",
                "{n} passages can't be shown, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::FileMissing { name } => Some(tn(
                "ready.many.file_missing",
                n,
                "{n} file isn't where it was: {name}. Plug in its drive, or choose the file again.",
                "{n} files aren't where they were, {name} first. Plug in their drive, or choose the files again.",
                &[("name", &quoted(name))],
            )),
            Fault::FileBroken { name } => Some(tn(
                "ready.many.file_broken",
                n,
                "{n} file can't be opened: {name}. Add a good copy.",
                "{n} files can't be opened, {name} first. Add good copies.",
                &[("name", &quoted(name))],
            )),
            Fault::FileInCloud { name } => Some(tn(
                "ready.many.file_in_cloud",
                n,
                "{n} file is only in the cloud: {name}. Open it once now.",
                "{n} files are only in the cloud, {name} first. Open each once now.",
                &[("name", &quoted(name))],
            )),
            Fault::VideoCantPlay { name, .. } => Some(tn(
                "ready.many.video_cant_play",
                n,
                "This computer can't play {n} video: {name}.",
                "This computer can't play {n} videos, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::VideoPoor { name, .. } => Some(tn(
                "ready.many.video_poor",
                n,
                "{n} video may not play well: {name}.",
                "{n} videos may not play well, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::InputGone { name } => Some(tn(
                "ready.many.input_gone",
                n,
                "{n} camera or input gives no picture: {name}.",
                "{n} cameras or inputs give no picture, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::WordsTooLong { name, .. } => Some(tn(
                "ready.many.words_dont_fit",
                n,
                "The words don't fit in {n} item: {name}.",
                "The words don't fit in {n} items, {name} first.",
                &[("name", &quoted(name))],
            )),
            _ => None,
        }
    }
}

/// A screen that can't show, by its health's reason.
fn screen(name: &str, reason: &str) -> String {
    let named = |(key, english)| tf(key, english, &[("name", &quoted(name))]);
    match reason {
        "display_disconnected" => named(tk(
            "ready.screen.disconnected",
            "The display for {name} isn't connected. Check that it is on, and its cable.",
        )),
        "display_in_use" => named(tk(
            "ready.screen.in_use",
            "The display for {name} is taken by this window or another screen. Choose another in Settings.",
        )),
        "ndi_unnamed" => named(tk("ready.screen.ndi_unnamed", "{name} has no NDI name. Give it one in Settings.")),
        "ndi_name_taken" => {
            named(tk("ready.screen.ndi_taken", "{name} has the NDI name of another screen. Change it in Settings."))
        }
        "decklink_taken" => named(tk(
            "ready.screen.decklink_taken",
            "{name} has the DeckLink output of another screen. Choose another in Settings.",
        )),
        "ndi_not_installed" => {
            named(tk("ready.screen.ndi_missing", "{name} can't go out: NDI isn't installed on this computer."))
        }
        "ndi_failed" => named(tk("ready.screen.ndi_failed", "{name} can't go out over NDI. Settings says why.")),
        "decklink_waiting" => named(tk(
            "ready.screen.decklink_waiting",
            "The DeckLink output for {name} isn't sending. Settings says why.",
        )),
        "no_output" => {
            named(tk("ready.screen.no_output", "{name} isn't sent anywhere. Choose its display in Settings."))
        }
        "switched_off" | "sending_black" => {
            named(tk("ready.screen.off", "{name} is switched off. Turn it on in Settings if you need it."))
        }
        _ => named(tk("ready.screen.trouble", "{name} isn't working. Look in Settings.")),
    }
}

/// What couldn't be checked, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unchecked {
    ScreenStarting {
        name: String,
    },
    /// A test copy sends nothing over NDI or a DeckLink.
    QuietCopy {
        name: String,
    },
    Sound {
        why: String,
    },
    Videos {
        count: u64,
    },
    FileSlow {
        name: String,
    },
    /// Files not asked about, as an earlier check still waits for a drive.
    FilesWaiting,
    InputNotLooked {
        name: String,
    },
    WebPages {
        count: u64,
    },
    Captions,
    TooLong {
        area: super::Area,
    },
}

impl Unchecked {
    pub fn code(&self) -> &'static str {
        match self {
            Unchecked::ScreenStarting { .. } => "screen_starting",
            Unchecked::QuietCopy { .. } => "quiet_copy",
            Unchecked::Sound { .. } => "sound",
            Unchecked::Videos { .. } => "videos",
            Unchecked::FileSlow { .. } => "file_slow",
            Unchecked::FilesWaiting => "files_waiting",
            Unchecked::InputNotLooked { .. } => "input_not_looked",
            Unchecked::WebPages { .. } => "web_pages",
            Unchecked::Captions => "captions",
            Unchecked::TooLong { .. } => "too_long",
        }
    }

    pub fn text(&self) -> String {
        let named = |(key, english), name: &str| tf(key, english, &[("name", &quoted(name))]);
        match self {
            Unchecked::ScreenStarting { name } => {
                named(tk("ready.unchecked.screen_starting", "{name} is still starting. Check again in a moment."), name)
            }
            Unchecked::QuietCopy { name } => {
                named(tk("ready.unchecked.quiet", "{name}: this test copy sends nothing out"), name)
            }
            Unchecked::Sound { why } => {
                tf("ready.unchecked.sound", "The sound: this computer didn't say ({why})", &[("why", why)])
            }
            Unchecked::Videos { count } => tn(
                "ready.unchecked.videos",
                *count,
                "Whether {n} video plays on this computer: try it once",
                "Whether {n} videos play on this computer: try them once",
                &[],
            ),
            Unchecked::FileSlow { name } => named(
                tk("ready.unchecked.file_slow", "{name} and the files after it: the drive they are on didn't answer"),
                name,
            ),
            Unchecked::FilesWaiting => {
                t("ready.unchecked.files_waiting", "The files: a drive still hasn't answered the check before this one")
                    .to_owned()
            }
            Unchecked::InputNotLooked { name } => {
                named(tk("ready.unchecked.input", "{name}: still looking for it"), name)
            }
            Unchecked::WebPages { count } => tn(
                "ready.unchecked.web",
                *count,
                "{n} web page: it opens only when it is shown",
                "{n} web pages: they open only when they are shown",
                &[],
            ),
            Unchecked::Captions => {
                t("ready.unchecked.captions", "Live captions: they open only when they are shown").to_owned()
            }
            Unchecked::TooLong { area } => {
                tf("ready.unchecked.too_long", "{what}: it took too long", &[("what", area.name())])
            }
        }
    }
}
