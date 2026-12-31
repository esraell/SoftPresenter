//! The look at the library's files for changes made outside the app, on a thread of its own: a
//! song or theme written, added or deleted by a person, a script or a synced folder is found
//! within a few seconds, without the song being opened.
//!
//! - Every [`EVERY`] the Songs and Themes folders are listed, with each file's time and size, and
//!   set beside how the app last saw each file ([`super::Stamps`] tells this thread as it notes
//!   one). Nothing is read, and the window's thread isn't woken, while nothing differs.
//! - A file that differs is taken once it has stayed the same for [`SETTLED`]. A song or theme is
//!   then read here, never on the window's thread, and counts only if the file is still the same
//!   after the read. One that can't be read (half written, say) is said once, for the log, and
//!   looked at again when it changes.
//! - A file the app wrote, or read just after it changed, may have been changed again and kept its
//!   date and size ([`super::STEP`]). Such a file is read once when that time has passed, and is
//!   taken as any other if it holds something else ([`Look::read_again`]).
//! - A file is gone only when its folder could be listed in full: a folder that isn't there (a
//!   disk or a synced folder away) says nothing of its files.
//! - A song file whose name changed only in upper and lower case is gone under its old name, though
//!   most disks of Macs and Windows still answer to that name: the folder's list has the new one.
//! - A look that takes long (a library of thousands of songs, a slow network disk) makes the next
//!   one wait longer ([`next_in`]): up to ten seconds for a look of up to 50 ms. One slow look
//!   among quick ones doesn't ([`Pace`]).
//!   Nothing ever waits for this thread, at quit neither.
//!
//! What becomes of a change is decided on the window's thread (`outside_changes.rs`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use super::{STEP, Stamp, same, stamp, stamp_of};

/// How often the folders are looked at.
pub const EVERY: Duration = Duration::from_secs(2);

/// How long a file must stay the same before it is taken.
pub const SETTLED: Duration = Duration::from_secs(1);

/// A look takes at most one part in this many of the thread's time.
const SHARE: u32 = 200;

/// A look takes at most one part in this many while that puts the next one no further off than
/// [`UNHURRIED`]: a library of thousands of songs on a quick disk, whose look takes 10 to 20 ms.
/// At one part in [`SHARE`] such a look came every 2 to 4 seconds and took half a hundredth of
/// a processor for as long as the app ran (16 ms every 3.2 s with 6,000 songs on a Windows PC,
/// where the whole app at rest took 1.1 hundredths).
const LIGHT_SHARE: u32 = 500;

/// The longest the lighter share ([`LIGHT_SHARE`]) puts the next look off. A change made
/// outside is found this much later at most, plus [`SETTLED`]; a look so slow that [`SHARE`]
/// alone puts the next one further off than this (50 ms and more) comes as it did.
const UNHURRIED: Duration = Duration::from_secs(10);

/// How many times a file the system won't give (another program holds it) is asked for again
/// before it is said to be unreadable.
const TRIES: u8 = 30;

/// How long reading files again ([`Look::read_again`]) goes on at one look; the rest wait for the next.
const READING: Duration = Duration::from_millis(50);

/// How long after a look that took `took` the next one comes: `every`, or longer for a look
/// that cost more, so that looking takes one part in [`LIGHT_SHARE`] of the time up to
/// [`UNHURRIED`] between looks, and one part in [`SHARE`] beyond. Looks asked for more often
/// than the usual [`EVERY`] (a test's, a few milliseconds apart) are paced as they always were.
fn next_in(every: Duration, took: Duration) -> Duration {
    let light = if every >= EVERY { took.saturating_mul(LIGHT_SHARE).min(UNHURRIED) } else { Duration::ZERO };
    every.max(took.saturating_mul(SHARE)).max(light)
}

/// When the next look comes ([`next_in`]), but that one slow look alone doesn't count. A disk that
/// wakes up, or a computer busy for a moment, makes one look slow, and by it the next would be 200
/// times as long off: minutes, in which nothing changed outside is found. A slow look does count when
/// there was another not long before it, also with quick ones between them, as with a folder on the
/// network, which the system answers for from memory for some seconds after a slow look.
#[derive(Default)]
struct Pace {
    /// When the last slow look ended.
    slow: Option<Instant>,
}

