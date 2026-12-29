//! What is known of one small picture: whose it is, what it should show, the last one that came, and why
//! the last try didn't come. One place decides from it what may be shown and what is to be drawn, so the
//! preview, the editor and the thumbnails can't each remember a part of it.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use sp_render::PaintError;

/// A picture the graphics didn't finish in time is tried again after this long, then after twice as long
/// each time, up to the most.
pub const AGAIN_FIRST: Duration = Duration::from_millis(250);
pub const AGAIN_MOST: Duration = Duration::from_secs(5);
/// One the renderer failed at, for a reason of its own, is tried again after this long: it may pass.
pub const FAILED_AGAIN: Duration = Duration::from_secs(60);

/// Why the last try didn't come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The graphics had no time for it, which says nothing of the picture.
    NotNow { again: Instant, pause: Duration },
    /// Files it shows are being read: tried again once they have been, or without them then.
    Reading { until: Option<Instant> },
    /// It can't be drawn as it is: never tried again as long as it shows the same, or a while later.
    Cannot { again: Option<Instant> },
}

/// Which try a picture is at, for its place among those that wait: one that failed goes behind those not tried
/// yet, which are soon all tried; not behind those that come again and again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Try {
    First,
    /// There is one already.
    Again,
    Failed,
}

/// What is wanted: whose picture, showing what.
struct Want<Who, Look> {
    who: Who,
    look: Look,
    /// The new one fades in.
    fade: bool,
    /// It has had to wait: what was there was not shown until now if it is another's.
    waited: bool,
    why: Option<Why>,
    /// The files it waits for ([`Why::Reading`]).
    files: HashSet<String>,
}

/// The last picture that came.
struct There<Who, Look, Picture> {
    who: Who,
    look: Look,
    /// It has changed since in a way the look doesn't say (its theme, a file read).
    old: bool,
    /// The files it was drawn without: they are being read.
    without: HashSet<String>,
    picture: Picture,
}

/// What [`Small::came`] says of the picture before.
pub struct Before<Picture> {
    pub picture: Option<Picture>,
    /// It was shown until now, so the new one may fade in over it.
    pub shown: bool,
    /// The new one was to fade in.
    pub fade: bool,
}

/// One small picture. `Who` says whose it is, and another's is never shown; `Look` what it shows, and an
/// older one of the same is shown until the new one is there.
pub struct Small<Who, Look, Picture> {
    want: Option<Want<Who, Look>>,
    there: Option<There<Who, Look, Picture>>,
    /// Somebody looks at it now.
    wanted: bool,
    /// Its look changes by itself many times a second (a live input's): that has nothing tried sooner.
    live: bool,
}

impl<Who: PartialEq + Clone, Look: PartialEq + Clone, Picture> Small<Who, Look, Picture> {
    pub fn new() -> Self {
        Small { want: None, there: None, wanted: false, live: false }
    }

    pub fn live() -> Self {
        Small { live: true, ..Self::new() }
    }

    /// It is wanted, of `who`, showing `look`.
    pub fn want(&mut self, who: Who, look: Look, now: Instant) {
        self.wanted = true;
        match &mut self.want {
            Some(want) if want.who == who => {
                if want.look != look {
                    want.look = look;
                    self.changed(now);
                }
            }
            want => *want = Some(Want { who, look, fade: false, waited: false, why: None, files: HashSet::new() }),
        }
    }

    /// Nobody looks at it now. (What it is of is kept, and what is there.)
    pub fn unwanted(&mut self) {
        self.wanted = false;
    }

    /// The one that comes next fades in.
    pub fn fade(&mut self) {
        if let Some(want) = &mut self.want {
            want.fade = true;
        }
    }

    /// What it shows has changed in a way its look doesn't say.
    pub fn outdated(&mut self, now: Instant) {
        if let Some(there) = &mut self.there {
            there.old = true;
        }
        self.changed(now);
    }

    /// As [`Small::outdated`], but as a clock on it has it do every second: that is no reason to try sooner what
    /// is tried again anyway.
    pub fn ticked(&mut self, now: Instant) {
        if self.tried_again_at().is_none() {
            return self.outdated(now);
        }
        if let Some(there) = &mut self.there {
            there.old = true;
        }
    }

    /// Another look: what couldn't be drawn may be now, and what there was no time for is tried soon.
    fn changed(&mut self, now: Instant) {
        let Some(want) = self.want.as_mut().filter(|_| !self.live) else { return };
        want.files.clear();
        want.why = match want.why {
            Some(Why::NotNow { again, .. }) => {
                Some(Why::NotNow { again: again.min(now + AGAIN_FIRST), pause: AGAIN_FIRST })
            }
            _ => None,
        };
    }

