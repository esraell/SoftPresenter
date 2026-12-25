//! What the check says: each fault as one plain line with what to do, in the app's language, and
//! a code that never changes for the command line and pages.

use super::Area;
use crate::i18n::{quoted, t, tf, tk, tn};
use crate::media_check::Marks;
use crate::no_graphics::System;
use crate::remote::policy::{Role, Via};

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
    /// Nothing goes out for the congregation, though a screen is set up.
    NoAudience,
    /// A screen that shows only in a window: `automatic`, for want of a second display.
    OnlyInWindow {
        name: String,
        automatic: bool,
    },
    /// An NDI screen that is sent, and that nobody receives.
    NobodyReceives {
        name: String,
    },
    /// An audience screen whose own theme was deleted.
    ScreenThemeGone {
        name: String,
    },
    RoomNotConnected {
        name: String,
    },
    /// The box in another room lacks files of what it is to show, or can't show a part of it.
    RoomLacks {
        name: String,
    },
    /// Something is on the screens already: what, in the words the updater's key uses.
    StillOn {
        what: String,
    },
    /// `at_the_right`: the window's line that takes it off is there. A video or Identify takes
    /// that line, and then only Settings › Screens does.
    TestPattern {
        at_the_right: bool,
    },
    Identify,
    NoSound,
    SoundMuted {
        output: Option<String>,
    },
    SoundDown {
        output: Option<String>,
    },
    /// Turned down so far that it is hardly heard.
    SoundLow {
        output: Option<String>,
        percent: u64,
    },
    AppSoundOff,
    VideoSoundOff {
        percent: u64,
    },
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
    /// This song's own theme was deleted.
    ThemeGone {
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
    /// A picture whose file ends before the picture does.
    PictureCut {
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
    SoundCantPlay {
        name: String,
    },
    /// A track of an audio playlist that isn't the one shown: it is gone or can't be opened.
    OtherMusic {
        name: String,
        list: String,
    },
    InputGone {
        name: String,
    },
    /// An NDI source, on a computer where NDI doesn't work.
    NdiMissing {
        name: String,
    },
    /// The computer doesn't let the app use its cameras, which this one needs.
    CameraRefused {
        name: String,
    },
    /// Whoever manages the computer doesn't.
    CameraRestricted {
        name: String,
    },
    /// The computer will ask about the camera the first time it is used.
    CameraNotAsked {
        name: String,
    },
    WordsTooLong {
        name: String,
        slides: Vec<usize>,
    },
    /// The same on one screen, which shows the words another way.
    WordsTooLongOn {
        name: String,
        screen: String,
        slides: Vec<usize>,
    },
    /// A Bible passage's, which aren't to be shortened.
    PassageTooLong {
        name: String,
        slides: Vec<usize>,
    },
    PassageTooLongOn {
        name: String,
        screen: String,
        /// It is a stage screen, with a layout in place of a theme.
        stage: bool,
        slides: Vec<usize>,
    },
    /// The last row can hardly read these slides of a song or a presentation.
    HardToRead {
        name: String,
        slides: Vec<usize>,
        cure: Cure,
    },
    /// Words of a theme that the last row can hardly read even where they are as large as it has them.
    ThemeTooSmall {
        what: TooSmall,
        /// Its name, when other themes have it too.
        theme: Option<String>,
    },
    FontMissing {
        name: String,
        font: String,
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
    /// No graphics card or chip draws the screens, so they are slow.
    DrawnInSoftware {
        system: System,
    },
    /// The wall test picture on one screen.
    TestPictureOn {
        name: String,
    },
    /// A screen that uses a part of its display, which hasn't room for it as it was set.
    PartDoesntFit {
        name: String,
    },
    /// AirPlay is shown, and this copy has no part that receives it.
    AirPlayMissing,
    /// AirPlay is shown, and is switched off.
    AirPlayOff,
    /// AirPlay is shown and switched on, and doesn't run.
    AirPlayTrouble,
    /// Songs or files on their way into the library.
    ComingIn,
    /// The app is about to close for another version.
    AboutToRestart,
    /// For an AI assistant or a program, in place of a fault of something it isn't told of ([`Reader`]).
    AtTheComputer,
}

/// What makes slides readable from the last row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cure {
    /// There are more lines than fit at the size needed. A larger size in the theme changes nothing.
    FewerLines,
    /// The same of words written as one line.
    FewerWords,
    /// The lines would fit, but one is so long that all are made smaller to keep it on one row.
    ShorterLines,
    /// Fewer lines for some, shorter ones for others.
    FewerOrShorterLines,
    FewerWordsOrShorterLines,
    /// Their own size, not the theme's, is too small, and there is room for a larger one.
    LargerWords,
    /// Their own size is too small and there is no room, or some need only a larger one.
    Any,
}

impl Cure {
    /// What helps both slides this helps and those `other` does.
    pub fn with(self, other: Cure) -> Cure {
        use Cure::{Any, FewerOrShorterLines, FewerWords, FewerWordsOrShorterLines, LargerWords, ShorterLines};
        let either = |of: &[Cure]| of.contains(&self) || of.contains(&other);
        if self == other {
            self
        } else if either(&[Any, LargerWords]) {
            Any
        } else if !either(&[FewerWords, FewerWordsOrShorterLines]) {
            FewerOrShorterLines
        } else if either(&[ShorterLines, FewerOrShorterLines, FewerWordsOrShorterLines]) {
            FewerWordsOrShorterLines
        } else {
            // Fewer words are fewer lines too.
            FewerWords
        }
    }

    fn text(self) -> &'static str {
        match self {
            Cure::FewerLines => t("ready.hard_to_read.fewer", "Put fewer lines on a slide."),
            Cure::FewerWords => t("ready.hard_to_read.fewer_words", "Put fewer words on a slide."),
            Cure::ShorterLines => t("ready.hard_to_read.shorter", "Break the long lines in two."),
            Cure::FewerOrShorterLines => {
                t("ready.hard_to_read.fewer_or_shorter", "Put fewer lines on a slide, or break long lines in two.")
            }
            Cure::FewerWordsOrShorterLines => t(
                "ready.hard_to_read.fewer_words_or_shorter",
                "Put fewer words on a slide, or break long lines in two.",
            ),
            Cure::LargerWords => t("ready.hard_to_read.larger", "Make the words larger."),
            Cure::Any => t(
                "ready.hard_to_read.any",
                "Put fewer lines on a slide, break long lines in two, or make the words larger.",
            ),
        }
    }
}