impl Pace {
    fn next_in(&mut self, every: Duration, took: Duration, now: Instant) -> Duration {
        let next = next_in(every, took);
        if next <= every.max(UNHURRIED) {
            return next;
        }
        // (Twice as long: a disk that is always slow has its last slow look just `next` behind it.)
        let last = self.slow.replace(now);
        if last.is_none_or(|last| now.duration_since(last) > next * 2) { every } else { next }
    }
}

/// A file found different from how the app last saw it.
#[derive(Debug)]
pub struct Change {
    pub path: PathBuf,
    /// How the app had last seen it, as far as this thread had been told.
    pub then: Option<Stamp>,
    /// How it is now (`None`: gone).
    pub found: Option<Stamp>,
    pub what: What,
}

/// What a file found different holds.
#[derive(Debug)]
pub enum What {
    Song(Box<sp_model::Presentation>),
    Theme(Box<sp_model::Theme>),
    /// It can't be read, and why.
    Unreadable(String),
    Gone,
    /// Told before as different, it is as the app last saw it again (a file put back).
    Back,
}

/// How a file is as the app has just read or written it, told to the look.
type Seen = (PathBuf, Option<Stamp>);

/// Where [`super::Stamps`] tells the look what the app has seen.
#[derive(Clone, Default, Debug)]
pub struct Tell(Option<Sender<Seen>>);

impl Tell {
    pub fn seen(&self, path: &Path, now: Option<Stamp>) {
        if let Some(to) = &self.0 {
            let _ = to.send((path.to_path_buf(), now));
        }
    }
}

/// Two notes of the same files are the same, whoever they tell.
#[cfg(test)]
impl PartialEq for Tell {
    fn eq(&self, _: &Tell) -> bool {
        true
    }
}

/// The folders looked at, and what is known of their files.
pub struct Look {
    folders: Vec<PathBuf>,
    /// How the app last saw each file, wherever it is.
    known: HashMap<PathBuf, Stamp>,
    /// The differences already told, so each is told once.
    told: HashMap<PathBuf, Option<Stamp>>,
    /// Files that differ and must stay as they are for a while first.
    settling: HashMap<PathBuf, Settling>,
    /// Files told as different that are as the app has them again.
    back: Vec<PathBuf>,
    /// Files to be read again, as a change may have kept their date, and since when.
    close: HashMap<PathBuf, Instant>,
}

struct Settling {
    now: Option<Stamp>,
    since: Instant,
    tries: u8,
    /// The folder's list has it under this name in other letters (see the top), so the file isn't
    /// asked for by this one.
    respelled: bool,
}

impl Look {
    pub fn new(folders: Vec<PathBuf>, known: HashMap<PathBuf, Stamp>) -> Look {
        let now = Instant::now();
        let close = known.iter().filter(|(_, stamp)| stamp.is_close()).map(|(path, _)| (path.clone(), now)).collect();
        Look { folders, known, told: HashMap::new(), settling: HashMap::new(), back: Vec::new(), close }
    }

    /// The app has read or written a file: a difference told of it before no longer counts.
    fn seen(&mut self, (path, now): Seen) {
        self.told.remove(&path);
        match now {
            Some(now) if now.is_close() => self.close.insert(path.clone(), Instant::now()),
            _ => self.close.remove(&path),
        };
        match now {
            Some(now) => self.known.insert(path, now),
            None => self.known.remove(&path),
        };
    }

    /// Lists the folders and looks at the files known outside them; what differs begins to
    /// settle. Returns how many files were looked at.
    fn look(&mut self, now: Instant) -> usize {
        let mut found: HashSet<PathBuf> = HashSet::with_capacity(self.known.len());
        let mut away: Vec<PathBuf> = Vec::new();
        for folder in self.folders.clone() {
            if !self.list(&folder, now, &mut found) {
                away.push(folder);
            }
        }
        // Known files not listed: gone from a folder listed in full, or kept somewhere else.
        let unlisted: Vec<PathBuf> = self.known.keys().filter(|path| !found.contains(*path)).cloned().collect();
        let looked = found.len() + unlisted.len();
        let mut listed: Option<HashSet<String>> = None;
        for path in unlisted {
            let folder = path.parent().unwrap_or(Path::new(""));
            if away.iter().any(|away| away == folder) {
                self.settling.remove(&path);
                continue;
            }
            let there = stamp(&path);
            if there.is_none() && !folder.is_dir() {
                self.settling.remove(&path);
                continue;
            }
            let respelled = there.is_some()
                && crate::load::is_song_file(&path)
                && self.folders.iter().any(|listed| listed == folder)
                && listed
                    .get_or_insert_with(|| found.iter().map(|path| in_one_case(path)).collect())
                    .contains(&in_one_case(&path));
            self.set_beside(path, there.filter(|_| !respelled), respelled, now);
        }
        looked
    }

