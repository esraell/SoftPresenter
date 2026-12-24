//! Pictures and videos of the media bin copied into the library, so that they show without the stick,
//! outside disk or share they came from.
//!
//! One added from such a drive ([`crate::drives`]) is copied by itself; one on a disk of the computer's own
//! stays where it is, unless somebody asks (Copy into the Library in its menu, `sp media copy`). The tile
//! is used from its old place meanwhile. Once the copy is whole (it is written under a name of its own and
//! then renamed, `bundle::copy_watched`), the item's file is the copy: its id, its name, its settings and
//! the playlists stay, and a video that is playing plays on. Every item has a file of its own: another
//! item's copy is never shared, and no item is ever taken out of the bin here.
//!
//! One copy at a time, on a thread of its own (`bringing`), and none while a video or a live input is on a
//! screen: the disk is theirs then. What is to come is kept in the media list (`media::Entry::to_library`),
//! so a quit or a drive taken out only puts it off. The person's own file is only ever read.
//!
//! The copy is also the look whether its drive is there, held or not: it begins with one, and one that finds
//! no file, or another one (a second stick called "NO NAME"), puts off all of that drive.
//!
//! A share that has gone may never answer, and a thread that waits for it can't be ended. So it is left
//! behind: the others go on, and that drive is asked again once the thread is back, or after a long pause.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sp_model::Uuid;

use crate::App;
use crate::added_again::{Drives, MadeOf, Originals};
use crate::bundle::{FileMark, NotCopied, Watch};
use crate::i18n::{quoted, t, tf, tn};
use crate::images::Made;
use crate::outside::Waiting;

const GB: u64 = 1 << 30;

/// What a copy somebody asked for leaves free on the disk: as much as a file sent from a phone.
const KEEP_FREE: u64 = crate::remote::server::upload::KEEP_FREE;

/// More than this to copy by itself in one go is asked about first.
const ASK_ABOVE: u64 = 20 * GB;

/// How long until a file that was changing, or a drive that is gone, is looked at again: twice as long each
/// time, up to the most.
const AGAIN_AFTER: Duration = Duration::from_secs(10);
const MOST_PAUSE: Duration = Duration::from_secs(300);

/// How often a file may change while it is copied before it is left where it is.
const MOST_CHANGES: u8 = 5;

/// How long a drive may leave one question unanswered before it counts as gone, and how often that is
/// looked at.
const SILENT_FOR: Duration = Duration::from_secs(30);
const LOOKED_AT_EVERY: Duration = Duration::from_secs(5);

/// How long until such a drive is asked again, when the thread that waits for it isn't back: each time may
/// leave one more waiting.
const SILENT_PAUSE: Duration = Duration::from_secs(15 * 60);

/// How long copies may wait for a video or a live input to end before that is said.
const LONG_HELD: Duration = Duration::from_secs(10 * 60);

/// Told of a copy asked for with a command as the app quits.
const AT_QUIT: &str = "SoftPresenter is quitting; it goes on copying the next time it is open.";

/// Why an item is to be copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wish {
    /// It was added from a drive that goes away.
    ByItself,
    /// So were many at once: not before somebody says yes.
    OnceAllowed,
    /// Somebody asked for it.
    Asked,
    /// Whether its drive goes away isn't known yet: kept only for the next start, which looks again.
    DriveNotKnown,
}

/// What the media list keeps of an item to be copied: why, and which file it is, once that is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToCome {
    pub wish: Wish,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<FileMark>,
}

/// What the media list keeps of an item whose file is a copy in the library: which file it was made of, and
/// how that was. Added again, that file is in the bin already; one of its name that has changed is another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopiedFrom {
    pub path: PathBuf,
    pub file: FileMark,
}

/// What the media strip shows of the copies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// The item being copied.
    pub under_way: Option<Uuid>,
    /// The items that wait for their turn.
    pub waiting: Vec<Uuid>,
    /// Those that wait for somebody's yes, or for their drive to come back.
    pub put_off: Vec<Uuid>,
}

impl Shown {
    /// Whether this item is being copied, or is when its turn comes.
    pub fn has(&self, id: Uuid) -> bool {
        self.under_way == Some(id) || self.waiting.contains(&id)
    }

    /// What the item's tile says, and under the pointer.
    pub fn on_tile(&self, id: Uuid) -> Option<(&'static str, &'static str)> {
        if self.under_way == Some(id) {
            let hint = t(
                "media.copying_in.hint",
                "It is being copied into the library. Leave its drive in until this is gone; you can show it meanwhile.",
            );
            return Some((t("media.copying_in", "Copying to the library"), hint));
        }
        (self.waiting.contains(&id) || self.put_off.contains(&id)).then(|| {
            let hint = t(
                "media.copy_waits.hint",
                "It is copied into the library when its turn comes and no video is on the screens. Leave its drive in until this is gone; you can show it meanwhile.",
            );
            (t("media.copy_waits", "Not copied yet"), hint)
        })
    }
}

/// An item to be copied.
#[derive(Debug)]
struct Waits {
    id: Uuid,
    /// Its file as it was when this was decided: an item whose file is another now is left alone.
    from: PathBuf,
    to_come: ToCome,
    /// The jobs of the commands that asked for it.
    jobs: Vec<u64>,
    /// Somebody asked for it, or it was added this run: they hear why it isn't copied. One kept from the
    /// last run whose drive isn't there is marked missing in the bin already.
    told_of: bool,
    /// Its drive wasn't there at the last try, and it waited this long since; zero while it is.
    away: Duration,
    /// Its drive was away, or the app was closed, since its file was last seen: another file there now is
    /// another stick's.
    was_away: bool,
    /// Not before this.
    after: Option<Instant>,
    /// How often its file changed while it was copied.
    changes: u8,
    /// How long it waited since its file was last found changed.
    settles: Duration,
    /// The notice that says it waits, and why.
    notice: Option<(Lacks, String)>,
}

/// Why what is on a drive waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lacks {
    /// The drive is gone.
    Drive,
    /// It doesn't answer.
    Answer,
    /// It has another file of that name: another stick is in, or the file was saved again.
    File,
}

impl Waits {
    /// Whether it is copied when its turn comes: neither its drive nor a yes is missing.
    fn goes_on(&self) -> bool {
        self.away.is_zero() && self.to_come.wish != Wish::OnceAllowed
    }

    /// How large its file is, as far as that is known.
    fn size(&self) -> u64 {
        self.to_come.file.map_or(0, |file| file.size)
    }
}

/// Whether one question of a drive has gone unanswered for too long.
#[derive(Debug, Default)]
struct Silence(Option<(u64, Instant)>);

impl Silence {
    fn too_long(&mut self, question: Option<u64>, now: Instant) -> bool {
        let since = |question: u64| match self.0 {
            Some((same, since)) if same == question => (question, since),
            _ => (question, now),
        };
        self.0 = question.map(since);
        self.0.is_some_and(|(_, since)| now.duration_since(since) >= SILENT_FOR)
    }
}