    /// The graphics were set up anew: what couldn't be drawn may be now.
    pub fn tried_anew(&mut self, now: Instant) {
        self.changed(now);
    }

    /// It is not drawn before `files` have been read, or `until` then.
    pub fn reading(&mut self, files: HashSet<String>, until: Option<Instant>) {
        if let Some(want) = &mut self.want {
            (want.files, want.waited, want.why) = (files, true, Some(Why::Reading { until }));
        }
    }

    /// The files it still waits for ([`Small::reading`]), as it is drawn without them after all.
    pub fn waited_for(&self) -> HashSet<String> {
        self.want.as_ref().map(|want| want.files.clone()).unwrap_or_default()
    }

    /// A file has been read: whether the picture there was drawn without it, and so is to be drawn again.
    pub fn file_read(&mut self, file: &str, now: Instant) -> bool {
        if let Some(want) = &mut self.want
            && want.files.remove(file)
            && want.files.is_empty()
        {
            want.why = None;
        }
        let waited = self.there.as_mut().is_some_and(|there| there.without.remove(file));
        if waited {
            self.outdated(now);
        }
        waited
    }

    /// It has to wait for its turn.
    pub fn waits(&mut self) {
        if let Some(want) = &mut self.want {
            want.waited = true;
        }
    }

    /// The picture wanted has come, drawn `without` these files; `old`: it has changed again meanwhile.
    /// Gives back the one before.
    pub fn came(&mut self, picture: Picture, without: HashSet<String>, old: bool) -> Before<Picture> {
        let Some(want) = &mut self.want else {
            return Before { picture: Some(picture), shown: false, fade: false };
        };
        want.why = None;
        want.files.clear();
        let (fade, waited) = (std::mem::take(&mut want.fade), std::mem::take(&mut want.waited));
        let there = There { who: want.who.clone(), look: want.look.clone(), old, without, picture };
        let before = self.there.replace(there);
        let shown = before.as_ref().is_some_and(|before| !waited || before.who == want.who);
        Before { picture: before.map(|before| before.picture), shown, fade }
    }

    /// The picture wanted was tried and didn't come: what is there stays, as whose it is.
    pub fn not_come(&mut self, why: &PaintError, now: Instant) {
        let Some(want) = &mut self.want else { return };
        want.waited = true;
        want.why = Some(match why {
            PaintError::NotNow(_) => {
                let pause = match want.why {
                    Some(Why::NotNow { pause, .. }) => (pause * 2).min(AGAIN_MOST),
                    _ => AGAIN_FIRST,
                };
                Why::NotNow { again: now + pause, pause }
            }
            PaintError::Failed(_) => Why::Cannot { again: Some(now + FAILED_AGAIN) },
            PaintError::TooHeavy => Why::Cannot { again: None },
        });
    }

    pub fn look(&self) -> Option<&Look> {
        self.want.as_ref().map(|want| &want.look)
    }

    pub fn is_wanted(&self) -> bool {
        self.wanted
    }

    /// Whose picture it is.
    pub fn who(&self) -> Option<&Who> {
        self.want.as_ref().map(|want| &want.who)
    }

    pub fn why(&self) -> Option<Why> {
        self.want.as_ref()?.why
    }

    /// Which try it is at.
    pub fn next_try(&self) -> Try {
        match self.why() {
            Some(Why::NotNow { .. } | Why::Cannot { .. }) => Try::Failed,
            _ if self.is_there() => Try::Again,
            _ => Try::First,
        }
    }

    /// The picture to show: the last that came, if it is of who is wanted.
    pub fn show(&self) -> Option<&Picture> {
        let there = self.there.as_ref()?;
        self.want.as_ref().is_some_and(|want| want.who == there.who).then_some(&there.picture)
    }

    /// The picture there is in `look`, if it is and nothing has changed since.
    pub fn there_as<L: ?Sized>(&self, look: &L) -> Option<&Picture>
    where
        Look: PartialEq<L>,
    {
        self.there.as_ref().filter(|there| !there.old && there.look == *look).map(|there| &there.picture)
    }

    pub fn is_there(&self) -> bool {
        self.there.is_some()
    }

    /// Lets go of the picture that is there.
    pub fn take(&mut self) -> Option<Picture> {
        self.there.take().map(|there| there.picture)
    }

    /// The picture there isn't what is wanted.
    fn lacking(&self) -> bool {
        self.wanted && self.is_other_than_wanted()
    }

