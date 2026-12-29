//! What the app publishes for remote pages, from the data it already keeps (never by looking at
//! the window), and the slide pictures it draws for them with the window's own painter.
//!
//! Times are milliseconds since 1970 on the server's clock (the snapshot says what that clock
//! read when it was sent): when a timer was started and what it had counted before, when a
//! video or a track would have been at its start, when the slide on screen goes on by itself.
//! Nothing that ticks is ever sent: the page works the time shown out for itself.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use sp_model::{MediaItem, Slide, Theme, Uuid};

use super::server::Rgba;
use super::server::pictures::Key;
use crate::i18n::Language;
use crate::service::Services;
use crate::thumbs::small::Try;
use crate::thumbs::{Alone, Who};

/// The state is published at most this often while anything reads it.
pub const PUBLISH_EVERY: Duration = Duration::from_millis(50);
/// The parts that change seldom (the library, the playlists, the media bin, the theme
/// versions) at most this often.
pub const SLOW_EVERY: Duration = Duration::from_secs(1);

/// Those parts, by name. The library and the bin grow with what a church has, so each is made only
/// for something that reads it, and only when something it is made of has changed since
/// ([`LibraryFrom`], [`BinFrom`]). The other two are a few lines, and are made each time they are
/// due.
pub const SLOW_PARTS: [&str; 4] = ["playlists", "library", "bin", "versions"];

/// The seldom-changing parts to make for a publish on this `pass` when they are due (`slow`): those
/// something reads (`reads`), or, asked for now ([`Pass::Connected`]), all of them.
fn slow_parts(slow: bool, pass: Pass, reads: impl Fn(&str) -> bool) -> Vec<&'static str> {
    SLOW_PARTS.into_iter().filter(|part| slow && (pass == Pass::Connected || reads(part))).collect()
}

/// Everything the `library` part is made of: while it is the same, so is the part.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryFrom<'a> {
    /// The songs ([`sp_engine::Show::version`]).
    songs: u64,
    /// The places that hold no song of the library, and the songs deleted.
    hidden: [usize; 7],
    removed: Cow<'a, [usize]>,
    /// What the libraries know the songs by.
    keys: Cow<'a, [String]>,
    libraries: Cow<'a, [crate::libraries::Library]>,
}

impl LibraryFrom<'_> {
    fn kept(self) -> LibraryFrom<'static> {
        LibraryFrom {
            songs: self.songs,
            hidden: self.hidden,
            removed: Cow::Owned(self.removed.into_owned()),
            keys: Cow::Owned(self.keys.into_owned()),
            libraries: Cow::Owned(self.libraries.into_owned()),
        }
    }
}

/// Everything the `bin` part is made of: while it is the same, so is the part.
#[derive(Clone, Debug, PartialEq)]
pub struct BinFrom<'a> {
    /// The items ([`sp_engine::Show::media_version`]).
    items: u64,
    /// Which of them have a small copy ([`crate::bin_pictures::BinPictures::small_changes`]).
    pictures: u64,
    /// What stands in the way of showing the files ([`crate::file_facts::FileFacts::changes`]), and
    /// the language it is said in.
    files: u64,
    language: Language,
    playlists: Cow<'a, [crate::media::Playlist]>,
}

impl BinFrom<'_> {
    fn kept(self) -> BinFrom<'static> {
        BinFrom {
            items: self.items,
            pictures: self.pictures,
            files: self.files,
            language: self.language,
            playlists: Cow::Owned(self.playlists.into_owned()),
        }
    }
}

/// The app's own part: the language its words are in now (the one chosen, or the computer's
/// when the setting follows it: never "auto"), and how that language writes numbers and
/// quotation marks (`locales/<language>/format.json`).
pub fn app_part(language: Language) -> Value {
    json!({"language": language.code(), "format": crate::i18n::number_format(language)})
}

/// The app's own part as pages are sent it: [`app_part`], and what puts a slide on screen with the
/// pointer (Settings › Keys' Show a slide with), which a page follows and can't set here.
fn app_part_with(language: Language, click: crate::key_table::SlideClick) -> Value {
    let mut part = app_part(language);
    part["slide_click"] = json!(click.code());
    part
}

/// What a page counts the slides of the playlist's passages by: its number goes up when they may be
/// others than it has read (`BiblePage::slides_changed`), and only then.
pub fn passages_part(bible: &crate::home::BiblePage) -> Value {
    json!({"split": bible.slides_changed()})
}

fn undo_part(history: &crate::ShowHistory, pending: &[crate::removed::Removed], editing: bool) -> Value {
    let next = |redo| {
        let step = match pending.last() {
            None => history.next(redo),
            Some(step) if !redo => Some((step.label(), &history.by)),
            Some(_) => None,
        };
        match step {
            Some((what, by)) => {
                let mut entry = json!({"can": true, "what": what, "by": by.words()});
                if history
                    .next_removed_with_pending(redo, pending)
                    .and_then(crate::removed::Removed::at_computer)
                    .is_some()
                {
                    entry["at_computer"] = json!(true);
                }
                entry
            }
            None => json!({"can": false, "what": null, "by": null}),
        }
    };
    json!({"undo": next(false), "redo": next(true), "editing": editing})
}

/// A built-in name as pages are sent it, under `keys` (its name, the mark, the label): the name
/// kept, in English as the files keep it; `true`; and the name as the window shows it now, only
/// when that differs. The page shows the label, else the name.
fn put_built_in(object: &mut Map<String, Value>, keys: [&str; 3], name: &str, shown: &str) {
    let [name_key, mark, label] = keys;
    object.insert(name_key.to_owned(), json!(name));
    object.insert(mark.to_owned(), json!(true));
    if shown == name {
        object.remove(label);
    } else {
        object.insert(label.to_owned(), json!(shown));
    }
}

/// A playlist's name as pages are sent it, put in `object`: its own name; but the untouched
/// first playlist of a first start ([`Services::first_is_the_apps`]) by the app's name for it,
/// "Service", `built_in`, with the label the window shows ("Culto"). Taken from the mark, not
/// from the name kept, which follows the language a moment later.
pub fn put_playlist_name(services: &Services, at: usize, object: &mut Map<String, Value>) {
    let Some(list) = services.list.get(at) else { return };
    if at == 0 && services.first_is_the_apps() {
        let (_, english) = crate::service::FIRST_PLAYLIST;
        put_built_in(object, ["name", "built_in", "label"], english, crate::service::first_playlist_name());
    } else {
        object.insert("name".to_owned(), json!(list.name));
    }
}

/// The `playlists` part: each playlist with its number, name, how many items, rev and whether it
/// is in front.
pub fn playlists_part(services: &Services) -> Value {
    let front = services.front_at();
    let order_rev = services.order_rev();
    let lists: Vec<Value> = services
        .list
        .iter()
        .enumerate()
        .map(|(at, list)| {
            let mut entry = Map::new();
            entry.insert("number".to_owned(), json!(at + 1));
            put_playlist_name(services, at, &mut entry);
            entry.insert("items".to_owned(), json!(list.items.len()));
            entry.insert("rev".to_owned(), json!(list.rev()));
            entry.insert("order_rev".to_owned(), json!(order_rev));
            entry.insert("front".to_owned(), json!(at == front));
            Value::Object(entry)
        })
        .collect();
    json!(lists)
}

/// Beside `live.main_theme`: when the main theme is the built-in one under the app's name for it,
/// `main_theme_built_in` and, as the window shows it ("Incluido"), `main_theme_label`.
pub fn put_main_theme(theme: Option<&Theme>, live: &mut Map<String, Value>) {
    if let Some(theme) = theme.filter(|theme| (theme.id, theme.name.as_str()) == sp_model::BUILTIN_THEME) {
        let shown = crate::theme_store::shown_theme_name(theme);
        put_built_in(live, ["main_theme", "main_theme_built_in", "main_theme_label"], &theme.name, &shown);
    }
}

/// A media bin item's picture's look: its id, how it fills, and whether it has been read.
fn media_look(item: &MediaItem, read: bool) -> String {
    format!("{:016x}", hash_of(&format!("media|{}|{:?}|{read}", item.id, item.fit)))
}

/// The `bin` part: the media bin's items, each with its poster's address, and the media playlists.
/// `by_id` says that `media show`, `media delete`, `media move` and the other commands that name a
/// bin item take its `id` (a page should send that, not the number, which changes when the bin is
/// put in another order). A video input (an NDI source, or a camera or capture card on this
/// computer) has `input` (its page id, short name, computer and kind) and no poster: it has no picture
/// of its own to draw.
///
/// `read` says whether an item's picture has been read, and `refused` why it can't be shown now, as
/// a tap on it is told (an input says how it stands itself). The items are gone through once,
/// however many there are.
fn bin_part<'a>(
    media: impl IntoIterator<Item = &'a MediaItem>,
    read: impl Fn(&MediaItem) -> bool,
    refused: impl Fn(&MediaItem) -> Option<String>,
    uploads: Option<&Path>,
    playlists: &[crate::media::Playlist],
) -> Value {
    let mut ids: HashMap<&Path, Uuid> = HashMap::new();
    let mut items = Vec::new();
    for item in media {
        ids.entry(&item.path).or_insert(item.id);
        let id = item.id;
        let source = item.ndi_source();
        let poster = source.is_none().then(|| format!("/thumb/{id}/usual/{}.jpg", media_look(item, read(item))));
        let input = source.map(|source| {
            json!({"id": crate::ndi_in::page_id(source), "name": sp_model::ndi_short_name(source),
                   "computer": sp_model::ndi_computer(source), "kind": crate::ndi_in::page_kind(source)})
        });
        // A picture or video sent from a page is deleted with its item: the page says so first.
        let sent = uploads.is_some_and(|folder| crate::media::is_sent(&item.path, folder));
        items.push(json!({"number": items.len() + 1, "id": id, "name": item.name,
                   "kind": if crate::media::is_video(&item.path) { "video" } else { "picture" },
                   "fit": format!("{:?}", item.fit).to_lowercase(), "loop": item.looping, "poster": poster,
                   "input": input, "sent": sent, "refused": refused(item)}));
    }
    // Membership comes from files. The per-file settings only hold exceptions, such as items
    // switched off or given a time of their own.
    let id_of = |file: &Path| ids.get(file).copied();
    let playlist = |p: &crate::media::Playlist| {
        let items: Vec<Uuid> = p.files.iter().filter_map(|file| id_of(file)).collect();
        let off: Vec<Uuid> = p.own.iter().filter(|own| own.off).filter_map(|own| id_of(&own.file)).collect();
        let times: Map<String, Value> = p
            .own
            .iter()
            .filter_map(|own| Some((id_of(&own.file)?.to_string(), json!(p.own_seconds(&own.file)?))))
            .collect();
        json!({"id": p.id, "name": p.name, "seconds": p.seconds.unwrap_or(crate::media::PICTURE_SECONDS),
               "items": items, "off": off, "times": times, "announce": p.announce})
    };
    let playlists: Vec<Value> = playlists.iter().map(playlist).collect();
    json!({"items": items, "playlists": playlists, "by_id": true})
}

/// Whether the seldom-changing parts go with this publish: when they are due, for a page just
/// connected (`force`), and when the app's language changed since the last publish, so every part
/// with a label goes in the same change as the `app` part.
fn slow_now(force: bool, slow_due: Instant, now: Instant, language_changed: bool) -> bool {
    force || slow_due <= now || language_changed
}

/// What the loop does about the state for pages each time round, while any are connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Publish {
    /// Publish it now; the seldom-changing parts too, with `slow`.
    Now { slow: bool },
    /// Nothing now: look again then.
    At(Instant),
}

/// When the state for pages is looked at.
///
/// The loop comes round to it once it has done what it came for (`about_to_wait`), but only
/// after drawing every window that asked to be drawn meanwhile, and a command asks the
/// operator's window to be drawn for what it changed. A drawing takes a few milliseconds with a
/// graphics card, and a second or more on a computer that draws with its processor (GitHub's
/// Windows runners), which pages would wait for. So the state is also published right after
/// each command that may have changed something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// Once the loop has done what it came for: what happened is published, at most every
    /// [`PUBLISH_EVERY`], and nothing is left to look at until something happens again.
    Loop,
    /// Right after a command (from `sp`, a page, an AI assistant) that may have changed
    /// something: published now, whatever the pace. Commands are few, and someone waits for each
    /// one's change: a page may send twenty a second (forty in a burst) and all pages together
    /// forty a second (eighty in a burst), and `sp`'s and an assistant's come one to a connection
    /// over the command socket, at most 16 connections at once, each command waiting for its
    /// reply from the main thread, which takes them up one at a time. The seldom-changing parts
    /// go only when they are due, and what the loop does after it (the clocks it runs, what
    /// follows from the change) is still the loop's to publish.
    Command,
    /// For a page just connected: now, every part.
    Connected,
}

