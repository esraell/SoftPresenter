//! Pictures and videos of the media bin copied into the library, so that they show without the stick,
//! outside disk or share they came from.
//!
//! One added from such a drive ([`crate::drives`]) is copied by itself; one on a disk of the computer's own
//! stays where it is, unless somebody asks (Copy into the Library in its menu, `sp media copy`). The tile
//! is used from its old place meanwhile. Once the copy is whole (it is written under a name of its own and
//! then renamed, `bundle::copy_watched`), the item's file is the copy, as if Locate… had been used: its id,
//! its settings and the playlists stay, and a video that is playing plays on.
//!
//! One copy at a time, on a thread of its own (`bringing`). What waits, or is under way, is kept in the
//! media list (`media::Entry::to_library`), so a quit or a drive taken out only puts it off. The person's
//! own file is only ever read.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sp_model::Uuid;

use crate::App;
use crate::bundle::{NotCopied, Watch};
use crate::i18n::{t, tf, tn};
use crate::pack::Placed;

/// What a copy leaves free on the disk: as much as a file sent from a phone.
const KEEP_FREE: u64 = crate::remote::server::upload::KEEP_FREE;

/// How long until a file that is gone, or was changing, is looked at again.
const AGAIN_AFTER: Duration = Duration::from_secs(10);

/// How often a file may change while it is copied before it is left where it is.
const MOST_CHANGES: u8 = 5;

/// How often the tile hears how far its copy is.
const TOLD_EVERY: Duration = Duration::from_millis(500);

/// Told of a copy asked for with a command as the app quits.
const AT_QUIT: &str = "SoftPresenter is quitting; it goes on copying the next time it is open.";

/// What the media strip shows of the copies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// The item being copied, and how much of it is, from 0 to 100.
    pub under_way: Option<(Uuid, u8)>,
    /// The items that wait for their turn, or for their drive to come back.
    pub waiting: Vec<Uuid>,
}

impl Shown {
    /// Whether this item is being copied or waits to be.
    pub fn has(&self, id: Uuid) -> bool {
        self.under_way.is_some_and(|(copied, _)| copied == id) || self.waiting.contains(&id)
    }

    /// What the item's tile says, and under the pointer.
    pub fn on_tile(&self, id: Uuid) -> Option<(String, &'static str)> {
        if let Some((_, percent)) = self.under_way.filter(|(copied, _)| *copied == id) {
            let words = tf("media.copying_in", "Copying {n}%", &[("n", &percent.to_string())]);
            let hint = t(
                "media.copying_in.hint",
                "It is being copied into the library. Leave its drive in until this is gone; you can show it meanwhile.",
            );
            return Some((words, hint));
        }
        self.waiting.contains(&id).then(|| {
            let hint = t(
                "media.copy_waits.hint",
                "It is copied into the library when its turn comes. Leave its drive in until this is gone; you can show it meanwhile.",
            );
            (t("media.copy_waits", "Not copied yet").to_owned(), hint)
        })
    }
}

/// An item to be copied.
#[derive(Debug)]
struct Waits {
    id: Uuid,
    /// Its file as it was when this was decided: an item whose file is another now is left alone.
    from: PathBuf,
    /// The jobs of the commands that asked for it.
    jobs: Vec<u64>,
    /// Somebody asked for it, or it was added this run: they hear why it isn't copied. One kept from the
    /// last run whose drive isn't there is marked missing in the bin already.
    told_of: bool,
    /// Not before this.
    after: Option<Instant>,
    /// How often its file changed while it was copied.
    changes: u8,
    /// Its file wasn't there when it was last looked for: looked for again and again, the log says it once.
    gone: bool,
    /// The notice that says it waits for its drive.
    notice: Option<String>,
}

/// The copy under way.
#[derive(Debug)]
struct UnderWay {
    id: Uuid,
    watch: Arc<Watch>,
}

