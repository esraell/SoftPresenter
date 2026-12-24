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
//! A share that has gone may never answer, and what waits for it can't be ended. So it is left behind: the
//! others go on, and nothing more is asked of that drive until the thread that waits has come back.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sp_model::Uuid;

use crate::App;
use crate::bundle::{NotCopied, Watch};
use crate::i18n::{quoted, t, tf, tn};
use crate::outside::Waiting;
use crate::pack::Placed;

const GB: u64 = 1 << 30;

/// What a copy somebody asked for leaves free on the disk: as much as a file sent from a phone.
const KEEP_FREE: u64 = crate::remote::server::upload::KEEP_FREE;

/// More than this to copy by itself in one go is asked about first.
const ASK_ABOVE: u64 = 20 * GB;

/// How long until a file that was changing, or a drive that is gone, is looked at again; for a drive, twice
/// as long each time it still isn't there, up to the most.
const AGAIN_AFTER: Duration = Duration::from_secs(10);
const MOST_PAUSE: Duration = Duration::from_secs(300);

/// How often a file may change while it is copied before it is left where it is.
const MOST_CHANGES: u8 = 5;

/// How long the system may take to say what drive a file is on, before it counts as one that goes away.
const DRIVE_KNOWN_WITHIN: Duration = Duration::from_secs(12);

/// How long a drive may leave one question unanswered before it counts as gone, and how often that is
/// looked at.
const SILENT_FOR: Duration = Duration::from_secs(30);
const LOOKED_AT_EVERY: Duration = Duration::from_secs(5);

/// Told of a copy asked for with a command as the app quits.
const AT_QUIT: &str = "SoftPresenter is quitting; it goes on copying the next time it is open.";

/// Why an item is to be copied, as the media list keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wish {
    /// It was added from a drive that goes away.
    ByItself,
    /// So were many at once: not before somebody says yes. How large it is.
    OnceAllowed(u64),
    /// Somebody asked for it.
    Asked,
}

