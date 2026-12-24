//! The app's own state, taken in for a check on the window's thread: quick, and only read.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sp_model::{Announced, MediaItem, ObjectKind, ShowAction, Slide, Theme, Uuid};

use super::sound::HARDLY;
use super::{
    Area, Deck, DeckUse, Facts, Fault, FileKind, FileUse, Finding, Goto, Known, Plays, Unchecked, items_words,
};
use crate::file_facts::FileFacts;
use crate::home::{HomeState, Pane};
use crate::i18n::{quoted, tf, tk};
use crate::media::{self, Unavailable};
use crate::ndi_in::Why;
use crate::notices::Kind as Notice;
use crate::room::link::LinkStatus;
use crate::screens::{Health, HealthState, Kind, Output};
use crate::service::{Item, ShowWith};

/// Whether this computer plays a video, from what the app knows of the file (`file_facts`): the media
/// bin's own look at it, and whether playing it failed. Nothing is decoded for the check: a video
/// nobody has looked at yet, or whose look couldn't tell, is said to be unchecked.
fn plays(files: &FileFacts, path: &Path, name: &str) -> Plays {
    match (files.marks(path), files.failure(path)) {
        (Some(marks), _) if marks.cant.is_some() => Plays::No(marks.said(name)),
        (_, Some(why)) => Plays::No(why.to_owned()),
        (Some(marks), _) if marks.slow || marks.silent => Plays::Poorly(marks.said(name)),
        _ if files.known_to_play(path) => Plays::Yes,
        _ => Plays::Unknown,
    }
}

/// What is said of a video that only FFmpeg plays, on a computer without it.
pub(super) fn needs_ffmpeg(name: &str) -> String {
    let name = crate::i18n::quoted(name);
    let why = media::ffmpeg_advice();
    tf("ready.video_cant_play", "This computer can't play {name}. {why}", &[("name", &name), ("why", &why)])
}

/// The facts as they are put together.
struct Gather<'a> {
    show: &'a sp_engine::Show,
    state: &'a HomeState,
    themes: Themes<'a>,
    facts: Facts,
    /// Whether a video with this ending needs FFmpeg that isn't here.
    needs_ffmpeg: HashMap<String, bool>,
    /// The inputs asked about already.
    inputs: HashSet<String>,
    themes_seen: HashSet<Uuid>,
    /// The songs, props and messages looked at already: a slide may start the song it is in.
    songs_seen: HashSet<usize>,
    layers_seen: HashSet<Uuid>,
    web_pages: u64,
    videos: bool,
}

impl<'a> Gather<'a> {
    fn new(show: &'a sp_engine::Show, state: &'a HomeState, themes: Themes<'a>) -> Self {
        Gather {
            show,
            state,
            themes,
            facts: Facts { timers: state.timers.clone(), ..Facts::default() },
            needs_ffmpeg: HashMap::new(),
            inputs: HashSet::new(),
            themes_seen: HashSet::new(),
            songs_seen: HashSet::new(),
            layers_seen: HashSet::new(),
            web_pages: 0,
            videos: false,
        }
    }

    fn found(&mut self, fault: Fault, goto: Goto) {
        self.facts.report.findings.push(Finding { fault, goto });
    }

    fn unchecked(&mut self, unchecked: Unchecked) {
        self.facts.report.unchecked.push(unchecked);
    }

    fn file(&mut self, path: PathBuf, name: String, goto: Goto) {
        let files = &self.state.files;
        // (A video whose check hasn't answered yet isn't known to be bad.)
        let unreadable = files.unavailable(&path) == Some(Unavailable::Unreadable) && !files.unchecked(&path);
        let video = media::is_video(&path);
        self.videos |= video;
        let known = if video {
            let ending = path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default();
            let plays = plays(files, &path, &name);
            if matches!(plays, Plays::No(_) | Plays::Poorly(_)) {
                Known::Video(plays)
            } else if *self.needs_ffmpeg.entry(ending).or_insert_with(|| media::needs_missing_ffmpeg(&path)) {
                Known::Video(Plays::No(needs_ffmpeg(&name)))
            } else if unreadable {
                Known::Unreadable
            } else {
                Known::Video(plays)
            }
        } else if unreadable {
            Known::Unreadable
        } else {
            Known::Nothing
        };
        let kind = if video { FileKind::Video } else { FileKind::Picture };
        self.facts.files.push(FileUse { path, name, kind, known, goto });
    }

