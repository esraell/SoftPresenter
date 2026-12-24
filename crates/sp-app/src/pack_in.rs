//! A song pack's songs coming into the library, with the themes, pictures and videos they need
//! (and only those), and its playlist as a new playlist.
//!
//! They come in as every import's do (`coming_in`), a few milliseconds' worth a pass, once a
//! thread has put the pack's files in the library and copied the songs it goes over
//! (`pack_keep`). What the operator does in between counts: each song is looked at as its turn
//! comes. One changed here since it was copied is copied again first, on a thread, and comes in
//! after the others; one deleted meanwhile comes in as a new song. The playlist and what is said
//! come when the last song is in. A quit ends it between two songs.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sp_model::{ShowAction, Uuid};

use crate::coming_in::{Coming, Pace, part_in};
use crate::find_songs::Brought;
use crate::import_report::Came;
use crate::import_report_cli::Gathered;
use crate::pack_keep::{Kept, Step, Waiting};
use crate::pack_look::How;
use crate::put_song::{Change, Kind};
use crate::{App, applog, load, media, outside, pack, service, studio, theme_store, writer};

/// Media bin items a pack brings in, as they come: the id each had where the pack was made, and
/// its id in this bin (`None` when the pack didn't have it); and how many were added to the bin.
#[derive(Default)]
struct PackMedia {
    came: HashMap<Uuid, Option<Uuid>>,
    added: usize,
    /// How many media playlists it added.
    lists: usize,
}

/// How a pack's coming in ended, for the notice that says so.
#[derive(Default)]
pub(crate) struct Ended {
    /// What its playlist is called here.
    pub(crate) playlist: Option<String>,
    /// The import's report, for See Songs and Undo.
    pub(crate) report: Option<Uuid>,
    /// What the notice says, in short: all there is to say is in the report, and in a command's reply.
    pub(crate) words: Option<String>,
}

/// How many packs cut short are remembered: those cut short last.
const PACKS_PART_IN: usize = 8;

/// How far a pack's songs are in.
#[derive(Default)]
pub(crate) struct Progress {
    /// The songs still to come in, by their places in the pack.
    pub(crate) left: VecDeque<usize>,
    /// Those changed here since they were copied: copied again first.
    again: VecDeque<usize>,
    started: bool,
    /// What the pack is known again by, and what the id of each song's copy is made from when it is
    /// kept beside what is here.
    pack: Option<Uuid>,
    copies: HashMap<Uuid, u128>,
    /// Its songs that weren't in the library when it first came: one that is here as it comes again
    /// came with it, before it was cut short.
    first_new: HashSet<Uuid>,
    /// The new ids of copies kept beside songs already here.
    renamed: HashMap<Uuid, Uuid>,
    /// The songs the pack added.
    mine: HashSet<Uuid>,
    /// The media bin's items the pack brought, and how many the bin's file has.
    media: PackMedia,
    media_saved: usize,
    /// Its themes here, how many are new, and how many the app draws with by now.
    themes_in: HashMap<Uuid, Uuid>,
    new_themes: usize,
    themes_told: usize,
    lost_actions: usize,
    /// The songs' titles, by what came of them. `waits`: on Reload or Keep mine.
    added: Vec<String>,
    replaced: Vec<String>,
    waits: Vec<String>,
    skipped: Vec<String>,
    left_out: Vec<String>,
    not_kept: Vec<String>,
    not_written: Vec<String>,
    /// What its report and its step to undo are made of.
    gathered: Option<Gathered>,
    pace: Pace,
}

impl Progress {
    pub(crate) fn of(opened: &pack::Opened) -> Progress {
        Progress { left: (0..opened.songs.len()).collect(), ..Progress::default() }
    }

    /// Works out what the pack is known again by, whatever is done with the songs here already: once it
    /// is in whole, nothing is kept of its being cut short before. And what the ids of its songs'
    /// copies are made from, for Keep both: the same pack brought in again after a quit cut it short
    /// finds its copies by them. On a thread: a pack has thousands of songs.
    pub(crate) fn know_again(&mut self, opened: &pack::Opened) {
        let (pack, copies) = copies_of(&opened.songs);
        (self.pack, self.copies) = (Some(pack), copies);
    }

    /// The ids of the copies of the songs here already (`clash`): those of the first copy of the pack
    /// that isn't here whole, so what is missing of one cut short comes in, and a pack here whole
    /// beside the church's comes in once more.
    fn copy_ids(&self, clash: &[Uuid], here: &HashSet<Uuid>) -> HashMap<Uuid, Uuid> {
        if clash.is_empty() {
            return HashMap::new();
        }
        let copy = |id: &Uuid, nth: u128| {
            let from = self.copies.get(id).copied().unwrap_or(id.as_u128()).wrapping_add(nth);
            // Marked as an id made at random is (version 4), like every other song's.
            Uuid::from_u128((from & !(0xf << 76) & !(0x3 << 62)) | (0x4 << 76) | (0x2 << 62))
        };
        let whole = |nth: &u128| clash.iter().all(|id| here.contains(&copy(id, *nth)));
        let nth = (1..).find(|nth| !whole(nth)).unwrap_or(1);
        clash.iter().map(|id| (*id, copy(id, nth))).collect()
    }

    /// Whether a library has songs of it that aren't written yet.
    pub(crate) fn unsaved(&self) -> bool {
        self.pace.unsaved
    }

