//! Whether a file being added is in the media bin already, by its copy in the library (`library_copies`), and
//! whether that copy is still there: the file added again brings back an item whose copy is gone.
//!
//! The drives are asked on threads of their own, one for each, all at once: a share that has gone may never
//! answer, and the window can't wait for it, nor can Clear and Next. So it waits only while answers keep
//! coming, and never for long. What isn't known in time counts as not in the bin, and a drive that still owes
//! an answer isn't asked again.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use sp_model::Uuid;

use crate::bundle::FileMark;
use crate::library_copies::{CopiedFrom, drive_of};

/// How long the window waits for the next answer, whichever drive gives it, and how long for them all, however
/// many files are added together.
const NEXT_WITHIN: Duration = Duration::from_millis(250);
const ALL_WITHIN: Duration = Duration::from_secs(1);

/// An item with a copy: its id, the copy, and what the file was that it was made of.
type Copied = (Uuid, PathBuf, FileMark);

/// The items with a copy, by the file it was made of.
#[derive(Debug, Default)]
pub(crate) struct MadeOf(HashMap<PathBuf, Vec<Copied>>);

impl MadeOf {
    pub(crate) fn note(&mut self, id: Uuid, copy: &Path, from: &CopiedFrom) {
        self.0.entry(from.path.clone()).or_default().push((id, copy.to_owned(), from.file));
    }
}

/// The item a file being added is the original of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Original {
    pub(crate) id: Uuid,
    /// The item's copy isn't there any more.
    pub(crate) copy_gone: bool,
}

/// Which of the files being added are originals, as far as their drives have said.
#[derive(Debug, Default)]
pub(crate) struct Originals(HashMap<PathBuf, Original>);

impl Originals {
    pub(crate) fn of(&self, file: &Path) -> Option<Original> {
        self.0.get(file).copied()
    }
}

/// The drives asked that haven't answered yet, each with whether its thread is back.
#[derive(Debug, Default)]
pub(crate) struct Drives(Vec<(PathBuf, Arc<AtomicBool>)>);

/// Says that a drive's thread is back as it goes, however it ends.
struct Back(Arc<AtomicBool>);

impl Drop for Back {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// How a file is now.
type Look = fn(&Path) -> std::io::Result<FileMark>;

fn look(file: &Path) -> std::io::Result<FileMark> {
    crate::bringing::window_reads("a file added looked at");
    std::fs::symlink_metadata(file).map(|meta| FileMark::of(&meta))
}

impl Drives {
    /// Which of `files` the items `made` have copies of.
    pub(crate) fn originals(&mut self, files: &[PathBuf], made: MadeOf) -> Originals {
        self.ask(files, made, look, (NEXT_WITHIN, ALL_WITHIN))
    }

    /// The same, looking at each file with `look`, and waiting for `next` and for `all` at most.
    fn ask(&mut self, files: &[PathBuf], mut made: MadeOf, look: Look, (next, all): (Duration, Duration)) -> Originals {
        self.0.retain(|(_, back)| !back.load(Ordering::Acquire));
        let mut by_drive: HashMap<PathBuf, Vec<(PathBuf, Vec<Copied>)>> = HashMap::new();
        for (file, copied) in files.iter().filter_map(|file| made.0.remove_entry(file)) {
            by_drive.entry(drive_of(&file)).or_default().push((file, copied));
        }
        by_drive.retain(|drive, _| !self.0.iter().any(|(silent, _)| silent == drive));
        let mut originals = Originals::default();
        if by_drive.is_empty() {
            return originals;
        }
        let until = Instant::now() + all;
        let (tx, found) = channel();
        for (drive, asked) in by_drive {
            let (back, tx) = (Arc::new(AtomicBool::new(false)), tx.clone());
            let done = Arc::clone(&back);
            let work = move || {
                // (Said before `tx` goes, so whoever has heard everything finds the drive free.)
                let _back = Back(done);
                for (file, copied) in asked {
                    // (Said of each, also of one that is no original: the drive answers.)
                    let original = original(&file, &copied, look);
                    if tx.send((file, original)).is_err() {
                        // Nobody waits any more.
                        return;
                    }
                }
            };
            if std::thread::Builder::new().name("added again".to_owned()).spawn(work).is_ok() {
                self.0.push((drive, back));
            }
        }
        drop(tx);
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let Ok((file, original)) = found.recv_timeout(left.min(next)) else { break };
            originals.0.extend(original.map(|original| (file, original)));
            if left.is_zero() {
                break;
            }
        }
        originals
    }
}

