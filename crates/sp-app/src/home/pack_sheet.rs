//! A song pack's two windows, in Choose a Backdrop's look (the page dimmed behind).
//!
//! **Take to Another Computer**, from a playlist's menu, Export… of a song or of several, and File ›
//! Export Songs…: what the file will hold in a line, what it can't hold (fonts, messages, Bibles), whether
//! the videos go in it, and Save to a File… (Return). Choose Songs… makes it larger: every song with a
//! tick, and its words.
//!
//! **Bring In**, as soon as a pack's own list is read: how many songs, pictures and videos it has, what is
//! different here, what makes the service look wrong here, and Bring It In (Return). The pack is opened
//! and compared behind it, and Bring It In works meanwhile: both are kept of what is different. Choose
//! Songs… makes the same window larger: every song in Find's own rows, with a tick, how it stands to the
//! library, and its words when it is pressed; one that is different slide by slide beside the one here,
//! with what is to come of it. Leaving a song out and keeping the church's are one thing: the song from
//! home doesn't come. Closing the window any other way brings in nothing, and stops the opening.
//! **What Came In** (See Songs in the notice that songs are in) is the same list with nothing to choose:
//! the songs of an import, by its report, with their words.
//!
//! It opens by itself only when nothing has been on the screens for ten minutes, no field has the
//! keyboard and no other window is open: otherwise the pack waits in the notices, whose Choose Songs…
//! opens it, so that it never comes between the operator and the show.
//!
//! The app does what was answered (`App::answer_packs`); the windows only take the answer. What
//! they say was worked out as they were opened: nothing here reads a file.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use egui::{Align, Align2, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sp_model::Uuid;

use super::HomeState;
use super::settings::find_card::{RowPress, SONG_ROW as LIST_ROW, song_rows, song_to_look_at};
use super::settings::parts;
use crate::find_songs::Choosing;
use crate::i18n::{count, t, tf, tn};
use crate::import_report::{Back, Report, Stayed};
use crate::kit;
use crate::live_tabs::fitted;
use crate::on_screen::LastUp;
use crate::pack::{Contents, Export, Opened, PlaylistFile, Same};
use crate::pack_look::{Found, Look, SLIDES_BESIDE, SlideBeside, SongLook, words_on};
use crate::quick_help::Hint;
use crate::studio::{
    CARE, Flat, LINE, TEXT, TEXT_DIM, TEXT_FAINT, fixed_semibold, flat_button, flat_button_width, semibold,
    spaced_within,
};

/// The room inside a window's frame (`kit::sheet_frame` adds 18 each side): a small one that asks, and the
/// one with the list of songs.
const SMALL: f32 = 470.0;
const WIDE: f32 = 930.0;
/// What the frame adds above and under.
const FRAME: f32 = 30.0;
const TITLE_ROW: f32 = 30.0;
/// The lines of a small window.
const LINE_ROW: f32 = 22.0;
/// What is told: as tall as it needs, and past this it scrolls by itself. Less in a low window.
const TOLD: f32 = 132.0;
const TOLD_LOW: f32 = 58.0;
/// The list of songs, and what is beside it: as tall as the window has room for, up to this.
const LIST: f32 = 440.0;
const LIST_WIDE: f32 = 330.0;
/// With more songs than this there is a field to look for a title.
const FEW: usize = 12;
/// The least there is of the operator's window above and under one of these.
const EDGE: f32 = 4.0;
/// How far above the middle a window stands, where there is room.
const ABOVE_MIDDLE: f32 = 20.0;
const SONG_ROW: f32 = 30.0;
const COLUMN_HEAD: f32 = 20.0;
const BETWEEN: f32 = 10.0;
/// A key: this tall, and at least this wide.
const KEY: egui::Vec2 = vec2(96.0, 32.0);
/// How tall the two keys at the foot are, as in the app's other windows.
const FOOT_KEY: f32 = 30.0;

/// A song pack that waits for an answer, opened already or still being opened.
pub(crate) struct Bringing {
    /// `None` while a thread opens it, or compares it again.
    pub(crate) opened: Option<Box<Opened>>,
    pub(crate) look: Look,
    /// It has been opened and compared: until then `look` is what its own list says.
    pub(crate) whole: bool,
    /// Set when it is closed, for the thread that opens it.
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) library: Option<Uuid>,
    pub(crate) job: u64,
    /// What was chosen for the songs, where it isn't that they come in (beside the one here, if one is
    /// different): `Skip` for one left out.
    pub(crate) picked: HashMap<Uuid, Same>,
    /// Bring It In (true), or closed any other way.
    pub(crate) answer: Option<bool>,
    /// The answer has been taken (`App::answer_packs`).
    pub(crate) heard: bool,
    /// Its window is open; otherwise it waits in the notices.
    pub(crate) open: bool,
    /// Its window was asked for (Choose Songs…), and opens as soon as it may.
    wanted: bool,
    /// The window has the list of its songs.
    pub(crate) choosing: bool,
    /// What there is to tell wasn't in a window: it is told once the pack is in.
    pub(crate) tells: bool,
    told: Vec<String>,
    /// What is looked for in the list, and the songs it shows.
    list: Choosing,
    /// The song pressed in it, and the words of the one shown.
    pressed: Option<Uuid>,
    words: Option<(Uuid, Vec<SlideBeside>)>,
    /// The one whose first change was scrolled to.
    seen: Option<Uuid>,
}

impl Bringing {
    pub(crate) fn new(opened: Opened, look: Look, library: Option<Uuid>, job: u64) -> Bringing {
        Bringing {
            told: look.told_beside_the_list(),
            opened: Some(Box::new(opened)),
            look,
            whole: true,
            stop: Arc::default(),
            library,
            job,
            picked: HashMap::new(),
            answer: None,
            heard: false,
            open: false,
            wanted: false,
            choosing: false,
            tells: false,
            list: Choosing::default(),
            pressed: None,
            words: None,
            seen: None,
        }
    }

    /// A pack whose list has been read, and which is being opened (until `stop` is set).
    pub(crate) fn early(contents: Contents, library: Option<Uuid>, job: u64, stop: Arc<AtomicBool>) -> Bringing {
        let look = Look::listed(contents);
        Bringing { opened: None, whole: false, stop, ..Bringing::new(Opened::default(), look, library, job) }
    }

    /// The pack opened and compared; or compared again, as songs came in since it was. What was chosen
    /// for a song stays; both are kept of one that is different only now, and that is told if the window
    /// was answered. An answer given before it was known that part of it is damaged counts no more.
    pub(crate) fn looked_again(&mut self, opened: Box<Opened>, look: Look) {
        if self.answer == Some(true) && self.look.damaged.is_empty() && !look.damaged.is_empty() {
            (self.answer, self.heard) = (None, false);
        }
        self.told = look.told_beside_the_list();
        (self.opened, self.look, self.whole) = (Some(opened), look, true);
        let query = std::mem::take(&mut self.list.query);
        self.list = Choosing::default();
        self.list.query = query;
        (self.words, self.seen) = (None, None);
        self.tells |= self.answer == Some(true);
    }

    /// Whether the song at this place in the list comes in; `None` where there is nothing to choose, as
    /// the library has it already.
    fn comes(&self, at: usize) -> Option<bool> {
        let song = self.look.songs.get(at)?;
        match song.found {
            Found::Same(_) | Found::Unreadable => None,
            Found::New | Found::Differs(_) | Found::NotYet => Some(self.picked.get(&song.id) != Some(&Same::Skip)),
        }
    }

    /// Takes the song at this place in, or leaves it out.
    fn take(&mut self, at: usize, comes: bool) {
        if self.comes(at) == Some(!comes) {
            let id = self.look.songs[at].id;
            if comes {
                self.picked.remove(&id);
            } else {
                self.picked.insert(id, Same::Skip);
            }
        }
    }

    /// The song shown beside the list: the one pressed, else the first that is different here, else the
    /// first.
    fn shown_beside(&self) -> Option<usize> {
        let songs = &self.look.songs;
        let pressed = self.pressed.and_then(|id| songs.iter().position(|song| song.id == id));
        let different = || songs.iter().position(|song| matches!(song.found, Found::Differs(_)));
        pressed.or_else(different).or_else(|| (!songs.is_empty()).then_some(0))
    }

    /// What its playlist loses by the new songs left out, in a line.
    fn loses(&self) -> Option<String> {
        let playlist = self.opened.as_ref()?.playlist.as_ref()?;
        // (Asked at each drawing: gone through once, however many there are.)
        let left_out = |song: &&SongLook| song.found == Found::New && self.picked.get(&song.id) == Some(&Same::Skip);
        let out: HashSet<Uuid> = self.look.songs.iter().filter(left_out).map(|song| song.id).collect();
        playlist_loses(playlist, |id| out.contains(&id))
    }

    /// Whether what there is to tell beside the list of its songs wasn't in a window as it was answered:
    /// the small one has only how many there are, and what is missing.
    pub(crate) fn is_untold(&self) -> bool {
        self.tells || !self.choosing || self.wanted
    }

    /// Whether what was answered can be done now, with the library as `stands` says
    /// (`App::library_stands`). A pack comes in only as it was compared with the library as it is.
    pub(crate) fn is_settled(&self, stands: Option<u64>) -> bool {
        match self.answer {
            None => false,
            Some(false) => true,
            Some(true) => self.opened.is_some() && stands == Some(self.look.stood),
        }
    }

    /// A pack's window open, with this many songs that are different here, each of twenty slides
    /// (for tests).
    #[cfg(test)]
    pub(crate) fn sample(songs: usize) -> Bringing {
        let mut look = Look { file: "Sunday.sppack".to_owned(), ..Look::default() };
        for n in 0..songs {
            let id = Uuid::new_v4();
            let differs =
                crate::pack_look::Differs { with: id, by_title: false, kept_as: format!("Song {n} (from home)") };
            let found = Found::Differs(differs);
            look.songs.push(crate::pack_look::SongLook { id, title: format!("Song {n}"), found });
            let slide = |at: usize| SlideBeside {
                home: Some(format!("Line {at} from home\nand another")),
                here: Some(format!("Line {at}")),
                same: at < 12,
            };
            look.beside.insert(id, (0..20).map(slide).collect());
        }
        Bringing { open: true, ..Bringing::new(Opened::default(), look, None, 1) }
    }

