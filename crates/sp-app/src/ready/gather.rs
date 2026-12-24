//! The app's own state, taken in for a check on the window's thread: quick, and only read.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sp_model::{Announced, MediaItem, ObjectKind, ShowAction, Slide, Theme, Uuid};

use super::{
    Area, Deck, DeckUse, Facts, Fault, FileKind, FileUse, Finding, Goto, Known, Plays, Unchecked, items_words,
};
use crate::home::{HomeState, Pane};
use crate::i18n::{tf, tn};
use crate::media::{self, Unavailable};
use crate::notices::Kind as Notice;
use crate::screens::{Health, HealthState, Kind, Output};
use crate::service::{Item, ShowWith};

/// Whether this computer plays a video, from what the media bin's own look at its videos found.
/// Nothing is decoded for the check: a video nobody has looked at yet is said to be unchecked.
fn plays(_state: &HomeState, _path: &Path, _name: &str) -> Plays {
    Plays::Unknown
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
    facts: Facts,
    /// Whether a video with this ending needs FFmpeg that isn't here.
    needs_ffmpeg: HashMap<String, bool>,
    /// The inputs asked about already.
    inputs: HashSet<String>,
    themes_seen: HashSet<Uuid>,
    web_pages: u64,
    videos: bool,
}

impl<'a> Gather<'a> {
    fn new(show: &'a sp_engine::Show, state: &'a HomeState) -> Self {
        Gather {
            show,
            state,
            facts: Facts { timers: state.timers.clone(), ..Facts::default() },
            needs_ffmpeg: HashMap::new(),
            inputs: HashSet::new(),
            themes_seen: HashSet::new(),
            web_pages: 0,
            videos: false,
        }
    }

    fn found(&mut self, fault: Fault, goto: Option<Goto>) {
        self.facts.report.findings.push(Finding { fault, goto });
    }

    fn unchecked(&mut self, unchecked: Unchecked) {
        self.facts.report.unchecked.push(unchecked);
    }

    fn file(&mut self, path: PathBuf, name: String, why: Option<Unavailable>, goto: Goto) {
        let video = media::is_video(&path);
        self.videos |= video;
        let known = if video {
            let ending = path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default();
            if *self.needs_ffmpeg.entry(ending).or_insert_with(|| media::needs_missing_ffmpeg(&path)) {
                Known::Video(Plays::No(needs_ffmpeg(&name)))
            } else if why == Some(Unavailable::Unreadable) {
                Known::Unreadable
            } else {
                Known::Video(plays(self.state, &path, &name))
            }
        } else if why == Some(Unavailable::Unreadable) {
            Known::Unreadable
        } else {
            Known::Nothing
        };
        let kind = if video { FileKind::Video } else { FileKind::Picture };
        self.facts.files.push(FileUse { path, name, kind, known, goto: Some(goto) });
    }

    /// A media bin item: its file, or the input it shows.
    fn media(&mut self, item: &MediaItem, goto: Goto) {
        if item.ndi.is_some() {
            match item.ndi_source() {
                Some(source) => self.input(source, &item.name, goto),
                None => self.found(Fault::InputGone { name: item.name.clone() }, Some(goto)),
            }
            return;
        }
        let why = self.state.media_unavailable.get(&item.id).copied();
        self.file(item.path.clone(), item.name.clone(), why, goto);
    }

    /// A camera, a capture card or an NDI source, by what the app already sees of it: it is
    /// never opened for the check.
    fn input(&mut self, source: &str, name: &str, goto: Goto) {
        if !self.inputs.insert(source.to_owned()) {
            return;
        }
        let ndi = &self.state.ndi;
        let name = if name.trim().is_empty() { crate::ndi_in::menu_name(source) } else { name.to_owned() };
        let trouble = ndi.gone(source) || ndi.unavailable_for(source) || ndi.why(source).is_some();
        if trouble {
            self.found(Fault::InputGone { name }, Some(goto));
        } else if !ndi.looked_for(source) && !ndi.found(source) {
            self.unchecked(Unchecked::InputNotLooked { name });
        }
    }

    fn media_playlist(&mut self, id: Uuid, name: &str, goto: Goto) {
        let state = self.state;
        let Some(list) = state.media_playlists.iter().find(|list| list.id == id) else {
            self.found(Fault::ListGone { name: name.to_owned() }, Some(goto));
            return;
        };
        let mut any = false;
        for path in list.files_on() {
            any = true;
            match self.show.media().iter().find(|item| item.path == *path) {
                Some(item) => self.media(item, goto),
                None => {
                    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    self.file(path.clone(), name, None, goto);
                }
            }
        }
        if !any {
            self.found(Fault::ListEmpty { name: list.name.clone() }, Some(goto));
        }
    }