/// The copy under way, by the number of its work.
#[derive(Debug)]
struct UnderWay {
    work: u64,
    id: Uuid,
    from: PathBuf,
    watch: Arc<Watch>,
    silence: Silence,
}

/// The copies into the library, those under way and those to come.
#[derive(Debug, Default)]
pub(crate) struct LibraryCopies {
    /// Items just added, whose drive is to be looked at.
    added: Vec<Uuid>,
    /// Those whose drive is being looked at.
    looked_at: Vec<Uuid>,
    waiting: Vec<Waits>,
    /// The copies made, by their items, each with what it was made of. It counts for as long as the item's
    /// file is that copy.
    made: HashMap<Uuid, (PathBuf, CopiedFrom)>,
    /// The drives asked whether they have the original of one.
    pub(crate) drives: Drives,
    under_way: Option<UnderWay>,
    /// Since when a video or a live input has held the copies up, and the notice that says so.
    held: Option<Instant>,
    held_notice: Option<String>,
    /// The drives that never answered, each with the work that waits for it still.
    silent: Vec<(PathBuf, u64)>,
    /// Many at once were allowed: what is added while those are copied isn't asked about.
    allowed: bool,
    /// What the question in the notices says: how many, and how much.
    question: (u64, u64),
    /// How many have been copied since the queue was last empty that need their drive no more.
    done: u64,
    /// The media list as the queue was last compared with it.
    list_seen: u64,
    /// Something changed that the window shows.
    changed: bool,
    /// The app quits: none is begun any more.
    stopped: bool,
}

impl LibraryCopies {
    /// This item was just added: if its file goes away with its drive, it is copied.
    pub(crate) fn added(&mut self, id: Uuid) {
        self.added.push(id);
    }

    /// This item is to be copied, from `from`. For one that is already, a person's wish counts, for the file
    /// that is there now, and at once.
    fn add(&mut self, id: Uuid, from: PathBuf, to_come: ToCome) {
        self.changed = true;
        if self.waiting.is_empty() {
            self.allowed = false;
        }
        if let Some(waits) = self.waiting.iter_mut().find(|waits| waits.id == id && waits.from == from) {
            waits.told_of = true;
            if to_come.wish == Wish::Asked {
                (waits.was_away, waits.settles) = (false, Duration::ZERO);
                (waits.to_come, waits.after, waits.away) = (to_come, None, Duration::ZERO);
            }
            return;
        }
        self.waiting.push(Waits {
            id,
            from,
            to_come,
            jobs: Vec::new(),
            told_of: true,
            away: Duration::ZERO,
            was_away: false,
            after: None,
            changes: 0,
            settles: Duration::ZERO,
            notice: None,
        });
    }

    /// One the last run left to be copied.
    pub(crate) fn go_on_with(&mut self, id: Uuid, from: PathBuf, to_come: ToCome) {
        if to_come.wish == Wish::DriveNotKnown {
            return self.added(id);
        }
        self.add(id, from, to_come);
        if let Some(waits) = self.waiting.last_mut() {
            (waits.told_of, waits.was_away) = (false, true);
        }
    }

    /// Files found to go away with their drive are to be copied. With more than [`ASK_ABOVE`] to come,
    /// none that hasn't begun is before somebody says yes.
    fn add_by_themselves(&mut self, files: Vec<(Uuid, PathBuf, FileMark)>) {
        for (id, from, file) in files {
            self.add(id, from, ToCome { wish: Wish::ByItself, file: Some(file) });
        }
        let waits = |waits: &&mut Waits| waits.to_come.wish != Wish::Asked;
        let total: u64 = self.waiting.iter_mut().filter(waits).map(|waits| waits.size()).sum();
        if total > ASK_ABOVE && !self.allowed {
            let begun = self.under_way.as_ref().map(|copy| copy.id);
            for waits in self.waiting.iter_mut().filter(waits).filter(|waits| Some(waits.id) != begun) {
                waits.to_come.wish = Wish::OnceAllowed;
            }
        }
    }

    /// This item's file `copy` was made of another.
    pub(crate) fn was_copied(&mut self, id: Uuid, copy: PathBuf, from: CopiedFrom) {
        self.made.insert(id, (copy, from));
    }

    /// What this item's file, now at `path`, was made of, if it is a copy.
    pub(crate) fn copied_from(&self, id: Uuid, path: &Path) -> Option<&CopiedFrom> {
        self.made.get(&id).filter(|(copy, _)| copy == path).map(|(_, from)| from)
    }

    /// The command whose job this is hears what comes of the item's copy.
    pub(crate) fn tell(&mut self, id: Uuid, job: u64) {
        if let Some(waits) = self.waiting.iter_mut().find(|waits| waits.id == id) {
            waits.jobs.push(job);
        }
    }

    /// What the media list keeps of this item, if it is still to be copied.
    pub(crate) fn to_come(&self, id: Uuid) -> Option<ToCome> {
        let waits = self.waiting.iter().find(|waits| waits.id == id).map(|waits| waits.to_come);
        let not_known = self.added.contains(&id) || self.looked_at.contains(&id);
        waits.or_else(|| not_known.then_some(ToCome { wish: Wish::DriveNotKnown, file: None }))
    }

    /// Whether this item is still to be copied, as far as is known.
    pub(crate) fn is_to_come(&self, id: Uuid) -> bool {
        self.waiting.iter().any(|waits| waits.id == id)
    }

    /// Whether nothing is to be said or copied: the usual, at every pass of the loop.
    fn idle(&self) -> bool {
        !self.changed && self.waiting.is_empty() && self.under_way.is_none()
    }

    /// Where this copy's item is in the queue.
    fn place_of(&self, copy: &UnderWay) -> Option<usize> {
        self.waiting.iter().position(|waits| waits.id == copy.id && waits.from == copy.from)
    }

    /// The next one to copy: none while one is under way.
    fn next(&self, now: Instant) -> Option<&Waits> {
        let free = self.under_way.is_none() && !self.stopped;
        let due =
            |waits: &&Waits| waits.to_come.wish != Wish::OnceAllowed && waits.after.is_none_or(|after| after <= now);
        self.waiting.iter().filter(|_| free).find(due)
    }

    /// Which file is being copied is kept, once it has been found: its drive is there then, however long the
    /// copy is held. Whether that is new.
    fn note_file(&mut self) -> bool {
        let Some(copy) = &self.under_way else { return false };
        let (Some(at), Some(file)) = (self.place_of(copy), copy.watch.seen()) else { return false };
        let drive = drive_of(&copy.from);
        self.is_back(&drive);
        self.waiting[at].was_away = false;
        self.waiting[at].to_come.file.replace(file) != Some(file)
    }