    /// A media bin item: its file, or the input it shows.
    fn media(&mut self, item: &MediaItem, goto: Goto) {
        if item.ndi.is_some() {
            match item.ndi_source() {
                Some(source) => self.input(source, &item.name, goto),
                None => self.found(Fault::InputGone { name: item.name.clone() }, goto),
            }
            return;
        }
        self.file(item.path.clone(), item.name.clone(), goto);
    }

    /// A camera, a capture card or an NDI source, by what the app already sees of it: it is
    /// never opened for the check, so whether it gives a picture is known only of one that
    /// doesn't.
    fn input(&mut self, source: &str, name: &str, goto: Goto) {
        if !self.inputs.insert(source.to_owned()) {
            return;
        }
        let ndi = &self.state.ndi;
        let name = if name.trim().is_empty() { crate::ndi_in::menu_name(source) } else { name.to_owned() };
        if crate::ndi_in::is_capture(source) && self.facts.camera.is_none() {
            self.facts.camera = Some((name.clone(), goto));
        }
        let why = ndi.why(source);
        // Said once for every camera, by what the system says of the permission.
        if matches!(why, Some(Why::Refused | Why::Restricted | Why::Asking)) {
            return;
        }
        if ndi.gone(source) || ndi.unavailable_for(source) || why.is_some() {
            self.found(Fault::InputGone { name }, goto);
        } else if ndi.found(source) {
            self.unchecked(Unchecked::InputPicture { name });
        } else {
            self.unchecked(Unchecked::InputNotLooked { name });
        }
    }

    fn media_playlist(&mut self, id: Uuid, name: &str, goto: Goto) {
        let state = self.state;
        let Some(list) = state.media_playlists.iter().find(|list| list.id == id) else {
            self.found(Fault::ListGone { name: name.to_owned() }, goto);
            return;
        };
        let mut any = false;
        for path in list.files_on() {
            any = true;
            match self.show.media().iter().find(|item| item.path == *path) {
                Some(item) => self.media(item, goto),
                None => {
                    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    self.file(path.clone(), name, goto);
                }
            }
        }
        if !any {
            self.found(Fault::ListEmpty { name: list.name.clone() }, goto);
        }
    }

    /// Whether what an action starts is still there. What it shows is looked at with the rest: a
    /// prop's and a message's words, a song's slides, a picture or a video.
    fn starts(&mut self, action: &ShowAction, goto: Goto) -> bool {
        let (show, state) = (self.show, self.state);
        let list = |id: &Uuid| state.media_playlists.iter().any(|list| list.id == *id);
        match action {
            ShowAction::Clear { .. } | ShowAction::Audience { .. } | ShowAction::CanvaSync => true,
            ShowAction::Message { id, .. } => match state.messages.iter().find(|message| message.id == *id) {
                Some(message) => {
                    let deck = Deck::Message { words: message.text.clone(), look: message.look };
                    self.layer(*id, &message.name, deck, goto);
                    true
                }
                None => false,
            },
            ShowAction::Prop { id, .. } => match state.props.iter().find(|prop| prop.id == *id) {
                Some(prop) => {
                    if self.layer(*id, &prop.name, Deck::Prop(Box::new(prop.slide.clone())), goto) {
                        self.objects(prop.slide.objects.iter(), goto);
                    }
                    true
                }
                None => false,
            },
            ShowAction::Timer { id, .. } => state.timers.iter().any(|timer| timer.id == *id),
            ShowAction::Song { key } | ShowAction::Announce { what: Announced::Song { key } } => {
                match crate::studio::playlist_song(show, state, key) {
                    Some(index) => {
                        if !self.songs_seen.contains(&index) {
                            self.song(index, None, goto, None);
                        }
                        true
                    }
                    None => false,
                }
            }
            ShowAction::Media { id } | ShowAction::Announce { what: Announced::Media { id } } => {
                match show.media().iter().find(|item| item.id == *id) {
                    Some(item) => {
                        self.media(item, goto);
                        true
                    }
                    None => false,
                }
            }
            ShowAction::Announce { what: Announced::MediaPlaylist { id } } => {
                let there = list(id);
                if there {
                    self.media_playlist(*id, "", goto);
                }
                there
            }
            ShowAction::Version { id, .. } => id.is_none_or(|id| state.versions.iter().any(|version| version.id == id)),
        }
    }