/// The words of a theme that are too small for the last row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TooSmall {
    Words,
    SecondLanguage,
    Bible,
}

/// Who a command's reply goes to, and so what it is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    /// `sp`, at the computer.
    Computer,
    /// A page, or a device paired to run the show: `room` is closed to it, and so are the rooms' names.
    Page,
    /// A program paired only to read, or a key of a Stream Deck: told as little as an assistant.
    Program,
    /// An AI assistant: `room`, `atem` and `inputs` are closed to it.
    Assistant,
}

impl Reader {
    /// Who sent a command: an assistant, or a page or device by its role and how it came in.
    pub fn of(assistant: bool, from: Option<(Role, Via)>) -> Reader {
        match (assistant, from) {
            (true, _) => Reader::Assistant,
            (_, Some((Role::Read, _) | (_, Via::Deck))) => Reader::Program,
            (_, Some(_)) => Reader::Page,
            (_, None) => Reader::Computer,
        }
    }

    /// Whether it is told neither of the rooms' boxes nor of the switcher, and no camera's or
    /// input's name.
    fn told_little(self) -> bool {
        matches!(self, Reader::Program | Reader::Assistant)
    }
}

impl Fault {
    /// The fault as this reader is told of it. One it isn't told of is still a fault: never "All good".
    pub fn told_to(self, reader: Reader) -> Fault {
        match (reader, self) {
            (Reader::Page, Fault::RoomNotConnected { .. }) => Fault::RoomNotConnected { name: String::new() },
            (Reader::Page, Fault::RoomLacks { .. }) => Fault::RoomLacks { name: String::new() },
            (little, Fault::RoomNotConnected { .. } | Fault::RoomLacks { .. } | Fault::SwitcherOff)
                if little.told_little() =>
            {
                Fault::AtTheComputer
            }
            (little, Fault::InputGone { .. }) if little.told_little() => Fault::InputGone { name: an_input() },
            (little, Fault::NdiMissing { .. }) if little.told_little() => Fault::NdiMissing { name: an_input() },
            (little, Fault::CameraRefused { .. }) if little.told_little() => Fault::CameraRefused { name: an_input() },
            (little, Fault::CameraRestricted { .. }) if little.told_little() => {
                Fault::CameraRestricted { name: an_input() }
            }
            (little, Fault::CameraNotAsked { .. }) if little.told_little() => {
                Fault::CameraNotAsked { name: an_input() }
            }
            (_, fault) => fault,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Fault::NoScreens => "no_screens",
            Fault::AudienceOff => "audience_off",
            Fault::StageOff => "stage_off",
            Fault::Screen { .. } => "screen",
            Fault::NoAudience => "no_audience_screen",
            Fault::OnlyInWindow { .. } => "only_in_window",
            Fault::NobodyReceives { .. } => "ndi_nobody_receives",
            Fault::ScreenThemeGone { .. } => "screen_theme_gone",
            Fault::RoomNotConnected { .. } => "room_not_connected",
            Fault::RoomLacks { .. } => "room_lacks_files",
            Fault::StillOn { .. } => "still_on_screen",
            Fault::TestPattern { .. } => "test_pattern",
            Fault::TestPictureOn { .. } => "test_picture_on",
            Fault::PartDoesntFit { .. } => "part_doesnt_fit",
            Fault::AirPlayMissing => "airplay_missing",
            Fault::AirPlayOff => "airplay_off",
            Fault::AirPlayTrouble => "airplay_trouble",
            Fault::ComingIn => "coming_in",
            Fault::AboutToRestart => "about_to_restart",
            Fault::Identify => "identify",
            Fault::NoSound => "no_sound_output",
            Fault::SoundMuted { .. } => "sound_muted",
            Fault::SoundDown { .. } => "sound_down",
            Fault::AppSoundOff => "app_sound_off",
            Fault::SoundLow { .. } => "sound_low",
            Fault::VideoSoundOff { .. } => "video_sound_off",
            Fault::PlaylistEmpty => "playlist_empty",
            Fault::SongGone { .. } => "song_gone",
            Fault::MediaGone { .. } => "media_gone",
            Fault::ListGone { .. } => "media_playlist_gone",
            Fault::ListEmpty { .. } => "media_playlist_empty",
            Fault::NothingToShow { .. } => "nothing_to_show",
            Fault::PlaceLeft { .. } => "placeholder_empty",
            Fault::StartsGone { .. } => "action_gone",
            Fault::ThemeGone { .. } => "theme_gone",
            Fault::BibleGone { .. } => "bible_gone",
            Fault::PassageNotMade { .. } => "passage_not_made",
            Fault::FileMissing { .. } => "file_missing",
            Fault::FileBroken { .. } => "file_unreadable",
            Fault::PictureCut { .. } => "picture_cut",
            Fault::FileInCloud { .. } => "file_in_cloud",
            Fault::VideoCantPlay { .. } => "video_cant_play",
            Fault::VideoPoor { .. } => "video_poor",
            Fault::SoundCantPlay { .. } => "sound_cant_play",
            Fault::OtherMusic { .. } => "other_music",
            Fault::InputGone { .. } => "input_gone",
            Fault::NdiMissing { .. } => "ndi_missing",
            Fault::CameraRefused { .. } => "camera_refused",
            Fault::CameraRestricted { .. } => "camera_restricted",
            Fault::CameraNotAsked { .. } => "camera_not_asked",
            Fault::WordsTooLong { .. } => "words_dont_fit",
            Fault::WordsTooLongOn { .. } => "words_dont_fit_screen",
            Fault::PassageTooLong { .. } => "passage_doesnt_fit",
            Fault::PassageTooLongOn { .. } => "passage_doesnt_fit_screen",
            Fault::HardToRead { .. } => "hard_to_read",
            Fault::ThemeTooSmall { .. } => "theme_too_small",
            Fault::FontMissing { .. } => "font_missing",
            Fault::DiskFull { .. } => "disk_full",
            Fault::DiskLow { .. } => "disk_low",
            Fault::CantSave { .. } => "cant_save",
            Fault::NotSaved => "not_saved",
            Fault::Notices { .. } => "notices",
            Fault::DeskOff => "sound_desk_off",
            Fault::SwitcherOff => "switcher_off",
            Fault::DrawnInSoftware { .. } => "drawn_in_software",
            Fault::AtTheComputer => "at_the_computer",
        }
    }

