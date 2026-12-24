//! The songs a song pack is to go over, copied first: before a pack's songs replace the library's
//! (`pack_in`), each one goes into a new dated folder of the library's, "Backup before
//! replacing 2026-12-23", as a tidy keeps its copies: its file as it is, and the song as the app
//! has it when that isn't what the file holds (a change not saved, or a file changed or damaged
//! outside).
//!
//! The copies are made on a thread of their own, each flushed to the disk (500 flushes take
//! seconds on some disks), while the window, the keys and the screens go on. Nothing of the pack
//! comes in before they are all made. Each song is looked at again as its turn comes: one edited
//! or saved meanwhile is copied again first, a song that can't be copied isn't replaced, and a file
//! changed outside after its copy isn't written over ([`App::pack_guard`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use sp_model::{Presentation, Uuid};

use crate::find_songs::Brought;
use crate::import_report_cli::Gathered;
use crate::outside::{self, Stamp};
use crate::pack_in::Progress;
use crate::pack_look::{How, Look};
use crate::{App, AppEvent, PackJob, applog, load, notices, pack, tidy_cli, whole_file, writer};

/// How many times the songs changed while they were copied are copied again; one still changing
/// after that isn't replaced.
const ROUNDS: u32 = 4;

/// A song to copy, as the window's thread had it when the copying began.
pub(crate) struct Wanted {
    song: Arc<Presentation>,
    file: Option<PathBuf>,
    /// The file as the app last saw it.
    seen: Option<Stamp>,
    /// The app has a change of it, or a save on its way.
    changed: bool,
}

/// A song copied.
struct Copied {
    song: Arc<Presentation>,
    file: Option<PathBuf>,
    seen: Option<Stamp>,
    /// The file as it was copied (`None`: there was none).
    stamp: Option<Stamp>,
    /// The app's version is in the folder too, as it isn't the file's.
    own: bool,
}

/// What has been copied for a pack so far.
#[derive(Default)]
pub struct Kept {
    folder: Option<PathBuf>,
    songs: HashMap<Uuid, Copied>,
    /// Songs that couldn't be copied: not replaced. Why the first wasn't.
    failed: Vec<Uuid>,
    why: Option<String>,
    rounds: u32,
    took: Duration,
}

impl Kept {
    pub fn has(&self, id: Uuid) -> bool {
        self.songs.contains_key(&id)
    }

    /// The folder the copies are in, by its name, if any song was copied.
    pub fn folder_name(&self) -> Option<String> {
        let folder = self.folder.as_ref().filter(|_| !self.songs.is_empty())?;
        folder.file_name().map(|name| name.to_string_lossy().into_owned())
    }

    /// Where the copies are, in words, if any song was copied.
    pub(crate) fn where_words(&self) -> Option<String> {
        let folder = self.folder_name()?;
        Some(crate::i18n::tf(
            "notices.pack.kept",
            "The songs as they were are in the library's folder, in {folder}.",
            &[("folder", &folder)],
        ))
    }

    /// Why songs couldn't be copied: the first one's reason (a full disk is all of theirs).
    pub fn why(&self) -> String {
        self.why.clone().unwrap_or_default()
    }

    /// How many songs were copied, into which folder and how long it took. With none copied, the
    /// folder goes.
    pub(crate) fn copied(&self) -> Option<(usize, &Path, Duration)> {
        let folder = self.folder.as_deref()?;
        if self.songs.is_empty() {
            let _ = std::fs::remove_dir_all(folder);
            return None;
        }
        Some((self.songs.len(), folder, self.took))
    }

    fn leave_out(&mut self, id: Uuid, why: impl FnOnce() -> String) {
        self.why.get_or_insert_with(why);
        self.songs.remove(&id);
        if !self.failed.contains(&id) {
            self.failed.push(id);
        }
    }