    /// The window's title.
    fn title(&self) -> String {
        let name = self.look.playlist.as_ref().unwrap_or(&self.look.file);
        tf("pack.in.title", "Bring In {name}", &[("name", name)])
    }
}

/// The songs of an import, to look at once they are in (See Songs in its notice).
pub(crate) struct SongsIn {
    told: Vec<String>,
    songs: Vec<SongIn>,
    list: Choosing,
    /// The song shown beside the list, by its place, and its words.
    shown: usize,
    words: Option<(usize, Vec<SlideBeside>)>,
}

struct SongIn {
    title: String,
    /// What there is to say of it, if anything, and whether it needs a look.
    note: String,
    care: bool,
    /// As it is in the library now, if it still is.
    song: Option<Arc<sp_model::Presentation>>,
}

impl SongsIn {
    /// What the report says came in, with the songs that are in the library (`here`, by their ids).
    pub(crate) fn of(report: &Report, here: &HashMap<Uuid, Arc<sp_model::Presentation>>) -> SongsIn {
        let taken: HashSet<Uuid> = report.back.iter().flat_map(|back| back.taken.iter().copied()).collect();
        let stays: HashMap<Uuid, String> =
            report.back.iter().flat_map(|back| &back.stayed).map(|song| (song.id, song.why.words())).collect();
        let song = |id: Uuid, title: &str, look: Vec<String>, over: bool| {
            let (note, care) = if let Some(why) = stays.get(&id) {
                (tf("import.see.stays", "Stays: {why}", &[("why", why)]), true)
            } else if taken.contains(&id) {
                (t("import.see.taken", "Taken back").to_owned(), false)
            } else if !here.contains_key(&id) {
                (t("import.see.deleted", "Deleted since").to_owned(), false)
            } else if !look.is_empty() {
                (look.join("; "), true)
            } else {
                (if over { t("import.see.replaced", "Replaced the one here") } else { "" }.to_owned(), false)
            };
            let title = crate::load::song_pair::title_words(title);
            SongIn { title, note, care, song: here.get(&id).cloned() }
        };
        let came = report.songs.iter().map(|came| song(came.id, &came.title, came.to_look_at(), false));
        let over = report.replaced.iter().map(|(id, title)| song(*id, title, Vec::new(), true));
        SongsIn {
            // (The songs and what is to be said of each are in the list.)
            told: std::iter::once(report.line()).chain(report.said.iter().cloned()).collect(),
            songs: came.chain(over).collect(),
            list: Choosing::default(),
            shown: 0,
            words: None,
        }
    }

    /// The songs of an import with no report, what was `said` of it, and which of them `stayed` as it was
    /// taken back.
    pub(crate) fn of_these(
        said: String,
        songs: &[(Uuid, String)],
        stayed: &[Stayed],
        here: &HashMap<Uuid, Arc<sp_model::Presentation>>,
    ) -> SongsIn {
        let to_check =
            |id: &Uuid| here.get(id).map_or(0, |song| song.slides().filter(|(_, slide)| slide.check.is_some()).count());
        let came = songs.iter().map(|(id, title)| crate::import_report::Came {
            id: *id,
            title: title.clone(),
            check: to_check(id),
            ..Default::default()
        });
        let back = Back { stayed: stayed.to_vec(), ..Back::default() };
        let report = Report { songs: came.collect(), back: Some(back), ..Report::default() };
        SongsIn { told: vec![said], ..SongsIn::of(&report, here) }
    }
}

/// A song pack about to be made.
pub(crate) struct Taking {
    pub(crate) export: Box<Export>,
    /// What the file is called at first.
    pub(crate) file: String,
    /// Whether the videos go in it.
    pub(crate) videos: bool,
    /// The songs left out of it.
    pub(crate) out: HashSet<Uuid>,
    /// Save to a File… (true), or closed any other way.
    pub(crate) answer: Option<bool>,
    /// The window has the list of its songs.
    pub(crate) choosing: bool,
    /// What there is to know of it, over the list; the first `wrong` of these in the small window too.
    told: Vec<String>,
    wrong: usize,
    /// What it holds in a line, with its videos and without them, and how large those are when there
    /// are any: asked of the disk once.
    holds: [String; 2],
    size: Option<String>,
    list: Choosing,
    /// The song shown beside the list, by its place, and its words.
    shown: usize,
    words: Option<(usize, Vec<SlideBeside>)>,
}

impl Taking {
    /// `lacks`: what doesn't go in and will be missed; `told`: what else there is to know.
    pub(crate) fn new(export: Export, file: String, lacks: Vec<String>, told: Option<String>) -> Taking {
        Taking {
            holds: [true, false].map(|videos| export.in_short(videos)),
            size: (!export.videos.is_empty()).then(|| crate::pack::size_words(export.video_bytes())),
            export: Box::new(export),
            file,
            videos: true,
            out: HashSet::new(),
            answer: None,
            choosing: false,
            wrong: lacks.len(),
            told: lacks.into_iter().chain(told).collect(),
            list: Choosing::default(),
            shown: 0,
            words: None,
        }
    }

    /// Whether there is anything to save: a playlist is, without its songs too.
    fn holds_any(&self) -> bool {
        self.export.playlist.is_some() || self.out.len() < self.export.songs.len()
    }

    /// What its playlist loses by the songs left out, in a line.
    fn loses(&self) -> Option<String> {
        playlist_loses(self.export.playlist.as_ref()?, |id| self.out.contains(&id))
    }
}

/// What a playlist loses by the songs left `out` of its pack, in a line.
fn playlist_loses(playlist: &PlaylistFile, out: impl Fn(Uuid) -> bool) -> Option<String> {
    let gone = |item: &&crate::service::Item| match item {
        crate::service::Item::Song { key, .. } => Uuid::parse_str(key).is_ok_and(&out),
        _ => false,
    };
    let many = playlist.items.iter().filter(gone).count() as u64;
    (many > 0)
        .then(|| tn("pack.choose.loses", many, "The playlist loses {n} song.", "The playlist loses {n} songs.", &[]))
}

impl HomeState {
    /// Whether another window is over the page: it keeps the front, and its Escape.
    fn other_window_open(&self) -> bool {
        self.new_song_sheet.is_some()
            || self.choosing_input.is_some()
            || self.backdrop_choosing.is_some()
            || self.move_offer.is_some()
            || self.question_open()
    }

    /// Whether a pack's window may open by itself. Not when something was on the screens `lately` (they
    /// are empty between two songs too), when a field or another control has the keyboard, nor when
    /// Settings, the editor or another window or menu is open: a window that comes by itself then
    /// would take the clicks and some of the keys from under the operator's hands. The pack waits in
    /// the notices.
    pub(crate) fn may_open_a_pack(&self, ctx: &egui::Context, lately: bool) -> bool {
        !lately
            && crate::enter_key_is_free(self, ctx)
            && !self.other_window_open()
            && !self.show_view_overlay_open()
            && self.version_sheet.is_none()
    }

    /// The place of the pack to go on with at `now`, if one is: [`HomeState::next_pack`], a window
    /// opening by itself only if it still may, by what was last on the screens (`last_up`).
    pub(crate) fn pack_to_go_on_with(&mut self, ctx: &egui::Context, last_up: &LastUp, now: Instant) -> Option<usize> {
        self.pack_offered = self.pack_offered && self.may_open_a_pack(ctx, last_up.lately(now));
        self.next_pack()
    }

    /// The pack with this job goes, and its question with it. False if it had gone already.
    pub(crate) fn let_pack_go(&mut self, job: u64) -> bool {
        let packs = self.packs_to_bring.len();
        self.packs_to_bring.retain(|pack| pack.job != job);
        self.notices.settle(crate::outside::Waiting::Pack(job));
        let went = self.packs_to_bring.len() < packs;
        // The window of the next may open by itself.
        self.pack_offered |= went;
        went
    }

    /// The place of the pack to go on with: one that is to come in, else the one whose window was asked
    /// for, else, when a window may open by itself (`pack_offered`), the first that waits.
    pub(crate) fn next_pack(&self) -> Option<usize> {
        let first = |which: &dyn Fn(&Bringing) -> bool| self.packs_to_bring.iter().position(which);
        first(&|pack| pack.answer == Some(true))
            .or_else(|| first(&|pack| pack.answer.is_none() && pack.wanted))
            .or_else(|| first(&|pack| pack.answer.is_none() && self.pack_offered))
    }

    /// Choose Songs…: the window of the pack with this job is to open, with its list, in place of another's. What the
    /// pack is called; `None` if it waits no more.
    pub(crate) fn want_pack(&mut self, job: u64) -> Option<String> {
        let waits = |pack: &&Bringing| pack.job == job && pack.answer.is_none();
        let name = self.packs_to_bring.iter().find(waits)?.look.file.clone();
        for pack in &mut self.packs_to_bring {
            pack.wanted = pack.job == job;
            pack.choosing |= pack.wanted;
        }
        Some(name)
    }

    /// Opens the window of the pack at this place, and shuts another's.
    pub(crate) fn open_pack_window(&mut self, at: usize) {
        self.pack_offered = false;
        if let Some(pack) = self.packs_to_bring.get(at) {
            self.notices.came_that_far(pack.job);
        }
        for (n, pack) in self.packs_to_bring.iter_mut().enumerate() {
            pack.open = n == at;
            pack.wanted &= n != at;
        }
    }

    /// The pack whose window is open.
    pub(crate) fn pack_looked_in(&mut self) -> Option<&mut Bringing> {
        self.packs_to_bring.iter_mut().find(|pack| pack.open)
    }
}

/// Where a window as tall as this stands from the middle.
fn offset(ui: &egui::Ui, tall: f32) -> egui::Vec2 {
    let over = (ui.ctx().content_rect().height() - tall - FRAME) / 2.0 - EDGE;
    vec2(0.0, -over.clamp(0.0, ABOVE_MIDDLE))
}