    /// When its next pass comes, if that isn't yet.
    pub(crate) fn not_yet(&self) -> Option<Instant> {
        self.pace.not_yet()
    }

    /// How many of the library's songs are new or replaced by now.
    pub(crate) fn came(&self) -> usize {
        self.added.len() + self.replaced.len() + self.waits.len()
    }

    /// How many of its songs the library has by now: those, and the ones skipped as here already.
    pub(crate) fn here(&self) -> usize {
        self.came() + self.skipped.len()
    }

    /// What its report says of one of this name that comes in no further.
    pub(crate) fn cut_short(&self, name: &str) -> Brought {
        let from = vec![(pack::shown(name), self.added.len())];
        Brought { came: self.came(), from, stopped: true, ..Brought::default() }
    }

    /// What its report is made of, for whoever has the pack no more once a thread works on it
    /// ([`crate::pack_keep::Copying`]); given back with [`Progress::gather_on`].
    pub(crate) fn take_gathered(&mut self) -> Option<Gathered> {
        self.gathered.take()
    }

    pub(crate) fn gather_on(&mut self, gathered: Option<Gathered>) {
        self.gathered = gathered;
    }
}

/// What a pack is known again by, and what the ids of its songs' copies are made from, by the songs'
/// ids: each song as the pack has it, and the whole pack, so another pack with the same song never
/// takes this one's copy, which may have been changed since, for its own.
fn copies_of(songs: &[sp_model::Presentation]) -> (Uuid, HashMap<Uuid, u128>) {
    use sha2::{Digest, Sha256};
    let holds = |song: &sp_model::Presentation| format!("{} {}\n", song.id, crate::catalog::fingerprint(song));
    let each: Vec<String> = songs.iter().map(holds).collect();
    let pack = Sha256::digest(each.concat().as_bytes());
    let number = |digest: &[u8]| digest.iter().take(16).fold(0u128, |all, byte| (all << 8) | u128::from(*byte));
    let from = |song: &String| number(Sha256::digest([pack.as_slice(), song.as_bytes()].concat()).as_slice());
    let copies = songs.iter().zip(&each).map(|(song, holds)| (song.id, from(holds))).collect();
    (Uuid::from_u128(number(pack.as_slice())), copies)
}

/// What a command is told of a pack a quit cut short.
fn pack_cut_short(came: usize, all: usize) -> String {
    format!("SoftPresenter is quitting: {came} of the pack's {all} songs are in the library.")
}

impl App {
    /// A pack whose files are in the library and whose songs to go over are copied comes in, after
    /// the imports before it. With no window yet, there is nothing to keep going: in one go.
    pub(crate) fn pack_comes_in(&mut self, mut waiting: Waiting) -> Step {
        if !std::mem::replace(&mut waiting.going.started, true) {
            waiting.going.gathered = Some(self.gather_import(&[]));
            let (places, unreadable) = (self.places_by_id(), self.unreadable_song_ids());
            // Every song kept beside the one here, by one word: the copies are known again. Chosen song
            // by song they never are, as a choice of Keep Both brings the song whatever came before.
            if matches!(waiting.how, How::All(pack::Same::KeepBoth)) {
                let ids: Vec<Uuid> = waiting.opened.songs.iter().map(|song| song.id).collect();
                let new = ids.iter().copied().filter(|id| !places.contains_key(id) && !unreadable.contains(id));
                let new = self.first_new_of(waiting.going.pack, new.collect());
                let clash = ids.into_iter().filter(|id| places.contains_key(id) && !unreadable.contains(id));
                let clash: Vec<Uuid> = clash.filter(|id| !new.contains(id)).collect();
                waiting.going.first_new = new;
                // A copy whose file can't be read is here too.
                let here: HashSet<Uuid> = places.into_keys().chain(unreadable).collect();
                waiting.going.renamed = waiting.going.copy_ids(&clash, &here);
            } else {
                let how = &waiting.how;
                let new_id = |id: Uuid| match (how.of(id), how.with(id)) {
                    (pack::Same::KeepBoth, _) if places.contains_key(&id) => Some((id, Uuid::new_v4())),
                    (pack::Same::KeepBoth, _) => None,
                    // The song here stands for it, or takes its words.
                    (_, with) => (with != id && places.contains_key(&with)).then_some((id, with)),
                };
                let here = waiting.opened.songs.iter().map(|song| song.id).filter(|id| !unreadable.contains(id));
                waiting.going.renamed = here.filter_map(new_id).collect();
            }
        }
        if self.running.is_some() {
            self.coming_in.push_back(Coming::Pack(Box::new(waiting)));
            return Step::Copying(String::new());
        }
        let places = self.places_by_id();
        while self.take_pack_song(&mut waiting, &places) {}
        match self.pack_again(waiting) {
            Ok(step) => step,
            Err(waiting) => Step::Done(self.pack_is_in(*waiting).0),
        }
    }