    /// What it is a fault of.
    pub fn area(&self) -> Area {
        match self {
            Fault::PlaylistEmpty
            | Fault::ComingIn
            | Fault::SongGone { .. }
            | Fault::MediaGone { .. }
            | Fault::ListGone { .. }
            | Fault::ListEmpty { .. }
            | Fault::NothingToShow { .. }
            | Fault::PlaceLeft { .. }
            | Fault::StartsGone { .. }
            | Fault::ThemeGone { .. }
            | Fault::BibleGone { .. } => Area::Playlist,
            Fault::NoScreens
            | Fault::NoAudience
            | Fault::AudienceOff
            | Fault::StageOff
            | Fault::Screen { .. }
            | Fault::OnlyInWindow { .. }
            | Fault::NobodyReceives { .. }
            | Fault::ScreenThemeGone { .. }
            | Fault::RoomNotConnected { .. }
            | Fault::RoomLacks { .. }
            | Fault::StillOn { .. }
            | Fault::TestPattern { .. }
            | Fault::TestPictureOn { .. }
            | Fault::PartDoesntFit { .. }
            | Fault::Identify
            | Fault::AtTheComputer
            | Fault::DrawnInSoftware { .. }
            | Fault::SwitcherOff => Area::Screens,
            Fault::NoSound
            | Fault::SoundMuted { .. }
            | Fault::SoundDown { .. }
            | Fault::SoundLow { .. }
            | Fault::AppSoundOff
            | Fault::VideoSoundOff { .. }
            | Fault::DeskOff => Area::Sound,
            Fault::FileMissing { .. }
            | Fault::FileBroken { .. }
            | Fault::PictureCut { .. }
            | Fault::FileInCloud { .. }
            | Fault::VideoCantPlay { .. }
            | Fault::VideoPoor { .. }
            | Fault::SoundCantPlay { .. }
            | Fault::OtherMusic { .. }
            | Fault::AirPlayMissing
            | Fault::AirPlayOff
            | Fault::AirPlayTrouble
            | Fault::InputGone { .. }
            | Fault::NdiMissing { .. }
            | Fault::CameraRefused { .. }
            | Fault::CameraRestricted { .. }
            | Fault::CameraNotAsked { .. } => Area::Files,
            Fault::PassageNotMade { .. }
            | Fault::WordsTooLong { .. }
            | Fault::WordsTooLongOn { .. }
            | Fault::PassageTooLong { .. }
            | Fault::PassageTooLongOn { .. }
            | Fault::HardToRead { .. }
            | Fault::ThemeTooSmall { .. }
            | Fault::FontMissing { .. } => Area::Words,
            Fault::DiskFull { .. }
            | Fault::DiskLow { .. }
            | Fault::CantSave { .. }
            | Fault::NotSaved
            | Fault::AboutToRestart => Area::Saving,
            Fault::Notices { .. } => Area::Notices,
        }
    }