    fn is_other_than_wanted(&self) -> bool {
        self.want.as_ref().is_some_and(|want| {
            self.there.as_ref().is_none_or(|there| there.old || there.who != want.who || there.look != want.look)
        })
    }

    /// Whether it is still to come: wanted, and not one that can't be drawn.
    pub fn owed(&self) -> bool {
        self.lacking() && !matches!(self.why(), Some(Why::Cannot { .. }))
    }

    /// Whether it is to be drawn now.
    pub fn due(&self, now: Instant) -> bool {
        self.wanted && self.would_be_due(now)
    }

    /// Whether it would be, once somebody wants it as it was last wanted.
    pub fn would_be_due(&self, now: Instant) -> bool {
        self.is_other_than_wanted()
            && match self.why() {
                None => true,
                Some(Why::NotNow { again, .. } | Why::Cannot { again: Some(again) }) => again <= now,
                Some(Why::Reading { until }) => until.is_some_and(|until| until <= now),
                Some(Why::Cannot { again: None }) => false,
            }
    }

    /// When it is tried again, having been tried in vain.
    pub fn tried_again_at(&self) -> Option<Instant> {
        match self.why().filter(|_| self.lacking())? {
            Why::NotNow { again, .. } => Some(again),
            Why::Reading { until } => until,
            Why::Cannot { again } => again,
        }
    }

