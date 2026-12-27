//! Files dragged onto the window from the Finder (or Explorer): what they are, the place under
//! the pointer they would land in, the ink outline that shows it, and where each goes when they
//! are dropped.
//!
//! Imported files go to the playlist or library listed, or to a playlist or library explicitly
//! aimed at in the chooser. The media strip accepts a direct drop of pictures and videos, and
//! the editor accepts them onto the slide. While files are over the window, the target lights up.
//! A song pack goes nowhere it is dropped: its songs come into the library, and its playlist as a
//! new playlist (`App::open_pack`).
//!
//! The window library (winit 0.30) says when files come over the window and when they are
//! dropped, but not where the pointer is, and sends no movement in between, on macOS, Windows
//! and X11; egui's pointer, fed by it, stays where it was or is gone. On macOS the pointer's
//! place on the screen is read from the system each frame while files are over the window
//! (CoreGraphics' event location, a safe call) and turned into the window's points. On Windows
//! and X11 there is no live position, so nothing counts as under the pointer: pictures and videos
//! alone go into the media bin (onto the slide in the editor), as before, and the media strip
//! lights up for them ([`straight_to_media`]); anything else goes to the listed playlist or
//! library. The system's own drop cursor can't change from place to place either: the window
//! library accepts the drag as a whole.
//!
//! On a Wayland desktop (Ubuntu's default) the window library says nothing of dragged files at
//! all. There the app hears of them through the clipboard each of its windows has
//! ([`Listening`], the `sp-wayland` crate, and SoftPresenter's copy of the clipboard crate in
//! `third_party/smithay-clipboard`) and takes what it hears in exactly as the window library's
//! words are taken in elsewhere ([`Told`]). Wayland says where the pointer is all
//! through the drag, so files land under the pointer there as they do on a Mac.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Pos2, Rect, Stroke, StrokeKind, pos2};
use sp_model::Uuid;

use crate::PlaylistSpot;
use crate::home::HomeState;
use crate::service::{Item, Services};

/// What a file dragged onto the window is, for where it can land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A song file of any kind, a song bundle, a songbook, or a folder of songs.
    Song,
    /// A song pack, whose songs go into a library (it may bring its own playlist), never into a
    /// playlist dropped on.
    Pack,
    /// A picture or video.
    Media,
    /// A presentation, PDF or folder of pictures, which becomes slides in the library shown (and
    /// in the playlist dropped on).
    Slides,
    /// A Bible file: the app's own, or one in another program's format it can read.
    Bible,
    /// Anything else.
    Other,
    /// Never a file: a Bible passage or verse carried from the find box in the window, which a
    /// playlist takes and a library doesn't. (Songs carried in the window are `Song`, pictures
    /// and videos `Media`: they land where those files would.)
    Passage,
}

/// What a file is by its ending alone. The disk isn't looked at: a drive that has gone would hold
/// up whoever asks. `None` when the ending says nothing, as a folder's name doesn't.
fn kind_by_ending(path: &Path) -> Option<Kind> {
    if crate::pack::is_pack(path) {
        Some(Kind::Pack)
    } else if crate::bible_store::has_bible_ending(path) {
        Some(Kind::Bible)
    } else if crate::deck::is_pdf(path) || crate::deck::is_presentation_file(path) {
        Some(Kind::Slides)
    } else if crate::load::has_song_ending(path) {
        Some(Kind::Song)
    } else {
        crate::media::is_media(path).then_some(Kind::Media)
    }
}

/// What a file held over the window is taken for, by its name alone: [`kind_of`] finds out what it
/// is once it has been dropped, on a thread. A name that has no ending is taken for a folder of
/// songs, which lands where a folder of anything else does.
pub fn kind_by_name(path: &Path) -> Kind {
    let ending = path.extension().map(|ending| ending.to_string_lossy());
    // ("St. Mary" and "Hymns 1.2" have none.)
    let is_ending = |ending: &str| {
        (1..=8).contains(&ending.len())
            && ending.chars().all(|c| c.is_ascii_alphanumeric())
            && ending.chars().any(|c| c.is_ascii_alphabetic())
    };
    kind_by_ending(path).unwrap_or(if ending.is_some_and(|ending| is_ending(&ending)) {
        Kind::Other
    } else {
        Kind::Song
    })
}

/// Whether this may be a folder, by its name alone: only the disk tells.
pub fn may_be_a_folder(path: &Path) -> bool {
    kind_by_ending(path).is_none()
}

/// What a dropped file is, as the drop decides it (song packs and Bibles first, then slides,
/// then songs, then pictures and videos; whatever nothing else takes is looked into in case it is
/// a Bible). It looks at the file, or through the folder: never on the window's thread.
pub fn kind_of(path: &Path) -> Kind {
    crate::bringing::window_reads("what a file is");
    if crate::pack::is_pack(path) {
        return Kind::Pack;
    }
    // A Bible (the app's own file, or another program's told by what it holds: a book of USFM
    // may end in .txt, a folder of them is no folder of songs).
    if crate::bible_store::is_bible_file(path) {
        return Kind::Bible;
    }
    if crate::deck::is_pdf(path)
        || crate::deck::is_presentation_file(path)
        || (path.is_dir() && crate::deck::pictures_in(path).is_some())
    {
        return Kind::Slides;
    }
    if crate::load::is_importable(path)
        || crate::load::is_song_file(path)
        || (path.is_dir() && !crate::load::files_to_import(&[path.to_owned()]).is_empty())
    {
        return Kind::Song;
    }
    if crate::media::is_media(path) {
        return Kind::Media;
    }
    if sp_bible::import::looks_like_bible(path) { Kind::Bible } else { Kind::Other }
}

/// A place files can be dropped on.
#[derive(Clone, Debug, PartialEq)]
pub enum DropTarget {
    /// A playlist, by its place among the playlists; in the open playlist, the item what is
    /// dropped goes after (`None`: at the end).
    Playlist { index: usize, after: Option<usize> },
    /// A song library, or All Songs (`None`).
    Library(Option<Uuid>),
    /// The media strip.
    MediaStrip,
}

impl DropTarget {
    /// Whether files of this kind can land here.
    pub fn takes(&self, kind: Kind) -> bool {
        match self {
            DropTarget::Playlist { .. } => matches!(kind, Kind::Song | Kind::Media | Kind::Slides | Kind::Passage),
            DropTarget::Library(_) => matches!(kind, Kind::Song | Kind::Pack),
            DropTarget::MediaStrip => kind == Kind::Media,
        }
    }
}

/// A place drawn this frame that files could be dropped on.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Where the pointer must be (what is in view of it).
    pub hit: Rect,
    /// What lights up when it is under the pointer.
    pub outline: Rect,
    /// A line drawn where what is dropped goes in, across the outline, at this height.
    pub line: Option<f32>,
    pub target: DropTarget,
    /// The song list: where songs go when they are dropped on no particular place.
    pub songs_land: bool,
}

impl Place {
    /// A place that lights up itself.
    pub fn onto(rect: Rect, target: DropTarget) -> Place {
        Place { hit: rect, outline: rect, line: None, target, songs_land: false }
    }

    /// Lights up `outline` (the list a row is in, say) rather than the place itself.
    pub fn outlining(self, outline: Rect) -> Place {
        Place { outline, ..self }
    }

    /// With a line where what is dropped goes in.
    pub fn line_at(self, y: f32) -> Place {
        Place { line: Some(y), ..self }
    }

    /// The song list, where songs land when dropped on no particular place.
    pub fn where_songs_land(self) -> Place {
        Place { songs_land: true, ..self }
    }
}

/// Files being dragged over the window.
#[derive(Debug, Default)]
pub struct FileDrag {
    /// Each file, and what it is by its name.
    pub files: Vec<(PathBuf, Kind)>,
    /// Where the pointer is, in the window's points, when the system says during the drag.
    pub pointer: Option<Pos2>,
    /// The places a drop could land, as this frame draws them.
    pub places: Vec<Place>,
    /// The place under the pointer, as the last frame drew it.
    pub hit: Option<Place>,
    /// When the files came over the window.
    pub since: Option<Instant>,
}