    /// The file of the item at this place isn't as it was at the last look (`found`), or changed while it was
    /// read, which counts as a try. It is looked at again after a while, twice as long each time, and copied
    /// once it is as at the look before. False after too many tries.
    fn changed(&mut self, at: usize, found: Option<FileMark>, now: Instant) -> bool {
        let waits = &mut self.waiting[at];
        match found {
            Some(found) => waits.to_come.file = Some(found),
            None if waits.changes >= MOST_CHANGES => return false,
            None => waits.changes += 1,
        }
        waits.settles = (waits.settles * 2).clamp(AGAIN_AFTER, MOST_PAUSE);
        waits.after = Some(now + waits.settles);
        true
    }

    /// The file of the item at this place isn't there: its drive has gone. All from that drive wait, twice as
    /// long as the last time, and the others go before this one then.
    fn put_off(&mut self, at: usize, silent: bool, now: Instant) {
        let waits = self.waiting.remove(at);
        let drive = drive_of(&waits.from);
        self.waiting.push(waits);
        for waits in self.waiting.iter_mut().filter(|waits| waits.from.starts_with(&drive)) {
            waits.away = if silent { SILENT_PAUSE } else { (waits.away * 2).clamp(AGAIN_AFTER, MOST_PAUSE) };
            (waits.after, waits.was_away) = (Some(now + waits.away), true);
        }
    }

    /// This drive has answered: what waited for it goes on.
    fn is_back(&mut self, drive: &Path) {
        self.silent.retain(|(silent, _)| silent != drive);
        for waits in self.waiting.iter_mut().filter(|waits| !waits.away.is_zero() && waits.from.starts_with(drive)) {
            (waits.away, waits.after) = (Duration::ZERO, None);
            self.changed = true;
        }
    }

    /// The copy whose drive has left a question unanswered for too long is left behind.
    fn leave_silent(&mut self, now: Instant) -> Option<UnderWay> {
        let copy = self.under_way.as_mut()?;
        if !copy.silence.too_long(copy.watch.unanswered(), now) {
            return None;
        }
        let copy = self.under_way.take()?;
        copy.watch.stop();
        self.silent.push((drive_of(&copy.from), copy.work));
        Some(copy)
    }

    /// Has the copies wait while a video or a live input is on (`held`), or go on. How many wait (never
    /// none), once that has lasted for long and hasn't been said.
    fn hold(&mut self, held: bool, now: Instant) -> Option<u64> {
        if let Some(copy) = &self.under_way {
            copy.watch.hold(held);
        }
        if held != self.held.is_some() {
            self.held = held.then_some(now);
            self.changed = true;
        }
        let long = self.held.is_some_and(|since| now.duration_since(since) >= LONG_HELD);
        let waiting = self.waiting.iter().filter(|waits| waits.goes_on()).count() as u64;
        (long && self.held_notice.is_none() && waiting > 0).then_some(waiting)
    }

    /// When to look again.
    fn look_again(&self, now: Instant) -> Option<Instant> {
        if self.stopped {
            return None;
        }
        if self.under_way.is_some() {
            return Some(now + LOOKED_AT_EVERY);
        }
        self.waiting.iter().filter_map(|waits| waits.after).filter(|after| *after > now).min()
    }

    fn shown(&self) -> Shown {
        let under_way = self.under_way.as_ref().filter(|_| self.held.is_none()).map(|copy| copy.id);
        let mut shown = Shown { under_way, ..Shown::default() };
        for waits in self.waiting.iter().filter(|waits| Some(waits.id) != under_way) {
            let list = if waits.goes_on() { &mut shown.waiting } else { &mut shown.put_off };
            list.push(waits.id);
        }
        shown
    }
}

/// The drive a file is on, going by its path alone, as a drive that doesn't answer can't be asked: the letter
/// or the share on Windows, else the folder drives are put in and the next one (or two, under /media).
pub(crate) fn drive_of(file: &Path) -> PathBuf {
    let folders = match file.components().nth(1) {
        _ if cfg!(windows) => 1,
        Some(Component::Normal(first)) if first == "run" => 5,
        Some(Component::Normal(first)) if first == "media" => 4,
        _ => 3,
    };
    let parts = file.parent().unwrap_or(file).components();
    parts.take(folders).collect()
}

/// What a copy leaves free on a disk of this size: 2 GB when somebody asked for it. One made by itself
/// leaves more, a tenth of the disk or 10 GB, whichever is less.
fn keeps_free(wish: Wish, disk: Option<u64>) -> u64 {
    match wish {
        Wish::Asked => KEEP_FREE,
        _ => disk.map_or(10 * GB, |disk| (disk / 10).min(10 * GB)).max(KEEP_FREE),
    }
}

/// Whether what a drive lacks needn't be said, after what was said `before` of what is on it.
fn already_told(mut before: impl Iterator<Item = Lacks>, lacks: Lacks) -> bool {
    before.any(|said| said == Lacks::File || lacks != Lacks::File)
}

/// Whether a file is in the library already. (A path that climbs is taken as being elsewhere.)
pub(crate) fn in_library(path: &Path) -> bool {
    crate::bible_store::data_dir().is_some_and(|library| is_in(path, &library))
}

pub(crate) fn is_in(path: &Path, library: &Path) -> bool {
    path.starts_with(library) && !path.components().any(|part| part == std::path::Component::ParentDir)
}

fn went(name: &str) -> String {
    tf(
        "notices.copies.gone",
        "{name} isn't in the library yet: its drive was taken out or doesn't answer. The copying goes on once it is back.",
        &[("name", name)],
    )
}

fn has_changed(name: &str) -> String {
    tf(
        "notices.copies.another",
        "{name} isn't in the library yet: the file there isn't the one that was added. To have the one there now, choose Copy into the Library in its menu.",
        &[("name", name)],
    )
}

fn not_in_the_bin() -> String {
    t("notices.copies.no_item", "It is no longer in the media bin.").to_owned()
}