    /// Copies the songs, until told to stop. One that can't be copied doesn't keep the others
    /// from it.
    fn copy(&mut self, wanted: Vec<Wanted>, stop: &AtomicBool) {
        let Some(folder) = self.folder.clone() else {
            wanted.iter().for_each(|one| self.leave_out(one.song.id, String::new));
            return;
        };
        let began = Instant::now();
        // Testing aid: SOFTPRESENTER_SLOW_WRITES=<ms> (see `writer.rs`): each song's copy too.
        let slow = writer::slow_testing_aid();
        let mut problem = None;
        for one in wanted {
            if stop.load(Relaxed) {
                return;
            }
            if let Some(slow) = slow {
                std::thread::sleep(slow);
            }
            let id = one.song.id;
            match copy_one(&folder, one) {
                Ok(copied) => {
                    self.songs.insert(id, copied);
                }
                Err(error) => {
                    self.leave_out(id, || notices::write_problem(&error));
                    let (count, _) = problem.get_or_insert((0, error));
                    *count += 1;
                }
            }
        }
        if let Some((count, error)) = problem {
            applog::problem("songs", &format!("{count} songs aren't replaced by a pack's: not copied ({error})"));
        }
        whole_file::flush_folder(&folder);
        if let Some(library) = folder.parent() {
            whole_file::flush_folder(library);
        }
        self.took += began.elapsed();
    }