/// How long the window keeps being drawn again to follow the pointer during one drag. A drag
/// is over in seconds; this keeps a drag the system never says has ended from drawing for ever.
const FOLLOW_FOR: Duration = Duration::from_secs(60);
/// How often the window is drawn again to follow the pointer.
const FOLLOW_EVERY: Duration = Duration::from_millis(33);

impl FileDrag {
    /// Notes a file come over the window.
    pub fn add(&mut self, path: PathBuf) {
        self.since.get_or_insert_with(Instant::now);
        if !self.files.iter().any(|(have, _)| *have == path) {
            let kind = kind_by_name(&path);
            self.files.push((path, kind));
        }
    }

    pub fn has(&self, kind: Kind) -> bool {
        self.files.iter().any(|(_, have)| *have == kind)
    }

    /// Whether songs are coming: song files or song packs.
    pub fn has_songs(&self) -> bool {
        self.has(Kind::Song) || self.has(Kind::Pack)
    }

    fn kinds(&self) -> Vec<Kind> {
        self.files.iter().map(|(_, kind)| *kind).collect()
    }
}

/// What the system says of files dragged from another program, one file at a time: the window
/// library's own words on macOS, Windows and X11, and [`Listening`]'s on a Wayland desktop.
/// `App::file_drag_told` takes in either.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// A file came over the window.
    Over(PathBuf),
    /// The files left without being dropped.
    Gone,
    /// A file was dropped on the window.
    Dropped(PathBuf),
}

impl Told {
    /// What the log says of what a Wayland desktop said, beside the lines every drop has: the
    /// files coming over the window and leaving it, and what of a drop was left out.
    #[cfg(target_os = "linux")]
    pub fn wayland_line(told: &sp_wayland::Told) -> Option<String> {
        let files = |n: usize| if n == 1 { "1 file".to_owned() } else { format!("{n} files") };
        match told {
            sp_wayland::Told::Over(paths) => Some(format!("{} came over the window (Wayland)", files(paths.len()))),
            sp_wayland::Told::Gone => Some("they left the window without being dropped (Wayland)".to_owned()),
            sp_wayland::Told::Dropped(dropped) if dropped.skipped > 0 => Some(format!(
                "left out {} of the {} things dragged: not {} on this computer",
                dropped.skipped,
                dropped.skipped + dropped.paths.len(),
                if dropped.skipped == 1 { "a file" } else { "files" }
            )),
            sp_wayland::Told::Dropped(dropped) if dropped.paths.is_empty() => {
                Some("nothing could be read of what was dropped (Wayland)".to_owned())
            }
            sp_wayland::Told::Dropped(_) => None,
        }
    }

    /// What a Wayland desktop said, as the window library would have said it elsewhere: each
    /// file on its own, in order, and a drop that brought no file as the files going away.
    #[cfg(target_os = "linux")]
    pub fn by_wayland(told: sp_wayland::Told) -> Vec<Told> {
        match told {
            sp_wayland::Told::Over(paths) => paths.into_iter().map(Told::Over).collect(),
            sp_wayland::Told::Gone => vec![Told::Gone],
            sp_wayland::Told::Dropped(files) if files.paths.is_empty() => vec![Told::Gone],
            sp_wayland::Told::Dropped(files) => files.paths.into_iter().map(Told::Dropped).collect(),
        }
    }
}

/// Listening for files dragged onto the window on a Wayland desktop, where the window library
/// says nothing of them (see the module's notes). Nothing on other systems, nor on X11.
#[derive(Default)]
pub struct Listening {
    #[cfg(target_os = "linux")]
    wayland: Option<sp_wayland::FileDrops>,
}

impl Listening {
    /// Starts taking files dragged onto `window`, if it is on a Wayland desktop; the app is
    /// told through `waker` (`AppEvent::FilesDragged`). It stops when this is dropped.
    pub fn start(window: &winit::window::Window, waker: Option<crate::host::LoopWaker>) -> Listening {
        #[cfg(target_os = "linux")]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let (Ok(handle), Some(waker)) = (window.window_handle(), waker) else {
                return Listening::default();
            };
            // The window system the window is on is the window library's choice (it takes X11
            // when it can't reach a Wayland desktop that is there), so the log says which.
            if !matches!(handle.as_raw(), RawWindowHandle::Wayland(_)) {
                let said = "the window is not on Wayland: the window library says of files dragged in itself";
                crate::applog::event("drop", said);
                return Listening::default();
            }
            let tell = move |told| {
                let _ = waker.send_event(crate::AppEvent::FilesDragged(told));
            };
            let wayland = sp_wayland::FileDrops::listen(handle, tell);
            if wayland.is_some() {
                let said = "listening for files dragged in on Wayland, where the window library says nothing of them";
                crate::applog::event("drop", said);
            }
            Listening { wayland }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (window, waker);
            Listening::default()
        }
    }

    /// Where the pointer is on the window while files are over it, and where it was at the
    /// last drop: from the top left of what the window draws, in the window system's own
    /// measure, which the window's scale factor turns into pixels ([`window_point`]).
    pub fn pointer(&self) -> Option<(f64, f64)> {
        #[cfg(target_os = "linux")]
        {
            self.wayland.as_ref()?.pointer()
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }
}

/// Where `files` dropped with the pointer at `pointer` land, among `places`: `None` when the
/// pointer is on no place that takes any of them, or isn't known.
pub fn target_at(places: &[Place], files: &[(PathBuf, Kind)], pointer: Option<Pos2>) -> Option<DropTarget> {
    let kinds: Vec<Kind> = files.iter().map(|(_, kind)| *kind).collect();
    pointer.and_then(|at| place_at(places, at, &kinds)).map(|place| place.target.clone())
}

/// The place under `pointer` that takes some of `kinds`: of several, the smallest (a row
/// before the list it is in).
pub fn place_at<'a>(places: &'a [Place], pointer: Pos2, kinds: &[Kind]) -> Option<&'a Place> {
    places
        .iter()
        .filter(|place| {
            place.hit.contains(pointer)
                && match place.target {
                    DropTarget::MediaStrip => !kinds.is_empty() && kinds.iter().all(|kind| *kind == Kind::Media),
                    DropTarget::Library(_) => {
                        kinds.iter().any(|kind| place.target.takes(*kind) || matches!(kind, Kind::Slides | Kind::Media))
                    }
                    _ => kinds.iter().any(|kind| place.target.takes(*kind)),
                }
        })
        .min_by(|a, b| a.hit.area().total_cmp(&b.hit.area()))
}

/// Where files dropped with the pointer at `pointer` land, by their names. One whose name says
/// nothing may be a folder of songs, and lands where songs do.
pub fn place_dropped<'a>(
    places: &[Place],
    paths: impl IntoIterator<Item = &'a PathBuf>,
    pointer: Option<Pos2>,
) -> Option<DropTarget> {
    let files = paths.into_iter().map(|path| {
        let kind = kind_by_name(path);
        (path.clone(), if kind == Kind::Other { Kind::Song } else { kind })
    });
    target_at(places, &files.collect::<Vec<_>>(), pointer)
}

/// Starts a frame of the window: the place under the pointer, from the places the last frame
/// drew, and an empty list for this frame's.
pub fn begin_frame(ctx: &egui::Context, state: &mut HomeState) {
    let drag = &mut state.file_drag;
    if !state.drop_hover {
        drag.places.clear();
        drag.hit = None;
        return;
    }
    let kinds = drag.kinds();
    drag.hit = drag.pointer.and_then(|at| place_at(&drag.places, at, &kinds).cloned());
    drag.places.clear();
    // Nothing else changes under the drag; the window is drawn again only to follow the pointer,
    // and only while the system says where it is.
    if drag.pointer.is_some() && drag.since.is_none_or(|since| since.elapsed() < FOLLOW_FOR) {
        ctx.request_repaint_after(FOLLOW_EVERY);
    }
}