    /// Looks at each song and theme file of a folder, noting it in `found`. False when the folder
    /// couldn't be listed in full.
    fn list(&mut self, folder: &Path, now: Instant, found: &mut HashSet<PathBuf>) -> bool {
        let Ok(entries) = std::fs::read_dir(folder) else { return false };
        let mut whole = true;
        for entry in entries {
            let Ok(entry) = entry else {
                whole = false;
                continue;
            };
            let path = entry.path();
            if !crate::load::is_song_file(&path) && !is_theme_file(&path) {
                continue;
            }
            // What the listing says of a link is about the link, not the file.
            let there = match entry.metadata() {
                Ok(meta) if meta.is_symlink() => stamp(&path),
                Ok(meta) => stamp_of(&meta),
                Err(_) => {
                    whole = false;
                    continue;
                }
            };
            if there.is_some() {
                self.set_beside(path.clone(), there, false, now);
                found.insert(path);
            }
        }
        whole
    }

    /// Sets a file as it is beside how the app last saw it.
    fn set_beside(&mut self, path: PathBuf, there: Option<Stamp>, respelled: bool, now: Instant) {
        let known = self.known.get(&path).copied();
        // Known already to be so, and not as the app has it (which its date may not say).
        let differs = |was: Option<Stamp>| same(was, there) && !same(was, known);
        if self.told.get(&path).is_some_and(|told| differs(*told)) {
            return;
        }
        if self.settling.get(&path).is_some_and(|was| was.respelled == respelled && differs(was.now)) {
            return;
        }
        if same(known, there) {
            self.settling.remove(&path);
            if self.told.remove(&path).is_some() {
                self.back.push(path);
            }
            return;
        }
        self.settling.insert(path, Settling { now: there, since: now, tries: 0, respelled });
    }

    /// Reads again the files whose date might not have told a change made within [`STEP`] of when the
    /// app had them, once that has passed: one that holds something else begins to settle, and the
    /// others aren't read again. Returns how many were read.
    fn read_again(&mut self, now: Instant) -> usize {
        let due = self.close.iter().filter(|(_, since)| now.saturating_duration_since(**since) >= STEP);
        let due: Vec<PathBuf> = due.map(|(path, _)| path.clone()).collect();
        let (began, mut read) = (Instant::now(), 0);
        for path in due {
            if read > 0 && began.elapsed() >= READING {
                break;
            }
            self.close.remove(&path);
            let Some(known) = self.known.get(&path).copied() else { continue };
            let there = stamp(&path);
            if !same(there, Some(known)) {
                continue; // Its date tells.
            }
            read += 1;
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let found = there.map(|there| there.holding(&bytes));
                    if !same(found, Some(known)) {
                        self.settling.insert(path, Settling { now: found, since: now, tries: 0, respelled: false });
                    }
                }
                // Another program holds it: later.
                Err(_) => {
                    self.close.insert(path, now);
                }
            }
        }
        read
    }

    /// The files that have stayed as they are long enough, read. One that moved on meanwhile
    /// begins to settle again.
    fn settled(&mut self, now: Instant, settled: Duration) -> Vec<Change> {
        let due: Vec<PathBuf> = self
            .settling
            .iter()
            .filter(|(_, settling)| now.saturating_duration_since(settling.since) >= settled)
            .map(|(path, _)| path.clone())
            .collect();
        let known = &self.known;
        let mut changes: Vec<Change> = std::mem::take(&mut self.back)
            .into_iter()
            .map(|path| {
                let now = known.get(&path).copied();
                Change { path, then: now, found: now, what: What::Back }
            })
            .collect();
        for path in due {
            let Some(Settling { now: was, tries, respelled, .. }) = self.settling.remove(&path) else { continue };
            // Asked of the file itself: a folder's listing may be behind (Windows).
            let there = if respelled { None } else { stamp(&path) };
            if !same(there, was) {
                self.set_beside(path, there, false, now);
                continue;
            }
            let (what, found) = match there {
                None => (What::Gone, None),
                Some(_) => match read(&path) {
                    // (`read`: with what was read, so a change made straight after it is found too.)
                    Read::Is(what, read) if same(stamp(&path), there) && same(read, there) => (what, read),
                    Read::NotGiven(why) if tries >= TRIES => (What::Unreadable(why), was),
                    Read::Is(..) | Read::NotGiven(_) => {
                        let tries = tries.saturating_add(1);
                        self.settling.insert(path, Settling { now: was, since: now, tries, respelled });
                        continue;
                    }
                },
            };
            let then = self.known.get(&path).copied();
            // As the app has it after all: put back meanwhile.
            if same(found, then) {
                continue;
            }
            self.told.insert(path.clone(), found);
            changes.push(Change { then, path, found, what });
        }
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        changes
    }
}