    /// Whether what an action starts is still there; its media are looked at with the rest.
    fn starts(&mut self, action: &ShowAction, goto: Goto) -> bool {
        let (show, state) = (self.show, self.state);
        let song = |key: &str| crate::studio::playlist_song(show, state, key).is_some();
        let list = |id: &Uuid| state.media_playlists.iter().any(|list| list.id == *id);
        match action {
            ShowAction::Clear { .. } | ShowAction::Audience { .. } | ShowAction::CanvaSync => true,
            ShowAction::Message { id, .. } => state.messages.iter().any(|message| message.id == *id),
            ShowAction::Prop { id, .. } => state.props.iter().any(|prop| prop.id == *id),
            ShowAction::Timer { id, .. } => state.timers.iter().any(|timer| timer.id == *id),
            ShowAction::Song { key } | ShowAction::Announce { what: Announced::Song { key } } => song(key),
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

    /// What a slide's objects show: pictures, videos, inputs and web pages.
    fn objects<'o>(&mut self, objects: impl Iterator<Item = &'o sp_model::Object>, goto: Goto) {
        for object in objects.filter(|object| !object.hidden) {
            match &object.kind {
                ObjectKind::Image { file, .. } if !file.is_empty() => {
                    let named = |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned());
                    let Some(path) = crate::images::resolve(file) else { continue };
                    let name = object_file_name(object).or_else(|| named(&path)).unwrap_or_default();
                    self.file(path, name, None, goto);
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
            self.file(path, name, None, goto);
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
struct Themes<'a> {
    main: &'a Arc<Theme>,
    bible: &'a Arc<Theme>,
    others: &'a [Arc<Theme>],
}

impl Gather<'_> {
    fn item(&mut self, at: usize, item: &Item, themes: &Themes) {
        let goto = Goto::Item(at, None);
        let (show, state) = (self.show, self.state);
        match item {
            Item::Header { .. } => {}
            Item::Placeholder { name } => self.found(Fault::PlaceLeft { name: name.clone() }, Some(goto)),
            Item::Media { id, name } => match show.media().iter().find(|media| media.id == *id) {
                Some(media) => self.media(media, goto),
                None => self.found(Fault::MediaGone { name: name.clone() }, Some(goto)),
            },
            Item::MediaPlaylist { id, name } => self.media_playlist(*id, name, goto),
            Item::Passage(saved) => {
                self.theme(themes.bible, goto);
                self.facts.decks.push(DeckUse {
                    item: at,
                    name: item.title().to_owned(),
                    deck: Deck::Passage(Box::new(state.bible.passage_to_make(saved))),
                    theme: themes.bible.clone(),
                    version: saved.show_with.map(|with: ShowWith| with.version),
                });
            }
            Item::Song { key, title, show_with } => {
                let song = crate::studio::playlist_song(show, state, key)
                    .and_then(|song| Some((song, show.presentations().get(song)?)));
                let Some((index, song)) = song else {
                    self.found(Fault::SongGone { name: title.clone() }, Some(goto));
                    return;
                };
                if key == crate::voxlive::ITEM_KEY || state.voxlive_slot == Some(index) {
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
                        let slide_goto = Goto::Item(at, Some(place));
                        if !self.slide(slide, slide_goto) {
                            broken = broken.or(Some(slide_goto));
                        }
                    }
                }
                if !any {
                    self.found(Fault::NothingToShow { name: song.title.clone() }, Some(goto));
                }
                if broken.is_some() {
                    self.found(Fault::StartsGone { name: song.title.clone() }, broken);
                }
                let theme = crate::theme_store::presentation_theme(song.theme, themes.main, themes.others);
                self.theme(theme, goto);
                self.facts.decks.push(DeckUse {
                    item: at,
                    name: song.title.clone(),
                    deck: Deck::Song(Arc::clone(song)),
                    theme: theme.clone(),
                    version: show_with.map(|with| with.version),
                });
            }
        }
    }

    /// Every item of a playlist, and that there are any.
    fn items(&mut self, items: &[Item], themes: &Themes) {
        for (at, item) in items.iter().enumerate() {
            self.item(at, item, themes);
        }
        if items.iter().all(|item| matches!(item, Item::Header { .. })) {
            self.found(Fault::PlaylistEmpty, None);
        }
        self.facts.report.checked.push((Area::Playlist, items_words(items.len())));
        if self.web_pages > 0 {
            self.unchecked(Unchecked::WebPages { count: self.web_pages });
        }
    }

    /// The screens set up, by how each is doing now, and what is on them already.
    fn screens(&mut self, health: &[(Uuid, Health)], up: crate::on_screen::OnScreen) {
        let state = self.state;
        let settings = Some(Goto::Settings(Pane::Screens));
        if state.screens.iter().all(|screen| screen.output == Output::Off) {
            self.found(Fault::NoScreens, settings);
        }
        let (mut audience_off, mut stage_off) = (false, false);
        for screen in &state.screens {
            let name = screen.name.clone();
            let Some((_, health)) = health.iter().find(|(id, _)| *id == screen.id) else {
                self.unchecked(Unchecked::ScreenStarting { name });
                continue;
            };
            let reason = health.reason.unwrap_or_default();
            match (health.state, reason) {
                (HealthState::Good, _) => {}
                (HealthState::Starting, _) => self.unchecked(Unchecked::ScreenStarting { name }),
                (_, "quiet_run") => self.unchecked(Unchecked::QuietCopy { name }),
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
                _ => self.found(Fault::Screen { name, reason }, settings),
            }
        }
        if audience_off {
            self.found(Fault::AudienceOff, None);
        }
        if stage_off {
            self.found(Fault::StageOff, settings);
        }
        if state.test_pattern.is_some() {
            self.found(Fault::TestPattern, None);
        }
        if state.identify {
            self.found(Fault::Identify, None);
        }
        if !up.is_empty() {
            self.found(Fault::StillOn { what: up.words() }, None);
        }
        let n = state.screens.len() as u64;
        if n > 0 {
            let words = tn("ready.checked.screens", n, "{n} screen", "{n} screens", &[]);
            self.facts.report.checked.push((Area::Screens, words));
        }
    }

    /// SoftPresenter's own levels, and the music of the audio playlist shown. After the items,
    /// which say whether there is a video.
    fn sound(&mut self) {
        let state = self.state;
        let tracks = state.audio.playlists.get(state.audio.current).map_or(&[][..], |list| &list.tracks[..]);
        if !tracks.is_empty() && (state.audio_muted_from.is_some() || state.audio_volume <= 0.0) {
            self.found(Fault::AppSoundOff, Some(Goto::Audio));
        }
        if self.videos && state.video_level == 0 {
            self.found(Fault::VideoSoundOff, Some(Goto::Settings(Pane::Sound)));
        }
        self.facts.files.extend(tracks.iter().map(|track| FileUse {
            path: track.path.clone(),
            name: track.name.clone(),
            kind: FileKind::Sound,
            known: Known::Nothing,
            goto: Some(Goto::Audio),
        }));
    }

    /// The sound desk and the switcher, by what their connections last said (`gear`'s own
    /// words of them); one that isn't set up is left out.
    fn gear(&mut self, desk: &serde_json::Value, switcher: &serde_json::Value) {
        let off = |part: &serde_json::Value| part["status"] != "off" && part["connected"] != true;
        let settings = Some(Goto::Settings(Pane::Integrations));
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
            self.found(Fault::NotSaved, Some(Goto::Notices));
        }
        if count > 0 {
            self.found(Fault::Notices { count }, Some(Goto::Notices));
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
        let mut gather = Gather::new(&self.show, state);
        gather.facts.report.playlist = playlist.name.clone();
        gather.facts.report.items = playlist.items.len();
        gather.facts.live = !up.is_empty() || state.test_pattern.is_some();
        gather.screens(&self.screen_health, up);
        for link in &self.rooms.links {
            let status = link.status();
            if !status.let_go && !status.connected {
                gather.found(Fault::RoomNotConnected { name: link.room.name.clone() }, None);
            }
        }
        let themes = Themes { main: &self.theme, bible: &self.theme_for_bible, others: &self.theme_arcs };
        gather.items(&playlist.items, &themes);
        gather.sound();
        // Nothing is sent to either: only what their connections hold is read.
        gather.gear(&self.gear.mixer_part(), &self.gear.atem_part());
        gather.notices(self.retries.any() || !self.held_songs.is_empty() || !self.held_themes.is_empty());
        Some(gather.facts)
    }
}

#[cfg(test)]
mod tests;