/// What was pressed at the foot of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Foot {
    Go,
    Choose,
    Cancel,
}

/// The answer the keyboard gives: Escape closes the window, Return is its main key, unless a field or a
/// key has the keyboard, or Return is held down.
fn typed(ui: &egui::Ui) -> Option<bool> {
    let fresh = |event: &egui::Event| match event {
        egui::Event::Key { key, pressed, repeat, modifiers, .. } => {
            *key == egui::Key::Enter && *pressed && !repeat && modifiers.is_none()
        }
        _ => false,
    };
    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        return Some(false);
    }
    let free = ui.ctx().memory(|memory| memory.focused().is_none());
    (free && ui.input(|input| input.events.iter().any(fresh))).then_some(true)
}

fn in_id() -> egui::Id {
    egui::Id::unique("Bring In a Song Pack")
}

fn out_id() -> egui::Id {
    egui::Id::unique("Take to Another Computer")
}

/// The window open, if one is: one at a time, the pack being made before those that came.
pub(crate) fn window(ui: &mut egui::Ui, state: &mut HomeState) {
    if state.other_window_open() {
        return;
    }
    let answered = if let Some(taking) = state.pack_to_take.as_mut() {
        taking.answer.is_none() && {
            take_window(ui, taking);
            taking.answer.is_some()
        }
    } else if let Some(songs) = state.songs_in.as_mut() {
        let closed = songs_in_window(ui, songs);
        if closed {
            state.songs_in = None;
        }
        closed
    } else if let Some(bringing) = state.pack_looked_in() {
        bringing.answer.is_none() && {
            bring_window(ui, bringing);
            bringing.answer.is_some()
        }
    } else {
        false
    };
    if answered {
        ui.ctx().request_repaint();
    }
}

fn take_window(ui: &egui::Ui, taking: &mut Taking) {
    let mut answer = typed(ui);
    let mut pressed = None;
    let title = t("pack.take.title", "Take to Another Computer");
    if taking.choosing {
        let room = ui.ctx().content_rect().height() - FRAME - 2.0 * EDGE;
        kit::sheet(ui.ctx(), out_id(), offset(ui, room.min(LIST + 180.0)), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.set_width(WIDE);
            let top = ui.cursor().min.y;
            if head(ui, title) {
                answer = Some(false);
            }
            ui.add_space(8.0);
            if !taking.told.is_empty() {
                sentences(ui, &taking.told, if room < 560.0 { TOLD_LOW } else { TOLD });
                ui.add_space(BETWEEN);
            }
            let videos = if taking.size.is_some() { SONG_ROW + 8.0 } else { 0.0 };
            let above = ui.cursor().min.y - top;
            choose_to_take(ui, taking, (room - above - videos - 12.0 - KEY.y - 2.0).min(LIST));
            if taking.size.is_some() {
                ui.add_space(8.0);
                videos_line(ui, taking);
            }
            ui.add_space(12.0);
            pressed = take_foot(ui, taking);
        });
    } else {
        kit::sheet(ui.ctx(), out_id(), offset(ui, 160.0), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.set_width(SMALL);
            if head(ui, title) {
                answer = Some(false);
            }
            ui.add_space(6.0);
            one_line(ui, &taking.holds[usize::from(!taking.videos)], 15.0, TEXT);
            for lacks in &taking.told[..taking.wrong] {
                one_line(ui, lacks, 13.0, CARE);
            }
            if taking.size.is_some() {
                ui.add_space(6.0);
                videos_line(ui, taking);
            }
            ui.add_space(12.0);
            pressed = take_foot(ui, taking);
        });
    }
    match pressed {
        Some(Foot::Choose) => {
            taking.choosing = true;
            ui.ctx().request_repaint();
        }
        Some(key) => answer = Some(key == Foot::Go),
        None => {}
    }
    // Return with nothing ticked saves nothing.
    taking.answer = answer.filter(|save| !save || taking.holds_any());
}

/// Whether the videos go in the file, with how large they are.
fn videos_line(ui: &mut egui::Ui, taking: &mut Taking) {
    let Some(size) = &taking.size else { return };
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), SONG_ROW), Sense::hover());
    let min = pos2(row.min.x, row.center().y - kit::ROCKER / 2.0);
    let wide = kit::off_on_width(ui);
    let (keys, chosen) = kit::off_on(ui, min, ui.scope_id().with("videos"), taking.videos);
    for key in keys {
        key.hint(t(
            "quickhelp.pack.videos",
            "Whether the videos go in the file. Left out, their slides show their words without them, unless the other computer has them.",
        ));
    }
    taking.videos = chosen.unwrap_or(taking.videos);
    let words = tf("pack.take.videos", "Put the videos in ({size})", &[("size", size)]);
    let at = pos2(min.x + wide + 12.0, row.center().y);
    ui.painter().text(at, Align2::LEFT_CENTER, words, FontId::proportional(13.0), TEXT);
}

/// Save to a File…, Choose Songs… while the window is small, and Cancel.
fn take_foot(ui: &mut egui::Ui, taking: &Taking) -> Option<Foot> {
    let save = t("pack.take.save", "Save to a File\u{2026}");
    let hint =
        t("quickhelp.pack.save", "Choose where the file goes: a stick, or a folder that reaches the other computer.");
    let choose = (!taking.choosing && !taking.export.songs.is_empty())
        .then(|| t("quickhelp.pack.take_choose", "See the songs, and choose which go in the file."));
    let cancel = t("quickhelp.pack.take_cancel", "Close this window. No file is made.");
    let said = taking.loses().filter(|_| taking.choosing).unwrap_or_default();
    foot(ui, &said, (save, hint, taking.holds_any()), choose, Some(cancel))
}

/// The songs of a pack to be made, `tall` in all, as [`choose`] has those of one that came.
fn choose_to_take(ui: &mut egui::Ui, taking: &mut Taking, mut tall: f32) {
    let songs = &taking.export.songs;
    let mut all = None;
    if songs.len() > 1 {
        let query = (songs.len() > FEW).then_some(&mut taking.list.query);
        let top = ui.cursor().min.y;
        all = list_head(ui, query, &ticked_words(songs.len() - taking.out.len(), songs.len()));
        tall -= ui.cursor().min.y - top;
    }
    let rows = taking.list.shown_of(songs.len(), |at| songs[at].title.to_lowercase()).to_vec();
    match all {
        Some(true) => rows.iter().for_each(|at| _ = taking.out.remove(&songs[*at].id)),
        Some(false) => taking.out.extend(rows.iter().map(|at| songs[*at].id)),
        None => {}
    }
    let (left, right) = list_and_beside(ui, tall);
    let press = song_list(ui, left, &rows, songs.is_empty(), |ui, at| {
        let song = &songs[at];
        let hint = t("quickhelp.pack.take_song", "Puts the song in the file while it is ticked.");
        let tick = Some((!taking.out.contains(&song.id), hint));
        let look = t("quickhelp.pack.look", "Shows its words beside the list.");
        song_to_look_at(ui, (&song.title, "", TEXT_FAINT), tick, at == taking.shown, look)
    });
    if let Some(song) = songs.get(taking.shown) {
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(right));
        song_title(ui, &song.title);
        if taking.words.as_ref().is_none_or(|(of, _)| *of != taking.shown) {
            taking.words = Some((taking.shown, words_of(song)));
        }
        let rows = taking.words.as_ref().map_or(&[][..], |(_, rows)| rows.as_slice());
        slides(ui, song.id, rows, false, tall - SONG_ROW, false);
    }
    match press {
        Some((at, RowPress::Tick)) => {
            let id = songs[at].id;
            if !taking.out.remove(&id) {
                taking.out.insert(id);
            }
        }
        Some((at, RowPress::Row)) => taking.shown = at,
        None => {}
    }
    if press.is_some() || all.is_some() {
        ui.ctx().request_repaint();
    }
}

fn ticked_words(ticked: usize, all: usize) -> String {
    tf("pack.choose.ticked", "{n} of {all} songs ticked", &[("n", &count(ticked as u64)), ("all", &count(all as u64))])
}

fn bring_window(ui: &egui::Ui, bringing: &mut Bringing) {
    let mut answer = typed(ui);
    let title = bringing.title();
    let mut pressed = None;
    if bringing.choosing {
        // All but the list and what is told over it.
        let room = ui.ctx().content_rect().height() - FRAME - 2.0 * EDGE;
        kit::sheet(ui.ctx(), in_id(), offset(ui, room.min(LIST + 180.0)), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.set_width(WIDE);
            let top = ui.cursor().min.y;
            if head(ui, &title) {
                answer = Some(false);
            }
            ui.add_space(8.0);
            if !bringing.told.is_empty() {
                sentences(ui, &bringing.told, if room < 560.0 { TOLD_LOW } else { TOLD });
                ui.add_space(BETWEEN);
            }
            let above = ui.cursor().min.y - top;
            choose(ui, bringing, (room - above - 12.0 - KEY.y - 2.0).min(LIST));
            ui.add_space(12.0);
            let said = bringing.loses().unwrap_or_default();
            pressed = bring_foot(ui, bringing, &said);
        });
    } else {
        kit::sheet(ui.ctx(), in_id(), offset(ui, 160.0), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.set_width(SMALL);
            if head(ui, &title) {
                answer = Some(false);
            }
            ui.add_space(6.0);
            one_line(ui, &bringing.look.counted(), 15.0, TEXT);
            // Their place is kept while the pack is compared, so no key moves from under the pointer.
            one_line(ui, &bringing.look.stands_told().unwrap_or_default(), 13.0, TEXT_DIM);
            one_line(ui, &bringing.look.wrong_told().unwrap_or_default(), 13.0, CARE);
            ui.add_space(12.0);
            pressed = bring_foot(ui, bringing, "");
        });
    }
    match pressed {
        Some(Foot::Choose) => {
            bringing.choosing = true;
            ui.ctx().request_repaint();
        }
        Some(key) => answer = Some(key == Foot::Go),
        None => {}
    }
    bringing.answer = answer;
}