    /// The songs of a pack that weren't in the library when it first came. `new` aren't there now:
    /// they are the ones, unless the pack was cut short before. Kept in the settings until it is in
    /// whole ([`App::pack_is_in`]), for when the app never gets to quit.
    fn first_new_of(&mut self, pack: Option<Uuid>, new: Vec<Uuid>) -> HashSet<Uuid> {
        if let (Some(pack), Some(running)) = (pack, self.running.as_mut()) {
            let parts = &mut running.home_state.packs_part_in;
            if let Some(part) = parts.iter().find(|part| part.pack == pack) {
                return part.new.iter().copied().collect();
            }
            if !new.is_empty() {
                parts.push(service::PackPartIn { pack, new: new.clone() });
                parts.drain(..parts.len().saturating_sub(PACKS_PART_IN));
            }
        }
        new.into_iter().collect()
    }

    /// One pass of a pack coming in, or its end once all its songs are in. Gives it back while it
    /// isn't done, and whether it ended.
    pub(crate) fn tick_pack(&mut self, mut waiting: Box<Waiting>) -> (Option<Box<Waiting>>, bool) {
        if !waiting.going.left.is_empty() {
            let places = self.places_by_id();
            let mut pace = std::mem::take(&mut waiting.going.pace);
            self.take_slice(&mut pace, |app, _| app.take_pack_song(&mut waiting, &places));
            waiting.going.pace = pace;
            self.pack_pass_over(&mut waiting.going);
            return (Some(waiting), false);
        }
        let job = waiting.job;
        let (result, ended) = match self.pack_again(*waiting) {
            Ok(Step::Copying(_)) => return (None, false),
            Ok(Step::Done(result)) => (result, Ended::default()),
            Err(waiting) => self.pack_is_in(*waiting),
        };
        self.pack_finished(job, result, ended);
        (None, true)
    }

    /// The songs changed here since they were copied, if any, are copied again, and come in then.
    /// The pack back if there are none.
    fn pack_again(&mut self, mut waiting: Waiting) -> Result<Step, Box<Waiting>> {
        if waiting.going.again.is_empty() {
            return Err(Box::new(waiting));
        }
        waiting.going.left = std::mem::take(&mut waiting.going.again);
        Ok(self.go_on_with_pack(waiting))
    }

    /// The app quits: the rest of a pack doesn't come. What did is saved, and the copies of songs
    /// it went over stay. Gives what the next start says of it.
    pub(crate) fn stop_pack(&mut self, mut waiting: Waiting) -> Option<String> {
        let (job, came, all) = (waiting.job, waiting.going.here(), waiting.opened.songs.len());
        if waiting.going.left.is_empty() && waiting.going.again.is_empty() {
            let (result, ended) = self.pack_is_in(waiting);
            self.pack_finished(job, result, ended);
            return None;
        }
        self.pack_pass_over(&mut waiting.going);
        let said = pack_cut_short(came, all);
        applog::event("pack", &said);
        self.finish_job(job, Err(said));
        let name = waiting.opened.name.clone();
        self.pack_cut_short_is_in(waiting.going.take_gathered(), &waiting.going.cut_short(&name));
        waiting.give_up();
        Some(part_in(&name, came, all))
    }

    /// What is in of a pack that comes in no further has its report and its step to undo all the same, as
    /// Find's import has when a quit cuts it short: Undo Import would take back the import before it.
    pub(crate) fn pack_cut_short_is_in(&mut self, gathered: Option<Gathered>, brought: &Brought) {
        if let Some(gathered) = gathered.filter(|_| brought.came > 0) {
            self.end_gathering(gathered, brought, &[], (0, 0));
        }
    }

    /// The app quits: the packs being opened, waiting for an answer or having their songs copied don't
    /// come, or no more of them does. Gives what the next start says of each.
    pub(crate) fn stop_packs(&mut self) -> Vec<String> {
        let mut lost = Vec::new();
        for asked in self.running.iter_mut().flat_map(|running| running.home_state.packs_to_bring.drain(..)) {
            // (One being compared again is taken away at the next start, as one being opened is if its
            // thread doesn't get to it.)
            asked.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(opened) = asked.opened {
                let _ = std::fs::remove_dir_all(&opened.staging);
            }
        }
        for (job, name) in std::mem::take(&mut self.packs_under_way) {
            let copying = self.packs_copying.iter().find(|copying| copying.job == Some(job));
            let (said, told) = match copying.and_then(|copying| copying.part.as_ref()) {
                Some((name, came, all)) => (pack_cut_short(*came, *all), part_in(name, *came, *all)),
                None => ("SoftPresenter is quitting, so the pack's songs didn't come in.".to_owned(), name),
            };
            applog::event("pack", &said);
            self.finish_job(Some(job), Err(said));
            lost.push(told);
        }
        // The songs of one whose others are being copied again.
        let cut = self.packs_copying.iter_mut().filter_map(|copying| copying.gathered.take());
        for (gathered, brought) in cut.collect::<Vec<_>>() {
            self.pack_cut_short_is_in(Some(gathered), &brought);
        }
        lost
    }

    /// After a pass: the songs are drawn with the pack's themes, and the media bin's file has what
    /// their slides show.
    pub(crate) fn pack_pass_over(&mut self, going: &mut Progress) {
        if going.new_themes > std::mem::replace(&mut going.themes_told, going.new_themes) {
            self.themes_changed();
        }
        if going.media.added > std::mem::replace(&mut going.media_saved, going.media.added) {
            self.save_media_list();
        }
    }