impl Pass {
    /// Whether a publish on this pass leaves nothing for the loop to look at until something
    /// happens again. One right after a command doesn't: what follows from it is still to come.
    pub fn settles(self) -> bool {
        matches!(self, Pass::Loop | Pass::Connected)
    }
}

/// When the state was last published (all of it, and its seldom-changing parts), and whether
/// anything has happened since that may have changed it ([`super::Remote::stir`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct Cadence {
    pub published: Option<Instant>,
    pub published_slow: Option<Instant>,
    pub stirred: bool,
}

impl Cadence {
    /// Whether the state is published now (on this `pass`; with the app's language changed,
    /// every part goes at once, in the new one), or when to look again.
    ///
    /// What happened is published as soon as the loop has done it, at most every
    /// [`PUBLISH_EVERY`]: something that comes sooner is published when that time comes. A
    /// command's change goes at once, whatever the pace ([`Pass::Command`]). The
    /// seldom-changing parts go with any publish from a little before their time, so whatever
    /// happens then (a running timer's second, say) carries them, with no wake of their own. When
    /// nothing happens, the loop wakes for the state only a little after their time, a backstop
    /// for anything changed without stirring the loop, never at the rate of [`PUBLISH_EVERY`]: a
    /// loop that woke for nothing once kept publishing twenty times a second, and woke more than
    /// thirty times a second, with a page connected and nothing happening.
    pub fn next(&self, now: Instant, pass: Pass, language_changed: bool) -> Publish {
        let slow_due = self.published_slow.map_or(now, |at| at + SLOW_EVERY);
        let slow = slow_now(pass == Pass::Connected, slow_due, now + PUBLISH_EVERY, language_changed);
        if matches!(pass, Pass::Connected | Pass::Command) {
            return Publish::Now { slow };
        }
        if self.stirred || language_changed {
            let due = self.published.map_or(now, |at| at + PUBLISH_EVERY);
            return if due <= now { Publish::Now { slow } } else { Publish::At(due) };
        }
        let backstop = self.published_slow.map_or(now, |at| at + SLOW_EVERY + PUBLISH_EVERY);
        if backstop <= now { Publish::Now { slow: true } } else { Publish::At(backstop) }
    }

    /// A wall clock step changes the timestamps in the state, so publish a full update at once.
    fn next_with_clock(&self, now: Instant, pass: Pass, language_changed: bool, clock: &mut super::Clock) -> Publish {
        if clock.follow_wall() { Publish::Now { slow: true } } else { self.next(now, pass, language_changed) }
    }
}

/// What makes a slide's picture what it is, cached per theme: hashing a theme's JSON each time
/// would cost more than drawing.
#[derive(Default)]
pub struct Looks {
    themes: Vec<(Arc<Theme>, u64)>,
    /// When a playing video or track would have been at its start, as last published; kept
    /// while a new reading is within a quarter second of it, so a position read a moment later
    /// doesn't make a change.
    anchors: [Option<u64>; 2],
}

const VIDEO: usize = 0;
const AUDIO: usize = 1;