    pub fn level(&self) -> Level {
        match self {
            Fault::Screen { reason: "switched_off" | "no_output" | "sending_black", .. }
            | Fault::StageOff
            | Fault::PartDoesntFit { .. }
            | Fault::ComingIn
            | Fault::AboutToRestart
            | Fault::StillOn { .. }
            | Fault::NothingToShow { .. }
            | Fault::PlaceLeft { .. }
            | Fault::StartsGone { .. }
            | Fault::VideoPoor { .. }
            | Fault::PictureCut { .. }
            | Fault::NobodyReceives { .. }
            | Fault::OtherMusic { .. }
            | Fault::ScreenThemeGone { .. }
            | Fault::RoomLacks { .. }
            | Fault::SoundLow { .. }
            | Fault::ThemeGone { .. }
            | Fault::WordsTooLong { .. }
            | Fault::WordsTooLongOn { .. }
            | Fault::PassageTooLong { .. }
            | Fault::PassageTooLongOn { .. }
            | Fault::HardToRead { .. }
            | Fault::ThemeTooSmall { .. }
            | Fault::FontMissing { .. }
            | Fault::DiskLow { .. }
            | Fault::Notices { .. }
            | Fault::DeskOff
            | Fault::AtTheComputer
            | Fault::DrawnInSoftware { .. }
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
            Fault::NoAudience => t(
                "ready.no_audience",
                "No screen shows the slides to the congregation. Choose in Settings where they go.",
            )
            .to_owned(),
            Fault::OnlyInWindow { name, automatic: true } => named(
                tk(
                    "ready.no_second_display",
                    "{name} shows only in a window here: no other display is connected. Check the projector and its cable.",
                ),
                name,
            ),
            Fault::OnlyInWindow { name, automatic: false } => named(
                tk("ready.only_in_window", "{name} shows only in a window here. Choose its display in Settings."),
                name,
            ),
            Fault::NobodyReceives { name } => named(
                tk(
                    "ready.nobody_receives",
                    "Nobody is receiving {name} over NDI yet. Check that the other computer is on.",
                ),
                name,
            ),
            Fault::ScreenThemeGone { name } => named(
                tk(
                    "ready.screen_theme_gone",
                    "The theme of {name} was deleted, so it uses the main theme. Choose another in Settings.",
                ),
                name,
            ),
            Fault::RoomLacks { name } if name.is_empty() => t(
                "ready.room_lacks_unnamed",
                "A box in another room doesn't have everything yet. Wait a moment, then check again.",
            )
            .to_owned(),
            Fault::RoomLacks { name } => named(
                tk(
                    "ready.room_lacks",
                    "{name}, the box in the other room, doesn't have everything yet. Wait a moment, then check again.",
                ),
                name,
            ),
            Fault::RoomNotConnected { name } if name.is_empty() => {
                t("ready.room_off_unnamed", "A box in another room isn't connected. Check that it is on.").to_owned()
            }
            Fault::RoomNotConnected { name } => named(
                tk("ready.room_off", "{name}, the box in the other room, isn't connected. Check that it is on."),
                name,
            ),
            Fault::StillOn { what } => {
                tf("ready.still_on", "{what} If it shouldn't be, press Clear All.", &[("what", what)])
            }
            Fault::TestPattern { at_the_right: false } => t(
                "ready.test_pattern_in_settings",
                "The test pattern is on the screens. Turn it off in Settings › Screens.",
            )
            .to_owned(),
            Fault::TestPattern { at_the_right: true } => {
                t("ready.test_pattern", "The test pattern is on the screens. Take it off at the right of the window.")
                    .to_owned()
            }
            Fault::TestPictureOn { name } => named(
                tk("ready.test_picture_on", "The test picture is on {name}. Turn it off in this screen's settings."),
                name,
            ),
            Fault::PartDoesntFit { name } => named(
                tk(
                    "ready.part_doesnt_fit",
                    "The part of its display that {name} uses doesn't fit there, so its picture is moved or made smaller. Change the numbers in this screen's settings.",
                ),
                name,
            ),
            Fault::AirPlayMissing => t(
                "ready.airplay_missing",
                "AirPlay can't be used in this copy of SoftPresenter, so nobody's screen can be shown. Take it out of the playlist.",
            )
            .to_owned(),
            // A Room box has no window with Settings.
            Fault::AirPlayOff if crate::screens_only::on() => t(
                "ready.airplay_off.room",
                "AirPlay is switched off, so nobody can show a screen. The room's admin switches it on at the room's own computer, with “sp mirror on”.",
            )
            .to_owned(),
            Fault::AirPlayTrouble if crate::screens_only::on() => t(
                "ready.airplay_trouble.room",
                "AirPlay is switched on but isn't running. At the room's own computer, “sp mirror” says why.",
            )
            .to_owned(),
            Fault::AirPlayOff => t(
                "ready.airplay_off",
                "AirPlay is switched off, so nobody can show a screen. Switch it on in Settings › AirPlay.",
            )
            .to_owned(),
            Fault::AirPlayTrouble => {
                t("ready.airplay_trouble", "AirPlay is switched on but isn't running. Settings › AirPlay says why.")
                    .to_owned()
            }
            Fault::ComingIn => {
                t("ready.coming_in", "Songs or files are still coming in. Wait until they are in, then check again.")
                    .to_owned()
            }
            Fault::AboutToRestart => t(
                "ready.about_to_restart",
                "SoftPresenter is about to close and start again with another version. Wait until it has, then check again.",
            )
            .to_owned(),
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
            Fault::SoundLow { output: Some(output), percent } => tf(
                "ready.sound_low_named",
                "This computer's sound is at only {percent}% ({name}). Turn it up.",
                &[("percent", &percent.to_string()), ("name", &quoted(output))],
            ),
            Fault::SoundLow { output: None, percent } => tf(
                "ready.sound_low",
                "This computer's sound is at only {percent}%. Turn it up.",
                &[("percent", &percent.to_string())],
            ),
            Fault::AppSoundOff => t(
                "ready.app_sound_off",
                "Music is muted or turned right down in SoftPresenter. Turn it up in the Audio tab.",
            )
            .to_owned(),
            Fault::VideoSoundOff { percent } => tf(
                "ready.video_sound_off",
                "Videos play at only {percent}% of their sound. Turn their level up in Settings.",
                &[("percent", &percent.to_string())],
            ),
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
            Fault::ThemeGone { name } => named(
                tk(
                    "ready.theme_gone",
                    "The theme of {name} was deleted, so it is shown in the main theme. Choose another for it.",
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
                tk(
                    "ready.file_missing",
                    "{name} isn't where it was. Connect the drive or the computer it is on, or choose the file again.",
                ),
                name,
            ),
            // As the media bin says it of one it can't show (`Unavailable::Unreadable`).
            Fault::FileBroken { name } => named(
                tk("ready.file_broken", "{name} can't be read, so it can't be shown. Add a good copy of the file."),
                name,
            ),
            // As its tile in the media bin says it.
            Fault::PictureCut { name } => Marks { cut: true, ..Marks::default() }.said(name),
            Fault::FileInCloud { name } => named(
                tk("ready.file_in_cloud", "{name} is only in the cloud. Open it once now, so it is on this computer."),
                name,
            ),
            Fault::VideoCantPlay { said, .. } | Fault::VideoPoor { said, .. } => said.clone(),
            Fault::SoundCantPlay { name } => named(
                tk(
                    "ready.sound_cant_play",
                    "{name} can't be played on this computer. Save it as MP3 and add it again.",
                ),
                name,
            ),
            Fault::OtherMusic { name, list } => tf(
                "ready.other_music",
                "{name}, in the audio playlist {list}, isn't there or can't be opened. Add it again, or take it out.",
                &[("name", &quoted(name)), ("list", &quoted(list))],
            ),
            Fault::NdiMissing { name } => named(
                tk(
                    "ready.ndi_missing",
                    "{name} comes over NDI, which doesn't work on this computer. Settings › Integrations says why.",
                ),
                name,
            ),
            Fault::InputGone { name } => {
                named(tk("ready.input_gone", "{name} gives no picture. Check that it is on, and its cable."), name)
            }
            Fault::CameraRefused { name } => named(
                tk(
                    "ready.camera_refused",
                    "SoftPresenter isn't allowed to use the camera {name}. Allow it in this computer's privacy settings.",
                ),
                name,
            ),
            Fault::CameraRestricted { .. } => crate::camera_access::restricted().to_owned(),
            Fault::CameraNotAsked { name } => named(
                tk(
                    "ready.camera_not_asked",
                    "The computer will ask before SoftPresenter may use the camera {name}. Let it ask now, and allow it.",
                ),
                name,
            ),
            Fault::WordsTooLongOn { name, screen, slides } => tn(
                "ready.words_dont_fit_screen",
                slides.len() as u64,
                "{name}: on {screen}, the words don't fit on {n} slide. Shorten them, or split the slide.",
                "{name}: on {screen}, the words don't fit on {n} slides. Shorten them, or split the slides.",
                &[("name", &quoted(name)), ("screen", &quoted(screen))],
            ),
            Fault::PassageTooLong { name, slides } => match slides.as_slice() {
                [slide] => tf(
                    "ready.passage_doesnt_fit",
                    "{name}, slide {slide}: the words don't fit. Make their box larger in the theme's Bible template.",
                    &[("name", &quoted(name)), ("slide", &crate::i18n::count(*slide as u64))],
                ),
                _ => tn(
                    "ready.passage_doesnt_fit_many",
                    slides.len() as u64,
                    "{name}: the words don't fit on {n} slide. Make their box larger in the theme's Bible template.",
                    "{name}: the words don't fit on {n} slides. Make their box larger in the theme's Bible template.",
                    &[("name", &quoted(name))],
                ),
            },
            Fault::PassageTooLongOn { name, screen, stage: false, slides } => tn(
                "ready.passage_doesnt_fit_screen",
                slides.len() as u64,
                "{name}: on {screen}, the words don't fit on {n} slide. Make their box larger in that screen's theme.",
                "{name}: on {screen}, the words don't fit on {n} slides. Make their box larger in that screen's theme.",
                &[("name", &quoted(name)), ("screen", &quoted(screen))],
            ),
            Fault::PassageTooLongOn { name, screen, stage: true, slides } => tn(
                "ready.passage_doesnt_fit_stage",
                slides.len() as u64,
                "{name}: on {screen}, the words don't fit on {n} slide. Choose a stage layout with more room for them.",
                "{name}: on {screen}, the words don't fit on {n} slides. Choose a stage layout with more room for them.",
                &[("name", &quoted(name)), ("screen", &quoted(screen))],
            ),
            Fault::HardToRead { name, slides, cure } => {
                let (key, english) = if slides.len() == 1 {
                    tk("ready.hard_to_read", "{name}: slide {slides} is hard to read from the last row.")
                } else {
                    tk("ready.hard_to_read_many", "{name}: slides {slides} are hard to read from the last row.")
                };
                let which = crate::deck::slides_named(slides);
                format!("{} {}", tf(key, english, &[("name", &quoted(name)), ("slides", &which)]), cure.text())
            }
            Fault::ThemeTooSmall { what, theme: None } => match what {
                TooSmall::Words => {
                    t("ready.theme_too_small", "The words are too small for the last row. Make them larger in the theme.")
                }
                TooSmall::SecondLanguage => t(
                    "ready.theme_second_too_small",
                    "The second language is too small for the last row. Make it larger in the theme.",
                ),
                TooSmall::Bible => t(
                    "ready.theme_bible_too_small",
                    "The Bible words are too small for the last row. Make them or their box larger in the theme's Bible template.",
                ),
            }
            .to_owned(),
            Fault::ThemeTooSmall { what, theme: Some(theme) } => {
                let (key, english) = match what {
                    TooSmall::Words => tk(
                        "ready.named_theme_too_small",
                        "The words are too small for the last row. Make them larger in the theme {theme}.",
                    ),
                    TooSmall::SecondLanguage => tk(
                        "ready.named_theme_second_too_small",
                        "The second language is too small for the last row. Make it larger in the theme {theme}.",
                    ),
                    TooSmall::Bible => tk(
                        "ready.named_theme_bible_too_small",
                        "The Bible words are too small for the last row. Make them or their box larger in the Bible template of the theme {theme}.",
                    ),
                };
                tf(key, english, &[("theme", &quoted(theme))])
            }
            Fault::FontMissing { name, font } => tf(
                "ready.font_missing",
                "{name} uses the font {font}, which isn't on this computer, so it looks different. Install the font.",
                &[("name", &quoted(name)), ("font", &quoted(font))],
            ),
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
            Fault::DrawnInSoftware { system } => crate::no_graphics::software_drawing_words(*system).to_owned(),
            Fault::AtTheComputer => t(
                "ready.at_the_computer",
                "Something else connected to this computer needs a look. The check at the computer says what.",
            )
            .to_owned(),
        }
    }

    /// One line for `all` the faults of this kind, this one the first; `None` for a kind whose faults
    /// are each said alone.
    pub fn text_of_many(&self, all: &[&Fault]) -> Option<String> {
        let n = all.len() as u64;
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
                "{n} file isn't where it was: {name}. Connect the drive or the computer it is on, or choose the file again.",
                "{n} files aren't where they were, {name} first. Connect the drive or the computer they are on, or choose the files again.",
                &[("name", &quoted(name))],
            )),
            Fault::FileBroken { name } => Some(tn(
                "ready.many.file_broken",
                n,
                "{n} file can't be read: {name}. Add a good copy.",
                "{n} files can't be read, {name} first. Add good copies.",
                &[("name", &quoted(name))],
            )),
            Fault::PictureCut { name } => Some(tn(
                "ready.many.picture_cut",
                n,
                "{n} picture looks cut off: {name}. Add it again from a good copy.",
                "{n} pictures look cut off, {name} first. Add them again from good copies.",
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
            Fault::WordsTooLongOn { name, .. } => Some(tn(
                "ready.many.words_dont_fit_screen",
                n,
                "On a screen with a look of its own, the words don't fit in {n} item: {name}.",
                "On the screens with a look of their own, the words don't fit in {n} items, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::PassageTooLong { name, .. } => Some(tn(
                "ready.many.passage_doesnt_fit",
                n,
                "The words of {n} passage don't fit: {name}.",
                "The words of {n} passages don't fit, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::PassageTooLongOn { name, .. } => Some(tn(
                "ready.many.passage_doesnt_fit_screen",
                n,
                "On a screen with a look of its own, the words of {n} passage don't fit: {name}.",
                "On the screens with a look of their own, the words of {n} passages don't fit, {name} first.",
                &[("name", &quoted(name))],
            )),
            // By name: how many slides of each doesn't matter any more, but which songs does.
            Fault::HardToRead { cure, .. } => {
                let (mut names, mut cure) = (Vec::new(), *cure);
                for one in all {
                    if let Fault::HardToRead { name, cure: its, .. } = one {
                        names.push(quoted(name));
                        cure = cure.with(*its);
                    }
                }
                let which = tn(
                    "ready.many.hard_to_read",
                    n,
                    "{n} item has slides that are hard to read from the last row: {names}.",
                    "{n} items have slides that are hard to read from the last row: {names}.",
                    &[("names", &crate::deck::listed(&names))],
                );
                Some(format!("{which} {}", cure.text()))
            }
            Fault::ThemeGone { name } => Some(tn(
                "ready.many.theme_gone",
                n,
                "The theme of {n} song was deleted: {name}. It is shown in the main theme.",
                "The themes of {n} songs were deleted, {name} first. They are shown in the main theme.",
                &[("name", &quoted(name))],
            )),
            Fault::SoundCantPlay { name } => Some(tn(
                "ready.many.sound_cant_play",
                n,
                "This computer can't play {n} sound file: {name}.",
                "This computer can't play {n} sound files, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::OtherMusic { name, .. } => Some(tn(
                "ready.many.other_music",
                n,
                "{n} track of another audio playlist isn't there or can't be opened: {name}.",
                "{n} tracks of other audio playlists aren't there or can't be opened, {name} first.",
                &[("name", &quoted(name))],
            )),
            Fault::FontMissing { font, .. } => Some(tn(
                "ready.many.font_missing",
                n,
                "{n} font isn't on this computer: {font}. Install it.",
                "{n} fonts aren't on this computer, {font} first. Install them.",
                &[("font", &quoted(font))],
            )),
            _ => None,
        }
    }
}