    /// Takes in the next of a pack's songs. False when that was the last. One that has no copy
    /// isn't replaced. `places` is where the library's songs were as the pass began.
    fn take_pack_song(&mut self, waiting: &mut Waiting, places: &HashMap<Uuid, usize>) -> bool {
        let Some(dir) = crate::bible_store::data_dir() else {
            waiting.going.left.clear();
            return false;
        };
        let dir = dir.as_path();
        let Waiting { opened, how, library, kept, brought, going, .. } = waiting;
        let brought = brought.get_or_insert_default();
        let opened: &pack::Opened = opened;
        let how: &How = how;
        let Progress {
            left,
            again,
            renamed,
            first_new,
            mine,
            media,
            themes_in,
            new_themes,
            lost_actions,
            added,
            replaced,
            waits,
            skipped,
            left_out,
            not_kept,
            not_written,
            gathered,
            ..
        } = going;
        let Some(n) = left.pop_front() else { return false };
        let more = !left.is_empty();
        let song = &opened.songs[n];
        if how.leaves_out(song.id) {
            left_out.push(song.title.clone());
            return more;
        }
        // `with`: the one here it is compared with, by its id, or by its title.
        let with = how.with(song.id);
        // A song whose file can't be read is skipped as here already: never a second copy, and
        // never written over that file.
        let unreadable = self.unreadable_song_ids();
        if unreadable.contains(&song.id) || unreadable.contains(&with) {
            skipped.push(song.title.clone());
            return more;
        }
        let mut here = places.get(&with).copied().filter(|_| !mine.contains(&with));
        let mut kept_as = None;
        if let Some(at) = here {
            match how.of(song.id) {
                pack::Same::Skip => {
                    skipped.push(song.title.clone());
                    return more;
                }
                pack::Same::KeepBoth => {
                    // (One known by its title only comes in under its own id.)
                    if with == song.id {
                        // (One the pack brought itself, before it was cut short, needs no copy.)
                        let copy = match first_new.contains(&song.id) {
                            true => song.id,
                            false => *renamed.entry(song.id).or_insert_with(Uuid::new_v4),
                        };
                        // Its copy came before a quit cut the pack short, perhaps before the libraries
                        // were saved with it: it goes into the one asked for, as a song here already
                        // does (`take_song`).
                        let copy_at = places.get(&copy).copied();
                        if let (Some(at), Some(id), Some(running)) = (copy_at, *library, self.running.as_mut()) {
                            let state = &mut running.home_state;
                            if let Some(key) = state.song_keys.get(at)
                                && let Some(into) = state.libraries.iter_mut().find(|l| l.id == id && !l.has(key))
                            {
                                into.songs.push(key.clone());
                                state.libraries_changed = true;
                            }
                        }
                        // (One whose file can't be read is skipped as the song itself is, above.)
                        if copy_at.is_some() || unreadable.contains(&copy) {
                            skipped.push(song.title.clone());
                            return more;
                        }
                    }
                    kept_as = how.kept_as(song.id);
                    here = None;
                }
                pack::Same::Replace if self.pack_song_to_copy(kept, with, at).is_some() => {
                    again.push_back(n);
                    return more;
                }
                // No copy could be made of it: it stays as it is.
                pack::Same::Replace if !kept.has(with) => {
                    not_kept.push(song.title.clone());
                    return more;
                }
                pack::Same::Replace => {}
            }
        }
        let mut song = song.clone();
        if let Some(new) = renamed.get(&song.id) {
            song.id = *new;
        }
        if let Some(title) = kept_as {
            title.clone_into(&mut song.title);
        }
        let remap = |key: &mut String| {
            if let Some(new) = Uuid::parse_str(key).ok().and_then(|id| renamed.get(&id)) {
                *key = new.to_string();
            }
        };
        // Whether this computer has the thing a slide's action points at.
        let state = |app: &App, has: &dyn Fn(&crate::home::HomeState) -> bool| {
            app.running.as_ref().is_some_and(|running| has(&running.home_state))
        };
        // No control characters from a pack reach the window, the log or a terminal.
        song.title.retain(|c| !c.is_control());
        pack::bring_song_files(&mut song, opened, dir, brought);
        for group in &mut song.groups {
            for slide in &mut group.slides {
                // A macro the slide runs that this computer doesn't have counts as lost too.
                *lost_actions += slide
                    .macros
                    .iter()
                    .filter(|id| !state(self, &|state| state.macros.iter().any(|m| m.id == **id)))
                    .count();
                for action in &mut slide.actions {
                    let found = match action {
                        ShowAction::Song { key } | ShowAction::Announce { what: sp_model::Announced::Song { key } } => {
                            remap(key);
                            true
                        }
                        ShowAction::Timer { id, .. } => state(self, &|state| state.timers.iter().any(|t| t.id == *id)),
                        ShowAction::Message { id, .. } => {
                            state(self, &|state| state.messages.iter().any(|m| m.id == *id))
                        }
                        ShowAction::Prop { id, .. } => state(self, &|state| state.props.iter().any(|p| p.id == *id)),
                        ShowAction::Media { id } | ShowAction::Announce { what: sp_model::Announced::Media { id } } => {
                            match self.pack_media_here(*id, opened, dir, brought, media) {
                                Some(here) => {
                                    *id = here;
                                    true
                                }
                                None => false,
                            }
                        }
                        ShowAction::Announce { what: sp_model::Announced::MediaPlaylist { id } } => {
                            match self.pack_list_here(*id, opened, how, dir, brought, media) {
                                Some(here) => {
                                    *id = here;
                                    true
                                }
                                None => false,
                            }
                        }
                        _ => true,
                    };
                    *lost_actions += usize::from(!found);
                }
            }
        }
        // The song's own theme comes with it, as a theme of this computer's; a song using the
        // main theme takes on this computer's main theme.
        song.theme = match song.theme {
            Some(theme_store::BLANK_THEME_ID) => song.theme,
            Some(id) if themes_in.contains_key(&id) => themes_in.get(&id).copied(),
            // A theme this computer has (the same id) is used as it is here, never changed or
            // added again; one it doesn't have comes in, under its own id. One that is different
            // here comes in beside it, for the pack's songs (`pack_look`).
            Some(id) if self.themes.iter().any(|have| have.id == how.theme(id).0) => Some(how.theme(id).0),
            Some(id) => opened.themes.get(&id).map(|theme| {
                let mut theme = theme.clone();
                let (into, name) = how.theme(id);
                theme.id = into;
                if let Some(name) = name {
                    name.clone_into(&mut theme.name);
                }
                theme.name.retain(|c| !c.is_control());
                pack::bring_theme_files(&mut theme, opened, dir, brought);
                let base = theme.name.clone();
                let mut n = 2;
                while self.themes.iter().any(|have| have.name == theme.name) {
                    theme.name = format!("{base} ({n})");
                    n += 1;
                }
                self.themes.push(theme);
                self.write_theme(self.themes.len() - 1, false);
                themes_in.insert(id, into);
                *new_themes += 1;
                into
            }),
            None => None,
        };
        let title = song.title.clone();
        match here {
            // Replaced: written over its file, and taken as an outside change is: at once,
            // unless the song is on screen, being edited or holding changes, when it waits on a
            // choice in the bar (Reload takes the pack's version from the file).
            Some(index) => match self.sources.get(index).cloned().flatten() {
                Some(path) => {
                    let file = load::song_file_for(&path);
                    let song = Arc::new(song);
                    let (id, written) = (song.id, song.clone());
                    let save = |guard| {
                        let mut save = writer::Save::new(file.clone(), writer::Kind::Song, guard, move || {
                            sp_model::to_library_json(&written).into_bytes()
                        });
                        save.import = true;
                        save
                    };
                    if self.song_in_use(index, true) || self.holds_changes(index, &file) {
                        // Not the app's own save: once written, the file reads as changed. The
                        // app's own saves of it are written first (so none waits to be merged
                        // with this one, or is left counting as on its way); a save of the
                        // song after it finds the pack's version and waits on the choice.
                        self.writer.flush(&file);
                        self.finish_saves();
                        // A change whose save failed isn't tried again over the pack's version,
                        // nor said to be saved once that is written: the song holds it.
                        let failed = self.retries.done(&file).is_some();
                        let held = self.held_songs.contains(&index);
                        self.writer.write(save(self.pack_guard(id, &file, kept)));
                        self.writer.flush(&file);
                        self.finish_saves();
                        if self.retries.waits(&file) || (!held && self.held_songs.contains(&index)) {
                            // The pack's version can't be written either (or the file was
                            // changed outside after it was copied). What is tried again is the
                            // app's, so the song stays as it is here, and that is said.
                            not_written.push(title);
                        } else {
                            if failed {
                                self.hold_song(index);
                            } else {
                                self.wait_on(outside::Waiting::Song(index));
                            }
                            waits.push(title);
                        }
                    } else {
                        let guard = self.pack_guard(id, &file, kept);
                        let was = self.show.presentations().get(index).cloned();
                        self.take_version(index, song, file.clone());
                        self.pack_went_over(gathered.as_mut(), index, was);
                        let seq = self.writer.write(save(guard));
                        self.stamps.writing(&file, seq);
                        replaced.push(title);
                    }
                }
                None => {
                    let was = self.show.presentations().get(index).cloned();
                    self.put_own_song(&Change::new(index, song, Kind::Imported));
                    self.pack_went_over(gathered.as_mut(), index, was);
                    replaced.push(title);
                }
            },
            None => {
                mine.insert(song.id);
                let (at, key) = self.store_song(song);
                let mut into_library = None;
                if let Some(id) = *library
                    && let Some(running) = self.running.as_mut()
                    && let Some(into) = running.home_state.libraries.iter_mut().find(|l| l.id == id)
                {
                    into.songs.push(key);
                    running.home_state.libraries_changed = true;
                    into_library = Some(id);
                }
                if let Some(gathered) = gathered {
                    self.gather_song(gathered, at, None, Came { library: into_library, ..Came::default() });
                }
                added.push(title);
            }
        }
        more
    }