fn seen_id() -> egui::Id {
    egui::Id::unique("What Came In")
}

/// The songs an import brought, with their words. True once it is closed.
fn songs_in_window(ui: &egui::Ui, songs: &mut SongsIn) -> bool {
    let mut closed = typed(ui).is_some();
    let room = ui.ctx().content_rect().height() - FRAME - 2.0 * EDGE;
    kit::sheet(ui.ctx(), seen_id(), offset(ui, room.min(LIST + 180.0)), |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.set_width(WIDE);
        let top = ui.cursor().min.y;
        closed |= head(ui, t("import.see.title", "What Came In"));
        ui.add_space(8.0);
        sentences(ui, &songs.told, if room < 560.0 { TOLD_LOW } else { TOLD });
        ui.add_space(BETWEEN);
        let mut tall = (room - (ui.cursor().min.y - top) - 12.0 - KEY.y - 2.0).min(LIST);
        if songs.songs.len() > FEW {
            let (line, _) = ui.allocate_exact_size(vec2(WIDE, 38.0), Sense::hover());
            title_field(ui, line.min, &mut songs.list.query);
            tall -= line.height();
        }
        let all = &songs.songs;
        let rows = songs.list.shown_of(all.len(), |at| all[at].title.to_lowercase()).to_vec();
        let (left, right) = list_and_beside(ui, tall);
        let hint = t("quickhelp.pack.look", "Shows its words beside the list.");
        let press = song_list(ui, left, &rows, all.is_empty(), |ui, at| {
            let song = &all[at];
            let ink = if song.care { CARE } else { TEXT_FAINT };
            song_to_look_at(ui, (&song.title, &song.note, ink), None, at == songs.shown, hint)
        });
        if let Some(song) = all.get(songs.shown) {
            let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(right));
            song_title(ui, &song.title);
            if let Some(whole) = &song.song {
                if songs.words.as_ref().is_none_or(|(of, _)| *of != songs.shown) {
                    songs.words = Some((songs.shown, words_of(whole)));
                }
                let rows = songs.words.as_ref().map_or(&[][..], |(_, rows)| rows.as_slice());
                slides(ui, whole.id, rows, false, tall - SONG_ROW, false);
            } else {
                one_line(ui, &song.note, 12.5, TEXT_FAINT);
            }
        }
        if let Some((at, _)) = press {
            songs.shown = at;
            ui.ctx().request_repaint();
        }
        ui.add_space(12.0);
        let close = (t("import.close", "Close"), t("quickhelp.sheet.close", "Close this window."), true);
        closed |= foot(ui, "", close, None, None).is_some();
    });
    closed
}

/// Room for a list of songs, `tall`, and for the one shown beside it.
fn list_and_beside(ui: &mut egui::Ui, tall: f32) -> (Rect, Rect) {
    let (body, _) = ui.allocate_exact_size(vec2(WIDE, tall), Sense::hover());
    let left = Rect::from_min_size(body.min, vec2(LIST_WIDE, tall));
    (left, Rect::from_min_max(pos2(left.max.x + 18.0, body.min.y), body.max))
}

/// The list of songs at `place`: `rows`, their places among all, each drawn by `draw`. What was pressed,
/// and in which.
fn song_list(
    ui: &mut egui::Ui,
    place: Rect,
    rows: &[usize],
    none: bool,
    draw: impl Fn(&mut egui::Ui, usize) -> Option<RowPress>,
) -> Option<(usize, RowPress)> {
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(place));
    if rows.is_empty() && !none {
        parts::note(ui, t("settings.find.none_match", "No title has these words."));
    }
    let mut press = None;
    song_rows(ui, "pack songs", LIST_ROW, place.height(), rows.len(), |ui, row| {
        press = draw(ui, rows[row]).map(|pressed| (rows[row], pressed)).or(press);
    });
    press
}

fn song_title(ui: &mut egui::Ui, title: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), SONG_ROW), Sense::hover());
    let line = spaced_within(ui, title, semibold(14.0), TEXT, 0.0, row.width());
    ui.painter().galley(pos2(row.min.x, row.center().y - line.size().y / 2.0), line, TEXT);
}

/// The words of a song's slides, to show beside a list.
fn words_of(song: &sp_model::Presentation) -> Vec<SlideBeside> {
    let slides = song.slides().take(SLIDES_BESIDE);
    slides.map(|(_, slide)| SlideBeside { home: Some(words_on(slide)), here: None, same: true }).collect()
}

/// Bring It In, Choose Songs… while the window is small, and Cancel.
fn bring_foot(ui: &mut egui::Ui, bringing: &Bringing, said: &str) -> Option<Foot> {
    let bring = if bringing.look.damaged.is_empty() {
        t("pack.in.bring", "Bring It In")
    } else {
        t("pack.in.bring_rest", "Bring In the Rest")
    };
    let hint = t(
        "quickhelp.pack.bring",
        "Put the songs, the playlist and what they show in your library. Nothing on the screens changes.",
    );
    let choose = (!bringing.choosing && !bringing.look.songs.is_empty())
        .then(|| t("quickhelp.pack.choose", "See the songs in it, and choose which come in."));
    let cancel = t("quickhelp.pack.cancel", "Close this window. Nothing comes in.");
    foot(ui, said, (bring, hint, true), choose, Some(cancel))
}

/// One line, cut short where it is too long, and whole under the pointer then.
fn one_line(ui: &mut egui::Ui, words: &str, size: f32, ink: egui::Color32) {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), LINE_ROW), Sense::hover());
    let line = spaced_within(ui, words, FontId::proportional(size), ink, 0.0, row.width());
    if line.elided {
        response.full_name(words);
    }
    ui.painter().galley(pos2(row.min.x, row.center().y - line.size().y / 2.0), line, ink);
}

/// The songs of a pack to choose from, `tall` in all: over them how many are ticked, Untick All and Tick
/// All, and with many a field to look for a title; the list; and the one shown beside it.
fn choose(ui: &mut egui::Ui, bringing: &mut Bringing, tall: f32) {
    let songs = bringing.look.songs.len();
    let can: Vec<usize> = (0..songs).filter(|at| bringing.comes(*at).is_some()).collect();
    let mut tall = tall;
    let mut all = None;
    if can.len() > 1 || songs > FEW {
        let ticked = can.iter().filter(|at| bringing.comes(**at) == Some(true)).count();
        let said = ticked_words(ticked, can.len());
        let query = (songs > FEW).then_some(&mut bringing.list.query);
        let top = ui.cursor().min.y;
        all = list_head(ui, query, &said);
        tall -= ui.cursor().min.y - top;
    }
    let titles = &bringing.look.songs;
    let rows = bringing.list.shown_of(songs, |at| titles[at].title.to_lowercase()).to_vec();
    if let Some(ticked) = all {
        rows.iter().for_each(|at| bringing.take(*at, ticked));
    }
    let shown = bringing.shown_beside();
    let (left, right) = list_and_beside(ui, tall);
    let press = song_list(ui, left, &rows, songs == 0, |ui, at| {
        let song = &bringing.look.songs[at];
        let (note, ink) = match song.found {
            Found::New => (t("pack.choose.new", "New"), TEXT_FAINT),
            Found::Same(_) => (t("settings.find.song.here", "Already here"), TEXT_FAINT),
            Found::Differs(_) => (t("pack.in.changed", "Different"), TEXT),
            Found::Unreadable => (t("pack.choose.stays", "Stays as it is here"), CARE),
            Found::NotYet => ("", TEXT_FAINT),
        };
        let hint = t("quickhelp.find.song", "Brings the song in while it is ticked.");
        let tick = bringing.comes(at).map(|comes| (comes, hint));
        let look = t("quickhelp.pack.look", "Shows its words beside the list.");
        song_to_look_at(ui, (&song.title, note, ink), tick, shown == Some(at), look)
    });
    if let Some(at) = shown {
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(right));
        beside_the_list(ui, bringing, at, tall);
    }
    match press {
        Some((at, RowPress::Tick)) => bringing.take(at, bringing.comes(at) == Some(false)),
        Some((at, RowPress::Row)) => bringing.pressed = Some(bringing.look.songs[at].id),
        None => {}
    }
    if press.is_some() || all.is_some() {
        ui.ctx().request_repaint();
    }
}

/// Over a list of songs: a field to look for a title, if there are many, `said`, Untick All and Tick All.
/// Whether every song shown is to be ticked or unticked, when a key said so.
fn list_head(ui: &mut egui::Ui, query: Option<&mut String>, said: &str) -> Option<bool> {
    let line = ui.cursor().min;
    let keys = [
        parts::Key::plain(t("settings.find.untick_all", "Untick All"))
            .hint(t("quickhelp.find.untick_all", "Leaves every song shown in the list out.")),
        parts::Key::plain(t("settings.find.tick_all", "Tick All"))
            .hint(t("quickhelp.pack.tick_all", "Ticks every song shown in the list.")),
    ];
    let clicked = parts::keys_line(ui, "pack songs keys", said, &keys);
    if let Some(query) = query {
        title_field(ui, line, query);
    }
    clicked.map(|key| key == 1)
}

/// The field that looks for a title, at the left of the line at `line`.
fn title_field(ui: &mut egui::Ui, line: egui::Pos2, query: &mut String) {
    let field = Rect::from_min_size(line, vec2(LIST_WIDE, 30.0));
    parts::field(ui, field, query, false, t("settings.find.search_songs", "Search the titles"))
        .hint(t("quickhelp.find.search_songs", "Shows only the songs whose titles have these words."));
}

