//! The window map: every action the window can take, by the enum that carries it, routed to the
//! catalog's command that does it ([`Route::Command`]), to the command it lacks
//! ([`Route::Missing`]), or to nothing, because it belongs to the window alone
//! ([`Route::WindowOnly`]). Seeded from the full-control plan's inventory of the window and checked
//! against the code.
//!
//! Each map is one `match` with an arm for each variant and no wildcard arm, so a new key, menu
//! item, page or request fails to compile until it is mapped here: the guard against the window
//! running ahead of the commands again. A variant that carries data is matched by what it does
//! (play a media playlist, or stop it), so one variant can have two arms; one arm never covers
//! two variants (the tests check it), so the counts are of actions.
//!
//! The guard reaches the variants of the enums mapped here, and no further: a control that changes
//! the window's state directly (the Screens window's fields, the inspector's rows) has no variant
//! to map, and is counted only in §1.
//!
//! How an arm is routed:
//! - `Command`: once the window goes through the commands (§3.3), the action would call this row.
//!   A `part:` comment says what the window does that the command doesn't yet (one at a time, no
//!   aim, sets where the window toggles, fewer fields).
//! - `Missing`: no command does it. `sp menu ITEM` doesn't count: it acts on whatever the window
//!   has picked, says it was done when nothing was, and no page or agent may send it (§1.2). The
//!   note says what command would be needed, with §1's row.
//! - `WindowOnly`: it changes only the operator's window (its layout, focus, or what is picked)
//!   and nothing kept, shown or played. Going to a view, a tab, an editor or a Settings page is
//!   not window-only: `view` already goes to some views, so the rest are `Missing` from it.
//!
//! Every arm says which part of the window it is in (§1's areas): a command's own area may be
//! another (Settings' backdrop rows are the Media area's `backdrop set`).
//!
//! The same action can come through two enums (a menu item, then the editor request it makes; a
//! key, then the command), so the totals are of mappings, not of distinct actions.
//!
//! Left out:
//! - not reachable without changing their visibility, which this step doesn't: `live_tabs`'
//!   `TimerAsk`, `MessageAsk`, `MacroAsk`, `TrackAsk` and `AudioPlaylistAsk`; `mcp::pane::Click`;
//!   `ndi_download::window::Asked`; `report_request::Asked`; `studio::RowVideo` (the
//!   Announcements layer's video keys). So no arm here is in the Timers, Messages or Macros
//!   areas, and the audio playlists' and tracks' own controls aren't mapped;
//! - not actions a person asks for: `running::Do` (the show's own steps), `dialogs::Answer` (what a
//!   file window answered), `video_wait::Change`, `catalog_songs::Then`, and `move_app::Answer`
//!   (the offer to move the app, once, at its first start);
//! - `file_window::Place` (Show in Finder, Show in Folder): it opens a window of the computer's own,
//!   which only the person at it may ask for, so no command is wanted;
//! - values of a setting or a view, not actions: `home::SlideView` (mapped as its menu items),
//!   `home::EditBackdrop`, `key_table::SlideClick`, `inspector::InspectorTab`;
//! - already commands: Settings › Integrations' studio pages (the switcher, the sound desk, the
//!   Stream Decks) ask in `sp`'s own words (`studio_cards::Ask`), each a catalog row, so they
//!   have no enum to map. Live values, their sources and Room boxes have no window controls
//!   yet: only their commands, and the inspector naming a text box's `Live values` link.

#![deny(clippy::wildcard_enum_match_arm)]

use super::catalog::Area::{
    self, Bible, Import, Macros, Media, Playlists, Props, Remote, Screens, Settings, Show, Slides, Songs, Stage,
    Themes, Updates, Values,
};
use crate::add_bar::Kind as AddKind;
use crate::announcements::Announce;
use crate::backdrop::Request as BackdropRequest;
use crate::bible_page::Choice as BibleChoice;
use crate::canva::Request as CanvaRequest;
use crate::find_songs::Ask as FindAsk;
use crate::free_songbooks::Ask as SongbookAsk;
use crate::home::settings::Pane;
use crate::home::{
    AudioRequest, EditKind, EditRequest, ExportRequest, MediaRequest, NewStart, SlideRequest, SlidesChoice,
    SongRequest, ThemeRequest, VideoRequest,
};
use crate::integrations::Request as VoxLiveRequest;
use crate::key_table::KeyAction;
use crate::keys::Ask as KeyAsk;
use crate::live_tabs::PropAsk;
use crate::menubar::Action as Menu;
use crate::mirror::Request as MirrorRequest;
use crate::ndi_download::row::Act as NdiAct;
use crate::remote::Request as RemoteRequest;
use crate::remote::overlays::Ask as OverlaysAsk;
use crate::setup::SetupRequest;
use crate::songbooks::Ask as CatalogAsk;
use crate::stage_editor::ListRequest;
use crate::studio::ItemAsk;
use crate::timelychurch::Request as TimelyChurchRequest;
use crate::updates::Act as UpdateAct;
use crate::versions::Ask as VersionAsk;
use Route::{Command, Missing, WindowOnly};