    /// What lies over the slides, once: false when it was looked at already.
    fn layer(&mut self, id: Uuid, name: &str, deck: Deck, goto: Goto) -> bool {
        if !self.layers_seen.insert(id) {
            return false;
        }
        let theme = self.themes.main.clone();
        self.facts.decks.push(DeckUse {
            goto,
            own: false,
            name: name.to_owned(),
            deck,
            theme,
            version: None,
            screen: None,
        });
        true
    }

    /// What a slide's objects show: pictures, videos, inputs and web pages.
    fn objects<'o>(&mut self, objects: impl Iterator<Item = &'o sp_model::Object>, goto: Goto) {
        for object in objects.filter(|object| !object.hidden) {
            match &object.kind {
                ObjectKind::Image { file, .. } if !file.is_empty() => {
                    let named = |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned());
                    let Some(path) = crate::images::resolve(file) else { continue };
                    let name = object_file_name(object).or_else(|| named(&path)).unwrap_or_default();
                    self.file(path, name, goto);
                }
                ObjectKind::Ndi { source, .. } if !source.is_empty() => self.input(source, "", goto),
                ObjectKind::Web { url } if !url.is_empty() => self.web_pages += 1,
                _ => {}
            }
        }
    }

    /// One slide's own things; says whether everything it starts is there.
    fn slide(&mut self, slide: &Slide, goto: Goto) -> bool {
        self.objects(slide.objects.iter(), goto);
        let state = self.state;
        let mut there = true;
        for action in &slide.actions {
            there &= self.starts(action, goto);
        }
        for id in &slide.macros {
            match state.macros.iter().find(|made| made.id == *id) {
                Some(made) => {
                    for action in &made.actions {
                        there &= self.starts(action, goto);
                    }
                }
                None => there = false,
            }
        }
        there
    }

    /// A theme's own pictures, once for each theme.
    fn theme(&mut self, theme: &Theme, goto: Goto) {
        if !self.themes_seen.insert(theme.id) {
            return;
        }
        if let Some(path) = theme.background_picture.as_deref().and_then(crate::images::resolve) {
            let name = theme.background_picture_name.clone().unwrap_or_else(|| theme.name.clone());
            self.file(path, name, goto);
        }
        for template in theme.all_templates() {
            self.objects(template.objects.iter(), goto);
        }
    }
}

fn object_file_name(object: &sp_model::Object) -> Option<String> {
    match &object.kind {
        ObjectKind::Image { file_name, .. } => file_name.clone().filter(|name| !name.is_empty()),
        _ => None,
    }
}

/// The themes a playlist's items are shown in.
#[derive(Clone, Copy)]
struct Themes<'a> {
    main: &'a Arc<Theme>,
    bible: &'a Arc<Theme>,
    others: &'a [Arc<Theme>],
}