/// The song at this place in the list, beside it: its words, or, of one that is different here, its slides
/// beside the ones here and what is to come of it.
fn beside_the_list(ui: &mut egui::Ui, bringing: &mut Bringing, at: usize, tall: f32) {
    let Some(song) = bringing.look.songs.get(at) else { return };
    let (id, title) = (song.id, song.title.clone());
    song_title(ui, &title);
    let rest = tall - SONG_ROW;
    if let Found::Differs(differs) = &song.found {
        let kept_as = crate::pack::shown(&differs.kept_as);
        different(ui, bringing, id, &kept_as, rest);
        return;
    }
    if bringing.words.as_ref().is_none_or(|(of, _)| *of != id) {
        let Some(opened) = &bringing.opened else {
            let words = t("pack.choose.opening", "Its words show here once the pack is open.");
            ui.add(egui::Label::new(egui::RichText::new(words).size(12.5).color(TEXT_FAINT)).wrap());
            return;
        };
        let song = opened.songs.iter().find(|song| song.id == id);
        bringing.words = Some((id, song.map(words_of).unwrap_or_default()));
    }
    let rows = bringing.words.as_ref().map_or(&[][..], |(_, rows)| rows.as_slice());
    slides(ui, id, rows, false, rest, false);
}

/// The title, cut short where it is long, and the close key. True once that was pressed.
fn head(ui: &mut egui::Ui, title: &str) -> bool {
    let wide = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(wide, TITLE_ROW), Sense::hover());
    let line = spaced_within(ui, &title.to_uppercase(), fixed_semibold(11.0), TEXT_DIM, 1.1, wide - 44.0);
    ui.painter().galley(pos2(row.min.x, row.center().y - line.size().y / 2.0), line, TEXT_DIM);
    let key = Rect::from_min_size(row.right_top() - vec2(24.0, 0.0), vec2(30.0, 30.0));
    let x = kit::sheet_close(ui, key, ui.scope_id().with("close"));
    x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("import.close", "Close")));
    x.hint(t("quickhelp.sheet.close", "Close this window.")).clicked()
}

/// A sentence to a line, scrolling by themselves past `tall`.
fn sentences(ui: &mut egui::Ui, all: &[String], tall: f32) {
    egui::ScrollArea::vertical().id_salt("pack told").max_height(tall).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 5.0);
        for one in all {
            ui.add(egui::Label::new(egui::RichText::new(one).size(13.0).color(TEXT)).wrap());
        }
    });
}

/// The keys at the foot, as in the app's other windows: at the right the one that goes on, which is the
/// main one, beside it Choose Songs… where there are songs to choose from, and Cancel, each with its hint.
/// `said` is at the left. The main one is gray unless it `can` be pressed.
fn foot(
    ui: &mut egui::Ui,
    said: &str,
    (go, hint, can): (&str, &str, bool),
    choose: Option<&str>,
    cancel: Option<&str>,
) -> Option<Foot> {
    let (foot, _) = ui.allocate_exact_size(vec2(ui.available_width(), KEY.y + 2.0), Sense::hover());
    let mut right = foot.max.x;
    let mut pressed = None;
    let mut key = |which: Foot, id: &str, words: &str, hint: &str| {
        let font = FontId::proportional(12.5);
        let look = if which == Foot::Go { Flat::Main } else { Flat::Plain };
        let wide = flat_button_width(ui, &[words], &font, 13.0);
        let rect = Rect::from_min_size(pos2(right - wide, foot.min.y), vec2(wide, FOOT_KEY));
        right = rect.min.x - 8.0;
        let response = flat_button(ui, rect, ui.scope_id().with(id), words, font, look, which != Foot::Go || can);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, which != Foot::Go || can, words));
        if response.hint(hint).clicked() {
            pressed = Some(which);
        }
    };
    key(Foot::Go, "go", go, hint);
    if let Some(hint) = choose {
        key(Foot::Choose, "choose", t("settings.find.choose_songs", "Choose Songs\u{2026}"), hint);
    }
    if let Some(hint) = cancel {
        key(Foot::Cancel, "cancel", t("dialogs.new_song.cancel", "Cancel"), hint);
    }
    let line = spaced_within(ui, said, FontId::proportional(12.5), TEXT_DIM, 0.0, right - 4.0 - foot.min.x);
    ui.painter().galley(pos2(foot.min.x, foot.min.y + (FOOT_KEY - line.size().y) / 2.0), line, TEXT_DIM);
    pressed
}

/// A key that ends at `right`, which then is where the next one ends.
fn key_left_of(ui: &egui::Ui, right: &mut f32, top: f32, id: &str, words: &str) -> egui::Response {
    let look = kit::CapsKey::sheet();
    let wide = kit::caps_key_width(ui, words, look).max(KEY.x);
    let rect = Rect::from_min_size(pos2(*right - wide, top), vec2(wide, KEY.y));
    *right = rect.min.x - 8.0;
    kit::caps_key(ui, rect, ui.scope_id().with(id), words, look)
}

/// A song that is different here, `tall` in all: its slides beside the ones here, and what is to come of it.
fn different(ui: &mut egui::Ui, bringing: &mut Bringing, id: Uuid, kept_as: &str, tall: f32) {
    let wide = ui.available_width();
    let rows = bringing.look.beside.get(&id).map_or(&[][..], Vec::as_slice);
    let to_change = bringing.seen != Some(id);
    bringing.seen = Some(id);
    slides(ui, id, rows, to_change, tall - 8.0 - kit::STRIP - 6.0 - KEY.y - 2.0, true);
    ui.add_space(8.0);
    let choices = [Same::KeepBoth, Same::Replace, Same::Skip];
    let words = [
        t("pack.in.keep_both", "Keep Both"),
        t("pack.in.use_home", "Use the One from Home"),
        t("pack.in.use_here", "Use the One at Church"),
    ];
    let hints = [
        t(
            "quickhelp.pack.keep_both",
            "The one from home comes in beside yours, and its playlist uses it. Yours stays.",
        ),
        t(
            "quickhelp.pack.use_home",
            "The one from home takes the place of the church's. A copy of the church's is kept first, in a folder of the library named \u{201c}Backup before replacing\u{201d} and the date.",
        ),
        t("quickhelp.pack.use_here", "Yours stays, and the playlist uses it. The one from home doesn't come in."),
    ];
    let picked = bringing.picked.get(&id).copied().unwrap_or(Same::KeepBoth);
    let chosen = choices.iter().position(|choice| *choice == picked).unwrap_or(0);
    let (bar, _) = ui.allocate_exact_size(vec2(wide, kit::STRIP), Sense::hover());
    let parts = kit::strip(ui, bar, ui.scope_id().with(("what comes of it", id)), &words, chosen);
    for ((part, choice), hint) in parts.into_iter().zip(choices).zip(hints) {
        if part.hint(hint).clicked() {
            bringing.picked.insert(id, choice);
        }
    }
    ui.add_space(6.0);
    let (row, _) = ui.allocate_exact_size(vec2(wide, KEY.y + 2.0), Sense::hover());
    let mut right = row.max.x;
    let differ = |song: &&crate::pack_look::SongLook| matches!(song.found, Found::Differs(_));
    let all: Vec<Uuid> = bringing.look.songs.iter().filter(differ).map(|song| song.id).collect();
    if all.len() > 1
        && key_left_of(ui, &mut right, row.min.y, "for all", t("pack.in.for_all", "Same for All"))
            .hint(t("quickhelp.pack.for_all", "Choose this for every song that is different here."))
            .clicked()
    {
        bringing.picked.extend(all.iter().map(|song| (*song, picked)));
    }
    let comes = match picked {
        Same::KeepBoth => tf("pack.in.comes_as", "Comes in as {name}.", &[("name", kept_as)]),
        Same::Replace => {
            t("pack.in.copied_first", "A copy of the church's song is kept in the library's folder first.").to_owned()
        }
        Same::Skip => t("pack.in.stays_out", "The one from home doesn't come in.").to_owned(),
    };
    // On a second row where one is too short for it: a language's words, or a system's letters, can be wider.
    let line = fitted(ui, &comes, FontId::proportional(12.5), TEXT_DIM, right - 4.0 - row.min.x, 2);
    ui.painter().galley(pos2(row.min.x, row.min.y + (KEY.y - line.size().y) / 2.0), line, TEXT_DIM);
}

