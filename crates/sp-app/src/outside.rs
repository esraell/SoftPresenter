//! Songs and themes changed outside the app (by a person, a script or an agent). The app
//! remembers each file's modification time and size from when it read or last wrote it, so it
//! can tell a file changed since:
//! - it never saves over such a file; it offers Reload (take the file's version) or Keep mine
//!   (write the app's version over it);
//! - a changed song or theme comes in by itself within a few seconds, and a song at once when it
//!   is opened, unless it is on screen, open in an editor, or holds changes not yet saved (then
//!   Reload is offered instead).
//!
//! The library's folders are looked at every two seconds on a thread of their own (`look`), and
//! what it finds is taken in on the window's thread, which reads no file for it
//! (`outside_changes.rs`).
//!
//! The app's own saves are written a moment later, on the library writer's thread (`writer`):
//! while one of a file is on its way, the file counts as unchanged (what is on disk is about to
//! be the app's), and once it is written, its stamp is the one the writer found straight after.
//!
//! A file written again within the disk's step ([`STEP`]) can keep its date, and its size too. So
//! what the app wrote, or read just after it changed, is noted with a sum of what it holds:
//! - the look reads each such file once more, when that time has passed: from then on a change gets
//!   another date. Files at rest are never read for this;
//! - a save reads the file it is about to replace, if it was so noted, and leaves it if it differs.
//!
//! What this doesn't find: a later change by a program that puts the old date back and keeps the
//! size, except before a save of a file noted so; and a change in the moment between that reading
//! and the replacing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

use crate::writer::Guard;

pub mod look;

/// A change made this soon after a file's date may leave it the same date: disks keep dates in
/// steps, the coarsest (FAT, on USB sticks and cards) in steps of 2 s; and half a second to spare.
pub const STEP: Duration = Duration::from_millis(2500);

/// How a file is: its modification time and size, and, only where these might not tell a change
/// made in a moment ([`STEP`]), what it holds, as a sum of it (SHA-256). Set beside one another with
/// [`same`]: `==` takes one with the sum and one without for different.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    date: SystemTime,
    size: u64,
    holds: Option<[u8; 32]>,
}

impl Stamp {
    pub fn new(date: SystemTime, size: u64) -> Stamp {
        Stamp { date, size, holds: None }
    }

    /// With what the file holds: the app has just written it, or read it as it changed.
    pub fn holding(self, bytes: &[u8]) -> Stamp {
        Stamp { holds: Some(Sha256::digest(bytes).into()), ..self }
    }

    /// Of a file read just now (`bytes`): with what it holds if it may still change and keep its
    /// date. A date ahead of this computer's clock says nothing of that, so then too.
    pub fn just_read(self, bytes: &[u8]) -> Stamp {
        if self.date_tells() { self } else { self.holding(bytes) }
    }

    fn date_tells(&self) -> bool {
        SystemTime::now().duration_since(self.date).is_ok_and(|age| age >= STEP)
    }

    /// Whether what the file holds is noted too.
    pub fn is_close(&self) -> bool {
        self.holds.is_some()
    }

    /// Whether a file read as `bytes` holds what is noted here. Not known to with nothing noted.
    pub fn held(&self, bytes: &[u8]) -> bool {
        self.holds.is_some_and(|holds| holds == <[u8; 32]>::from(Sha256::digest(bytes)))
    }

    /// Whether the two have one date and one size.
    fn same_date(&self, other: &Stamp) -> bool {
        self.date == other.date && self.size == other.size
    }

    /// Whether the file still holds what is noted here, which is read for it. With nothing noted,
    /// it does: its date and size tell.
    pub fn still_holds(&self, path: &Path) -> std::io::Result<bool> {
        let Some(holds) = self.holds else { return Ok(true) };
        Ok(holds == <[u8; 32]>::from(Sha256::digest(std::fs::read(path)?)))
    }
}