impl Gather<'_> {
    fn item(&mut self, at: usize, item: &Item) {
        let goto = Goto::Item(at, None);
        let (show, state) = (self.show, self.state);
        match item {
            Item::Header { .. } => {}
            Item::Placeholder { name } => self.found(Fault::PlaceLeft { name: name.clone() }, goto),
            Item::Media { id, name } => match show.media().iter().find(|media| media.id == *id) {
                Some(media) => self.media(media, goto),
                None => self.found(Fault::MediaGone { name: name.clone() }, goto),
            },
            Item::MediaPlaylist { id, name } => self.media_playlist(*id, name, goto),
            Item::Passage(saved) => {
                let theme = self.themes.bible;
                self.theme(theme, goto);
                self.deck(DeckUse {
                    goto,
                    own: true,
                    name: item.title().to_owned(),
                    deck: Deck::Passage(Box::new(state.bible.passage_to_make(saved))),
                    theme: theme.clone(),
                    version: saved.show_with.map(|with: ShowWith| with.version),
                    screen: None,
                });
            }
            Item::Song { key, title, show_with } => match crate::studio::playlist_song(show, state, key) {
                Some(_) if key == crate::voxlive::ITEM_KEY => self.unchecked(Unchecked::Captions),
                Some(index) => self.song(index, show_with.map(|with| with.version), goto, Some(at)),
                None => self.found(Fault::SongGone { name: title.clone() }, goto),
            },
        }
    }

    /// A song's slides, and what they show and start: an item's (`item`, its place), or one that
    /// a slide starts.
    fn song(&mut self, index: usize, version: Option<Uuid>, goto: Goto, item: Option<usize>) {
        self.songs_seen.insert(index);
        let (show, state) = (self.show, self.state);
        let Some(song) = show.presentations().get(index) else { return };
        if state.voxlive_slot == Some(index) {
            self.unchecked(Unchecked::Captions);
            return;
        }
        let mut order = song.order();
        order.sort_unstable();
        order.dedup();
        let (mut any, mut broken) = (false, None);
        for place in order {
            if let Some((_, slide)) = song.slide(place).filter(|(_, slide)| slide.enabled) {
                any = true;
                let slide_goto = item.map_or(goto, |at| Goto::Item(at, Some(place)));
                if !self.slide(slide, slide_goto) {
                    broken = broken.or(Some(slide_goto));
                }
            }
        }
        if !any {
            self.found(Fault::NothingToShow { name: song.title.clone() }, goto);
        }
        if let Some(broken) = broken {
            self.found(Fault::StartsGone { name: song.title.clone() }, broken);
        }
        let themes = self.themes;
        let theme = crate::theme_store::presentation_theme(song.theme, themes.main, themes.others);
        if song.theme.is_some_and(|own| own != theme.id) {
            self.found(Fault::ThemeGone { name: song.title.clone() }, goto);
        }
        self.theme(theme, goto);
        self.deck(DeckUse {
            goto,
            own: item.is_some(),
            name: song.title.clone(),
            deck: Deck::Song(Arc::clone(song)),
            theme: theme.clone(),
            version,
            screen: None,
        });
    }

    /// Slides to measure, in their usual look and in that of each audience screen with a theme of
    /// its own.
    fn deck(&mut self, deck: DeckUse) {
        let others = self.themes.others;
        for screen in self.state.screens.iter().filter(|screen| screen.kind == Kind::Audience && !screen.is_off()) {
            let own = screen.theme.and_then(|own| others.iter().find(|theme| theme.id == own));
            if let Some(theme) = own.filter(|theme| theme.id != deck.theme.id) {
                let again = match &deck.deck {
                    Deck::Song(song) => Deck::Song(song.clone()),
                    Deck::Passage(passage) => Deck::Passage(Box::new(self.state.bible.passage_to_make(&passage.saved))),
                    Deck::Prop(_) | Deck::Message { .. } => continue,
                };
                self.facts.decks.push(DeckUse {
                    deck: again,
                    theme: theme.clone(),
                    screen: Some(screen.name.clone()),
                    name: deck.name.clone(),
                    ..deck
                });
            }
        }
        self.facts.decks.push(deck);
    }

    /// Every item of a playlist, and that there are any.
    fn items(&mut self, items: &[Item]) {
        for (at, item) in items.iter().enumerate() {
            self.item(at, item);
        }
        if items.iter().all(|item| matches!(item, Item::Header { .. })) {
            self.found(Fault::PlaylistEmpty, Goto::Playlist);
        }
        self.facts.report.checked.push((Area::Playlist, items_words(items.len())));
        if self.web_pages > 0 {
            self.unchecked(Unchecked::WebPages { count: self.web_pages });
        }
    }

    /// The screens set up, by how each is doing now, and what is on them already.
    fn screens(&mut self, health: &[(Uuid, Health)], up: crate::on_screen::OnScreen) {
        let state = self.state;
        let settings = Goto::Settings(Pane::Screens);
        let (mut audience_off, mut stage_off) = (false, false);
        // Whether the congregation sees the slides somewhere, or something else says already
        // why it mayn't.
        let (mut going_out, mut said) = (false, false);
        let mut only_windows = Vec::new();
        for screen in &state.screens {
            let name = screen.name.clone();
            let audience = screen.kind == Kind::Audience;
            let Some((_, health)) = health.iter().find(|(id, _)| *id == screen.id) else {
                self.unchecked(Unchecked::ScreenStarting { name });
                said |= audience;
                continue;
            };
            let reason = health.reason.unwrap_or_default();
            match (health.state, reason) {
                (HealthState::Good, _) => {
                    let named = |(key, english): (&'static str, &'static str), place: &str| {
                        tf(key, english, &[("screen", &quoted(&name)), ("place", &quoted(place))])
                    };
                    let seen = match &screen.output {
                        // With no second display it is put in a window beside the operator's own.
                        Output::Automatic => {
                            self.found(Fault::OnlyInWindow { name, automatic: true }, settings);
                            said |= audience;
                            continue;
                        }
                        Output::Window => {
                            if audience {
                                only_windows.push(name.clone());
                            }
                            tf("ready.seen.window", "{screen} in a window here", &[("screen", &quoted(&name))])
                        }
                        Output::Display(display) => named(tk("ready.seen.display", "{screen} on {place}"), display),
                        Output::Ndi(sent) => named(tk("ready.seen.ndi", "{screen} over NDI, as {place}"), sent),
                        Output::DeckLink(out) => named(tk("ready.seen.display", "{screen} on {place}"), &out.device),
                        // Good, and yet nowhere: never taken for a screen that shows.
                        Output::Off => {
                            self.found(Fault::Screen { name, reason: "no_output" }, settings);
                            continue;
                        }
                    };
                    going_out |= audience && screen.look.slides && screen.output != Output::Window;
                    self.facts.report.checked.push((Area::Screens, seen));
                }
                (HealthState::Starting, _) => {
                    said |= audience;
                    self.unchecked(Unchecked::ScreenStarting { name });
                }
                (_, "quiet_run") => {
                    said |= audience;
                    self.unchecked(Unchecked::QuietCopy { name });
                }
                (_, "kind_off") => {
                    match screen.kind {
                        Kind::Audience => audience_off = true,
                        Kind::Stage => stage_off = true,
                    }
                    // Off, but its display can be seen to be there or not all the same.
                    if let Output::Display(display) = &screen.output
                        && !state.displays.iter().any(|have| have.is_named(display))
                    {
                        self.found(Fault::Screen { name, reason: "display_disconnected" }, settings);
                    }
                }
                _ => {
                    let fault = Fault::Screen { name, reason };
                    said |= audience && fault.level() == super::Level::Fix;
                    self.found(fault, settings);
                }
            }
            if audience
                && let Some(own) = screen.theme
                && !self.themes.others.iter().any(|theme| theme.id == own)
            {
                self.found(Fault::ScreenThemeGone { name: screen.name.clone() }, settings);
            }
        }
        if !going_out && !said && !audience_off {
            if state.screens.iter().all(|screen| screen.output == Output::Off) {
                self.found(Fault::NoScreens, settings);
            } else if only_windows.is_empty() {
                self.found(Fault::NoAudience, settings);
            }
            for name in only_windows {
                self.found(Fault::OnlyInWindow { name, automatic: false }, settings);
            }
        }
        if audience_off {
            self.found(Fault::AudienceOff, Goto::Window(super::Control::Audience));
        }
        if stage_off {
            self.found(Fault::StageOff, settings);
        }
        if state.test_pattern.is_some() {
            let at_the_right = crate::studio::pattern_line_shows(state);
            let goto = if at_the_right { Goto::Window(super::Control::Playing) } else { settings };
            self.found(Fault::TestPattern { at_the_right }, goto);
        }
        if state.identify {
            self.found(Fault::Identify, Goto::Window(super::Control::Playing));
        }
        if !up.is_empty() {
            self.found(Fault::StillOn { what: up.words() }, Goto::Window(super::Control::ClearAll));
        }
        self.stages();
    }

    /// The stage screens' layouts: what they show besides the words, and the words measured in
    /// them with the slides.
    fn stages(&mut self) {
        let state = self.state;
        if !state.stage_on {
            return;
        }
        let goto = Goto::Settings(Pane::Screens);
        self.objects(crate::stage::shown_objects(state).iter(), goto);
        let mut seen = HashSet::new();
        for screen in state.screens.iter().filter(|screen| screen.kind == Kind::Stage && !screen.is_off()) {
            let layout = crate::stage::layout_for(&state.stage_layouts, screen.stage_layout);
            if seen.insert(layout.id) {
                self.facts.stages.push((screen.name.clone(), layout.into_owned()));
            }
        }
    }

    /// The boxes in other rooms this computer drives, by what their links last heard. None is
    /// asked what its own display shows, which no box can say.
    fn rooms<'r>(&mut self, rooms: impl Iterator<Item = (&'r str, LinkStatus)>) {
        for (name, status) in rooms {
            let name = name.to_owned();
            if status.let_go {
                self.unchecked(Unchecked::RoomLetGo { name });
            } else if !status.connected {
                self.found(Fault::RoomNotConnected { name }, Goto::Again);
            } else {
                if !status.missing.is_empty() || !status.left_out.is_empty() || status.unknown_objects > 0 {
                    self.found(Fault::RoomLacks { name: name.clone() }, Goto::Again);
                }
                self.unchecked(Unchecked::RoomDisplay { name });
            }
        }
    }

    /// SoftPresenter's own levels, and the music of the audio playlist shown. After the items,
    /// which say whether there is a video.
    fn sound(&mut self) {
        let state = self.state;
        let shown = state.audio.playlists.get(state.audio.current);
        let tracks = shown.map_or(&[][..], |list| &list.tracks[..]);
        if !tracks.is_empty() && (state.audio_muted_from.is_some() || state.audio_volume < HARDLY) {
            self.found(Fault::AppSoundOff, Goto::Audio);
        }
        if self.videos && f32::from(state.video_level) / 100.0 < HARDLY {
            let percent = u64::from(state.video_level);
            self.found(Fault::VideoSoundOff { percent }, Goto::Settings(Pane::Sound));
        }
        if let Some(shown) = shown.filter(|_| !tracks.is_empty()) {
            let words = tf("ready.seen.music", "The audio playlist {name}", &[("name", &quoted(&shown.name))]);
            self.facts.report.checked.push((Area::Files, words));
        }
        let others = state.audio.playlists.iter().enumerate();
        if others.filter(|(at, _)| *at != state.audio.current).any(|(_, list)| !list.tracks.is_empty()) {
            let shown = shown.map_or_else(String::new, |list| list.name.clone());
            self.unchecked(Unchecked::OtherMusic { shown });
        }
        self.facts.files.extend(tracks.iter().map(|track| FileUse {
            path: track.path.clone(),
            name: track.name.clone(),
            kind: FileKind::Sound,
            known: Known::Nothing,
            goto: Goto::Audio,
        }));
    }

    /// The sound desk and the switcher, by what their connections last said (`gear`'s own
    /// words of them); one that isn't set up is left out.
    fn gear(&mut self, desk: &serde_json::Value, switcher: &serde_json::Value) {
        let off = |part: &serde_json::Value| part["status"] != "off" && part["connected"] != true;
        let settings = Goto::Settings(Pane::Integrations);
        if off(desk) {
            self.found(Fault::DeskOff, settings);
        }
        if off(switcher) {
            self.found(Fault::SwitcherOff, settings);
        }
    }

    /// The notices nobody has read, and what couldn't be saved.
    fn notices(&mut self, unsaved: bool) {
        let waits = |notice: &&crate::notices::Notice| match notice.kind {
            Notice::Question => true,
            Notice::Trouble | Notice::Warning => !notice.seen,
            Notice::Info | Notice::Update => false,
        };
        let count = self.state.notices.entries().filter(waits).count() as u64;
        if unsaved {
            self.found(Fault::NotSaved, Goto::Notices);
        }
        if count > 0 {
            self.found(Fault::Notices { count }, Goto::Notices);
        }
        self.facts.report.checked.push((Area::Notices, Area::Notices.name().to_owned()));
    }
}