/// The copies into the library, those under way and those to come.
#[derive(Debug, Default)]
pub(crate) struct LibraryCopies {
    /// Items just added, whose drive is to be looked at.
    look: Vec<Uuid>,
    waiting: Vec<Waits>,
    under_way: Option<UnderWay>,
    /// How many have been copied since the queue was last empty.
    done: u64,
    /// The app quits: none is begun any more.
    stopped: bool,
}

impl LibraryCopies {
    /// This item was just added: if its file goes away with its drive, it is copied.
    pub(crate) fn added(&mut self, id: Uuid) {
        self.look.push(id);
    }

    /// This item is to be copied, from `from`. One that is already only hears of it (`told_of`).
    pub(crate) fn add(&mut self, id: Uuid, from: PathBuf, told_of: bool) {
        if let Some(waits) = self.waiting.iter_mut().find(|waits| waits.id == id && waits.from == from) {
            waits.told_of |= told_of;
            return;
        }
        let waits = Waits { id, from, jobs: Vec::new(), told_of, after: None, changes: 0, gone: false, notice: None };
        self.waiting.push(waits);
    }

    /// The command whose job this is hears what comes of the item's copy.
    pub(crate) fn tell(&mut self, id: Uuid, job: u64) {
        if let Some(waits) = self.waiting.iter_mut().find(|waits| waits.id == id) {
            waits.jobs.push(job);
        }
    }

    /// Whether this item is still to be copied, for the media list.
    pub(crate) fn is_to_come(&self, id: Uuid) -> bool {
        self.waiting.iter().any(|waits| waits.id == id)
    }

    /// The next one to copy: none while one is under way.
    fn next(&self, now: Instant) -> Option<&Waits> {
        let free = self.under_way.is_none() && !self.stopped;
        self.waiting.iter().find(|waits| free && waits.after.is_none_or(|after| after <= now))
    }

    /// When to look again.
    fn look_again(&self, now: Instant) -> Option<Instant> {
        if self.under_way.is_some() {
            return Some(now + TOLD_EVERY);
        }
        self.waiting.iter().filter(|_| !self.stopped).filter_map(|waits| waits.after).min()
    }

    fn shown(&self) -> Shown {
        let under_way = self.under_way.as_ref().map(|copy| (copy.id, copy.watch.percent()));
        let waiting = self.waiting.iter().map(|waits| waits.id);
        Shown { under_way, waiting: waiting.filter(|id| under_way.is_none_or(|(copied, _)| copied != *id)).collect() }
    }
}

/// Whether a file is in the library already. (A path that climbs is taken as being elsewhere.)
pub(crate) fn in_library(path: &Path) -> bool {
    crate::bible_store::data_dir().is_some_and(|library| is_in(path, &library))
}

pub(crate) fn is_in(path: &Path, library: &Path) -> bool {
    path.starts_with(library) && !path.components().any(|part| part == std::path::Component::ParentDir)
}

/// Where the copies go: the folder the pictures and videos of songs brought in go to.
fn folder() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|library| library.join("Media"))
}

fn went(name: &str) -> String {
    tf(
        "notices.copies.gone",
        "{name} isn't in the library yet: its drive was taken out before it was copied. Plug it in again, and the copying goes on.",
        &[("name", name)],
    )
}

/// Why a copy isn't made, in words for the person: it stays where it is.
fn why_not(name: &str, why: &NotCopied) -> String {
    let error = match why {
        NotCopied::NoRoom { needed, free } => {
            return tf(
                "notices.copies.no_room",
                "There isn't enough room on this computer to copy {name} into the library: it needs {needed}, {free} is free, and SoftPresenter leaves {kept} free. It still plays from its drive.",
                &[
                    ("name", name),
                    ("needed", &crate::pack::size_words(*needed)),
                    ("free", &crate::pack::size_words(*free)),
                    ("kept", &crate::pack::size_words(KEEP_FREE)),
                ],
            );
        }
        NotCopied::NoPlainFile => t("notices.copies.link", "it is a link to another file").to_owned(),
        NotCopied::Changed => t("notices.copies.changed", "the file kept changing").to_owned(),
        NotCopied::Gone | NotCopied::Stopped => t("notices.copies.not_read", "the file could not be read").to_owned(),
        NotCopied::Failed(why) => why.clone(),
    };
    tf(
        "notices.copies.failed",
        "Couldn't copy {name} into the library: {error}. It still plays from where it is.",
        &[("name", name), ("error", error.trim_end_matches('.'))],
    )
}