enum Read {
    /// With the file's stamp from before the read, holding what was read.
    Is(What, Option<Stamp>),
    /// The system didn't give it.
    NotGiven(String),
}

/// A path as every spelling of it in upper and lower case has it.
fn in_one_case(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn is_theme_file(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ending == "sptheme")
}

/// Reads a song or theme file, by the app's own readers.
fn read(path: &Path) -> Read {
    if is_theme_file(path) {
        let there = stamp(path);
        return match crate::whole_file::read_text_most(path, crate::whole_file::LARGEST_OWN) {
            Ok(text) => {
                let what = match sp_model::Theme::from_json(&text) {
                    Ok(theme) => What::Theme(Box::new(theme)),
                    Err(why) => What::Unreadable(why),
                };
                Read::Is(what, there.map(|there| there.holding(text.as_bytes())))
            }
            Err(why) => Read::NotGiven(why.to_string()),
        };
    }
    match crate::load::read_song_on_a_thread(path) {
        Ok((song, there)) => Read::Is(What::Song(Box::new(song)), there),
        Err((true, why, _)) => Read::NotGiven(why),
        // (One too large isn't read.)
        Err((false, why, there)) => Read::Is(What::Unreadable(why), there.or_else(|| stamp(path))),
    }
}

/// Starts looking, on a thread of its own, at the library's folders and the files in `known`,
/// every `every`. What differs comes through the receiver, and `wake` is called after each lot.
/// The thread ends with the app, or once the [`Tell`] has gone.
pub fn start(
    folders: Vec<PathBuf>,
    known: HashMap<PathBuf, Stamp>,
    every: Duration,
    wake: impl Fn() + Send + 'static,
) -> std::io::Result<(Tell, Receiver<Vec<Change>>)> {
    let (tell, told) = channel::<Seen>();
    let (found, changes) = channel();
    let settled = SETTLED.min(every);
    std::thread::Builder::new().name("library look".to_owned()).spawn(move || {
        let mut look = Look::new(folders, known);
        let mut look_at = Instant::now() + every;
        let mut settle_at: Option<Instant> = None;
        let mut said = false;
        let mut pace = Pace::default();
        loop {
            let due = settle_at.map_or(look_at, |at| at.min(look_at));
            match told.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(seen) => {
                    look.seen(seen);
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let began = Instant::now();
            if began >= look_at {
                let files = look.look(began);
                let took = began.elapsed();
                let now = Instant::now();
                look_at = now + pace.next_in(every, took, now);
                if !std::mem::replace(&mut said, true) {
                    crate::applog::event(
                        "library",
                        &format!(
                            "looking at the library's {files} files for changes made outside, every {:.1} s; a look took {:.1} ms",
                            next_in(every, took).as_secs_f64(),
                            took.as_secs_f64() * 1000.0
                        ),
                    );
                }
            }
            // (Not counted in what a look took: each file is read once, not at every look.)
            look.read_again(Instant::now());
            let changes = look.settled(Instant::now(), settled);
            settle_at = (!look.settling.is_empty())
                .then(|| Instant::now() + settled.max(began.elapsed().saturating_mul(SHARE / 10)));
            if !changes.is_empty() {
                if found.send(changes).is_err() {
                    return;
                }
                wake();
            }
        }
    })?;
    Ok((Tell(Some(tell)), changes))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = crate::test_folder::folder().join(format!("sp-look-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("Songs")).unwrap();
            std::fs::create_dir_all(dir.join("Themes")).unwrap();
            Folder(dir)
        }

        fn song(&self, name: &str) -> PathBuf {
            self.0.join("Songs").join(format!("{name}.sppres"))
        }

        fn write(&self, name: &str, words: &str) -> PathBuf {
            let path = self.song(name);
            std::fs::write(&path, song_json(name, words)).unwrap();
            path
        }

        /// A look that knows every file there now.
        fn look(&self) -> Look {
            let known = std::fs::read_dir(self.0.join("Songs"))
                .unwrap()
                .flatten()
                .map(|entry| (entry.path(), stamp(&entry.path()).unwrap()))
                .collect();
            Look::new(vec![self.0.join("Songs"), self.0.join("Themes")], known)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn song_json(title: &str, words: &str) -> String {
        sp_model::to_json(&sp_model::parse_song_text(title, &format!("[Verse 1]\n{words}")))
    }

    const SECOND: Duration = Duration::from_secs(1);

    /// A whole turn: a look, and the files settled a second later.
    fn turn(look: &mut Look, at: &mut Instant) -> Vec<Change> {
        look.look(*at);
        look.read_again(*at);
        *at += SECOND;
        let changes = look.settled(*at, SETTLED);
        *at += SECOND;
        changes
    }

    fn kinds(changes: &[Change]) -> Vec<(String, &'static str)> {
        let name = |path: &Path| path.file_stem().unwrap().to_string_lossy().into_owned();
        let kind = |what: &What| match what {
            What::Song(_) => "song",
            What::Theme(_) => "theme",
            What::Unreadable(_) => "unreadable",
            What::Gone => "gone",
            What::Back => "back",
        };
        changes.iter().map(|change| (name(&change.path), kind(&change.what))).collect()
    }

    #[test]
    fn a_file_changed_added_or_deleted_is_told_once() {
        let dir = Folder::new("kinds");
        dir.write("alpha", "one");
        let beta = dir.write("beta", "one");
        dir.write("gamma", "one");
        let (mut look, mut at) = (dir.look(), Instant::now());
        assert!(turn(&mut look, &mut at).is_empty(), "as the app has them");
        dir.write("alpha", "one, and more");
        std::fs::remove_file(&beta).unwrap();
        dir.write("delta", "new");
        let theme = dir.0.join("Themes").join("evening.sptheme");
        std::fs::write(&theme, sp_model::Theme::builtin().to_json()).unwrap();
        std::fs::write(dir.0.join("Songs").join("notes.txt"), "not a song file").unwrap();
        let changes = turn(&mut look, &mut at);
        let expected = [("alpha", "song"), ("beta", "gone"), ("delta", "song"), ("evening", "theme")];
        assert_eq!(kinds(&changes), expected.map(|(name, kind)| (name.to_owned(), kind)));
        assert!(changes[0].then.is_some() && changes[2].then.is_none());
        assert!(turn(&mut look, &mut at).is_empty(), "each once");
        // Changed again: told again. Taken by the app: nothing more.
        let alpha = dir.write("alpha", "one, and more still");
        assert_eq!(kinds(&turn(&mut look, &mut at)).len(), 1);
        look.seen((alpha.clone(), stamp(&alpha)));
        assert!(turn(&mut look, &mut at).is_empty());
        // Another at its place, taken by the app: nothing to tell. Moved away and put back: gone,
        // then back.
        dir.write("beta", "another");
        look.seen((beta.clone(), stamp(&beta)));
        assert!(turn(&mut look, &mut at).is_empty());
        let aside = dir.0.join("aside");
        std::fs::rename(&beta, &aside).unwrap();
        assert_eq!(kinds(&turn(&mut look, &mut at)), [("beta".to_owned(), "gone")]);
        std::fs::rename(&aside, &beta).unwrap();
        assert_eq!(kinds(&turn(&mut look, &mut at)), [("beta".to_owned(), "back")]);
        assert!(turn(&mut look, &mut at).is_empty());
    }

    /// A name changed only in upper and lower case, on a disk that takes the two for one (Macs'
    /// and Windows' usual ones) and on one that doesn't: the old name is gone, the new one is there.
    #[test]
    fn a_file_respelled_is_gone_under_its_old_name() {
        let dir = Folder::new("respelled");
        let old = dir.write("Amazing grace", "one");
        let (mut look, mut at) = (dir.look(), Instant::now());
        let new = dir.song("Amazing Grace");
        std::fs::rename(&old, &new).unwrap();
        println!("the disk answers to the old name: {}", old.exists());
        let changes = turn(&mut look, &mut at);
        assert_eq!(kinds(&changes), [("Amazing Grace".to_owned(), "song"), ("Amazing grace".to_owned(), "gone")]);
        assert!(turn(&mut look, &mut at).is_empty(), "each once");
        // Taken by the app, nothing more; and spelled as it was, the same the other way round.
        look.seen((old.clone(), None));
        look.seen((new.clone(), stamp(&new)));
        assert!(turn(&mut look, &mut at).is_empty());
        std::fs::rename(&new, &old).unwrap();
        assert_eq!(turn(&mut look, &mut at).len(), 2);
    }

    #[test]
    fn a_file_still_being_written_waits_until_it_is_whole() {
        let dir = Folder::new("half");
        let alpha = dir.write("alpha", "one");
        let (mut look, mut at) = (dir.look(), Instant::now());
        // All of it may pass within one tick of the computer's clock: every write has the same date,
        // and only its length tells it from the others.
        let date = stamp(&alpha).unwrap().date;
        let write = |text: &str| {
            std::fs::write(&alpha, text).unwrap();
            std::fs::File::options().write(true).open(&alpha).unwrap().set_modified(date).unwrap();
        };
        let whole = song_json("alpha", "one, and a great deal more");
        // Growing at every look: not read.
        for part in 1..4 {
            write(&whole[..whole.len() * part / 4]);
            look.look(at);
            at += SECOND / 2;
            assert!(look.settled(at, SETTLED).is_empty(), "still being written");
            at += SECOND / 2;
        }
        // Left half written for longer: said to be unreadable, once.
        assert_eq!(kinds(&turn(&mut look, &mut at)), [("alpha".to_owned(), "unreadable")]);
        assert!(turn(&mut look, &mut at).is_empty());
        write(&whole);
        let changes = turn(&mut look, &mut at);
        let What::Song(song) = &changes[0].what else { panic!("{changes:?}") };
        assert!(sp_model::to_song_text(song).contains("a great deal more"));
        // Written between the look and the read: it settles again.
        write(&song_json("alpha", "two words"));
        look.look(at);
        write(&song_json("alpha", "two, then three"));
        at += SECOND;
        assert!(look.settled(at, SETTLED).is_empty());
        at += SECOND;
        assert_eq!(kinds(&look.settled(at, SETTLED)), [("alpha".to_owned(), "song")]);
    }

    /// How a file is, as the writer notes the app's own save of it.
    fn as_saved(path: &Path) -> Option<Stamp> {
        stamp(path).map(|stamp| stamp.holding(&std::fs::read(path).unwrap()))
    }

    /// Writes a song as long as the one there, which keeps its date.
    fn write_with_the_same_date(dir: &Folder, name: &str, words: &str) {
        let before = stamp(&dir.song(name)).unwrap();
        let date = std::fs::metadata(dir.song(name)).unwrap().modified().unwrap();
        let path = dir.write(name, words);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(date).unwrap();
        assert_eq!(stamp(&path), Some(before), "the same date and size");
    }

    /// A song changed straight after the app's save, with the same date and size, is found once a
    /// change can't keep the date any more. It is told once and stays told until the app takes it,
    /// and each file is read again once only.
    #[test]
    fn a_change_that_keeps_the_date_and_size_is_found_by_reading_once() {
        let dir = Folder::new("same-date");
        // Of one length, as a song's ids are.
        let (alpha, beta) = (dir.write("alpha", "one"), dir.write("beta", "one"));
        let mut look = dir.look();
        assert_eq!(look.read_again(Instant::now() + STEP * 2), 0, "files at rest aren't read");
        let mut at = Instant::now();
        look.seen((alpha.clone(), as_saved(&alpha)));
        look.seen((beta.clone(), as_saved(&beta)));
        write_with_the_same_date(&dir, "alpha", "two");
        look.look(at);
        assert_eq!(look.read_again(at), 0, "it could still change and keep its date");
        at = Instant::now() + STEP;
        look.look(at);
        assert_eq!(look.read_again(at), 2);
        at += SECOND;
        look.look(at);
        let changes = look.settled(at, SETTLED);
        assert_eq!(kinds(&changes), [("alpha".to_owned(), "song")]);
        let What::Song(song) = &changes[0].what else { panic!("{changes:?}") };
        assert!(sp_model::to_song_text(song).contains("two"));
        assert!(!same(changes[0].then, changes[0].found), "told apart, though their dates are the same");
        for _ in 0..3 {
            assert!(turn(&mut look, &mut at).is_empty(), "each once, and not as put back");
        }
        assert_eq!(look.read_again(at + STEP * 2), 0, "nor read again");
        // Taken by the app: read once more, as it holds what the app has.
        look.seen((alpha.clone(), changes[0].found));
        at = at.max(Instant::now() + STEP);
        assert_eq!(look.read_again(at), 1);
        for _ in 0..3 {
            assert!(turn(&mut look, &mut at).is_empty());
        }
        // Changed later, it has another date, and is found by that.
        dir.write("alpha", "one, and more");
        assert_eq!(kinds(&turn(&mut look, &mut at)), [("alpha".to_owned(), "song")]);
    }

    /// A folder away (a disk or a synced folder) says nothing of its files, and nothing has
    /// changed when it is back.
    #[test]
    fn a_folder_that_is_away_has_no_files_gone() {
        let dir = Folder::new("away");
        let (alpha, elsewhere) = (dir.write("alpha", "one"), dir.0.join("other").join("beta.sppres"));
        std::fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
        std::fs::write(&elsewhere, song_json("beta", "one")).unwrap();
        let (mut look, mut at) = (dir.look(), Instant::now());
        look.seen((elsewhere.clone(), stamp(&elsewhere)));
        let (songs, away) = (dir.0.join("Songs"), dir.0.join("Songs away"));
        std::fs::rename(&songs, &away).unwrap();
        std::fs::rename(elsewhere.parent().unwrap(), dir.0.join("other away")).unwrap();
        for _ in 0..3 {
            assert!(turn(&mut look, &mut at).is_empty());
        }
        std::fs::rename(&away, &songs).unwrap();
        std::fs::rename(dir.0.join("other away"), elsewhere.parent().unwrap()).unwrap();
        assert!(turn(&mut look, &mut at).is_empty());
        // With its folder there, a file that goes is gone, one kept outside the library too.
        std::fs::remove_file(&alpha).unwrap();
        std::fs::remove_file(&elsewhere).unwrap();
        assert_eq!(turn(&mut look, &mut at).len(), 2);
    }

    #[test]
    fn a_slow_disk_is_looked_at_less_often() {
        assert_eq!(next_in(EVERY, Duration::from_millis(4)), EVERY);
        assert_eq!(next_in(EVERY, Duration::from_secs(1)), Duration::from_secs(200));
    }

    /// One look of a second (a disk waking up) put the next one off by more than three minutes, and
    /// one of a tenth of a second by twenty seconds.
    #[test]
    fn one_slow_look_does_not_put_the_next_one_off() {
        let (ms, start) = (Duration::from_millis, Instant::now());
        // Looks one after another, each with how long it took: how long after each the next one comes.
        let paced = |looks: &[u64]| {
            let (mut pace, mut now) = (Pace::default(), start);
            let next = |took: &u64| {
                now += ms(*took);
                let next = pace.next_in(EVERY, ms(*took), now);
                now += next;
                next.as_secs()
            };
            looks.iter().map(next).collect::<Vec<_>>()
        };
        assert_eq!(paced(&[1, 1000, 1, 1]), [2, 2, 2, 2], "one slow look among quick ones");
        assert_eq!(paced(&[100, 1, 1]), [2, 2, 2], "the first, of a disk not read yet");
        assert_eq!(paced(&[1000, 1000, 1000, 1000]), [2, 200, 200, 200], "a disk that is always slow");
        assert_eq!(paced(&[1000, 1, 1, 1, 1, 1000, 1, 1, 1000]), [2, 2, 2, 2, 2, 200, 2, 2, 200], "a network folder");
        // Minutes later it is one slow moment again.
        let quick = [1; 210];
        assert_eq!(paced(&[&[1000], &quick[..], &[1000, 1]].concat()).last_chunk::<2>(), Some(&[2, 2]));
    }

    /// A library of thousands of songs, whose look takes 10 to 20 ms, was looked at every 2 to 4
    /// seconds: half a hundredth of a processor for as long as the app ran. It is looked at
    /// for a fifth of a hundredth, never more than ten seconds apart; a small library is looked
    /// at every two seconds as before, and a disk so slow that its looks were further apart
    /// than ten seconds already is looked at as often as it was.
    #[test]
    fn a_large_library_is_looked_at_for_a_fifth_of_a_hundredth_of_the_time() {
        let ms = Duration::from_millis;
        // 6,000 songs on the Windows test computer: 14 ms, every 2.8 s before.
        assert_eq!(next_in(EVERY, ms(14)), ms(7000));
        assert_eq!(next_in(EVERY, ms(10)), ms(5000));
        // A few hundred songs: every two seconds.
        assert_eq!(next_in(EVERY, ms(1)), EVERY);
        assert_eq!(next_in(EVERY, ms(4)), EVERY);
        // Never further off than ten seconds on account of the lighter share.
        assert_eq!(next_in(EVERY, ms(30)), UNHURRIED);
        assert_eq!(next_in(EVERY, ms(50)), UNHURRIED);
        // Slower looks than that come as they did.
        assert_eq!(next_in(EVERY, ms(100)), Duration::from_secs(20));
        // A test's looks, asked for more often than the usual, are paced as they were, however
        // slow the computer it runs on.
        assert_eq!(next_in(ms(100), Duration::ZERO), ms(100));
        assert_eq!(next_in(ms(20), ms(2)), ms(400));
        assert_eq!(next_in(ms(200), ms(5)), Duration::from_secs(1));
        assert_eq!(next_in(ms(200), ms(14)), ms(2800));
    }

    /// What a look costs, for the interval: `cargo test --release -p sp-app the_cost_of_a_look --
    /// --ignored --nocapture`, with 6,000 songs in a folder of its own.
    #[test]
    #[ignore = "a measurement"]
    fn the_cost_of_a_look() {
        const SONGS: usize = 6000;
        let dir = Folder::new("cost");
        for n in 0..SONGS {
            let words: String = (0..12).map(|line| format!("A line {line} of hymn {n}\n")).collect();
            dir.write(&format!("hymn-{n:04}"), &words);
        }
        let mut look = dir.look();
        let mut took: Vec<Duration> = (0..200)
            .map(|_| {
                let began = Instant::now();
                assert_eq!(look.look(began), SONGS);
                assert_eq!(look.read_again(began + STEP * 2), 0, "nothing is read at rest");
                assert!(look.settled(Instant::now(), SETTLED).is_empty());
                began.elapsed()
            })
            .collect();
        println!("the first look: {:.2} ms", took[0].as_secs_f64() * 1000.0);
        took.sort();
        let ms = |at: usize| took[at].as_secs_f64() * 1000.0;
        println!("200 looks at {SONGS} songs: median {:.2} ms, slowest {:.2} ms", ms(100), ms(199));
        println!("one every {:?}: {:.2}% of one processor", EVERY, ms(100) / EVERY.as_secs_f64() / 10.0);
        let path = dir.song("hymn-0000");
        look.seen((path.clone(), as_saved(&path)));
        let began = Instant::now();
        let read = look.read_again(began + STEP * 2);
        println!("after one save: {read} read, {:.2} ms", began.elapsed().as_secs_f64() * 1000.0);
        for n in 0..SONGS {
            let path = dir.song(&format!("hymn-{n:04}"));
            look.seen((path.clone(), as_saved(&path)));
        }
        let (began, mut reads) = (Instant::now(), Vec::new());
        while reads.last() != Some(&0) {
            reads.push(look.read_again(began + STEP * 2));
        }
        let took = began.elapsed().as_secs_f64() * 1000.0;
        println!("after an import of all of them: {took:.1} ms in all, songs read at each look: {reads:?}");
        for n in 0..500 {
            dir.write(&format!("hymn-{n:04}"), "changed by a script");
        }
        look.look(Instant::now());
        let began = Instant::now();
        assert_eq!(look.settled(began + SETTLED * 2, SETTLED).len(), 500);
        println!("500 changed songs read in {:.1} ms", began.elapsed().as_secs_f64() * 1000.0);
    }
}
