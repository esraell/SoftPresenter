//! The Announcements layer: something that goes round by itself over the slides and media, and
//! under props and messages, until it is cleared or a slide goes on screen. Anything that loops
//! can be on it:
//!
//! - a song, its slides in turn (each for its Go to Next time, or 8 seconds), round to the first;
//! - a picture from the media bin, which stays;
//! - a video from the media bin, which loops;
//! - a media playlist, its pictures (each for its time: its own in the playlist, the playlist's,
//!   or 8 seconds) and videos (to their end) in turn, round and round, past any item switched
//!   off in it; one video alone loops.
//!
//! A picture or a video is a slide of one box filling the screen, drawn as its media bin item
//! is set to fill it (on black, which covers what is under the layer). A video's pictures are
//! shown in its box as they come, as a video in a box on a slide is.
//!
//! A slide going on screen (a song's, a Bible verse, a playlist item's: by a click, a key, Enter,
//! `sp`, a macro or a slide's action) takes the announcements off every screen that shows
//! slides, and they stay off until someone starts them again (Announce, a macro step,
//! `sp announce`): clearing the slide doesn't bring them back. A lobby screen showing
//! announcements and no slides keeps them; with none, the layer stops. A picture or video on
//! the media layer, a prop, a message or a timer leaves them on.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sp_model::{MediaItem, Slide, Theme, Uuid, VideoEnd};
use sp_video::Lend;

use crate::i18n::t;
use crate::output::{Announcement, OutputMsg};

fn announcement_end_action(item: &MediaItem) -> VideoEnd {
    item.video.end_action.unwrap_or(VideoEnd::Loop)
}

fn announcement_video_player(item: &MediaItem, looping: bool, with_ffmpeg: bool) -> Result<sp_video::Player, String> {
    let begin = sp_video::Begin { looping, range: crate::video_range(item.video) };
    if with_ffmpeg {
        sp_video::Player::open_with_ffmpeg(&item.path, Lend::Planes, begin)
    } else {
        sp_video::Player::open(&item.path, Lend::Planes, begin)
    }
}

/// Something asked to play on the Announcements layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Announce {
    /// A song, by its place among the presentations.
    Song(usize),
    /// A picture or a video from the media bin, by its id.
    Media(Uuid),
    /// A media playlist, by its id.
    MediaPlaylist(Uuid),
}

/// How long an announcement slide stays up when nothing says otherwise (a picture in a media
/// playlist: `media::PICTURE_SECONDS`, the same).
pub const SECONDS: f32 = 8.0;

/// What plays on the Announcements layer now.
pub struct Announcing {
    pub what: Announce,
    /// The song's slide shown, or the place in the media playlist.
    pub at: usize,
    /// The media bin item shown, for a picture, a video or a media playlist.
    pub item: Option<Uuid>,
    pub since: Instant,
    pub shown: Announcement,
    /// The video playing, when the item shown is one.
    pub video: Option<sp_video::Player>,
    /// The wait for that video's first picture, while it is on (see `video_wait`): the layer
    /// shows the video's still meanwhile, and past the limit the operator is told.
    pub first_picture: Option<crate::video_wait::FirstPicture>,
    /// False once a slide has gone on screen (see the module's notes).
    pub on_slide_screens: bool,
    /// How long the video has played toward a time of its own in its media playlist.
    pub video_time: crate::media::VideoTime,
    /// A song's slide held there by Announce: it stays up as it is, and the song's other slides
    /// don't follow it round.
    pub held: bool,
}

/// The picture or video the layer shows, as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// Its media bin item.
    pub item: Uuid,
    /// Its video, how far in and how it plays, when it is one.
    pub video: Option<crate::home::VideoLive>,
    /// False once a slide has taken the layer off the screens that show slides, so that only a
    /// lobby screen shows it.
    pub over_slides: bool,
}

impl Announcing {
    /// The song on the layer, if a song is.
    pub fn song(&self) -> Option<usize> {
        match self.what {
            Announce::Song(song) => Some(song),
            Announce::Media(_) | Announce::MediaPlaylist(_) => None,
        }
    }
}

/// What has been chosen to play on the Announcements layer, so that a picture, video or media
/// playlist among it plays there when it is clicked: what plays there now, or last played there
/// (it stays chosen after a clear, or a slide taking it off); what the macros' steps play there
/// (a start-up macro's loop among them); and the media playlist that follows Canva Sync's folder
/// (the church's announcements video). `canva` is that folder.
#[allow(dead_code)]
fn chosen<'a>(
    last: Option<Announce>,
    macros: &'a [crate::macros::Macro],
    playlists: &'a [crate::media::Playlist],
    canva: &'a Path,
) -> impl Iterator<Item = Announce> + 'a {
    use sp_model::{Announced, ShowAction};
    let steps = macros.iter().flat_map(|made| &made.actions).filter_map(|action| match action {
        ShowAction::Announce { what: Announced::Media { id } } => Some(Announce::Media(*id)),
        ShowAction::Announce { what: Announced::MediaPlaylist { id } } => Some(Announce::MediaPlaylist(*id)),
        _ => None,
    });
    let canva = playlists
        .iter()
        .filter(move |playlist| playlist.folder.as_deref().is_some_and(|folder| same_folder(folder, canva)))
        .map(|playlist| Announce::MediaPlaylist(playlist.id));
    last.into_iter().chain(steps).chain(canva)
}

/// The folder Canva Sync puts the video in, by its full path when it is there.
#[allow(dead_code)]
fn canva_folder() -> std::path::PathBuf {
    let folder = crate::canva::folder();
    folder.canonicalize().unwrap_or(folder)
}

/// Whether a folder a media playlist follows is `canva` (by its full path when it is there: one
/// chosen from the command line is kept by its full path).
fn same_folder(folder: &Path, canva: &Path) -> bool {
    folder == canva || folder.canonicalize().is_ok_and(|full| full == canva)
}

/// What a click on a picture or video of the media bin plays on the Announcements layer, when it
/// belongs to the announcements (see [`chosen`]): the item itself, or a media playlist it is in,
/// from it. `None` puts it on the media layer, as usual.
#[allow(dead_code)]
fn of_media(
    item: &sp_model::MediaItem,
    last: Option<Announce>,
    macros: &[crate::macros::Macro],
    playlists: &[crate::media::Playlist],
    canva: &Path,
) -> Option<(Announce, Option<Uuid>)> {
    if item.ndi.is_some() {
        return None;
    }
    let holds = |id: Uuid| playlists.iter().any(|playlist| playlist.id == id && playlist.has(&item.path));
    chosen(last, macros, playlists, canva)
        .find(|what| match what {
            Announce::Media(id) => *id == item.id,
            Announce::MediaPlaylist(id) => holds(*id),
            Announce::Song(_) => false,
        })
        .map(|what| (what, Some(item.id)))
}

/// What a click on a picture or video of the media bin (in the media strip or a playlist) plays
/// on the Announcements layer, when it belongs to the announcements; `None` for the media layer.
pub fn for_media(state: &crate::home::HomeState, item: &sp_model::MediaItem) -> Option<(Announce, Option<Uuid>)> {
    state
        .media_playlists
        .iter()
        .find(|playlist| state.announce_playlists.contains(&playlist.id) && playlist.has(&item.path))
        .map(|playlist| (Announce::MediaPlaylist(playlist.id), Some(item.id)))
}