/// Where a window action goes among the commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The catalog's row that does it, by its id.
    Command(&'static str),
    /// No command does it: what would be needed, and §1's row.
    Missing(&'static str),
    /// It changes only the operator's window: why.
    WindowOnly(&'static str),
}

/// The arm an action takes: its pattern's words, the part of the window it is in, and its route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Arm {
    words: &'static str,
    area: Area,
    route: Route,
}

/// For one enum of window actions: `$of` (its route), `$arm` (the arm taken, by its pattern's
/// words, for the tests) and `$arms` (every arm's words), all from one exhaustive `match` with no
/// wildcard arm, so a new variant fails to compile until it has an arm.
macro_rules! routes {
    ($(#[$doc:meta])* $of:ident, $arm:ident, $arms:ident: $kind:ty {
        $($pattern:pat => $area:ident, $route:expr;)+
    }) => {
        $(#[$doc])*
        pub fn $of(action: &$kind) -> Route {
            $arm(action).route
        }

        fn $arm(action: &$kind) -> Arm {
            match action {
                $($pattern => Arm { words: stringify!($pattern), area: $area, route: $route },)+
            }
        }

        const $arms: &[&str] = &[$(stringify!($pattern)),+];
    };
}

// The gaps several arms share.
const VIEW_TAB: &str = "`view` opens no tab of the right column: `view timers|messages|props|macros|stage|audio` (R21)";
const VIEW_SETTINGS: &str = "`view settings PAGE`: Settings opens only through `menu Settings`, at the page left (S1)";
const VIEW_EDITOR: &str = "`view stage|props`, at the one named; `view` opens only the slides' and themes' (G4, K39)";
const CLIPBOARD: &str = "the clipboard: `slide copy|cut|paste` across songs, and the same for objects (D8, K24, E37)";
const SIZE_STEP: &str = "a step bigger or smaller: `slide style … size=` is absolute (E11)";
const CASE: &str = "`object case upper|lower|capital` on the words picked; `slide text` only retypes them (E41)";
const STYLE_COPY: &str = "`object copy-style|paste-style`: `slide style` names each key (E36, F7)";
const ALIGN: &str = "`object align left|centre|right|top|middle|bottom` (K10)";
const NDI: &str = "`ndi install|update|cancel|remove`, with the licence's yes, at the computer (S39-S42)";
const PICKED: &str = "what is picked in the window: commands name what they act on";
const BROWSER: &str = "opens a page in this computer's browser";

routes! {
    /// A show key, whichever key Settings › Keys gives it (`main.rs:key_action`).
    of_key, key_arm, KEY_ARMS: KeyAction {
        KeyAction::ClearAll => Show, Command("clear");
        KeyAction::ClearSlide => Show, Command("clear");
        KeyAction::ClearMedia => Show, Command("clear");
        KeyAction::ClearProps => Show, Command("clear");
        KeyAction::ClearAudio => Show, Command("clear");
        KeyAction::ClearMessages => Show, Command("clear");
        KeyAction::HideWords => Show, Command("words.hide");
        KeyAction::Next => Show, Command("next");
        KeyAction::Previous => Show, Command("previous");
        KeyAction::First => Show, Command("first");
        KeyAction::Last => Show, Command("last");
        // The same function as the key (`App::enter_does`); `pick` reads and sets the pick.
        KeyAction::ShowSelected => Show, Command("show-picked");
        KeyAction::ShowAgain => Show, Command("words.show");
        // part: what the window has open; a passage is `bible REF --add` (R19).
        KeyAction::AddToPlaylist => Show, Command("playlist.add");
        // part: one item at a time (Y16).
        KeyAction::RemoveFromPlaylist => Playlists, Command("playlist.remove");
        KeyAction::GoToBible => Show, Command("view");
        KeyAction::GoToService => Show, Command("view");
        // Every stage screen; `stage layout` one, or all.
        KeyAction::StageLayout(_) => Stage, Command("stage.layout");
        KeyAction::RunMacro(_) => Macros, Command("macro.run");
        KeyAction::Nothing => Settings, WindowOnly("a key set to do nothing: kept from the window, it does nothing");
    }
}

routes! {
    /// A menu bar item, as `main.rs:menu_action` carries it out.
    of_menu, menu_arm, MENU_ARMS: Menu {
        Menu::ExportSongs => Import, Command("song.export");
        // part: no presets; the CSV is printed, not saved (I24, I25).
        Menu::SongReport => Import, Command("songs.report");
        Menu::ReloadSongs => Import, Command("song.reload-all");
        Menu::Settings => Settings, Missing(VIEW_SETTINGS);
        Menu::InstallCommandLine => Settings,
            Missing("only `menu InstallCommandLine`: `command-line install|remove` (S54, S55)");
        Menu::SetUp => Settings, WindowOnly("the walkthrough for a new computer; each of its steps is its own row");
        Menu::Quit => Settings, Missing("only `menu Quit`: a `quit` at the computer");
        // part: the sheet's theme, author, CCLI number and playlist take more commands (L1).
        Menu::NewSong => Songs, Command("song.new");
        // part: from files is `song import`.
        Menu::NewSlides => Songs, Command("song.new-blank");
        Menu::ImportLibraryFolder => Import, Command("song.import");
        Menu::FreeSongbooks => Songs, Command("songbooks");
        // part: needs words, and copies the last slide's layout (D3).
        Menu::NewSlide => Slides, Command("slide.add");
        Menu::CloseWindow => Settings,
            WindowOnly("closes Settings or an alert (a screen's own window is `screen set S output=off`)");
        Menu::Undo => Show, Command("undo");
        Menu::Redo => Show, Command("redo");
        Menu::Cut => Slides, Missing(CLIPBOARD);
        Menu::Copy => Slides, Missing(CLIPBOARD);
        Menu::Paste => Slides, Missing(CLIPBOARD);
        // part: Cmd-D and Delete act on the focus; songs and slides have their own (K20, K21).
        Menu::Duplicate => Slides, Command("object.duplicate");
        // part: as Duplicate (K21).
        Menu::Delete => Slides, Command("object.delete");
        Menu::SelectAll => Slides, WindowOnly(PICKED);
        Menu::DeselectAll => Slides, WindowOnly(PICKED);
        // part: songs only; `bible search` and `catalog search` for the rest of the find box (L5).
        Menu::Find => Songs, Command("search");
        // part: `weight=`, `italic=` and `underline=` set where the menu toggles; song slides only (E12).
        Menu::Bold => Slides, Command("slide.style");
        Menu::Italic => Slides, Command("slide.style");
        Menu::Underline => Slides, Command("slide.style");
        Menu::Bigger => Slides, Missing(SIZE_STEP);
        Menu::Smaller => Slides, Missing(SIZE_STEP);
        Menu::AlignLeft => Slides, Command("slide.style");
        Menu::AlignCenter => Slides, Command("slide.style");
        Menu::AlignRight => Slides, Command("slide.style");
        Menu::Justify => Slides, Command("slide.style");
        Menu::UpperCase => Slides, Missing(CASE);
        Menu::LowerCase => Slides, Missing(CASE);
        Menu::Capitalize => Slides, Missing(CASE);
        Menu::CopyStyle => Slides, Missing(STYLE_COPY);
        Menu::PasteStyle => Slides, Missing(STYLE_COPY);
        Menu::BringForward => Slides, Command("object.order");
        Menu::BringToFront => Slides, Command("object.order");
        Menu::SendBackward => Slides, Command("object.order");
        Menu::SendToBack => Slides, Command("object.order");
        Menu::Lock => Slides, Command("object.lock");
        // part: one object at a time (K23).
        Menu::UnlockAll => Slides, Command("object.lock");
        Menu::InsertText => Slides, Command("object.add");
        Menu::AlignObjects(_) => Slides, Missing(ALIGN);
        Menu::Flip(_) => Slides, Command("object.set");
        Menu::NewWindowedOutput => Screens, Command("screen.add");
        Menu::PasteMatchStyle => Slides, Missing(CLIPBOARD);
        // A picture or video from the media bin; a file on the computer goes in the bin first.
        Menu::InsertPicture => Slides, Command("object.add-media");
        Menu::InsertShape(_) => Slides, Command("object.add");
        Menu::ShowView => Show, Command("view");
        Menu::EditView => Show, Command("view");
        Menu::BibleView => Show, Command("view");
        Menu::ThemesView => Show, Command("view");
        Menu::ReflowView => Songs, Command("view.words");
        Menu::TimersTab => Show, Missing(VIEW_TAB);
        Menu::MessagesTab => Show, Missing(VIEW_TAB);
        Menu::PropsTab => Show, Missing(VIEW_TAB);
        Menu::MacrosTab => Show, Missing(VIEW_TAB);
        Menu::StageTab => Show, Missing(VIEW_TAB);
        Menu::AudioTab => Show, Missing(VIEW_TAB);
        Menu::MediaBin => Media, WindowOnly("shows or hides the media strip");
        // part: names the song; `status` says which one is up (R24).
        Menu::ShowLiveSong => Show, Command("select");
        Menu::GridView => Settings, Command("settings.set");
        Menu::EasyView => Settings, Command("settings.set");
        Menu::TableView => Settings, Command("settings.set");
        Menu::NextSlide => Show, Command("next");
        Menu::PreviousSlide => Show, Command("previous");
        Menu::ClearAll => Show, Command("clear");
        Menu::ClearSlide => Show, Command("clear");
        Menu::ClearMedia => Show, Command("clear");
        Menu::ClearProps => Show, Command("clear");
        Menu::ClearMessages => Show, Command("clear");
        Menu::ClearAudio => Show, Command("clear");
        Menu::ClearAnnouncements => Show, Command("clear");
        // part: the menu toggles; the command says on or off. So do the four after it.
        Menu::Audience => Show, Command("audience");
        Menu::Stage => Show, Command("stage");
        Menu::Continuous => Show, Command("continuous");
        Menu::TestBars => Screens, Command("test");
        Menu::TestGrid => Screens, Command("test");
        Menu::TestWhite => Screens, Command("test");
        Menu::IdentifyScreens => Screens, Command("identify");
        Menu::ConfigureScreens => Screens, Missing(VIEW_SETTINGS);
        Menu::StageLayouts => Stage, Missing(VIEW_EDITOR);
        Menu::Website => Settings, WindowOnly(BROWSER);
        Menu::ReportIssue => Settings, WindowOnly(BROWSER);
        Menu::WhatsNew => Settings, WindowOnly("this version's notes, for the operator to read");
        Menu::KeysOnButtons => Settings, Command("settings.set");
        // part: one batch and its playlist in the window; the command imports to a library (I1).
        Menu::Import => Import, Command("song.import");
        // part: the keys that run the show; the keys the app keeps and the menus' aren't listed (S53).
        Menu::KeysSheet => Settings, Command("keys");
        Menu::CheckForUpdates => Updates, Command("update.check");
    }
}

routes! {
    /// Going to a page of Settings. What each page holds is mapped by the requests below and by
    /// §1.17; going there is a view no command opens.
    of_pane, pane_arm, PANE_ARMS: Pane {
        Pane::Screens => Screens, Missing(VIEW_SETTINGS);
        Pane::PhoneScreens => Settings, Missing(VIEW_SETTINGS);
        Pane::Sound => Settings, Missing(VIEW_SETTINGS);
        Pane::Slides => Settings, Missing(VIEW_SETTINGS);
        Pane::Groups => Settings, Missing(VIEW_SETTINGS);
        Pane::Language => Settings, Missing(VIEW_SETTINGS);
        Pane::Integrations => Settings, Missing(VIEW_SETTINGS);
        Pane::AiAssistants => Settings, Missing(VIEW_SETTINGS);
        Pane::PhoneRemote => Remote, Missing(VIEW_SETTINGS);
        Pane::Keys => Settings, Missing(VIEW_SETTINGS);
        Pane::CommandLine => Settings, Missing(VIEW_SETTINGS);
        Pane::SongFiles => Import, Missing(VIEW_SETTINGS);
        Pane::About => Settings, Missing(VIEW_SETTINGS);
    }
}

routes! {
    /// The Format, Arrange and Insert menus' changes to the objects picked in the editor: a song's
    /// slide, a theme's template, a prop or a stage layout. The commands reach song slides only
    /// (`theme box` a template's word boxes); §3.3 names this family `object.*`.
    of_edit, edit_arm, EDIT_ARMS: EditRequest {
        // part: sets where the menu toggles (E12).
        EditRequest::Bold => Slides, Command("slide.style");
        EditRequest::Italic => Slides, Command("slide.style");
        EditRequest::Underline => Slides, Command("slide.style");
        EditRequest::Bigger => Slides, Missing(SIZE_STEP);
        EditRequest::Smaller => Slides, Missing(SIZE_STEP);
        EditRequest::Align(_) => Slides, Command("slide.style");
        EditRequest::UpperCase => Slides, Missing(CASE);
        EditRequest::LowerCase => Slides, Missing(CASE);
        EditRequest::Capitalize => Slides, Missing(CASE);
        EditRequest::CopyStyle => Slides, Missing(STYLE_COPY);
        EditRequest::PasteStyle => Slides, Missing(STYLE_COPY);
        EditRequest::BringForward => Slides, Command("object.order");
        EditRequest::BringToFront => Slides, Command("object.order");
        EditRequest::SendBackward => Slides, Command("object.order");
        EditRequest::SendToBack => Slides, Command("object.order");
        EditRequest::Lock => Slides, Command("object.lock");
        // part: one object at a time (K23).
        EditRequest::UnlockAll => Slides, Command("object.lock");
        EditRequest::DeselectAll => Slides, WindowOnly(PICKED);
        EditRequest::AddText => Slides, Command("object.add");
        EditRequest::AddShape(_) => Slides, Command("object.add");
        EditRequest::AlignObjects(_) => Slides, Missing(ALIGN);
        EditRequest::Flip(_) => Slides, Command("object.set");
    }
}

routes! {
    /// A change to a song's slides from the slide list, a slide's menu or a drop
    /// (`main.rs`, `SlideRequest`).
    of_slide, slide_arm, SLIDE_ARMS: SlideRequest {
        // part: one slide at a time, and not into a group (D6).
        SlideRequest::Move { .. } => Slides, Command("slide.move");
        // part: one slide at a time (D5).
        SlideRequest::DeleteMany(_) => Slides, Command("slide.delete");
        SlideRequest::PasteAfter(_) => Slides, Missing("`slide paste SONG after N`: slides copied from any song (D8)");
        // part: one item at a time.
        SlideRequest::InsertMedia { .. } => Slides, Command("slide.add-media");
        SlideRequest::InsertSlides { .. } => Slides, Command("slide.add-media");
        // part: needs words, and copies the last slide's layout, not this one's (D3).
        SlideRequest::AddAfter(_) => Slides, Command("slide.add");
        // part: one slide starts the group; the window takes every slide picked (E1).
        SlideRequest::Group(..) => Slides, Command("slide.group");
        // part: the slide menu's change to every slide picked (media; and transition, actions, go
        // to next, hot key, checked, paste style, each its own `slide …`), one slide at a time (F1-F8).
        SlideRequest::Edit(_) => Slides, Command("slide.media");
    }
}

routes! {
    /// The video controls. The same requests drive the Announcements layer's video, which the
    /// same commands reach with `--layer announcements` (`RowVideo`); the level is every video's.
    of_video, video_arm, VIDEO_ARMS: VideoRequest {
        // part: `video play` and `video pause` say which; the key toggles.
        VideoRequest::TogglePause => Media, Command("video.pause");
        // part: `video play` and `video pause` themselves; no key asks it.
        VideoRequest::Playing(_) => Media, Command("video.pause");
        VideoRequest::Restart => Media, Command("video.restart");
        VideoRequest::EndAction(_) => Media, Command("video.end");
        VideoRequest::StartsAt(_) => Media, Command("video.starts-at");
        VideoRequest::EndsAt(_) => Media, Command("video.ends-at");
        VideoRequest::MarkStart => Media, Command("video.starts-at");
        VideoRequest::MarkEnd => Media, Command("video.ends-at");
        // part: `reset` takes one point at a time (`video ends-at reset` too).
        VideoRequest::ResetPoints => Media, Command("video.starts-at");
        VideoRequest::Volume(_) => Media, Command("video.level-set");
        VideoRequest::Muted(_) => Media, Command("video.mute");
        VideoRequest::Seek(_) => Media, Command("video.seek");
        // part: one jump, where the window follows the drag.
        VideoRequest::Scrub(_) => Media, Command("video.seek");
    }
}

routes! {
    /// The Audio tab's player.
    of_audio, audio_arm, AUDIO_ARMS: AudioRequest {
        AudioRequest::Add => Media, Command("audio.add");
        AudioRequest::Play(_) => Media, Command("audio.play");
        AudioRequest::TogglePause => Media, Command("audio.pause");
        AudioRequest::Stop => Media, Command("audio.stop");
        // part: ±15 s (A7); Previous's restart of the track is `audio previous` too (A6).
        AudioRequest::Skip(_) => Media, Command("audio.seek");
        AudioRequest::Seek(_) => Media, Command("audio.seek");
        // part: up to 100 %, the window to 150 % (A11).
        AudioRequest::Volume(_) => Media, Command("audio.volume");
        AudioRequest::Mute(_) => Media, Command("audio.mute");
        // part: the track's row in the playlist shown, as the command takes it.
        AudioRequest::Remove(_) => Media, Command("audio.track.remove");
    }
}

routes! {
    /// The media bin, its media playlists and the video inputs' tiles.
    of_media, media_arm, MEDIA_ARMS: MediaRequest {
        MediaRequest::Choose => Media, Command("media.add");
        MediaRequest::AddInput(_) => Screens, Command("media.input.add");
        MediaRequest::NdiSource(..) => Screens, Command("media.input.set");
        MediaRequest::NdiMute(..) => Screens, Command("media.input.mute");
        MediaRequest::Rename(..) => Screens, Command("media.input.rename");
        MediaRequest::Locate(_) => Media, Missing("`media locate ITEM FILE`, at the computer (M6)");
        MediaRequest::CopyIn(_) => Media, Command("media.copy");
        MediaRequest::AddSamples => Media, Command("media.samples");
        // part: one item at a time (M10).
        MediaRequest::Delete(_) => Media, Command("media.delete");
        // part: one item at a time, and in All Media only (M2, M3).
        MediaRequest::Move(..) => Media, Command("media.move-to");
        MediaRequest::AddAsSlide(_) => Slides, Command("slide.add-media");
        MediaRequest::Look(..) => Media, Command("media.set");
        // part: the video playing only; the window sets any video's (M9).
        MediaRequest::AtEnd(..) => Media, Command("video.end");
        MediaRequest::PlayPlaylist(Some(_)) => Media, Command("media-playlist.play");
        MediaRequest::PlayPlaylist(None) => Media, Command("media-playlist.stop");
        MediaRequest::WatchFolder(_, true) => Media, Command("media-playlist.follow");
        MediaRequest::WatchFolder(_, false) => Media, Command("media-playlist.follow-off");
    }
}

routes! {
    /// A song's menu in the library.
    of_song, song_arm, SONG_ARMS: SongRequest {
        // From a playlist, the copy joins it as `--playlist P` puts it (L11).
        SongRequest::Duplicate { .. } => Songs, Command("song.duplicate");
    }
}

/// What the window leaves in its state for its loop to carry out, with no request of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftToDo {
    /// Delete on the songs picked out, once its question is answered yes
    /// (`HomeState::songs_to_delete`).
    DeleteSongs,
}

/// What `state` has left to do.
pub fn left_to_do(state: &crate::home::HomeState) -> Option<LeftToDo> {
    (!state.songs_to_delete.is_empty()).then_some(LeftToDo::DeleteSongs)
}

routes! {
    /// What the window leaves in its state to be done.
    of_left, left_arm, LEFT_ARMS: LeftToDo {
        // part: one song at a time.
        LeftToDo::DeleteSongs => Songs, Command("song.delete");
    }
}

routes! {
    /// How New Presentation starts.
    of_new_start, new_start_arm, NEW_START_ARMS: NewStart {
        // part: the sheet's theme, author, CCLI number and playlist take more commands (L1).
        NewStart::Words => Songs, Command("song.new-words");
        // part: the theme and template take `song theme` and `slide template` (L2).
        NewStart::Blank => Songs, Command("song.new-blank");
        // part: no name, theme or playlist (I7, I8).
        NewStart::Files => Import, Command("song.import");
    }
}

routes! {
    /// New Presentation's files: pictures, or a presentation file or a PDF.
    of_slides_choice, slides_choice_arm, SLIDES_CHOICE_ARMS: SlidesChoice {
        // part: loose pictures only as a folder (I7).
        SlidesChoice::Pictures => Import, Command("song.import");
        // part: no name, theme or playlist (I8).
        SlidesChoice::Presentation => Import, Command("song.import");
    }
}

routes! {
    /// The Theme Editor's list of themes, and a theme's end of song look.
    of_theme, theme_arm, THEME_ARMS: ThemeRequest {
        ThemeRequest::UseForSongs(_) => Themes, Command("theme.main");
        // part: the picker keeps the template's use for songs; the command is told it, `for=both`
        // or `for=bible` (B22).
        ThemeRequest::UseForBible(..) => Bible, Command("theme.template");
        // part: the copy isn't opened in the Theme Editor.
        ThemeRequest::Duplicate(_) => Themes, Command("theme.duplicate");
        // part: no `theme new`; a copy of the main theme (T1).
        ThemeRequest::New => Themes, Command("theme.duplicate");
        // part: `view themes` can't choose the theme (T2).
        ThemeRequest::Edit(_) => Themes, Command("view");
        ThemeRequest::Delete(_) => Themes, Command("theme.delete");
        ThemeRequest::Move(..) => Themes, Missing("`theme move THEME to N` (T3)");
        // part: the main theme's, as Settings' door sets it (`settings set end_look_…=`); a theme
        // open in the Theme Editor has no command (T11).
        ThemeRequest::EndLook(..) => Themes, Command("settings.set");
    }
}

routes! {
    /// A song pack to export, from a right-click menu.
    of_export, export_arm, EXPORT_ARMS: ExportRequest {
        ExportRequest::Songs(_) => Import, Command("song.export");
        ExportRequest::Playlist(_) => Import, Command("song.export");
    }
}

routes! {
    /// The switch over the Edit view's left column: what the editor edits.
    of_edit_kind, edit_kind_arm, EDIT_KIND_ARMS: EditKind {
        EditKind::Slides => Slides, Command("view");
        EditKind::Themes => Themes, Command("view");
        EditKind::Props => Props, Missing(VIEW_EDITOR);
        EditKind::Stage => Stage, Missing(VIEW_EDITOR);
    }
}

routes! {
    /// The editor's Add bar.
    of_add, add_arm, ADD_ARMS: AddKind {
        AddKind::Text => Slides, Command("object.add");
        AddKind::Shape => Slides, Command("object.add");
        AddKind::Picture => Slides, Command("object.add-media");
        AddKind::Web => Slides, Command("object.add-web");
        AddKind::Ndi => Slides, Command("object.add");
        AddKind::Mirror => Slides, Command("object.add");
        AddKind::Linked => Values, Command("object.add");
        AddKind::WordsBox => Themes,
            Missing("`theme box add THEME TEMPLATE WORDS`: `theme box` finds the boxes there (T13)");
        // part: only while the layout has no picture (G11).
        AddKind::Screen => Stage, Command("stage.picture");
    }
}

routes! {
    /// The Stage editor's list of layouts.
    of_stage_list, stage_list_arm, STAGE_LIST_ARMS: ListRequest {
        ListRequest::Open(_) => Stage, Missing(VIEW_EDITOR);
        ListRequest::New => Stage, Command("stage.layout-new");
        ListRequest::Duplicate(_) => Stage, Command("stage.layout-duplicate");
        ListRequest::Delete(_) => Stage, Command("stage.layout-delete");
        ListRequest::Move(..) => Stage, Command("stage.layout-move");
        ListRequest::MoveTo(..) => Stage, Command("stage.layout-move");
    }
}

routes! {
    /// Settings › Phone remote.
    of_remote, remote_arm, REMOTE_ARMS: RemoteRequest {
        RemoteRequest::Switch(_) => Remote, Command("remote.switch");
        RemoteRequest::Port(_) => Remote, Command("remote.port");
        RemoteRequest::Password(_) => Remote, Command("remote.password");
        // part: `remote password`, then `remote on`.
        RemoteRequest::FirstPassword(_) => Remote, Command("remote.password");
        RemoteRequest::Forget(_) => Remote, Command("remote.forget");
        RemoteRequest::ForgetAll => Remote, Command("remote.forget");
        RemoteRequest::Disconnect(_) => Remote, Command("remote.disconnect");
        RemoteRequest::NewCertificate => Remote, Command("remote.certificate-new");
        // The Overlays card: the listener on this computer, and a browser source's pairing.
        RemoteRequest::Overlays(OverlaysAsk::Local(_)) => Remote, Command("remote.overlays-switch");
        RemoteRequest::Overlays(OverlaysAsk::Pair(true)) => Remote, Command("remote.overlays-pair");
        RemoteRequest::Overlays(OverlaysAsk::Pair(false)) => Remote, Command("remote.overlays-pair-off");
    }
}

routes! {
    /// The backdrop, from Settings › Screens or a media item's menu.
    of_backdrop, backdrop_arm, BACKDROP_ARMS: BackdropRequest {
        BackdropRequest::Item(_) => Screens, Command("backdrop.set");
        BackdropRequest::File(_) => Screens, Command("backdrop.set");
        // The file window, then the file chosen.
        BackdropRequest::AskFile => Screens, Command("backdrop.set");
        BackdropRequest::Remove => Screens, Command("backdrop.clear");
    }
}

routes! {
    /// Settings › Phone screens (AirPlay).
    of_mirror, mirror_arm, MIRROR_ARMS: MirrorRequest {
        MirrorRequest::Switch(_) => Settings, Command("mirror.switch");
        MirrorRequest::Name(_) => Settings, Command("mirror.name");
        MirrorRequest::Ask(_) => Settings, Command("mirror.ask");
        MirrorRequest::Stop => Settings, Command("mirror.stop");
    }
}

routes! {
    /// Settings › Integrations › VoxLive.
    of_voxlive, voxlive_arm, VOXLIVE_ARMS: VoxLiveRequest {
        VoxLiveRequest::Connect(_) => Settings, Command("voxlive.connect");
        VoxLiveRequest::Disconnect => Settings, Command("voxlive.disconnect");
        VoxLiveRequest::Refresh => Settings, Command("voxlive.refresh");
        VoxLiveRequest::ReadKey => Settings, Command("voxlive.retry");
        VoxLiveRequest::OpenLook(_) => Settings, Command("voxlive.look");
        VoxLiveRequest::SaveLook { anyway: false } => Settings, Command("voxlive.look-set");
        VoxLiveRequest::SaveLook { anyway: true } => Settings,
            Missing("`voxlive look N … --anyway`: mine over a change made there (S23)");
        VoxLiveRequest::CloseLook => Settings, WindowOnly("closes the look page; what wasn't saved is let go");
    }
}

routes! {
    /// Settings › Integrations › Canva.
    of_canva, canva_arm, CANVA_ARMS: CanvaRequest {
        CanvaRequest::SignIn(..) => Settings, Command("canva.connect");
        CanvaRequest::ReadSignIn => Settings, Command("canva.retry");
        CanvaRequest::Import => Settings, Command("canva.import");
        CanvaRequest::Stop => Settings, Command("canva.stop");
        CanvaRequest::Disconnect => Settings, Command("canva.disconnect");
        CanvaRequest::Design(_) => Settings, Command("canva.presentation");
        // part: by sending the link again (S30).
        CanvaRequest::ReadPages => Settings, Command("canva.presentation");
        CanvaRequest::Divider(_) => Settings, Command("canva.divider");
        CanvaRequest::SyncNow => Settings, Command("canva.sync");
        CanvaRequest::OldScriptOff => Settings, Missing("say the old sync script is switched off (S28)");
    }
}

routes! {
    /// Settings › Integrations › TimelyChurch.
    of_timelychurch, timelychurch_arm, TIMELYCHURCH_ARMS: TimelyChurchRequest {
        TimelyChurchRequest::Connect { .. } => Settings, Command("timelychurch.connect");
        TimelyChurchRequest::CheckNow => Settings, Command("timelychurch.check");
        TimelyChurchRequest::Disconnect => Settings, Command("timelychurch.disconnect");
    }
}

routes! {
    /// The setup walkthrough's own request.
    of_setup, setup_arm, SETUP_ARMS: SetupRequest {
        SetupRequest::ChooseSongFiles => Import, Command("song.import");
    }
}

routes! {
    /// A prop's card in the Props tab, or the Edit view's list of props.
    of_prop, prop_arm, PROP_ARMS: PropAsk {
        PropAsk::Show(true) => Props, Command("prop.show");
        PropAsk::Show(false) => Props, Command("prop.hide");
        // part: the editor opened on the prop; its objects are `object … prop PROP`.
        PropAsk::Edit => Props, Command("object.set");
        PropAsk::Rename => Props, Command("prop.rename");
        PropAsk::Duplicate => Props, Command("prop.duplicate");
        PropAsk::AutoClear(_) => Props, Command("prop.set");
        PropAsk::Delete => Props, Command("prop.delete");
        PropAsk::New => Props, Command("prop.new");
        PropAsk::Move(_) => Props, Command("prop.move");
    }
}

routes! {
    /// A playlist item's row, its bar over the slides, or its menu.
    of_item, item_arm, ITEM_ARMS: ItemAsk {
        ItemAsk::Open(_) => Playlists, Command("playlist.go");
        ItemAsk::Earlier(_) => Playlists, Command("playlist.move");
        ItemAsk::Later(_) => Playlists, Command("playlist.move");
        ItemAsk::Remove(_) => Playlists, Command("playlist.remove");
        ItemAsk::Rename(_) => Playlists, Missing("a header's or placeholder's name in a playlist (Y14)");
        ItemAsk::Fill(..) => Playlists, Command("playlist.fill");
        ItemAsk::Bible(_) => Playlists, Command("playlist.go");
    }
}

routes! {
    /// Theme versions: the switch beside Continuous, and the Theme Editor's.
    of_version, version_arm, VERSION_ARMS: VersionAsk {
        VersionAsk::Use { version: Some(_), .. } => Themes, Command("version.use");
        VersionAsk::Use { version: None, .. } => Themes, Command("version.off");
        VersionAsk::Keep(_) => Themes, Command("version.keep");
        VersionAsk::Add { .. } => Themes, Command("version.add");
        VersionAsk::AddCopy { .. } => Themes, Command("theme.template-copy-to");
        VersionAsk::Rename { .. } => Themes, Command("version.rename");
        VersionAsk::Remove { .. } => Themes, Command("version.remove");
    }
}

routes! {
    /// What a key asks of the app rather than the window (`keys.rs`).
    of_key_ask, key_ask_arm, KEY_ASK_ARMS: KeyAsk {
        KeyAsk::Audience => Show, Command("audience");
        KeyAsk::LiveMenu => Show, WindowOnly("opens the menu of the slide on screen; each item is its own row (R23)");
    }
}

routes! {
    /// The song catalog's languages, in Settings.
    of_catalog, catalog_arm, CATALOG_ARMS: CatalogAsk {
        CatalogAsk::Download(_) => Settings, Command("catalog.download");
        CatalogAsk::Remove(_) => Settings, Command("catalog.remove");
        CatalogAsk::Look(_) => Settings, Command("catalog.sizes");
    }
}

routes! {
    /// The Free Songbooks window.
    of_songbook, songbook_arm, SONGBOOK_ARMS: SongbookAsk {
        SongbookAsk::Install(_) => Songs, Command("songbook.install");
        SongbookAsk::Remove(_) => Songs, Command("songbook.remove");
    }
}

routes! {
    /// Find songs on this computer.
    of_find_songs, find_songs_arm, FIND_SONGS_ARMS: FindAsk {
        FindAsk::Find => Import, Command("songs.find");
        FindAsk::Stop => Import, Missing("stop a search under way: only a new one stops it (I19); or an import");
        FindAsk::AnotherFolder => Import, Command("songs.find");
        FindAsk::Import => Import, Command("songs.find-import");
        FindAsk::TakeBack(_) => Import, Command("songs.find-undo");
    }
}

routes! {
    /// A click among the Bible page's books, chapters and verses.
    of_bible_choice, bible_choice_arm, BIBLE_CHOICE_ARMS: BibleChoice {
        BibleChoice::Book(_) => Bible, Command("bible");
        BibleChoice::Chapter(_) => Bible, Command("bible");
        // A passage for a shift-click; with `--show` for a double-click (B7-B9).
        BibleChoice::Verse { .. } => Bible, Command("bible");
    }
}

routes! {
    /// The Updates row of Settings › About.
    of_update, update_arm, UPDATE_ARMS: UpdateAct {
        UpdateAct::Check => Updates, Command("update.check");
        // part: the check gives the link; nothing opens it (U2).
        UpdateAct::Open(_) => Updates, Command("update.check");
        UpdateAct::Install => Updates, Command("update.install");
        // part: a command never clears the screens for it: `clear`, then `update install`.
        UpdateAct::ClearAndInstall => Updates, Command("update.install");
        UpdateAct::InstallAnyway => Updates, WindowOnly("answers the row's own question: no copy could be made, and the person at the computer goes on without one");
        UpdateAct::KeepScreens => Updates, WindowOnly("answers the row's own question: nothing changes");
        UpdateAct::Cancel => Updates, Command("update.cancel");
        UpdateAct::Agree => Updates, Command("update.agree");
        UpdateAct::Disagree => Updates, Command("update.agree");
    }
}

routes! {
    /// The NDI row: installing, updating and removing NDI.
    of_ndi, ndi_arm, NDI_ARMS: NdiAct {
        NdiAct::Open => Settings, Missing(NDI);
        NdiAct::Check => Settings, Missing(NDI);
        NdiAct::Update => Settings, Missing(NDI);
        NdiAct::Cancel => Settings, Missing(NDI);
        NdiAct::Install => Settings, Missing(NDI);
        NdiAct::ClearFirst => Settings, Missing(NDI);
        NdiAct::KeepScreens => Settings, WindowOnly("answers the row's own question: nothing changes");
    }
}

routes! {
    /// Something played on the Announcements layer.
    of_announce, announce_arm, ANNOUNCE_ARMS: Announce {
        Announce::Song(_) => Show, Command("announce");
        Announce::Media(_) => Show, Command("announce.media");
        Announce::MediaPlaylist(_) => Show, Command("announce.media-playlist");
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::mem::discriminant;
    use std::path::PathBuf;
    use std::time::Duration;

    use sp_model::{Align, EndLook, ImageFit, Shape, Slide, Uuid, VideoEnd};

    use super::*;
    use crate::commands::catalog::CATALOG;

    /// One window action as the map routes it.
    struct Mapped {
        from: &'static str,
        words: &'static str,
        area: Area,
        route: Route,
    }

    /// The actions of one enum, one for each arm its examples take, with the number of its
    /// variants among them. Every arm must be taken by an example, and name one variant.
    fn mapped<T>(
        from: &'static str,
        examples: impl IntoIterator<Item = T>,
        of: fn(&T) -> Route,
        arm: fn(&T) -> Arm,
        arms: &[&'static str],
    ) -> (Vec<Mapped>, usize) {
        let mut taken = BTreeMap::new();
        let mut variants = Vec::new();
        for example in examples {
            let took = arm(&example);
            assert_eq!(of(&example), took.route, "{from}: {}", took.words);
            let variant = discriminant(&example);
            if !variants.contains(&variant) {
                variants.push(variant);
            }
            taken.entry(took.words).or_insert(took);
        }
        let untaken: Vec<_> = arms.iter().filter(|words| !taken.contains_key(*words)).collect();
        assert!(untaken.is_empty(), "{from}: no example takes {untaken:?}; add one to the tests");
        let shared: Vec<_> = arms.iter().filter(|words| words.contains('|')).collect();
        assert!(shared.is_empty(), "{from}: one arm for each variant, so the counts are of actions: {shared:?}");
        // A wildcard or a bare binding would take any variant to come, unmapped.
        let wild: Vec<_> = arms.iter().filter(|words| !words.contains("::")).collect();
        assert!(wild.is_empty(), "{from}: every arm names its variant, no wildcard: {wild:?}");
        let rows = arms
            .iter()
            .map(|words| {
                let took = taken[words];
                Mapped { from, words: took.words, area: took.area, route: took.route }
            })
            .collect();
        (rows, variants.len())
    }

    const ID: Uuid = Uuid::nil();

    /// Every enum's actions, with its number of variants.
    fn every() -> Vec<(Vec<Mapped>, usize)> {
        vec![
            mapped(
                "KeyAction",
                KeyAction::ALL.into_iter().chain([KeyAction::StageLayout(ID), KeyAction::RunMacro(ID)]),
                of_key,
                key_arm,
                KEY_ARMS,
            ),
            mapped(
                "menubar::Action",
                crate::menubar::labelled_items().into_iter().map(|(a, _)| a),
                of_menu,
                menu_arm,
                MENU_ARMS,
            ),
            mapped("settings::Pane", Pane::all(), of_pane, pane_arm, PANE_ARMS),
            mapped("EditRequest", edit_requests(), of_edit, edit_arm, EDIT_ARMS),
            mapped("SlideRequest", slide_requests(), of_slide, slide_arm, SLIDE_ARMS),
            mapped("VideoRequest", video_requests(), of_video, video_arm, VIDEO_ARMS),
            mapped("AudioRequest", audio_requests(), of_audio, audio_arm, AUDIO_ARMS),
            mapped("MediaRequest", media_requests(), of_media, media_arm, MEDIA_ARMS),
            mapped("SongRequest", [SongRequest::Duplicate { item: None }], of_song, song_arm, SONG_ARMS),
            mapped("LeftToDo", left_to_do(&songs_deleted()), of_left, left_arm, LEFT_ARMS),
            mapped(
                "NewStart",
                [NewStart::Words, NewStart::Blank, NewStart::Files],
                of_new_start,
                new_start_arm,
                NEW_START_ARMS,
            ),
            mapped(
                "SlidesChoice",
                [SlidesChoice::Pictures, SlidesChoice::Presentation],
                of_slides_choice,
                slides_choice_arm,
                SLIDES_CHOICE_ARMS,
            ),
            mapped("ThemeRequest", theme_requests(), of_theme, theme_arm, THEME_ARMS),
            mapped(
                "ExportRequest",
                [ExportRequest::Songs(vec![0]), ExportRequest::Playlist(0)],
                of_export,
                export_arm,
                EXPORT_ARMS,
            ),
            mapped(
                "EditKind",
                [EditKind::Slides, EditKind::Themes, EditKind::Props, EditKind::Stage],
                of_edit_kind,
                edit_kind_arm,
                EDIT_KIND_ARMS,
            ),
            mapped("add_bar::Kind", AddKind::ALL, of_add, add_arm, ADD_ARMS),
            mapped("stage_editor::ListRequest", stage_list_requests(), of_stage_list, stage_list_arm, STAGE_LIST_ARMS),
            mapped("remote::Request", remote_requests(), of_remote, remote_arm, REMOTE_ARMS),
            mapped("backdrop::Request", backdrop_requests(), of_backdrop, backdrop_arm, BACKDROP_ARMS),
            mapped("mirror::Request", mirror_requests(), of_mirror, mirror_arm, MIRROR_ARMS),
            mapped("integrations::Request", voxlive_requests(), of_voxlive, voxlive_arm, VOXLIVE_ARMS),
            mapped("canva::Request", canva_requests(), of_canva, canva_arm, CANVA_ARMS),
            mapped(
                "timelychurch::Request",
                timelychurch_requests(),
                of_timelychurch,
                timelychurch_arm,
                TIMELYCHURCH_ARMS,
            ),
            mapped("setup::SetupRequest", [SetupRequest::ChooseSongFiles], of_setup, setup_arm, SETUP_ARMS),
            mapped("live_tabs::PropAsk", prop_asks(), of_prop, prop_arm, PROP_ARMS),
            mapped("studio::ItemAsk", item_asks(), of_item, item_arm, ITEM_ARMS),
            mapped("versions::Ask", version_asks(), of_version, version_arm, VERSION_ARMS),
            mapped("keys::Ask", [KeyAsk::Audience, KeyAsk::LiveMenu], of_key_ask, key_ask_arm, KEY_ASK_ARMS),
            mapped("songbooks::Ask", catalog_asks(), of_catalog, catalog_arm, CATALOG_ARMS),
            mapped(
                "free_songbooks::Ask",
                [SongbookAsk::Install("a"), SongbookAsk::Remove("a")],
                of_songbook,
                songbook_arm,
                SONGBOOK_ARMS,
            ),
            mapped("find_songs::Ask", find_asks(), of_find_songs, find_songs_arm, FIND_SONGS_ARMS),
            mapped("bible_page::Choice", bible_choices(), of_bible_choice, bible_choice_arm, BIBLE_CHOICE_ARMS),
            mapped("updates::Act", update_acts(), of_update, update_arm, UPDATE_ARMS),
            mapped("ndi_download::row::Act", ndi_acts(), of_ndi, ndi_arm, NDI_ARMS),
            mapped(
                "announcements::Announce",
                [Announce::Song(0), Announce::Media(ID), Announce::MediaPlaylist(ID)],
                of_announce,
                announce_arm,
                ANNOUNCE_ARMS,
            ),
        ]
    }

    /// The window's state once Delete on two songs was answered yes.
    fn songs_deleted() -> crate::home::HomeState {
        crate::home::HomeState { songs_to_delete: vec![0, 1], ..crate::home::HomeState::default() }
    }

    fn edit_requests() -> Vec<EditRequest> {
        use EditRequest as E;
        vec![
            E::Bold,
            E::Italic,
            E::Underline,
            E::Bigger,
            E::Smaller,
            E::Align(Align::Left),
            E::UpperCase,
            E::LowerCase,
            E::Capitalize,
            E::CopyStyle,
            E::PasteStyle,
            E::BringForward,
            E::BringToFront,
            E::SendBackward,
            E::SendToBack,
            E::Lock,
            E::UnlockAll,
            E::DeselectAll,
            E::AddText,
            E::AddShape(Shape::ALL[0]),
            E::AlignObjects(0),
            E::Flip(true),
        ]
    }

    fn slide_requests() -> Vec<SlideRequest> {
        use SlideRequest as S;
        let slide = || Slide::new(Vec::new());
        vec![
            S::Move { slides: vec![0], to: 1, after: false },
            S::DeleteMany(vec![0]),
            S::PasteAfter(vec![slide()]),
            S::InsertMedia { items: vec![0], after: true },
            S::InsertSlides { slides: vec![slide()], after: true },
            S::AddAfter(vec![slide()]),
            S::Group(vec![0], "Chorus".to_owned()),
            S::Edit(vec![(0, slide())]),
        ]
    }

    fn video_requests() -> Vec<VideoRequest> {
        use VideoRequest as V;
        vec![
            V::TogglePause,
            V::Playing(true),
            V::Restart,
            V::EndAction(VideoEnd::Stop),
            V::StartsAt(Some(1.0)),
            V::EndsAt(None),
            V::MarkStart,
            V::MarkEnd,
            V::ResetPoints,
            V::Volume(80),
            V::Muted(true),
            V::Seek(1.0),
            V::Scrub(1.0),
        ]
    }

    fn audio_requests() -> Vec<AudioRequest> {
        use AudioRequest as A;
        vec![
            A::Add,
            A::Play(ID),
            A::TogglePause,
            A::Stop,
            A::Skip(15.0),
            A::Seek(Duration::ZERO),
            A::Volume(0.8),
            A::Mute(true),
            A::Remove(ID),
        ]
    }

    fn media_requests() -> Vec<MediaRequest> {
        use MediaRequest as M;
        vec![
            M::Choose,
            M::AddInput("Camera".to_owned()),
            M::NdiSource(ID, "Camera".to_owned()),
            M::NdiMute(ID, true),
            M::Rename(ID, "Camera".to_owned()),
            M::Locate(ID),
            M::CopyIn(ID),
            M::AddSamples,
            M::Delete(vec![0]),
            M::Move(vec![0], 1),
            M::AddAsSlide(0),
            M::Look(0, ImageFit::Fit, false),
            M::AtEnd(ID, VideoEnd::Loop),
            M::PlayPlaylist(Some(ID)),
            M::PlayPlaylist(None),
            M::WatchFolder(ID, true),
            M::WatchFolder(ID, false),
        ]
    }

    fn theme_requests() -> Vec<ThemeRequest> {
        use ThemeRequest as T;
        vec![
            T::UseForSongs(0),
            T::UseForBible(0, 0),
            T::Duplicate(0),
            T::New,
            T::Edit(0),
            T::Delete(0),
            T::Move(0, 1),
            T::EndLook(ID, EndLook::default()),
        ]
    }

    fn stage_list_requests() -> Vec<ListRequest> {
        use ListRequest as L;
        vec![L::Open(0), L::New, L::Duplicate(0), L::Delete(0), L::Move(0, true), L::MoveTo(0, 1)]
    }

    fn remote_requests() -> Vec<RemoteRequest> {
        use RemoteRequest as R;
        vec![
            R::Switch(true),
            R::Port(4316),
            R::Password("a password".to_owned()),
            R::FirstPassword("a password".to_owned()),
            R::Forget("a device".to_owned()),
            R::ForgetAll,
            R::Disconnect(1),
            R::NewCertificate,
            R::Overlays(OverlaysAsk::Local(true)),
            R::Overlays(OverlaysAsk::Pair(true)),
            R::Overlays(OverlaysAsk::Pair(false)),
        ]
    }

    fn backdrop_requests() -> Vec<BackdropRequest> {
        use BackdropRequest as B;
        vec![B::Item(ID), B::File(PathBuf::from("sunrise.jpg")), B::AskFile, B::Remove]
    }

    fn mirror_requests() -> Vec<MirrorRequest> {
        use MirrorRequest as M;
        vec![M::Switch(true), M::Name("Sanctuary".to_owned()), M::Ask(true), M::Stop]
    }

    fn voxlive_requests() -> Vec<VoxLiveRequest> {
        use VoxLiveRequest as V;
        vec![
            V::Connect("a key".to_owned()),
            V::Disconnect,
            V::Refresh,
            V::ReadKey,
            V::OpenLook("1".to_owned()),
            V::SaveLook { anyway: false },
            V::SaveLook { anyway: true },
            V::CloseLook,
        ]
    }

    fn canva_requests() -> Vec<CanvaRequest> {
        use CanvaRequest as C;
        vec![
            C::SignIn("an id".to_owned(), "a secret".to_owned()),
            C::ReadSignIn,
            C::Import,
            C::Stop,
            C::Disconnect,
            C::Design("a link".to_owned()),
            C::ReadPages,
            C::Divider("a page".to_owned()),
            C::SyncNow,
            C::OldScriptOff,
        ]
    }

    fn timelychurch_requests() -> Vec<TimelyChurchRequest> {
        use TimelyChurchRequest as T;
        vec![T::Connect { code: "a code".to_owned() }, T::CheckNow, T::Disconnect]
    }

    fn prop_asks() -> Vec<PropAsk> {
        use PropAsk as P;
        vec![
            P::Show(true),
            P::Show(false),
            P::Edit,
            P::Rename,
            P::Duplicate,
            P::AutoClear(Some(10)),
            P::Delete,
            P::New,
            P::Move(true),
        ]
    }

    fn item_asks() -> Vec<ItemAsk> {
        use ItemAsk as I;
        vec![I::Open(0), I::Earlier(1), I::Later(0), I::Remove(0), I::Rename(0), I::Fill(0, 0), I::Bible(0)]
    }

    fn version_asks() -> Vec<VersionAsk> {
        use VersionAsk as V;
        vec![
            V::Use { version: Some(ID), keep: false },
            V::Use { version: None, keep: false },
            V::Keep(true),
            V::Add { theme: 0, name: "Offering".to_owned(), from: vec![0] },
            V::AddCopy { theme: 0, version: ID, from: 0 },
            V::Rename { version: ID, name: "Giving".to_owned() },
            V::Remove { theme: 0, version: ID },
        ]
    }

    fn catalog_asks() -> Vec<CatalogAsk> {
        use CatalogAsk as C;
        vec![C::Download(vec!["en".to_owned()]), C::Remove("en".to_owned()), C::Look(vec!["en".to_owned()])]
    }

    fn find_asks() -> Vec<FindAsk> {
        use FindAsk as F;
        vec![F::Find, F::Stop, F::AnotherFolder, F::Import, F::TakeBack(ID)]
    }

    fn bible_choices() -> Vec<BibleChoice> {
        use BibleChoice as B;
        vec![B::Book(0), B::Chapter(1), B::Verse { verse: 1, shift: false, double: true }]
    }

    fn update_acts() -> Vec<UpdateAct> {
        use UpdateAct as U;
        vec![
            U::Check,
            U::Open("a page".to_owned()),
            U::Install,
            U::InstallAnyway,
            U::ClearAndInstall,
            U::KeepScreens,
            U::Cancel,
            U::Agree,
            U::Disagree,
        ]
    }

    fn ndi_acts() -> Vec<NdiAct> {
        use NdiAct as N;
        vec![N::Open, N::Check, N::Update, N::Cancel, N::Install, N::ClearFirst, N::KeepScreens]
    }

    #[test]
    fn every_arm_has_an_example_and_names_one_variant() {
        let every = every();
        assert!(every.iter().all(|(rows, variants)| !rows.is_empty() && *variants > 0));
        for row in every.iter().flat_map(|(rows, _)| rows) {
            if let Missing(note) | WindowOnly(note) = row.route {
                assert!(!note.trim().is_empty(), "{}: {} has no note", row.from, row.words);
            }
        }
    }

    #[test]
    fn every_command_is_a_row_of_the_catalog() {
        let ids: BTreeSet<&str> = CATALOG.iter().map(|spec| spec.id).collect();
        let unknown: Vec<String> = every()
            .iter()
            .flat_map(|(rows, _)| rows)
            .filter_map(|row| match row.route {
                Command(id) if !ids.contains(id) => Some(format!("{}: {} → {id}", row.from, row.words)),
                Command(_) | Missing(_) | WindowOnly(_) => None,
            })
            .collect();
        assert!(unknown.is_empty(), "no such command in the catalog: {unknown:#?}");
    }

    /// `sp menu ITEM` acts on whatever the window has picked and says it was done when nothing
    /// was (§1.2), so no action is routed to it.
    #[test]
    fn no_action_is_routed_to_the_menu_command() {
        let to_menu: Vec<String> = every()
            .iter()
            .flat_map(|(rows, _)| rows)
            .filter_map(|row| match row.route {
                Command(id @ ("menu" | "menu.choose")) => Some(format!("{}: {} → {id}", row.from, row.words)),
                Command(_) | Missing(_) | WindowOnly(_) => None,
            })
            .collect();
        assert!(to_menu.is_empty(), "{to_menu:#?}");
    }

    /// The counts of `Command`, `Missing` and `WindowOnly`, per enum and per part of the window,
    /// printed for the plan (`--nocapture`).
    #[test]
    fn counts_per_enum_and_per_area() {
        #[derive(Default, Clone, Copy)]
        struct Count {
            command: usize,
            missing: usize,
            window: usize,
        }
        impl Count {
            fn add(&mut self, route: Route) {
                match route {
                    Command(_) => self.command += 1,
                    Missing(_) => self.missing += 1,
                    WindowOnly(_) => self.window += 1,
                }
            }
            fn line(self, name: &str) -> String {
                let total = self.command + self.missing + self.window;
                format!("| {name} | {} | {} | {} | {total} |\n", self.command, self.missing, self.window)
            }
        }
        // Its section in §1, as numbers, for the order: 1.3 before 1.10.
        fn order(area: Area) -> (u32, u32) {
            let (major, minor) = area.section().split_once('.').expect("a section is 1.N");
            (major.parse().expect("a number"), minor.parse().expect("a number"))
        }

        let every = every();
        let mut out = String::from("\nPer enum (variants, arms)\n\n| Enum | Command | Missing | WindowOnly | Arms |\n");
        out.push_str("|---|---|---|---|---|\n");
        // Every area the catalog has, so that one no arm is in shows as none.
        let mut areas: BTreeMap<(u32, u32), (Area, Count)> =
            CATALOG.iter().map(|spec| (order(spec.area), (spec.area, Count::default()))).collect();
        let mut total = Count::default();
        for (rows, variants) in &every {
            let mut count = Count::default();
            for row in rows {
                count.add(row.route);
                total.add(row.route);
                // In the part of the window the arm names, which may not be its command's area.
                areas.entry(order(row.area)).or_insert((row.area, Count::default())).1.add(row.route);
            }
            out.push_str(&count.line(&format!("{} ({variants} variants)", rows[0].from)));
        }
        out.push_str(&total.line("**Total**"));
        out.push_str("\nPer area (§1)\n\n| § | Area | Command | Missing | WindowOnly | Total |\n");
        out.push_str("|---|---|---|---|---|---|\n");
        for (area, count) in areas.values() {
            out.push_str(&count.line(&format!("{} | {area:?}", area.section())));
        }
        out.push_str(&total.line(" | **Total**"));
        println!("{out}");
        let summed: usize = areas.values().map(|(_, c)| c.command + c.missing + c.window).sum();
        assert_eq!(summed, total.command + total.missing + total.window);
    }
}
