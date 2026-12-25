//! The app's own state, taken in for a check on the window's thread: quick, and only read.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sp_model::{Announced, MediaItem, ObjectKind, ShowAction, Slide, Theme, Uuid};

use super::sound::HARDLY;
use super::{
    Area, Deck, DeckUse, Facts, Fault, FileKind, FileUse, Finding, Goto, Known, Plays, Unchecked, items_words,
};
use crate::file_facts::FileFacts;
use crate::home::{HomeState, Pane, TestPicture};
use crate::i18n::{quoted, t, tf, tk, tn};
use crate::media::{self, Unavailable};
use crate::ndi_in::Why;
use crate::notices::Kind as Notice;
use crate::room::link::LinkStatus;
use crate::screens::{Health, HealthState, Kind, Output};
use crate::service::{Item, ShowWith};
use crate::wall_test::WallTest;

/// Whether this computer plays a video, from what the app knows of the file (`file_facts`): the media
/// bin's own look at it, and whether playing it failed. Nothing is decoded for the check: a video
/// nobody has looked at yet, or whose look couldn't tell, is said to be unchecked.
fn plays(files: &FileFacts, path: &Path, name: &str) -> Plays {
    match (files.marks(path), files.failure(path)) {
        (Some(marks), _) if marks.cant.is_some() => Plays::No(marks.said(name)),
        // (A player's own words may name the whole path, which a reply doesn't tell.)
        (_, Some(why)) => Plays::No(why.replace(&*path.to_string_lossy(), name)),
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

/// The media bin and the library, each gone through once for a look, however much of it the playlist
/// names: this is done on the window's thread, and every second while the answer is on show.
#[derive(Default)]
struct Library<'a> {
    by_path: OnceCell<HashMap<&'a Path, &'a MediaItem>>,
    by_id: OnceCell<HashMap<Uuid, &'a MediaItem>>,
    songs: OnceCell<HashMap<&'a str, usize>>,
    /// How many times one of them was gone through.
    #[cfg(test)]
    walks: std::cell::Cell<usize>,
}

impl<'a> Library<'a> {
    fn walked(&self) {
        #[cfg(test)]
        self.walks.set(self.walks.get() + 1);
    }

    fn at_path(&self, show: &'a sp_engine::Show, path: &Path) -> Option<&'a MediaItem> {
        let bin = self.by_path.get_or_init(|| {
            self.walked();
            show.media().iter().rev().map(|item| (item.path.as_path(), item)).collect()
        });
        bin.get(path).copied()
    }

    fn item(&self, show: &'a sp_engine::Show, id: Uuid) -> Option<&'a MediaItem> {
        let bin = self.by_id.get_or_init(|| {
            self.walked();
            show.media().iter().rev().map(|item| (item.id, item)).collect()
        });
        bin.get(&id).copied()
    }

    /// A song by what a playlist or a slide calls it, as [`crate::studio::playlist_song`] finds it, which
    /// is asked for the few that aren't there by their key.
    fn song(&self, show: &sp_engine::Show, state: &'a HomeState, key: &str) -> Option<usize> {
        let songs = self.songs.get_or_init(|| {
            self.walked();
            state.song_keys.iter().enumerate().rev().map(|(at, key)| (key.as_str(), at)).collect()
        });
        let found = songs.get(key).copied().filter(|at| crate::studio::playlist_may_name(state, *at));
        found.or_else(|| crate::studio::playlist_song(show, state, key))
    }
}

/// How many receive an NDI screen, as far as it matters here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Receivers {
    None,
    Some,
    /// NDI doesn't say.
    Unknown,
}

/// The facts as they are put together.
struct Gather<'a> {
    library: Library<'a>,
    /// Who receives each screen sent over NDI; one that isn't here is unknown.
    receivers: HashMap<Uuid, Receivers>,
    show: &'a sp_engine::Show,
    state: &'a HomeState,
    themes: Themes<'a>,
    facts: Facts,
    /// The inputs asked about already.
    inputs: HashSet<String>,
    themes_seen: HashSet<Uuid>,
    /// The layouts of a theme looked at already, by the theme's id and their own.
    layouts_seen: HashSet<(Uuid, Uuid)>,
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
            library: Library::default(),
            receivers: HashMap::new(),
            inputs: HashSet::new(),
            themes_seen: HashSet::new(),
            layouts_seen: HashSet::new(),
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
        let video = media::is_video(&path);
        self.videos |= video;
        let known = match files.unavailable(&path) {
            Some(Unavailable::Missing) => Known::Missing,
            Some(Unavailable::Copying) => Known::Copying,
            unavailable => {
                // (A video whose check hasn't answered yet isn't known to be bad.)
                let unreadable = unavailable == Some(Unavailable::Unreadable) && !files.unchecked(&path);
                let plays = video.then(|| plays(files, &path, &name));
                match plays {
                    Some(plays @ (Plays::No(_) | Plays::Poorly(_))) => Known::Video(plays),
                    _ if unreadable => Known::Unreadable,
                    Some(plays) => Known::Video(plays),
                    None => Known::Nothing,
                }
            }
        };
        let kind = if video { FileKind::Video } else { FileKind::Picture };
        let looked = files.looked(&path);
        self.facts.files.push(FileUse { path, name, kind, known, looked, goto, list: None });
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
        if crate::ndi_in::is_airplay(source) {
            self.airplay(goto);
            return;
        }
        let ndi = &self.state.ndi;
        let name = if name.trim().is_empty() { crate::ndi_in::menu_name(source) } else { name.to_owned() };
        if crate::ndi_in::is_device(source) && self.facts.camera.is_none() {
            self.facts.camera = Some((name.clone(), goto));
        }
        let why = ndi.why(source);
        // Said once for every camera, by what the system says of the permission.
        if matches!(why, Some(Why::Refused | Why::Restricted | Why::Asking)) {
            return;
        }
        if ndi.unavailable_for(source) && !ndi.getting_ready() {
            self.found(Fault::NdiMissing { name }, goto);
        } else if ndi.gone(source) || why.is_some() {
            self.found(Fault::InputGone { name }, goto);
        } else if ndi.found(source) {
            self.unchecked(Unchecked::InputPicture { name });
        } else {
            self.unchecked(Unchecked::InputNotLooked { name });
        }
    }

    /// AirPlay, where something shows it: by its tile or in a box. With nothing that does, how it is
    /// set matters to nobody, as no device can put itself on a screen. What the check says elsewhere
    /// isn't said here: a device that waits to be let in is a question in the notices, and its
    /// screen being shown is what is still on. Its tile's sound key is left out as every input's is:
    /// somebody set it.
    fn airplay(&mut self, goto: Goto) {
        let settings = Goto::Settings(Pane::PhoneScreens);
        let state = self.state;
        let Some(airplay) = &state.ndi.airplay else {
            return self.found(Fault::AirPlayMissing, goto);
        };
        if !airplay.on {
            return self.found(Fault::AirPlayOff, settings);
        }
        if state.mirror.problem.is_some() {
            return self.found(Fault::AirPlayTrouble, settings);
        }
        let mut seen = |words: &'static str| self.facts.report.checked.push((Area::Files, words.to_owned()));
        // Set so by somebody, who was told then what it means: named, and no fault each week.
        if !state.mirror.ask {
            seen(t("ready.seen.airplay_open", "AirPlay lets any device on this network in without asking you"));
        }
        if airplay.device.is_some() {
            seen(t("ready.seen.airplay", "AirPlay: a device is showing its screen"));
        } else {
            self.unchecked(Unchecked::AirPlayWaiting);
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
            match self.library.at_path(self.show, path) {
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
                        self.objects(prop.slide.objects.iter(), None, goto);
                    }
                    true
                }
                None => false,
            },
            ShowAction::Timer { id, .. } => state.timers.iter().any(|timer| timer.id == *id),
            ShowAction::Song { key } | ShowAction::Announce { what: Announced::Song { key } } => {
                match self.library.song(show, state, key) {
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
                match self.library.item(show, *id) {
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
            last_row: None,
        });
        true
    }

    /// What a slide's objects show: pictures, videos, inputs and web pages. Those of a layout are named
    /// with its `theme`.
    fn objects<'o>(&mut self, objects: impl Iterator<Item = &'o sp_model::Object>, theme: Option<&str>, goto: Goto) {
        for object in objects.filter(|object| !object.hidden) {
            match &object.kind {
                ObjectKind::Image { file, .. } if !file.is_empty() => {
                    let named = |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned());
                    let Some(path) = crate::images::resolve(file) else { continue };
                    let name = object_file_name(object).or_else(|| named(&path)).unwrap_or_default();
                    let name = theme.map_or_else(|| name.clone(), |theme| in_theme(&name, theme));
                    self.file(path, name, goto);
                }
                ObjectKind::Ndi { source, .. } if !source.is_empty() => self.input(source, "", goto),
                ObjectKind::Mirror { .. } => self.input(sp_model::AIRPLAY_SOURCE, "", goto),
                ObjectKind::Web { url } if !url.is_empty() => self.web_pages += 1,
                _ => {}
            }
        }
    }

    /// One slide's own things; says whether everything it starts is there.
    fn slide(&mut self, slide: &Slide, goto: Goto) -> bool {
        self.objects(slide.objects.iter(), None, goto);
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

    /// The picture behind every slide of a theme, once for each theme. It is put right in the theme.
    fn theme(&mut self, theme: &Theme) {
        if !self.themes_seen.insert(theme.id) {
            return;
        }
        if let Some(path) = theme.background_picture.as_deref().and_then(crate::images::resolve) {
            let file = || path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let name = in_theme(&theme.background_picture_name.clone().unwrap_or_else(file), &theme.name);
            self.file(path, name, Goto::Theme(theme.id));
        }
    }

    /// What the theme's layouts show that slides of this deck are drawn with, each once: a layout no
    /// slide uses is nobody's trouble.
    fn layouts(&mut self, deck: &Deck, theme: &Theme, version: Option<Uuid>) {
        if theme.all_templates().all(|template| template.objects.is_empty()) {
            return;
        }
        let used: Vec<&sp_model::ThemeTemplate> = match deck {
            Deck::Song(song) => shown_slides(song)
                .filter_map(|(_, slide)| {
                    let versioned = version.and_then(|version| theme.version_template_for(slide, version));
                    versioned.or_else(|| theme.template_for(slide))
                })
                .collect(),
            // Its slides are made on the check's thread, and all of them for the Bible's layout.
            Deck::Passage(_) => {
                let own = version.and_then(|version| theme.versions.iter().find(|have| have.id == version));
                let own = own.and_then(|version| version.templates.iter().find(|template| template.bible));
                own.or_else(|| theme.templates.get(theme.bible_template_index())).into_iter().collect()
            }
            Deck::Prop(_) | Deck::Message { .. } => return,
        };
        for template in used {
            if self.layouts_seen.insert((theme.id, template.id)) {
                self.objects(template.objects.iter(), Some(&theme.name), Goto::Theme(theme.id));
            }
        }
    }
}

