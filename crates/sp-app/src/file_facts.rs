//! What stands in the way of showing a file of the media bin on this computer: one record for each
//! file, by its path (the bin never holds a file twice). Whoever finds something out writes it here;
//! [`crate::home::HomeState::media_refusal`] is the one place that says it, and nothing else keeps a
//! copy.
//!
//! A path isn't the file: another may come under the same name. The record is found anew when:
//! - the bin reads the file again (at the start, a followed folder's file that changed, one back on
//!   its drive, Locate…): its picture, and its check with it. The check knows a file by its size and
//!   time of change (`media_check`), so another file is looked at and the same one isn't;
//! - someone asks for a refused file ([`FileFacts::to_look_at`]), which looks at it again whatever
//!   was wrong with it: that needs no restart.
//!
//! That playing it failed holds only while the file is on the screens.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::media::{Unavailable, is_video};
use crate::media_check::{Cant, Marks, Stamp};

#[derive(Default)]
struct Facts {
    /// Its picture couldn't be had: the file is missing, or can't be read.
    picture: Option<Unavailable>,
    /// What its check found, once it has answered: no marks for a good one.
    check: Option<Marks>,
    /// The file as it was when that was found.
    looked: Option<Stamp>,
    /// Its check had a picture of the video: it plays here, whether or not its tile has a still.
    plays: bool,
    /// It is still being copied, as its check says.
    copying: bool,
    /// Why playing it on the screens failed.
    play: Option<String>,
}

#[derive(Default)]
pub struct FileFacts {
    of: HashMap<PathBuf, Facts>,
    changes: u64,
    /// How many files are known to be missing.
    missing: usize,
}