/// Notes a place drawn this frame that files could be dropped on, as far as it is in view.
pub fn offer(ui: &egui::Ui, state: &mut HomeState, mut place: Place) {
    if !state.drop_hover {
        return;
    }
    let view = ui.clip_rect();
    place.hit = place.hit.intersect(view);
    place.outline = place.outline.intersect(view);
    if place.hit.is_positive() {
        state.file_drag.places.push(place);
    }
}

/// Notes a library's row in the chooser (`None` for All Songs).
pub fn offer_library_row(ui: &egui::Ui, state: &mut HomeState, row: Rect, library: Option<Uuid>) {
    offer(ui, state, Place::onto(row, DropTarget::Library(library)));
}

/// Whether songs or presentations are coming and the system says where the pointer is, so the
/// chooser shows to aim them at a playlist or library. (Pictures and videos alone are for the
/// media strip.)
pub fn wants_chooser(state: &HomeState) -> bool {
    let drag = &state.file_drag;
    state.drop_hover && (drag.has_songs() || drag.has(Kind::Slides)) && drag.pointer.is_some()
}

/// Whether pictures or videos are coming, so the media strip opens.
pub fn media_coming(state: &HomeState) -> bool {
    state.drop_hover && state.file_drag.has(Kind::Media)
}

/// Whether pictures or videos would land in the media strip: they are aimed at it, or they come
/// alone and the system doesn't say where the pointer is ([`straight_to_media`]).
pub fn strip_lit(state: &HomeState) -> bool {
    let drag = &state.file_drag;
    media_coming(state)
        && (drag.hit.as_ref().is_some_and(|place| place.target == DropTarget::MediaStrip)
            || straight_to_media(&drag.files, None, drag.pointer.is_some(), false))
}

/// Whether dropped files go straight to the media rather than through the import: pictures and
/// videos alone, dropped on the media strip (into the media bin), on the editor (onto the slide),
/// or where the system doesn't say where the pointer is (Windows and X11), so the strip can't be
/// aimed at: into the media bin there, as they always went.
pub fn straight_to_media(
    files: &[(PathBuf, Kind)],
    target: Option<&DropTarget>,
    positioned: bool,
    editing: bool,
) -> bool {
    !files.is_empty()
        && files.iter().all(|(_, kind)| *kind == Kind::Media)
        && (!positioned || editing || target == Some(&DropTarget::MediaStrip))
}

/// Draws the outline where the files will go.
pub fn paint(ctx: &egui::Context, state: &HomeState) {
    if !state.drop_hover {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("file drop")));
    let ink = Stroke::new(2.0, crate::studio::TEXT);
    for place in lit(state) {
        painter.rect_stroke(place.outline, crate::studio::RADIUS, ink, StrokeKind::Inside);
        if let Some(y) = place.line {
            let (left, right) = (place.outline.min.x + 4.0, place.outline.max.x - 4.0);
            painter.line_segment([pos2(left, y), pos2(right, y)], ink);
        }
    }
}

/// The places that light up for the files over the window: where they would go, and the row in
/// the chooser under the pointer. The open playlist's row lights up like every other playlist's,
/// beside the place in its list where the files go in. (The media strip lights itself: [`strip_lit`].)
fn lit(state: &HomeState) -> Vec<&Place> {
    let drag = &state.file_drag;
    let listed = drag.places.iter().find(|place| place.songs_land);
    let playlist = state.services.front_at();
    let open_row = drag.places.iter().find(|place| {
        state.services.chosen.is_some()
            && place.target == (DropTarget::Playlist { index: playlist, after: state.services.chosen })
    });
    match drag.hit.as_ref() {
        Some(place) if place.target == DropTarget::MediaStrip => Vec::new(),
        Some(place)
            if state.playlist_open
                && matches!(place.target, DropTarget::Playlist { index, .. } if index == playlist) =>
        {
            // The chooser's row aims at the playlist, not at an item, and isn't its list.
            let named = (place.target == DropTarget::Playlist { index: playlist, after: None } && !place.songs_land)
                .then_some(place);
            named.into_iter().chain(open_row.or(listed)).collect()
        }
        Some(place) => vec![place],
        // Into the media bin: the strip lights itself (`strip_lit`).
        None if straight_to_media(&drag.files, None, drag.pointer.is_some(), false) => Vec::new(),
        // A song pack alone goes into the library and a playlist of its own: nothing listed lights.
        None if drag.has(Kind::Song) || drag.has(Kind::Slides) || drag.has(Kind::Media) => {
            open_row.filter(|_| state.playlist_open).or(listed).into_iter().collect()
        }
        None => Vec::new(),
    }
}

/// Where dropped files go: songs (to the playlist or library dropped on, if any), pictures and
/// videos (and the playlist dropped on), slides (and the playlist dropped on), and the rest.
#[derive(Debug, Default, PartialEq)]
pub struct Route {
    pub songs: Vec<PathBuf>,
    pub songs_to: Option<DropTarget>,
    pub media: Vec<PathBuf>,
    /// A playlist the pictures and videos go into too, and the item they go after.
    pub media_playlist: Option<(usize, Option<usize>)>,
    pub slides: Vec<PathBuf>,
    /// The playlist the slides go into too, once made.
    pub slides_to: Option<DropTarget>,
    /// Bibles, to install.
    pub bibles: Vec<PathBuf>,
    pub other: Vec<PathBuf>,
}

/// Sorts dropped files by what they are, each to the place dropped on where it takes them.
pub fn route(files: &[(PathBuf, Kind)], target: Option<&DropTarget>) -> Route {
    let mut route = Route::default();
    for (path, kind) in files {
        match kind {
            Kind::Song | Kind::Pack => route.songs.push(path.clone()),
            Kind::Media => route.media.push(path.clone()),
            Kind::Slides => route.slides.push(path.clone()),
            Kind::Bible => route.bibles.push(path.clone()),
            Kind::Other | Kind::Passage => route.other.push(path.clone()),
        }
    }
    let songs: Vec<Kind> =
        files.iter().map(|(_, kind)| *kind).filter(|kind| matches!(kind, Kind::Song | Kind::Pack)).collect();
    route.songs_to = target.filter(|target| songs.iter().any(|kind| target.takes(*kind))).cloned();
    route.slides_to =
        target.filter(|target| matches!(target, DropTarget::Playlist { .. }) && !route.slides.is_empty()).cloned();
    if let Some(DropTarget::Playlist { index, after }) = target {
        route.media_playlist = Some((*index, *after));
    }
    route
}

/// A place dropped on, looked at again later (a Mac's Open window, asking for dropped files
/// macOS wouldn't let the app open, was up meanwhile, and `sp` or a phone may have changed the
/// playlists): a playlist is found again by the `name` it had, among the `playlists` there are
/// now. Where it was, what is dropped still goes after the same item; moved, at its end; gone,
/// where files dropped on no place go. A library is known by its id, and stays as it is.
#[cfg(any(target_os = "macos", test))]
pub fn target_later(target: Option<DropTarget>, name: Option<&str>, playlists: &[&str]) -> Option<DropTarget> {
    let Some(DropTarget::Playlist { index, after }) = target else { return target };
    let name = name?;
    if playlists.get(index) == Some(&name) {
        return Some(DropTarget::Playlist { index, after });
    }
    playlists.iter().position(|have| *have == name).map(|index| DropTarget::Playlist { index, after: None })
}

/// One file's place in a drop of several presentations onto a playlist (its drop's id and its
/// place in the drop, from 0), so they land in the order they were dropped even when asked about
/// one at a time or laid out on threads that finish in another order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropSlot {
    pub batch: u64,
    pub order: usize,
}