/// What came of asking for a copy.
pub(crate) enum Asked {
    /// It is in the library already.
    There,
    /// It is copied when its turn comes.
    ToCome,
}

impl App {
    /// Copy into the Library, or `media copy`: refused with why.
    pub(crate) fn copy_into_library(&mut self, id: Uuid) -> Result<Asked, String> {
        let item = self.show.media().iter().find(|item| item.id == id);
        let Some(item) = item else {
            return Err(t("notices.copies.no_item", "It is no longer in the media bin.").to_owned());
        };
        let (name, path) = (item.name.clone(), item.path.clone());
        if item.ndi.is_some() {
            let said = tf("notices.copies.input", "{name} is a video input: it has no file.", &[("name", &name)]);
            return Err(said);
        }
        if in_library(&path) {
            return Ok(Asked::There);
        }
        if self.listed_by_a_folder(&path) {
            return Err(followed(&name));
        }
        self.library_copies.add(id, path, true);
        if let Some(waits) = self.library_copies.waiting.iter_mut().find(|waits| waits.id == id) {
            // Asked for now: looked at now.
            waits.after = None;
        }
        self.save_media_list();
        Ok(Asked::ToCome)
    }

    /// Looks at what was added, begins the next copy, and has the strip say how far it is. Says when to
    /// look again.
    pub(crate) fn tick_library_copies(&mut self) -> Option<Instant> {
        self.running.as_ref()?;
        self.look_at_drives();
        self.leave_copies_of_nothing();
        let now = Instant::now();
        let next = self.library_copies.next(now).map(|waits| (waits.id, waits.from.clone()));
        if let Some((id, from)) = next {
            self.begin_copy(id, from);
        }
        let shown = self.library_copies.shown();
        if let Some(running) = self.running.as_mut()
            && running.home_state.library_copies != shown
        {
            running.home_state.library_copies = shown;
            running.home_window.request_redraw();
        }
        self.library_copies.look_again(now)
    }

    /// Has the drives of the items just added looked at, on a thread, and those that go away with theirs
    /// put in the queue.
    fn look_at_drives(&mut self) {
        let added = std::mem::take(&mut self.library_copies.look);
        let files: Vec<(Uuid, PathBuf)> = self
            .show
            .media()
            .iter()
            .filter(|item| added.contains(&item.id) && item.ndi.is_none())
            // (What a playlist follows stays in its folder: a copy would come back from there.)
            .filter(|item| !in_library(&item.path) && !self.listed_by_a_folder(&item.path))
            .map(|item| (item.id, item.path.clone()))
            .collect();
        if files.is_empty() {
            return;
        }
        let look = move || Ok(crate::drives::that_go(files));
        self.bringing.start(Vec::new(), look, |app, _, found: Result<Vec<(Uuid, PathBuf)>, String>| {
            let found = found.unwrap_or_default();
            if found.is_empty() {
                return;
            }
            for (id, from) in found {
                app.library_copies.add(id, from, true);
            }
            app.save_media_list();
        });
    }

    /// Leaves out the items that are gone from the bin, or whose file is another one now (located); a copy
    /// under way for one is stopped, and goes.
    fn leave_copies_of_nothing(&mut self) {
        let media = self.show.media();
        let waiting = std::mem::take(&mut self.library_copies.waiting);
        let (kept, left): (Vec<Waits>, Vec<Waits>) = waiting
            .into_iter()
            .partition(|waits| media.iter().any(|item| item.id == waits.id && item.path == waits.from));
        self.library_copies.waiting = kept;
        for waits in left {
            if let Some(copy) = self.library_copies.under_way.as_ref().filter(|copy| copy.id == waits.id) {
                copy.watch.stop();
            }
            let said = t("notices.copies.no_item", "It is no longer in the media bin.").to_owned();
            self.end_copy(waits, Err(said));
        }
    }