/// A file by its name and the theme that shows it.
fn in_theme(file: &str, theme: &str) -> String {
    tf("ready.in_theme", "{file} in the theme {theme}", &[("file", file), ("theme", theme)])
}

/// A song's slides that are shown, each once, with their places.
fn shown_slides(song: &sp_model::Presentation) -> impl Iterator<Item = (usize, &Slide)> {
    let mut order = song.order();
    order.sort_unstable();
    order.dedup();
    order.into_iter().filter_map(|at| Some((at, song.slide(at)?.1))).filter(|(_, slide)| slide.enabled)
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
            Item::Media { id, name } => match self.library.item(show, *id) {
                Some(media) => self.media(media, goto),
                None => self.found(Fault::MediaGone { name: name.clone() }, goto),
            },
            Item::MediaPlaylist { id, name } => self.media_playlist(*id, name, goto),
            Item::Passage(saved) => {
                let theme = self.themes.bible;
                self.theme(theme);
                self.deck(DeckUse {
                    goto,
                    own: true,
                    name: item.title().to_owned(),
                    deck: Deck::Passage(Box::new(state.bible.passage_to_make(saved))),
                    theme: theme.clone(),
                    version: saved.show_with.map(|with: ShowWith| with.version),
                    screen: None,
                    last_row: None,
                });
            }
            Item::Song { key, title, show_with } => match self.library.song(show, state, key) {
                Some(_) if key == crate::voxlive::ITEM_KEY => self.unchecked(Unchecked::Captions),
                Some(index) => self.song(index, show_with.map(|with| with.version), goto, Some(at)),
                None => self.found(Fault::SongGone { name: title.clone() }, goto),
            },
        }
    }

    /// A song's slides, and what they show and start: an item's (`item`, its place), or one that
    /// a slide starts.
    fn song(&mut self, index: usize, version: Option<Uuid>, goto: Goto, item: Option<usize>) {
        // The same song again in the playlist has the same faults: each is told of once.
        let first = self.songs_seen.insert(index);
        let (show, state) = (self.show, self.state);
        let Some(song) = show.presentations().get(index) else { return };
        if state.voxlive_slot == Some(index) {
            self.unchecked(Unchecked::Captions);
            return;
        }
        let (mut any, mut broken) = (false, None);
        for (place, slide) in shown_slides(song) {
            any = true;
            let slide_goto = item.map_or(goto, |at| Goto::Item(at, Some(place)));
            if first && !self.slide(slide, slide_goto) {
                broken = broken.or(Some(slide_goto));
            }
        }
        if first && !any {
            self.found(Fault::NothingToShow { name: song.title.clone() }, goto);
        }
        if let Some(broken) = broken {
            self.found(Fault::StartsGone { name: song.title.clone() }, broken);
        }
        let themes = self.themes;
        let theme = crate::theme_store::presentation_theme(song.theme, themes.main, themes.others);
        if first && song.theme.is_some_and(|own| own != theme.id) {
            self.found(Fault::ThemeGone { name: song.title.clone() }, goto);
        }
        self.theme(theme);
        // A screen whose own theme is another shows the words in other sizes.
        let own_theme = |id: Uuid| id != theme.id && themes.others.iter().any(|other| other.id == id);
        self.deck(DeckUse {
            last_row: crate::screens::letters_needed(&state.screens, own_theme),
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
                self.layouts(&again, theme, deck.version);
                self.facts.decks.push(DeckUse {
                    deck: again,
                    theme: theme.clone(),
                    screen: Some(screen.name.clone()),
                    last_row: None,
                    name: deck.name.clone(),
                    ..deck
                });
            }
        }
        let theme = deck.theme.clone();
        self.layouts(&deck.deck, &theme, deck.version);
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
        // One the congregation surely has before it, and those switched off or sent nowhere.
        let (mut in_the_room, mut put_off) = (false, Vec::new());
        // The room's own screen: the first for the audience that isn't a key, as everywhere in the app.
        let room = state.screens.iter().find(|one| one.kind == Kind::Audience && one.look.key_of.is_none());
        let room = room.map(|one| one.id);
        for (at, screen) in state.screens.iter().enumerate() {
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
                    let part = screen.used_part();
                    let size = state.screen_sizes.get(at).copied().flatten();
                    if part.zip(size).is_some_and(|(part, size)| !part.fits(size)) {
                        self.found(Fault::PartDoesntFit { name: name.clone() }, Goto::Screen(screen.id));
                    }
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
                        Output::Ndi(sent) => match self.receivers.get(&screen.id).copied() {
                            Some(Receivers::Some) => named(tk("ready.seen.ndi", "{screen} over NDI, as {place}"), sent),
                            Some(Receivers::None) => {
                                said |= audience;
                                self.found(Fault::NobodyReceives { name }, settings);
                                self.screen_theme(screen);
                                continue;
                            }
                            None | Some(Receivers::Unknown) => {
                                said |= audience;
                                self.unchecked(Unchecked::Receivers { name });
                                self.screen_theme(screen);
                                continue;
                            }
                        },
                        Output::DeckLink(out) => named(tk("ready.seen.display", "{screen} on {place}"), &out.device),
                        // Good, and yet nowhere: never taken for a screen that shows.
                        Output::Off => {
                            self.found(Fault::Screen { name, reason: "no_output" }, settings);
                            continue;
                        }
                    };
                    let shows = audience && screen.look.slides && screen.output != Output::Window;
                    going_out |= shows;
                    // (Who receives a stream may be anywhere.)
                    in_the_room |= shows && !matches!(screen.output, Output::Ndi(_));
                    // Meant so, as on a wall that takes one corner of a signal; said, for one that isn't.
                    let seen = match part {
                        Some(part) => {
                            let size = crate::screens::size_words(Some((part.wide, part.high)));
                            tf(
                                "ready.seen.part",
                                "{seen}, using only {size} of it",
                                &[("seen", &seen), ("size", &size)],
                            )
                        }
                        None => seen,
                    };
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
                (_, "switched_off" | "no_output" | "sending_black") => put_off.push((name, reason, screen)),
                _ => {
                    let fault = Fault::Screen { name, reason };
                    said |= audience && fault.level() == super::Level::Fix;
                    self.found(fault, settings);
                }
            }
            self.screen_theme(screen);
        }
        // Switched off while the congregation has another: as somebody set it, and no fault each week. The
        // room's own never is, nor is a display or a card's output while only a stream goes out.
        for (name, reason, screen) in put_off {
            let meant = match (screen.kind, &screen.output) {
                (Kind::Stage, _) => going_out,
                (Kind::Audience, _) if room == Some(screen.id) => false,
                (Kind::Audience, Output::Ndi(_)) => going_out,
                (Kind::Audience, _) => in_the_room,
            };
            if meant {
                let words = tf("ready.seen.off", "{screen} is switched off", &[("screen", &quoted(&name))]);
                self.facts.report.checked.push((Area::Screens, words));
            } else {
                self.found(Fault::Screen { name, reason }, settings);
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
        match state.test_picture() {
            Some(TestPicture::Wall(WallTest::One(id))) => {
                // (On a screen that was taken away since, nobody sees it.)
                if let Some(screen) = state.screens.iter().find(|screen| screen.id == id) {
                    self.found(Fault::TestPictureOn { name: screen.name.clone() }, Goto::Screen(id));
                }
            }
            Some(TestPicture::Pattern(_) | TestPicture::Wall(WallTest::All)) => {
                let at_the_right = crate::studio::pattern_line_shows(state);
                let goto = if at_the_right { Goto::Window(super::Control::Playing) } else { settings };
                self.found(Fault::TestPattern { at_the_right }, goto);
            }
            None => {}
        }
        if state.identify {
            self.found(Fault::Identify, Goto::Window(super::Control::Playing));
        }
        if !up.is_empty() {
            self.found(Fault::StillOn { what: up.words() }, Goto::Window(super::Control::ClearAll));
        }
        // Once, however many screens there are: all of them are drawn by the same graphics.
        if let Some(system) = state.drawn_in_software {
            self.found(Fault::DrawnInSoftware { system }, settings);
        }
        self.stages();
    }

    /// An audience screen's own theme: that it is there, and the picture behind its slides.
    fn screen_theme(&mut self, screen: &crate::screens::Screen) {
        let Some(own) = screen.theme.filter(|_| screen.kind == Kind::Audience) else { return };
        match self.themes.others.iter().find(|theme| theme.id == own) {
            Some(theme) if !screen.is_off() => self.theme(theme),
            Some(_) => {}
            None => {
                self.found(Fault::ScreenThemeGone { name: screen.name.clone() }, Goto::Settings(Pane::Screens));
            }
        }
    }

    /// The stage screens' layouts: what they show besides the words, and the words measured in
    /// them with the slides.
    fn stages(&mut self) {
        let state = self.state;
        if !state.stage_on {
            return;
        }
        let goto = Goto::Settings(Pane::Screens);
        self.objects(crate::stage::shown_objects(state).iter(), None, goto);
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

    /// SoftPresenter's own levels, and the music: the audio playlist shown is tried, and the files of
    /// the others are looked for. After the items,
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
        let others = state.audio.playlists.iter().enumerate().filter(|(at, _)| *at != state.audio.current);
        let others: Vec<_> = others.map(|(_, list)| list).filter(|list| !list.tracks.is_empty()).collect();
        if !others.is_empty() {
            let words = tn(
                "ready.seen.other_music",
                others.len() as u64,
                "The files of {n} other audio playlist",
                "The files of {n} other audio playlists",
                &[],
            );
            self.facts.report.checked.push((Area::Files, words));
        }
        let track = |track: &crate::audio::Track, list: Option<&str>| FileUse {
            path: track.path.clone(),
            name: track.name.clone(),
            kind: if list.is_some() { FileKind::OtherSound } else { FileKind::Sound },
            known: Known::Nothing,
            looked: None,
            goto: Goto::Audio,
            list: list.map(str::to_owned),
        };
        // Those shown first: a file in both is tried.
        self.facts.files.extend(tracks.iter().map(|one| track(one, None)));
        for list in others {
            self.facts.files.extend(list.tracks.iter().map(|one| track(one, Some(&list.name))));
        }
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

    /// What ends by itself, and has to before anything here counts: songs or files `coming` in, and
    /// the app about to close for another version. (What went wrong with either is a notice.)
    fn under_way(&mut self, coming: bool, leaving: bool) {
        if coming || self.state.notices.pack_under_way() {
            self.found(Fault::ComingIn, Goto::Again);
        }
        if leaving {
            self.found(Fault::AboutToRestart, Goto::Again);
        }
    }

    /// The notices nobody has read, and what couldn't be saved.
    fn notices(&mut self, unsaved: bool) {
        let waits = |notice: &&crate::notices::Notice| match notice.kind {
            Notice::Question => true,
            Notice::Trouble | Notice::Warning => !notice.seen,
            Notice::Info | Notice::Update => false,
        };
        // (That the screens are slow is a line of its own: `Fault::DrawnInSoftware`.)
        let own = |notice: &&crate::notices::Notice| notice.about == Some(crate::outside::Waiting::SlowScreens);
        let count = self.state.notices.entries().filter(|notice| waits(notice) && !own(notice)).count() as u64;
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
        gather.facts.live = !up.is_empty() || state.test_picture().is_some();
        gather.facts.fonts = state.fonts.clone();
        gather.facts.access = state.camera.access();
        // Only whether anybody does: how many is no change to the answer.
        if let Some(output) = self.running.as_ref().and_then(|running| running.output.as_ref()) {
            for screen in state.screens.iter().filter(|screen| matches!(screen.output, Output::Ndi(_))) {
                let receivers = match output.ndi_status(screen.id) {
                    crate::output::NdiStatus::On(_, Some(0)) => Receivers::None,
                    crate::output::NdiStatus::On(_, Some(_)) => Receivers::Some,
                    _ => Receivers::Unknown,
                };
                gather.receivers.insert(screen.id, receivers);
            }
        }
        gather.screens(&self.screen_health, up);
        gather.rooms(self.rooms.links.iter().map(|link| (link.room.name.as_str(), link.status())));
        gather.items(&playlist.items);
        gather.sound();
        // Nothing is sent to either: only what their connections hold is read.
        gather.gear(&self.gear.mixer_part(), &self.gear.atem_part());
        gather.under_way(
            !self.file_imports.is_empty() || self.finding.is_importing() || self.bringing.brings_files(),
            self.safety.about_to_leave() || crate::updates::fetch::started(),
        );
        gather.notices(self.retries.any() || !self.held_songs.is_empty() || !self.held_themes.is_empty());
        Some(gather.facts)
    }
}

#[cfg(test)]
mod tests;