/// Tracks presentations dropped together onto a playlist so each lands in the order the system
/// gave them, starting at the drop position, whatever order they finish in.
#[derive(Debug, Default)]
pub struct DeckDrops {
    next: u64,
    /// For each active drop batch, the item each file that has landed in the playlist so far
    /// became (by its uid, which names it wherever it is, even beside another copy of its song),
    /// indexed by its order in the drop (`None` until that file lands).
    batches: HashMap<u64, Vec<Option<Uuid>>>,
}

/// Where [`DeckDrops::place`] put an item: the playlist (by its place among the playlists, and
/// its name) and its place in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub playlist: usize,
    pub at: usize,
    pub name: String,
}

impl DeckDrops {
    /// Starts tracking a drop of `count` presentations onto `spot`, returning each file's own
    /// playlist spot in drop order. A single file needs no batch and gets `spot` as it is.
    pub fn assign(&mut self, spot: &PlaylistSpot, count: usize) -> Vec<PlaylistSpot> {
        if count <= 1 {
            return vec![spot.clone(); count];
        }
        self.next += 1;
        let batch = self.next;
        self.batches.insert(batch, vec![None; count]);
        (0..count).map(|order| PlaylistSpot { drop: Some(DropSlot { batch, order }), ..spot.clone() }).collect()
    }

    /// Puts a finished presentation's `item` into the playlist `spot` names, keeping the order of
    /// its drop batch (if any): right after the nearest earlier sibling already in the playlist,
    /// else right before the nearest later sibling already in it, else at `spot`'s own place.
    /// Returns where it went, if the playlist is still there.
    pub fn place(&mut self, services: &mut Services, spot: &PlaylistSpot, item: Item) -> Option<Placed> {
        let playlist = if services.list.get(spot.index).is_some_and(|list| list.name == spot.name) {
            Some(spot.index)
        } else {
            services.list.iter().position(|list| list.name == spot.name)
        }?;
        let sibling_slot = spot.drop.and_then(|DropSlot { batch, order }| {
            let placed = self.batches.get(&batch)?;
            let list = &services.list[playlist];
            let find = |uid: &Option<Uuid>| uid.and_then(|uid| list.place_of_uid(uid));
            placed
                .get(..order)?
                .iter()
                .rev()
                .find_map(find)
                .map(|at| at + 1)
                .or_else(|| placed.get(order + 1..)?.iter().find_map(find))
        });
        let at = match sibling_slot {
            Some(slot) => services.put_in_at(playlist, slot, item)?,
            None if playlist != services.front_at() && spot.after.is_some() => {
                services.put_in_at(playlist, spot.after? + 1, item)?
            }
            None => services.put_in(playlist, spot.after, vec![item])?.start,
        };
        if let Some(DropSlot { batch, order }) = spot.drop
            && let Some(slot) = self.batches.get_mut(&batch).and_then(|placed| placed.get_mut(order))
        {
            *slot = services.list[playlist].uids().get(at).copied();
        }
        Some(Placed { playlist, at, name: services.list[playlist].name.clone() })
    }

    /// Keeps only the batches still referenced by a file waiting to be asked about or laid out.
    pub fn keep(&mut self, live: impl IntoIterator<Item = u64>) {
        let live: HashSet<u64> = live.into_iter().collect();
        self.batches.retain(|id, _| live.contains(id));
    }
}

/// More songs than this from one drop wait for the operator's word before they go into the
/// playlist dropped on ([`DroppedSongs`]); they come into the library either way. A folder chosen
/// by mistake once put some 600 songs into a church's playlist for Sunday.
pub const ASK_OVER: usize = 30;

/// What becomes of songs a drop brings to the playlist dropped on ([`DroppedSongs::land`]).
#[derive(Debug, PartialEq)]
pub enum Landing {
    /// They go in now.
    Put(Vec<Item>),
    /// They are held back with the drop's others, this many in all, until the operator answers.
    Held(usize),
    /// They stay out: the operator said Library Only for their drop.
    LibraryOnly,
}

/// Songs dropped on a playlist, counted by the drop they came with, however they come in (the
/// songs of a large bundle come once it has been read, after the rest of its drop): once more
/// than [`ASK_OVER`] of one drop's would have gone into the playlist, they and the rest of that
/// drop's are held back until the operator says Add (or Library Only).
#[derive(Debug, Default)]
pub struct DroppedSongs {
    next: u64,
    drops: Vec<SongsOfDrop>,
}

#[derive(Debug)]
struct SongsOfDrop {
    id: u64,
    /// Where they go.
    spot: PlaylistSpot,
    /// How many went into the playlist.
    put: usize,
    /// Those held back, waiting for the answer.
    held: Vec<Item>,
    /// The answer, once given: true for Add.
    answer: Option<bool>,
}

impl DroppedSongs {
    /// How many drops are remembered: the newest, and any whose songs wait for an answer.
    const KEPT: usize = 16;