fn hash_of(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl Looks {
    fn theme(&mut self, theme: &Arc<Theme>) -> u64 {
        if let Some((_, hash)) = self.themes.iter().find(|(kept, _)| Arc::ptr_eq(kept, theme)) {
            return *hash;
        }
        let hash = hash_of(&serde_json::to_string(&**theme).unwrap_or_default());
        if self.themes.len() >= 32 {
            self.themes.remove(0);
        }
        self.themes.push((theme.clone(), hash));
        hash
    }

    /// When something playing `position` in would have been at its start, steady from reading to
    /// reading.
    fn anchor(&mut self, which: usize, now_ms: u64, position: Duration) -> u64 {
        let anchor = now_ms.saturating_sub(position.as_millis() as u64);
        match self.anchors[which] {
            Some(kept) if kept.abs_diff(anchor) < 250 => kept,
            _ => {
                self.anchors[which] = Some(anchor);
                anchor
            }
        }
    }
}

/// Whether another page's picture may be tried at once after this one. Not after one that failed: each such
/// try can hold the window's thread for half a second.
fn may_try_another(drawn: Option<&Alone>) -> bool {
    !matches!(drawn, Some(Alone::NoRoom | Alone::Tried(Err(_))))
}

/// The look of a slide's picture after `step` of the `clicks` it has: its look, 16 digits, and four more for
/// the click. As it is for the whole slide (`None`), and for one without clicks.
fn at_click(look: String, step: Option<u16>, clicks: usize) -> String {
    match step.filter(|_| clicks > 0) {
        Some(step) => format!("{look}{:04x}", usize::from(step).min(clicks)),
        None => look,
    }
}

impl crate::App {
    /// What makes a slide's picture what it is (its objects, its theme, the version it is drawn
    /// in, the media behind it and whether that picture has been read yet), as a short word for
    /// its address: the address changes when the picture would.
    pub(crate) fn slide_look(&mut self, at: usize, slide: &Slide, version: Option<Uuid>) -> String {
        let theme = self.theme_of(at).clone();
        let theme_hash = self.remote.looks.theme(&theme);
        let media = crate::home::media_of(slide).map(|id| {
            let fit = self.show.media().iter().find(|item| item.id == id).map(|item| format!("{:?}", item.fit));
            (id, self.bin_pictures.small(id).is_some(), fit)
        });
        let slide_json = serde_json::to_string(slide).unwrap_or_default();
        // A box showing a timer is drawn with the time it starts from: a new picture when a
        // timer is made, deleted or set to count another way, not as it runs.
        let timers = match &self.running {
            Some(running) if crate::links::shows_a_timer(slide) => {
                format!("|{:x}", crate::links::timers_said(&running.home_state.timers))
            }
            _ => String::new(),
        };
        format!("{:016x}", hash_of(&format!("{slide_json}|{theme_hash}|{version:?}|{media:?}{timers}")))
    }

    /// The address of a slide's picture for pages.
    pub(crate) fn thumb_address(&mut self, at: usize, slide: &Slide, version: Option<Uuid>) -> String {
        let look = self.slide_look(at, slide, version);
        let version = version.map_or_else(|| "usual".to_owned(), |v| v.to_string());
        format!("/thumb/{}/{version}/{look}.jpg", slide.id)
    }

    /// The same for the slide on the screens: while clicks bring and take away what is on it, its picture is
    /// of what shows after those so far, never of what is still to come.
    fn live_thumb_address(&mut self, at: usize, slide: &Slide, version: Option<Uuid>) -> String {
        let address = self.thumb_address(at, slide, version);
        match slide.clicks().len() {
            0 if !slide.moves() => address,
            clicks => {
                let look = address.trim_end_matches(".jpg");
                format!("{look}{:04x}.jpg", self.show.build_step().min(clicks))
            }
        }
    }

    /// The slide a page's picture is of, if it is one, and the look it has now (an item of the media bin's,
    /// if it is none), with the click it is asked at; `None` when there is neither.
    fn page_picture(&mut self, (id, version, step): Key) -> Option<(Option<(usize, Slide)>, String)> {
        let found = self.show.presentations().iter().enumerate().find_map(|(at, song)| {
            song.slides().find(|(_, slide)| slide.id == id).map(|(_, slide)| (at, slide.clone()))
        });
        let look = match &found {
            Some((at, slide)) => {
                // (One whose only moves come with it has a picture of after them too.)
                let clicks = slide.clicks().len().max(usize::from(slide.moves()));
                at_click(self.slide_look(*at, slide, version), step, clicks)
            }
            None => {
                let item = self.show.media().iter().find(|item| item.id == id)?;
                media_look(item, self.bin_pictures.small(id).is_some())
            }
        };
        Some((found, look))
    }

    /// Draws the pictures of slides that pages ask for, a few each time round, so the window never waits long;
    /// says when to look again. Which, and what of each, is `server::pictures`' to say: an address whose look
    /// isn't the slide's now is only told the one it has, so it can't make the window's thread draw.
    fn tick_page_pictures(&mut self) -> Option<Instant> {
        let Some(shared) = self.remote.shared().cloned() else {
            if let Some(running) = self.running.as_mut() {
                running.thumbs.leave(Who::Page);
            }
            return None;
        };
        let pictures = &shared.pictures;
        for _ in 0..super::DRAW_AT_ONCE {
            let Some(key) = pictures.unchecked(Instant::now()) else { break };
            let look = self.page_picture(key).map(|(_, look)| look);
            pictures.look_is(key, look, Instant::now());
        }
        for _ in 0..super::DRAW_AT_ONCE {
            let next = pictures.next(Instant::now());
            let at = next.as_ref().map(|(key, _)| pictures.next_try(*key));
            if let Some(running) = self.running.as_mut() {
                match at {
                    None => running.thumbs.leave(Who::Page),
                    Some(at) if !running.thumbs.may_be_drawn(Who::Page, at) => break,
                    Some(_) => {}
                }
            }
            let (Some((key, look)), Some(at)) = (next, at) else { break };
            let found = match self.page_picture(key) {
                Some((found, now)) if now == look => found,
                other => {
                    pictures.look_is(key, other.map(|(_, now)| now), Instant::now());
                    continue;
                }
            };
            let drawn = self.draw_for_page(key, at, found);
            let another = may_try_another(drawn.as_ref());
            match drawn {
                None => pictures.look_is(key, None, Instant::now()),
                Some(Alone::NoRoom) => break,
                Some(Alone::Reading(files)) => pictures.reading(key, files),
                Some(Alone::Tried(Err(why))) => pictures.not_come(key, &why, Instant::now()),
                Some(Alone::Tried(Ok(texture))) => {
                    let Some(running) = self.running.as_ref() else { break };
                    let (device, queue) = (running.gpu.device.clone(), running.gpu.queue.clone());
                    let read = move || {
                        let within = super::server::pictures::PICTURE_WITHIN;
                        let pixels = sp_render::read_pixels_gently(&device, &queue, &texture, within).ok()?;
                        Some(Rgba { width: texture.width(), height: texture.height(), pixels })
                    };
                    shared.read_back(key, look, Box::new(read));
                }
            }
            if !another {
                break;
            }
        }
        let now = Instant::now();
        let thumbs = self.running.as_ref().map(|running| &running.thumbs).filter(|thumbs| thumbs.behind());
        let soonest = thumbs.map_or(now + Duration::from_millis(5), |thumbs| thumbs.look_again(now));
        pictures.next_at(now).map(|at| at.max(soonest))
    }

    /// Draws a page's picture as the window's thumbnails are drawn, with the window's own painter, into a
    /// texture of its own: whole, or as it is after so many clicks. `None` for an item of the media bin whose picture hasn't been read yet.
    fn draw_for_page(&mut self, (id, version, step): Key, at: Try, found: Option<(usize, Slide)>) -> Option<Alone> {
        let (theme, shown, media) = match &found {
            Some((at, slide)) => {
                let theme = self.theme_of(*at).clone();
                let shown = version.and_then(|v| theme.slide_in_version(slide, v)).unwrap_or_else(|| slide.clone());
                let shown = match step {
                    Some(step) => shown.built(&theme, sp_model::BuildClock::settled(step.into())).0,
                    None => shown,
                };
                let media = crate::home::media_of(slide).and_then(|media| {
                    let item = self.show.media().iter().find(|item| item.id == media)?;
                    Some((media, item.fit))
                });
                (theme, Some(shown), media)
            }
            None => {
                self.bin_pictures.small(id)?;
                (self.theme.clone(), None, Some((id, sp_model::ImageFit::Fill)))
            }
        };
        let Some(running) = self.running.as_mut() else {
            return Some(Alone::Tried(Err(sp_render::PaintError::NotNow("the window isn't there yet".to_owned()))));
        };
        let picture = media.and_then(|(media, fit)| Some((self.bin_pictures.small(media)?, fit)));
        // As the window's thumbnails: a box showing a timer shows the time it starts from.
        let shown = shown.as_ref().map(|shown| crate::links::at_rest(shown, &running.home_state.timers));
        let layers = sp_render::Layers {
            media_fit: picture.map_or(sp_model::ImageFit::Fill, |(_, fit)| fit),
            media: picture.map(|(picture, _)| picture),
            slide: shown.as_deref(),
            overlay: None,
            time: 0.0,
            backdrop: None,
            backdrop_picture: None,
            mask: [0.0; 4],
            ndi_media: None,
            announcement: None,
            waiting: None,
            placement: sp_render::Placement::default(),
        };
        Some(running.thumbs.draw_alone(&running.gpu, (Who::Page, id, at), &layers, &theme))
    }

    /// The state as pages are sent it, part by part, each written as JSON once.
    /// With those named in `slow` too ([`slow_parts`]), of the parts that change seldom, which are
    /// published at most every [`SLOW_EVERY`]; but the library and the media bin are left out
    /// while nothing they are made of has changed since they were last published.
    fn remote_parts(&mut self, slow: &[&'static str]) -> Vec<(&'static str, String)> {
        let live_item = self.item_live_number();
        // Before the window is there, the one with which a click alone shows nothing.
        let click = self.running.as_ref().map_or(crate::key_table::SlideClick::Double, |r| r.home_state.slide_click());
        let mut parts = vec![
            ("app", app_part_with(crate::i18n::current(), click)),
            ("live", self.remote_live(live_item)),
            ("playlist", self.remote_playlist(live_item)),
            ("passages", self.running.as_ref().map_or(Value::Null, |r| passages_part(&r.home_state.bible))),
            ("media", self.remote_media()),
            ("audio", self.remote_audio()),
            ("timers", self.remote_timers()),
            ("values", self.remote_values()),
            ("messages", self.ctl_messages().data),
            ("props", self.ctl_props().data),
            ("macros", self.ctl_macros().data),
            ("screens", self.remote_screens()),
            ("outputs", self.remote_outputs()),
            ("integrations", self.remote_integrations()),
            ("notices", self.remote_notices()),
            ("undo", undo_part(&self.history, self.pending_removed(), self.song_editing())),
            // The sound desk and the video switcher (`gear`): small, and whole each time.
            ("mixer", self.gear.mixer_part()),
            ("atem", self.gear.atem_part()),
            ("inputs", self.media_inputs()),
        ];
        // The flat set for overlays and button labels, from the parts just made.
        let now = self.now_part(&parts);
        parts.push(("now", now));
        for name in slow {
            let part = match *name {
                "library" => self.remote_library(),
                "bin" => self.remote_bin(),
                "versions" => Some(self.remote_versions()),
                _ => Some(self.remote_playlists()),
            };
            parts.extend(part.map(|part| (*name, part)));
        }
        // The computer's folders stay on it: any path in the state is cut to its file name.
        parts
            .into_iter()
            .map(|(name, mut value)| {
                super::json_without_paths(&mut value);
                (name, value.to_string())
            })
            .collect()
    }

    /// The `now` part: what is on screen and around it, flat, every key always there (`null` when
    /// it has nothing), values plain words and numbers, for overlays and button labels that
    /// read one field each. Made from the other parts as they are published (`parts`), plus the
    /// few things no part says (the slide's group, label and text boxes; what Next shows), so it
    /// never says other than they do. Like them it never ticks: a time running is when it
    /// started (`…_started_at`, milliseconds since 1970), and what it had counted before.
    ///
    /// Keys: `song`, `song_id`, `song_credits` (who wrote it and who holds it, as one line), `item` (its number in the playlist in front), `item_uid`,
    /// `slide`, `slides`, `group`, `label`, `words` (as the screens show them), `lines` (each text
    /// box's words, its lines kept), `words_hidden`; `next_kind` (`slide`, `step`, `item`,
    /// `playlist_end`, `continuous_off`), `next_song`, `next_slide`, `next_group`, `next_words`;
    /// `media`, `media_started_at`, `media_duration_ms`; `audio`, `audio_started_at`; `message`,
    /// `message_text` (its words, tokens as written), `props`, `stage_message`; `audience_on`,
    /// `stage_on`; `timers` (by id: `number` in the list, `name`, `started_at`, `counted_ms`, `total_ms`, and `kind`,
    /// `days`, `overrun`, `by_itself`, `on_screen`, `held_seconds`, `local_offset_seconds` as the `timers` part has
    /// them), `values` (by name: the words the screens show), `value_numbers` (by name: a number's own value)
    /// and `value_data` (by name: what it holds as JSON, a record's fields or a list's item).
    fn now_part(&self, parts: &[(&'static str, Value)]) -> Value {
        let part = |name: &str| parts.iter().find(|(have, _)| *have == name).map_or(&Value::Null, |(_, value)| value);
        let (live, media, audio, timers, values, playlist) =
            (part("live"), part("media"), part("audio"), part("timers"), part("values"), part("playlist"));
        let on = &live["live"];
        let item = on["item"].as_u64();
        let item_uid = item.and_then(|item| {
            let items = playlist["items"].as_array()?;
            let at = usize::try_from(item).ok()?.checked_sub(1)?;
            (playlist["live_item"].as_u64() == Some(item)).then(|| items.get(at).map(|entry| entry["uid"].clone()))?
        });
        // The slide's own group, label and text boxes.
        let slide = self.show.live().zip(self.show.live_slide()).and_then(|(at, (song, _))| song.slide(at.slide));
        let group = slide.map(|(group, _)| group.name.trim()).filter(|name| !name.is_empty());
        let label = slide.and_then(|(_, slide)| slide.label.as_deref());
        // Its words with their live values filled in, as the screens have them.
        let live_values = self.running.as_ref().map(|running| running.home_state.live_values.shared());
        let words_of = |slide: &Slide| -> Vec<String> {
            let filled = live_values.as_ref().and_then(|values| crate::links::shown_words(slide, values));
            filled.unwrap_or_else(|| slide.texts().into_iter().map(|(_, text)| text).collect())
        };
        let in_one =
            |lines: &[String]| lines.iter().map(|text| text.replace('\n', " / ")).collect::<Vec<_>>().join(" / ");
        let one_line = |slide: &Slide| in_one(&words_of(slide));
        // Of a slide clicks bring step by step, what has come so far: a stream's words are never ahead
        // of the screens.
        let clock = self.show.build_clock();
        let lines = self.show.live_slide().map(|(_, slide)| words_of(&slide.words_in(clock)));
        let words = lines.as_deref().map(in_one);
        // What Next would put on screen, as the line under the preview says it.
        let (next_kind, next_song, next_slide, next_group, next_words) = match self.next_up() {
            crate::running::NextUp::Slide { name, number } => {
                let at = self.show.next_on_screen().filter(|at| at.slide + 1 == number);
                let song = at.and_then(|at| self.show.presentations().get(at.presentation));
                let words = at
                    .zip(song)
                    .and_then(|(at, song)| song.slide(at.slide))
                    .map(|(_, slide)| one_line(&slide.first_words()));
                (json!("slide"), json!(song.map(|song| &song.title)), json!(number), json!(name), json!(words))
            }
            crate::running::NextUp::Item { title, slides } => {
                (json!("item"), json!(title), json!(slides.then_some(1)), Value::Null, Value::Null)
            }
            crate::running::NextUp::Step { .. } => {
                let on = self.show.live().and_then(|at| Some((self.show.presentations().get(at.presentation)?, at)));
                let (song, slide) = on.map(|(song, at)| (&song.title, at.slide + 1)).unzip();
                // As the stage says them.
                let now = self.show.live_slide().map(|(_, slide)| slide);
                let words = crate::stage::at_step(now, self.show.upcoming_slide(), clock).1;
                let words = words.map(|slide| one_line(&slide));
                (json!("step"), json!(song), json!(slide), Value::Null, json!(words))
            }
            crate::running::NextUp::PlaylistEnd => {
                (json!("playlist_end"), Value::Null, Value::Null, Value::Null, Value::Null)
            }
            crate::running::NextUp::ContinuousOff => {
                (json!("continuous_off"), Value::Null, Value::Null, Value::Null, Value::Null)
            }
            crate::running::NextUp::Nothing => (Value::Null, Value::Null, Value::Null, Value::Null, Value::Null),
        };
        let video = &media["video"];
        let timers: Map<String, Value> = timers
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(at, timer)| {
                let kind = &timer["kind"];
                let total_ms = match kind["type"].as_str() {
                    Some("countdown") => kind["seconds"].as_u64().map(|seconds| seconds * 1000),
                    Some("elapsed") => kind["end"].as_u64().map(|end| end * 1000),
                    _ => None,
                };
                let entry = json!({
                    "number": at + 1,
                    "name": timer["name"],
                    "started_at": timer["started_at"],
                    "counted_ms": timer["counted_ms"],
                    "total_ms": total_ms,
                    "kind": kind,
                    "days": timer["days"],
                    "overrun": timer["overrun"],
                    "by_itself": timer["by_itself"],
                    "on_screen": timer["on_screen"],
                    "held_seconds": timer["held_seconds"],
                    "local_offset_seconds": timer["local_offset_seconds"],
                });
                Some((timer["id"].as_str()?.to_owned(), entry))
            })
            .collect();
        // A value that is a number, as the number itself, beside the words the screens show for it.
        let value_numbers: Map<String, Value> = values
            .as_array()
            .into_iter()
            .flatten()
            .filter(|value| value["value"].is_number() && !value["shown"].is_null())
            .filter_map(|value| Some((value["name"].as_str()?.to_owned(), value["value"].clone())))
            .collect();
        // What each value holds, as JSON: a record's fields, a list's current item.
        let value_data: Map<String, Value> = values
            .as_array()
            .into_iter()
            .flatten()
            .filter(|value| !value["value"].is_null())
            .filter_map(|value| Some((value["name"].as_str()?.to_owned(), value["value"].clone())))
            .collect();
        let values: Map<String, Value> = values
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|value| Some((value["name"].as_str()?.to_owned(), value["shown"].clone())))
            .collect();
        let song_credits = self.show.live_slide().and_then(|(song, _)| super::overlays::song_credits(&song.copyright));
        let message_text = self
            .running
            .as_ref()
            .and_then(|running| running.home_state.message_live.as_ref())
            .map(|(message, _)| message.text.as_str());
        let stage = &live["stage_message"];
        json!({
            "song": on["song"],
            "song_id": on["id"],
            "song_credits": song_credits,
            "item": item,
            "item_uid": item_uid,
            "slide": on["slide"],
            "slides": on["slides"],
            "group": group,
            "label": label,
            "words": words,
            "lines": lines,
            "words_hidden": self.show.words_hidden(),
            "next_kind": next_kind,
            "next_song": next_song,
            "next_slide": next_slide,
            "next_group": next_group,
            "next_words": next_words,
            "media": live["media"],
            "media_started_at": video["started_at"],
            "media_duration_ms": video["duration_ms"],
            "audio": audio["track"],
            "audio_started_at": audio["started_at"],
            "message": live["message"],
            "message_text": message_text,
            "props": live["props"],
            "stage_message": if stage["on"] == true { stage["text"].clone() } else { Value::Null },
            "audience_on": live["audience_on"],
            "stage_on": live["stage_on"],
            "timers": timers,
            "values": values,
            "value_numbers": value_numbers,
            "value_data": value_data,
        })
    }

    fn remote_values(&self) -> Value {
        let now = crate::live_values::now_ms();
        let language = crate::i18n::current();
        let entries = self.running.as_ref().map_or(&[][..], |r| r.home_state.live_values.entries.as_slice());
        Value::Array(entries.iter().map(|entry| entry.status(now, language, false)).collect())
    }

    /// What is on screen, and the switches beside it: `sp status` less what ticks, and more.
    fn remote_live(&mut self, live_item: Option<usize>) -> Value {
        let mut live = self.status_reply(false).data;
        if let Some(said) = live.as_object_mut() {
            said.remove("timers");
            said.remove("audio");
            // The page has them as a part of their own (`remote_values`).
            said.remove("values");
        }
        let clock = self.remote.clock;
        let on_screen = self.show.live();
        let version_on = self.running.as_ref().and_then(|r| r.home_state.version_switch.version());
        let slide = on_screen.and_then(|at| {
            let slide = self.show.presentations().get(at.presentation)?.slide(at.slide)?.1.clone();
            Some((at.presentation, slide))
        });
        let (slide_id, thumb) = match slide {
            Some((at, slide)) => (Some(slide.id), Some(self.live_thumb_address(at, &slide, version_on))),
            None => (None, None),
        };
        // No countdown for a slide that won't go on by itself now (`App::advance_due`): one whose
        // Go to Next was cancelled under a main computer's picture showed one that never came.
        let advance_at = self.advance_due().map(|due| clock.ms(due));
        let next = self.page_next(live_item).json();
        let last_item = self.item_last_up().map(|at| at + 1);
        let next_item = self.item_next_starts_from().map(|at| at + 1);
        let state = self.running.as_ref().map(|r| &r.home_state);
        let extra = json!({
            "build": self.show.build_step(),
            "builds": self.click_now().1,
            "slide_id": slide_id,
            "thumb": thumb,
            "live_item": live_item,
            "last_item": last_item,
            "next_item": next_item,
            "next": next,
            "advance_at": advance_at,
            "layers": {
                "slides": on_screen.is_some(),
                "media": self.show.live_media().is_some(),
                "props": state.is_some_and(|s| !s.props_live.is_empty()),
                "messages": state.is_some_and(|s| s.message_live.is_some()),
                // A track waiting for the sound output to start isn't heard yet (as `remote_audio`).
                "audio": state.is_some_and(|s| s.audio_playing.track.is_some() && !s.audio_playing.paused)
                    && !self.player.waiting_for_output(),
                "announcements": self.announcing.is_some(),
            },
            "test_pattern": state.and_then(|s| s.test_pattern).map(|pattern| format!("{pattern:?}")),
            // The wall test picture, on every screen (`screen` null) or one; null while it is off.
            "wall_test": state.and_then(|s| s.wall_test).map(|test| match test {
                crate::wall_test::WallTest::All => json!({"screen": null}),
                crate::wall_test::WallTest::One(screen) => json!({"screen": screen}),
            }),
            "stage_message": state.map(|s| json!({"text": s.stage_message, "on": s.stage_message_live})),
            "captions": on_screen.is_some_and(|at| at.presentation == self.voxlive_slot),
            "version_id": version_on,
        });
        if let (Some(live), Value::Object(extra)) = (live.as_object_mut(), extra) {
            live.extend(extra);
            // Built-in names with the words the window shows for them: the main theme, and the
            // playlist in front while it is the untouched first playlist (which has no items, so
            // nothing on screen came from it: `live.live.playlist` never names it).
            put_main_theme(self.themes.get(self.songs_theme), live);
            if let Some(services) = self.running.as_ref().map(|r| &r.home_state.services)
                && let Some(Value::Object(playlist)) = live.get_mut("playlist")
            {
                put_playlist_name(services, services.front_at(), playlist);
            }
        }
        live
    }

    /// The number (from 1) of the item of the playlist in front the slide on screen is from, as
    /// the window marks it: of a song the playlist has twice, the copy it is on screen from.
    fn item_live_number(&self) -> Option<usize> {
        self.showing().and_then(|showing| showing.item).map(|at| at + 1)
    }

    /// The playlist in front, with its items as `sp playlist` lists them, and its rev (for
    /// `--aim ITEM --rev REV`).
    fn remote_playlist(&self, live_item: Option<usize>) -> Value {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Value::Null };
        let front = state.services.front();
        let at = state.services.front_at();
        // Each item's text in the window's language, as everything the app says to a page is.
        let (_, items) = self.playlist_listing(at, true);
        let mut part = Map::new();
        put_playlist_name(&state.services, at, &mut part);
        part.insert("number".to_owned(), json!(at + 1));
        part.insert("rev".to_owned(), json!(front.rev()));
        part.insert("live_item".to_owned(), json!(live_item));
        part.insert("items".to_owned(), json!(items));
        Value::Object(part)
    }

    fn remote_playlists(&self) -> Value {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Value::Null };
        playlists_part(&state.services)
    }

    /// The library in short: how many songs, and a rev that changes with them. The songs come on
    /// demand (`songs`, as `sp` has them). `None` when it is as it was when last made.
    fn remote_library(&mut self) -> Option<Value> {
        let state = self.running.as_ref().map(|r| &r.home_state)?;
        let from = LibraryFrom {
            songs: self.show.version(),
            hidden: state.hidden_slots(),
            removed: Cow::Borrowed(&state.removed_songs),
            keys: Cow::Borrowed(&state.song_keys),
            libraries: Cow::Borrowed(&state.libraries),
        };
        if self.remote.library_from.as_ref() == Some(&from) {
            return None;
        }
        let from = from.kept();
        let removed: HashSet<usize> = state.removed_songs.iter().copied().collect();
        let listed = |at: &usize| !self.app_made(*at) && !removed.contains(at);
        let part = json!({
            "songs": (0..self.show.presentations().len()).filter(listed).count(),
            "rev": format!("{}-{}", self.show.version(), state.removed_songs.len()),
            "libraries": self.ctl_libraries().data,
        });
        self.remote.library_from = Some(from);
        Some(part)
    }

    /// The media bin was put in another order, or an item left it: the `bin` part goes out with
    /// the next publish, not when the seldom-changing parts are next due, so a page's numbers
    /// and order are not a second behind what a tap would act on.
    pub(crate) fn remote_bin_changed(&mut self) {
        self.remote.published_slow = None;
        self.remote.published = None;
    }

    /// The media bin and the media playlists ([`bin_part`]); `None` when they are as they were when
    /// last made.
    fn remote_bin(&mut self) -> Option<Value> {
        let state = self.running.as_ref().map(|r| &r.home_state)?;
        let media = self.show.media();
        let from = BinFrom {
            items: self.show.media_version(),
            pictures: self.bin_pictures.small_changes(),
            files: state.files.changes(),
            language: crate::i18n::current(),
            playlists: Cow::Borrowed(&state.media_playlists),
        };
        if self.remote.bin_from.as_ref() == Some(&from) {
            return None;
        }
        let from = from.kept();
        let part = bin_part(
            media,
            |item| self.bin_pictures.small(item.id).is_some(),
            |item| state.media_refusal(item).filter(|_| item.ndi.is_none()),
            crate::media::uploads_folder().as_deref(),
            &state.media_playlists,
        );
        self.remote.bin_from = Some(from);
        Some(part)
    }

    /// What plays on the media layer: the video (when it would have been at its start, or where it
    /// is paused), the media playlist playing and its step, the announcements.
    fn remote_media(&mut self) -> Value {
        let now = super::server::now_ms();
        let advance_at = self.media_countdown(Instant::now()).map(|countdown| self.remote.clock.ms(countdown.0));
        let state = self.running.as_ref().map(|r| &r.home_state);
        let showing =
            self.show.live_media().and_then(|at| self.show.media().get(at)).map(|item| (item.id, item.name.clone()));
        let coming = self.media_coming().map(|item| json!({"id": item.id, "name": item.name}));
        let level = state.map_or(100, |s| s.video_level);
        let video = state.and_then(|s| s.video_live.clone());
        let set_to_go_on =
            |video: &crate::home::VideoLive| !video.in_playlist && video.end_action == sp_model::VideoEnd::Next;
        let goes_on = video.as_ref().is_some_and(set_to_go_on) && !self.end_only_takes_off();
        let video = video.map(|video| {
            let position = Duration::try_from_secs_f64(video.position.max(0.0)).unwrap_or_default();
            let started_at = video.playing.then(|| self.remote.looks.anchor(VIDEO, now, position));
            let mut data = video.points_json(level);
            data["name"] = json!(video.name);
            data["goes_on"] = json!(goes_on);
            data["playing"] = json!(video.playing);
            data["loop"] = json!(video.looping);
            data["mute"] = json!(video.muted);
            data["duration_ms"] = json!(video.duration.map(|d| (d * 1000.0) as u64));
            data["started_at"] = json!(started_at);
            data["position_ms"] = json!((!video.playing).then_some(position.as_millis() as u64));
            data
        });
        let cycle = self.media_cycle.as_ref().map(|cycle| (cycle.playlist, cycle.at, cycle.since));
        let state = self.running.as_ref().map(|r| &r.home_state);
        let media_playlist = cycle.map(|(id, at, since)| {
            let name = state.and_then(|s| s.media_playlists.iter().find(|p| p.id == id)).map(|p| p.name.clone());
            json!({"id": id, "name": name, "step": at + 1, "since": self.remote.clock.ms(since), "advance_at": advance_at})
        });
        let announcements = self.announcing.as_ref().map(|on| {
            json!({
                "words": self.announcing_words(),
                "step": on.at + 1,
                "item": on.item,
                "since": self.remote.clock.ms(on.since),
                "on_slide_screens": on.on_slide_screens,
            })
        });
        // Its time counts from its first picture, and only while it has one.
        let input = self.live_input_signal().map(|(id, signal)| {
            let since = self
                .ndi_media_since
                .as_ref()
                .filter(|counting| counting.item == id && signal == crate::video_inputs::PageSignal::Showing)
                .map(|counting| counting.since);
            json!({
                "id": id,
                "state": signal.word(),
                "since": since.map(|since| self.remote.clock.ms(since)),
                "volume": level,
            })
        });
        json!({
            "showing": showing.map(|(id, name)| json!({"id": id, "name": name})),
            "coming": coming,
            "video": video,
            "input": input,
            "ndi_muted": self.live_ndi_item().and_then(|item| item.ndi.as_ref()).map(|ndi| ndi.muted),
            "media_playlist": media_playlist,
            "announcements": announcements,
        })
    }

    /// The audio player: the track, playing or paused, where (when it would have been at its
    /// start, or where it is paused), the volume and the playlist's switches.
    fn remote_audio(&mut self) -> Value {
        let now = super::server::now_ms();
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Value::Null };
        let playing = state.audio_playing;
        let track = playing.track.and_then(|id| state.audio.track(id)).map(|t| t.name.clone());
        let (shuffle, through, crossfade) = (state.audio.shuffle, state.audio.through, state.audio.crossfade);
        let looping = state.audio.looping;
        let volume = (state.audio_volume * 100.0).round() as u32;
        // A track waiting for the sound output to start (a Mac's display asleep) isn't going yet:
        // its clock doesn't run on the page.
        let going = playing.track.is_some() && !playing.paused && !self.player.waiting_for_output();
        let started_at = going.then(|| self.remote.looks.anchor(AUDIO, now, playing.position));
        json!({
            "track": track,
            "track_id": playing.track,
            "playing": going,
            "paused": playing.paused,
            "length_ms": playing.length.map(|l| l.as_millis() as u64),
            "started_at": started_at,
            "position_ms": (!going).then_some(playing.position.as_millis() as u64),
            "volume": volume,
            "mute": volume == 0,
            "shuffle": shuffle,
            "through": through,
            "loop": looping,
            "crossfade": crossfade,
        })
    }

    /// Each timer's state, with the app's local clock offset for a running time-of-day countdown.
    fn remote_timers(&self) -> Value {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return json!([]) };
        let clock = self.remote.clock;
        let now = Instant::now();
        let local = crate::when::now();
        let day = crate::when::seconds_into_day(local.time());
        // Allow for differences smaller than the remote clock's resync threshold.
        let adjustment = (local.timestamp().as_millisecond() - clock.ms(now) as i64 + 500).div_euclid(1000);
        let local_offset = i64::from(local.offset().seconds()) + adjustment;
        let form = state.clock.known();
        let on_screen = crate::studio::timers_on_screen(&self.show, state);
        let timers: Vec<Value> = state
            .timers
            .iter()
            .map(|timer| {
                let countdown_to = matches!(timer.kind, crate::timers::Kind::CountdownTo { .. });
                let running = timer.running();
                json!({
                    "id": timer.id,
                    "name": timer.name,
                    "kind": timer.kind,
                    "words": crate::make_cli::counts_words(&timer.kind, timer.days, form),
                    "description": countdown_to.then(|| timer.describe(form)),
                    "days": timer.days,
                    "overrun": timer.allow_overrun,
                    "clear_after_zero": timer.clears(),
                    "running": running,
                    "by_itself": timer.by_clock(),
                    "on_screen": on_screen.contains(&timer.id),
                    "counted_ms": timer.run.banked.as_millis() as u64,
                    "started_at": timer.run.started.map(|at| clock.ms(at)),
                    "held_seconds": (countdown_to && !running).then(|| timer.value(now, day)),
                    "local_offset_seconds": (countdown_to && running).then_some(local_offset),
                })
            })
            .collect();
        json!(timers)
    }

    /// Each screen as `sp screens` has it, with a tone for its words: `good` while it shows what
    /// it should, `trouble` when it doesn't.
    fn remote_screens(&self) -> Value {
        let mut screens = self.ctl_screens().data;
        if let Some(list) = screens.as_array_mut() {
            for screen in list.iter_mut() {
                let shown = screen.get("shown").and_then(Value::as_bool).unwrap_or(false);
                let trouble = screen.get("key_trouble").is_some_and(|t| !t.is_null());
                screen["tone"] = json!(if shown && !trouble { "good" } else { "trouble" });
            }
        }
        let state = self.running.as_ref().map(|r| &r.home_state);
        json!({
            "screens": screens,
            "audience_on": self.show.output_enabled(),
            "stage_on": state.is_some_and(|s| s.stage_on),
            "identify": state.is_some_and(|s| s.identify),
        })
    }

    /// Each screen's output, by id, for a program watching the outputs: its `name`, `kind`
    /// (`audience`, `stage`), `output` (`type`: `automatic`, `display`, `window`, `ndi`,
    /// `decklink` or `none`, and `target`: the display's, NDI's or DeckLink output's name, else
    /// `null`), `on` (its own switch) and `health` (`state`: `good`, `starting`, `off` or
    /// `trouble`, and `reason`, a code: `screens::health`). How many watch an NDI output is never
    /// in it.
    fn remote_outputs(&self) -> Value {
        use crate::screens::Output;
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return json!([]) };
        let list: Vec<Value> = state
            .screens
            .iter()
            .map(|screen| {
                let (kind, target) = match &screen.output {
                    Output::Automatic => ("automatic", None),
                    Output::Display(name) => ("display", Some(name.as_str())),
                    Output::Window => ("window", None),
                    Output::Ndi(name) => ("ndi", Some(name.trim())),
                    Output::DeckLink(out) => ("decklink", Some(out.device.as_str())),
                    Output::Off => ("none", None),
                };
                let health =
                    self.screen_health.iter().find(|(id, _)| *id == screen.id).map(|(_, health)| health.json());
                json!({
                    "id": screen.id,
                    "name": screen.name,
                    "kind": if screen.kind == crate::screens::Kind::Audience { "audience" } else { "stage" },
                    "output": {"type": kind, "target": target},
                    "on": screen.on,
                    // Not yet worked out (the screens haven't started): starting.
                    "health": health.unwrap_or_else(|| json!({"state": "starting", "reason": null})),
                })
            })
            .collect();
        Value::Array(list)
    }

    /// The services SoftPresenter connects to, each `connected` and `syncing`: VoxLive (syncing
    /// while its captions are on screen), TimelyChurch (while a check is under way; `checked_at`
    /// is when it last answered one, milliseconds since 1970) and Canva (while designs are being
    /// exported or brought in).
    fn remote_integrations(&self) -> Value {
        let captions = self.show.live().is_some_and(|at| at.presentation == self.voxlive_slot);
        let canva_syncing = matches!(
            self.canva.phase,
            crate::canva::Phase::Starting
                | crate::canva::Phase::Exporting { .. }
                | crate::canva::Phase::Downloading { .. }
        );
        json!({
            "voxlive": {
                "connected": self.voxlive.status == crate::voxlive::Status::Connected,
                "syncing": captions,
            },
            "timelychurch": {
                "connected": self.timelychurch.connected(),
                "syncing": self.timelychurch.checking(),
                "checked_at": self.timelychurch.settings.last_checked.map(|seconds| seconds.saturating_mul(1000)),
            },
            "canva": {
                "connected": self.canva.status == crate::canva::Status::Connected,
                "syncing": canva_syncing,
            },
        })
    }

    /// The app's notices as its status button lists them (`notices.rs`): each with its id, kind
    /// (`info`, `trouble`, `ask`), text, time (seconds since 1970), whether it has been seen, and
    /// a question's answers (`["notices", "answer", ID, ACTION]` gives one).
    fn remote_notices(&self) -> Value {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return json!([]) };
        Value::Array(state.notices.entries().map(crate::notices::Notice::remote_entry).collect())
    }

    /// The theme versions, and the one on.
    fn remote_versions(&self) -> Value {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Value::Null };
        let on =
            state.version_switch.on.map(|on| json!({"id": on.version, "keep": on.keep, "waiting": on.from.is_none()}));
        let versions: Vec<Value> = state.versions.iter().map(|v| json!({"id": v.id, "name": v.name})).collect();
        json!({"versions": versions, "on": on})
    }

    /// The item of the playlist in front the slide on screen (or last on screen) is from: its
    /// place and its `uid`.
    fn item_up(&self) -> Option<(usize, sp_model::Uuid)> {
        let (stops, _) = self.playlist_stops();
        let crate::running::Here::Item(at) = self.cursor_item(&stops) else { return None };
        let uids = self.running.as_ref()?.home_state.services.front().uids();
        Some((at, *uids.get(at)?))
    }

    /// The item of the playlist in front the show is on, for a page to go on from: the one of the
    /// slide on screen, or last there; with no slide on, an opened picture, video or media playlist
    /// that is up, or that the words were cleared over, as Next at the computer goes on from that
    /// (`App::decide_step`).
    fn item_last_up(&self) -> Option<usize> {
        let last = self.item_up().map(|(at, _)| at);
        let opened = || {
            let (stops, _) = self.playlist_stops();
            let words = self.cursor_item(&stops) != crate::running::Here::Nothing;
            let from = |item: &usize| self.item_is_up(*item, &stops) || (words && self.words_cleared_over(*item));
            self.item_next_acts_on(&stops).filter(from)
        };
        let opened = if self.show.live().is_none() { opened() } else { None };
        opened.or(last)
    }

    /// The item of the playlist in front Next at the computer acts on, for a page that opens with
    /// nothing on screen: never a header or a placeholder, which can't start.
    fn item_next_starts_from(&self) -> Option<usize> {
        let (stops, _) = self.playlist_stops();
        self.item_next_acts_on(&stops).filter(|item| stops.get(*item).is_some_and(|stop| stop.startable()))
    }

    /// The item a page's Next or Previous is for: the one it was aimed at, or, when the page
    /// hadn't yet heard that the show has moved on from that one (`remote/items_up.rs`), the one
    /// on screen now, so a press never throws the show back. `None` with a slide from outside the
    /// playlist on screen by now (a reading, a library's song): a page that knows of it sends a
    /// bare Next, and at that slide's end the aim would start the item it had left. So it is with a
    /// picture, video or media playlist that has just come off: it isn't put on again. With nothing
    /// else on screen the press goes on from it, as the page still said it would: true beside the
    /// item then (`App::decide_step`'s `left`). Nothing is changed: what is up now is noted as the
    /// press is carried out ([`Self::note_page_step`]).
    pub(crate) fn aim_as_seen(&self, item: usize) -> (Option<usize>, bool) {
        let Some(seen) = self.remote.page_seen else { return (Some(item), false) };
        let now = self.item_up().map(|(at, _)| at);
        let media = crate::media_up(&self.show, self.media_cycle.as_ref());
        let left = self
            .media_item_id(item)
            .is_some_and(|aimed| media != Some(aimed) && self.remote.media_up.since(seen, aimed));
        if left && !self.item_is_up(item, &self.playlist_stops().0) {
            if self.show.live().is_some() {
                return (now, false);
            }
            // Another put on in its place is where the show is now.
            let up = self.item_last_up().filter(|at| self.item_is_up(*at, &self.playlist_stops().0));
            return (up.or(Some(item)), up.is_none());
        }
        let aimed = self.running.as_ref().and_then(|r| r.home_state.services.front().uids().get(item).copied());
        if now == Some(item)
            || (now.is_none() && self.show.live().is_none())
            || !aimed.is_some_and(|aimed| self.remote.items_up.since(seen, aimed))
        {
            return (Some(item), false);
        }
        (now, false)
    }

    /// As a page's Next or Previous is carried out: notes the item on screen before it, and says
    /// in the log when the press goes on from that one, not the one it was aimed at, or when the
    /// one it was aimed at has just come off (`left`; both from [`Self::aim_as_seen`]).
    pub(crate) fn note_page_step(&mut self, on_from_now: bool, left: bool) {
        if self.remote.page_seen.is_none() {
            return;
        }
        // It may have gone up since the state was last published: no page has seen it then.
        let up = self.item_up().map(|(_, uid)| uid);
        self.remote.items_up.note(self.show_state.version() + 1, up);
        let media = crate::media_up(&self.show, self.media_cycle.as_ref());
        self.remote.media_up.note(self.show_state.version() + 1, media);
        if on_from_now {
            crate::applog::event(
                "remote",
                "a page pressed Next or Previous before it had what is on screen now: on from that",
            );
        }
        if left {
            crate::applog::event(
                "remote",
                "a page pressed Next or Previous before it had that a picture or video is off: not put on again",
            );
        }
    }

    /// Publishes the state for pages, if any are connected and something happened since it was
    /// last published (`force`: now, for a page just connected); says when to look again (see
    /// [`Cadence::next`]). Draws a few slides pages asked for, too, after the state: a slide can
    /// take a while to draw, and what happened shouldn't wait for it.
    pub(crate) fn tick_remote_state(&mut self, force: bool) -> Option<Instant> {
        // The timers' moments (`timer.zero`, `timer.overrun`) are said as they come; the loop is
        // woken for the next only while something reads them.
        let timers_at = self.running.as_ref().and_then(|running| {
            let now = Instant::now();
            self.timer_watch.look(&running.home_state.timers, now, crate::timers::seconds_into_day())
        });
        let timers_at = timers_at.filter(|_| self.show_state.subscribers() > 0);
        let state_at = self.publish_state(if force { Pass::Connected } else { Pass::Loop });
        let thumbs_at = self.tick_page_pictures();
        [state_at, thumbs_at, timers_at].into_iter().flatten().min()
    }

    /// Right after a command that may have changed something (from `sp`, a page, an AI
    /// assistant): its change goes to the pages now, not once the windows it asked to be drawn
    /// have been ([`Pass::Command`]).
    pub(crate) fn publish_remote_after_command(&mut self) {
        self.publish_state(Pass::Command);
    }

    /// Right after a page's command, before its reply is sent: its change goes to the pages now,
    /// so the version the reply carries (`data.state.version`) has it. When it changed something
    /// kept (`kept`: a playlist, a song, a theme), every part goes, the seldom-changing ones too
    /// (the playlists, the library), which a command's publish otherwise leaves for their time;
    /// what follows from the change is still the loop's to publish.
    pub(crate) fn publish_remote_before_reply(&mut self, kept: bool) {
        if kept && self.show_state.subscribers() > 0 {
            self.publish_state(Pass::Connected);
            self.remote.stir();
        } else {
            self.publish_state(Pass::Command);
        }
    }

    /// The state as a page's reply gives it (`data.state`): `version`, the version of the parts
    /// as published (the `version` snapshots and changes carry: a page that has been sent that
    /// version or a later one has the change), and `seq`, the last event's.
    pub(crate) fn page_state(engine: &crate::showstate::Engine) -> Value {
        json!({"version": engine.hub().version(), "seq": engine.seq()})
    }

    /// Publishes the show's state (`crate::showstate`) on this `pass`, if anything reads it (a
    /// page connected, an output) and [`Cadence::next`] says so; says when to look again. It runs
    /// whether Remote Control is on or not: an output may read it with Remote Control off.
    fn publish_state(&mut self, pass: Pass) -> Option<Instant> {
        let now = Instant::now();
        let language = crate::i18n::current();
        let shared = self.remote.shared().cloned();
        if let Some(shared) = &shared {
            // What the server says (the sign-in page, refusals) follows the app's language,
            // signed in or not.
            shared.set_language(language);
            // The room's name, which the join page shows to anyone and a room phone's page is told.
            if let Some(running) = self.running.as_ref() {
                shared.set_room_name(&running.home_state.room_name);
            }
        }
        let engine = self.show_state.clone();
        if engine.subscribers() == 0 && pass != Pass::Connected {
            return None;
        }
        let language_changed = self.remote.published_language != Some(language);
        let cadence = Cadence {
            published: self.remote.published,
            published_slow: self.remote.published_slow,
            stirred: self.remote.stirred,
        };
        let slow = match cadence.next_with_clock(now, pass, language_changed, &mut self.remote.clock) {
            Publish::Now { slow } => slow,
            Publish::At(at) => return Some(at),
        };
        self.refresh_playlist_song_titles();
        let seldom = slow_parts(slow, pass, |part| engine.reads(part));
        let parts = self.remote_parts(&seldom);
        if let Some(version) = engine.publish(parts) {
            let up = self.item_up().map(|(_, uid)| uid);
            self.remote.items_up.note(version, up);
            let media = crate::media_up(&self.show, self.media_cycle.as_ref());
            self.remote.media_up.note(version, media);
        }
        if self.running.is_some() {
            engine.went_through(&seldom);
        }
        self.remote.published = Some(now);
        self.remote.published_language = Some(language);
        if pass.settles() {
            self.remote.stirred = false;
        }
        if slow {
            self.remote.published_slow = Some(now);
            // The versions a picture may be asked for in (any other is drawn as usual).
            if let (Some(shared), Some(state)) = (&shared, self.running.as_ref().map(|r| &r.home_state)) {
                shared.set_versions(state.versions.iter().map(|version| version.id));
            }
        }
        // Nothing more until something happens, but for the seldom-changing parts' backstop
        // (sooner when they didn't go with this publish, in case whatever happened changed them).
        let after =
            Cadence { published: Some(now), published_slow: self.remote.published_slow, stirred: self.remote.stirred };
        match after.next(now, Pass::Loop, false) {
            Publish::At(at) => Some(at),
            Publish::Now { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::with_language;
    use crate::service::Item;

    #[test]
    fn a_wall_clock_step_forces_a_full_publish() {
        let wall = super::super::Clock::new();
        let mut clock = super::super::Clock { unix_ms: wall.unix_ms - 3_600_000, ..wall };
        let cadence = Cadence { published: Some(wall.at), published_slow: Some(wall.at), stirred: false };
        assert_eq!(cadence.next_with_clock(wall.at, Pass::Loop, false, &mut clock), Publish::Now { slow: true });
        // A timer already running keeps its elapsed time after the wall clock advances an hour.
        let started = wall.at - Duration::from_secs(10);
        assert!(clock.ms(started).abs_diff(wall.unix_ms - 10_000) < 1_000);
        assert!(matches!(cadence.next_with_clock(wall.at, Pass::Loop, false, &mut clock), Publish::At(_)));
    }

    #[test]
    fn small_wall_clock_jitter_does_not_force_a_publish() {
        let wall = super::super::Clock::new();
        let mut clock = super::super::Clock { unix_ms: wall.unix_ms + 500, ..wall };
        let cadence = Cadence { published: Some(wall.at), published_slow: Some(wall.at), stirred: false };
        assert!(matches!(cadence.next_with_clock(wall.at, Pass::Loop, false, &mut clock), Publish::At(_)));
        assert_eq!(clock.unix_ms, wall.unix_ms + 500);
    }

    #[test]
    fn undo_part_names_whose_change_comes_next() {
        with_language(Language::English, || {
            let song = Arc::new(sp_model::parse_song_text("Amazing Grace", "One\n"));
            let mut history = crate::ShowHistory {
                by: crate::By::Page("Safari on an iPad".to_owned()),
                ..crate::ShowHistory::default()
            };
            history.remember(0, song);
            history.by = crate::By::Computer;
            history.remember_removed(crate::removed::Removed::Timer {
                at: 0,
                timer: crate::timers::Timer::new("Countdown".to_owned()),
            });
            let deletion = json!({"can": true, "what": "the timer Countdown deleted", "by": "at the computer"});
            assert_eq!(
                undo_part(&history, &[], false),
                json!({"undo": deletion, "redo": {"can": false, "what": null, "by": null}, "editing": false})
            );
            assert!(history.step_removed(false).is_some());
            assert_eq!(
                undo_part(&history, &[], true),
                json!({
                    "undo": {"can": true, "what": "a change to Amazing Grace", "by": "from Safari on an iPad"},
                    "redo": deletion,
                    "editing": true
                })
            );
        });
    }

    #[test]
    fn prop_design_history_is_computer_only() {
        let mut history = crate::ShowHistory::default();
        let design = crate::removed::Removed::PropDesign {
            prop: Uuid::new_v4(),
            name: "Logo".to_owned(),
            was: Box::new(Slide::new(Vec::new())),
            now: Box::new(Slide::new(Vec::new())),
        };
        assert_eq!(undo_part(&history, std::slice::from_ref(&design), false)["undo"]["at_computer"], true);
        history.remember_removed(design);
        assert_eq!(undo_part(&history, &[], false)["undo"]["at_computer"], true);
        assert!(history.step_removed(false).is_some());
        assert_eq!(undo_part(&history, &[], false)["redo"]["at_computer"], true);
    }

    #[test]
    fn no_other_picture_is_tried_at_once_after_one_that_failed() {
        use sp_render::PaintError;
        for why in [PaintError::NotNow("late".to_owned()), PaintError::Failed("why".to_owned()), PaintError::TooHeavy] {
            assert!(!may_try_another(Some(&Alone::Tried(Err(why)))));
        }
        assert!(!may_try_another(Some(&Alone::NoRoom)));
        // One gone, or whose files are being read, took no time.
        assert!(may_try_another(None) && may_try_another(Some(&Alone::Reading(Default::default()))));
    }

    #[test]
    fn a_pictures_look_names_a_click_the_slide_has() {
        let look = |step, clicks| at_click("00ff00ff00ff00ff".to_owned(), step, clicks);
        assert_eq!(look(None, 3), "00ff00ff00ff00ff", "the whole slide");
        assert_eq!([0, 2, 3].map(|n| look(Some(n), 3)), ["00", "02", "03"].map(|n| format!("00ff00ff00ff00ff00{n}")));
        // One it doesn't have is its last, so made-up ones can't have it drawn over and over.
        assert_eq!(look(Some(0xffff), 3), "00ff00ff00ff00ff0003");
        assert_eq!(look(Some(1), 0), "00ff00ff00ff00ff", "a slide without clicks");
    }

    #[test]
    fn the_app_part_says_the_language_and_how_it_writes_numbers() {
        assert_eq!(
            app_part(Language::English),
            json!({"language": "en", "format": {"decimal": ".", "group": ",", "group_from": 4, "quote_open": "\u{201c}", "quote_close": "\u{201d}"}})
        );
        assert_eq!(
            app_part(Language::Spanish),
            json!({"language": "es", "format": {"decimal": ",", "group": ".", "group_from": 5, "quote_open": "\u{201c}", "quote_close": "\u{201d}"}})
        );
        assert_eq!(app_part(Language::Russian)["format"]["quote_open"], "\u{ab}");
        assert_eq!(app_part(Language::Ukrainian)["language"], "uk");
    }

    #[test]
    fn the_app_part_says_what_puts_a_slide_on_screen_and_is_sent_again_when_that_changes() {
        use super::super::policy::{Role, part_for, part_open};
        use crate::key_table::{KeyStyle, SlideClick};
        for (click, code) in [(SlideClick::One, "one"), (SlideClick::Double, "double")] {
            let mut part = app_part_with(Language::English, click);
            assert_eq!(part["slide_click"], code);
            part.as_object_mut().unwrap().remove("slide_click");
            assert_eq!(part, app_part(Language::English), "and nothing else of the keys");
        }
        // The setting as the window has it: the key layout's until the person chooses.
        let mut state = crate::home::HomeState::default();
        let part = |state: &crate::home::HomeState| app_part_with(Language::English, state.slide_click());
        assert_eq!(part(&state)["slide_click"], "one");
        state.keys.set_style(KeyStyle::SoftProjector);
        assert_eq!(part(&state)["slide_click"], "double");
        let mut hub = super::super::hub::Hub::new("e".to_owned());
        hub.publish(vec![("app", part(&state).to_string()), ("timers", "[]".to_owned())]);
        let before = hub.version();
        state.choose_slide_click(SlideClick::One);
        assert!(hub.publish(vec![("app", part(&state).to_string()), ("timers", "[]".to_owned())]));
        let changed = hub.since("e", before).unwrap();
        assert_eq!(changed.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["app"]);
        // Every role that is sent the state is sent it, as it is.
        let text: std::sync::Arc<str> = part(&state).to_string().into();
        for role in [Role::Control, Role::Buttons, Role::Room, Role::Read] {
            assert!(part_open(role, "app"), "{role:?}");
            assert_eq!(part_for(role, "app", text.clone()), text, "{role:?}");
        }
    }

    fn first_playlist(services: &Services) -> Value {
        playlists_part(services)[0].clone()
    }

    #[test]
    fn the_phone_lists_the_moved_playlists_and_refuses_the_old_order() {
        let mut services = Services::default();
        services.rename_at(0, "Morning");
        services.add_service();
        services.rename_at(1, "Evening");
        services.add_service();
        services.rename_at(2, "Youth");
        services.show(1);
        let before = playlists_part(&services);
        let old = before[1]["order_rev"].as_str().unwrap();
        assert!(services.move_playlist(2, 0));
        let after = playlists_part(&services);
        assert_eq!(after[0]["name"], "Youth");
        assert_eq!(after[1]["name"], "Morning");
        assert_eq!(after[2]["name"], "Evening");
        assert_eq!(after[2]["front"], true);
        let new = after[2]["order_rev"].as_str().unwrap();
        assert!(crate::control::check_playlist_order(old, new).is_err());
        assert!(crate::control::check_playlist_order(new, new).is_ok());
    }

    #[test]
    fn the_untouched_first_playlist_is_sent_by_the_apps_name_with_the_windows_label() {
        let services = with_language(Language::English, Services::default);
        // English: the name, built in, and no label (it would say the same).
        let sent = with_language(Language::English, || first_playlist(&services));
        assert_eq!((sent["name"].as_str(), sent["built_in"].as_bool()), (Some("Service"), Some(true)));
        assert!(sent.get("label").is_none(), "{sent}");
        // Spanish: the label the window shows; the name stays the app's English one.
        let sent = with_language(Language::Spanish, || first_playlist(&services));
        assert_eq!((sent["name"].as_str(), sent["label"].as_str()), (Some("Service"), Some("Culto")));
        // Made while the app spoke Spanish (named "Culto" where it is kept), sent the same way.
        let made_in_spanish = with_language(Language::Spanish, Services::default);
        assert_eq!(made_in_spanish.front().name, "Culto");
        let sent = with_language(Language::English, || first_playlist(&made_in_spanish));
        assert_eq!((sent["name"].as_str(), sent["built_in"].as_bool()), (Some("Service"), Some(true)));
        assert!(sent.get("label").is_none(), "{sent}");
        // The playlist part and live.playlist carry the same three.
        let mut part = Map::new();
        with_language(Language::Spanish, || put_playlist_name(&services, 0, &mut part));
        assert_eq!(Value::Object(part), json!({"name": "Service", "built_in": true, "label": "Culto"}));

        // Renamed by the church: its own name, nothing built in, in any language (before it is
        // written, and after).
        let mut renamed = services.clone();
        renamed.rename_at(0, "Sunday");
        for services in [renamed.clone(), Services { changed: false, fresh: false, ..renamed }] {
            let sent = with_language(Language::Spanish, || first_playlist(&services));
            assert_eq!(
                sent,
                json!({"number": 1, "name": "Sunday", "items": 0, "rev": services.list[0].rev(),
                    "order_rev": services.order_rev(), "front": true})
            );
        }
        // A song added makes it the church's too, and so does a second playlist.
        let mut added = services.clone();
        added.add(Item::song("a", "Alpha"));
        assert!(with_language(Language::Spanish, || first_playlist(&added)).get("built_in").is_none());
        // Playlists read from their file are never the app's, whatever they are called.
        let read = Services::from_json(&services.to_json()).unwrap();
        let sent = with_language(Language::Spanish, || first_playlist(&read));
        assert_eq!(sent["name"], "Service");
        assert!(sent.get("built_in").is_none() && sent.get("label").is_none(), "{sent}");
    }

    #[test]
    fn the_built_in_main_theme_carries_the_windows_label() {
        let builtin = Theme::builtin();
        let live = |theme: &Theme, language| {
            let mut live = Map::new();
            live.insert("main_theme".to_owned(), json!(theme.name));
            with_language(language, || put_main_theme(Some(theme), &mut live));
            Value::Object(live)
        };
        assert_eq!(live(&builtin, Language::English), json!({"main_theme": "Built-in", "main_theme_built_in": true}));
        assert_eq!(
            live(&builtin, Language::Spanish),
            json!({"main_theme": "Built-in", "main_theme_built_in": true, "main_theme_label": "Incluido"})
        );
        // Renamed, or another theme of the same name: nothing more.
        let renamed = Theme { name: "Domingo".to_owned(), ..builtin.clone() };
        assert_eq!(live(&renamed, Language::Spanish), json!({"main_theme": "Domingo"}));
        let other = Theme { id: Uuid::new_v4(), ..builtin.clone() };
        assert_eq!(live(&other, Language::Spanish), json!({"main_theme": "Built-in"}));
    }

    #[test]
    fn a_language_switch_is_one_change_with_the_app_part_and_every_labelled_part() {
        let services = with_language(Language::English, Services::default);
        let theme = Theme::builtin();
        // The parts that carry a label, made as `remote_parts` makes them, in a language.
        let parts = |language| {
            with_language(language, || {
                let mut live = Map::new();
                live.insert("main_theme".to_owned(), json!(theme.name));
                put_main_theme(Some(&theme), &mut live);
                let mut front = Map::new();
                put_playlist_name(&services, 0, &mut front);
                live.insert("playlist".to_owned(), Value::Object(front.clone()));
                vec![
                    ("app", app_part(language).to_string()),
                    ("live", Value::Object(live).to_string()),
                    ("playlist", Value::Object(front).to_string()),
                    ("playlists", playlists_part(&services).to_string()),
                    ("timers", "[]".to_owned()),
                ]
            })
        };
        let mut hub = super::super::hub::Hub::new("e".to_owned());
        hub.publish(parts(Language::English));
        let english = hub.version();
        // A snapshot carries the app part with the rest.
        let snapshot: Value = serde_json::from_str(&super::super::hub::parts_object(&hub.all())).unwrap();
        assert_eq!(snapshot["app"]["language"], "en");
        assert_eq!(snapshot["playlists"][0]["built_in"], true);
        assert!(!hub.publish(parts(Language::English)), "nothing changed");
        // Switched to Spanish: one version, with the app part and each labelled part, and
        // nothing else.
        assert!(hub.publish(parts(Language::Spanish)));
        assert_eq!(hub.version(), english + 1);
        let changed = hub.since("e", english).unwrap();
        let names: Vec<&str> = changed.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["app", "live", "playlist", "playlists"]);
        let sent: Value = serde_json::from_str(&super::super::hub::parts_object(&changed)).unwrap();
        assert_eq!(sent["app"]["language"], "es");
        assert_eq!(sent["live"]["main_theme_label"], "Incluido");
        assert_eq!(sent["live"]["playlist"]["label"], "Culto");
        assert_eq!(sent["playlists"][0]["label"], "Culto");
        // And the seldom-sent parts (the playlists) go in that same publish: a change of
        // language publishes them whether or not they are due.
        let now = Instant::now();
        let later = now + SLOW_EVERY;
        assert!(slow_now(false, later, now, true));
        assert!(!slow_now(false, later, now, false));
        assert!(slow_now(false, now, now, false) && slow_now(true, later, now, false));
        // After the bin changed, when the slow parts last went out is forgotten
        // (`remote_bin_changed`): they are due at once, whenever that was.
        let forgotten: Option<Instant> = None;
        assert!(slow_now(false, forgotten.map_or(now, |at| at + SLOW_EVERY), now, false));
        // The bin part tells a page it may name items by their ids.
        assert_eq!(bin_part(&[], |_| false, |_| None, None, &[])["by_id"], true);
        // Back in English, the labels go again, together.
        assert!(hub.publish(parts(Language::English)));
        let back: Value =
            serde_json::from_str(&super::super::hub::parts_object(&hub.since("e", english + 1).unwrap())).unwrap();
        assert!(back["live"].get("main_theme_label").is_none() && back["playlists"][0].get("label").is_none());
        assert_eq!(back["app"]["language"], "en");
    }

    /// Every item is gone through once for itself and the media playlists together: 5,000 looked
    /// through for each of 5,000 were some 12 million looks, once a second.
    #[test]
    fn the_bin_is_gone_through_once_however_many_items_it_holds() {
        let items: Vec<MediaItem> =
            (0..5_000).map(|n| MediaItem::new(format!("Picture {n}"), format!("/bin/{n}.png").into())).collect();
        let mut round = crate::media::Playlist::new("Round".to_owned());
        round.announce = true;
        round.files = items.iter().rev().map(|item| item.path.clone()).chain(["/gone.png".into()]).collect();
        let counted = || std::cell::Cell::new(0);
        let (seen, read, refused) = (counted(), counted(), counted());
        let add = |to: &std::cell::Cell<usize>| to.set(to.get() + 1);
        let part = bin_part(
            items.iter().inspect(|_| add(&seen)),
            |item| {
                add(&read);
                item.id == items[7].id
            },
            |item| {
                add(&refused);
                (item.id == items[9].id).then(|| "Missing".to_owned())
            },
            Some(Path::new("/bin")),
            std::slice::from_ref(&round),
        );
        assert_eq!((seen.get(), read.get(), refused.get()), (5_000, 5_000, 5_000));
        assert_eq!(part["items"][7]["number"], 8);
        assert_eq!(part["items"][7]["id"], json!(items[7].id));
        assert_eq!(part["items"][7]["sent"], true);
        assert_eq!(part["playlists"][0]["announce"], true, "a page says where its clicks go");
        assert_eq!((&part["items"][8]["refused"], &part["items"][9]["refused"]), (&Value::Null, &json!("Missing")));
        // The address a page asks for is the one `page_picture` says is the look now.
        let poster =
            |at: usize, read| json!(format!("/thumb/{}/usual/{}.jpg", items[at].id, media_look(&items[at], read)));
        assert_eq!((&part["items"][7]["poster"], &part["items"][8]["poster"]), (&poster(7, true), &poster(8, false)));
        let listed = part["playlists"][0]["items"].as_array().expect("its items");
        assert_eq!(
            (listed.len(), &listed[0]),
            (5_000, &json!(items[4_999].id)),
            "one that isn't in the bin is left out"
        );
    }

    /// A page is told what kind of input each tile has: `inputs` lists no camera or capture card,
    /// so one missing there is no source that stopped sending.
    #[test]
    fn an_input_in_the_bin_says_what_kind_it_is() {
        let tile = |source: &str| {
            let mut item = MediaItem::new("Input".to_owned(), "/bin/input".into());
            item.ndi = Some(sp_model::NdiMedia { source: Some(source.to_owned()), ..Default::default() });
            item
        };
        let camera = sp_model::capture_source("usb", "Pulpit", "1");
        let items = [tile("HALL-PC (Camera 1)"), tile(&camera), tile(sp_model::AIRPLAY_SOURCE)];
        let part = bin_part(&items, |_| false, |_| None, None, &[]);
        let kinds: Vec<_> = (0..3).map(|n| part["items"][n]["input"]["kind"].clone()).collect();
        assert_eq!(kinds, ["network", "device", "airplay"]);
        assert_eq!(part["items"][1]["input"]["name"], "Pulpit");
    }

    /// The parts that grow with the library are made for a reader that reads them, and for one
    /// asking now; an output or an overlay page, which read `now` alone, have none made.
    #[test]
    fn the_seldom_changing_parts_are_made_only_for_what_reads_them() {
        let engine = crate::showstate::Engine::with_epoch("e".to_owned());
        let made = |slow, pass| slow_parts(slow, pass, |part| engine.reads(part));
        let output = engine.listen(&["now"], &["*"]);
        for pass in [Pass::Loop, Pass::Command] {
            assert!(made(true, pass).is_empty(), "{pass:?}");
        }
        assert_eq!(made(true, Pass::Connected), SLOW_PARTS, "a page saying hello, a program asking once");
        let page = engine.subscribe();
        assert_eq!(made(true, Pass::Loop), SLOW_PARTS);
        assert!(made(false, Pass::Loop).is_empty(), "not due");
        page.read_only(Some(&["live".to_owned(), "bin".to_owned()]));
        assert_eq!(made(true, Pass::Loop), ["bin"]);
        drop((page, output));
        assert!(made(true, Pass::Loop).is_empty());
    }

    /// The library and the bin are made again when any one thing they are made of changes. (Each
    /// field is named here: one more in either has to be added.)
    #[test]
    fn a_change_in_anything_a_part_is_made_of_has_it_made_again() {
        let keys = ["a".to_owned()];
        let library = LibraryFrom {
            songs: 1,
            hidden: [9; 7],
            removed: Cow::Borrowed(&[]),
            keys: Cow::Borrowed(&keys),
            libraries: Cow::Borrowed(&[]),
        };
        let kept = library.clone().kept();
        assert!(kept == library, "nothing changed: it isn't made");
        let more = vec![crate::libraries::Library::new("Youth".to_owned())];
        for other in [
            LibraryFrom { songs: 2, ..library.clone() },
            LibraryFrom { hidden: [8; 7], ..library.clone() },
            LibraryFrom { removed: Cow::Owned(vec![0]), ..library.clone() },
            LibraryFrom { keys: Cow::Owned(vec!["b".to_owned()]), ..library.clone() },
            LibraryFrom { libraries: Cow::Owned(more), ..library.clone() },
        ] {
            assert!(kept != other, "{other:?}");
        }
        let bin =
            BinFrom { items: 1, pictures: 1, files: 1, language: Language::English, playlists: Cow::Borrowed(&[]) };
        let kept = bin.clone().kept();
        assert!(kept == bin, "nothing changed: it isn't made");
        let more = vec![crate::media::Playlist::new("Round".to_owned())];
        for other in [
            BinFrom { items: 2, ..bin.clone() },
            BinFrom { pictures: 2, ..bin.clone() },
            BinFrom { files: 2, ..bin.clone() },
            BinFrom { language: Language::Spanish, ..bin.clone() },
            BinFrom { playlists: Cow::Owned(more), ..bin.clone() },
        ] {
            assert!(kept != other, "{other:?}");
        }
    }

    #[test]
    fn notices_and_their_answers_are_sent_as_the_window_shows_them() {
        let mut notices = crate::notices::Notices::default();
        with_language(Language::Spanish, || {
            notices.ask(crate::outside::Waiting::Song(0), crate::notices::changed_outside());
        });
        // Read with the app in English (another thread's language), still as the window said it.
        let sent = with_language(Language::English, || serde_json::to_value(notices.to_vec()).unwrap());
        assert!(sent[0]["text"].as_str().is_some_and(|text| text.starts_with("Esta presentación se cambió")), "{sent}");
        assert_eq!(sent[0]["actions"][0]["label"], "Recargar");
        assert_eq!(sent[0]["actions"][1]["label"], "Mantener la mía");
    }

    /// What came to the loop at a moment, in the model of its passes below.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    enum Came {
        /// A wake that nothing stirred (the system's own).
        #[default]
        Nothing,
        /// An event, or a clock's time.
        Stir,
        /// A command: it stirs, and is published at once ([`Pass::Command`]).
        Command,
    }

    /// The loop's passes over a stretch of time with a page connected, as the event loop makes
    /// them: one at each of `came` (milliseconds in), and one at each time the state's own clock
    /// asks for. What was published (when, and whether with the seldom-changing parts), and how
    /// many passes the state's own clock made (those that nothing else made).
    fn passes(came: &[(u64, Came)], length: Duration) -> (Vec<(Duration, bool)>, usize) {
        let start = Instant::now();
        let mut cadence = Cadence::default();
        let (mut published, mut own) = (Vec::new(), 0);
        let mut ahead: std::collections::VecDeque<(Duration, Came)> =
            came.iter().map(|(ms, came)| (Duration::from_millis(*ms), *came)).collect();
        let mut asked: Option<Duration> = None;
        // The state looked at on a pass, as `App::publish_state` does: when to look again.
        let mut look = |cadence: &mut Cadence, at: Duration, pass: Pass| {
            let now = start + at;
            match cadence.next(now, pass, false) {
                Publish::At(when) => when - start,
                Publish::Now { slow } => {
                    published.push((at, slow));
                    cadence.published = Some(now);
                    if pass.settles() {
                        cadence.stirred = false;
                    }
                    if slow {
                        cadence.published_slow = Some(now);
                    }
                    match cadence.next(now, Pass::Loop, false) {
                        Publish::At(when) => when - start,
                        Publish::Now { .. } => panic!("published again at once at {at:?}"),
                    }
                }
            }
        };
        loop {
            // The next pass: the next thing that comes, or the state's own clock's when that is
            // sooner.
            let next = ahead.front().map(|(at, _)| *at);
            let theirs = match (next, asked) {
                (Some(at), Some(own_at)) => at <= own_at,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => break,
            };
            let (at, came) = if theirs {
                ahead.front().copied().unwrap_or_default()
            } else {
                (asked.unwrap_or_default(), Came::Nothing)
            };
            if at > length {
                break;
            }
            if theirs {
                ahead.pop_front();
            } else {
                own += 1;
            }
            match came {
                Came::Nothing => {}
                Came::Stir => cadence.stirred = true,
                Came::Command => {
                    cadence.stirred = true;
                    look(&mut cadence, at, Pass::Command);
                }
            }
            asked = Some(look(&mut cadence, at, Pass::Loop));
        }
        (published, own)
    }

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn a_page_connected_to_an_idle_app_costs_about_two_publishes_a_second() {
        const MINUTE: Duration = Duration::from_secs(60);
        // Each second the clock's time stirs the loop, and the window is drawn for it a moment
        // later (macOS adds a couple of wakes of its own after each, which nothing stirs): two
        // publishes a second, the second 50 ms after the first, by the state's own clock (one
        // wake a second), and the seldom-changing parts go with one of them.
        let mut came = Vec::new();
        for second in 0..60u64 {
            let at = second * 1000 + 4 + second % 3;
            came.extend([(at, Came::Stir), (at + 2, Came::Nothing), (at + 20, Came::Stir), (at + 29, Came::Nothing)]);
        }
        let (published, own) = passes(&came, MINUTE);
        assert!((115..=122).contains(&published.len()), "{} publishes: {published:?}", published.len());
        assert!((55..=62).contains(&own), "{own} wakes of its own: {published:?}");
        let slow = published.iter().filter(|(_, slow)| *slow).count();
        assert!((55..=62).contains(&slow), "{slow} slow publishes: {published:?}");
        // A covered window isn't drawn: wakes that nothing stirred, five a second. Only the
        // backstop publishes, about once a second.
        let quiet: Vec<(u64, Came)> = (0..300).map(|n| (n * 200 + 7, Came::Nothing)).collect();
        let (published, own) = passes(&quiet, MINUTE);
        assert!((55..=60).contains(&published.len()), "{} publishes: {published:?}", published.len());
        assert!(own <= published.len(), "{own} wakes of its own");
        // Before, every wake within 50 ms of a publish set the state's clock 50 ms on, which
        // published and set it again: twenty publishes a second, whatever happened.
    }

    #[test]
    fn a_change_after_a_quiet_spell_goes_at_once_and_a_burst_at_most_every_50_ms() {
        // A page connects, then nothing happens for three seconds (the backstop's publishes), then
        // a press at 3 s 500 ms: published in that same pass.
        let (published, _) = passes(&[(0, Came::Stir), (3_500, Came::Stir)], Duration::from_secs(4));
        assert!(published.contains(&(ms(3_500), false)), "{published:?}");
        // A drag stirring the loop every 5 ms for a second: published 50 ms apart, never sooner,
        // and the last change within 50 ms of it.
        let drag: Vec<(u64, Came)> = (0..200).map(|n| (5_000 + n * 5, Came::Stir)).collect();
        let (published, _) = passes(&drag, Duration::from_secs(7));
        let during: Vec<Duration> = published.iter().map(|(at, _)| *at).filter(|at| at.as_millis() >= 5_000).collect();
        assert!(during.windows(2).all(|two| two[1] - two[0] >= PUBLISH_EVERY), "{during:?}");
        assert!((19..=22).contains(&during.iter().filter(|at| at.as_millis() < 6_000).count()), "{during:?}");
        let last = ms(5_000 + 199 * 5);
        assert!(during.iter().any(|at| *at >= last && *at <= last + PUBLISH_EVERY), "{during:?}");
        // A page just connected, and a change of language, go at once with every part.
        let now = Instant::now();
        let just = Cadence { published: Some(now), published_slow: Some(now), stirred: false };
        assert_eq!(just.next(now, Pass::Connected, false), Publish::Now { slow: true });
        let later = now + PUBLISH_EVERY;
        assert_eq!(just.next(later, Pass::Loop, true), Publish::Now { slow: true });
        assert_eq!(just.next(later, Pass::Loop, false), Publish::At(now + SLOW_EVERY + PUBLISH_EVERY));
    }

    /// The loop draws the windows that asked before it comes round to the state, and a drawing
    /// takes a second or more on a computer that draws with its processor: a command's change
    /// goes at once, whatever the pace.
    #[test]
    fn a_commands_change_goes_at_once_whatever_the_pace() {
        let now = Instant::now();
        let stirred = Cadence { published: Some(now), published_slow: Some(now), stirred: true };
        // The loop's own pass, 10 ms after a publish: paced, at most every 50 ms.
        assert_eq!(stirred.next(now + ms(10), Pass::Loop, false), Publish::At(now + PUBLISH_EVERY));
        // A command, 10 ms after a publish: now, whatever the pace; with the seldom-changing
        // parts only when they are due.
        assert_eq!(stirred.next(now + ms(10), Pass::Command, false), Publish::Now { slow: false });
        assert_eq!(stirred.next(now + SLOW_EVERY, Pass::Command, false), Publish::Now { slow: true });
        // Only the loop's own pass, and a new page's, leave nothing to look at.
        assert!(Pass::Loop.settles() && Pass::Connected.settles());
        assert!(!Pass::Command.settles());

        // Over time: the clock's publish at 1 s, then a command 10 ms later goes in its own pass,
        // and the loop looks again 50 ms after it, for what followed from the command.
        let came = [(0, Came::Stir), (1_000, Came::Stir), (1_010, Came::Command)];
        let (published, _) = passes(&came, ms(1_500));
        let at: Vec<Duration> = published.iter().map(|(at, _)| *at).collect();
        assert!(at.contains(&ms(1_000)) && at.contains(&ms(1_010)) && at.contains(&ms(1_060)), "{published:?}");
    }

    /// The body of the function `fn name` in some source: up to the next function of the same
    /// indentation.
    fn body_of<'a>(source: &'a str, signature: &str) -> &'a str {
        let from = source.find(signature).unwrap_or_else(|| panic!("{signature} is in the source"));
        let rest = &source[from + signature.len()..];
        &rest[..rest.find("\n    fn ").or_else(|| rest.find("\n    pub fn ")).unwrap_or(rest.len())]
    }

    #[test]
    fn the_live_and_playlist_parts_share_one_live_item_lookup() {
        let source = include_str!("state.rs");
        let parts = body_of(source, "fn remote_parts(");
        assert!(parts.contains("self.remote_live(live_item)") && parts.contains("self.remote_playlist(live_item)"));
        let live = body_of(source, "fn remote_live(");
        let playlist = body_of(source, "fn remote_playlist(");
        let lookup = "self.item_live_number()";
        assert_eq!(parts.matches(lookup).count(), 1);
        assert!(!live.contains(lookup) && !playlist.contains(lookup));
    }

    /// A page's tap on a passage's slide names `passages` in its `expect`: a part of its own, so
    /// that another item going on screen doesn't refuse the tap, and sent in the same change as the
    /// playlist, not with the slow parts.
    #[test]
    fn the_passages_slides_have_a_part_of_their_own_beside_the_playlist() {
        let source = include_str!("state.rs");
        let parts = body_of(source, "fn remote_parts(");
        let slow = parts.find("for name in slow").expect("the slow parts");
        assert!(parts.find("(\"passages\", ").is_some_and(|at| at < slow));
        assert!(!body_of(source, "fn remote_playlist(").contains("bible"));
    }

    /// What the loop does about the state for pages is run by the app's event loop, which a test
    /// can't make (the end-to-end tests drive it through a copy, as a page does). So each place
    /// that says "something happened" is kept in view here: the test is red when one is taken
    /// out, and says which.
    #[test]
    fn every_place_the_loop_stirs_remote_control_still_does() {
        let main = include_str!("../main.rs");
        let repaints = include_str!("../repaints.rs");
        let stirs = |signature: &str, also: &str| {
            let body = body_of(main, signature);
            assert!(body.contains("self.remote.stir()"), "{signature} no longer stirs Remote Control");
            assert!(body.contains(also), "{signature} no longer has {also}");
        };
        // A clock's time (and the loop's first pass), an event, and a window's event.
        stirs("fn woke(", "StartCause::ResumeTimeReached");
        stirs("fn event(", "event.name()");
        stirs("fn window_told(", "reports::ui::window_event");
        // A request to redraw the window, seen by the pass that follows.
        stirs("fn pass(", "repaints::redraw_asked()");
        // The window library's loop still hands each of those on (`host`).
        for (handler, hands_on) in [
            ("fn new_events(", "self.woke(cause)"),
            ("fn user_event(", "self.event(el, event)"),
            ("fn window_event(", "self.window_told(el, id, event)"),
            ("fn about_to_wait(", "self.pass(el)"),
        ] {
            assert!(body_of(main, handler).contains(hands_on), "{handler} no longer calls {hands_on}");
        }
        for signature in ["pub fn request_redraw(&self)", "pub fn request_redraw_for("] {
            let body = body_of(repaints, signature);
            assert!(body.contains("REDRAW_ASKED.store(true"), "{signature} no longer notes the request");
        }
        // Whatever changes what the screens show (a message that leaves by itself, a prop that
        // clears itself), and a video's time found on a pass nothing else woke.
        stirs("fn refresh_output(", "output.send(OutputMsg::Show(frame))");
        // Showing a slide resolves its version before refreshing the output. An unrelated
        // output refresh can still stir the pages without putting a pending look on screen.
        let apply = body_of(main, "fn apply(");
        assert!(
            apply.contains("output_changed |= self.follow_version()"),
            "a changed version no longer marks the output for refresh"
        );
        assert!(
            apply.contains("if output_changed {\n            self.refresh_output();"),
            "a show command that changes the output no longer refreshes it"
        );
        stirs("fn tick_video(", "Pages show a video's time");
        // Each stopped source that warrants a notice asks for a redraw when the notice is added.
        let ndi = body_of(main, "fn sync_ndi(");
        assert!(
            ndi.contains("for source in report.notices_for(&shown) {")
                && ndi.contains(concat!(
                    "running.home_state.notices.trouble(ndi_in::stopped_notice(source));\n",
                    "            running.home_window.request_redraw();",
                )),
            "NDI notice"
        );
        // And what doesn't wait for the windows' drawing, which comes before the loop's own
        // pass: a command's change (from `sp` or a page, and from an AI assistant).
        let command = body_of(main, "fn run_control(");
        assert!(command.contains("self.publish_remote_after_command()"), "run_control no longer publishes at once");
        let assistant = body_of(include_str!("../mcp.rs"), "fn mcp_control(");
        assert!(assistant.contains("self.publish_remote_after_command()"), "mcp_control no longer publishes at once");
    }

    #[test]
    fn a_position_read_a_moment_later_keeps_the_same_start() {
        let mut looks = Looks::default();
        let first = looks.anchor(AUDIO, 10_000, Duration::from_millis(4_000));
        assert_eq!(first, 6_000);
        // Read 120 ms later, 100 ms further in: the same start, so no change is sent.
        assert_eq!(looks.anchor(AUDIO, 10_120, Duration::from_millis(4_100)), first);
        // Moved on by a seek: a new start.
        assert_eq!(looks.anchor(AUDIO, 10_200, Duration::from_millis(30_000)), 0);
        // The video's start is its own.
        assert_eq!(looks.anchor(VIDEO, 10_000, Duration::ZERO), 10_000);
    }
}