    /// The notice of one whose drive was gone goes, and the commands that asked hear what came of it.
    fn end_copy(&mut self, waits: Waits, result: Result<String, String>) {
        if let (Some(notice), Some(running)) = (&waits.notice, self.running.as_mut()) {
            running.home_state.notices.withdraw_warning(notice);
        }
        for job in waits.jobs {
            self.finish_job(Some(job), result.clone());
        }
    }

    fn begin_copy(&mut self, id: Uuid, from: PathBuf) {
        let Some(folder) = folder() else { return };
        let watch = Arc::new(Watch::default());
        let watched = Arc::clone(&watch);
        self.library_copies.under_way = Some(UnderWay { id, watch });
        if !self.library_copies.waiting.iter().any(|waits| waits.id == id && waits.gone) {
            crate::applog::event("media", &format!("copying {} into the library", from.display()));
        }
        let copied_from = from.clone();
        let work =
            move || Ok(crate::bundle::copy_watched(&from, &folder, &watched, KEEP_FREE, &crate::pack::free_space));
        self.bringing.start(Vec::new(), work, move |app, _, copied: Result<Result<Placed, NotCopied>, String>| {
            app.copy_done(id, &copied_from, copied.unwrap_or_else(|why| Err(NotCopied::Failed(why))));
        });
    }

    /// The copy of an item's file is there, or isn't. (Of one that has left the bin, or is somewhere else
    /// now, nothing is kept: `Made` takes its file away as it goes.)
    fn copy_done(&mut self, id: Uuid, from: &Path, copied: Result<Placed, NotCopied>) {
        let begun = self.library_copies.under_way.take().is_some_and(|copy| copy.watch.has_begun());
        let index = self.show.media().iter().position(|item| item.id == id && item.path == from);
        let at = self.library_copies.waiting.iter().position(|waits| waits.id == id && waits.from == from);
        let (Some(index), Some(at)) = (index, at) else { return };
        let name = self.show.media()[index].name.clone();
        let why = match copied {
            Ok(Placed::Made(made)) => {
                let waits = self.library_copies.waiting.remove(at);
                self.copy_takes_over(index, from, made.path());
                // The bin shows it from here on.
                made.keep();
                return self.copied(waits, &name);
            }
            Ok(Placed::There(path)) => {
                let waits = self.library_copies.waiting.remove(at);
                if let Some(other) = self.show.media().iter().find(|item| item.path == path) {
                    let other = other.name.clone();
                    return self.copied_before(waits, index, &path, &other);
                }
                self.copy_takes_over(index, from, &path);
                return self.copied(waits, &name);
            }
            Ok(Placed::OverTheTotal | Placed::Not) => NotCopied::NoPlainFile,
            Err(why) => why,
        };
        let waits = &mut self.library_copies.waiting[at];
        let gone = why == NotCopied::Gone;
        if !(gone && waits.gone) {
            crate::applog::event("media", &format!("{} isn't in the library: {why:?}", from.display()));
        }
        waits.gone = gone;
        waits.after = Some(Instant::now() + AGAIN_AFTER);
        match why {
            NotCopied::Stopped => {}
            NotCopied::Changed if waits.changes < MOST_CHANGES => waits.changes += 1,
            // It goes on once the drive is back: said once, and whoever waits needn't.
            NotCopied::Gone => {
                let said = went(&name);
                let jobs = std::mem::take(&mut waits.jobs);
                let tell = waits.notice.is_none() && (begun || waits.told_of);
                if tell {
                    waits.notice = Some(said.clone());
                }
                for job in jobs {
                    self.finish_job(Some(job), Err(said.clone()));
                }
                if let Some(running) = self.running.as_mut().filter(|_| tell) {
                    running.home_state.notices.warning(said);
                    running.home_window.request_redraw();
                }
            }
            why => {
                let waits = self.library_copies.waiting.remove(at);
                let said = why_not(&name, &why);
                self.end_copy(waits, Err(said.clone()));
                self.say_trouble(said);
                self.save_media_list();
                self.say_all_copied();
            }
        }
    }