/// The same for a media playlist clicked in a playlist, or started by the keys: it plays round on
/// the Announcements layer while its Announce button is on; `None` for the media layer.
pub fn for_media_playlist(state: &crate::home::HomeState, id: Uuid) -> Option<(Announce, Option<Uuid>)> {
    state.announce_playlists.contains(&id).then_some((Announce::MediaPlaylist(id), None))
}

/// What a click on a media playlist plays on the Announcements layer, when it belongs to the
/// announcements (see [`chosen`]).
#[allow(dead_code)]
fn of_playlist(
    id: Uuid,
    last: Option<Announce>,
    macros: &[crate::macros::Macro],
    playlists: &[crate::media::Playlist],
    canva: &Path,
) -> Option<(Announce, Option<Uuid>)> {
    let what = Announce::MediaPlaylist(id);
    chosen(last, macros, playlists, canva).any(|chosen| chosen == what).then_some((what, None))
}

/// Whether the Announcements layer shows this media bin item now (the media strip rings it, a
/// playlist lights it, as for the media layer).
pub fn shows_item(state: &crate::home::HomeState, id: Uuid) -> bool {
    state.announcement_media.as_ref().is_some_and(|shown| shown.item == id)
}

/// Whether the Announcements layer plays this media playlist now.
pub fn plays_playlist(state: &crate::home::HomeState, id: Uuid) -> bool {
    state.announcement_live.as_ref().is_some_and(|(what, _)| *what == Announce::MediaPlaylist(id))
}

/// Whether the layer shows what a click asks for already, over the slides (the item clicked, or
/// any of a media playlist's when no item was): then the click changes nothing, as a click on the
/// picture behind the words changes nothing, and a video isn't started again.
fn shows_already(on: Option<(Announce, Option<Uuid>, bool)>, what: Announce, from: Option<Uuid>) -> bool {
    on.is_some_and(|(playing, item, over_slides)| over_slides && playing == what && (from.is_none() || from == item))
}

/// True when a screen that is in use shows announcements and no slides (a lobby screen), so
/// the layer goes on for it after a slide goes on screen.
pub fn lobby_screen(screens: &[crate::screens::Screen]) -> bool {
    screens.iter().any(|screen| {
        screen.kind == crate::screens::Kind::Audience
            && !screen.is_off()
            && screen.look.announcements
            && !screen.look.slides
            && screen.look.key_of.is_none()
    })
}

/// Said once a run, the first time a slide takes the announcements off.
static OFF_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A song's slide as the layer shows it: the slide itself, never the media it puts on screen
/// (the layer runs no slide's actions). One that is only media (`Slide::media_alone`) is here
/// the empty slide it is without it, so it names the layout its theme gives a slide of words:
/// the theme's background still covers what is under the layer, as an announcement takes the
/// screen. (Left to the theme, it would get Blank, which is for where its media is shown.)
fn song_slide(slide: &Slide, theme: &Theme) -> Slide {
    let mut shown = slide.clone();
    if shown.template.is_none() && shown.media_alone() {
        shown.template = theme.template_for_words(slide).map(|template| template.id);
    }
    shown
}

/// The theme pictures and videos are drawn with on the layer: black behind them, so a picture
/// fitted inside the screen has black bars, not the slides showing through.
fn media_theme() -> Arc<Theme> {
    Arc::new(Theme { background: Some(sp_model::Rgba::BLACK), background_picture: None, ..Theme::builtin() })
}

/// A slide of one box filling the screen, showing a file as it is set to fill it.
pub fn media_slide(file: &str, name: &str, fit: sp_model::ImageFit) -> Slide {
    let mut object = sp_model::Object::image(file.to_owned(), name.to_owned(), 16, 9);
    object.frame = Some(sp_model::WHOLE_SLIDE);
    object.kind = sp_model::ObjectKind::Image { file: file.to_owned(), file_name: None, fit };
    Slide::new(vec![object])
}