/// A song's slides, in `tall`; `beside` those of the one here, the ones that aren't the same marked. With
/// `to_change`, the first of those is brought in sight.
fn slides(ui: &mut egui::Ui, id: Uuid, rows: &[SlideBeside], to_change: bool, tall: f32, beside: bool) {
    let inside = ui.available_width();
    let columns = if beside { 2.0 } else { 1.0 };
    let mut tall = tall;
    if beside {
        tall -= COLUMN_HEAD;
        let column = (inside - BETWEEN) / 2.0;
        let (heads, _) = ui.allocate_exact_size(vec2(inside, COLUMN_HEAD), Sense::hover());
        let names = [t("pack.in.from_home", "From Home"), t("pack.in.at_church", "At Church")];
        for (place, name) in names.into_iter().enumerate() {
            let left = heads.min.x + place as f32 * (column + BETWEEN);
            let line = spaced_within(ui, &name.to_uppercase(), fixed_semibold(10.5), TEXT_FAINT, 0.63, column);
            ui.painter().galley(pos2(left, heads.min.y), line, TEXT_FAINT);
        }
    }
    let (well, _) = ui.allocate_exact_size(vec2(inside, tall), Sense::hover());
    kit::sheet_well(ui.painter(), well, false);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(well.shrink(6.0)));
    let first = rows.iter().position(|row| !row.same);
    egui::ScrollArea::vertical().id_salt(("pack song", id)).auto_shrink([false, false]).show(&mut inside, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
        let wide = ui.available_width();
        let column = (wide - BETWEEN * (columns - 1.0)) / columns;
        let font = FontId::proportional(12.5);
        if beside && first.is_none() {
            let words = t("pack.in.same_slides", "The slides are the same. Its look or its details are different.");
            ui.add(egui::Label::new(egui::RichText::new(words).size(12.5).color(TEXT_DIM)).wrap());
        }
        for (place, row) in rows.iter().enumerate() {
            let ink = if row.same { TEXT_DIM } else { TEXT };
            let sides = [&row.home, &row.here].into_iter().take(columns as usize).map(|words| {
                let (words, ink) = match words.as_deref() {
                    None => (t("pack.in.no_slide", "(no slide)"), TEXT_FAINT),
                    Some("") => (t("pack.in.no_words", "(a slide with no words)"), TEXT_FAINT),
                    Some(words) => (words, ink),
                };
                (ui.painter().layout(words.to_owned(), font.clone(), ink, column - 16.0), ink)
            });
            let sides: Vec<_> = sides.collect();
            let mark = if row.same { 0.0 } else { 16.0 };
            let tall = sides.iter().map(|(words, _)| words.size().y).fold(0.0, f32::max) + 12.0 + mark;
            let (whole, _) = ui.allocate_exact_size(vec2(wide, tall), Sense::hover());
            if to_change && first == Some(place) {
                ui.scroll_to_rect(whole, Some(Align::Min));
            }
            if !ui.is_rect_visible(whole) {
                continue;
            }
            for (side, (words, ink)) in sides.into_iter().enumerate() {
                let left = whole.min.x + side as f32 * (column + BETWEEN);
                let cell = Rect::from_min_size(pos2(left, whole.min.y), vec2(column, tall));
                let line = if row.same { Stroke::new(1.0, LINE) } else { Stroke::new(1.5, TEXT_DIM) };
                ui.painter().rect_stroke(cell, 6.0, line, StrokeKind::Inside);
                if !row.same {
                    let changed = t("pack.in.changed", "Different").to_uppercase();
                    let changed = spaced_within(ui, &changed, fixed_semibold(9.5), TEXT_DIM, 0.6, column - 16.0);
                    ui.painter().galley(cell.min + vec2(8.0, 6.0), changed, TEXT_DIM);
                }
                ui.painter().galley(cell.min + vec2(8.0, 6.0 + mark), words, ink);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};
    use crate::pack_look::Here;
    use crate::whole_file::tests::TestDir;

    /// The smallest the operator's window goes.
    const SMALLEST: egui::Vec2 = vec2(1100.0, 700.0);
    /// A window on a small screen at a large scale.
    const LOW: egui::Vec2 = vec2(1054.0, 502.0);

    fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(text) => into.push((text.galley.text().to_owned(), text.visual_bounding_rect())),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
            _ => {}
        }
    }

    fn frame(ctx: &egui::Context, state: &mut HomeState, events: Vec<egui::Event>) -> Vec<(String, Rect)> {
        frame_in(ctx, state, SMALLEST, events)
    }

    fn frame_in(
        ctx: &egui::Context,
        state: &mut HomeState,
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> Vec<(String, Rect)> {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let output = ctx.run_ui(raw, |ui| window(ui, state));
        let mut words = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut words));
        output.drop_without_applying_deltas();
        words
    }

    fn settled(ctx: &egui::Context, state: &mut HomeState) -> Vec<(String, Rect)> {
        (0..3).map(|_| frame(ctx, state, Vec::new())).last().expect("three frames")
    }

    fn click(ctx: &egui::Context, state: &mut HomeState, words: &str) {
        let drawn = settled(ctx, state);
        let at =
            drawn.iter().find(|(said, _)| said == words).unwrap_or_else(|| panic!("{words}: {drawn:?}")).1.center();
        click_at(ctx, state, at);
    }

    fn click_at(ctx: &egui::Context, state: &mut HomeState, at: egui::Pos2) {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(ctx, state, vec![egui::Event::PointerMoved(at), press(true)]);
        frame(ctx, state, vec![press(false)]);
    }

    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        crate::studio::apply_style(&ctx);
        ctx
    }

    fn export() -> Export {
        let song = sp_model::parse_song_text("River Song", "Light rises over the bay\n");
        Export::plan(vec![song], &[], None, |_| None, &|_| None, |_| None)
    }

    fn opened(dir: &TestDir) -> Opened {
        let file = dir.0.join("Sunday.sppack");
        export().write(&file).unwrap();
        crate::pack::open(&file, &dir.0.join("opened")).unwrap()
    }

    fn asking(songs: usize) -> HomeState {
        let mut state = HomeState::default();
        state.packs_to_bring.push_back(Bringing { choosing: true, ..Bringing::sample(songs) });
        state
    }

    #[test]
    fn the_window_fits_the_smallest_window_with_one_song_and_with_five_hundred() {
        let sizes = [(1, SMALLEST), (500, SMALLEST), (1, LOW), (500, LOW)];
        for language in Language::ALL {
            with_language(language, || {
                for (songs, size) in sizes {
                    let mut state = asking(songs);
                    // As much to tell as there can be.
                    let told = "The font Montserrat is not on this computer, so its words are shown in another.";
                    state.packs_to_bring[0].told = vec![told.to_owned(); 12];
                    let ctx = ctx();
                    let frames = (0..3).map(|_| frame_in(&ctx, &mut state, size, Vec::new()));
                    let drawn = frames.last().expect("three frames");
                    let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
                    let title = state.packs_to_bring[0].title().to_uppercase();
                    let (_, at) = drawn.iter().find(|(said, _)| *said == title).unwrap_or_else(|| panic!("{title}"));
                    assert!(screen.contains_rect(*at), "{size:?}, {title}: {at:?}");
                    let mut keys = vec![t("pack.in.bring", "Bring It In"), t("dialogs.new_song.cancel", "Cancel")];
                    if songs > 1 {
                        keys.push(t("pack.in.for_all", "Same for All"));
                        keys.push(t("settings.find.untick_all", "Untick All"));
                    }
                    for key in keys {
                        let (_, at) = drawn
                            .iter()
                            .find(|(said, _)| *said == key || *said == key.to_uppercase())
                            .unwrap_or_else(|| panic!("{key}"));
                        assert!(screen.contains_rect(*at), "{size:?}, {songs} songs, {key}: {at:?}");
                    }
                }
            });
        }
    }

    /// What comes of the song shown stands beside Same for All, whole, in every language.
    #[test]
    fn what_comes_of_a_song_is_never_cut_short() {
        fn cut(shape: &egui::Shape) -> Vec<String> {
            match shape {
                egui::Shape::Text(text) if text.galley.elided => vec![text.galley.text().to_owned()],
                egui::Shape::Vec(shapes) => shapes.iter().flat_map(cut).collect(),
                _ => Vec::new(),
            }
        }
        for language in Language::ALL {
            with_language(language, || {
                for choice in [Same::KeepBoth, Same::Replace, Same::Skip] {
                    let mut state = asking(2);
                    let pack = &mut state.packs_to_bring[0];
                    pack.picked = pack.look.songs.iter().map(|song| (song.id, choice)).collect();
                    let ctx = ctx();
                    let mut frame = || {
                        let size = Rect::from_min_size(egui::Pos2::ZERO, SMALLEST);
                        let raw = egui::RawInput { screen_rect: Some(size), ..Default::default() };
                        let output = ctx.run_ui(raw, |ui| window(ui, &mut state));
                        let cut: Vec<String> = output.shapes.iter().flat_map(|clipped| cut(&clipped.shape)).collect();
                        output.drop_without_applying_deltas();
                        cut
                    };
                    frame();
                    assert_eq!(frame(), Vec::<String>::new(), "{language:?}, {choice:?}");
                }
            });
        }
    }

    #[test]
    fn both_are_kept_unless_another_is_pressed_and_cancel_and_escape_bring_in_nothing() {
        with_language(Language::English, || {
            let ctx = ctx();
            let mut state = asking(2);
            assert!(state.alert_open() && !state.question_open(), "the show's keys go on");
            let ids: Vec<Uuid> = state.packs_to_bring[0].look.songs.iter().map(|song| song.id).collect();
            click(&ctx, &mut state, "Song 1");
            click(&ctx, &mut state, "Use the One from Home");
            click(&ctx, &mut state, "Bring It In");
            let bringing = state.packs_to_bring.pop_front().unwrap();
            assert_eq!(bringing.answer, Some(true));
            let how = crate::pack_look::How::Each(bringing.look.choices(&bringing.picked));
            assert_eq!((how.of(ids[0]), how.of(ids[1])), (Same::KeepBoth, Same::Replace));
            // One choice for all of them.
            let mut state = asking(3);
            click(&ctx, &mut state, "Use the One at Church");
            click(&ctx, &mut state, "SAME FOR ALL");
            let picked = &state.packs_to_bring[0].picked;
            assert!(picked.len() == 3 && picked.values().all(|same| *same == Same::Skip), "{picked:?}");
            click(&ctx, &mut state, "Cancel");
            assert_eq!(state.packs_to_bring[0].answer, Some(false));
            let mut state = asking(1);
            settled(&ctx, &mut state);
            let escape = egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&ctx, &mut state, vec![escape]);
            assert_eq!(state.packs_to_bring[0].answer, Some(false));
        });
    }

    #[test]
    fn a_pack_opens_its_window_by_itself_only_with_nothing_on_the_screens() {
        with_language(Language::English, || {
            let ctx = ctx();
            let waiting = |job: u64| Bringing { open: false, job, ..Bringing::sample(1) };
            let title = |drawn: &[(String, Rect)]| drawn.iter().any(|(said, _)| said == "BRING IN SUNDAY.SPPACK");
            let mut state = HomeState::default();
            state.packs_to_bring.extend([waiting(1), waiting(2)]);
            state.pack_offered = state.may_open_a_pack(&ctx, true);
            assert_eq!(state.next_pack(), None);
            assert!(!title(&settled(&ctx, &mut state)), "it waits in the notices");
            // Choose Songs…, for the one asked for.
            assert_eq!(state.want_pack(3), None);
            assert_eq!(state.want_pack(2).as_deref(), Some("Sunday.sppack"));
            assert_eq!(state.next_pack(), Some(1));
            state.open_pack_window(1);
            assert!(title(&settled(&ctx, &mut state)));
            assert_eq!(state.pack_looked_in().map(|pack| pack.job), Some(2));
            assert_eq!(state.next_pack(), None, "opened once");
            // With nothing on the screens the first comes by itself, but never over another window.
            let mut state = HomeState::default();
            state.packs_to_bring.extend([waiting(1), waiting(2)]);
            state.choosing_input = Some(crate::video_inputs::Choosing { item: None });
            assert!(!state.may_open_a_pack(&ctx, false));
            state.choosing_input = None;
            // Nor over Settings, the editor, or a field being typed in.
            state.preferences_open = true;
            assert!(!state.may_open_a_pack(&ctx, false), "Settings is open");
            state.preferences_open = false;
            state.props_editor_open = true;
            assert!(!state.may_open_a_pack(&ctx, false), "the editor is open");
            state.props_editor_open = false;
            let field = egui::Id::unique("a field");
            ctx.memory_mut(|memory| memory.request_focus(field));
            assert!(!state.may_open_a_pack(&ctx, false), "a field has the keyboard");
            ctx.memory_mut(|memory| memory.surrender_focus(field));
            state.pack_offered = state.may_open_a_pack(&ctx, false);
            assert_eq!(state.next_pack(), Some(0));
            state.open_pack_window(0);
            assert_eq!(state.pack_looked_in().map(|pack| pack.job), Some(1));
        });
    }

    #[test]
    fn a_packs_window_comes_by_itself_ten_minutes_after_the_last_song_and_not_between_two() {
        let ctx = ctx();
        let began = Instant::now();
        let at = |minutes: u64| began + std::time::Duration::from_secs(minutes * 60);
        let mut last_up = LastUp::default();
        last_up.note(true, at(0));
        last_up.note(false, at(30));
        // The pack is opened between two songs: it waits in the notices, and nothing opens later.
        let waiting = |job: u64| Bringing { open: false, job, ..Bringing::sample(1) };
        let mut state = HomeState::default();
        state.packs_to_bring.push_back(waiting(1));
        state.pack_offered = true;
        assert_eq!(state.pack_to_go_on_with(&ctx, &last_up, at(31)), None);
        assert_eq!(state.pack_to_go_on_with(&ctx, &last_up, at(50)), None, "it was left to the notices");
        // One opened ten minutes after the last song opens its window.
        state.pack_offered = true;
        assert_eq!(state.pack_to_go_on_with(&ctx, &last_up, at(39)), None);
        state.pack_offered = true;
        assert_eq!(state.pack_to_go_on_with(&ctx, &last_up, at(40)), Some(0));
        // Choose Songs… opens it whatever is up.
        last_up.note(true, at(41));
        assert_eq!(state.pack_to_go_on_with(&ctx, &last_up, at(41)), None);
        assert!(state.want_pack(1).is_some());
        assert_eq!(state.pack_to_go_on_with(&ctx, &last_up, at(41)), Some(0));
    }

    #[test]
    fn a_pack_that_cant_be_compared_goes_and_the_next_one_goes_on() {
        let waiting = |job: u64| Bringing { open: false, job, ..Bringing::sample(1) };
        let mut state = HomeState::default();
        state.packs_to_bring.extend([waiting(1), waiting(2)]);
        // The first was answered, and is being compared: it is before all others, and can't be cancelled.
        state.packs_to_bring[0].answer = Some(true);
        state.packs_to_bring[0].opened = None;
        state.notices.ask_about_pack(1, "One".to_owned(), false);
        assert!(state.want_pack(2).is_some());
        assert_eq!(state.next_pack(), Some(0));
        assert!(state.let_pack_go(1) && !state.let_pack_go(1));
        assert!(!state.notices.asks_about(crate::outside::Waiting::Pack(1)));
        assert_eq!(state.next_pack().map(|at| state.packs_to_bring[at].job), Some(2));
    }

    #[test]
    fn a_pack_comes_in_only_as_it_was_compared_with_the_library_as_it_is() {
        with_language(Language::English, || {
            let mut pack = Bringing::sample(1);
            let kept = pack.look.songs[0].id;
            assert!(!pack.is_settled(Some(0)), "not answered");
            pack.picked.insert(kept, Same::Replace);
            pack.answer = Some(true);
            assert!(pack.is_settled(Some(0)));
            assert!(!pack.is_settled(None) && !pack.is_settled(Some(1)), "songs are coming in, or came");
            let opened = pack.opened.take().unwrap();
            assert!(!pack.is_settled(Some(0)), "it is being compared");
            // Another song of it is different now: both are kept of that one, and it is told.
            let mut look = pack.look.clone();
            look.songs.extend(Bringing::sample(1).look.songs);
            let new = look.songs[1].id;
            look.stood = 1;
            pack.looked_again(opened, look);
            assert!(pack.is_settled(Some(1)) && pack.tells);
            let how = crate::pack_look::How::Each(pack.look.choices(&pack.picked));
            assert_eq!((how.of(kept), how.of(new)), (Same::Replace, Same::KeepBoth));
            // Cancel needs nothing compared.
            pack.answer = Some(false);
            assert!(pack.is_settled(None));
        });
    }

    #[test]
    fn a_pack_with_nothing_different_asks_about_no_song() {
        with_language(Language::English, || {
            let dir = TestDir::new("sheet-new");
            let opened = opened(&dir);
            let look = Here::default().look(&opened);
            let mut state = HomeState::default();
            state.packs_to_bring.push_back(Bringing::new(opened, look, None, 1));
            state.open_pack_window(0);
            let ctx = ctx();
            let drawn = settled(&ctx, &mut state);
            let has = |words: &str| drawn.iter().any(|(said, _)| said == words);
            assert!(has("BRING IN SUNDAY.SPPACK") && has("1 song") && has("Bring It In"), "{drawn:?}");
            assert!(!has("River Song"), "nothing to read: {drawn:?}");
            click(&ctx, &mut state, "Choose Songs\u{2026}");
            let drawn = settled(&ctx, &mut state);
            let has = |words: &str| drawn.iter().any(|(said, _)| said == words);
            assert!(has("River Song") && has("New") && has("Light rises over the bay"), "{drawn:?}");
            assert!(!has("Keep Both") && !has("Choose Songs\u{2026}"), "{drawn:?}");
        });
    }

    /// What came in, by its report: every song with its words, a note where there is something to say, and
    /// nothing to choose. It fits, and Escape closes it.
    #[test]
    fn the_songs_that_came_in_are_listed_with_their_words() {
        for language in Language::ALL {
            with_language(language, || {
                let songs: Vec<_> = (0..20)
                    .map(|n| Arc::new(sp_model::parse_song_text(&format!("Song {n}"), &format!("Words of {n}\n"))))
                    .collect();
                let came = |song: &Arc<sp_model::Presentation>| crate::import_report::Came {
                    id: song.id,
                    title: song.title.clone(),
                    ..Default::default()
                };
                let mut report = Report { songs: songs.iter().map(came).collect(), ..Report::default() };
                report.said = vec!["Said of all of it.".to_owned()];
                let here = songs[1..].iter().map(|song| (song.id, song.clone())).collect();
                for size in [SMALLEST, LOW] {
                    let mut state = HomeState { songs_in: Some(SongsIn::of(&report, &here)), ..HomeState::default() };
                    let ctx = ctx();
                    let drawn = (0..3).map(|_| frame_in(&ctx, &mut state, size, Vec::new())).last().unwrap();
                    let close = t("import.close", "Close");
                    for words in [close, "Song 1", "Said of all of it.", t("import.see.deleted", "Deleted since")] {
                        let at = drawn.iter().find(|(said, _)| said == words);
                        let at = at.unwrap_or_else(|| panic!("{language:?}, {size:?}, {words}: {drawn:?}")).1;
                        assert!(Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(at), "{words}: {at:?}");
                    }
                }
                let ctx = ctx();
                let mut state = HomeState { songs_in: Some(SongsIn::of(&report, &here)), ..HomeState::default() };
                assert!(state.pack_sheet_open());
                click(&ctx, &mut state, "Song 1");
                let drawn = settled(&ctx, &mut state);
                assert!(drawn.iter().any(|(said, _)| said == "Words of 1"), "{drawn:?}");
                assert!(!drawn.iter().any(|(said, _)| said == t("pack.in.bring", "Bring It In")), "{drawn:?}");
                let escape = egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                };
                frame(&ctx, &mut state, vec![escape]);
                assert!(state.songs_in.is_none());
            });
        }
    }

    /// The small window is whole in every language, with nothing cut short but names.
    #[test]
    fn the_small_window_fits_with_its_keys_in_every_language() {
        for language in Language::ALL {
            with_language(language, || {
                for size in [SMALLEST, LOW] {
                    let mut state = HomeState::default();
                    let mut pack = Bringing::sample(23);
                    (pack.look.pictures, pack.look.video_files) = (12, 5);
                    pack.look.fonts = vec!["Montserrat".to_owned()];
                    let lines =
                        [pack.look.counted(), pack.look.stands_told().unwrap(), pack.look.wrong_told().unwrap()];
                    state.packs_to_bring.push_back(pack);
                    let ctx = ctx();
                    let drawn = (0..3).map(|_| frame_in(&ctx, &mut state, size, Vec::new())).last().unwrap();
                    let middle = size.x / 2.0;
                    let room =
                        Rect::from_x_y_ranges(middle - SMALL / 2.0 - 1.0..=middle + SMALL / 2.0 + 1.0, 0.0..=size.y);
                    let keys = [
                        t("pack.in.bring", "Bring It In"),
                        t("settings.find.choose_songs", "Choose Songs\u{2026}"),
                        t("dialogs.new_song.cancel", "Cancel"),
                    ];
                    for words in lines.iter().map(String::as_str).chain(keys) {
                        let (_, at) = drawn
                            .iter()
                            .find(|(said, _)| said == words)
                            .unwrap_or_else(|| panic!("{words}: {drawn:?}"));
                        assert!(room.contains_rect(*at), "{language:?}, {size:?}, {words}: {at:?}");
                    }
                }
            });
        }
    }

    #[test]
    fn a_pack_still_being_opened_can_be_brought_in_and_both_are_kept() {
        with_language(Language::English, || {
            let whole = Bringing::sample(2);
            let songs = whole.look.songs.iter().map(|song| (song.id, song.title.clone())).collect();
            let contents = Contents { name: "Sunday.sppack".to_owned(), songs, videos: 1, ..Contents::default() };
            let early = || Bringing { open: true, ..Bringing::early(contents.clone(), None, 1, Arc::default()) };
            let ctx = ctx();
            let mut state = HomeState::default();
            state.packs_to_bring.push_back(early());
            let drawn = settled(&ctx, &mut state);
            assert!(drawn.iter().any(|(said, _)| said == "2 songs, 1 video"), "{drawn:?}");
            click(&ctx, &mut state, "Bring It In");
            let mut pack = state.packs_to_bring.pop_front().unwrap();
            assert!(pack.answer == Some(true) && !pack.is_settled(Some(0)), "it waits until it is open");
            pack.looked_again(Box::default(), whole.look.clone());
            assert!(pack.is_settled(Some(0)) && pack.tells);
            // Whole as it was answered: the small window has less to say than there is; its list has all.
            let mut pack = Bringing::sample(2);
            assert!(!pack.tells && pack.is_untold());
            pack.choosing = true;
            assert!(!pack.is_untold());
            pack.wanted = true;
            assert!(pack.is_untold(), "asked for, and not open yet");
            let mut pack = early();
            pack.answer = Some(true);
            pack.looked_again(Box::default(), whole.look.clone());
            let how = crate::pack_look::How::Each(pack.look.choices(&pack.picked));
            assert!(whole.look.songs.iter().all(|song| how.of(song.id) == Same::KeepBoth));
            // Part of it proves damaged: that is asked, once.
            let damaged = Look { damaged: vec!["\u{201c}Countdown\u{201d} (damaged)".to_owned()], ..whole.look };
            let mut pack = early();
            pack.answer = Some(true);
            pack.looked_again(Box::default(), damaged.clone());
            assert_eq!(pack.answer, None);
            pack.answer = Some(true);
            pack.looked_again(Box::default(), damaged);
            assert_eq!(pack.answer, Some(true));
        });
    }

    #[test]
    fn a_song_unticked_stays_out_and_its_playlist_says_so() {
        with_language(Language::English, || {
            let ctx = ctx();
            let mut state = asking(1);
            let new = Uuid::new_v4();
            let pack = &mut state.packs_to_bring[0];
            let different = pack.look.songs[0].id;
            pack.look.songs.push(crate::pack_look::SongLook { id: new, title: "Dawn".to_owned(), found: Found::New });
            let song =
                |id: Uuid| crate::service::Item::Song { key: id.to_string(), title: String::new(), show_with: None };
            let items = vec![song(new), song(different)];
            let playlist = crate::pack::PlaylistFile { name: "Sunday".to_owned(), items };
            pack.opened = Some(Box::new(Opened { playlist: Some(playlist), ..Opened::default() }));
            let drawn = settled(&ctx, &mut state);
            assert!(drawn.iter().any(|(said, _)| said == "2 of 2 songs ticked"), "{drawn:?}");
            let tick = |state: &mut HomeState, title: &str| {
                let drawn = settled(&ctx, state);
                let at =
                    drawn.iter().find(|(said, _)| said == title).expect("its row").1.left_center() - vec2(20.0, 0.0);
                click_at(&ctx, state, at);
            };
            tick(&mut state, "Dawn");
            let drawn = settled(&ctx, &mut state);
            assert!(drawn.iter().any(|(said, _)| said == "The playlist loses 1 song."), "{drawn:?}");
            // The church's stays, and the playlist uses it: nothing is lost.
            tick(&mut state, "Song 0");
            let drawn = settled(&ctx, &mut state);
            assert!(drawn.iter().any(|(said, _)| said == "0 of 2 songs ticked"), "{drawn:?}");
            assert!(drawn.iter().any(|(said, _)| said == "The playlist loses 1 song."), "{drawn:?}");
            let pack = &state.packs_to_bring[0];
            let how = crate::pack_look::How::Each(pack.look.choices(&pack.picked));
            assert!(how.leaves_out(new) && !how.leaves_out(different) && how.of(different) == Same::Skip);
            click(&ctx, &mut state, "Tick All");
            assert!(state.packs_to_bring[0].picked.is_empty());
        });
    }

    #[test]
    fn many_songs_have_a_field_to_look_for_a_title_and_return_there_brings_in_nothing() {
        with_language(Language::English, || {
            let ctx = ctx();
            let has = |drawn: &[(String, Rect)]| drawn.iter().any(|(said, _)| said == "Search the titles");
            let mut few = asking(FEW);
            assert!(!has(&settled(&ctx, &mut few)));
            let mut state = asking(FEW + 1);
            assert!(has(&settled(&ctx, &mut state)));
            click(&ctx, &mut state, "Search the titles");
            let enter = |repeat| egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&ctx, &mut state, vec![egui::Event::Text("song 12".to_owned())]);
            frame(&ctx, &mut state, vec![enter(false)]);
            assert_eq!(state.packs_to_bring[0].answer, None);
            click(&ctx, &mut state, "Untick All");
            assert_eq!(state.packs_to_bring[0].picked.len(), 1, "only what the list shows");
            // With no field in use Return is the main key.
            let ctx = super::tests::ctx();
            let mut state = asking(1);
            settled(&ctx, &mut state);
            frame(&ctx, &mut state, vec![enter(false)]);
            assert_eq!(state.packs_to_bring[0].answer, Some(true));
        });
    }

    #[test]
    fn the_videos_are_put_in_unless_it_is_switched_off() {
        with_language(Language::English, || {
            let ctx = ctx();
            let mut export = export();
            export.videos.push(("Media/a.mp4".to_owned(), std::path::PathBuf::from("no such video.mp4")));
            let taking = Taking {
                size: Some("1.8 GB".to_owned()),
                ..Taking::new(export, "Sunday.sppack".into(), Vec::new(), None)
            };
            let mut state = HomeState { pack_to_take: Some(taking), ..HomeState::default() };
            let drawn = settled(&ctx, &mut state);
            assert!(drawn.iter().any(|(said, _)| said == "Put the videos in (1.8 GB)"), "{drawn:?}");
            click(&ctx, &mut state, "OFF");
            click(&ctx, &mut state, "Save to a File\u{2026}");
            let taking = state.pack_to_take.take().unwrap();
            assert_eq!((taking.videos, taking.answer), (false, Some(true)));
        });
    }

    /// A playlist of `songs` songs to take along, with a video.
    fn taking(songs: usize) -> HomeState {
        let all: Vec<_> =
            (0..songs).map(|n| sp_model::parse_song_text(&format!("Song {n}"), "Light over the bay\n")).collect();
        let item = |song: &sp_model::Presentation| crate::service::Item::Song {
            key: song.id.to_string(),
            title: song.title.clone(),
            show_with: None,
        };
        let list = PlaylistFile { name: "Sunday".to_owned(), items: all.iter().map(item).collect() };
        let ids: Vec<Uuid> = all.iter().map(|song| song.id).collect();
        let of = |key: &str| Uuid::parse_str(key).ok().filter(|id| ids.contains(id));
        let export = Export::plan(all, &[], Some(list), of, &|_| None, |_| None);
        let lacks = vec!["Not in this file, so the other computer needs: font Montserrat.".to_owned()];
        let taking = Taking::new(export, "Sunday.sppack".to_owned(), lacks, Some("The main theme isn't in it.".into()));
        let taking = Taking { size: Some("14 MB".to_owned()), ..taking };
        HomeState { pack_to_take: Some(taking), ..HomeState::default() }
    }

    #[test]
    fn a_pack_to_take_fits_the_smallest_window_in_every_language() {
        for language in Language::ALL {
            with_language(language, || {
                for (songs, size, choosing) in
                    [(3, SMALLEST, false), (3, LOW, false), (1, LOW, true), (500, SMALLEST, true), (500, LOW, true)]
                {
                    let mut state = taking(songs);
                    state.pack_to_take.as_mut().unwrap().choosing = choosing;
                    let ctx = ctx();
                    let mut drawn = Vec::new();
                    for _ in 0..3 {
                        drawn = frame_in(&ctx, &mut state, size, Vec::new());
                    }
                    let save = t("pack.take.save", "Save to a File\u{2026}");
                    let (_, key) = drawn.iter().find(|(said, _)| said == save).expect("its main key");
                    assert!(
                        Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(*key),
                        "{language:?} {size}: {key}"
                    );
                }
            });
        }
    }

    #[test]
    fn a_pack_to_take_says_what_it_holds_and_leaves_out_what_is_unticked() {
        with_language(Language::English, || {
            let ctx = ctx();
            let mut state = taking(2);
            let drawn = settled(&ctx, &mut state);
            assert!(drawn.iter().any(|(said, _)| said == "Sunday: 2 songs"), "{drawn:?}");
            assert!(!drawn.iter().any(|(said, _)| said.contains("main theme")), "that is behind Choose Songs…");
            click(&ctx, &mut state, "Choose Songs\u{2026}");
            let drawn = settled(&ctx, &mut state);
            assert!(drawn.iter().any(|(said, _)| said == "The main theme isn't in it."), "{drawn:?}");
            assert!(drawn.iter().any(|(said, _)| said == "2 of 2 songs ticked"), "{drawn:?}");
            click(&ctx, &mut state, "Untick All");
            let drawn = settled(&ctx, &mut state);
            assert!(drawn.iter().any(|(said, _)| said == "The playlist loses 2 songs."), "{drawn:?}");
            // Songs without a playlist: with none ticked there is nothing to save.
            let taking = state.pack_to_take.as_mut().unwrap();
            taking.export.playlist = None;
            click(&ctx, &mut state, "Save to a File\u{2026}");
            assert_eq!(state.pack_to_take.as_ref().unwrap().answer, None);
            click(&ctx, &mut state, "Tick All");
            click(&ctx, &mut state, "Save to a File\u{2026}");
            let taking = state.pack_to_take.as_ref().unwrap();
            assert_eq!((taking.answer, taking.out.len()), (Some(true), 0));
        });
    }
}