    /// The item's file is its copy from now on. A video that plays goes on from the file it has, and the
    /// copy takes over where it would go round or end.
    fn copy_takes_over(&mut self, index: usize, from: &Path, copy: &Path) {
        let Some(id) = self.show.media().get(index).map(|item| item.id) else { return };
        crate::applog::event("media", &format!("{} is copied to {}", from.display(), copy.display()));
        self.media_file_is(index, copy);
        if crate::media::is_video(copy)
            && let Err(problem) = self.play_new_file_next(id, copy)
        {
            crate::applog::event("video", &format!("{} plays on from its drive: {problem}", from.display()));
        }
    }

    /// An item is in the library now.
    fn copied(&mut self, waits: Waits, name: &str) {
        self.library_copies.done += 1;
        // A video in a box on a slide names its file itself, and goes on naming the old one.
        let on_a_slide = crate::media::is_video(&waits.from) && self.placed_somewhere(&waits.from);
        let said = if on_a_slide {
            tf(
                "notices.copies.on_a_slide",
                "{name} is in the library now, but a slide or a theme it was put on before may still take it from its drive. Put it there again from the media bin.",
                &[("name", name)],
            )
        } else {
            tf("notices.copies.copied", "{name} is in the library now.", &[("name", name)])
        };
        if let Some(running) = self.running.as_mut().filter(|_| on_a_slide) {
            running.home_state.notices.warning(said.clone());
        }
        self.end_copy(waits, Ok(said));
        self.say_all_copied();
    }

    /// Said once the last one is done: the drive can be taken out.
    fn say_all_copied(&mut self) {
        if !self.library_copies.waiting.is_empty() {
            return;
        }
        let done = std::mem::take(&mut self.library_copies.done);
        if let Some(running) = self.running.as_mut().filter(|_| done > 0) {
            running.home_state.notices.info(tn(
                "notices.copies.all",
                done,
                "{n} picture or video is copied into the library, and shows without its drive.",
                "{n} pictures and videos are copied into the library, and show without their drive.",
                &[],
            ));
            running.home_window.request_redraw();
        }
    }

    /// The library had this item's file, as another item (`other`): one just added that nothing uses yet
    /// goes from the bin, as adding a file twice adds it once, and the media playlists it was put in have the
    /// other. One in use stays as it is.
    fn copied_before(&mut self, waits: Waits, index: usize, copy: &Path, other: &str) {
        let name = self.show.media()[index].name.clone();
        let words = [("name", name.as_str()), ("other", other)];
        let used = self.media_in_use().contains(&waits.id) || self.placed_somewhere(&waits.from);
        let said = if used {
            tf(
                "notices.copies.twice_used",
                "The library has the same file as {name} already: {other} in the media bin. {name} still plays from its drive; use {other} to show it without.",
                &words,
            )
        } else {
            if let Some(running) = self.running.as_mut() {
                crate::media::relocated_in_playlists(&mut running.home_state.media_playlists, &waits.from, copy);
            }
            self.delete_from_bin(vec![index]);
            tf("notices.copies.twice", "{name} is in the media bin already, as {other}, so it is there once.", &words)
        };
        self.end_copy(waits, Ok(said.clone()));
        self.save_media_list();
        self.remote_bin_changed();
        if let Some(running) = self.running.as_mut() {
            running.home_state.notices.info(said);
            running.home_window.request_redraw();
        }
        self.say_all_copied();
    }

    /// The app quits: the copy under way stops, and what is written of it goes (at the next start at the
    /// latest, `bundle::tidy_copying`). What is to come stays in the media list, and goes on then.
    pub(crate) fn stop_library_copies(&mut self) {
        self.library_copies.stopped = true;
        if let Some(copy) = &self.library_copies.under_way {
            copy.watch.stop();
        }
        let jobs: Vec<u64> = self.library_copies.waiting.iter_mut().flat_map(|waits| waits.jobs.drain(..)).collect();
        for job in jobs {
            self.finish_job(Some(job), Err(AT_QUIT.to_owned()));
        }
    }
}