impl crate::App {
    /// Everything a check of a playlist begins with (its place in the list), or `None` before the
    /// window's state is there. Only reads.
    pub(super) fn ready_facts(&self, list: usize) -> Option<Facts> {
        let state = &self.running.as_ref()?.home_state;
        let playlist = state.services.list.get(list)?;
        let up = self.on_screen();
        let themes = Themes { main: &self.theme, bible: &self.theme_for_bible, others: &self.theme_arcs };
        let mut gather = Gather::new(&self.show, state, themes);
        gather.facts.report.playlist = playlist.name.clone();
        gather.facts.report.items = playlist.items.len();
        gather.facts.live = !up.is_empty() || state.test_pattern.is_some();
        gather.facts.fonts = state.fonts.clone();
        gather.facts.access = state.camera.access();
        gather.screens(&self.screen_health, up);
        gather.rooms(self.rooms.links.iter().map(|link| (link.room.name.as_str(), link.status())));
        gather.items(&playlist.items);
        gather.sound();
        // Nothing is sent to either: only what their connections hold is read.
        gather.gear(&self.gear.mixer_part(), &self.gear.atem_part());
        gather.notices(self.retries.any() || !self.held_songs.is_empty() || !self.held_themes.is_empty());
        Some(gather.facts)
    }
}

#[cfg(test)]
mod tests;