/// The item among `copied` whose copy was made of this file as it is now: one whose copy is gone first.
fn original(file: &Path, copied: &[Copied], look: Look) -> Option<Original> {
    let now = look(file).ok()?;
    let gone = |copy: &Path| look(copy).is_err_and(|e| e.kind() == ErrorKind::NotFound);
    let same = copied.iter().filter(|(.., was)| now.same(*was));
    let same: Vec<Original> = same.map(|(id, copy, _)| Original { id: *id, copy_gone: gone(copy) }).collect();
    same.iter().find(|item| item.copy_gone).or(same.first()).copied()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    const LONG: Duration = Duration::from_secs(60);

    fn made(copies: &[(u128, &Path, &Path, FileMark)]) -> MadeOf {
        let mut made = MadeOf::default();
        for (id, copy, path, file) in copies {
            made.note(Uuid::from_u128(*id), copy, &CopiedFrom { path: path.to_path_buf(), file: *file });
        }
        made
    }

    /// The file an item's copy was made of is that item's when it is added again, and its item is told to have
    /// lost its copy when that is gone. One of its name that has changed is another.
    #[test]
    fn a_file_added_again_is_found_by_its_copy_unless_it_has_changed() {
        let dir = crate::bundle::tests::TempDir::new("again");
        let (stick, first, second) = (dir.0.join("Sky.png"), dir.0.join("First.png"), dir.0.join("Second.png"));
        for file in [&stick, &first, &second] {
            std::fs::write(file, "sky").unwrap();
        }
        let mark = look(&stick).unwrap();
        let ask = |file: &Path| {
            let made = made(&[(1, &first, &stick, mark), (2, &second, &stick, mark)]);
            Drives::default().ask(&[file.to_owned()], made, look, (LONG, LONG)).of(file)
        };
        let original = |id, copy_gone| Some(Original { id: Uuid::from_u128(id), copy_gone });
        assert_eq!(ask(&stick), original(1, false));
        assert_eq!(ask(&dir.0.join("Sea.png")), None);
        std::fs::remove_file(&second).unwrap();
        assert_eq!(ask(&stick), original(2, true), "the one that needs it");
        std::fs::write(&stick, "another sky").unwrap();
        assert_eq!(ask(&stick), None, "saved again");
    }

    static ASKED: AtomicUsize = AtomicUsize::new(0);
    static ANSWERS: AtomicBool = AtomicBool::new(false);
    const MARK: FileMark = FileMark { size: 3, changed: 1 };

    fn hangs(file: &Path) -> std::io::Result<FileMark> {
        if file.to_string_lossy().contains("Hung") {
            ASKED.fetch_add(1, Ordering::SeqCst);
            while !ANSWERS.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(MARK)
    }

    /// Many files from a share that never answers hold the window up once, not each, by one thread; what
    /// another drive says counts. The share isn't asked again before it has answered.
    #[test]
    fn a_share_that_never_answers_is_waited_for_once() {
        let (share, stick) = match cfg!(windows) {
            true => (r"\\nas\media\", r"E:\"),
            false => ("/Volumes/Share/", "/Volumes/Stick/"),
        };
        let mut files: Vec<PathBuf> = (0..20).map(|n| PathBuf::from(format!("{share}Hung {n}.png"))).collect();
        files.push(PathBuf::from(format!("{stick}Sky.png")));
        let copy = Path::new("/library/Media/Copy.png");
        let all = || {
            let copies: Vec<_> = (1..).zip(&files).map(|(id, file)| (id, copy, file.as_path(), MARK)).collect();
            made(&copies)
        };
        let mut drives = Drives::default();
        let began = Instant::now();
        let found = drives.ask(&files, all(), hangs, (Duration::from_secs(1), LONG));
        assert!(began.elapsed() < Duration::from_secs(10), "not once for each");
        assert!(found.of(&files[20]).is_some() && found.0.len() == 1, "{found:?}");
        assert_eq!(drives.ask(&files, all(), hangs, (Duration::from_secs(1), LONG)).0.len(), 1);
        assert_eq!(ASKED.load(Ordering::SeqCst), 1, "one thread, and one question");
        // It answers after all.
        ANSWERS.store(true, Ordering::SeqCst);
        let began = Instant::now();
        while !drives.0.iter().all(|(_, back)| back.load(Ordering::Acquire)) {
            assert!(began.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(drives.ask(&files, all(), hangs, (LONG, LONG)).0.len(), 21);
    }

    /// Many files from a slow share that answers are all known, though they take longer together than the wait
    /// for one; and the wait for them all has an end.
    #[test]
    fn many_files_from_a_slow_share_are_waited_for_while_it_answers() {
        fn slow(_: &Path) -> std::io::Result<FileMark> {
            std::thread::sleep(Duration::from_millis(5));
            Ok(MARK)
        }
        let files: Vec<PathBuf> = (0..200).map(|n| PathBuf::from(format!("/Volumes/Share/{n}.png"))).collect();
        let copy = Path::new("/library/Media/Copy.png");
        let all = || {
            let copies: Vec<_> = (1..).zip(&files).map(|(id, file)| (id, copy, file.as_path(), MARK)).collect();
            made(&copies)
        };
        let next = Duration::from_millis(500);
        let began = Instant::now();
        assert_eq!(Drives::default().ask(&files, all(), slow, (next, LONG)).0.len(), 200);
        assert!(began.elapsed() > next, "longer than the wait for one");
        let some = Drives::default().ask(&files, all(), slow, (next, Duration::from_millis(100))).0.len();
        assert!(some < 200, "not for ever: {some}");
    }
}