    /// Takes away the folder, for a pack that won't come in: nothing was replaced.
    fn discard(self) {
        if let Some(folder) = self.folder {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

fn copy_one(folder: &Path, wanted: Wanted) -> std::io::Result<Copied> {
    let Wanted { song, file, seen, changed } = wanted;
    // Before it is read, so a change made meanwhile shows as one.
    let stamp = file.as_deref().and_then(outside::stamp);
    let bytes = match &file {
        Some(file) => match std::fs::read(file) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && stamp.is_none() => None,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                let why = crate::i18n::t(
                    "notices.reason.not_allowed_to_read",
                    "SoftPresenter isn't allowed to read the file",
                );
                return Err(std::io::Error::other(why));
            }
            Err(e) => return Err(e),
        },
        None => None,
    };
    if let (Some(file), Some(bytes)) = (&file, &bytes) {
        let base = file.file_stem().unwrap_or_default().to_string_lossy();
        let ending = file.extension().unwrap_or_default().to_string_lossy();
        crate::write_beside(folder, &base, &ending, bytes, crate::whole_file::write_new)?;
    }
    let own = bytes.is_none() || changed || stamp != seen;
    if own {
        let json = sp_model::to_library_json(&song).into_bytes();
        if bytes.is_none_or(|bytes| bytes != json) {
            crate::write_beside(
                folder,
                &song.id.to_string(),
                load::SONG_EXTENSION,
                &json,
                crate::whole_file::write_new,
            )?;
        }
    }
    Ok(Copied { song, file, seen, stamp, own })
}

/// A pack's songs being copied. Dropped as the app ends, it stops after the song being copied
/// and waits for that, and what was copied is taken away with the opened pack: nothing was
/// replaced.
pub struct Copying {
    pub(crate) job: Option<u64>,
    /// When some of the pack's songs are in already: its name, how many, and how many it has.
    pub(crate) part: Option<(String, usize, usize)>,
    /// What the report of those is made of, for a quit: the pack is with the thread.
    pub(crate) gathered: Option<(Gathered, Brought)>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Copying {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A pack opened and what is to be done with it, waiting for its copies.
pub struct Waiting {
    pub job: Option<u64>,
    pub(crate) opened: Box<pack::Opened>,
    /// What is to come of its songs that are here already.
    pub(crate) how: How,
    /// How it stood to this computer as it was opened.
    pub(crate) look: Option<Look>,
    pub(crate) library: Option<Uuid>,
    pub(crate) kept: Kept,
    /// Its pictures and videos, once a thread has put them in the library.
    pub(crate) brought: Option<pack::Brought>,
    /// How far its songs are in.
    pub(crate) going: Progress,
}

impl Waiting {
    /// The rest of the pack won't come in. The copies stay if songs were gone over already.
    pub(crate) fn give_up(self) {
        let _ = std::fs::remove_dir_all(&self.opened.staging);
        if self.going.came() == 0 {
            self.kept.discard();
        }
    }
}

/// How far bringing a pack in got.
pub enum Step {
    /// It is in (or refused): the sentence that says so.
    Done(Result<String, String>),
    /// Its files are being put in the library, the songs it goes over copied, or its songs are
    /// coming in; [`App::pack_finished`] follows. The sentence for the window meanwhile, if there
    /// is one.
    Copying(String),
}

impl Step {
    /// The sentence that says how far it got.
    pub fn said(self) -> Result<String, String> {
        match self {
            Step::Done(result) => result,
            Step::Copying(said) => Ok(said),
        }
    }
}

impl App {
    /// Brings an opened pack in, once a thread has put its pictures and videos in the library and
    /// copied the songs it goes over.
    pub(crate) fn bring_in_pack(
        &mut self,
        opened: pack::Opened,
        how: How,
        look: Option<Look>,
        library: Option<Uuid>,
        job: Option<u64>,
    ) -> Step {
        // (Told of as the quit began: `stop_packs`.)
        if self.quitting.is_some() {
            let _ = std::fs::remove_dir_all(&opened.staging);
            return Step::Copying(String::new());
        }
        let going = Progress::of(&opened);
        self.go_on_with_pack(Waiting {
            going,
            job,
            opened: Box::new(opened),
            how,
            look,
            library,
            kept: Kept::default(),
            brought: None,
        })
    }

    /// A thread has made a pack's copies: what to do next.
    pub(crate) fn pack_songs_copied(&mut self, mut waiting: Waiting) -> Option<(Option<u64>, Result<String, String>)> {
        self.pack_is_back(&mut waiting);
        if self.quitting.is_some() {
            waiting.give_up();
            return None;
        }
        let job = waiting.job;
        match self.go_on_with_pack(waiting) {
            Step::Done(result) => Some((job, result)),
            Step::Copying(_) => None,
        }
    }

    /// The pack comes back from its thread, which has ended or is about to, with what was kept here of it.
    fn pack_is_back(&mut self, waiting: &mut Waiting) {
        if let Some(at) = self.packs_copying.iter().position(|copying| copying.job == waiting.job) {
            let mut copying = self.packs_copying.remove(at);
            waiting.going.gather_on(copying.gathered.take().map(|(gathered, _)| gathered));
        }
    }

    /// The thread making a pack's copies went wrong: the pack doesn't come in, or no more of it does,
    /// and that is said.
    pub(crate) fn pack_songs_not_copied(&mut self, mut waiting: Waiting) {
        self.pack_is_back(&mut waiting);
        if self.quitting.is_some() {
            waiting.give_up();
            return;
        }
        let (name, came) = (waiting.opened.name.clone(), waiting.going.here());
        let mut said = crate::file_import::went_wrong(&pack::shown(&name));
        if waiting.going.came() > 0 {
            self.pack_pass_over(&mut waiting.going);
            // The packs that wait are compared with what it brought.
            self.imports_in += 1;
            said = crate::i18n::tf(
                "notices.pack.went_wrong",
                "Something went wrong, so the rest of the pack was not imported: {pack}.",
                &[("pack", &crate::coming_in::part_in(&name, came, waiting.opened.songs.len()))],
            );
            if let Some(kept) = waiting.kept.where_words() {
                said = format!("{said} {kept}");
            }
        }
        self.pack_cut_short_is_in(waiting.going.take_gathered(), &waiting.going.cut_short(&name));
        let job = waiting.job;
        waiting.give_up();
        self.pack_finished(job, Err(said), crate::pack_in::Ended::default());
    }

    pub(crate) fn go_on_with_pack(&mut self, mut waiting: Waiting) -> Step {
        if waiting.brought.is_none() {
            return self.put_pack_files(waiting);
        }
        self.finish_saves();
        let mut wanted = self.songs_to_copy(&waiting);
        // With no window yet, there is nothing to keep going: copied here.
        while !wanted.is_empty() && waiting.kept.rounds < ROUNDS {
            waiting.kept.rounds += 1;
            if waiting.kept.folder.is_none()
                && let Some(library) = crate::bible_store::data_dir()
            {
                let date = crate::when::now().strftime("%Y-%m-%d").to_string();
                let folder = tidy_cli::backup_folder(&library, "Backup before replacing", &date);
                // Made now, so a second pack's copies get a folder of their own.
                match std::fs::create_dir_all(&folder) {
                    Ok(()) => waiting.kept.folder = Some(folder),
                    Err(error) => {
                        applog::problem("songs", &format!("no folder for a pack's copies: {error}"));
                        waiting.kept.why = Some(notices::write_problem(&error));
                    }
                }
            }
            if self.running.is_some() && waiting.kept.folder.is_some() {
                return self.copy_on_a_thread(waiting, wanted);
            }
            waiting.kept.copy(wanted, &AtomicBool::new(false));
            wanted = self.songs_to_copy(&waiting);
        }
        // Still changing: not replaced.
        for one in wanted {
            waiting.kept.leave_out(one.song.id, || {
                crate::i18n::t("notices.pack.still_changing", "still being changed").to_owned()
            });
        }
        self.pack_comes_in(waiting)
    }

    fn copy_on_a_thread(&mut self, mut waiting: Waiting, wanted: Vec<Wanted>) -> Step {
        waiting.job = waiting.job.or_else(|| Some(self.start_job()));
        let said = crate::i18n::tn(
            "notices.pack.copying",
            wanted.len() as u64,
            "Copying the {n} song the pack replaces first; the window says when the pack's songs are in.",
            "Copying the {n} songs the pack replaces first; the window says when the pack's songs are in.",
            &[],
        );
        // (Songs copied again take a moment: said once.)
        if waiting.kept.rounds == 1
            && let Some(running) = self.running.as_mut()
        {
            if let Some(job) = waiting.job {
                running.home_state.notices.under_way(job, &said);
            }
            running.home_state.notices.info(said.clone());
            running.home_window.request_redraw();
        }
        self.on_a_thread(waiting, |waiting, stop| {
            let again = if waiting.kept.rounds > 1 { " again" } else { "" };
            crate::file_import::pretend_import_panic(&format!("{}{again}", waiting.opened.name));
            if waiting.kept.rounds > 1 {
                crate::gear::here::stand_still("copies");
            }
            waiting.kept.copy(wanted, stop);
        });
        Step::Copying(said)
    }

    /// The pack's pictures and videos are put in the library, on a thread (here, when there is no
    /// window yet to keep going).
    fn put_pack_files(&mut self, mut waiting: Waiting) -> Step {
        let items: HashSet<Uuid> = self.show.media().iter().map(|item| item.id).collect();
        let themes: HashSet<Uuid> = self.themes.iter().map(|theme| theme.id).collect();
        let data = crate::bible_store::data_dir();
        let put = move |waiting: &mut Waiting, stop: &AtomicBool| {
            let opened = &waiting.opened;
            let put = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                data.map(|data| crate::import_ahead::pack_files(opened, &waiting.how, &items, &themes, &data, stop))
            }));
            if put.is_err() {
                applog::problem("pack", "putting the pack's pictures and videos in the library went wrong");
            }
            let none = || {
                let mut none = pack::Brought::ahead();
                none.settle();
                none
            };
            waiting.brought = Some(put.ok().flatten().unwrap_or_else(none));
            waiting.going.know_again(&waiting.opened);
        };
        if self.running.is_none() {
            put(&mut waiting, &AtomicBool::new(false));
            return self.go_on_with_pack(waiting);
        }
        waiting.job = waiting.job.or_else(|| Some(self.start_job()));
        self.on_a_thread(waiting, put);
        Step::Copying(String::new())
    }