impl FileFacts {
    /// Goes up with each change: tells whoever worked something out from the facts, or waits for one
    /// of them, to look again.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    fn put<T: PartialEq>(&mut self, path: &Path, part: impl Fn(&mut Facts) -> &mut T, now: T) -> bool {
        let old = part(self.of.entry(path.to_owned()).or_default());
        let changed = *old != now;
        *old = now;
        self.changes += u64::from(changed);
        changed
    }

    /// Whether any file is known to be missing, and so is to be looked for: asked at every pass of the
    /// window's loop, however many files there are.
    pub fn any_missing(&self) -> bool {
        self.missing > 0
    }

    fn put_picture(&mut self, path: &Path, now: Option<Unavailable>) -> bool {
        let gone = |picture: Option<Unavailable>| usize::from(picture == Some(Unavailable::Missing));
        self.missing -= gone(self.of.get(path).and_then(|facts| facts.picture));
        self.missing += gone(now);
        self.put(path, |facts| &mut facts.picture, now)
    }

    /// Its picture couldn't be had. True when that is new. (One whose file has gone isn't being copied.)
    pub fn no_picture(&mut self, path: &Path, why: Unavailable) -> bool {
        if why == Unavailable::Missing {
            self.put(path, |facts| &mut facts.copying, false);
        }
        self.put_picture(path, Some(why))
    }

    /// Its picture was read, or it is no longer the bin's. True when it had been in the way.
    pub fn has_picture(&mut self, path: &Path) -> bool {
        self.of.contains_key(path) && self.put_picture(path, None)
    }

    /// What its check answered. A video in which it found nothing that keeps it from being played can be
    /// shown, though no still of it could be read. True when it was there and refused until now: the still
    /// of one that plays is read again then, and only once, as a second refusal doesn't stand in the way.
    pub fn checked(&mut self, path: &Path, marks: Marks) -> bool {
        let refused = self.unavailable(path).is_some_and(|why| why != Unavailable::Missing);
        self.put(path, |facts| &mut facts.plays, marks.cant.is_none());
        self.put(path, |facts| &mut facts.check, Some(marks));
        self.put(path, |facts| &mut facts.copying, false);
        refused
    }

    /// Which file its check looked at: another may be saved under its name since.
    pub fn looked_at(&mut self, path: &Path, stamp: Stamp) {
        self.of.entry(path.to_owned()).or_default().looked = Some(stamp);
    }

    /// The file as it was when its check answered.
    pub fn looked(&self, path: &Path) -> Option<Stamp> {
        self.of.get(path)?.looked
    }

    /// A video's file is still being copied, as its check says: what was said of the file as it was is over.
    /// It is over with whatever is found of the video next, and what waits for its check waits until then,
    /// also past a look that came to nothing. (Its tile says so only while it has no picture.)
    pub fn being_copied(&mut self, path: &Path) {
        self.put(path, |facts| &mut facts.plays, false);
        self.put(path, |facts| &mut facts.check, None);
        self.put(path, |facts| &mut facts.copying, true);
    }

    /// Its check has ended the copying of a video, with nothing found of it yet: its tile is one whose picture
    /// couldn't be read, and that is still being checked. False when it wasn't said to be copied.
    pub fn copying_is_over(&mut self, path: &Path) -> bool {
        let said = self.copying(path);
        if self.of.contains_key(path) {
            self.put(path, |facts| &mut facts.copying, false);
        }
        said
    }

    /// Whether this video can't be shown because its file is still being copied.
    pub fn copying(&self, path: &Path) -> bool {
        self.unavailable(path) == Some(Unavailable::Copying)
    }

    /// Whether a video that can't be played may yet turn out not to have been copied whole: its check
    /// goes on looking, and says when it no longer thinks so.
    pub fn may_come_whole(&self, path: &Path) -> bool {
        self.picture_refused(path)
            && self.of.get(path).and_then(|facts| facts.check.as_ref()).is_some_and(|marks| marks.not_whole)
    }

    /// Its check is over, and couldn't say whether it plays here.
    pub fn check_gave_up(&mut self, path: &Path) {
        self.put(path, |facts| &mut facts.plays, false);
        self.put(path, |facts| &mut facts.check, Some(Marks::default()));
        self.put(path, |facts| &mut facts.copying, false);
    }

    /// Whether its check has answered, for the file as it was then.
    pub fn checked_before(&self, path: &Path) -> bool {
        self.of.get(path).is_some_and(|facts| facts.check.is_some())
    }

    /// Whether its check found that this video plays here.
    pub fn plays(&self, path: &Path) -> bool {
        is_video(path) && self.of.get(path).is_some_and(|facts| facts.plays)
    }

    /// Playing it on the screens failed.
    pub fn play_failed(&mut self, path: &Path, why: String) {
        self.put(path, |facts| &mut facts.play, Some(why));
    }

    /// Lets go of the failures to play of the files that aren't among `up`, so they are tried again
    /// when they are next shown. True when there were any.
    pub fn forget_failures_but(&mut self, up: &[PathBuf]) -> bool {
        let mut any = false;
        for (path, facts) in &mut self.of {
            any |= !up.contains(path) && facts.play.take().is_some();
        }
        self.changes += u64::from(any);
        any
    }

    /// Lets go of the failure to play one file. True when there was one.
    pub fn forget_failure(&mut self, path: &Path) -> bool {
        self.of.contains_key(path) && self.put(path, |facts| &mut facts.play, None)
    }

    pub fn any_failure(&self) -> bool {
        self.of.values().any(|facts| facts.play.is_some())
    }

    pub fn failed_to_play(&self, path: &Path) -> bool {
        self.of.get(path).is_some_and(|facts| facts.play.is_some())
    }

    /// Whether the file is missing, still being copied or can't be read, for its tile and for what passes
    /// it over. A video that plays is none of them, though no still of it could be read.
    pub fn unavailable(&self, path: &Path) -> Option<Unavailable> {
        let facts = self.of.get(path)?;
        match facts.picture? {
            Unavailable::Missing => Some(Unavailable::Missing),
            _ if facts.plays && is_video(path) => None,
            _ if facts.copying => Some(Unavailable::Copying),
            why => Some(why),
        }
    }

    /// Whether the file is there and no picture of it could be read, for reading it again: a video may
    /// play all the same.
    pub fn picture_refused(&self, path: &Path) -> bool {
        self.of.get(path).is_some_and(|facts| facts.picture == Some(Unavailable::Unreadable))
    }

    /// What its check found wrong with it, if anything.
    pub fn marks(&self, path: &Path) -> Option<&Marks> {
        self.of.get(path)?.check.as_ref().filter(|marks| **marks != Marks::default())
    }

    /// Why its check says it can't be played here.
    pub fn cant(&self, path: &Path) -> Option<&Cant> {
        self.marks(path)?.cant.as_ref()
    }

    /// Whether its check had a picture of the video, so that it plays here.
    pub fn known_to_play(&self, path: &Path) -> bool {
        self.of.get(path).is_some_and(|facts| facts.plays)
    }

    /// Why playing it on the screens failed, in words that name it.
    pub fn failure(&self, path: &Path) -> Option<&str> {
        self.of.get(path)?.play.as_deref()
    }

    /// Whether this is a video whose picture couldn't be read, and whose check hasn't said yet what is
    /// the matter with it, if anything.
    pub fn unchecked(&self, path: &Path) -> bool {
        is_video(path)
            && self.unavailable(path) == Some(Unavailable::Unreadable)
            && self.of.get(path).is_some_and(|facts| facts.check.is_none())
    }

    /// Whether asking for it is to have it looked at again: it is there and is refused. It may have been
    /// saved again under its name, be whole by now, or be one the app may open now. (A missing one is
    /// looked for every few seconds anyway.)
    pub fn to_look_at(&self, path: &Path) -> bool {
        self.unavailable(path).is_some_and(|why| why != Unavailable::Missing) || self.failed_to_play(path)
    }

    /// What to say beside a file's name in a list: the word for what its check found, or else why
    /// playing it failed (those words without the name they may start with).
    pub fn wrong_with(&self, path: &Path, name: &str) -> Option<String> {
        if self.copying(path) {
            return Some(Unavailable::Copying.word().to_owned());
        }
        if let Some(marks) = self.marks(path) {
            return Some(marks.word().to_owned());
        }
        let why = self.of.get(path)?.play.as_deref()?;
        let file = path.file_name().map(|file| file.to_string_lossy()).unwrap_or_default();
        let named = [name, &file].into_iter().find_map(|name| why.strip_prefix(name)?.strip_prefix(": "));
        Some(named.unwrap_or(why).trim_end_matches('.').to_owned())
    }

    /// Why a file can't be shown now, in words, for the item called `name`; `None` when it can.
    pub fn refusal(&self, path: &Path, name: &str) -> Option<String> {
        let facts = self.of.get(path)?;
        match self.unavailable(path) {
            Some(Unavailable::Unreadable) if self.unchecked(path) => Some(crate::media_check::still_checked(name)),
            Some(Unavailable::Unreadable) => {
                Some(self.cant(path).map_or_else(|| Unavailable::Unreadable.refusal(name), |cant| cant.said(name)))
            }
            Some(why) => Some(why.refusal(name)),
            None => facts.play.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(facts: &FileFacts, path: &Path) -> Option<String> {
        crate::i18n::with_language(crate::i18n::Language::English, || facts.refusal(path, "Clip"))
    }

    #[test]
    fn a_refusal_says_the_first_thing_in_the_way() {
        let mut facts = FileFacts::default();
        let video = Path::new("/a.mp4");
        assert_eq!(said(&facts, video), None);
        facts.play_failed(video, "It failed.".to_owned());
        assert_eq!(said(&facts, video).as_deref(), Some("It failed."));
        facts.no_picture(video, Unavailable::Unreadable);
        assert!(said(&facts, video).expect("refused").contains("still being checked"));
        facts.checked(video, Marks { cant: Some(Cant::OnlySound), ..Marks::default() });
        assert!(said(&facts, video).expect("refused").contains("no picture"));
        facts.no_picture(video, Unavailable::Missing);
        assert!(said(&facts, video).expect("refused").contains("isn't on this computer"));
        assert!(facts.has_picture(video) && facts.forget_failure(video));
        assert_eq!(said(&facts, video), None, "a file whose picture was read can be shown, whatever its check says");
    }

    #[test]
    fn a_video_that_plays_can_be_shown_though_no_still_of_it_can_be_read() {
        let mut facts = FileFacts::default();
        let video = Path::new("/a.mp4");
        facts.no_picture(video, Unavailable::Unreadable);
        assert_eq!(facts.unavailable(video), Some(Unavailable::Unreadable), "not known yet");
        facts.checked(video, Marks { slow: true, ..Marks::default() });
        assert_eq!((facts.unavailable(video), said(&facts, video)), (None, None));
        assert!(facts.picture_refused(video), "its still can be read again");
        facts.play_failed(video, "It failed.".to_owned());
        assert_eq!(said(&facts, video).as_deref(), Some("It failed."));
        facts.forget_failure(video);
        facts.no_picture(video, Unavailable::Missing);
        assert_eq!(facts.unavailable(video), Some(Unavailable::Missing), "whatever its check said before");
        facts.no_picture(video, Unavailable::Unreadable);
        facts.check_gave_up(video);
        assert_eq!(facts.unavailable(video), Some(Unavailable::Unreadable), "nothing is known of it");
        assert!(!facts.unchecked(video), "and it isn't waited for");
        // A picture is its file: there is nothing else of it to show.
        let picture = Path::new("/a.png");
        facts.no_picture(picture, Unavailable::Unreadable);
        facts.checked(picture, Marks::default());
        assert_eq!(facts.unavailable(picture), Some(Unavailable::Unreadable));
        assert!(!facts.plays(picture));
    }

    /// The still of one that plays is read again when that is found out, and not over and over.
    #[test]
    fn the_still_of_a_video_found_to_play_is_read_again_once() {
        let mut facts = FileFacts::default();
        let video = Path::new("/a.mp4");
        facts.no_picture(video, Unavailable::Unreadable);
        assert!(facts.checked(video, Marks::default()), "its still is read again");
        assert!(facts.plays(video));
        assert!(!facts.no_picture(video, Unavailable::Unreadable), "refused again");
        assert_eq!(facts.unavailable(video), None, "it isn't in the way");
        assert!(!facts.checked(video, Marks::default()), "nor read over and over");
        // Its file goes, and is back.
        facts.no_picture(video, Unavailable::Missing);
        assert!(!facts.checked(video, Marks::default()), "one that is away is looked for by itself");
        facts.no_picture(video, Unavailable::Unreadable);
        assert_eq!(facts.unavailable(video), None);
        // Another file is being copied over it, and is then found damaged.
        facts.being_copied(video);
        assert_eq!(facts.unavailable(video), Some(Unavailable::Copying));
        facts.checked(video, Marks { cant: Some(Cant::Unreadable), ..Marks::default() });
        assert_eq!(facts.unavailable(video), Some(Unavailable::Unreadable));
        // One whose tile has a picture isn't marked for what its check says.
        facts.has_picture(video);
        facts.checked(video, Marks::default());
        facts.being_copied(video);
        assert_eq!((facts.unavailable(video), facts.copying(video)), (None, false));
    }

    #[test]
    fn a_video_being_copied_says_so_until_something_is_found_of_it() {
        let mut facts = FileFacts::default();
        let video = Path::new("/a.mp4");
        facts.no_picture(video, Unavailable::Unreadable);
        facts.checked(video, Marks { cant: Some(Cant::Unreadable), ..Marks::default() });
        facts.being_copied(video);
        assert!(facts.copying(video) && facts.cant(video).is_none() && !facts.unchecked(video));
        assert!(facts.to_look_at(video));
        crate::i18n::with_language(crate::i18n::Language::English, || {
            assert!(facts.refusal(video, "Clip").expect("refused").contains("still being copied"));
            assert_eq!(facts.wrong_with(video, "Clip").as_deref(), Some(Unavailable::Copying.word()));
        });
        // Its picture is asked for again, and refused: it is being copied all the same.
        facts.no_picture(video, Unavailable::Unreadable);
        assert!(facts.copying(video));
        for ends in [
            |facts: &mut FileFacts, video: &Path| facts.check_gave_up(video),
            |facts: &mut FileFacts, video: &Path| assert!(facts.checked(video, Marks::default())),
        ] {
            facts.being_copied(video);
            ends(&mut facts, video);
            assert!(!facts.copying(video));
        }
    }

    /// When nothing can be said of a video in the end, its tile doesn't go on saying that it is being copied:
    /// it is one that can't be read, and is looked at again when someone tries to show it.
    #[test]
    fn a_video_nothing_can_be_said_of_isnt_being_copied_any_more() {
        let mut facts = FileFacts::default();
        let video = Path::new("/a.mp4");
        assert!(!facts.copying_is_over(video), "it has its picture");
        assert_eq!(facts.unavailable(video), None);
        facts.being_copied(video);
        facts.no_picture(video, Unavailable::Missing);
        assert!(!facts.copying_is_over(video));
        assert_eq!(facts.unavailable(video), Some(Unavailable::Missing), "one that is away stays so");
        facts.no_picture(video, Unavailable::Unreadable);
        facts.being_copied(video);
        assert!(facts.copying_is_over(video));
        facts.check_gave_up(video);
        assert!(!facts.copying(video) && !facts.unchecked(video) && facts.to_look_at(video));
        assert!(said(&facts, video).expect("refused").contains("can't be read"));
    }

    /// A file that was checked, good or damaged, is copied over. The look after that comes to nothing (the
    /// file can't be opened for a moment): what waits for the video goes on waiting for its check.
    #[test]
    fn a_checked_video_copied_over_is_waited_for_until_its_check_ends() {
        for cant in [None, Some(Cant::Unreadable)] {
            let mut facts = FileFacts::default();
            let video = Path::new("/a.mp4");
            facts.no_picture(video, Unavailable::Unreadable);
            facts.checked(video, Marks { cant, not_whole: true, ..Marks::default() });
            assert!(facts.checked_before(video));
            facts.being_copied(video);
            assert!(!facts.checked_before(video), "that was another file");
            assert!(facts.copying_is_over(video));
            assert!(facts.unchecked(video), "its check goes on");
            assert!(said(&facts, video).expect("refused").contains("still being checked"));
            facts.check_gave_up(video);
            assert!(!facts.unchecked(video), "nor without an end");
        }
    }

    #[test]
    fn a_video_found_damaged_while_new_may_yet_come_whole() {
        let mut facts = FileFacts::default();
        let video = Path::new("/a.mp4");
        let damaged = |not_whole| Marks { cant: Some(Cant::Unreadable), not_whole, ..Marks::default() };
        // Its check may answer before its still has been tried.
        facts.checked(video, damaged(true));
        assert!(!facts.may_come_whole(video));
        facts.no_picture(video, Unavailable::Unreadable);
        assert!(facts.may_come_whole(video));
        facts.being_copied(video);
        assert!(facts.copying(video) && !facts.may_come_whole(video), "it is being copied on");
        for over in [damaged(false), Marks::default()] {
            facts.checked(video, damaged(true));
            facts.checked(video, over);
            assert!(!facts.may_come_whole(video), "damaged for long, or it plays");
        }
        facts.checked(video, damaged(true));
        facts.check_gave_up(video);
        assert!(!facts.may_come_whole(video), "nothing can be said of it");
    }

    /// Whatever was wrong with a file that is there, asking for it has it looked at again: it may be
    /// another by now, under the same name.
    #[test]
    fn asking_for_any_refused_file_has_it_looked_at_again() {
        let (video, picture) = (Path::new("/a.mp4"), Path::new("/a.png"));
        let mut facts = FileFacts::default();
        assert!(!facts.to_look_at(video));
        facts.no_picture(picture, Unavailable::Unreadable);
        assert!(facts.to_look_at(picture), "a picture too");
        facts.no_picture(video, Unavailable::Unreadable);
        assert!(facts.to_look_at(video), "not checked yet");
        for cant in [Cant::Unreadable, Cant::OnlySound, Cant::NoDecoder("AV1".to_owned())] {
            facts.checked(video, Marks { cant: Some(cant.clone()), ..Marks::default() });
            assert!(facts.to_look_at(video), "{cant:?}");
        }
        facts.no_picture(video, Unavailable::Missing);
        assert!(!facts.to_look_at(video), "a missing file is looked for by itself");
        facts.has_picture(video);
        facts.play_failed(video, "It failed.".to_owned());
        assert!(facts.to_look_at(video), "one that failed as it played");
    }

    #[test]
    fn a_list_says_beside_the_name_that_playing_a_file_failed() {
        let mut facts = FileFacts::default();
        let video = Path::new("/a.mp4");
        assert_eq!(facts.wrong_with(video, "Clip"), None);
        facts.play_failed(video, "a.mp4: it failed.".to_owned());
        assert_eq!(facts.wrong_with(video, "Clip").as_deref(), Some("it failed"));
        facts.play_failed(video, "It failed.".to_owned());
        assert_eq!(facts.wrong_with(video, "Clip").as_deref(), Some("It failed"));
        let marks = Marks { cant: Some(Cant::OnlySound), ..Marks::default() };
        facts.checked(video, marks.clone());
        assert_eq!(facts.wrong_with(video, "Clip").as_deref(), Some(marks.word()), "what its check found goes first");
    }

    #[test]
    fn a_failure_to_play_holds_while_the_file_is_up() {
        let (one, other) = (PathBuf::from("/one.mp4"), PathBuf::from("/other.mp4"));
        let mut facts = FileFacts::default();
        facts.play_failed(&one, "It failed.".to_owned());
        facts.play_failed(&other, "It failed.".to_owned());
        assert!(facts.forget_failures_but(std::slice::from_ref(&one)));
        assert!(facts.failed_to_play(&one) && !facts.failed_to_play(&other));
        assert!(!facts.forget_failures_but(std::slice::from_ref(&one)), "nothing more to let go of");
        assert!(facts.forget_failures_but(&[]) && !facts.any_failure());
    }

    #[test]
    fn whether_any_file_is_missing_is_known_without_looking_through_them() {
        let (one, other) = (Path::new("/one.png"), Path::new("/other.mp4"));
        let mut facts = FileFacts::default();
        facts.no_picture(one, Unavailable::Unreadable);
        facts.checked(other, Marks::default());
        assert!(!facts.any_missing(), "there, and refused or checked");
        facts.no_picture(one, Unavailable::Missing);
        facts.no_picture(one, Unavailable::Missing);
        facts.no_picture(other, Unavailable::Missing);
        assert!(facts.has_picture(one) && facts.any_missing(), "the other is still missing");
        facts.no_picture(other, Unavailable::Unreadable);
        assert!(!facts.any_missing(), "there again, though it can't be read");
        facts.has_picture(other);
        facts.has_picture(Path::new("/never.png"));
        assert!(!facts.any_missing());
    }

    #[test]
    fn only_a_change_counts_as_one() {
        let mut facts = FileFacts::default();
        let path = Path::new("/a.mp4");
        assert!(!facts.has_picture(path));
        assert!(facts.no_picture(path, Unavailable::Missing));
        let before = facts.changes();
        assert!(!facts.no_picture(path, Unavailable::Missing));
        assert_eq!(facts.changes(), before);
        assert!(facts.no_picture(path, Unavailable::Unreadable));
        assert_ne!(facts.changes(), before);
    }
}