    /// Whether what is there was drawn without a file that is still being read.
    pub fn lacks_a_file(&self) -> bool {
        self.there.as_ref().is_some_and(|there| !there.without.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "slide A";
    const B: &str = "slide B";

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    fn slow() -> PaintError {
        PaintError::NotNow("too slow".to_owned())
    }

    /// A is shown and B is opened while the graphics are late. B is never seen as A, and going back to A
    /// before B came finds A there; A edited, or a file of it read, is drawn again.
    #[test]
    fn back_to_a_slide_before_the_other_came() {
        let now = Instant::now();
        let mut editor = Small::new();
        editor.want(A, 1, now);
        assert!(editor.due(now) && editor.show().is_none());
        editor.came("A", HashSet::from(["photo.png".to_owned()]), false);
        editor.want(B, 1, now);
        editor.waits();
        assert!(editor.show().is_none(), "never another's");
        editor.want(A, 1, now);
        assert_eq!((editor.show(), editor.due(now)), (Some(&"A"), false), "it is there");
        assert!(!editor.file_read("other.png", now) && editor.file_read("photo.png", now) && editor.due(now));
        editor.want(A, 2, now);
        editor.came("A2", none(), false);
        assert!(!editor.due(now));
        editor.want(A, 1, now);
        assert_eq!((editor.show(), editor.due(now)), (Some(&"A2"), true), "as it was, until the new one is there");
    }

    /// One that wasn't painted leaves what is there under its own name, and is tried again.
    #[test]
    fn a_picture_that_was_refused_is_not_the_one_there() {
        let now = Instant::now();
        let mut editor = Small::new();
        editor.want(A, 1, now);
        editor.came("A", none(), false);
        editor.want(B, 1, now);
        editor.not_come(&slow(), now);
        assert!(editor.show().is_none() && editor.owed() && !editor.due(now));
        assert!(editor.due(now + AGAIN_FIRST));
        editor.want(A, 1, now);
        assert_eq!(editor.show(), Some(&"A"));
    }

    /// "Not now" is tried again, soon and then less often; "too much on it" not until it shows something
    /// else, and a failure of the renderer's own once a minute.
    #[test]
    fn not_now_and_cannot_stay_two_answers() {
        let start = Instant::now();
        let mut now = start;
        let mut tile: Small<(), i32, ()> = Small::new();
        tile.want((), 1, now);
        let mut pauses = Vec::new();
        for _ in 0..7 {
            tile.not_come(&slow(), now);
            let again = tile.tried_again_at().expect("tried again");
            pauses.push((again - now).as_millis());
            assert!(tile.owed() && !tile.due(now) && tile.due(again));
            now = again;
        }
        assert_eq!(pauses, [250, 500, 1000, 2000, 4000, 5000, 5000]);
        tile.not_come(&slow(), now);
        tile.want((), 2, now);
        assert!(tile.due(now + AGAIN_FIRST), "an edit doesn't wait out the long pause");

        tile.not_come(&PaintError::TooHeavy, now);
        let later = now + Duration::from_secs(3600);
        assert!(!tile.owed() && !tile.due(later) && tile.tried_again_at().is_none());
        tile.want((), 3, now);
        assert!(tile.due(now), "words were taken off it");
        tile.not_come(&PaintError::Failed("odd".to_owned()), now);
        assert!(!tile.owed() && !tile.due(now + Duration::from_secs(59)) && tile.due(now + FAILED_AGAIN));
        tile.outdated(now);
        assert!(tile.due(now));
    }

    /// A clock on a picture that isn't there yet has it tried no sooner; what it couldn't be drawn for, it may
    /// be without now.
    #[test]
    fn a_clocks_tick_has_nothing_tried_sooner() {
        let start = Instant::now();
        let mut preview = Small::new();
        preview.want(A, (), start);
        preview.came("1", none(), false);
        preview.outdated(start);
        let (mut now, mut tries) = (start, 0);
        while now < start + Duration::from_secs(60) {
            preview.want(A, (), now);
            preview.ticked(now);
            if preview.due(now) {
                preview.not_come(&slow(), now);
                tries += 1;
            }
            now += Duration::from_millis(100);
        }
        assert_eq!(tries, 16, "at 0, 0.3, 0.8, 1.8, 3.8 and 7.8 seconds, then every five");
        preview.not_come(&PaintError::Failed("odd".to_owned()), now);
        preview.ticked(now);
        assert!(!preview.due(now));
        preview.not_come(&PaintError::TooHeavy, now);
        preview.ticked(now);
        assert!(preview.due(now));
    }

    /// A live input's picture is another many times a second: one that can't be drawn isn't tried at each.
    #[test]
    fn a_live_picture_that_failed_is_not_tried_at_each_new_one() {
        let now = Instant::now();
        let mut tile = Small::live();
        tile.want((), 1, now);
        tile.came("first", none(), false);
        tile.want((), 2, now);
        tile.not_come(&slow(), now);
        tile.not_come(&slow(), now);
        for look in 3..9 {
            tile.want((), look, now);
            tile.outdated(now);
            assert!(!tile.due(now + AGAIN_FIRST), "its pause is as long as it was");
        }
        assert_eq!(tile.show(), Some(&"first"), "it keeps its last");
        assert!(tile.due(now + AGAIN_FIRST * 2));
    }

    /// A fade owed is kept until the picture comes, whatever asks in between, and is then used up.
    #[test]
    fn an_owed_fade_comes_with_the_picture_and_once() {
        let now = Instant::now();
        let mut preview = Small::new();
        preview.want(A, (), now);
        preview.came("1", none(), false);
        // A slide goes on (a fade) while the graphics are late, then a clock ticks (none).
        preview.outdated(now);
        preview.fade();
        preview.waits();
        preview.outdated(now);
        preview.waits();
        let before = preview.came("2", none(), false);
        assert!(before.fade && before.shown && before.picture == Some("1"));
        preview.outdated(now);
        assert!(!preview.came("3", none(), false).fade, "the next tick doesn't fade");
        // To another screen's: over the one before when it was shown until now, over nothing if not.
        preview.want(B, (), now);
        preview.fade();
        assert!(preview.came("4", none(), false).shown);
        preview.want(A, (), now);
        preview.waits();
        let before = preview.came("5", none(), false);
        assert!(!before.shown && before.picture == Some("4"));
    }

    /// Nothing is owed while nobody looks, and it is once somebody does.
    #[test]
    fn nothing_is_owed_that_nobody_looks_at() {
        let now = Instant::now();
        let mut preview = Small::new();
        preview.want(A, (), now);
        preview.came("1", none(), false);
        preview.unwanted();
        preview.outdated(now);
        assert!(!preview.owed() && !preview.due(now));
        preview.want(A, (), now);
        assert!(preview.due(now));
        assert_eq!(preview.take(), Some("1"));
        assert!(preview.due(now) && preview.show().is_none());
    }

    /// One whose files are being read isn't drawn before the last has been, unless it is to be without then.
    #[test]
    fn a_picture_that_waits_for_its_files_is_drawn_once_they_are_there() {
        let (mut picture, now) = (Small::<(), _, &str>::new(), Instant::now());
        picture.want((), A, now);
        let files = || HashSet::from(["photo.png".to_owned(), "clip.mp4".to_owned()]);
        picture.reading(files(), None);
        assert!(picture.owed() && !picture.due(now) && picture.tried_again_at().is_none());
        picture.file_read("photo.png", now);
        assert!(!picture.due(now));
        picture.file_read("clip.mp4", now);
        assert!(picture.due(now));
        picture.reading(files(), Some(now + AGAIN_MOST));
        assert_eq!((picture.due(now), picture.tried_again_at()), (false, Some(now + AGAIN_MOST)));
        assert!(picture.due(now + AGAIN_MOST));
        picture.want((), B, now);
        assert!(picture.due(now), "another look may need no file");
    }
}