    /// Does a part of bringing a pack in on a thread; [`App::pack_songs_copied`] goes on with it.
    fn on_a_thread(&mut self, mut waiting: Waiting, work: impl FnOnce(&mut Waiting, &AtomicBool) + Send + 'static) {
        let came = waiting.going.came();
        let part = (came > 0).then(|| (waiting.opened.name.clone(), waiting.going.here(), waiting.opened.songs.len()));
        let brought = waiting.going.cut_short(&waiting.opened.name);
        let gathered = waiting.going.take_gathered().map(|gathered| (gathered, brought));
        let job = waiting.job;
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, tx, waker) = (stop.clone(), self.pack_tx.clone(), self.waker.clone());
        let thread = std::thread::spawn(move || {
            // A fault in it is the pack's failure, and is said: Undo Import and the packs after it wait
            // for this one.
            let worked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&mut waiting, &stopped)));
            if stopped.load(Relaxed) {
                waiting.give_up();
                return;
            }
            let waiting = Box::new(waiting);
            let _ = tx.send(if worked.is_ok() { PackJob::Kept(waiting) } else { PackJob::NotKept(waiting) });
            if let Some(waker) = waker {
                let _ = waker.send_event(AppEvent::PackDone);
            }
        });
        self.packs_copying.push(Copying { job, part, gathered, stop, thread: Some(thread) });
    }

    /// The songs this pack is still to go over that have no copy, or one that is no longer what the
    /// app or the file has.
    fn songs_to_copy(&self, waiting: &Waiting) -> Vec<Wanted> {
        let ids = waiting.going.left.iter().map(|n| waiting.opened.songs[*n].id);
        // The one here that each goes over.
        let ids = ids.filter(|id| waiting.how.of(*id) == pack::Same::Replace).map(|id| waiting.how.with(id));
        let ids: Vec<Uuid> = ids.collect();
        if ids.is_empty() {
            return Vec::new();
        }
        let (places, unreadable) = (self.places_by_id(), self.unreadable_song_ids());
        let wanted = ids.into_iter().filter(|id| !unreadable.contains(id));
        wanted.filter_map(|id| self.pack_song_to_copy(&waiting.kept, id, *places.get(&id)?)).collect()
    }

    /// The library's song at a place, if a pack can't go over it before it is copied (again).
    pub(crate) fn pack_song_to_copy(&self, kept: &Kept, id: Uuid, at: usize) -> Option<Wanted> {
        let have = self.show.presentations().get(at)?;
        let file = self.sources.get(at).cloned().flatten().map(|path| load::song_file_for(&path));
        let writing = file.as_ref().is_some_and(|file| self.stamps.is_writing(file));
        let seen = file.as_ref().and_then(|file| self.stamps.last_seen(file));
        let stands = kept.songs.get(&id).is_some_and(|copied| {
            Arc::ptr_eq(&copied.song, have) && copied.file == file && (copied.own || (!writing && copied.seen == seen))
        });
        if stands || kept.failed.contains(&id) {
            return None;
        }
        let changed = writing || file.as_ref().is_none_or(|file| self.holds_changes(at, file));
        Some(Wanted { song: have.clone(), file, seen, changed })
    }

    /// Where each song of the library is, by its id: not a Bible passage, nor one deleted.
    pub(crate) fn places_by_id(&self) -> HashMap<Uuid, usize> {
        let removed = self.running.as_ref().map(|r| &r.home_state.removed_songs);
        let mut places = HashMap::new();
        for (at, song) in self.show.presentations().iter().enumerate() {
            if !self.bible_slots.contains(&at) && !removed.is_some_and(|removed| removed.contains(&at)) {
                places.entry(song.id).or_insert(at);
            }
        }
        places
    }

    /// The library's songs whose files can't be read.
    pub(crate) fn unreadable_song_ids(&self) -> Vec<Uuid> {
        let running = self.running.as_ref();
        running
            .map(|running| running.home_state.unreadable_songs.iter().filter_map(|u| u.id).collect())
            .unwrap_or_default()
    }

    /// When a pack's version of a song may be written over its file: only if the file is as it was
    /// copied, or as a save of the app's left it since (its version was copied then too). One
    /// changed outside since then is held, and asked about, as any is.
    pub(crate) fn pack_guard(&self, id: Uuid, file: &Path, kept: &Kept) -> writer::Guard {
        match kept.songs.get(&id) {
            Some(copied) if !self.stamps.is_writing(file) && self.stamps.last_seen(file) == copied.seen => {
                writer::Guard::Unchanged(copied.stamp)
            }
            _ => self.stamps.guard(file),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(dir: &Path, count: usize) -> Vec<Wanted> {
        let words = "Morning on the water, slow and wide\nLights along the harbour wall\n\n".repeat(12);
        (0..count)
            .map(|n| {
                let song = Arc::new(sp_model::parse_song_text(&format!("Song {n}"), &words));
                let file = dir.join(format!("{}.{}", song.id, load::SONG_EXTENSION));
                std::fs::write(&file, sp_model::to_library_json(&song)).unwrap();
                Wanted { song, seen: outside::stamp(&file), file: Some(file), changed: false }
            })
            .collect()
    }

    fn in_folder(dir: &Path) -> Kept {
        let folder = dir.join("Backup before replacing 2026-12-23");
        std::fs::create_dir_all(&folder).unwrap();
        Kept { folder: Some(folder), ..Kept::default() }
    }

    fn files(kept: &Kept) -> usize {
        std::fs::read_dir(kept.folder.as_ref().unwrap()).unwrap().count()
    }

    #[test]
    fn five_hundred_songs_are_copied() {
        let dir = whole_file::tests::TestDir::new("before-replacing");
        let mut kept = in_folder(&dir.0);
        kept.copy(songs(&dir.0, 500), &AtomicBool::new(false));
        println!("500 songs copied in {} ms", kept.took.as_millis());
        assert_eq!((files(&kept), kept.songs.len(), kept.failed.len()), (500, 500, 0));
    }

    /// The app's version goes beside the file's where the two differ, and a song that can't be
    /// copied doesn't keep the others from it.
    #[test]
    fn what_the_file_does_not_hold_is_copied_too_and_one_that_fails_is_left_out() {
        let dir = whole_file::tests::TestDir::new("before-replacing-own");
        let mut kept = in_folder(&dir.0);
        let mut wanted = songs(&dir.0, 5);
        let ids: Vec<Uuid> = wanted.iter().map(|one| one.song.id).collect();
        // 0: as its file. 1: changed in the app. 2: damaged outside. 3: its file gone. 4: a folder there.
        let mut changed = (*wanted[1].song).clone();
        changed.title = "Changed here".to_owned();
        (wanted[1].song, wanted[1].changed) = (Arc::new(changed), true);
        std::fs::write(wanted[2].file.as_ref().unwrap(), "rubbish").unwrap();
        std::fs::remove_file(wanted[3].file.as_ref().unwrap()).unwrap();
        std::fs::remove_file(wanted[4].file.as_ref().unwrap()).unwrap();
        std::fs::create_dir(wanted[4].file.as_ref().unwrap()).unwrap();
        kept.copy(wanted, &AtomicBool::new(false));
        assert_eq!(files(&kept), 1 + 2 + 2 + 1);
        assert_eq!(kept.failed, [ids[4]]);
        let own = ids.iter().map(|id| kept.songs.get(id).map(|copied| copied.own)).collect::<Vec<_>>();
        assert_eq!(own, [Some(false), Some(true), Some(true), Some(true), None]);
        // Told to stop, it copies no more, and what is there goes.
        let folder = kept.folder.clone().unwrap();
        kept.copy(songs(&dir.0, 3), &AtomicBool::new(true));
        assert_eq!(files(&kept), 6);
        kept.discard();
        assert!(!folder.exists());
    }
}