    /// A number for a new drop of songs on a playlist.
    pub fn start(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// What becomes of `items`, songs of the drop `id` coming to the playlist `spot`: they go in
    /// while the drop has put no more than [`ASK_OVER`] in, and after Add; they are held back
    /// with the drop's others once it would put more, or has some held already; after Library
    /// Only, they stay out.
    pub fn land(&mut self, id: u64, spot: &PlaylistSpot, items: Vec<Item>) -> Landing {
        // None came (a bundle whose songs couldn't be read): nothing to put in or to ask about.
        if items.is_empty() {
            return Landing::Put(items);
        }
        let at = match self.drops.iter().position(|drop| drop.id == id) {
            Some(at) => at,
            None => {
                self.forget_old();
                let drop = SongsOfDrop { id, spot: spot.clone(), put: 0, held: Vec::new(), answer: None };
                self.drops.push(drop);
                self.drops.len() - 1
            }
        };
        let drop = &mut self.drops[at];
        match drop.answer {
            Some(false) => Landing::LibraryOnly,
            None if !drop.held.is_empty() || drop.put + items.len() > ASK_OVER => {
                drop.held.extend(items);
                Landing::Held(drop.held.len())
            }
            _ => {
                drop.put += items.len();
                Landing::Put(items)
            }
        }
    }

    /// The operator's answer for the drop `id` (true for Add): where its songs held back go, and
    /// they, taken out (whatever the answer, so they are handed out once). `None` for a drop not
    /// known.
    pub fn answer(&mut self, id: u64, add: bool) -> Option<(PlaylistSpot, Vec<Item>)> {
        let drop = self.drops.iter_mut().find(|drop| drop.id == id)?;
        drop.answer = Some(add);
        let held = std::mem::take(&mut drop.held);
        if add {
            drop.put += held.len();
        }
        Some((drop.spot.clone(), held))
    }

    /// Lets the oldest drops go, past [`DroppedSongs::KEPT`], unless their songs wait.
    fn forget_old(&mut self) {
        while self.drops.len() >= Self::KEPT {
            let Some(at) = self.drops.iter().position(|drop| drop.held.is_empty()) else { break };
            self.drops.remove(at);
        }
    }
}

/// The pointer's place in the window's points, from its place on the screen (in points from
/// the top left of the main display, as macOS gives it), the window's inner top left corner
/// (in pixels in that same space, as winit gives it), the window's scale factor, and egui's
/// pixels per point (the scale factor times any zoom). A Wayland desktop gives the pointer's
/// place from the window's own corner, so the corner taken away is (0, 0): the scale factor
/// (whole, or a fraction such as 1.25) makes pixels of it, as the window library does for the
/// pointer itself.
pub fn window_point(screen: (f64, f64), inner: (i32, i32), scale: f64, pixels_per_point: f32) -> Pos2 {
    let per_point = f64::from(pixels_per_point.max(0.01));
    let x = (screen.0 * scale - f64::from(inner.0)) / per_point;
    let y = (screen.1 * scale - f64::from(inner.1)) / per_point;
    pos2(x as f32, y as f32)
}

/// Where the pointer is on the screen, in points from the top left of the main display, read
/// from the system: CoreGraphics gives it at any time, during a drag from another program too.
#[cfg(target_os = "macos")]
pub fn pointer_on_screen() -> Option<(f64, f64)> {
    use objc2_core_graphics::CGEvent;
    let event = CGEvent::new(None)?;
    let at = CGEvent::location(Some(&event));
    (at.x.is_finite() && at.y.is_finite()).then_some((at.x, at.y))
}

/// Other systems don't say where the pointer is during a drag (see the module's notes).
#[cfg(not(target_os = "macos"))]
pub fn pointer_on_screen() -> Option<(f64, f64)> {
    None
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::vec2;
    use sp_engine::Show;

    use super::*;
    use crate::home::{Preview, home_ui};

    #[test]
    fn a_place_dropped_on_is_found_again_after_the_playlists_changed() {
        let on = |index, after| Some(DropTarget::Playlist { index, after });
        // Where it was: after the same item.
        assert_eq!(target_later(on(1, Some(2)), Some("Sunday"), &["Friday", "Sunday"]), on(1, Some(2)));
        // Moved in the list: at its end. Gone, or never named: nowhere in particular.
        assert_eq!(target_later(on(1, Some(2)), Some("Sunday"), &["Sunday", "Friday"]), on(0, None));
        assert_eq!(target_later(on(1, Some(2)), Some("Sunday"), &["Friday"]), None);
        assert_eq!(target_later(on(1, Some(2)), None, &["Friday", "Sunday"]), None);
        // A library, the media strip and no place at all stay as they are.
        let library = Some(DropTarget::Library(None));
        assert_eq!(target_later(library.clone(), None, &[]), library);
        assert_eq!(target_later(Some(DropTarget::MediaStrip), None, &[]), Some(DropTarget::MediaStrip));
        assert_eq!(target_later(None, Some("Sunday"), &["Sunday"]), None);
    }

    #[test]
    fn pictures_dropped_with_no_pointer_go_into_the_media_bin_as_before() {
        let pictures = vec![(PathBuf::from("Sky.png"), Kind::Media), (PathBuf::from("Waves.mov"), Kind::Media)];
        let mixed = vec![(PathBuf::from("Sky.png"), Kind::Media), (PathBuf::from("Psalm.txt"), Kind::Song)];
        let playlist = DropTarget::Playlist { index: 0, after: None };
        // Windows and X11 say nothing of where the pointer is: pictures and videos alone go into
        // the media bin, wherever they would have been aimed; with anything else, the import.
        assert!(straight_to_media(&pictures, None, false, false));
        assert!(!straight_to_media(&mixed, None, false, false));
        assert!(!straight_to_media(&[], None, false, false));
        // Where the pointer is known, only the strip and the editor take them straight.
        assert!(!straight_to_media(&pictures, None, true, false), "over nothing: the import, to the list in front");
        assert!(!straight_to_media(&pictures, Some(&playlist), true, false), "aimed at a playlist: the import");
        assert!(straight_to_media(&pictures, Some(&DropTarget::MediaStrip), true, false));
        assert!(straight_to_media(&pictures, None, true, true), "in the editor: onto the slide");
        // Into the bin, with no playlist: as master routed a drop on no place.
        assert_eq!(route(&pictures, None).media_playlist, None);
    }

    #[test]
    fn files_held_over_the_window_are_judged_by_their_names_alone() {
        let folder = crate::test_folder::folder().join(format!("sp-held-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let files = [
            ("Genesis.txt", Kind::Song),
            ("Grace.xml", Kind::Song),
            ("Hymns.zip", Kind::Song),
            ("Genesis.usfm", Kind::Bible),
            ("Talk.PDF", Kind::Slides),
            ("Sky.png", Kind::Media),
            ("Sunday.sppack", Kind::Pack),
            ("Letter.bk", Kind::Other),
        ];
        files.iter().for_each(|(name, _)| std::fs::write(folder.join(name), "\\id GEN\n\\c 1\n\\v 1 Words").unwrap());
        let folders = ["Hymns", "St. Mary", "Hymns 1.2", "2026.12.24"];
        folders.iter().for_each(|name| std::fs::create_dir_all(folder.join(name)).unwrap());
        // Asked for as the window does: any look at the disk is a panic.
        let drag = crate::bringing::as_the_window(|| {
            let mut drag = FileDrag::default();
            files.iter().for_each(|(name, _)| drag.add(folder.join(name)));
            folders.iter().for_each(|name| drag.add(folder.join(name)));
            drag
        });
        let kinds = files.iter().map(|(_, kind)| *kind).chain(folders.map(|_| Kind::Song));
        assert_eq!(drag.kinds(), kinds.collect::<Vec<_>>());
        // On a thread, what they are.
        assert_eq!(kind_of(&folder.join("Genesis.txt")), Kind::Bible);
        assert_eq!(kind_of(&folder.join("Letter.bk")), Kind::Bible, "whatever its ending");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    #[should_panic(expected = "file work on the window's thread")]
    fn a_file_looked_into_on_the_windows_thread_is_found() {
        let _ = crate::bringing::as_the_window(|| kind_of(Path::new("/nowhere/Hymns")));
    }

    #[test]
    fn a_folder_lands_where_it_was_dropped_whatever_its_name() {
        let list = Rect::from_min_size(pos2(0.0, 100.0), vec2(300.0, 600.0));
        for target in [DropTarget::Library(Some(Uuid::new_v4())), DropTarget::Playlist { index: 0, after: Some(1) }] {
            let places = vec![Place::onto(list, target.clone())];
            for name in ["Hymns", "Hymns.old", "St. Mary"] {
                let dropped = [PathBuf::from("/nowhere").join(name)];
                assert_eq!(place_dropped(&places, &dropped, Some(list.center())), Some(target.clone()), "{name}");
            }
        }
        let strip = vec![Place::onto(list, DropTarget::MediaStrip)];
        assert_eq!(place_dropped(&strip, &[PathBuf::from("Hymns.old")], Some(list.center())), None);
    }

    #[test]
    fn a_dropped_song_file_never_becomes_media() {
        for song in [
            "Harbour Lights.proBundle",
            "Harbour Lights.pro",
            "Lantern.txt",
            "Lantern.cho",
            "Lantern.docx",
            "Lantern.sppres",
            "Hymns.sps",
        ] {
            assert_eq!(kind_of(Path::new(song)), Kind::Song, "{song}");
        }
        // A song pack goes to the songs too, into a library: not into a playlist dropped on.
        assert_eq!(kind_of(Path::new("Sunday.sppack")), Kind::Pack);
        let pack = vec![(PathBuf::from("Sunday.sppack"), Kind::Pack)];
        assert_eq!(route(&pack, Some(&DropTarget::MediaStrip)).songs, vec![PathBuf::from("Sunday.sppack")]);
        assert_eq!(route(&pack, Some(&DropTarget::Playlist { index: 0, after: None })).songs_to, None);
        assert!(DropTarget::Library(None).takes(Kind::Pack));
        for media in ["Sky.png", "Waves.mov", "Clip.mp4"] {
            assert_eq!(kind_of(Path::new(media)), Kind::Media, "{media}");
        }
        assert_eq!(kind_of(Path::new("Talk.pdf")), Kind::Slides);
        assert_eq!(kind_of(Path::new("KJV.spbible")), Kind::Bible);
        // Dropped on the media strip, a song still goes to the songs (into the library shown),
        // and only the picture goes into the bin.
        let files =
            vec![(PathBuf::from("Harbour Lights.proBundle"), Kind::Song), (PathBuf::from("Sky.png"), Kind::Media)];
        let strip = route(&files, Some(&DropTarget::MediaStrip));
        assert_eq!(strip.songs, vec![PathBuf::from("Harbour Lights.proBundle")]);
        assert_eq!((strip.songs_to, strip.media_playlist), (None, None));
        assert_eq!(strip.media, vec![PathBuf::from("Sky.png")]);
        // On a playlist, both go into it; on a library, the song goes into it and the picture
        // into the bin.
        let playlist = DropTarget::Playlist { index: 1, after: Some(2) };
        let into = route(&files, Some(&playlist));
        assert_eq!((into.songs_to, into.media_playlist), (Some(playlist), Some((1, Some(2)))));
        let id = Uuid::new_v4();
        let library = route(&files, Some(&DropTarget::Library(Some(id))));
        assert_eq!((library.songs_to, library.media_playlist), (Some(DropTarget::Library(Some(id))), None));
    }

    #[test]
    fn a_presentation_or_pdf_dropped_on_a_playlist_goes_into_it() {
        // The playlist lights up under a presentation, a PDF or a folder of pictures, and is what
        // they were dropped on: their slides go into it once made, and the left column stays on
        // it, as for a song (it used to go to the library alone, and the column with it).
        let list = Rect::from_min_size(pos2(0.0, 100.0), vec2(300.0, 600.0));
        let playlist = DropTarget::Playlist { index: 0, after: Some(1) };
        let places = vec![Place::onto(list, playlist.clone())];
        for (file, kind) in [("Talk.pptx", Kind::Slides), ("Notes.pdf", Kind::Slides), ("Sky.png", Kind::Media)] {
            let files = vec![(PathBuf::from(file), kind)];
            assert_eq!(target_at(&places, &files, Some(pos2(100.0, 300.0))), Some(playlist.clone()), "{file}");
        }
        assert_eq!(kind_of(Path::new("Talk.pptx")), Kind::Slides);
        let files = vec![(PathBuf::from("Talk.pptx"), Kind::Slides), (PathBuf::from("Lantern.txt"), Kind::Song)];
        let into = route(&files, Some(&playlist));
        assert_eq!((into.slides, into.slides_to), (vec![PathBuf::from("Talk.pptx")], Some(playlist.clone())));
        assert_eq!(into.songs_to, Some(playlist.clone()));
        // A library can be explicitly targeted by the same files.
        let id = Uuid::new_v4();
        let library = DropTarget::Library(Some(id));
        let places = vec![Place::onto(list, library.clone())];
        assert_eq!(target_at(&places, &files, Some(list.center())), Some(library));
        assert_eq!(route(&files, Some(&DropTarget::MediaStrip)).slides_to, None);
        assert_eq!(route(&files, None).slides_to, None);
        assert!(!DropTarget::Library(None).takes(Kind::Slides) && !DropTarget::MediaStrip.takes(Kind::Slides));
        // Without slides, nothing is said of them.
        assert_eq!(route(&[(PathBuf::from("Lantern.txt"), Kind::Song)], Some(&playlist)).slides_to, None);
    }

    #[test]
    fn the_place_under_the_pointer_is_the_smallest_that_takes_what_is_dragged() {
        let list = Rect::from_min_size(pos2(0.0, 100.0), vec2(300.0, 600.0));
        let row = Rect::from_min_size(pos2(0.0, 142.0), vec2(300.0, 42.0));
        let strip = Rect::from_min_size(pos2(320.0, 600.0), vec2(600.0, 150.0));
        let places = vec![
            Place::onto(list, DropTarget::Playlist { index: 0, after: None }),
            Place::onto(row, DropTarget::Playlist { index: 0, after: Some(1) }).outlining(list).line_at(row.max.y),
            Place::onto(strip, DropTarget::MediaStrip),
        ];
        let songs = [Kind::Song];
        let on_row = place_at(&places, pos2(50.0, 150.0), &songs).unwrap();
        assert_eq!(on_row.target, DropTarget::Playlist { index: 0, after: Some(1) });
        assert_eq!((on_row.outline, on_row.line), (list, Some(row.max.y)));
        let below = place_at(&places, pos2(50.0, 500.0), &songs).unwrap();
        assert_eq!(below.target, DropTarget::Playlist { index: 0, after: None });
        // The media strip takes no songs; it takes pictures.
        assert_eq!(place_at(&places, pos2(400.0, 650.0), &songs), None);
        assert_eq!(place_at(&places, pos2(400.0, 650.0), &[Kind::Media]).unwrap().target, DropTarget::MediaStrip);
        assert_eq!(place_at(&places, pos2(1000.0, 10.0), &songs), None);
    }

    #[test]
    fn the_pointer_on_the_screen_is_turned_into_the_windows_points() {
        // A window whose inside starts at (100, 50) points on a display drawn at 2 pixels a
        // point: winit gives (200, 100) pixels.
        assert_eq!(window_point((130.0, 80.0), (200, 100), 2.0, 2.0), pos2(30.0, 30.0));
        // The interface zoomed in to 1.25: the same place is fewer of its points in.
        assert_eq!(window_point((130.0, 80.0), (200, 100), 2.0, 2.5), pos2(24.0, 24.0));
        // On a display at 1 pixel a point, to the left of the main display.
        assert_eq!(window_point((-900.0, 300.0), (-1000, 280), 1.0, 1.0), pos2(100.0, 20.0));
    }

    #[test]
    fn the_pointer_on_a_wayland_window_is_turned_into_its_points() {
        // Wayland says where the pointer is from the window's own top left corner, in the
        // window's points before any scaling: the same sum, with no corner to take away.
        let at = |scale: f64, zoom: f32| window_point((300.0, 120.0), (0, 0), scale, scale as f32 * zoom);
        // At any scale, whole or not, the place is the same number of the window's points.
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let Pos2 { x, y } = at(scale, 1.0);
            assert!((x - 300.0).abs() < 1e-3 && (y - 120.0).abs() < 1e-3, "{scale}: {x}, {y}");
        }
        // The interface zoomed in to 1.25: fewer of its points in, as for the pointer itself.
        assert_eq!(at(2.0, 1.25), pos2(240.0, 96.0));
        assert_eq!(at(1.0, 0.5), pos2(600.0, 240.0));
    }

    /// The window library says of each file on its own (`HoveredFile`, `DroppedFile`) and of
    /// their going (`HoveredFileCancelled`); the app takes those in as `Told::Over`,
    /// `Told::Dropped` and `Told::Gone`. What a Wayland desktop says must come to the very same.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_a_wayland_desktop_says_is_taken_in_as_the_window_librarys_words_are() {
        let (sky, sea) = (PathBuf::from("/photos/sky.png"), PathBuf::from("/photos/sea.jpg"));
        let both = vec![sky.clone(), sea.clone()];
        assert_eq!(
            Told::by_wayland(sp_wayland::Told::Over(both.clone())),
            [Told::Over(sky.clone()), Told::Over(sea.clone())]
        );
        assert_eq!(Told::by_wayland(sp_wayland::Told::Gone), [Told::Gone]);
        let two = || sp_wayland::Files { paths: both.clone(), skipped: 1 };
        let dropped = two();
        assert_eq!(Told::by_wayland(sp_wayland::Told::Dropped(dropped)), [Told::Dropped(sky), Told::Dropped(sea)]);
        // What is left out of a drop is said in the log, with how many.
        let mixed = sp_wayland::Files { paths: vec![PathBuf::from("/photos/sky.png")], skipped: 2 };
        assert_eq!(
            Told::wayland_line(&sp_wayland::Told::Dropped(mixed)).as_deref(),
            Some("left out 2 of the 3 things dragged: not files on this computer")
        );
        assert_eq!(Told::wayland_line(&sp_wayland::Told::Dropped(sp_wayland::Files { skipped: 0, ..two() })), None);
        // A drop that brought no file: the files held over the window are gone, nothing dropped.
        assert_eq!(Told::by_wayland(sp_wayland::Told::Dropped(sp_wayland::Files::default())), [Told::Gone]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_says_where_the_pointer_is() {
        let (x, y) = pointer_on_screen().expect("CoreGraphics gives the pointer's place");
        assert!(x.is_finite() && y.is_finite());
    }

    /// Where the files being dragged land with the pointer at `pointer`.
    fn landing(state: &HomeState, pointer: Option<Pos2>) -> Option<DropTarget> {
        target_at(&state.file_drag.places, &state.file_drag.files, pointer)
    }

    /// Runs one frame of the window as the app draws it.
    fn frame(ctx: &egui::Context, show: &Show, state: &mut HomeState) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            ..egui::RawInput::default()
        };
        let output = ctx.run_ui(input, |ui| {
            home_ui(ui, show, state, &sp_model::Theme::builtin(), &mut |_| None, Preview::default(), None);
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn a_song_file_lands_on_the_playlist_or_library_under_the_pointer() {
        let ctx = egui::Context::default();
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Lantern", "A light\n"))]);
        let mut state = HomeState::default();
        let hymns = crate::libraries::Library::new("Hymns".to_owned());
        let id = hymns.id;
        state.libraries.push(hymns);
        state.drop_hover = true;
        state.file_drag.add(PathBuf::from("Harbour Lights.proBundle"));
        // The pointer in the window, but on nothing that takes songs.
        state.file_drag.pointer = Some(pos2(1270.0, 790.0));
        frame(&ctx, &show, &mut state);
        assert!(wants_chooser(&state));
        let place_of = |state: &HomeState, target: &DropTarget| {
            state.file_drag.places.iter().find(|place| place.target == *target).map(|place| place.hit)
        };
        // The chooser shows above the song list, with a row for the playlist and the library.
        let row = place_of(&state, &DropTarget::Library(Some(id))).expect("the library's row");
        let playlist = place_of(&state, &DropTarget::Playlist { index: 0, after: None }).expect("the playlist's row");
        let list = state.file_drag.places.iter().find(|place| place.songs_land).expect("the song list").clone();
        assert_eq!(list.target, DropTarget::Library(None), "All Songs is listed");
        assert!(row.max.y <= list.hit.min.y && playlist.max.y <= row.min.y);
        // Nothing under the pointer: the song list, where the song goes, lights up; the media
        // strip doesn't, as no pictures are coming.
        assert_eq!(landing(&state, state.file_drag.pointer), None);
        assert!(!strip_lit(&state));
        // Over the library's row, a drop goes there, and the next frame lights it up.
        state.file_drag.pointer = Some(row.center());
        assert_eq!(landing(&state, Some(row.center())), Some(DropTarget::Library(Some(id))));
        frame(&ctx, &show, &mut state);
        assert_eq!(state.file_drag.hit.as_ref().map(|place| place.target.clone()), Some(DropTarget::Library(Some(id))));
        // Over the playlist's row.
        assert_eq!(landing(&state, Some(playlist.center())), Some(DropTarget::Playlist { index: 0, after: None }));
        // Over the media strip, a song lands nowhere in particular (the library shown); a picture
        // lands in the strip, which lights up.
        let strip = state.file_drag.places.iter().find(|place| place.target == DropTarget::MediaStrip);
        assert!(strip.is_none(), "the strip is not a place while only songs come");
        state.file_drag.add(PathBuf::from("Sky.png"));
        frame(&ctx, &show, &mut state);
        let strip = place_of(&state, &DropTarget::MediaStrip).expect("the strip, now pictures come");
        state.file_drag.pointer = Some(strip.center());
        frame(&ctx, &show, &mut state);
        assert!(!strip_lit(&state), "a mixed batch goes to the listed destination together");
        state.file_drag.files.retain(|(_, kind)| *kind == Kind::Media);
        frame(&ctx, &show, &mut state);
        assert!(strip_lit(&state), "pictures alone can be added directly to the media strip");
        // Where the system doesn't say where the pointer is (Windows, X11), pictures alone go
        // into the media bin, and the strip lights up for them; with a song among them, not.
        state.file_drag.pointer = None;
        frame(&ctx, &show, &mut state);
        assert!(strip_lit(&state), "pictures alone, no pointer: the media bin");
        state.file_drag.add(PathBuf::from("Harbour Lights.pro"));
        frame(&ctx, &show, &mut state);
        assert!(!strip_lit(&state), "a song among them, no pointer: the import, to the list in front");
        let songs_only = FileDrag {
            files: vec![(PathBuf::from("Harbour Lights.proBundle"), Kind::Song)],
            places: state.file_drag.places.clone(),
            ..FileDrag::default()
        };
        assert_eq!(target_at(&songs_only.places, &songs_only.files, Some(strip.center())), None);
    }

    #[test]
    fn over_the_open_playlist_a_song_goes_after_the_item_under_the_pointer() {
        let ctx = egui::Context::default();
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Lantern", "A light\n"))]);
        let mut state = HomeState { playlist_open: true, ..HomeState::default() };
        for name in ["Welcome", "Notices", "Sending"] {
            state.services.add(crate::service::Item::Header { name: name.to_owned() });
        }
        state.drop_hover = true;
        state.file_drag.add(PathBuf::from("Harbour Lights.pro"));
        state.file_drag.pointer = Some(pos2(1270.0, 790.0));
        frame(&ctx, &show, &mut state);
        let rows: Vec<&Place> = state
            .file_drag
            .places
            .iter()
            .filter(|place| matches!(place.target, DropTarget::Playlist { after: Some(_), .. }))
            .collect();
        assert_eq!(rows.len(), 3, "{:?}", state.file_drag.places);
        // With a playlist listed, a song dropped on nothing in particular lands in the listed playlist.
        let lands: Vec<&DropTarget> =
            state.file_drag.places.iter().filter(|place| place.songs_land).map(|place| &place.target).collect();
        assert_eq!(lands, [&DropTarget::Playlist { index: 0, after: None }]);
        let second = rows[1].hit.center();
        assert_eq!(landing(&state, Some(second)), Some(DropTarget::Playlist { index: 0, after: Some(1) }));
        // Below the last item: at the end.
        let end = pos2(second.x, rows[2].hit.max.y + 20.0);
        assert_eq!(landing(&state, Some(end)), Some(DropTarget::Playlist { index: 0, after: None }));
    }

    /// Whatever may be aimed at a playlist brings the chooser up; pictures alone are for the strip.
    #[test]
    fn songs_and_presentations_bring_the_playlists_up_and_pictures_alone_do_not() {
        for (files, up) in [
            (&["Harbour Lights.pro"][..], true),
            (&["Sermon.pptx"], true),
            (&["Notices.pdf"], true),
            (&["Sky.png", "Sermon.key"], true),
            (&["Sky.png", "Loop.mp4"], false),
        ] {
            let mut state = HomeState { drop_hover: true, ..HomeState::default() };
            files.iter().for_each(|file| state.file_drag.add(PathBuf::from(file)));
            assert!(!wants_chooser(&state), "{files:?}: the system doesn't say where the pointer is");
            state.file_drag.pointer = Some(pos2(1270.0, 790.0));
            assert_eq!(wants_chooser(&state), up, "{files:?}");
        }
    }

    /// The open playlist's row in the chooser lights up under the pointer as any other's does,
    /// for songs and presentations, and the place in its list where they go in lights up too. (The
    /// chooser comes by itself, above the list; opened by hand it is there without it.)
    #[test]
    fn the_open_playlists_row_lights_up_under_the_pointer_like_every_other() {
        let ctx = egui::Context::default();
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Lantern", "A light\n"))]);
        for (file, by_hand) in
            ["Harbour Lights.pro", "Sermon.pptx"].into_iter().flat_map(|file| [(file, false), (file, true)])
        {
            for chosen in [None, Some(0)] {
                let mut state = HomeState { playlist_open: true, chooser_open: by_hand, ..HomeState::default() };
                state.services.add_service();
                for name in ["Welcome", "Notices"] {
                    state.services.add(crate::service::Item::Header { name: name.to_owned() });
                }
                state.services.chosen = chosen;
                state.drop_hover = true;
                state.file_drag.add(PathBuf::from(file));
                state.file_drag.pointer = Some(pos2(1270.0, 790.0));
                frame(&ctx, &show, &mut state);
                let open = state.services.front_at();
                for index in 0..2 {
                    let target = DropTarget::Playlist { index, after: None };
                    let row = state.file_drag.places.iter().find(|place| place.target == target && !place.songs_land);
                    let row = row.expect("each playlist has its row").hit;
                    state.file_drag.pointer = Some(row.center());
                    frame(&ctx, &show, &mut state);
                    let lights = lit(&state);
                    assert!(lights.iter().any(|place| place.outline == row), "{file}, playlist {index}: {lights:?}");
                    // Only the open one can have a list in view to show the place in.
                    let list = index == open && !by_hand;
                    assert_eq!(lights.len(), if list { 2 } else { 1 }, "{file}, playlist {index}");
                }
            }
        }
    }

    #[test]
    fn several_presentations_dropped_at_a_position_land_in_drop_order() {
        let names = ["First.pptx", "Second.pdf", "Third.pptx"];
        let files: Vec<(PathBuf, Kind)> = names.iter().map(|name| (PathBuf::from(name), Kind::Slides)).collect();
        let target = DropTarget::Playlist { index: 0, after: Some(0) };
        let routed = route(&files, Some(&target));
        assert_eq!(routed.slides, names.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(routed.slides_to, Some(target));

        let titles_in = |services: &Services| -> Vec<String> {
            services.front().items.iter().map(|item| item.title().to_owned()).collect()
        };

        // Whether they finish in drop order, reverse order, or mixed order (as PDFs and asked
        // presentation files do), they always land in the dropped order after the drop position.
        for arrival in [[0, 1, 2], [2, 1, 0], [1, 2, 0], [2, 0, 1]] {
            let mut services = Services::default();
            services.list[0].items =
                vec![Item::Header { name: "Welcome".to_owned() }, Item::Header { name: "Sending".to_owned() }];
            let spot = PlaylistSpot { index: 0, name: services.list[0].name.clone(), after: Some(0), drop: None };
            let mut drops = DeckDrops::default();
            let spots = drops.assign(&spot, routed.slides.len());
            for order in arrival {
                let title = routed.slides[order].file_stem().unwrap().to_string_lossy().into_owned();
                let item = Item::song(format!("deck-{order}"), title);
                assert_eq!(
                    drops.place(&mut services, &spots[order], item).map(|placed| placed.name),
                    Some(spot.name.clone())
                );
            }
            assert_eq!(titles_in(&services), ["Welcome", "First", "Second", "Third", "Sending"], "{arrival:?}");
            drops.keep([]);
            assert!(drops.batches.is_empty());
        }

        // If one file in the middle fails to import, the rest still land in order.
        let mut services = Services::default();
        services.list[0].items =
            vec![Item::Header { name: "Welcome".to_owned() }, Item::Header { name: "Sending".to_owned() }];
        let spot = PlaylistSpot { index: 0, name: services.list[0].name.clone(), after: Some(0), drop: None };
        let mut drops = DeckDrops::default();
        let spots = drops.assign(&spot, 3);
        drops.place(&mut services, &spots[0], Item::song("deck-0", "First"));
        drops.place(&mut services, &spots[2], Item::song("deck-2", "Third"));
        assert_eq!(titles_in(&services), ["Welcome", "First", "Third", "Sending"]);
    }

    #[test]
    fn several_presentations_dropped_at_the_end_land_in_drop_order() {
        let names = ["First.pptx", "Second.pdf", "Third.pptx"];
        let files: Vec<(PathBuf, Kind)> = names.iter().map(|name| (PathBuf::from(name), Kind::Slides)).collect();
        let target = DropTarget::Playlist { index: 0, after: None };
        let routed = route(&files, Some(&target));
        assert_eq!(routed.slides, names.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(routed.slides_to, Some(target));

        let titles_of = |services: &Services, playlist: usize| -> Vec<String> {
            services.list[playlist].items.iter().map(|item| item.title().to_owned()).collect()
        };

        for arrival in [[0, 1, 2], [2, 1, 0], [2, 0, 1]] {
            let mut services = Services::default();
            services.list[0].items =
                vec![Item::Header { name: "Welcome".to_owned() }, Item::Header { name: "Sending".to_owned() }];
            let spot = PlaylistSpot { index: 0, name: services.list[0].name.clone(), after: None, drop: None };
            let mut drops = DeckDrops::default();
            let spots = drops.assign(&spot, routed.slides.len());
            for order in arrival {
                let title = routed.slides[order].file_stem().unwrap().to_string_lossy().into_owned();
                let item = Item::song(format!("deck-{order}"), title);
                assert_eq!(
                    drops.place(&mut services, &spots[order], item).map(|placed| placed.name),
                    Some(spot.name.clone())
                );
            }
            assert_eq!(titles_of(&services, 0), ["Welcome", "Sending", "First", "Second", "Third"], "{arrival:?}");
        }

        // Also into an empty playlist and a playlist not currently in front.
        let mut services = Services::default();
        services.list.push(crate::service::Service {
            name: "Evening".to_owned(),
            items: vec![Item::Header { name: "Intro".to_owned() }],
            uids: Default::default(),
            origin: None,
        });
        let mut drops = DeckDrops::default();
        let front_spot = PlaylistSpot { index: 0, name: services.list[0].name.clone(), after: None, drop: None };
        let front_spots = drops.assign(&front_spot, 3);
        for order in [2, 0, 1] {
            let title = routed.slides[order].file_stem().unwrap().to_string_lossy().into_owned();
            drops.place(&mut services, &front_spots[order], Item::song(format!("front-{order}"), title));
        }
        assert_eq!(titles_of(&services, 0), ["First", "Second", "Third"]);
        let chosen_before = services.chosen;
        let back_spot = PlaylistSpot { index: 1, name: "Evening".to_owned(), after: None, drop: None };
        let back_spots = drops.assign(&back_spot, 3);
        for order in [2, 0, 1] {
            let title = routed.slides[order].file_stem().unwrap().to_string_lossy().into_owned();
            drops.place(&mut services, &back_spots[order], Item::song(format!("back-{order}"), title));
        }
        assert_eq!(titles_of(&services, 1), ["Intro", "First", "Second", "Third"]);
        assert_eq!(services.chosen, chosen_before);
    }

    /// Presentations dropped together onto a playlist that has a song of the same key already (a
    /// song in the playlist twice): each lands after the one dropped before it, found by the item
    /// it became, not by its song's first copy higher up.
    #[test]
    fn presentations_dropped_together_follow_each_other_past_another_copy_of_their_song() {
        let mut services = Services::default();
        services.list[0].items = vec![
            Item::song("deck-same", "Same"),
            Item::Header { name: "Welcome".to_owned() },
            Item::Header { name: "Sending".to_owned() },
        ];
        let spot = PlaylistSpot { index: 0, name: services.list[0].name.clone(), after: Some(1), drop: None };
        let mut drops = DeckDrops::default();
        let spots = drops.assign(&spot, 2);
        let first = drops.place(&mut services, &spots[0], Item::song("deck-same", "Same")).expect("placed");
        assert_eq!((first.playlist, first.at), (0, 2));
        let second = drops.place(&mut services, &spots[1], Item::song("deck-other", "Other")).expect("placed");
        assert_eq!(second.at, 3, "after the one dropped before it, not after the copy at the top");
        let titles: Vec<&str> = services.front().items.iter().map(Item::title).collect();
        assert_eq!(titles, ["Same", "Welcome", "Same", "Other", "Sending"]);
    }
}
