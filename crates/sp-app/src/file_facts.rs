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
use std::time::{Duration, Instant};

use crate::i18n::{quoted, tf};
use crate::media::{Unavailable, is_video};
use crate::media_check::{Cant, Marks};

/// How long a video found damaged while it was new may still turn out to be one whose copying stood
/// still: its check looks at it again 10, 30 and 70 s after it said so (`media_check`), and one that goes
/// on being copied by then counts as unchecked again.
const MAY_COME_WHOLE: Duration = Duration::from_secs(80);

#[derive(Default)]
struct Facts {
    /// Its picture couldn't be had: the file is missing, or can't be read.
    picture: Option<Unavailable>,
    /// What its check found, once it has answered: no marks for a good one.
    check: Option<Marks>,
    /// Since when its check says that it can't be played, of a file changed just before that.
    not_whole_since: Option<Instant>,
    /// Its check had a picture of the video: it plays here, whether or not its tile has a still.
    plays: bool,
    /// Why playing it on the screens failed.
    play: Option<String>,
}

#[derive(Default)]
pub struct FileFacts {
    of: HashMap<PathBuf, Facts>,
    changes: u64,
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

    /// Its picture couldn't be had. True when that is new.
    pub fn no_picture(&mut self, path: &Path, why: Unavailable) -> bool {
        self.put(path, |facts| &mut facts.picture, Some(why))
    }

    /// Its picture was read, or it is no longer the bin's. True when it had been in the way.
    pub fn has_picture(&mut self, path: &Path) -> bool {
        self.of.contains_key(path) && self.put(path, |facts| &mut facts.picture, None)
    }

    /// What its check answered. A video in which it found nothing that keeps it from being played can be
    /// shown, though no still of it could be read.
    pub fn checked(&mut self, path: &Path, marks: Marks) {
        let since = self.of.get(path).and_then(|facts| facts.not_whole_since).unwrap_or_else(Instant::now);
        self.put(path, |facts| &mut facts.not_whole_since, marks.not_whole.then_some(since));
        self.put(path, |facts| &mut facts.plays, marks.cant.is_none());
        self.put(path, |facts| &mut facts.check, Some(marks));
    }

    /// It is being written again since its check answered: that no longer counts.
    pub fn check_anew(&mut self, path: &Path) {
        self.put(path, |facts| &mut facts.not_whole_since, None);
        self.put(path, |facts| &mut facts.plays, false);
        self.put(path, |facts| &mut facts.check, None);
    }

    /// Until when a video that can't be played may yet turn out not to have been copied whole.
    pub fn may_come_whole_until(&self, path: &Path) -> Option<Instant> {
        let facts = self.of.get(path)?;
        let since = facts.not_whole_since.filter(|_| facts.picture == Some(Unavailable::Unreadable))?;
        Some(since + MAY_COME_WHOLE)
    }

    /// Its check is over, and couldn't say whether it plays here.
    pub fn check_gave_up(&mut self, path: &Path) {
        self.put(path, |facts| &mut facts.not_whole_since, None);
        self.put(path, |facts| &mut facts.plays, false);
        self.put(path, |facts| &mut facts.check, Some(Marks::default()));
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

    /// Whether the file is missing or can't be read, for its tile and for what passes it over. A video
    /// that plays is neither, though no still of it could be read.
    pub fn unavailable(&self, path: &Path) -> Option<Unavailable> {
        let facts = self.of.get(path)?;
        facts.picture.filter(|why| *why == Unavailable::Missing || !(facts.plays && is_video(path)))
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

    /// Whether this is a video whose picture couldn't be read, and whose check hasn't said yet what is
    /// the matter with it, if anything.
    pub fn unchecked(&self, path: &Path) -> bool {
        is_video(path)
            && self
                .of
                .get(path)
                .is_some_and(|facts| facts.picture == Some(Unavailable::Unreadable) && facts.check.is_none())
    }

    /// Whether asking for it is to have it looked at again: it is there and is refused. It may have been
    /// saved again under its name, be whole by now, or be one the app may open now. (A missing one is
    /// looked for every few seconds anyway.)
    pub fn to_look_at(&self, path: &Path) -> bool {
        self.unavailable(path) == Some(Unavailable::Unreadable) || self.failed_to_play(path)
    }

    /// What to say beside a file's name in a list: the word for what its check found, or else why
    /// playing it failed (those words without the name they may start with).
    pub fn wrong_with(&self, path: &Path, name: &str) -> Option<String> {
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
            Some(Unavailable::Unreadable) if self.unchecked(path) => Some(tf(
                "notices.video.checking",
                "{name} is still being checked, so it can't be shown yet.",
                &[("name", &quoted(name))],
            )),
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
    }

    #[test]
    fn a_video_found_damaged_while_new_may_yet_come_whole_for_a_while() {
        let mut facts = FileFacts::default();
        let video = Path::new("/a.mp4");
        let damaged = |not_whole| Marks { cant: Some(Cant::Unreadable), not_whole, ..Marks::default() };
        // Its check may answer before its still has been tried.
        facts.checked(video, damaged(true));
        assert_eq!(facts.may_come_whole_until(video), None);
        facts.no_picture(video, Unavailable::Unreadable);
        let until = facts.may_come_whole_until(video).expect("an end");
        assert!(until > Instant::now());
        facts.checked(video, damaged(true));
        assert_eq!(facts.may_come_whole_until(video), Some(until), "the end stays where it was");
        facts.check_anew(video);
        assert!(facts.unchecked(video) && facts.may_come_whole_until(video).is_none(), "it is being copied on");
        facts.checked(video, damaged(false));
        assert_eq!(facts.may_come_whole_until(video), None, "damaged for long");
        facts.checked(video, damaged(true));
        facts.checked(video, Marks::default());
        assert_eq!(facts.may_come_whole_until(video), None, "it plays");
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