/// The name a file's box shows it under on the layer: its path, so a file not read yet is read
/// for the screens as any picture on a slide is.
fn shown_name(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Carries out a clear that takes the Announcements layer off (its own, or Clear All) on what
/// the app knows of it: what plays there (`announcing`) and what the window calls it (`live`).
/// Returns whether there was anything to take off: the screens may hold the layer (`on_screens`,
/// what they were last sent) whatever the other two say, and a clear never leaves it there.
pub(crate) fn clear_layer<A>(
    announcing: &mut Option<A>,
    live: &mut Option<(Announce, String)>,
    on_screens: bool,
    command: &sp_engine::Command,
) -> bool {
    use sp_engine::{Command, Layer};
    if !matches!(command, Command::ClearAll | Command::Clear(Layer::Announcements)) {
        return false;
    }
    let (playing, named) = (announcing.take().is_some(), live.take().is_some());
    playing || named || on_screens
}

impl crate::App {
    /// The light beside the preview's Audience and Stage keys was clicked. Green (something is on
    /// the Announcements layer): clear it. Orange: put what is on screen there.
    pub(crate) fn toggle_announce_mode(&mut self) {
        let on_layer = self.announcing.is_some()
            || self.running.as_ref().is_some_and(|running| running.home_state.announce_overlay.is_some());
        if on_layer {
            self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
        } else {
            self.announce_what_shows();
        }
    }

    /// Puts what is on screen on the Announcements layer: the slide that is live, held as it is,
    /// else the picture or video on the media layer. What it was taken from stays where it is.
    fn announce_what_shows(&mut self) {
        if let Some(at) = self.show.live() {
            self.announce_slide(at.presentation, at.slide);
            return;
        }
        if let Some(item) = self.show.live_media().and_then(|index| self.show.media().get(index)) {
            let id = item.id;
            self.start_announcement(Announce::Media(id));
        }
    }

    /// Whether a slide going on screen leaves the Announcements layer alone: a song or media
    /// playlist has its Announce button on, or a slide is held on the layer.
    pub(crate) fn keeps_announcements(&self) -> bool {
        self.running.as_ref().is_some_and(|running| {
            let state = &running.home_state;
            state.announce_overlay.is_some() || !state.announce_songs.is_empty() || !state.announce_playlists.is_empty()
        })
    }

    /// Puts a slide on the Announcements layer for Announce: over the picture or video playing
    /// there, if one is, else held on its own.
    fn announce_slide(&mut self, song: usize, slide: usize) {
        if let Some(running) = self.running.as_mut() {
            running.home_state.announce_overlay = Some((song, slide));
        }
        if self.announcing.as_ref().is_some_and(|on| on.song().is_none()) {
            self.refresh_overlay();
        } else {
            self.announcing = None;
            self.show_announcement_slide(song, slide);
            if let Some(on) = self.announcing.as_mut() {
                on.held = true;
            }
        }
    }

    /// The picture or video on the layer, drawn again with Announce's slide over it.
    fn refresh_overlay(&mut self) {
        let Some(on) = self.announcing.as_ref() else { return };
        let (what, video, on_slide_screens) = (on.what, on.shown.video.clone(), on.on_slide_screens);
        let Some(item) = on.item.and_then(|id| self.show.media().iter().find(|have| have.id == id)).cloned() else {
            return;
        };
        let base = Arc::new(media_slide(&shown_name(&item.path), &item.name, item.fit));
        let (slide, theme) = self.with_overlay(base);
        let shown = Announcement { slide, theme, video, on_slide_screens };
        let title = self.media_announcement_title(what, &item.name);
        self.send_announcement(what, &shown, title);
        if let Some(on) = self.announcing.as_mut() {
            on.shown = shown;
        }
    }

    /// A media slide for the layer with Announce's slide drawn over it (its words over the
    /// picture or video), and the theme to draw it with; the media slide alone, on black, when
    /// Announce holds no slide.
    fn with_overlay(&self, media: Arc<Slide>) -> (Arc<Slide>, Arc<Theme>) {
        let held = self.running.as_ref();
        let Some((song, at)) = held.and_then(|running| running.home_state.announce_overlay) else {
            return (media, media_theme());
        };
        let Some((_, over)) = self.show.presentations().get(song).and_then(|presentation| presentation.slide(at)) else {
            return (media, media_theme());
        };
        let mut slide = over.clone();
        slide.objects.splice(0..0, media.objects.iter().cloned());
        (Arc::new(slide), self.theme_of(song).clone())
    }

    /// While a song's Announce button is on, a slide of it that has just gone on screen (a click,
    /// Next, a key, `sp`, a macro) goes on the Announcements layer instead, held, and comes off the
    /// slide layer; the song's place is kept, so Next goes on from it. `live_before` is the slide
    /// live before the commands that were just applied.
    pub(crate) fn send_slide_to_announcements(&mut self, live_before: Option<sp_engine::SlideRef>) {
        let Some(at) = self.show.live() else { return };
        if Some(at) == live_before {
            return;
        }
        let song = self.show.presentations().get(at.presentation).map(|song| song.id);
        let announced = self.running.as_ref().is_some_and(|running| {
            song.is_some_and(|song| running.home_state.announce_songs.contains(&song))
        });
        if !announced {
            return;
        }
        self.announce_slide(at.presentation, at.slide);
        self.show.apply(sp_engine::Command::Clear(sp_engine::Layer::Slides));
    }
}

impl crate::App {
    /// Starts something on the Announcements layer, or stops it, as the window or a macro asked.
    /// Returns false when what was asked to play there was refused.
    pub(crate) fn handle_announcement(&mut self) -> bool {
        let Some(state) = self.running.as_mut().map(|r| &mut r.home_state) else { return false };
        let (asked, clicked) = (state.announcement_request.take(), state.announcement_click.take());
        let what_shows = std::mem::take(&mut state.announce_live_request);
        let started = match asked {
            Some(Some(what)) => self.start_announcement(what),
            Some(None) => {
                self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
                true
            }
            None => true,
        };
        if let Some((what, from)) = clicked {
            self.announce_clicked(what, from);
        }
        if what_shows {
            self.toggle_announce_mode();
        }
        started
    }

    pub(crate) fn announcement_playlist_media(&self, id: Uuid, all: bool) -> Vec<usize> {
        let mut items = if all { self.playlist_media_all(id) } else { self.playlist_media(id) };
        items.retain(|&at| self.show.media()[at].ndi.is_none());
        items
    }

    fn announcement_playlist_has_others(&self, id: Uuid, shown: usize) -> bool {
        let (items, all) = (self.announcement_playlist_media(id, false), self.announcement_playlist_media(id, true));
        crate::media::Round { items: &items, all: &all, at: 0, shown }.others()
    }

    /// Plays on the layer what a click on a picture, video or media playlist that belongs to the
    /// announcements asked for (a media playlist from the item clicked, when one was), unless the
    /// layer shows it already.
    pub(crate) fn announce_clicked(&mut self, what: Announce, from: Option<Uuid>) {
        let on = self.announcing.as_ref().map(|on| (on.what, on.item, on.on_slide_screens));
        if shows_already(on, what, from) {
            return;
        }
        let start_at = match (what, from) {
            (Announce::MediaPlaylist(id), Some(item)) => {
                let (items, all) =
                    (self.announcement_playlist_media(id, false), self.announcement_playlist_media(id, true));
                let index = self.show.media().iter().position(|have| have.id == item);
                // One switched off in the playlist is shown when it is clicked, as any of its
                // items is; the playlist then goes on past it.
                let place = |index: usize| {
                    items.iter().position(|at| *at == index).or_else(|| all.contains(&index).then_some(0))
                };
                index.and_then(|index| place(index).map(|at| (at, index)))
            }
            _ => None,
        };
        match start_at {
            Some((at, index)) => {
                // A fresh start, so it is over the slides again.
                self.announcing = None;
                self.show_media_announcement(what, at, index);
            }
            None => {
                self.start_announcement(what);
            }
        }
    }

    /// Puts something on the Announcements layer in place of what was there. Refused (and said), it
    /// changes nothing: what plays there goes on. Returns whether it started.
    fn start_announcement(&mut self, what: Announce) -> bool {
        match self.first_to_announce(what) {
            Ok(first) => {
                // A fresh start, so it is over the slides again.
                self.announcing = None;
                match what {
                    Announce::Song(song) => self.show_announcement_slide(song, first),
                    Announce::Media(_) | Announce::MediaPlaylist(_) => self.show_media_announcement(what, 0, first),
                }
                true
            }
            Err(said) => {
                if let Some(said) = said
                    && let Some(running) = self.running.as_mut()
                {
                    running.home_state.notices.refuse(said);
                    running.home_window.request_redraw();
                }
                false
            }
        }
    }

    /// What the layer would show first of `what`: a song's slide, or a place in the media bin.
    /// Else why it can't play, in words when there is something to say (nothing for a video input).
    fn first_to_announce(&self, what: Announce) -> Result<usize, Option<String>> {
        let said = match what {
            Announce::Song(song) => match self.next_announcement_slide(song, None) {
                Some(first) => return Ok(first),
                None => t("tools.announce.no_slide", "That presentation has no slide that is on.").to_owned(),
            },
            Announce::Media(id) => match self.show.media().iter().position(|item| item.id == id) {
                Some(index) => {
                    let item = &self.show.media()[index];
                    // One missing, or that can't be read, isn't shown: said, as a click on it is.
                    let unavailable =
                        self.running.as_ref().and_then(|running| running.home_state.media_unavailable.get(&id));
                    match unavailable {
                        Some(why) => why.refusal(&item.name),
                        None if item.ndi.is_some() => return Err(None),
                        None => return Ok(index),
                    }
                }
                None => {
                    t("tools.announce.media_gone", "That picture or video isn't in the media bin any more.").to_owned()
                }
            },
            Announce::MediaPlaylist(id) => match self.announcement_playlist_media(id, false).first() {
                Some(first) => return Ok(*first),
                None => t("tools.announce.playlist_empty", "That media playlist has nothing in it to play.").to_owned(),
            },
        };
        Err(Some(said))
    }

    /// The slide that follows `after` on the Announcements layer: the next one that is on, round
    /// to the first after the last. `None` when the song has no slide that is on.
    fn next_announcement_slide(&self, song: usize, after: Option<usize>) -> Option<usize> {
        let song = self.show.presentations().get(song)?;
        let enabled: Vec<usize> =
            song.slides().enumerate().filter(|(_, (_, slide))| slide.enabled).map(|(at, _)| at).collect();
        let start = after.map_or(0, |after| after + 1);
        enabled.iter().copied().find(|at| *at >= start).or_else(|| enabled.first().copied())
    }

    /// Puts one slide of a song on the Announcements layer.
    fn show_announcement_slide(&mut self, song: usize, slide: usize) {
        let Some((_, shown)) = self.show.presentations().get(song).and_then(|s| s.slide(slide)) else {
            self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
            return;
        };
        let theme = self.theme_of(song).clone();
        let on_slide_screens = self.still_on_slide_screens(Announce::Song(song));
        let shown = Announcement { slide: Arc::new(song_slide(shown, &theme)), theme, video: None, on_slide_screens };
        let title = self.show.presentations().get(song).map_or_else(String::new, |s| s.title.clone());
        if self.announcing.as_ref().is_none_or(|was| was.what != Announce::Song(song)) {
            crate::applog::event("announcements", &format!("playing {title}"));
        }
        self.send_announcement(Announce::Song(song), &shown, title);
        self.announcing = Some(Announcing {
            what: Announce::Song(song),
            at: slide,
            item: None,
            since: Instant::now(),
            shown,
            video: None,
            first_picture: None,
            on_slide_screens,
            video_time: crate::media::VideoTime::default(),
            held: false,
        });
        self.refresh_preview(false);
    }

    /// Puts a picture or a video from the media bin (the item at `index`) on the Announcements
    /// layer, for `what` (the item itself, or a media playlist at its place `at`). A video
    /// plays, looping unless a media playlist of several items goes on after it.
    pub(crate) fn show_media_announcement(&mut self, what: Announce, at: usize, index: usize) {
        let Some(item) = self.show.media().get(index).filter(|item| item.ndi.is_none()).cloned() else {
            self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
            return;
        };
        let name = shown_name(&item.path);
        let slide = Arc::new(media_slide(&name, &item.name, item.fit));
        let many = match what {
            Announce::MediaPlaylist(id) => self.announcement_playlist_has_others(id, index),
            Announce::Song(_) | Announce::Media(_) => false,
        };
        let mut video = None;
        let asked = Instant::now();
        if crate::media::is_video(&item.path) {
            // Its still stands in until the video's first picture comes. On a Mac, use black
            // if the media bin has no still yet, as when macOS is waiting for permission to
            // read Documents. On other systems, the preview and the screens can ask their
            // picture loaders for a still when the bin has none.
            let still = self.bin_pictures.small(item.id).cloned().or_else(|| {
                cfg!(target_os = "macos").then(|| sp_render::Picture::from_rgba(1, 1, vec![0, 0, 0, 255])).flatten()
            });
            if let Some(still) = still {
                sp_render::show_picture(&name, still);
            }
            // Never waited for here: the player opens it on a thread of its own (see
            // `sp_video::Player::open`), and the layer shows the still until it has.
            let loops = if matches!(what, Announce::MediaPlaylist(_)) {
                !many
            } else {
                announcement_end_action(&item) == VideoEnd::Loop
            };
            match self.open_announcement_video(&item, loops, false) {
                Ok(player) => video = Some(player),
                Err(problem) => {
                    crate::applog::problem("announcements", &problem);
                    // A file just taken out of a followed folder: the layer goes on to what is
                    // left (see `followed`), with nothing to tell the operator.
                    if !self.gone_from_followed_folder(&item.path) {
                        // FFmpeg missing: fetched again where it can be, and said so.
                        let problem = self.video_problem(&item.path, problem);
                        if let Some(running) = self.running.as_mut() {
                            running.home_state.notices.trouble(problem);
                        }
                    }
                }
            }
        } else {
            // A picture is read for the screens at once, so it goes on as soon as it can.
            sp_render::read_ahead(&slide);
        }
        let on_slide_screens = self.still_on_slide_screens(what);
        let (slide, theme) = self.with_overlay(slide);
        let shown = Announcement {
            slide,
            theme,
            video: video.as_ref().map(|player: &sp_video::Player| (name.clone(), player.frames())),
            on_slide_screens,
        };
        let title = self.media_announcement_title(what, &item.name);
        if self.announcing.as_ref().is_none_or(|was| was.what != what) {
            crate::applog::event("announcements", &format!("playing {title}"));
        }
        self.send_announcement(what, &shown, title);
        // The wait for the video's first picture, counted from when it was asked for: on a
        // Mac, where the system's player can be kept waiting on the file (elsewhere the layer
        // shows its still until the first picture, with nothing said, as before).
        let first_picture = video
            .as_ref()
            .filter(|player| cfg!(target_os = "macos") && !player.ready())
            .map(|_| crate::video_wait::FirstPicture::new(asked, crate::video_wait::limit()));
        self.announcing = Some(Announcing {
            what,
            at,
            item: Some(item.id),
            since: Instant::now(),
            shown,
            video,
            first_picture,
            on_slide_screens,
            video_time: crate::media::VideoTime::default(),
            held: false,
        });
        self.refresh_preview(false);
        self.read_ahead_on_layer();
    }

    /// Whether what goes on round on the layer is still on the screens that show slides: a
    /// fresh start is; the same thing going on to its next slide or item keeps what it had.
    fn still_on_slide_screens(&self, what: Announce) -> bool {
        self.announcing.as_ref().filter(|on| on.what == what).is_none_or(|on| on.on_slide_screens)
    }

    /// A slide has gone on screen: the announcements go off every screen that shows slides, and
    /// stay off until started again. A lobby screen (announcements, no slides) keeps them; with
    /// none, the layer stops. Said once a run.
    pub(crate) fn announcements_off_for_slide(&mut self) {
        if !self.announcing.as_ref().is_some_and(|on| on.on_slide_screens) {
            return;
        }
        let lobby = self.running.as_ref().is_some_and(|running| lobby_screen(&running.home_state.screens));
        if lobby {
            let Some(on) = self.announcing.as_mut() else { return };
            on.on_slide_screens = false;
            on.shown.on_slide_screens = false;
            let shown = on.shown.clone();
            if let Some(output) = self.running.as_ref().and_then(|running| running.output.as_ref()) {
                output.send(OutputMsg::Announcement(Some(shown)));
            }
            crate::applog::event("announcements", "a slide went on screen: off the screens that show slides");
        } else {
            self.announcing = None;
            if let Some(running) = self.running.as_mut() {
                running.home_state.announcement_live = None;
                if let Some(output) = &running.output {
                    output.send(OutputMsg::Announcement(None));
                }
            }
            crate::applog::event("announcements", "a slide went on screen: the announcements stopped");
        }
        if !OFF_SAID.swap(true, std::sync::atomic::Ordering::Relaxed)
            && let Some(running) = self.running.as_mut()
        {
            running.home_state.notices.info(t(
                "tools.announce.off",
                "Announcements are off while a slide is on screen. Announce starts them again.",
            ));
        }
        if let Some(running) = self.running.as_ref() {
            running.home_window.request_redraw();
        }
    }

    /// What the window calls a picture or video on the layer: its name, after its media
    /// playlist's when it plays from one.
    pub(crate) fn media_announcement_title(&self, what: Announce, name: &str) -> String {
        match what {
            Announce::MediaPlaylist(id) => {
                let playlist = self.running.as_ref().and_then(|running| {
                    running.home_state.media_playlists.iter().find(|p| p.id == id).map(|p| p.name.clone())
                });
                format!("{} ({name})", playlist.unwrap_or_default())
            }
            Announce::Song(_) | Announce::Media(_) => name.to_owned(),
        }
    }

    /// Opens a video for the layer: playing, looping or not, silent on a quiet run (a test).
    fn open_announcement_video(
        &self,
        item: &MediaItem,
        looping: bool,
        with_ffmpeg: bool,
    ) -> Result<sp_video::Player, String> {
        let path = &item.path;
        let mut player = announcement_video_player(item, looping, with_ffmpeg)?;
        crate::set_video_volume(&mut player, self.video_level(), self.quiet());
        player.play();
        crate::applog::event(
            "announcements",
            &format!(
                "playing the video {} with {}",
                crate::file_name(path),
                if player.uses_ffmpeg() { "FFmpeg" } else { "the system's player" }
            ),
        );
        Ok(player)
    }

    /// Tells the screens what the layer shows, and the window what plays there.
    fn send_announcement(&mut self, what: Announce, shown: &Announcement, title: String) {
        if let Some(running) = self.running.as_mut() {
            if let Some(output) = &running.output {
                output.send(OutputMsg::Announcement(Some(shown.clone())));
            }
            running.home_state.announcement_live = Some((what, title));
            running.home_state.announced_last = Some(what);
            running.home_window.request_redraw();
        }
    }

    /// Has the next picture of a media playlist on the layer read for the screens ahead, so it
    /// goes on at once.
    fn read_ahead_on_layer(&mut self) {
        let Some(Announce::MediaPlaylist(id)) = self.announcing.as_ref().map(|on| on.what) else { return };
        let Some((at, shown)) = self.announcing.as_ref().map(|on| (on.at, on.item)) else { return };
        let (items, all) = (self.announcement_playlist_media(id, false), self.announcement_playlist_media(id, true));
        if items.is_empty() {
            return;
        }
        let shown = shown.and_then(|item| self.show.media().iter().position(|have| have.id == item));
        let next = shown
            .map_or((at + 1) % items.len(), |shown| crate::media::Round { items: &items, all: &all, at, shown }.next());
        if shown == Some(items[next]) {
            return;
        }
        if let Some(item) = self.show.media().get(items[next])
            && !crate::media::is_video(&item.path)
        {
            sp_render::read_ahead(&media_slide(&shown_name(&item.path), &item.name, item.fit));
        }
    }

    /// Moves the Announcements layer on: a song's slide or a playlist's picture when it has been
    /// up long enough, a playlist's video when it ends; keeps a video going, and has FFmpeg take
    /// over one the system's player can't play. Says when to look again.
    pub(crate) fn tick_announcements(&mut self) -> Option<Instant> {
        let (what, at, item, since) = self.announcing.as_ref().map(|on| (on.what, on.at, on.item, on.since))?;
        match what {
            Announce::Song(_) if self.announcing.as_ref().is_some_and(|on| on.held) => None,
            Announce::Song(song) => {
                let seconds = self
                    .show
                    .presentations()
                    .get(song)
                    .and_then(|s| s.slide(at))
                    .and_then(|(_, s)| s.advance)
                    .filter(|seconds| *seconds > 0.0)
                    .unwrap_or(SECONDS);
                let due = since + Duration::from_secs_f32(seconds);
                if Instant::now() < due {
                    return Some(due);
                }
                match self.next_announcement_slide(song, Some(at)) {
                    Some(next) => self.show_announcement_slide(song, next),
                    None => self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]),
                }
                // Looked at again straight away, to work out when the new slide is due.
                self.announcing.as_ref().map(|_| Instant::now() + Duration::from_millis(50))
            }
            Announce::Media(id) => {
                // A picture or video that has left the media bin leaves the layer, as does one
                // found missing or unreadable (put there by a macro at the start, before its file
                // was found not to be there).
                let unavailable =
                    self.running.as_ref().is_some_and(|running| running.home_state.media_unavailable.contains_key(&id));
                if unavailable || !self.show.media().iter().any(|have| have.id == id) {
                    self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
                    return None;
                }
                self.tick_announcement_video()
            }
            Announce::MediaPlaylist(id) => {
                let (items, all) =
                    (self.announcement_playlist_media(id, false), self.announcement_playlist_media(id, true));
                let index = item.and_then(|item| self.show.media().iter().position(|have| have.id == item));
                // One switched off in the playlist while it is on screen is still in it: it has
                // its time, then the playlist goes on past it.
                let off = index.is_some_and(|index| all.contains(&index) && !items.contains(&index));
                // The file on screen has left the folder the playlist follows: what goes on next,
                // and when, is worked out with the folder's files (`tick_followed`), which holds
                // the last picture rather than clearing while a new file may be on its way.
                if index.is_some_and(|index| !items.contains(&index)) && !off && self.follows_folder(id) {
                    let soon = Instant::now() + Duration::from_millis(250);
                    return Some(self.tick_announcement_video().map_or(soon, |at| at.min(soon)));
                }
                // Nothing left in it to play clears the layer; but the item shown, switched off
                // while it is up (or clicked while every item is off), stays, as the last item
                // that is on does: with nothing to go on to, it is never done.
                if items.is_empty() && !off {
                    self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
                    return None;
                }
                let is_video = index
                    .and_then(|index| self.show.media().get(index))
                    .is_some_and(|i| crate::media::is_video(&i.path));
                let ended = self.announcing.as_ref().and_then(|on| on.video.as_ref()).is_some_and(|v| v.ended());
                let round = index.map(|shown| crate::media::Round { items: &items, all: &all, at, shown });
                let seconds =
                    index.map_or(crate::media::PICTURE_SECONDS, |index| self.playlist_picture_seconds(id, index));
                // A video with a time of its own in the playlist gives way after it, or at its
                // end if that comes first; without one it plays to its end.
                let video_seconds = index.filter(|_| is_video).and_then(|index| self.playlist_video_seconds(id, index));
                // Its time counts while it is seen playing: from its first picture on the
                // screens, not while paused or waiting for the sound's output, and only with
                // another item to go on to.
                let has_others = round.is_some_and(|round| round.others());
                let played = self.announcing.as_mut().map_or(Duration::ZERO, |on| {
                    let plays = on.video.as_ref().is_some_and(|video| {
                        video.ready() && video.playing() && !video.waiting_for_output() && video.problem().is_none()
                    });
                    on.video_time.look(Instant::now(), is_video && plays && has_others)
                });
                let timed = crate::media::video_timed(played, video_seconds);
                // The item shown has gone from the playlist, or has had its time: the next one.
                let done = match round {
                    // Taken out of the playlist (or gone missing) while it is up: at once.
                    Some(round) if !round.listed() => true,
                    Some(round) if is_video => round.others() && (ended || timed),
                    Some(round) => round.picture_done(since.elapsed(), seconds),
                    None => true,
                };
                if done {
                    // After the one shown, wherever it is now (the playlist may have been
                    // reordered while it played); if it was switched off, the next that is on;
                    // if it was taken out, the one in its place.
                    let next_at = round.map_or(at % items.len(), |round| round.next());
                    self.show_media_announcement(what, next_at, items[next_at]);
                    return Some(Instant::now() + Duration::from_millis(50));
                }
                // A video loops while nothing else in the playlist is on, and plays to its end
                // once something is (an item switched on again while it loops).
                if is_video {
                    self.loop_as_playlist_asks(crate::followed::OnLayer::Announcements);
                }
                let video_due = self.tick_announcement_video();
                let others = round.is_some_and(|round| round.others());
                let picture_due = (!is_video && others).then(|| since + Duration::from_secs(u64::from(seconds)));
                // A video with a time of its own is looked at often enough to count it.
                let timed_due = video_seconds.filter(|_| others).map(|_| Instant::now() + Duration::from_millis(200));
                [video_due, picture_due, timed_due].into_iter().flatten().min()
            }
        }
    }

    /// Keeps the video on the layer going, if one plays: FFmpeg takes over a video the system's
    /// player can't play. Says when to look at it again.
    fn tick_announcement_video(&mut self) -> Option<Instant> {
        let on = self.announcing.as_mut()?;
        let what = on.what;
        let player = on.video.as_mut()?;
        let wait = player.tick();
        // What happens at the end is done once, as it comes: one chosen after is for the next.
        // Here only CLEAR does anything: NEXT stops, as STOP does, so the show behind the layer
        // isn't moved by it (see `then`).
        if player.take_ended()
            && let Announce::Media(id) = what
            && let Some(item) = self.show.media().iter().find(|item| item.id == id)
            && announcement_end_action(item) == VideoEnd::Clear
        {
            self.video_finished(sp_engine::Layer::Announcements, VideoEnd::Clear, id);
            return self.announcing.is_some().then(Instant::now);
        }
        if let Some(note) = player.take_note() {
            crate::applog::event("announcements", &note);
        }
        let handed = player.take_handed_over();
        let problem = player.problem();
        match handed {
            Some(Ok(path)) => {
                crate::applog::event(
                    "announcements",
                    &format!("{} took over at the end of the pass", crate::file_name(&path)),
                );
                let item = self.announcing.as_ref().and_then(|on| on.item);
                let item = item.and_then(|id| self.show.media().iter().find(|i| i.id == id));
                if item.is_some_and(|item| item.path != path) {
                    // Another item, from a followed folder: it is the one on screen now.
                    self.followed_took_over(crate::followed::OnLayer::Announcements, &path);
                } else if let Some(name) = item.map(|i| i.name.clone()) {
                    // The window names the new file (its media bin item has its name now).
                    let title = self.media_announcement_title(what, &name);
                    if let Some(running) = self.running.as_mut() {
                        running.home_state.announcement_live = Some((what, title));
                        running.home_window.request_redraw();
                    }
                }
            }
            Some(Err(problem)) => {
                crate::applog::problem("announcements", &format!("the new file couldn't take over: {problem}"))
            }
            None => {}
        }
        let Some(problem) = problem else {
            let first_picture = self.look_at_announcement_first_picture();
            return [Some(Instant::now() + wait), first_picture].into_iter().flatten().min();
        };
        let on = self.announcing.as_mut()?;
        let player = on.video.as_mut()?;
        crate::applog::problem("announcements", &problem);
        let uses_ffmpeg = player.uses_ffmpeg();
        let item = self
            .announcing
            .as_ref()
            .and_then(|on| on.item)
            .and_then(|id| self.show.media().iter().find(|item| item.id == id));
        let fallback = match item {
            Some(item) if !uses_ffmpeg => {
                let looping = if matches!(what, Announce::MediaPlaylist(_)) {
                    !self.announcement_has_others()
                } else {
                    announcement_end_action(item) == VideoEnd::Loop
                };
                self.open_announcement_video(item, looping, true).map(|mut player| {
                    let muted = self
                        .running
                        .as_ref()
                        .and_then(|r| r.home_state.announcement_media.as_ref())
                        .and_then(|shown| shown.video.as_ref())
                        .is_some_and(|live| live.muted);
                    crate::set_video_volume(&mut player, self.video_level(), self.quiet() || muted);
                    player
                })
            }
            _ => Err(problem),
        };
        let on = self.announcing.as_mut()?;
        match fallback {
            Ok(player) => {
                // The screens take the pictures from FFmpeg now; the same slide, so no dissolve.
                if let Some((_, frames)) = on.shown.video.as_mut() {
                    *frames = player.frames();
                }
                on.video = Some(player);
                let shown = on.shown.clone();
                if let Some(output) = self.running.as_ref().and_then(|running| running.output.as_ref()) {
                    output.send(OutputMsg::Announcement(Some(shown)));
                }
                Some(Instant::now() + Duration::from_millis(100))
            }
            Err(problem) => {
                on.video = None;
                // What was said of it not having started is over (`show_announcement_in_window`).
                on.first_picture = None;
                if let Some(running) = self.running.as_mut() {
                    running.home_state.notices.trouble(problem);
                }
                None
            }
        }
    }

    /// Looks again whether the video on the layer has given its first picture (see
    /// `video_wait`). Nothing waits for it meanwhile: the layer shows its still. Past the limit
    /// with none, the log says so and the operator is told once, naming the file; the video
    /// goes on opening (a slow computer's FFmpeg has taken 15 s and more), and a picture that
    /// comes after takes the notice back. Says when to look again.
    fn look_at_announcement_first_picture(&mut self) -> Option<Instant> {
        use crate::video_wait::Change;
        let on = self.announcing.as_mut()?;
        let player = on.video.as_ref()?;
        let wait = on.first_picture.as_mut()?;
        let now = Instant::now();
        let change = wait.look(player.ready(), now);
        let name = crate::file_name(player.path());
        let waited = format!("{:.1} s", wait.waited(now).as_secs_f64());
        match change {
            Change::GaveUp => {
                crate::applog::event(
                    "announcements",
                    &format!(
                        "no picture of {name} came in {waited}, the most a video's first picture is waited for: the \
                         layer goes on showing its still, and its pictures go on screen if they come"
                    ),
                );
                let text = crate::video_wait::not_started(&name, wait.limit());
                wait.notice = Some(text.clone());
                self.announcement_not_started = Some(text.clone());
                if let Some(running) = self.running.as_mut() {
                    running.home_state.notices.trouble(text);
                }
            }
            Change::CameLate => {
                crate::applog::event(
                    "announcements",
                    &format!("the first picture of {name} came {waited} after it was asked for, after the limit"),
                );
                if let Some(text) = wait.notice.take() {
                    self.announcement_not_started = None;
                    if let Some(running) = self.running.as_mut() {
                        running.home_state.notices.withdraw(&text);
                    }
                }
            }
            Change::Came | Change::Nothing => {}
        }
        self.announcing.as_ref()?.first_picture.as_ref()?.due(now)
    }

    /// Tells the window which picture or video the layer shows and how its video plays. Run on
    /// every pass of the event loop, so the window follows the layer however it changed (cleared,
    /// taken off by a slide, on to a media playlist's next item, FFmpeg taking over a video); it
    /// is drawn again only when what it shows changes (the time left, by whole seconds).
    pub(crate) fn show_announcement_in_window(&mut self) {
        // What was said of a video on the layer that hadn't started is taken back once it is no
        // longer true: the layer has gone on to something else (another item, Clear, a slide).
        if let Some(text) = self.announcement_not_started.as_ref() {
            let said_of = self.announcing.as_ref().and_then(|on| on.first_picture.as_ref()?.notice.as_ref());
            if said_of != Some(text) {
                crate::applog::event(
                    "announcements",
                    "the video the notice said hadn't started is no longer on the layer: the notice is taken back",
                );
                if let (Some(text), Some(running)) = (self.announcement_not_started.take(), self.running.as_mut()) {
                    running.home_state.notices.withdraw(&text);
                }
            }
        }
        let Some(running) = self.running.as_mut() else { return };
        let was = running.home_state.announcement_media.take();
        let now = self.announcing.as_ref().and_then(|on| {
            let item = on.item?;
            let video = on.video.as_ref().map(|player| {
                // The player doesn't say whether it is muted: the window remembers, for the same
                // video.
                let muted = was.as_ref().filter(|was| was.item == item).and_then(|was| was.video.as_ref());
                let media = self.show.media().iter().find(|have| have.id == item);
                crate::home::VideoLive {
                    name: media.map(|have| have.name.clone()).unwrap_or_default(),
                    position: player.position(),
                    duration: player.duration(),
                    playing: player.playing(),
                    looping: player.looping(),
                    muted: muted.is_some_and(|video| video.muted),
                    end_action: media.map_or(VideoEnd::Loop, announcement_end_action),
                    in_playlist: matches!(on.what, Announce::MediaPlaylist(_)),
                    settings: media.map_or_else(Default::default, |have| have.video),
                }
            });
            Some(Shown { item, video, over_slides: on.on_slide_screens })
        });
        let sound = |shown: &Option<Shown>| {
            shown
                .as_ref()
                .and_then(|shown| shown.video.as_ref().map(|video| (shown.item, shown.over_slides, video.muted)))
        };
        if sound(&was) != sound(&now) {
            crate::redraw_video_sound(running);
        }
        // Only the Program preview's readout shows the position, in whole seconds.
        let shows_position = running.home_state.preview_painted && !running.home_occluded;
        let drawn = |shown: &Option<Shown>| {
            shown.clone().map(|mut shown| {
                if let Some(video) = shown.video.as_mut() {
                    video.position = if shows_position { video.position.floor() } else { 0.0 };
                }
                shown
            })
        };
        if drawn(&was) != drawn(&now) {
            running.home_window.request_redraw();
        }
        running.home_state.announcement_media = now;
    }

    /// Carries out what the operator asked of the video on the layer, from the keys under the
    /// preview.
    pub(crate) fn handle_announcement_video(&mut self) {
        let quiet = self.quiet();
        let Some(running) = self.running.as_mut() else { return };
        let Some(request) = running.home_state.announcement_video_request.take() else { return };
        let Some(on) = self.announcing.as_mut() else { return };
        let Some(id) = on.item else { return };
        let shown = running
            .home_state
            .announcement_media
            .as_mut()
            .filter(|shown| shown.item == id)
            .and_then(|shown| shown.video.as_mut());
        let (Some(player), Some(shown)) = (on.video.as_mut(), shown) else { return };
        let settings = crate::ask_of_video(player, shown, request, (running.home_state.video_level, quiet));
        running.home_window.request_redraw();
        crate::redraw_video_sound(running);
        // Started over in a media playlist going round: the time it has of its own starts again.
        if request == crate::home::VideoRequest::Restart {
            on.video_time.start_over();
        }
        if let Some(settings) = settings {
            self.keep_video_settings(id, settings);
        }
        self.remote.stir();
    }

    pub(crate) fn sync_announcement_video_settings(&mut self) {
        let quiet = self.quiet();
        let level = self.video_level();
        let has_others = self.announcement_has_others();
        let Some(on) = self.announcing.as_mut() else { return };
        let Some(item) = on.item.and_then(|id| self.show.media().iter().find(|item| item.id == id)) else { return };
        let Some(player) = on.video.as_mut() else { return };
        let muted = self
            .running
            .as_ref()
            .and_then(|r| r.home_state.announcement_media.as_ref())
            .filter(|shown| shown.item == item.id)
            .and_then(|shown| shown.video.as_ref())
            .is_some_and(|live| live.muted);
        let loops = if matches!(on.what, Announce::MediaPlaylist(_)) {
            !has_others
        } else {
            announcement_end_action(item) == VideoEnd::Loop
        };
        player.set_looping(loops);
        player.set_playback_range(crate::video_range(item.video));
        crate::set_video_volume(player, level, quiet || muted);
    }

    /// The video of a media bin item playing on the layer has a new file: it is opened now and
    /// takes over at the end of the pass under way (see `play_new_file_next`). Nothing for an
    /// item not playing there, or one of several in a media playlist going round (the playlist
    /// opens the new file next time round).
    pub(crate) fn play_next_on_layer(&mut self, id: Uuid, path: &std::path::Path) -> Result<(), String> {
        let one_of_many = matches!(self.announcing.as_ref().map(|on| on.what), Some(Announce::MediaPlaylist(_)))
            && self.announcement_has_others();
        let Some(on) = self.announcing.as_mut().filter(|on| on.item == Some(id)) else { return Ok(()) };
        let Some(player) = on.video.as_mut().filter(|_| !one_of_many) else { return Ok(()) };
        player.play_next(path)?;
        crate::applog::event("announcements", &format!("{} takes over at the end of the pass", crate::file_name(path)));
        Ok(())
    }

    /// Whether the media playlist on the layer has an item that is on other than the one shown:
    /// something to go on to (never for anything else on the layer).
    pub(crate) fn announcement_has_others(&self) -> bool {
        let Some((Announce::MediaPlaylist(id), item)) = self.announcing.as_ref().map(|on| (on.what, on.item)) else {
            return false;
        };
        match item.and_then(|item| self.show.media().iter().position(|have| have.id == item)) {
            Some(shown) => self.announcement_playlist_has_others(id, shown),
            None => self.announcement_playlist_media(id, false).len() > 1,
        }
    }

    /// The media bin items on the Announcements layer, or that will be: the picture or video
    /// itself, or every item of the media playlist (so a followed folder doesn't take one out
    /// of the bin from under it).
    pub(crate) fn announced_media(&self) -> Vec<Uuid> {
        let Some(on) = self.announcing.as_ref() else { return Vec::new() };
        let mut items: Vec<Uuid> = on.item.into_iter().collect();
        if let Announce::MediaPlaylist(id) = on.what {
            items.extend(
                self.announcement_playlist_media(id, false)
                    .into_iter()
                    .filter_map(|at| self.show.media().get(at).map(|i| i.id)),
            );
        }
        items
    }

    /// What the Announcements layer plays, in words, for `sp status`: the song and its slide
    /// (from 1), the picture or video, or the media playlist and the item it is on.
    pub(crate) fn announcing_words(&self) -> Option<String> {
        let on = self.announcing.as_ref()?;
        match on.what {
            Announce::Song(song) => {
                let song = self.show.presentations().get(song)?;
                Some(format!("{}, slide {}", song.title, on.at + 1))
            }
            Announce::Media(_) | Announce::MediaPlaylist(_) => self
                .running
                .as_ref()
                .and_then(|running| running.home_state.announcement_live.as_ref())
                .map(|(_, title)| title.clone()),
        }
        .map(|words| {
            if on.on_slide_screens { words } else { format!("{words} (lobby screens only: a slide went on screen)") }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clear_takes_the_layer_off_whenever_the_screens_hold_it() {
        use sp_engine::{Command, Layer};
        let live = || Some((Announce::Song(0), "Notices".to_owned()));
        for clear in [Command::ClearAll, Command::Clear(Layer::Announcements)] {
            assert!(clear_layer(&mut Some(()), &mut live(), true, &clear));
            // Held by the screens, or named in the window, with nothing known to play there.
            assert!(clear_layer(&mut None::<()>, &mut None, true, &clear));
            let mut named = live();
            assert!(clear_layer(&mut None::<()>, &mut named, false, &clear));
            assert_eq!(named, None);
            assert!(!clear_layer(&mut None::<()>, &mut None, false, &clear), "nothing there");
        }
        let (mut playing, mut named) = (Some(()), live());
        for other in [Command::Clear(Layer::Slides), Command::Clear(Layer::Media), Command::Next] {
            assert!(!clear_layer(&mut playing, &mut named, true, &other));
        }
        assert!(playing.is_some() && named.is_some(), "any other command leaves it on");
    }

    #[test]
    fn announcement_video_lends_planes_and_keeps_alpha_rows() {
        crate::tests::assert_box_video_formats("announcements", |path, with_ffmpeg| {
            let item = MediaItem::new("Notices".to_owned(), path.to_owned());
            announcement_video_player(&item, true, with_ffmpeg)
        });
    }

    /// A song's slide that is only media (a video dragged into the song) is drawn with Blank
    /// where its media is shown, but the layer shows the slide without it: there it stays the
    /// empty slide of its theme it always was, with the theme's layout for words, whose
    /// background covers what is under the layer. Any other slide is shown as it is.
    #[test]
    fn a_songs_slide_that_is_only_media_stays_an_empty_slide_of_its_theme_on_the_layer() {
        let theme = Theme::builtin();
        let video =
            Slide { actions: vec![sp_model::ShowAction::Media { id: Uuid::new_v4() }], ..Slide::new(Vec::new()) };
        assert!(theme.template_for(&video).is_some_and(|template| template.free_form), "Blank, with its media");
        let shown = song_slide(&video, &theme);
        let on_layer = theme.template_for(&shown).expect("a layout");
        assert!(!on_layer.free_form, "drawn with {}", on_layer.name);
        assert_eq!(Some(on_layer.id), theme.template_for(&Slide::new(Vec::new())).map(|template| template.id));
        assert_eq!(Slide { template: None, ..shown }, video, "nothing else of it changes");
        let words = Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Welcome")]);
        assert_eq!(song_slide(&words, &theme), words);
    }

    #[test]
    fn a_picture_or_video_on_the_layer_is_one_box_filling_the_screen_as_its_item_is_set() {
        let slide = media_slide("/media/notices.mp4", "notices.mp4", sp_model::ImageFit::Fit);
        assert_eq!(slide.objects.len(), 1);
        let object = &slide.objects[0];
        assert_eq!(object.frame, Some(sp_model::WHOLE_SLIDE));
        assert!(matches!(
            &object.kind,
            sp_model::ObjectKind::Image { file, fit: sp_model::ImageFit::Fit, .. } if file == "/media/notices.mp4"
        ));
        assert!(object.fill.is_none() && object.stroke.is_none(), "nothing drawn around it");
        assert_eq!(media_theme().background, Some(sp_model::Rgba::BLACK), "black covers what is under the layer");
    }

    #[test]
    fn a_picture_or_video_chosen_for_the_announcements_plays_there_when_clicked_every_time() {
        use sp_model::{Announced, MediaItem, ShowAction};
        let canva = Path::new("/library/Media/Canva Sync");
        let video = MediaItem::new("Notices.mp4".to_owned(), "/library/Media/Canva Sync/Notices.mp4".into());
        let picture = MediaItem::new("Welcome.png".to_owned(), "/pictures/Welcome.png".into());
        let mut loop_list = crate::media::Playlist::new("Loop".to_owned());
        loop_list.files = vec![video.path.clone(), picture.path.clone()];
        let mut synced = crate::media::Playlist::new("Announcements".to_owned());
        synced.folder = Some(canva.to_owned());
        synced.files = vec![video.path.clone()];
        let other = crate::media::Playlist::new("Backgrounds".to_owned());
        let playlists = vec![loop_list.clone(), synced.clone(), other.clone()];
        let step = |what| crate::macros::Macro {
            actions: vec![ShowAction::Announce { what }],
            ..crate::macros::Macro::new("Before the service".to_owned())
        };
        let nowhere = Path::new("/elsewhere");
        let plain = vec![loop_list.clone(), other.clone()];

        // Nothing chosen for the layer: a click shows it behind the words, as before.
        assert_eq!(of_media(&video, None, &[], &plain, nowhere), None);
        assert_eq!(of_playlist(loop_list.id, None, &[], &plain, nowhere), None);
        // Played there (now, or before and cleared since, or taken off by a slide): there again.
        assert_eq!(
            of_media(&video, Some(Announce::Media(video.id)), &[], &plain, nowhere),
            Some((Announce::Media(video.id), Some(video.id)))
        );
        assert_eq!(of_media(&picture, Some(Announce::Media(video.id)), &[], &plain, nowhere), None, "only that one");
        // A media playlist played there: any of its items plays it, from that item.
        let last = Some(Announce::MediaPlaylist(loop_list.id));
        assert_eq!(
            of_media(&picture, last, &[], &plain, nowhere),
            Some((Announce::MediaPlaylist(loop_list.id), Some(picture.id)))
        );
        assert_eq!(
            of_playlist(loop_list.id, last, &[], &plain, nowhere),
            Some((Announce::MediaPlaylist(loop_list.id), None))
        );
        assert_eq!(of_playlist(other.id, last, &[], &plain, nowhere), None);
        // A macro's step plays it there (a start-up macro's loop): the first click too.
        let macros = [step(Announced::MediaPlaylist { id: loop_list.id })];
        assert_eq!(
            of_media(&picture, None, &macros, &plain, nowhere),
            Some((Announce::MediaPlaylist(loop_list.id), Some(picture.id)))
        );
        let macros = [step(Announced::Media { id: picture.id })];
        assert_eq!(
            of_media(&picture, None, &macros, &plain, nowhere),
            Some((Announce::Media(picture.id), Some(picture.id)))
        );
        assert_eq!(of_media(&video, None, &macros, &plain, nowhere), None);
        // The media playlist following Canva Sync's folder is the church's announcements.
        assert_eq!(
            of_media(&video, None, &[], &playlists, canva),
            Some((Announce::MediaPlaylist(synced.id), Some(video.id)))
        );
        assert_eq!(
            of_playlist(synced.id, None, &[], &playlists, canva),
            Some((Announce::MediaPlaylist(synced.id), None))
        );
        assert_eq!(of_media(&picture, None, &[], &playlists, canva), None, "not in it");
        // What last played there comes first: the video plays on in the loop it was playing in.
        let last = Some(Announce::MediaPlaylist(loop_list.id));
        assert_eq!(
            of_media(&video, last, &[], &playlists, canva),
            Some((Announce::MediaPlaylist(loop_list.id), Some(video.id)))
        );
    }

    #[test]
    fn a_click_on_what_the_layer_shows_already_changes_nothing() {
        let (a, b, list) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let video = Announce::Media(a);
        assert!(shows_already(Some((video, Some(a), true)), video, Some(a)), "the video isn't started again");
        assert!(
            !shows_already(Some((video, Some(a), false)), video, Some(a)),
            "back over the slides after a slide took it off"
        );
        assert!(!shows_already(None, video, Some(a)));
        let round = Announce::MediaPlaylist(list);
        assert!(shows_already(Some((round, Some(a), true)), round, Some(a)));
        assert!(!shows_already(Some((round, Some(a), true)), round, Some(b)), "another of its items: on to it");
        assert!(shows_already(Some((round, Some(a), true)), round, None), "the playlist itself, playing");
        assert!(!shows_already(Some((video, Some(a), true)), round, Some(a)), "the same video, from a playlist");
    }

    #[test]
    fn only_a_screen_in_use_showing_announcements_and_no_slides_keeps_them_when_a_slide_goes_up() {
        use crate::screens::{Kind, Look, Output, Screen};
        let screen = |look: Look, output: Output, kind: Kind| Screen {
            look,
            output,
            kind,
            ..Screen::new("S".to_owned(), Output::Window)
        };
        let usual = screen(Look::default(), Output::Window, Kind::Audience);
        let lobby_look = Look { slides: false, ..Look::default() };
        assert!(!lobby_screen(std::slice::from_ref(&usual)), "screens that show slides take them off");
        assert!(
            lobby_screen(&[usual.clone(), screen(lobby_look, Output::Window, Kind::Audience)]),
            "a lobby keeps them"
        );
        assert!(!lobby_screen(&[screen(lobby_look, Output::Off, Kind::Audience)]), "one switched off doesn't count");
        assert!(!lobby_screen(&[screen(lobby_look, Output::Window, Kind::Stage)]), "nor a stage screen");
        let no_announcements = Look { slides: false, announcements: false, ..Look::default() };
        assert!(!lobby_screen(&[screen(no_announcements, Output::Window, Kind::Audience)]), "nor one without them");
    }
}