/// Why a followed folder's file isn't copied.
pub(crate) fn followed(name: &str) -> String {
    tf(
        "notices.copies.followed",
        "{name} is in a folder that a media playlist follows, and stays there.",
        &[("name", name)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(number: u128) -> Uuid {
        Uuid::from_u128(number)
    }

    #[test]
    fn copies_go_one_after_another_and_one_whose_drive_is_gone_waits() {
        let mut copies = LibraryCopies::default();
        let now = Instant::now();
        copies.add(id(1), "/stick/a.mp4".into(), true);
        copies.add(id(2), "/stick/b.mp4".into(), true);
        copies.add(id(1), "/stick/a.mp4".into(), true);
        assert_eq!(copies.waiting.len(), 2, "each once");
        assert_eq!(copies.next(now).map(|waits| waits.id), Some(id(1)));
        copies.under_way = Some(UnderWay { id: id(1), watch: Arc::default() });
        assert!(copies.next(now).is_none(), "one at a time");
        assert_eq!(copies.shown(), Shown { under_way: Some((id(1), 0)), waiting: vec![id(2)] });
        assert_eq!(copies.look_again(now), Some(now + TOLD_EVERY));
        // Its drive is gone: the next one goes first, and it is looked for again later.
        copies.under_way = None;
        copies.waiting[0].after = Some(now + AGAIN_AFTER);
        assert_eq!(copies.next(now).map(|waits| waits.id), Some(id(2)));
        copies.waiting.remove(1);
        assert!(copies.next(now).is_none());
        assert_eq!(copies.look_again(now), Some(now + AGAIN_AFTER));
        assert_eq!(copies.next(now + AGAIN_AFTER).map(|waits| waits.id), Some(id(1)));
        assert!(copies.is_to_come(id(1)) && !copies.is_to_come(id(2)), "kept in the media list until it is copied");
        // As the app quits none is begun, and it is still kept.
        copies.stopped = true;
        assert!(copies.next(now + AGAIN_AFTER).is_none() && copies.look_again(now).is_none());
        assert!(copies.is_to_come(id(1)));
    }

    #[test]
    fn a_tile_says_how_far_its_copy_is_and_that_one_waits() {
        let shown = Shown { under_way: Some((id(1), 40)), waiting: vec![id(2)] };
        assert_eq!(shown.on_tile(id(1)).map(|(words, _)| words).as_deref(), Some("Copying 40%"));
        assert_eq!(shown.on_tile(id(2)).map(|(words, _)| words).as_deref(), Some("Not copied yet"));
        assert_eq!(shown.on_tile(id(3)), None);
        assert!(shown.has(id(1)) && shown.has(id(2)) && !shown.has(id(3)));
    }

    #[test]
    fn a_file_is_in_the_library_only_when_its_path_stays_there() {
        let library = Path::new("/home/anna/SoftPresenter");
        assert!(is_in(&library.join("Media").join("Sky.mp4"), library));
        assert!(!is_in(Path::new("/media/stick/Sky.mp4"), library));
        assert!(!is_in(&library.join("..").join("Sky.mp4"), library));
        assert!(!is_in(Path::new("/home/anna/SoftPresenter 2/Sky.mp4"), library));
    }

    #[test]
    fn why_a_file_is_not_copied_is_said_in_plain_words() {
        let said = why_not("Sky.mp4", &NotCopied::NoRoom { needed: 3 << 30, free: 4 << 30 });
        assert_eq!(
            said,
            "There isn't enough room on this computer to copy Sky.mp4 into the library: it needs 3.0 GB, 4.0 GB is \
             free, and SoftPresenter leaves 2.0 GB free. It still plays from its drive."
        );
        assert_eq!(
            why_not("Sky.mp4", &NotCopied::Failed("Access is denied.".to_owned())),
            "Couldn't copy Sky.mp4 into the library: Access is denied. It still plays from where it is."
        );
    }
}