/// Whether a file was the same at two looks (`None`: there was none): by its date and size, and by
/// what it held where both know.
pub fn same(a: Option<Stamp>, b: Option<Stamp>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.same_date(&b) && a.holds.zip(b.holds).is_none_or(|(a, b)| a == b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// The stamp of a file as it is now, or `None` when there is no such file.
pub fn stamp(path: &Path) -> Option<Stamp> {
    stamp_of(&std::fs::metadata(path).ok()?)
}

/// The stamp of a file from what the system said of it (`std::fs::metadata`), the way [`stamp`]
/// takes it: `None` for anything that isn't a file. For a file read already, so the system
/// isn't asked twice (the library's songs at start, `load::Loaded::stamp`).
pub fn stamp_of(meta: &std::fs::Metadata) -> Option<Stamp> {
    if !meta.is_file() {
        return None;
    }
    Some(Stamp::new(meta.modified().ok()?, meta.len()))
}

/// The stamp of a file the app has read just before, read again for it if it may still change and
/// keep its date ([`Stamp::just_read`]).
fn stamp_just_read(path: &Path) -> Option<Stamp> {
    let stamp = stamp(path)?;
    let read = if stamp.date_tells() { None } else { std::fs::read(path).ok() };
    Some(read.map_or(stamp, |bytes| stamp.holding(&bytes)))
}

/// A file's text, with its stamp from before it was read ([`Stamp::just_read`]).
pub fn read_text(path: &Path) -> std::io::Result<(String, Option<Stamp>)> {
    let stamp = stamp(path);
    let text = crate::whole_file::read_text_most(path, crate::whole_file::LARGEST_OWN)?;
    let stamp = stamp.map(|stamp| stamp.just_read(text.as_bytes()));
    Ok((text, stamp))
}

/// How a file is now, beside how the app last saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    /// As the app last read or wrote it (or there was none and there is none).
    Same,
    /// Written since, or made where there was none.
    Changed,
    /// Gone since.
    Gone,
}

/// The stamps of the files the app read or wrote, and the files it is writing.
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Stamps {
    seen: HashMap<PathBuf, Stamp>,
    /// Files with a save of the app's on its way, by the number the writer gave the last one.
    writing: HashMap<PathBuf, u64>,
    /// Files that hold something else than the app last saw, though their date and size are the same.
    other: HashSet<PathBuf>,
    /// Tells the look at the folders each stamp noted.
    tell: look::Tell,
}

impl Stamps {
    /// Notes how the file is now, as the app has just read it.
    pub fn note(&mut self, path: &Path) {
        self.set(path, stamp_just_read(path));
    }

    /// Notes how the file was as the app read it, from the stamp taken with the read
    /// ([`stamp_of`]; `None`: no such file), without asking the system again.
    pub fn note_as(&mut self, path: &Path, stamp: Option<Stamp>) {
        self.set(path, stamp);
    }

    /// Every stamp noted so far, for the look at the folders, which is told each one noted from
    /// here on through what `start` gives.
    pub fn followed_by<T>(
        &mut self,
        start: impl FnOnce(HashMap<PathBuf, Stamp>) -> std::io::Result<(look::Tell, T)>,
    ) -> std::io::Result<T> {
        let (tell, rest) = start(self.seen.clone())?;
        self.tell = tell;
        Ok(rest)
    }

    fn set(&mut self, path: &Path, now: Option<Stamp>) {
        self.tell.seen(path, now);
        self.other.remove(path);
        match now {
            Some(now) => self.seen.insert(path.to_path_buf(), now),
            None => self.seen.remove(path),
        };
    }

    /// The file was found to be other than the app last saw it. Kept only when its date and size
    /// don't say so ([`Self::check`] asks for those alone).
    pub fn found_other(&mut self, path: &Path, found: Option<Stamp>) {
        if self.last_seen(path).zip(found).is_some_and(|(last, found)| last.same_date(&found)) {
            self.other.insert(path.to_path_buf());
        }
    }

    /// How the file is now, beside how the app last saw it. A file the app is writing is as the
    /// app has it. Reads nothing (the window's thread asks): a change that left the file its date
    /// and size is found by the look at the folders and, before a save, by the writer.
    pub fn check(&self, path: &Path) -> Now {
        if self.writing.contains_key(path) {
            return Now::Same;
        }
        match (self.seen.get(path), stamp(path)) {
            (Some(then), Some(now)) if then.same_date(&now) && !self.other.contains(path) => Now::Same,
            (None, None) => Now::Same,
            (Some(_), None) => Now::Gone,
            _ => Now::Changed,
        }
    }

    /// The file's stamp as the app last saw it (`None`: there was none).
    pub fn last_seen(&self, path: &Path) -> Option<Stamp> {
        self.seen.get(path).copied()
    }

    /// Whether a file looked at on another thread, meanwhile, was changed outside the app: `found`
    /// is its stamp as found there, `then` what the app had last seen before ([`Self::last_seen`]).
    /// Not by a save of the app's own since, or one on its way. A file gone isn't one changed.
    /// Doesn't ask the system.
    pub fn found_changed(&self, path: &Path, then: Option<Stamp>, found: Option<Stamp>) -> bool {
        found.is_some() && !self.writing.contains_key(path) && !same(found, then) && !same(found, self.last_seen(path))
    }

    /// Whether a difference the look at the folders found is still one: the app has neither read
    /// nor written the file since the look was told of it, and isn't writing it. Doesn't ask the
    /// system.
    pub fn still_differs(&self, change: &look::Change) -> bool {
        let last = self.last_seen(&change.path);
        !self.writing.contains_key(&change.path) && same(last, change.then) && !same(last, change.found)
    }

    /// Whether a save of the app's is on its way to the file.
    pub fn is_writing(&self, path: &Path) -> bool {
        self.writing.contains_key(path)
    }

    /// When a save of the file may go ahead: only if it is still as the app last saw it, or, with
    /// a save of it still on its way, as that save leaves it.
    pub fn guard(&self, path: &Path) -> Guard {
        if self.writing.contains_key(path) { Guard::AsLeft } else { Guard::Unchanged(self.seen.get(path).copied()) }
    }

    /// Has the writer take files of the app's own away for good, with `job`, once everything handed over
    /// before is done. Until that is over they count as being written, and then as gone, whatever a save
    /// before it says after this was asked for: a song or theme that has the name again is a new file.
    /// One that is still there then (it couldn't be deleted, or changed outside) stays as the app knew it.
    pub fn delete(
        &mut self,
        writer: &crate::writer::Writer,
        files: Vec<PathBuf>,
        job: impl FnOnce(&crate::writer::AsLeft<'_>) -> Result<(), String> + Send + 'static,
    ) {
        let guarded = files.iter().map(|file| (file.clone(), self.guard(file))).collect();
        let seq = writer.delete(guarded, job);
        for file in &files {
            self.writing(file, seq);
        }
    }

    /// A save of the file was handed to the writer, which numbered it `seq`.
    pub fn writing(&mut self, path: &Path, seq: u64) {
        self.writing.insert(path.to_path_buf(), seq);
    }

    /// A save of the file (or its [`Stamps::delete`]) ended: written, leaving the file as `now` says (`Some`), or not
    /// (`None`: the file is as it was). Keep successful stamps even when a newer save is
    /// pending, so that if the newer save fails, its retry uses what the earlier one wrote.
    /// The file still counts as being written until the last save handed over ends.
    pub fn written(&mut self, path: &Path, seq: u64, now: Option<Option<Stamp>>) {
        let Some(&last) = self.writing.get(path) else { return };
        if seq > last {
            return;
        }
        if seq == last {
            self.writing.remove(path);
        }
        if let Some(now) = now {
            self.set(path, now);
        }
    }
}

/// Something the app is waiting on a choice for: a song or theme changed outside it, a
/// device that wants to show its screen (by the number the receiving program gave it), the
/// one-time notice that anonymous reports are on, or the songs of a drop held back from the
/// playlist they were dropped on (by the drop's number, `file_drop::DroppedSongs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Waiting {
    Song(usize),
    Theme(usize),
    Mirror(u64),
    Reports,
    /// Whether many pictures and videos added from a drive are copied into the library (`library_copies`).
    Copies,
    Drop(u64),
    /// The notice offering the original layout of a two-language import.
    AsWritten(u64),
    /// The notice that a file came in as slides, some of them to check, with its key that brings it
    /// in as pictures too (by the notice's number, `as_pictures`).
    AsPictures(u64),
    /// The notice that songs are still being read, with its Stop (by the work's number, `bringing`).
    Import(u64),
    /// The notice that slides are being made, gone once they are (by the notice's number).
    MakingSlides(u64),
    /// A song pack opened, before anything of it comes in (by its job).
    Pack(u64),
    /// That question answered with its window, where what is in the pack is seen first.
    LookInPack(u64),
    /// The notice that a song pack is in, with its Go to It (by the notice's number).
    Playlist(u64),
    /// Its See Songs, and its Undo.
    SeeSongs(u64),
    TakeBack(u64),
    /// The notice that a song pack was saved, with its Show in Finder.
    SavedFile(u64),
    /// The notice that no camera can be used (`camera_access`).
    Camera,
    /// The notice that the screens are drawn in software (`slow_screens`).
    SlowScreens,
    /// An AI assistant's command waiting on the person's yes (by its question's number,
    /// `mcp::confirm`).
    Agent(u64),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_written_or_removed_since_is_told_apart_from_one_left_alone() {
        let dir = crate::test_folder::folder().join(format!("sp-outside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("song.sppres");
        let mut stamps = Stamps::default();
        assert_eq!(stamps.check(&song), Now::Same, "none then, none now");
        std::fs::write(&song, "one").unwrap();
        assert_eq!(stamps.check(&song), Now::Changed, "made since");
        stamps.note(&song);
        assert_eq!(stamps.check(&song), Now::Same);
        std::fs::write(&song, "a longer one").unwrap();
        assert_eq!(stamps.check(&song), Now::Changed, "written since");
        stamps.note(&song);
        std::fs::remove_file(&song).unwrap();
        assert_eq!(stamps.check(&song), Now::Gone);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A stamp from what the system said as a file was read is the one [`stamp`] takes of it, and
    /// noting it is noting the file: a folder has none, as with `stamp`.
    #[test]
    fn a_stamp_taken_with_a_read_is_the_one_a_look_takes() {
        let dir = crate::test_folder::folder().join(format!("sp-outside-read-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("song.sppres");
        std::fs::write(&song, "read at the start").unwrap();
        let read = stamp_of(&std::fs::metadata(&song).unwrap());
        assert!(read.is_some());
        assert_eq!(read, stamp(&song));
        let (mut taken, mut looked) = (Stamps::default(), Stamps::default());
        taken.note_as(&song, read);
        looked.note(&song);
        assert!(same(taken.last_seen(&song), looked.last_seen(&song)));
        assert_eq!(taken.check(&song), Now::Same);
        std::fs::write(&song, "changed since it was read").unwrap();
        assert_eq!(taken.check(&song), Now::Changed);
        assert_eq!(stamp_of(&std::fs::metadata(&dir).unwrap()), None);
        assert_eq!(stamp(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What a file held counts only where both looks know it: a look that read nothing never makes a
    /// file changed. It is noted while the file could change again and keep its date.
    #[test]
    fn what_a_file_held_tells_only_files_of_one_date_apart() {
        let at = |ago: Duration| Stamp::new(SystemTime::now() - ago, 3);
        let was = at(Duration::from_secs(60));
        assert!(same(Some(was), Some(was.holding(b"one"))) && same(Some(was.holding(b"one")), Some(was)));
        assert!(same(Some(was.holding(b"one")), Some(was.holding(b"one"))));
        assert!(!same(Some(was.holding(b"one")), Some(was.holding(b"two"))));
        assert!(!same(Some(was), None) && !same(None, Some(was)) && same(None, None));
        assert!(!same(Some(was.holding(b"one")), Some(at(Duration::from_secs(50)).holding(b"one"))), "another date");
        assert!(!was.just_read(b"one").is_close(), "its date tells");
        assert!(at(Duration::ZERO).just_read(b"one").is_close());
        let ahead = Stamp::new(SystemTime::now() + Duration::from_secs(600), 3);
        assert!(ahead.just_read(b"one").is_close(), "another computer's clock");
        // Found to hold something else, it is changed until the app has it again.
        let dir = crate::test_folder::folder().join(format!("sp-outside-other-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("song.sppres");
        std::fs::write(&song, "one").unwrap();
        let mut stamps = Stamps::default();
        stamps.note(&song);
        assert!(stamps.last_seen(&song).unwrap().is_close(), "written just now");
        stamps.found_other(&song, Some(at(Duration::from_secs(50))));
        assert_eq!(stamps.check(&song), Now::Same, "of another date: the file itself is asked for that");
        stamps.found_other(&song, stamp(&song));
        assert_eq!(stamps.check(&song), Now::Changed);
        stamps.note(&song);
        assert_eq!(stamps.check(&song), Now::Same);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file looked at on another thread is told apart from the app's own saves made meanwhile.
    #[test]
    fn a_file_looked_at_meanwhile_is_changed_only_when_the_app_didnt_write_it() {
        let song = Path::new("song.sppres");
        let at = |seconds, size| Some(Stamp::new(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds), size));
        let mut stamps = Stamps::default();
        stamps.note_as(song, at(1, 10));
        let then = stamps.last_seen(song);
        assert_eq!(then, at(1, 10));
        assert!(!stamps.found_changed(song, then, at(1, 10)), "as the app last saw it");
        assert!(stamps.found_changed(song, then, at(2, 20)), "written by another program");
        assert!(!stamps.found_changed(song, then, None), "gone");
        assert!(stamps.found_changed(song, None, at(2, 20)), "made where there was none");
        // The app saves it while it is looked at: on its way, and written.
        stamps.writing(song, 1);
        assert!(!stamps.found_changed(song, then, at(2, 20)));
        stamps.written(song, 1, Some(at(2, 20)));
        assert!(!stamps.found_changed(song, then, at(2, 20)), "found as the app wrote it");
        assert!(!stamps.found_changed(song, then, at(1, 10)), "found before the app wrote it");
        assert!(stamps.found_changed(song, then, at(3, 30)));
    }

    #[test]
    fn the_apps_own_saves_on_their_way_are_never_taken_for_changes_made_outside() {
        use crate::writer::{Done, Kind, Save, Writer};
        let dir = crate::test_folder::folder().join(format!("sp-outside-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("song.sppres");
        std::fs::write(&song, "read at the start").unwrap();
        let mut stamps = Stamps::default();
        stamps.note(&song);
        let read = stamp(&song);
        let as_it_is = |stamps: &Stamps| match stamps.guard(&song) {
            Guard::Unchanged(then) => then.is_some() && same(then, stamp(&song)),
            _ => false,
        };
        assert!(as_it_is(&stamps), "saved only over the file as read");
        // Two saves handed over, one after the other.
        stamps.writing(&song, 1);
        assert_eq!(stamps.guard(&song), Guard::AsLeft, "a save behind another of the app's");
        stamps.writing(&song, 2);
        // The writer writes the first; the app hasn't been told yet.
        let writer = Writer::start(|| {});
        writer.write(Save::new(song.clone(), Kind::Song, Guard::Any, || b"the app's first save".to_vec()));
        writer.drain();
        let first = writer.finished().into_iter().find_map(|done| match done {
            Done::Written { stamp, .. } => Some(stamp),
            _ => None,
        });
        assert!(first.is_some_and(|first| first != read), "the file on disk is new");
        assert_eq!(stamps.check(&song), Now::Same, "the app's own save, not a change made outside");
        // The first ending still leaves the second on its way.
        stamps.written(&song, 1, first);
        assert!(stamps.is_writing(&song));
        assert_eq!(stamps.check(&song), Now::Same);
        // The second fails. Its retry can still write over the first one's file.
        stamps.written(&song, 2, None);
        assert!(!stamps.is_writing(&song));
        assert_eq!(stamps.check(&song), Now::Same, "a failed second save still leaves the first save on disk");
        assert!(as_it_is(&stamps), "the retry may write over the first save");
        stamps.writing(&song, 3);
        // The retry, written, is how the app last saw the file.
        std::fs::write(&song, "the app's second save, longer").unwrap();
        stamps.written(&song, 3, Some(stamp(&song)));
        assert!(!stamps.is_writing(&song));
        assert_eq!(stamps.check(&song), Now::Same);
        assert!(as_it_is(&stamps));
        // A change made outside afterwards is seen.
        std::fs::write(&song, "changed by someone else").unwrap();
        assert_eq!(stamps.check(&song), Now::Changed);
        // A save that ended unwritten (kept from that change, or failed) leaves the last stamp.
        stamps.writing(&song, 4);
        stamps.written(&song, 4, None);
        assert_eq!(stamps.check(&song), Now::Changed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