/// What an AI assistant or a reading program is told in place of a camera's or an input's name.
fn an_input() -> String {
    t("ready.an_input", "a camera or input").to_owned()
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
    /// A screen on NDI that can't count who receives it.
    Receivers {
        name: String,
    },
    /// A test copy sends nothing over NDI or a DeckLink.
    QuietCopy {
        name: String,
    },
    Sound {
        why: String,
    },
    /// How much room is left on the disk.
    Room,
    /// What a box in another room shows on its own display.
    RoomDisplay {
        name: String,
    },
    /// A room this computer has let go of.
    RoomLetGo {
        name: String,
    },
    /// Whether the fonts are here: the list of them isn't read yet.
    Fonts,
    /// The computer is asking the person about the camera now, or didn't say.
    CameraAsking,
    Camera,
    Videos {
        count: u64,
    },
    FileSlow {
        name: String,
    },
    /// Files that change just now: how many, and the first.
    Copying {
        name: String,
        count: u64,
    },
    /// Files not asked about, as an earlier check still waits for a drive.
    FilesWaiting,
    InputNotLooked {
        name: String,
    },
    /// AirPlay is shown and ready, and no device shows its screen.
    AirPlayWaiting,
    /// It is there, and nothing takes its picture until it is shown.
    InputPicture {
        name: String,
    },
    WebPages {
        count: u64,
    },
    Captions,
    TooLong {
        area: Area,
    },
    /// Nothing at all was said of it: never taken for good.
    NotLooked {
        area: Area,
    },
    /// For an AI assistant or a program, in place of something it isn't told of.
    AtTheComputer,
}