/// Why a copy isn't made, in words for the person: it stays where it is.
fn why_not(name: &str, why: &NotCopied) -> String {
    let error = match why {
        NotCopied::NoRoom { needed, free, kept } => {
            return tf(
                "notices.copies.no_room",
                "There isn't enough room on this computer to copy {name} into the library: it needs {needed}, {free} is free, and SoftPresenter leaves {kept} free. It still plays from its drive.",
                &[
                    ("name", name),
                    ("needed", &crate::pack::size_words(*needed)),
                    ("free", &crate::pack::size_words(*free)),
                    ("kept", &crate::pack::size_words(*kept)),
                ],
            );
        }
        NotCopied::NoPlainFile => t("notices.copies.link", "it is a link to another file").to_owned(),
        NotCopied::Another(_) | NotCopied::Changed => t("notices.copies.changed", "the file kept changing").to_owned(),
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
    /// It is copied when its turn comes: not while a video or a live input is on (`held`).
    ToCome { held: bool },
}

impl App {
    /// Which of `files`, about to be added, copies in the library were made of: asked once for them all.
    pub(crate) fn originals_among(&mut self, files: &[PathBuf]) -> Originals {
        let mut made = MadeOf::default();
        for item in self.show.media() {
            if let Some(from) = self.library_copies.copied_from(item.id, &item.path) {
                made.note(item.id, &item.path, from);
            }
        }
        self.library_copies.drives.originals(files, made)
    }

    /// The bin's item of this file: the one that shows it, or whose copy in the library was made of it.
    pub(crate) fn item_of_file(&self, file: &Path, originals: &Originals) -> Option<&sp_model::MediaItem> {
        let media = self.show.media();
        let by_copy = || originals.of(file).and_then(|original| media.iter().find(|item| item.id == original.id));
        media.iter().find(|item| item.path == file).or_else(by_copy)
    }

    /// The copy of the item this file is the original of is gone: the item shows the file itself again, with
    /// its name and everything else as it was, and is copied anew if the file goes away with its drive.
    /// Whether there was such an item.
    pub(crate) fn bring_back_from(&mut self, file: &Path, originals: &Originals) -> bool {
        let Some(original) = originals.of(file).filter(|original| original.copy_gone) else { return false };
        let media = self.show.media();
        let Some(index) = media.iter().position(|item| item.id == original.id) else { return false };
        if media.iter().any(|item| item.path == file) {
            return false;
        }
        let name = media[index].name.clone();
        crate::applog::event("media", &format!("{name}: its copy is gone, and it shows {} again", file.display()));
        self.library_copies.added(original.id);
        self.file_takes_over(index, file, name);
        true
    }

    /// The item at this place has this file from now on. A video of it that plays goes on from the file it has,
    /// and this one takes over where it would go round or end: the old one may not be there to be opened again.
    fn file_takes_over(&mut self, index: usize, file: &Path, name: String) {
        let (id, old) = (self.show.media()[index].id, self.show.media()[index].path.clone());
        self.media_file_is(index, file, name);
        if crate::media::is_video(file)
            && let Err(problem) = self.play_new_file_next(id, file)
        {
            crate::applog::event("video", &format!("{} plays on as it was: {problem}", old.display()));
        }
    }

    /// Copy into the Library, or `media copy`: refused with why.
    pub(crate) fn copy_into_library(&mut self, id: Uuid) -> Result<Asked, String> {
        let item = self.show.media().iter().find(|item| item.id == id);
        let Some(item) = item else {
            return Err(not_in_the_bin());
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
        let silent = self.library_copies.silent.iter().any(|(drive, _)| path.starts_with(drive));
        self.library_copies.add(id, path, ToCome { wish: Wish::Asked, file: None });
        self.save_media_list();
        if silent {
            // (It is asked once more, but nobody waits for that.)
            return Err(went(&name));
        }
        Ok(Asked::ToCome { held: self.video_or_input_on() })
    }

    /// The question about many files at once is answered: they are copied, or stay on their drive.
    pub(crate) fn answer_copies(&mut self, copy: bool) {
        self.library_copies.changed = true;
        self.library_copies.allowed = copy;
        let asked_about = |waits: &Waits| waits.to_come.wish == Wish::OnceAllowed;
        if copy {
            for waits in self.library_copies.waiting.iter_mut().filter(|waits| asked_about(waits)) {
                waits.to_come.wish = Wish::ByItself;
            }
        } else {
            self.library_copies.waiting.retain(|waits| !asked_about(waits));
        }
        self.save_media_list();
    }

    /// Whether a video or a live input is on any layer or screen. (A Room box that follows a main computer
    /// shows that one's picture, which may be either.)
    fn video_or_input_on(&self) -> bool {
        self.a_video_plays()
            || !self.live_ndi_sources(false).is_empty()
            || self
                .announcing
                .as_ref()
                .and_then(|on| on.item)
                .is_some_and(|id| self.show.media().iter().any(|item| item.id == id && item.ndi.is_some()))
            || self.room_following()
    }

    /// Looks at what was added, begins the next copy or has the one under way wait, and has the strip say
    /// what is copied. Says when to look again.
    pub(crate) fn tick_library_copies(&mut self) -> Option<Instant> {
        self.running.as_ref()?;
        self.look_at_drives();
        if self.library_copies.idle() {
            return None;
        }
        self.leave_copies_of_nothing();
        let now = Instant::now();
        if let Some(copy) = self.library_copies.leave_silent(now)
            && let Some(at) = self.library_copies.place_of(&copy)
        {
            self.went_away(at, &copy, Lacks::Answer);
        }
        if self.library_copies.note_file() {
            self.save_media_list();
        }
        let next = self.library_copies.next(now).map(|waits| (waits.id, waits.from.clone(), waits.to_come));
        // (Asked only with something to hold: every pass of the loop comes by here.)
        let copies = &self.library_copies;
        let any = next.is_some() || copies.under_way.is_some() || copies.waiting.iter().any(Waits::goes_on);
        let held = any && self.video_or_input_on();
        if let Some((id, from, to_come)) = next {
            self.begin_copy(id, from, to_come, held);
        }
        let held_long = self.library_copies.hold(held, now);
        self.say_held(held, held_long);
        if std::mem::take(&mut self.library_copies.changed) {
            self.ask_about_copies();
            let shown = self.library_copies.shown();
            if let Some(running) = self.running.as_mut() {
                running.home_state.library_copies = shown;
                running.home_window.request_redraw();
            }
        }
        self.library_copies.look_again(now)
    }

    /// Has the drives of the items just added looked at, on a thread, and those that go away with theirs
    /// put in the queue.
    fn look_at_drives(&mut self) {
        if self.library_copies.added.is_empty() {
            return;
        }
        let added = std::mem::take(&mut self.library_copies.added);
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
            self.save_media_list();
            return;
        }
        let ids: Vec<Uuid> = files.iter().map(|(id, _)| *id).collect();
        self.library_copies.looked_at.extend(&ids);
        // Those not there (any more) stay not known, for the next start.
        let look = move || {
            let there = |(id, file): &(Uuid, PathBuf)| std::fs::symlink_metadata(file).is_ok().then_some(*id);
            let known: Vec<Uuid> = files.iter().filter_map(there).collect();
            Ok((crate::drives::that_go(files), known))
        };
        // (Until the system has said it, nothing is copied from there, however long that takes.)
        type Found = (Vec<(Uuid, PathBuf, FileMark)>, Vec<Uuid>);
        self.bringing.start(Vec::new(), look, |app, _, found: Result<Found, String>| {
            let (found, known) = found.unwrap_or_default();
            app.library_copies.looked_at.retain(|id| !known.contains(id));
            if !found.is_empty() {
                app.library_copies.add_by_themselves(found);
                // (Compared with the bin at the next pass: one may have been deleted meanwhile.)
                app.library_copies.list_seen = 0;
            }
            app.save_media_list();
        });
    }

    /// Says once that the copies have waited for a video or a live input for long (how many do), and takes it
    /// back when they go on.
    fn say_held(&mut self, held: bool, long: Option<u64>) {
        let Some(running) = self.running.as_mut() else { return };
        let notices = &mut running.home_state.notices;
        if let Some(n) = long {
            let said = tn(
                "notices.copies.held",
                n,
                "{n} picture or video isn't in the library yet: it is copied once no video or live input is on the screens. Leave its drive in until then.",
                "{n} pictures and videos aren't in the library yet: they are copied once no video or live input is on the screens. Leave their drive in until then.",
                &[],
            );
            notices.warning(said.clone());
            self.library_copies.held_notice = Some(said);
        } else if !held && let Some(said) = self.library_copies.held_notice.take() {
            notices.withdraw_warning(&said);
        }
    }

    /// Asks in the notices whether so much is to be copied; the words follow what waits for the answer.
    fn ask_about_copies(&mut self) {
        let asked_about = self.library_copies.waiting.iter().filter(|waits| waits.to_come.wish == Wish::OnceAllowed);
        let question = asked_about.fold((0, 0), |(n, size), waits| (n + 1, size + waits.size()));
        let Some(running) = self.running.as_mut() else { return };
        if std::mem::replace(&mut self.library_copies.question, question) == question {
            return;
        }
        let notices = &mut running.home_state.notices;
        notices.settle(Waiting::Copies);
        if question.0 > 0 {
            notices.ask_to_copy(tn(
                "notices.copies.many",
                question.0,
                "{n} picture or video ({size}) is on a drive that can be taken out. Copy it into the library, so that it shows without the drive?",
                "{n} pictures and videos ({size}) are on a drive that can be taken out. Copy them into the library, so that they show without the drive?",
                &[("size", &crate::pack::size_words(question.1))],
            ));
        }
    }

    /// Leaves out the items that are gone from the bin, or whose file is another one now (located); a copy
    /// under way for one is stopped, and goes. Only once the bin has changed.
    fn leave_copies_of_nothing(&mut self) {
        let list = self.show.media_version();
        if std::mem::replace(&mut self.library_copies.list_seen, list) == list {
            return;
        }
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
            self.end_copy(waits, Err(not_in_the_bin()));
        }
    }

    /// One that no longer waits: the notice that its drive was gone goes, and the commands that asked hear
    /// what came of it.
    fn end_copy(&mut self, waits: Waits, result: Result<String, String>) {
        self.library_copies.changed = true;
        if let (Some((_, notice)), Some(running)) = (&waits.notice, self.running.as_mut()) {
            running.home_state.notices.withdraw_warning(notice);
        }
        for job in waits.jobs {
            self.finish_job(Some(job), result.clone());
        }
    }

    fn begin_copy(&mut self, id: Uuid, from: PathBuf, to_come: ToCome, held: bool) {
        let Some(library) = crate::bible_store::data_dir() else { return };
        let watch = Arc::new(Watch::default());
        watch.hold(held);
        let (watched, copied) = (Arc::clone(&watch), from.clone());
        crate::applog::event("media", &format!("copying {} into the library", from.display()));
        let work = move || {
            let keep_free = keeps_free(to_come.wish, fs4::total_space(&library).ok());
            // Where the pictures and videos of songs brought in go too.
            let folder = library.join("Media");
            Ok(crate::bundle::copy_watched(
                &copied,
                &folder,
                to_come.file,
                &watched,
                keep_free,
                &crate::pack::free_space,
            ))
        };
        let work =
            self.bringing.start(Vec::new(), work, |app, work, copied: Result<Result<Arc<Made>, NotCopied>, String>| {
                app.copy_done(work, copied.unwrap_or_else(|why| Err(NotCopied::Failed(why))));
            });
        self.library_copies.under_way = Some(UnderWay { work, id, from, watch, silence: Silence::default() });
        self.library_copies.changed = true;
    }

    /// The copy of an item's file is there, or isn't. (Of one left behind, or whose item has left the bin or
    /// is somewhere else now, nothing is kept: `Made` takes its file away as it goes.)
    fn copy_done(&mut self, work: u64, copied: Result<Arc<Made>, NotCopied>) {
        if let Some(at) = self.library_copies.silent.iter().position(|(_, waits)| *waits == work) {
            let (drive, _) = self.library_copies.silent.remove(at);
            self.library_copies.is_back(&drive);
        }
        self.library_copies.note_file();
        let Some(copy) = self.library_copies.under_way.take_if(|copy| copy.work == work) else { return };
        self.library_copies.changed = true;
        let index = self.show.media().iter().position(|item| item.id == copy.id && item.path == copy.from);
        let (Some(index), Some(at)) = (index, self.library_copies.place_of(&copy)) else { return };
        let why = match copied {
            Ok(made) => {
                self.library_copies.is_back(&drive_of(&copy.from));
                self.copy_takes_over(index, at, made.path());
                // The bin shows it from here on.
                made.keep();
                return;
            }
            Err(why) => why,
        };
        crate::applog::event("media", &format!("{} isn't in the library: {why:?}", copy.from.display()));
        match why {
            NotCopied::Another(_) if self.library_copies.waiting[at].was_away => {
                // (Told after a restart too: the bin shows it as there.)
                self.library_copies.waiting[at].told_of = true;
                self.went_away(at, &copy, Lacks::File);
            }
            NotCopied::Another(found) => {
                self.library_copies.changed(at, Some(found), Instant::now());
                self.save_media_list();
            }
            NotCopied::Changed if self.library_copies.changed(at, None, Instant::now()) => {}
            // (Its item was gone, and is back.)
            NotCopied::Stopped => {}
            NotCopied::Gone => self.went_away(at, &copy, Lacks::Drive),
            why => {
                let waits = self.library_copies.waiting.remove(at);
                let said = why_not(&self.show.media()[index].name, &why);
                self.end_copy(waits, Err(said.clone()));
                self.say_trouble(said);
                self.save_media_list();
                self.say_all_copied();
            }
        }
    }

    /// The drive of the one at this place in the queue is gone, doesn't answer, or has another file there: what
    /// is on it is copied once it is back. Said once for them all (another file also after that its drive was
    /// gone, as something else helps then), and whoever waits for one of them needn't.
    fn went_away(&mut self, at: usize, copy: &UnderWay, lacks: Lacks) {
        let name = self.show.media().iter().find(|item| item.id == copy.id).map(|item| item.name.clone());
        let name = name.unwrap_or_else(|| crate::file_name(&copy.from));
        let said = if lacks == Lacks::File { has_changed(&name) } else { went(&name) };
        self.library_copies.changed = true;
        self.library_copies.put_off(at, lacks == Lacks::Answer, Instant::now());
        let drive = drive_of(&copy.from);
        let mut from_it: Vec<&mut Waits> =
            self.library_copies.waiting.iter_mut().filter(|waits| waits.from.starts_with(&drive)).collect();
        let jobs: Vec<u64> = from_it.iter_mut().flat_map(|waits| std::mem::take(&mut waits.jobs)).collect();
        let told = already_told(from_it.iter().filter_map(|waits| waits.notice.as_ref()).map(|(of, _)| *of), lacks);
        let tell = !told && (copy.watch.seen().is_some() || from_it.iter().any(|waits| waits.told_of));
        // (The one it is said of is the last: `put_off`.)
        let last = from_it.last_mut().filter(|_| tell);
        let before = last.and_then(|waits| waits.notice.replace((lacks, said.clone())));
        for job in jobs {
            self.finish_job(Some(job), Err(said.clone()));
        }
        if let Some(running) = self.running.as_mut().filter(|_| tell) {
            if let Some((_, before)) = before {
                running.home_state.notices.withdraw_warning(&before);
            }
            running.home_state.notices.warning(said);
        }
        // (What could be copied may be all there now.)
        self.say_all_copied();
    }

    /// The file of the item at this place is its copy from now on, and it waits no more. A video that plays
    /// goes on from the file it has, and the copy takes over where it would go round or end.
    fn copy_takes_over(&mut self, index: usize, at: usize, copy: &Path) {
        let waits = self.library_copies.waiting.remove(at);
        let name = self.show.media()[index].name.clone();
        crate::applog::event("media", &format!("{} is copied to {}", waits.from.display(), copy.display()));
        if let Some(file) = waits.to_come.file {
            let from = CopiedFrom { path: waits.from.clone(), file };
            self.library_copies.was_copied(waits.id, copy.to_owned(), from);
        }
        self.file_takes_over(index, copy, name.clone());
        // A video in a box names its file itself, and goes on naming the old one.
        let still = self.still_named_by(&waits.from);
        let said = if still.is_empty() {
            self.library_copies.done += 1;
            tf("notices.copies.copied", "{name} is in the library now.", &[("name", &name)])
        } else {
            tf(
                "notices.copies.still_named",
                "{name} is in the library now, but its drive is still needed for: {places}. Put it there again from the media bin to do without.",
                &[("name", &name), ("places", &crate::pack_look::listed(&still))],
            )
        };
        if let Some(running) = self.running.as_mut().filter(|_| !still.is_empty()) {
            running.home_state.notices.warning(said.clone());
        }
        self.end_copy(waits, Ok(said));
        self.say_all_copied();
    }

    /// The songs, themes, props and stage layouts that show this file in a box of their own, by name.
    fn still_named_by(&self, path: &Path) -> Vec<String> {
        // Themes, props and layouts are few: looked for in all they keep, with the path as it is in JSON.
        let written = serde_json::to_string(&path.to_string_lossy()).unwrap_or_default();
        fn holds(thing: &impl Serialize, written: &str) -> bool {
            serde_json::to_string(thing).map_or(true, |json| json.contains(written))
        }
        let on = |slide: &sp_model::Slide| crate::images::on_slide(slide, path);
        let songs = self.show.presentations().iter().filter(|song| song.slides().any(|(_, slide)| on(slide)));
        let mut names: Vec<String> = songs.map(|song| quoted(&song.title)).collect();
        names.extend(self.themes.iter().filter(|theme| holds(*theme, &written)).map(|theme| quoted(&theme.name)));
        if let Some(running) = &self.running {
            let state = &running.home_state;
            names.extend(state.props.iter().filter(|prop| on(&prop.slide)).map(|prop| quoted(&prop.name)));
            let layouts = state.stage_layouts.iter().filter(|layout| holds(*layout, &written));
            names.extend(layouts.map(|layout| quoted(&layout.name)));
            if names.is_empty() && state.editing.as_ref().is_some_and(|draft| on(&draft.slide)) {
                names.push(t("notices.copies.edited", "the slide being edited").to_owned());
            }
        }
        names
    }

    /// Said once no more can be copied for now: these need their drive no more.
    fn say_all_copied(&mut self) {
        if self.library_copies.waiting.iter().any(Waits::goes_on) {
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
        }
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

    fn copying(copies: &mut LibraryCopies, number: u128, from: &str, work: u64) {
        let watch = Arc::new(Watch::default());
        copies.under_way =
            Some(UnderWay { work, id: id(number), from: from.into(), watch, silence: Silence::default() });
    }

    const BY_ITSELF: ToCome = ToCome { wish: Wish::ByItself, file: None };

    fn next(copies: &LibraryCopies, now: Instant) -> Option<Uuid> {
        copies.next(now).map(|waits| waits.id)
    }

    #[test]
    fn copies_go_one_after_another() {
        let mut copies = LibraryCopies::default();
        let now = Instant::now();
        for (number, from) in [(1, "/Volumes/Stick/a.mp4"), (2, "/Volumes/Stick/b.mp4"), (1, "/Volumes/Stick/a.mp4")] {
            copies.add(id(number), from.into(), BY_ITSELF);
        }
        assert_eq!(copies.waiting.len(), 2, "each once");
        assert_eq!(next(&copies, now), Some(id(1)));
        copying(&mut copies, 1, "/Volumes/Stick/a.mp4", 7);
        assert_eq!(next(&copies, now), None, "one at a time");
        let shown = Shown { under_way: Some(id(1)), waiting: vec![id(2)], ..Shown::default() };
        assert_eq!(copies.shown(), shown);
        copies.under_way = None;
        copies.waiting[0].after = Some(now + AGAIN_AFTER);
        assert_eq!(next(&copies, now), Some(id(2)), "one that was changing lets the others go first");
        assert_eq!(copies.look_again(now), Some(now + AGAIN_AFTER));
        assert_eq!(next(&copies, now + AGAIN_AFTER), Some(id(1)));
        // As the app quits none is begun, and they are still kept.
        copies.stopped = true;
        assert!(next(&copies, now + AGAIN_AFTER).is_none() && copies.look_again(now).is_none());
        assert_eq!(copies.to_come(id(1)), Some(BY_ITSELF));
    }

    /// While a video or a live input is on, the copy under way is held and its tile waits; that is said once
    /// after ten minutes.
    #[test]
    fn copies_held_for_long_are_told_of_once() {
        let mut copies = LibraryCopies::default();
        let now = Instant::now();
        copies.add(id(1), "/Volumes/Stick/a.mp4".into(), BY_ITSELF);
        copying(&mut copies, 1, "/Volumes/Stick/a.mp4", 7);
        assert_eq!(copies.hold(true, now), None);
        assert_eq!((copies.shown().under_way, copies.shown().waiting), (None, vec![id(1)]));
        assert_eq!(copies.hold(true, now + LONG_HELD / 2), None);
        assert_eq!(copies.hold(true, now + LONG_HELD), Some(1));
        copies.held_notice = Some("said".to_owned());
        assert_eq!(copies.hold(true, now + LONG_HELD * 2), None, "once");
        assert_eq!(copies.hold(false, now + LONG_HELD * 2), None);
        assert_eq!(copies.shown().under_way, Some(id(1)), "it goes on by itself");
    }

    /// A drive that is back while a video is on: its copies are held, not put off, as soon as the file is
    /// found; and before that nothing is said of them.
    #[test]
    fn copies_held_from_a_drive_that_is_back_count_as_waiting() {
        let dir = crate::bundle::tests::TempDir::new("back");
        let file = dir.0.join("a.mp4");
        std::fs::write(&file, "a").unwrap();
        let from = file.to_str().unwrap();
        let mut copies = LibraryCopies::default();
        let now = Instant::now();
        copies.add(id(1), file.clone(), BY_ITSELF);
        copies.put_off(0, false, now);
        copying(&mut copies, 1, from, 7);
        assert_eq!(copies.hold(true, now), None);
        assert!(!copies.note_file(), "not found yet");
        assert_eq!(copies.hold(true, now + LONG_HELD), None, "never that none wait");
        // The copy finds its file, and waits before the first piece.
        let watch = Arc::clone(&copies.under_way.as_ref().unwrap().watch);
        let media = dir.0.join("Media");
        std::thread::scope(|scope| {
            let copy = scope.spawn(|| crate::bundle::copy_watched(&file, &media, None, &watch, 0, &|_| None));
            while watch.seen().is_none() && !copy.is_finished() {
                std::thread::sleep(Duration::from_millis(5));
            }
            let seen = (copies.note_file(), copies.shown().waiting, copies.hold(true, now + LONG_HELD));
            watch.stop();
            assert_eq!(copy.join().unwrap().map(|_| ()), Err(NotCopied::Stopped));
            assert_eq!(seen, (true, vec![id(1)], Some(1)));
        });
    }

    /// What is on a drive that is gone is tried less and less often, one file for them all; once one is
    /// copied, the others go on.
    #[test]
    fn a_drive_that_is_gone_is_tried_less_and_less_often() {
        let mut copies = LibraryCopies::default();
        let mut now = Instant::now();
        for (number, file) in [(1, "a.mp4"), (2, "b.mp4")] {
            copies.go_on_with(id(number), Path::new("/Volumes/Stick").join(file), BY_ITSELF);
        }
        let (mut pauses, mut tried) = (Vec::new(), Vec::new());
        for _ in 0..7 {
            tried.extend(next(&copies, now));
            copies.put_off(0, false, now);
            assert_eq!(next(&copies, now), None, "all of that drive wait");
            let then = copies.look_again(now).expect("it is tried again");
            pauses.push(then.duration_since(now).as_secs());
            now = then;
        }
        assert_eq!(pauses, [10, 20, 40, 80, 160, 300, 300]);
        assert_eq!(tried[..3], [id(1), id(2), id(1)], "in turn: one deleted from the stick holds up no other");
        copies.add(id(3), "/Volumes/Stick/c.mp4".into(), BY_ITSELF);
        copies.put_off(0, false, now);
        assert_eq!(copies.shown().put_off.len(), 3);
        copies.is_back(Path::new("/Volumes/Stick"));
        assert!(next(&copies, now).is_some() && copies.shown().put_off.is_empty());
    }

    /// An export still being written when it is added is looked at less and less often, which is no try, and
    /// copied once it has stopped growing. One that changes each time it is read is given up.
    #[test]
    fn a_file_that_grows_for_long_is_copied_in_the_end() {
        let dir = crate::bundle::tests::TempDir::new("grows");
        let (from, media) = (dir.0.join("Export.mp4"), dir.0.join("Media"));
        let (mut copies, mut now) = (LibraryCopies::default(), Instant::now());
        std::fs::write(&from, "a").unwrap();
        let file = Some(FileMark::of(&std::fs::metadata(&from).unwrap()));
        copies.add(id(1), from.clone(), ToCome { file, ..BY_ITSELF });
        let mut pauses = Vec::new();
        for looks in 1..20 {
            if looks <= 7 {
                std::fs::write(&from, "a".repeat(1 + looks)).unwrap();
            }
            let known = copies.next(now).expect("it is due").to_come.file;
            let copied = crate::bundle::copy_watched(&from, &media, known, &Watch::default(), 0, &|_| None);
            let Err(why) = copied else { break };
            let NotCopied::Another(found) = why else { panic!("{why:?}") };
            assert!(copies.changed(0, Some(found), now));
            let then = copies.look_again(now).expect("it is looked at again");
            pauses.push(then.duration_since(now).as_secs());
            now = then;
        }
        assert_eq!(pauses, [10, 20, 40, 80, 160, 300, 300], "and at the eighth look it is copied");
        let tries = (0..9).take_while(|_| copies.changed(0, None, now)).count();
        assert_eq!(tries, usize::from(MOST_CHANGES));
    }

    /// One whose drive wasn't known at the quit is looked at again at the next start; no other is.
    #[test]
    fn an_item_whose_drive_is_not_known_yet_is_kept_for_the_next_start() {
        let (mut copies, mut next_run) = (LibraryCopies::default(), LibraryCopies::default());
        copies.added(id(1));
        copies.looked_at.push(id(2));
        for number in [1, 2, 3] {
            if let Some(to_come) = copies.to_come(id(number)) {
                next_run.go_on_with(id(number), "/Volumes/Stick/a.mp4".into(), to_come);
            }
        }
        assert!(next_run.waiting.is_empty());
        assert_eq!(next_run.added, [id(1), id(2)]);
    }

    /// A share that never answers is left behind, and with it what waits on the same one; the others go on.
    #[test]
    fn a_drive_that_never_answers_does_not_hold_up_the_others() {
        let (hung, same, other) = match cfg!(windows) {
            true => (r"\\nas\media\a.mp4", r"\\nas\media\more\b.mp4", r"E:\c.mp4"),
            false => ("/Volumes/Share/a.mp4", "/Volumes/Share/more/b.mp4", "/Volumes/Stick/c.mp4"),
        };
        let mut copies = LibraryCopies::default();
        let now = Instant::now();
        for (number, from) in [(1, hung), (2, same), (3, other)] {
            copies.add(id(number), from.into(), BY_ITSELF);
        }
        copying(&mut copies, 1, hung, 7);
        // Between two questions (held for a video, say) nothing is wrong, however long that is.
        assert!(copies.leave_silent(now).is_none() && copies.leave_silent(now + SILENT_FOR * 9).is_none());
        let watch = Arc::clone(&copies.under_way.as_ref().unwrap().watch);
        watch.ask(|| {
            assert!(copies.leave_silent(now).is_none());
            assert!(copies.leave_silent(now + SILENT_FOR / 2).is_none(), "a slow answer");
            assert_eq!(copies.leave_silent(now + SILENT_FOR).map(|copy| copy.id), Some(id(1)));
        });
        copies.put_off(0, true, now);
        assert_eq!(next(&copies, now), Some(id(3)), "the one on another drive");
        copies.waiting.retain(|waits| waits.id != id(3));
        assert_eq!(next(&copies, now), None, "the silent one is left alone for a while");
        assert_eq!(next(&copies, now + SILENT_PAUSE), Some(id(2)), "and asked again without a restart");
        // Its thread has come back.
        copies.is_back(&drive_of(Path::new(hung)));
        assert!(next(&copies, now) == Some(id(2)) && copies.silent.is_empty());
    }

    #[test]
    fn a_drive_is_told_by_the_path_alone() {
        let same = |one: &str, other: &str| Path::new(other).starts_with(drive_of(Path::new(one)));
        if cfg!(windows) {
            assert!(same(r"E:\a.mp4", r"E:\more\b.mp4") && !same(r"E:\a.mp4", r"F:\b.mp4"));
            assert!(!same(r"\\nas\media\a.mp4", r"\\nas\songs\b.mp4"));
            return;
        }
        assert!(same("/Volumes/Share/a.mp4", "/Volumes/Share/more/b.mp4"));
        assert!(!same("/Volumes/Share/a.mp4", "/Volumes/Stick/b.mp4"));
        assert!(!same("/run/media/anna/Share/a.mp4", "/run/media/anna/Stick/b.mp4"));
        assert!(!same("/media/anna/Share/a.mp4", "/media/anna/Stick/b.mp4"));
        assert!(!same("/mnt/share/a.mp4", "/mnt/stick/b.mp4"));
    }

    #[test]
    fn more_than_twenty_gigabytes_at_once_waits_for_a_yes() {
        let mut copies = LibraryCopies::default();
        let now = Instant::now();
        let file = |number: u128, size: u64| {
            (id(number), PathBuf::from(format!("/Volumes/Stick/{number}.mp4")), FileMark { size, changed: 1 })
        };
        let wish = |copies: &LibraryCopies, number| copies.to_come(id(number)).map(|to_come| to_come.wish);
        copies.add_by_themselves(vec![file(1, 12 * GB)]);
        assert_eq!(next(&copies, now), Some(id(1)));
        copies.add_by_themselves(vec![file(2, 8 * GB)]);
        assert_eq!(wish(&copies, 2), Some(Wish::ByItself), "twenty and no more");
        copies.add_by_themselves(vec![file(3, 1)]);
        assert_eq!(next(&copies, now), None);
        assert_eq!(copies.shown().put_off, [id(1), id(2), id(3)]);
        // One somebody asks for goes at once, and the media list keeps the others' question.
        copies.add(id(2), "/Volumes/Stick/2.mp4".into(), ToCome { wish: Wish::Asked, file: None });
        assert_eq!(next(&copies, now), Some(id(2)));
        assert_eq!(wish(&copies, 1), Some(Wish::OnceAllowed));
        // Allowed, what is added while they are copied isn't asked about again.
        copies.allowed = true;
        copies.add_by_themselves(vec![file(4, 30 * GB)]);
        assert_eq!(wish(&copies, 4), Some(Wish::ByItself));
    }

    #[test]
    fn a_copy_made_by_itself_leaves_more_of_the_disk_free() {
        assert_eq!(keeps_free(Wish::ByItself, Some(500 * GB)), 10 * GB);
        assert_eq!(keeps_free(Wish::ByItself, Some(60 * GB)), 6 * GB);
        assert_eq!(keeps_free(Wish::ByItself, Some(8 * GB)), 2 * GB);
        assert_eq!(keeps_free(Wish::ByItself, None), 10 * GB);
        assert_eq!(keeps_free(Wish::Asked, Some(500 * GB)), 2 * GB);
    }

    #[test]
    fn a_tile_says_that_it_is_copied_or_waits() {
        let shown = Shown { under_way: Some(id(1)), waiting: vec![id(2)], put_off: vec![id(3)] };
        let says = |number| shown.on_tile(id(number)).map(|(words, _)| words);
        assert_eq!(says(1), Some("Copying to the library"));
        assert_eq!((says(2), says(3), says(4)), (Some("Not copied yet"), Some("Not copied yet"), None));
        assert!(shown.has(id(1)) && shown.has(id(2)) && !shown.has(id(3)), "one asked about can be asked for");
    }

    #[test]
    fn a_file_is_in_the_library_only_when_its_path_stays_there() {
        let library = Path::new("/home/anna/SoftPresenter");
        assert!(is_in(&library.join("Media").join("Sky.mp4"), library));
        assert!(!is_in(Path::new("/media/stick/Sky.mp4"), library));
        assert!(!is_in(&library.join("..").join("Sky.mp4"), library));
        assert!(!is_in(Path::new("/home/anna/SoftPresenter 2/Sky.mp4"), library));
    }

    /// What a copy was made of counts only while the item's file is that copy.
    #[test]
    fn an_item_located_somewhere_else_is_no_copy_any_more() {
        let (copy, mut copies) = (Path::new("/library/Media/Sky.png"), LibraryCopies::default());
        let from = CopiedFrom { path: "/Volumes/Stick/Sky.png".into(), file: FileMark { size: 3, changed: 1 } };
        copies.was_copied(id(1), copy.to_owned(), from.clone());
        assert_eq!(copies.copied_from(id(1), copy), Some(&from));
        assert_eq!(copies.copied_from(id(1), Path::new("/home/anna/Sky.png")), None);
    }

    /// That a drive is gone is said once; that it has another file now is said also after that.
    #[test]
    fn another_file_on_a_drive_is_told_of_after_the_drive_was_gone() {
        let told = |before: &[Lacks], lacks| already_told(before.iter().copied(), lacks);
        assert!(!told(&[], Lacks::Drive) && !told(&[], Lacks::File));
        assert!(told(&[Lacks::Drive], Lacks::Answer) && !told(&[Lacks::Drive], Lacks::File));
        assert!(told(&[Lacks::Drive, Lacks::File], Lacks::File) && told(&[Lacks::File], Lacks::Drive));
        assert!(has_changed("Sky.mp4").contains("choose Copy into the Library"), "what helps");
    }

    #[test]
    fn why_a_file_is_not_copied_is_said_in_plain_words() {
        let said = why_not("Sky.mp4", &NotCopied::NoRoom { needed: 3 * GB, free: 4 * GB, kept: 2 * GB });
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