/// What the media strip shows of the copies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// The item being copied.
    pub under_way: Option<Uuid>,
    /// The items that wait for their turn, or for their drive to come back.
    pub waiting: Vec<Uuid>,
    /// Those that wait for somebody's yes.
    pub asked_about: Vec<Uuid>,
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
        (self.waiting.contains(&id) || self.asked_about.contains(&id)).then(|| {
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
    /// How large it is, once known.
    size: u64,
    wish: Wish,
    /// The jobs of the commands that asked for it.
    jobs: Vec<u64>,
    /// Somebody asked for it, or it was added this run: they hear why it isn't copied. One kept from the
    /// last run whose drive isn't there is marked missing in the bin already.
    told_of: bool,
    /// Its drive isn't there, or that is yet to be seen: it is copied once a look finds its file.
    gone: bool,
    /// Not before this.
    after: Option<Instant>,
    /// How often its file changed while it was copied.
    changes: u8,
    /// The notice that says it waits for its drive.
    notice: Option<String>,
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

/// The look whether files that were gone are there again: one for them all.
#[derive(Debug)]
struct Look {
    work: u64,
    files: Vec<PathBuf>,
    /// The place in `files` it is at.
    at: Arc<AtomicU64>,
    silence: Silence,
}

/// Items just added whose drives are being looked at, and until when that is waited for.
#[derive(Debug)]
struct DriveLook {
    work: u64,
    until: Instant,
    files: Vec<(Uuid, PathBuf)>,
}

/// The copies into the library, those under way and those to come.
#[derive(Debug, Default)]
pub(crate) struct LibraryCopies {
    /// Items just added, whose drive is to be looked at, and those it is being looked at for.
    added: Vec<Uuid>,
    drives: Vec<DriveLook>,
    waiting: Vec<Waits>,
    under_way: Option<UnderWay>,
    look: Option<Look>,
    /// When the next such look is due, and how long the pause before it is.
    look_after: Option<Instant>,
    pause: Duration,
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

    /// This item is to be copied, from `from`. For one that is already, a person's wish counts.
    fn add(&mut self, id: Uuid, from: PathBuf, size: u64, wish: Wish) {
        self.changed = true;
        if self.waiting.is_empty() {
            self.allowed = false;
        }
        if let Some(waits) = self.waiting.iter_mut().find(|waits| waits.id == id && waits.from == from) {
            waits.told_of = true;
            if wish == Wish::Asked {
                waits.wish = wish;
            }
            return;
        }
        self.waiting.push(Waits {
            id,
            from,
            size,
            wish,
            jobs: Vec::new(),
            told_of: true,
            gone: false,
            after: None,
            changes: 0,
            notice: None,
        });
    }

    /// One the last run left to be copied: once its drive is seen to be there.
    pub(crate) fn go_on_with(&mut self, id: Uuid, from: PathBuf, wish: Wish) {
        let size = if let Wish::OnceAllowed(size) = wish { size } else { 0 };
        self.add(id, from, size, wish);
        if let Some(waits) = self.waiting.last_mut() {
            (waits.told_of, waits.gone) = (false, true);
        }
    }

    /// Files found to go away with their drive are to be copied. With more than [`ASK_ABOVE`] to come,
    /// none that hasn't begun is before somebody says yes.
    fn add_by_themselves(&mut self, files: Vec<(Uuid, PathBuf, u64)>) {
        for (id, from, size) in files {
            self.add(id, from, size, Wish::ByItself);
        }
        let waits = |waits: &&mut Waits| waits.wish != Wish::Asked;
        let total: u64 = self.waiting.iter_mut().filter(waits).map(|waits| waits.size).sum();
        if total > ASK_ABOVE && !self.allowed {
            let begun = self.under_way.as_ref().map(|copy| copy.id);
            for waits in self.waiting.iter_mut().filter(waits).filter(|waits| Some(waits.id) != begun) {
                waits.wish = Wish::OnceAllowed(waits.size);
            }
        }
    }

    /// The command whose job this is hears what comes of the item's copy.
    pub(crate) fn tell(&mut self, id: Uuid, job: u64) {
        if let Some(waits) = self.waiting.iter_mut().find(|waits| waits.id == id) {
            waits.jobs.push(job);
        }
    }

    /// Whether this item is still to be copied, and why, for the media list.
    pub(crate) fn to_come(&self, id: Uuid) -> Option<Wish> {
        self.waiting.iter().find(|waits| waits.id == id).map(|waits| waits.wish)
    }

    /// Whether nothing is said, looked at or copied: the usual, at every pass of the loop.
    fn idle(&self) -> bool {
        !self.changed && self.waiting.is_empty() && self.under_way.is_none() && self.drives.is_empty()
    }

    fn answers(&self, waits: &Waits) -> bool {
        !self.silent.iter().any(|(drive, _)| waits.from.starts_with(drive))
    }

    /// The next one to copy: none while one is under way, or while a video or a live input is on (`held`).
    fn next(&self, now: Instant, held: bool) -> Option<&Waits> {
        let free = self.under_way.is_none() && !self.stopped && !held;
        self.waiting.iter().filter(|_| free).find(|waits| {
            !waits.gone
                && !matches!(waits.wish, Wish::OnceAllowed(_))
                && waits.after.is_none_or(|after| after <= now)
                && self.answers(waits)
        })
    }

    /// The files to look for: those that were gone, all together, when that is due.
    fn to_look_for(&self, now: Instant) -> Vec<(Uuid, PathBuf)> {
        if self.look.is_some() || self.stopped || self.look_after.is_some_and(|after| after > now) {
            return Vec::new();
        }
        let gone = self.waiting.iter().filter(|waits| waits.gone && self.answers(waits));
        gone.map(|waits| (waits.id, waits.from.clone())).collect()
    }

    /// The look is over, and these are there again; with none, the next one is made later.
    fn found(&mut self, found: &[Uuid], now: Instant) {
        for waits in self.waiting.iter_mut().filter(|waits| found.contains(&waits.id)) {
            waits.gone = false;
        }
        let longer = if found.is_empty() { self.pause * 2 } else { AGAIN_AFTER };
        self.pause = longer.clamp(AGAIN_AFTER, MOST_PAUSE);
        self.look_after = Some(now + self.pause);
    }

    /// The copy or the look whose drive has left a question unanswered for too long is left behind: its
    /// drive counts as gone. The item it was copying.
    fn leave_silent(&mut self, now: Instant) -> Option<UnderWay> {
        if let Some(look) = &mut self.look
            && look.silence.too_long(Some(look.at.load(Relaxed)), now)
            && let Some(look) = self.look.take()
        {
            let at = usize::try_from(look.at.load(Relaxed)).unwrap_or(usize::MAX);
            self.silent.extend(look.files.get(at).map(|file| (drive_of(file), look.work)));
            self.found(&[], now);
        }
        let copy = self.under_way.as_mut()?;
        if !copy.silence.too_long(copy.watch.unanswered(), now) {
            return None;
        }
        let copy = self.under_way.take()?;
        copy.watch.stop();
        self.silent.push((drive_of(&copy.from), copy.work));
        Some(copy)
    }

    /// When to look again.
    fn look_again(&self, now: Instant) -> Option<Instant> {
        if self.stopped {
            return None;
        }
        let busy = self.under_way.is_some() || self.look.is_some();
        let gone = self.waiting.iter().any(|waits| waits.gone && self.answers(waits));
        let drives = self.drives.iter().map(|look| look.until);
        let after = self.waiting.iter().filter(|_| self.under_way.is_none()).filter_map(|waits| waits.after);
        let look = self.look_after.filter(|_| gone && self.look.is_none());
        // (One whose time has come waits for a video to end, or for the copy under way.)
        let later = drives.chain(after).chain(look).filter(|at| *at > now);
        later.chain(busy.then_some(now + LOOKED_AT_EVERY)).min()
    }

    fn shown(&self) -> Shown {
        let under_way = self.under_way.as_ref().map(|copy| copy.id);
        let mut shown = Shown { under_way, ..Shown::default() };
        for waits in self.waiting.iter().filter(|waits| Some(waits.id) != under_way) {
            let asked_about = matches!(waits.wish, Wish::OnceAllowed(_));
            let list = if asked_about { &mut shown.asked_about } else { &mut shown.waiting };
            list.push(waits.id);
        }
        shown
    }
}

/// The drive a file is on, going by its path alone, as a drive that doesn't answer can't be asked: the letter
/// or the share on Windows, else the folder drives are put in and the next one (or two, under /media).
fn drive_of(file: &Path) -> PathBuf {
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
        "{name} isn't in the library yet: its drive was taken out, or doesn't answer. The copying goes on once it is back.",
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
    /// It is copied when its turn comes: not while a video or a live input is on (`held`).
    ToCome { held: bool },
}

impl App {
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
        self.library_copies.add(id, path, 0, Wish::Asked);
        if let Some(waits) = self.library_copies.waiting.iter_mut().find(|waits| waits.id == id) {
            // Asked for now: looked at now.
            (waits.after, waits.gone) = (None, false);
        }
        self.save_media_list();
        Ok(Asked::ToCome { held: self.video_or_input_on() })
    }

    /// The question about many files at once is answered: they are copied, or stay on their drive.
    pub(crate) fn answer_copies(&mut self, copy: bool) {
        self.library_copies.changed = true;
        self.library_copies.allowed = copy;
        let asked_about = |waits: &Waits| matches!(waits.wish, Wish::OnceAllowed(_));
        if copy {
            for waits in self.library_copies.waiting.iter_mut().filter(|waits| asked_about(waits)) {
                waits.wish = Wish::ByItself;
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
        self.drives_not_known(now);
        if let Some(copy) = self.library_copies.leave_silent(now) {
            let at =
                self.library_copies.waiting.iter().position(|waits| waits.id == copy.id && waits.from == copy.from);
            if let Some(at) = at {
                self.went_away(at, true);
            }
        }
        let could = self.library_copies.under_way.is_some() || self.library_copies.next(now, false).is_some();
        let held = could && self.video_or_input_on();
        if let Some(copy) = &self.library_copies.under_way {
            copy.watch.hold(held);
        }
        let next = self.library_copies.next(now, held).map(|waits| (waits.id, waits.from.clone(), waits.wish));
        if let Some((id, from, wish)) = next {
            self.begin_copy(id, from, wish);
        }
        self.look_for_gone(now);
        if std::mem::take(&mut self.library_copies.changed) {
            self.ask_about_copies();
            let shown = self.library_copies.shown();
            if let Some(running) = self.running.as_mut() {
                running.home_state.library_copies = shown;
                running.home_window.request_redraw();
            }
        }
        // (Held, it looks for itself whether the video is off: nothing else need wake the app then.)
        let again = held.then_some(now + LOOKED_AT_EVERY);
        self.library_copies.look_again(now).into_iter().chain(again).min()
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
            return;
        }
        let looked_at = files.clone();
        let look = move || Ok(crate::drives::that_go(looked_at));
        let work =
            self.bringing.start(Vec::new(), look, |app, work, found: Result<Vec<(Uuid, PathBuf, u64)>, String>| {
                // (Too late, they are in the queue already.)
                if let Some(at) = app.library_copies.drives.iter().position(|look| look.work == work) {
                    app.library_copies.drives.remove(at);
                    app.these_go(found.unwrap_or_default());
                }
            });
        self.library_copies.drives.push(DriveLook { work, until: Instant::now() + DRIVE_KNOWN_WITHIN, files });
    }

    /// A drive the system couldn't say anything of in time counts as one that goes away.
    fn drives_not_known(&mut self, now: Instant) {
        while let Some(at) = self.library_copies.drives.iter().position(|look| look.until <= now) {
            let look = self.library_copies.drives.remove(at);
            self.these_go(look.files.into_iter().map(|(id, from)| (id, from, 0)).collect());
        }
    }

    fn these_go(&mut self, files: Vec<(Uuid, PathBuf, u64)>) {
        if !files.is_empty() {
            self.library_copies.add_by_themselves(files);
            // (Compared with the bin at the next pass: one may have been deleted meanwhile.)
            self.library_copies.list_seen = 0;
            self.save_media_list();
        }
    }

    /// Looks, on one thread for them all, whether the files whose drives were gone are there again.
    fn look_for_gone(&mut self, now: Instant) {
        let files = self.library_copies.to_look_for(now);
        if files.is_empty() {
            return;
        }
        let at = Arc::new(AtomicU64::new(0));
        let (looks_at, paths) = (Arc::clone(&at), files.iter().map(|(_, from)| from.clone()).collect());
        let look = move || {
            let mut found = Vec::new();
            for (at, (id, from)) in (0u64..).zip(files) {
                looks_at.store(at, Relaxed);
                if std::fs::symlink_metadata(from).is_ok() {
                    found.push(id);
                }
            }
            Ok(found)
        };
        let work = self.bringing.start(Vec::new(), look, |app, work, found: Result<Vec<Uuid>, String>| {
            app.library_copies.silent.retain(|(_, waits)| *waits != work);
            app.library_copies.look.take_if(|look| look.work == work);
            app.library_copies.found(&found.unwrap_or_default(), Instant::now());
        });
        self.library_copies.look = Some(Look { work, files: paths, at, silence: Silence::default() });
    }

    /// Asks in the notices whether so much is to be copied; the words follow what waits for the answer.
    fn ask_about_copies(&mut self) {
        let asked_about = self.library_copies.waiting.iter().filter_map(|waits| match waits.wish {
            Wish::OnceAllowed(size) => Some(size),
            _ => None,
        });
        let question = asked_about.fold((0, 0), |(n, size), more| (n + 1, size + more));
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
        if let (Some(notice), Some(running)) = (&waits.notice, self.running.as_mut()) {
            running.home_state.notices.withdraw_warning(notice);
        }
        for job in waits.jobs {
            self.finish_job(Some(job), result.clone());
        }
    }

    fn begin_copy(&mut self, id: Uuid, from: PathBuf, wish: Wish) {
        let Some(library) = crate::bible_store::data_dir() else { return };
        // The files other items have: theirs alone.
        let taken: Vec<PathBuf> = self.show.media().iter().map(|item| item.path.clone()).collect();
        let watch = Arc::new(Watch::default());
        let (watched, copied) = (Arc::clone(&watch), from.clone());
        crate::applog::event("media", &format!("copying {} into the library", from.display()));
        let work = move || {
            let keep_free = keeps_free(wish, fs4::total_space(&library).ok());
            // Where the pictures and videos of songs brought in go too.
            let folder = library.join("Media");
            Ok(crate::bundle::copy_watched(&copied, &folder, &taken, &watched, keep_free, &crate::pack::free_space))
        };
        let work =
            self.bringing.start(Vec::new(), work, |app, work, copied: Result<Result<Placed, NotCopied>, String>| {
                app.copy_done(work, copied.unwrap_or_else(|why| Err(NotCopied::Failed(why))));
            });
        self.library_copies.under_way = Some(UnderWay { work, id, from, watch, silence: Silence::default() });
        self.library_copies.changed = true;
    }

    /// The copy of an item's file is there, or isn't. (Of one left behind, or whose item has left the bin or
    /// is somewhere else now, nothing is kept: `Made` takes its file away as it goes.)
    fn copy_done(&mut self, work: u64, copied: Result<Placed, NotCopied>) {
        self.library_copies.silent.retain(|(_, waits)| *waits != work);
        let Some(copy) = self.library_copies.under_way.take_if(|copy| copy.work == work) else { return };
        self.library_copies.changed = true;
        let index = self.show.media().iter().position(|item| item.id == copy.id && item.path == copy.from);
        let at = self.library_copies.waiting.iter().position(|waits| waits.id == copy.id && waits.from == copy.from);
        let (Some(index), Some(at)) = (index, at) else { return };
        let why = match copied {
            Ok(Placed::Made(made)) => {
                self.copy_takes_over(index, at, made.path());
                // The bin shows it from here on.
                made.keep();
                return;
            }
            Ok(Placed::There(path)) => {
                // (Another item has come to have it meanwhile: this one is copied for itself, now.)
                if !self.show.media().iter().any(|item| item.path == path) {
                    self.copy_takes_over(index, at, &path);
                }
                return;
            }
            Ok(Placed::OverTheTotal | Placed::Not) => NotCopied::NoPlainFile,
            Err(why) => why,
        };
        crate::applog::event("media", &format!("{} isn't in the library: {why:?}", copy.from.display()));
        let waits = &mut self.library_copies.waiting[at];
        match why {
            // (Its item was gone, and is back.)
            NotCopied::Stopped => {}
            NotCopied::Changed if waits.changes < MOST_CHANGES => {
                waits.changes += 1;
                waits.after = Some(Instant::now() + AGAIN_AFTER);
            }
            NotCopied::Gone => self.went_away(at, copy.watch.has_begun()),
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

    /// The drive of the one at this place in the queue is gone: it is copied once it is back. Said once, and
    /// whoever waits for it needn't.
    fn went_away(&mut self, at: usize, begun: bool) {
        self.library_copies.changed = true;
        self.library_copies.pause = AGAIN_AFTER;
        self.library_copies.look_after = Some(Instant::now() + AGAIN_AFTER);
        let waits = &mut self.library_copies.waiting[at];
        waits.gone = true;
        let name = self.show.media().iter().find(|item| item.id == waits.id).map(|item| item.name.clone());
        let said = went(&name.unwrap_or_else(|| crate::file_name(&waits.from)));
        let tell = waits.notice.is_none() && (begun || waits.told_of);
        if tell {
            waits.notice = Some(said.clone());
        }
        for job in std::mem::take(&mut waits.jobs) {
            self.finish_job(Some(job), Err(said.clone()));
        }
        if let Some(running) = self.running.as_mut().filter(|_| tell) {
            running.home_state.notices.warning(said);
        }
    }

    /// The file of the item at this place is its copy from now on, and it waits no more. A video that plays
    /// goes on from the file it has, and the copy takes over where it would go round or end.
    fn copy_takes_over(&mut self, index: usize, at: usize, copy: &Path) {
        let waits = self.library_copies.waiting.remove(at);
        let name = self.show.media()[index].name.clone();
        crate::applog::event("media", &format!("{} is copied to {}", waits.from.display(), copy.display()));
        self.media_file_is(index, copy, name.clone());
        if crate::media::is_video(copy)
            && let Err(problem) = self.play_new_file_next(waits.id, copy)
        {
            crate::applog::event("video", &format!("{} plays on from its drive: {problem}", waits.from.display()));
        }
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
        let goes_on = |waits: &Waits| !waits.gone && !matches!(waits.wish, Wish::OnceAllowed(_));
        if self.library_copies.waiting.iter().any(goes_on) {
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

    fn next(copies: &LibraryCopies, now: Instant, held: bool) -> Option<Uuid> {
        copies.next(now, held).map(|waits| waits.id)
    }

    #[test]
    fn copies_go_one_after_another_and_none_begins_while_a_video_is_on() {
        let mut copies = LibraryCopies::default();
        let now = Instant::now();
        for (number, from) in [(1, "/Volumes/Stick/a.mp4"), (2, "/Volumes/Stick/b.mp4"), (1, "/Volumes/Stick/a.mp4")] {
            copies.add(id(number), from.into(), 5, Wish::ByItself);
        }
        assert_eq!(copies.waiting.len(), 2, "each once");
        assert_eq!(next(&copies, now, true), None, "a video or a live input is on");
        assert_eq!(next(&copies, now, false), Some(id(1)), "and it goes on by itself");
        copying(&mut copies, 1, "/Volumes/Stick/a.mp4", 7);
        assert_eq!(next(&copies, now, false), None, "one at a time");
        let shown = Shown { under_way: Some(id(1)), waiting: vec![id(2)], ..Shown::default() };
        assert_eq!(copies.shown(), shown);
        copies.under_way = None;
        copies.waiting[0].after = Some(now + AGAIN_AFTER);
        assert_eq!(next(&copies, now, false), Some(id(2)), "one that was changing lets the others go first");
        assert_eq!(copies.look_again(now), Some(now + AGAIN_AFTER));
        assert_eq!(next(&copies, now + AGAIN_AFTER, false), Some(id(1)));
        // As the app quits none is begun, and they are still kept.
        copies.stopped = true;
        assert!(next(&copies, now + AGAIN_AFTER, false).is_none() && copies.look_again(now).is_none());
        assert_eq!(copies.to_come(id(1)), Some(Wish::ByItself));
    }

    /// Files whose drive is gone are looked for all together, after longer and longer pauses.
    #[test]
    fn a_drive_that_is_gone_is_looked_for_less_and_less_often() {
        let mut copies = LibraryCopies::default();
        let mut now = Instant::now();
        copies.go_on_with(id(1), "/Volumes/Stick/a.mp4".into(), Wish::ByItself);
        copies.go_on_with(id(2), "/Volumes/Stick/b.mp4".into(), Wish::Asked);
        assert_eq!(next(&copies, now, false), None, "not before their drive is seen");
        assert_eq!(copies.to_look_for(now).len(), 2, "at a start, at once");
        let mut pauses = Vec::new();
        for _ in 0..7 {
            copies.found(&[], now);
            assert!(copies.to_look_for(now).is_empty());
            let then = copies.look_again(now).expect("it is looked for again");
            pauses.push(then.duration_since(now).as_secs());
            now = then;
            assert_eq!(copies.to_look_for(now).len(), 2, "all in one look");
        }
        assert_eq!(pauses, [10, 20, 40, 80, 160, 300, 300]);
        copies.found(&[id(2)], now);
        assert_eq!(next(&copies, now, false), Some(id(2)));
        assert_eq!(copies.look_again(now), Some(now + AGAIN_AFTER), "one back: the other may follow soon");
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
            copies.add(id(number), from.into(), 5, Wish::ByItself);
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
        copies.waiting[0].gone = true;
        assert_eq!(next(&copies, now, false), Some(id(3)), "the one on another drive");
        assert!(copies.to_look_for(now).is_empty(), "nothing more is asked of the silent one");
        // Its thread has come back.
        copies.silent.retain(|(_, work)| *work != 7);
        assert_eq!(next(&copies, now, false), Some(id(2)));
        assert_eq!(copies.to_look_for(now), [(id(1), PathBuf::from(hung))]);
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
        let file = |number: u128, size: u64| (id(number), PathBuf::from(format!("/Volumes/Stick/{number}.mp4")), size);
        copies.add_by_themselves(vec![file(1, 12 * GB)]);
        assert_eq!(next(&copies, now, false), Some(id(1)));
        copies.add_by_themselves(vec![file(2, 8 * GB)]);
        assert_eq!(copies.to_come(id(2)), Some(Wish::ByItself), "twenty and no more");
        copies.add_by_themselves(vec![file(3, 1)]);
        assert_eq!(next(&copies, now, false), None);
        assert_eq!(copies.shown().asked_about, [id(1), id(2), id(3)]);
        // One somebody asks for goes at once, and the media list keeps the others' question.
        copies.add(id(2), "/Volumes/Stick/2.mp4".into(), 0, Wish::Asked);
        assert_eq!(next(&copies, now, false), Some(id(2)));
        let kept = serde_json::to_string(&copies.to_come(id(1))).unwrap();
        assert_eq!(serde_json::from_str::<Option<Wish>>(&kept).unwrap(), Some(Wish::OnceAllowed(12 * GB)));
        // Allowed, what is added while they are copied isn't asked about again.
        copies.allowed = true;
        copies.add_by_themselves(vec![file(4, 30 * GB)]);
        assert_eq!(copies.to_come(id(4)), Some(Wish::ByItself));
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
        let shown = Shown { under_way: Some(id(1)), waiting: vec![id(2)], asked_about: vec![id(3)] };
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