    /// Notes that the song here at `index` got the pack's version, for Undo.
    fn pack_went_over(&self, gathered: Option<&mut Gathered>, index: usize, was: Option<Arc<sp_model::Presentation>>) {
        if let (Some(gathered), Some(was), Some(now)) = (gathered, was, self.show.presentations().get(index)) {
            gathered.went_over(index, was, now.clone());
        }
    }

    /// All of a pack's songs are in: its playlist comes, as a new playlist, and the import has its report
    /// and is a step to undo. Says what came in.
    fn pack_is_in(&mut self, mut waiting: Waiting) -> (Result<String, String>, Ended) {
        let began = Instant::now();
        self.pack_pass_over(&mut waiting.going);
        let _ = std::fs::remove_dir_all(&waiting.opened.staging);
        let Some(dir) = crate::bible_store::data_dir() else {
            let problem = crate::i18n::t("notices.no_library_folder", "Could not find the library folder.").to_owned();
            return (Err(problem), Ended::default());
        };
        let Waiting { opened, how, look, kept, brought, going, .. } = waiting;
        let mut brought = brought.unwrap_or_default();
        let came = going.came();
        self.with_state(|state| state.packs_part_in.retain(|part| Some(part.pack) != going.pack));
        let Progress {
            renamed,
            mut media,
            media_saved,
            new_themes,
            lost_actions,
            added,
            replaced,
            waits,
            skipped,
            left_out,
            not_kept,
            not_written,
            mut gathered,
            pace,
            ..
        } = going;
        let remap = |key: &mut String| {
            if let Some(new) = Uuid::parse_str(key).ok().and_then(|id| renamed.get(&id)) {
                *key = new.to_string();
            }
        };
        // The playlist's pictures and videos, and its media playlists (with theirs), come into the
        // media bin and the media playlists, and the items point at them.
        let mut playlist = opened.playlist.clone();
        // A song left out isn't in it either.
        if let Some(playlist) = &mut playlist {
            playlist.leave_out(|id| how.leaves_out(id));
        }
        for item in playlist.iter_mut().flat_map(|playlist| playlist.items.iter_mut()) {
            match item {
                service::Item::Song { key, .. } => remap(key),
                service::Item::Media { id, name } => {
                    name.retain(|c| !c.is_control());
                    if let Some(here) = self.pack_media_here(*id, &opened, &dir, &mut brought, &mut media) {
                        *id = here;
                    }
                }
                service::Item::MediaPlaylist { id, name } => {
                    name.retain(|c| !c.is_control());
                    if let Some(here) = self.pack_list_here(*id, &opened, &how, &dir, &mut brought, &mut media) {
                        *id = here;
                    }
                }
                service::Item::Header { name } | service::Item::Placeholder { name } => {
                    name.retain(|c| !c.is_control());
                }
                service::Item::Passage(_) => {}
            }
        }
        if media.added > media_saved {
            self.save_media_list();
        }
        let media_playlists_added = media.lists;
        self.save_unsaved();
        self.refresh_playlist_song_titles();
        // The playlist, as a new playlist.
        let (mut playlist_name, mut playlist_here) = (None, None);
        if let Some(playlist) = playlist
            && let Some(running) = self.running.as_mut()
        {
            let mut playlist = service::Service {
                name: playlist.name.chars().filter(|c| !c.is_control()).collect(),
                items: playlist.items,
                uids: Default::default(),
                origin: None,
            };
            let finder = studio::SongFinder::new(&self.show, &running.home_state);
            playlist.refresh_song_titles(|key| finder.find(key).map(|at| self.show.presentations()[at].title.as_str()));
            let services = &mut running.home_state.services;
            // The same playlist again (opening the pack a second time) isn't added twice.
            let here = services.list.iter().any(|have| have.name == playlist.name && have.items == playlist.items);
            if here {
                playlist_here = Some(playlist.name.clone());
                playlist_name = Some(format!("{} (here already)", playlist.name));
            } else {
                let name = gathered.as_mut().map(|gathered| gathered.put_list(services, playlist));
                playlist_here.clone_from(&name);
                playlist_name = name;
            }
        }
        if let Some(running) = self.running.as_mut() {
            running.thumbs.clear_except(&mut running.egui_renderer, |_| false);
            running.home_window.request_redraw();
        }
        // In words.
        // (Every title: this is also what `sp` answers.)
        let list = |titles: &[String]| crate::pack_look::in_quotes(titles).join(", ");
        // `counted`: what the report counts by itself. `wrong`: what the notice says too.
        let (mut parts, mut counted, mut wrong) = (Vec::new(), Vec::new(), Vec::new());
        if !added.is_empty() {
            parts.push(crate::i18n::tn(
                "notices.pack.imported",
                added.len() as u64,
                "Imported {n} song: {names}.",
                "Imported {n} songs: {names}.",
                &[("names", &list(&added))],
            ));
        }
        counted.extend(parts.last().cloned());
        if !replaced.is_empty() {
            parts.push(crate::i18n::tf("notices.pack.replaced", "Replaced: {names}.", &[("names", &list(&replaced))]));
        }
        if !skipped.is_empty() {
            parts.push(crate::i18n::tf(
                "notices.pack.skipped",
                "Skipped, already here: {names}.",
                &[("names", &list(&skipped))],
            ));
        }
        if !left_out.is_empty() {
            parts.push(crate::i18n::tf("pack.look.damaged", "Left out: {names}.", &[("names", &list(&left_out))]));
        }
        if !waits.is_empty() {
            parts.push(crate::i18n::tf(
                "notices.pack.waiting",
                "Written, waiting on Reload or Keep mine (in use or holding changes): {names}.",
                &[("names", &list(&waits))],
            ));
        }
        if !not_written.is_empty() {
            parts.push(crate::i18n::tf(
                "notices.pack.not_replaced",
                "Not replaced, as the file could not be written: {names}.",
                &[("names", &list(&not_written))],
            ));
            wrong.extend(parts.last().cloned());
        }
        if !not_kept.is_empty() {
            parts.push(crate::i18n::tf(
                "notices.pack.not_kept",
                "Not replaced, as no copy could be kept first ({error}): {names}.",
                &[("error", &kept.why()), ("names", &list(&not_kept))],
            ));
            wrong.extend(parts.last().cloned());
        }
        parts.extend(kept.where_words());
        let playlist_in = playlist_name.is_some();
        match playlist_name {
            Some(name) if name.ends_with("(here already)") => {
                parts.push(crate::i18n::tf(
                    "notices.pack.playlist_here",
                    "The playlist {name} is here already.",
                    &[("name", name.trim_end_matches(" (here already)"))],
                ));
            }
            Some(name) => {
                parts.push(crate::i18n::tf(
                    "notices.pack.playlist_added",
                    "Added the playlist {name}.",
                    &[("name", &name)],
                ));
                counted.extend(parts.last().cloned());
            }
            None => {}
        }
        if new_themes > 0 {
            parts.push(crate::i18n::tn(
                "notices.pack.themes_added",
                new_themes as u64,
                "Added {n} theme.",
                "Added {n} themes.",
                &[],
            ));
        }
        if media_playlists_added > 0 {
            parts.push(crate::i18n::tn(
                "notices.pack.media_playlists_added",
                media_playlists_added as u64,
                "Added {n} media playlist.",
                "Added {n} media playlists.",
                &[],
            ));
        }
        let (pictures, videos) = (brought.pictures, brought.videos);
        let things: Vec<String> = [(pictures, "picture"), (videos, "video")]
            .into_iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, what)| match what {
                "picture" => crate::i18n::tn("notices.pack.pictures", n as u64, "{n} picture", "{n} pictures", &[]),
                _ => crate::i18n::tn("notices.pack.videos_plain", n as u64, "{n} video", "{n} videos", &[]),
            })
            .collect();
        if !things.is_empty() {
            parts.push(crate::i18n::tf(
                "notices.pack.brought",
                "Brought {what}.",
                &[("what", &things.join(crate::i18n::t("notices.list.and", " and ")))],
            ));
            counted.extend(parts.last().cloned());
        }
        if lost_actions > 0 {
            parts.push(if lost_actions == 1 {
                crate::i18n::t(
                    "notices.pack.lost_action",
                    "1 slide action points at a message, prop, timer or media item this computer doesn't have; kept, shown as missing.",
                )
                .to_owned()
            } else {
                crate::i18n::tf(
                    "notices.pack.lost_actions",
                    "{n} slide actions point at messages, props, timers or media items this computer doesn't have; kept, shown as missing.",
                    &[("n", &crate::i18n::count(lost_actions as u64))],
                )
            });
        }
        if !opened.ignored.is_empty() {
            parts.push(crate::i18n::tf(
                "notices.pack.left_out",
                "Left out of the pack: {names}.",
                &[("names", &opened.ignored.join(", "))],
            ));
            wrong.extend(parts.last().cloned());
        }
        parts.extend(look.iter().flat_map(|look| look.told_after(&how)));
        // Nothing usable in the pack (only things left out) is a failure; songs skipped because
        // they are here already are not.
        let anything =
            [&added, &replaced, &skipped, &left_out, &waits].iter().any(|some| !some.is_empty()) || playlist_in;
        // The notice says one thing: this is in, and has so many songs. What went wrong comes after it; the
        // rest is behind See Songs. With nothing new it says so in full.
        let new_list = gathered.as_ref().is_some_and(Gathered::has_lists);
        let name = playlist_here.clone().unwrap_or_else(|| {
            let file = pack::shown(&opened.name);
            file.strip_suffix(".sppack").map(str::to_owned).unwrap_or(file)
        });
        let short = (came > 0 || new_list).then(|| {
            let words = crate::i18n::tn(
                "notices.pack.is_in",
                (came + skipped.len()) as u64,
                "{name} is in: {n} song.",
                "{name} is in: {n} songs.",
                &[("name", &name)],
            );
            let unsaid = look.as_ref().and_then(crate::pack_look::Look::wrong_told);
            std::iter::once(words).chain(wrong).chain(unsaid).collect::<Vec<_>>().join(" ")
        });
        let brought_in = Brought {
            came,
            from: vec![(pack::shown(&opened.name), added.len())],
            left_out: skipped.len(),
            ..Brought::default()
        };
        // (It counts the songs that came, the playlist, the pictures and the videos itself.)
        let report = gathered.and_then(|mut gathered| {
            gathered.say(parts.iter().filter(|said| !counted.contains(said)).cloned());
            self.end_gathering(gathered, &brought_in, &[], (pictures, videos))
        });
        let said = if parts.is_empty() {
            crate::i18n::t("notices.pack.empty", "The pack had no songs in it.").to_owned()
        } else {
            parts.join(" ")
        };
        self.say_pack_took(&kept, &pace, came, began.elapsed());
        let ended = Ended { playlist: playlist_here, report, words: Some(short.unwrap_or_else(|| said.clone())) };
        (if anything { Ok(said) } else { Err(said) }, ended)
    }

    /// Says in the log how long a pack's songs took to come in. The folder of copies goes when none
    /// was made.
    fn say_pack_took(&self, kept: &Kept, pace: &Pace, came: usize, end: Duration) {
        if let Some((songs, folder, took)) = kept.copied() {
            applog::event(
                "songs",
                &format!(
                    "{songs} songs copied into {} before a pack's go over them, in {} ms on a thread",
                    folder.display(),
                    took.as_millis()
                ),
            );
        }
        let ms = end.as_millis();
        applog::event("songs", &format!("{came} songs of a pack came in: {}, and {ms} ms at the end", pace.said()));
    }

    /// Where a media playlist a pack names is here: the one of its id (or, when that is different
    /// here, the one from home beside it, `pack_look`), which comes in now if it isn't here yet,
    /// with the pictures and videos the pack has of it. `None` if the pack doesn't have it.
    fn pack_list_here(
        &mut self,
        id: Uuid,
        opened: &pack::Opened,
        how: &How,
        dir: &std::path::Path,
        brought: &mut pack::Brought,
        seen: &mut PackMedia,
    ) -> Option<Uuid> {
        let (into, name) = how.list(id);
        if self.running.as_ref()?.home_state.media_playlists.iter().any(|have| have.id == into) {
            return Some(into);
        }
        let entry = opened.media_playlists.iter().find(|entry| entry.id == id)?;
        let mut came = Vec::new();
        for member in &entry.items {
            if let Some(here) = self.pack_media_here(*member, opened, dir, brought, seen)
                && let Some(item) = self.show.media().iter().find(|item| item.id == here)
            {
                came.push((*member, item.path.clone()));
            }
        }
        let base: String = name.unwrap_or(&entry.name).chars().filter(|c| !c.is_control()).collect();
        let mut made = media::Playlist::new(base.clone());
        made.id = into;
        entry.fill(&mut made, came);
        let state = &mut self.running.as_mut()?.home_state;
        let mut n = 2;
        while state.media_playlists.iter().any(|have| have.name == made.name) {
            made.name = format!("{base} ({n})");
            n += 1;
        }
        state.media_playlists.push(made);
        state.media_playlists_changed = true;
        seen.lists += 1;
        Some(into)
    }

    /// Where a media bin item a pack names (by the id it had on the computer it came from) is in
    /// this bin: the same item, if this bin has it; else its file brought from the pack (or the
    /// same file here already) as an item of this bin. An item this bin has stays as it is, a video's
    /// settings too (`Look::videos` tells of those). `None` if the pack doesn't have it.
    fn pack_media_here(
        &mut self,
        id: Uuid,
        opened: &pack::Opened,
        dir: &std::path::Path,
        brought: &mut pack::Brought,
        seen: &mut PackMedia,
    ) -> Option<Uuid> {
        if self.show.media().iter().any(|item| item.id == id) {
            return Some(id);
        }
        if let Some(known) = seen.came.get(&id) {
            return *known;
        }
        let known = opened.media_items.iter().find(|entry| entry.id == id).and_then(|entry| {
            let path = pack::bring_media_item(entry, opened, dir, brought)?;
            // The same file in the bin already: that item.
            if let Some(have) = self.show.media().iter().find(|item| item.path == path) {
                return Some(have.id);
            }
            // Read by the bin's readers, as for one added by hand. A video that can't be played here
            // comes in all the same, marked, and is told of.
            if !media::is_video(&path) && !brought.picture_opens(&path) {
                return None;
            }
            let item = entry.item(path);
            let new = item.id;
            if !media::is_video(&item.path) {
                self.came_with_songs.insert(new);
            }
            self.bin_pictures.read(new, &item.path);
            self.bin_pictures.read_length(new, &item.path);
            self.show.add_media(item);
            seen.added += 1;
            Some(new)
        });
        seen.came.insert(id, known);
        known
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The copies Keep both makes are known again by what the pack's songs hold: what is missing of
    /// one cut short has the ids it would have had, and a pack here whole gets others.
    #[test]
    fn a_pack_kept_beside_is_known_again() {
        let songs = ["Dawn", "Noon", "Dusk"].map(|title| sp_model::parse_song_text(title, "Light"));
        let ids = songs.each_ref().map(|song| song.id);
        let going = Progress { copies: copies_of(&songs).1, ..Progress::default() };
        let mut here = HashSet::new();
        let first = going.copy_ids(&ids, &here);
        assert_eq!(first.values().collect::<HashSet<_>>().len(), 3);
        here.insert(first[&ids[0]]);
        assert_eq!(going.copy_ids(&ids, &here), first, "one is in, two to come");
        here.extend(first.values().copied());
        let second = going.copy_ids(&ids, &here);
        assert!(second.values().all(|id| !here.contains(id)), "whole: once more");
        assert!(going.copy_ids(&[], &here).is_empty());
        let mut other = songs.clone();
        other[0].title.push('s');
        let (pack, copies) = copies_of(&other);
        assert_ne!(copies[&ids[0]], going.copies[&ids[0]], "another version of it is another song");
        assert_ne!(pack, copies_of(&songs).0, "and another pack");
        // Another pack with one of its songs, and one that has no copy yet: both come in, as the copy
        // here is the first pack's, and may have been changed since.
        let next = [songs[0].clone(), sp_model::parse_song_text("Night", "Light")];
        let going = Progress { copies: copies_of(&next).1, ..Progress::default() };
        let next = going.copy_ids(&next.each_ref().map(|song| song.id), &here);
        assert!(next.values().all(|id| !here.contains(id)), "{next:?}");
    }
}