impl Unchecked {
    /// What this reader is told of it, as [`Fault::told_to`].
    pub fn told_to(self, reader: Reader) -> Unchecked {
        match (reader, self) {
            (Reader::Page, Unchecked::RoomDisplay { .. }) => Unchecked::RoomDisplay { name: String::new() },
            (Reader::Page, Unchecked::RoomLetGo { .. }) => Unchecked::RoomLetGo { name: String::new() },
            (little, Unchecked::RoomDisplay { .. } | Unchecked::RoomLetGo { .. }) if little.told_little() => {
                Unchecked::AtTheComputer
            }
            (little, Unchecked::InputNotLooked { .. }) if little.told_little() => {
                Unchecked::InputNotLooked { name: an_input() }
            }
            (little, Unchecked::InputPicture { .. }) if little.told_little() => {
                Unchecked::InputPicture { name: an_input() }
            }
            (_, unchecked) => unchecked,
        }
    }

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
            Unchecked::Receivers { .. } => "ndi_receivers",
            Unchecked::Copying { .. } => "copying",
            Unchecked::AtTheComputer => "at_the_computer",
            Unchecked::Room => "disk_room",
            Unchecked::RoomDisplay { .. } => "room_display",
            Unchecked::RoomLetGo { .. } => "room_let_go",
            Unchecked::Fonts => "fonts",
            Unchecked::CameraAsking => "camera_asking",
            Unchecked::Camera => "camera_access",
            Unchecked::InputPicture { .. } => "input_picture",
            Unchecked::AirPlayWaiting => "airplay_waiting",
            Unchecked::NotLooked { .. } => "not_looked",
        }
    }

    /// What it leaves open.
    pub fn area(&self) -> Area {
        match self {
            Unchecked::ScreenStarting { .. }
            | Unchecked::QuietCopy { .. }
            | Unchecked::Receivers { .. }
            | Unchecked::AtTheComputer
            | Unchecked::RoomDisplay { .. }
            | Unchecked::RoomLetGo { .. } => Area::Screens,
            Unchecked::Sound { .. } => Area::Sound,
            Unchecked::Videos { .. }
            | Unchecked::FileSlow { .. }
            | Unchecked::Copying { .. }
            | Unchecked::FilesWaiting
            | Unchecked::InputNotLooked { .. }
            | Unchecked::AirPlayWaiting
            | Unchecked::InputPicture { .. }
            | Unchecked::CameraAsking
            | Unchecked::Camera
            | Unchecked::WebPages { .. }
            | Unchecked::Captions => Area::Files,
            Unchecked::Fonts => Area::Words,
            Unchecked::Room => Area::Saving,
            Unchecked::TooLong { area } | Unchecked::NotLooked { area } => *area,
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
            Unchecked::Receivers { name } => named(
                tk("ready.unchecked.receivers", "Whether anybody receives {name}: NDI doesn't say on this computer"),
                name,
            ),
            Unchecked::Copying { name, count } => tn(
                "ready.unchecked.copying",
                *count,
                "{n} file is still being copied, or has just changed: {name}. Check again when it is done.",
                "{n} files are still being copied, or have just changed, {name} first. Check again when they are done.",
                &[("name", &quoted(name))],
            ),
            Unchecked::AtTheComputer => t(
                "ready.unchecked.at_the_computer",
                "Something else connected to this computer: the check at the computer says what",
            )
            .to_owned(),
            Unchecked::Room => {
                t("ready.unchecked.disk_room", "The room on the disk: this computer didn't say").to_owned()
            }
            Unchecked::RoomDisplay { name } if name.is_empty() => {
                t("ready.unchecked.room_display_unnamed", "What the box in another room really shows").to_owned()
            }
            Unchecked::RoomDisplay { name } => {
                named(tk("ready.unchecked.room_display", "What {name}, the box in the other room, really shows"), name)
            }
            Unchecked::RoomLetGo { name } if name.is_empty() => {
                t("ready.unchecked.room_let_go_unnamed", "A box in another room: this computer let go of it").to_owned()
            }
            Unchecked::RoomLetGo { name } => named(
                tk("ready.unchecked.room_let_go", "{name}, the box in the other room: this computer let go of it"),
                name,
            ),
            Unchecked::Fonts => t("ready.unchecked.fonts", "The fonts: this computer's list isn't read yet").to_owned(),
            Unchecked::CameraAsking => crate::camera_access::asking().to_owned(),
            Unchecked::Camera => {
                t("ready.unchecked.camera", "Whether SoftPresenter may use the camera: this computer doesn't say")
                    .to_owned()
            }
            Unchecked::AirPlayWaiting => t(
                "ready.unchecked.airplay",
                "AirPlay: nobody is showing a screen yet. Have the iPhone, iPad or Mac connect, then check again.",
            )
            .to_owned(),
            Unchecked::InputPicture { name } => named(
                tk("ready.unchecked.input_picture", "{name}: it is there, but not whether it gives a picture"),
                name,
            ),
            Unchecked::NotLooked { area } => {
                tf("ready.unchecked.not_looked", "{what}: not looked at", &[("what", area.name())])
            }
            Unchecked::Videos { count } => tn(
                "ready.unchecked.videos",
                *count,
                "Whether {n} video plays on this computer: check again in a moment, or try it once",
                "Whether {n} videos play on this computer: check again in a moment, or try them once",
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
