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
//! - A file is gone only when its folder could be listed in full: a folder that isn't there (a
//!   disk or a synced folder away) says nothing of its files.
//! - A song file whose name changed only in upper and lower case is gone under its old name, though
//!   most disks of Macs and Windows still answer to that name: the folder's list has the new one.
//! - A look that takes long (a slow network disk) makes the next one wait longer ([`next_in`]).
//!   Nothing ever waits for this thread, at quit neither.
//!
//! What becomes of a change is decided on the window's thread (`outside_changes.rs`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use super::{Stamp, stamp, stamp_of};

/// How often the folders are looked at.
pub const EVERY: Duration = Duration::from_secs(2);

/// How long a file must stay the same before it is taken.
pub const SETTLED: Duration = Duration::from_secs(1);

/// A look takes at most one part in this many of the thread's time.
const SHARE: u32 = 200;

/// How many times a file the system won't give (another program holds it) is asked for again
/// before it is said to be unreadable.
const TRIES: u8 = 30;

/// How long after a look that took `took` the next one comes.
fn next_in(every: Duration, took: Duration) -> Duration {
    every.max(took.saturating_mul(SHARE))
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
        Look { folders, known, told: HashMap::new(), settling: HashMap::new(), back: Vec::new() }
    }

    /// The app has read or written a file: a difference told of it before no longer counts.
    fn seen(&mut self, (path, now): Seen) {
        self.told.remove(&path);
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
        if self.known.get(&path).copied() == there {
            self.settling.remove(&path);
            if self.told.remove(&path).is_some() {
                self.back.push(path);
            }
            return;
        }
        if self.told.get(&path) == Some(&there) {
            return;
        }
        match self.settling.get(&path) {
            Some(settling) if settling.now == there && settling.respelled == respelled => {}
            _ => {
                self.settling.insert(path, Settling { now: there, since: now, tries: 0, respelled });
            }
        }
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
            if there != was {
                self.set_beside(path, there, false, now);
                continue;
            }
            let what = match there {
                None => What::Gone,
                Some(_) => match read(&path) {
                    Read::Is(what) if stamp(&path) == there => what,
                    Read::NotGiven(why) if tries >= TRIES => What::Unreadable(why),
                    Read::Is(_) | Read::NotGiven(_) => {
                        let tries = tries.saturating_add(1);
                        self.settling.insert(path, Settling { now: there, since: now, tries, respelled });
                        continue;
                    }
                },
            };
            self.told.insert(path.clone(), there);
            changes.push(Change { then: self.known.get(&path).copied(), path, found: there, what });
        }
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        changes
    }
}

enum Read {
    Is(What),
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
        return match std::fs::read_to_string(path) {
            Ok(text) => Read::Is(match sp_model::Theme::from_json(&text) {
                Ok(theme) => What::Theme(Box::new(theme)),
                Err(why) => What::Unreadable(why),
            }),
            Err(why) => Read::NotGiven(why.to_string()),
        };
    }
    match crate::load::read_song_on_a_thread(path) {
        Ok(song) => Read::Is(What::Song(Box::new(song))),
        Err((true, why)) => Read::NotGiven(why),
        Err((false, why)) => Read::Is(What::Unreadable(why)),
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
                look_at = Instant::now() + next_in(every, took);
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
            let dir = std::env::temp_dir().join(format!("sp-look-{name}-{}", std::process::id()));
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
        let date = stamp(&alpha).unwrap().0;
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
        assert_eq!(next_in(EVERY, Duration::from_millis(5)), EVERY);
        assert_eq!(next_in(EVERY, Duration::from_secs(1)), Duration::from_secs(200));
    }

    /// What a look costs, for the interval: `cargo test --release -p sp-app the_cost_of_a_look --
    /// --ignored --nocapture`, with 3,300 songs in a folder of its own.
    #[test]
    #[ignore = "a measurement"]
    fn the_cost_of_a_look() {
        let dir = Folder::new("cost");
        for n in 0..3300 {
            let words: String = (0..12).map(|line| format!("A line {line} of hymn {n}\n")).collect();
            dir.write(&format!("hymn-{n:04}"), &words);
        }
        let mut look = dir.look();
        let mut took: Vec<Duration> = (0..200)
            .map(|_| {
                let began = Instant::now();
                assert_eq!(look.look(began), 3300);
                assert!(look.settled(Instant::now(), SETTLED).is_empty());
                began.elapsed()
            })
            .collect();
        println!("the first look: {:.2} ms", took[0].as_secs_f64() * 1000.0);
        took.sort();
        let ms = |at: usize| took[at].as_secs_f64() * 1000.0;
        println!("200 looks at 3,300 songs: median {:.2} ms, slowest {:.2} ms", ms(100), ms(199));
        println!("one every {:?}: {:.2}% of one processor", EVERY, ms(100) / EVERY.as_secs_f64() / 10.0);
        for n in 0..500 {
            dir.write(&format!("hymn-{n:04}"), "changed by a script");
        }
        look.look(Instant::now());
        let began = Instant::now();
        assert_eq!(look.settled(began + SETTLED * 2, SETTLED).len(), 500);
        println!("500 changed songs read in {:.1} ms", began.elapsed().as_secs_f64() * 1000.0);
    }
}
