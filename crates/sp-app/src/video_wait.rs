//! How long the screens keep what they showed for a new video's first picture.
//!
//! A video FFmpeg plays is opened on a thread of its own, and its first picture comes a moment
//! later (`sp_video::Player::ready`). Until then the screens keep what they showed (the picture,
//! or the earlier video still playing), so they go from the one to the other with nothing
//! between. But not for ever: if no picture has come [`LIMIT`] after the video was opened, the
//! screens stop waiting and show what they would without its pictures (its still, if it has one,
//! as for a video that can't play), and the operator is told once. The video isn't let go: if
//! its first picture comes after all, it goes on the screens as it comes, and the notice is taken
//! back. So the limit costs a slow video only its smooth change, never the video itself. The
//! notice goes too as soon as it is no longer true: the layer has gone on to something else.
//!
//! A file lined up to follow the video playing (a followed folder's new file) gets the same
//! limit, with nothing held for it on the screens ([`LinedUp`]).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sp_model::Uuid;

/// How long the screens keep what they showed for a new video's first picture.
///
/// On the Windows PC the first picture of a first video came 0.4 to 0.7 s after it was asked
/// for, and FFmpeg took 2.2 s to open on a copy starved of the processor (another program
/// keeping every core busy, the app at Below Normal priority): ten seconds is four times the
/// slowest that worked, so a video that works never meets it. Past ten seconds the operator has
/// noticed and moved on, and the screens should follow what was chosen rather than keep an
/// earlier video playing. And meeting it costs a slow video only its smooth change: it still
/// goes on screen when its first picture comes (15 s and 26 s opens were seen there).
pub const LIMIT: Duration = Duration::from_secs(10);

/// How often a video whose wait is over and whose first picture still hasn't come is looked at
/// (its pictures go on screen without it; looking only takes back the notice): not fifty times
/// a second for as long as it stays on screen.
pub const LOOK_WHEN_LATE: Duration = Duration::from_millis(250);

/// [`LIMIT`], or the testing aid's.
pub fn limit() -> Duration {
    // Testing aid: SOFTPRESENTER_VIDEO_WAIT=<ms> makes the screens keep what they showed for at
    // most that many milliseconds while a new video's first picture is still to come, instead
    // of LIMIT, so a test sees what happens at the limit without waiting ten seconds.
    crate::testing_aids::var("SOFTPRESENTER_VIDEO_WAIT")
        .and_then(|ms| ms.trim().parse::<u64>().ok())
        .map_or(LIMIT, Duration::from_millis)
}

/// Where the wait for one video's first picture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// No picture yet, and the limit not reached: the screens keep what they showed.
    Waiting,
    /// The first picture came in time (or it is known that none will): the screens have it.
    Came,
    /// The limit passed with no picture: the screens went on without it.
    GaveUp,
    /// The first picture came after the limit (or it became known that none will).
    CameLate,
}

/// What changed when the wait was looked at again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Nothing: still within the limit with no picture, or already settled.
    Nothing,
    /// The first picture came within the limit, or it became known that none will: the screens
    /// go to the video (or to what they show for a video that can't play).
    Came,
    /// The limit passed with no picture: the screens go on without it, and the operator is
    /// told.
    GaveUp,
    /// The first picture came after the limit, or it became known that none will: it goes on
    /// screen as it comes, and the notice is taken back.
    CameLate,
}

/// The wait for one video's first picture, counted from when the video was opened: nothing that
/// happens after (the screens told something new, a slide changed) starts it again.
#[derive(Clone, Debug)]
pub struct FirstPicture {
    asked: Instant,
    limit: Duration,
    state: State,
    /// What the operator was told when the limit passed, to take back if the picture comes.
    pub notice: Option<String>,
}

impl FirstPicture {
    /// A wait for the first picture of a video opened at `asked`, for at most `limit`.
    pub fn new(asked: Instant, limit: Duration) -> FirstPicture {
        FirstPicture { asked, limit, state: State::Waiting, notice: None }
    }

    /// Whether the screens keep what they showed: no picture yet, and the limit not reached
    /// when last looked at ([`FirstPicture::look`]).
    pub fn keeps(&self) -> bool {
        self.state == State::Waiting
    }

    /// Whether the limit passed with no picture, and none has come since.
    pub fn overdue(&self) -> bool {
        self.state == State::GaveUp
    }

    /// How long since the video was asked for.
    pub fn waited(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.asked)
    }

    /// The limit it waits for.
    pub fn limit(&self) -> Duration {
        self.limit
    }

    /// Looks again: whether the video is `ready` (its first picture has come, or it is known
    /// that none will) at `now`, and what that changes.
    pub fn look(&mut self, ready: bool, now: Instant) -> Change {
        let (state, change) = match self.state {
            State::Waiting if ready => (State::Came, Change::Came),
            State::Waiting if self.waited(now) >= self.limit => (State::GaveUp, Change::GaveUp),
            State::GaveUp if ready => (State::CameLate, Change::CameLate),
            state => (state, Change::Nothing),
        };
        self.state = state;
        change
    }

    /// When to look again at the latest: at the limit while waiting, a while later once it
    /// has passed; `None` once settled.
    pub fn due(&self, now: Instant) -> Option<Instant> {
        match self.state {
            State::Waiting => Some(self.asked + self.limit),
            State::GaveUp => Some(now + LOOK_WHEN_LATE),
            State::Came | State::CameLate => None,
        }
    }
}

/// Whether the screens are told at once what a look at the video playing changed: its scaling was chosen
/// by its shape (`fitted`), or their wait for its first picture is over (`settled`). Not when its media
/// playlist `goes_on` from it, never having started: they go to the next item, not to its still first.
pub fn tells_screens(fitted: bool, settled: bool, goes_on: bool) -> bool {
    !goes_on && (fitted || settled)
}

/// A picture asked for on the Media layer that is still being read (or that this computer hadn't the
/// memory for just then, and tries again). What is live there stays live, and in the operator's hands,
/// until it is there: it goes up then, however late, unless something else was asked for or the layer
/// was cleared meanwhile. The limit costs it only its silence: the operator is told once, a media
/// playlist with others goes on to its next, and an ended video is taken off.
///
/// The one record of it (`HomeState::asked_picture`): there is one as long as the picture is to go up.
/// Videos (live at once, held by `App::video_wait`), NDI sources (`App::ndi_show_kept`), the
/// Announcements layer's pictures and the slides' own have waits of their own.
#[derive(Clone, Debug)]
pub struct AskedPicture {
    /// The media bin's item.
    pub id: Uuid,
    pub wait: FirstPicture,
    /// The video on the screens has come to its end since, and was to be taken off then: it is, if
    /// this picture can't be read or is late.
    pub clear_after: bool,
    /// The media playlist that asked for it, as its next.
    pub playlist: Option<Uuid>,
}

impl AskedPicture {
    pub fn new(id: Uuid, clear_after: bool, playlist: Option<Uuid>) -> AskedPicture {
        AskedPicture { id, wait: FirstPicture::new(Instant::now(), limit()), clear_after, playlist }
    }

    /// Whether it is waited for past the limit: the operator has been told.
    pub fn late(&self) -> bool {
        self.wait.overdue()
    }

    /// When the limit is up; none once it is (a reader says when the picture is there).
    pub fn due(&self) -> Option<Instant> {
        self.wait.due(Instant::now()).filter(|_| self.wait.keeps())
    }
}

/// What the operator is told, naming the picture (or the `video` just added, whose tile has none yet),
/// when it is still being read after `limit`.
pub fn not_read(name: &str, limit: Duration, video: bool) -> String {
    use crate::i18n::tn;
    let seconds = limit.as_secs_f64().round().max(1.0) as u64;
    let why = match video {
        true => tn(
            "notices.media.video_not_read",
            seconds,
            "this video is still being read after {n} second. It will show as soon as it has been read.",
            "this video is still being read after {n} seconds. It will show as soon as it has been read.",
            &[],
        ),
        false => tn(
            "notices.media.picture_not_read",
            seconds,
            "this picture is still being read after {n} second. It will show as soon as it has been read.",
            "this picture is still being read after {n} seconds. It will show as soon as it has been read.",
            &[],
        ),
    };
    format!("{name}: {why}")
}

/// The same when the media playlist that asked for it goes on without it.
pub fn not_read_skipped(name: &str, limit: Duration, video: bool, playlist: &str) -> String {
    use crate::i18n::tn;
    let seconds = limit.as_secs_f64().round().max(1.0) as u64;
    let list = &[("playlist", playlist)];
    let why = match video {
        true => tn(
            "notices.media.video_not_read_skipped",
            seconds,
            "this video is still being read after {n} second, so the media playlist \u{201c}{playlist}\u{201d} \
             goes on to its next item.",
            "this video is still being read after {n} seconds, so the media playlist \u{201c}{playlist}\u{201d} \
             goes on to its next item.",
            list,
        ),
        false => tn(
            "notices.media.picture_not_read_skipped",
            seconds,
            "this picture is still being read after {n} second, so the media playlist \u{201c}{playlist}\u{201d} \
             goes on to its next item.",
            "this picture is still being read after {n} seconds, so the media playlist \u{201c}{playlist}\u{201d} \
             goes on to its next item.",
            list,
        ),
    };
    format!("{name}: {why}")
}

/// The wait for a web page box's first picture as it goes on the screens: VoxLive's captions,
/// whose live page (it can start a paid translation) is opened anew each time they go on (it is
/// closed as they leave every screen). Until the page has drawn, the screens keep what they
/// showed, so the transition goes from it to the captions themselves, rather than to an empty
/// slide the captions then jump into; for at most the same limit as a video's first picture.
/// `None`, no wait, for a page that has drawn already.
pub fn web_page_going_on(has_picture: bool, now: Instant, limit: Duration) -> Option<FirstPicture> {
    (!has_picture).then(|| FirstPicture::new(now, limit))
}

/// What the operator is told of a video the screens steadily fall behind on, and the copy of it
/// that would play.
pub fn behind(name: &str, easier: sp_video::Easier) -> String {
    use crate::i18n::tf;
    let name = &[("name", name)];
    match easier {
        sp_video::Easier::At1080p => tf(
            "notices.media.video_behind_large",
            "{name}: this computer can\u{2019}t keep up with this video, so it stutters or runs late on the \
             screens. Save it at 1080p and add it again.",
            name,
        ),
        sp_video::Easier::AsH264 => tf(
            "notices.media.video_behind_format",
            "{name}: this computer can\u{2019}t keep up with this video, so it stutters or runs late on the \
             screens. Save it as H.264 (.mp4) and add it again.",
            name,
        ),
        sp_video::Easier::Smaller => tf(
            "notices.media.video_behind_smaller",
            "{name}: this computer can\u{2019}t keep up with this video, so it stutters or runs late on the \
             screens. Close other programs, or use a smaller video.",
            name,
        ),
    }
}

/// What the operator is told, naming the video, when its first picture hasn't come within
/// `limit`: the screens went on without it. On a Mac it says too that macOS may be asking
/// whether the app can open its folder: a file in a folder SoftPresenter hasn't been allowed
/// into yet waits until that question is answered, and nothing else says why. The same words
/// each time, so the notice can be taken back by them.
pub fn not_started(name: &str, limit: Duration) -> String {
    let seconds = limit.as_secs_f64().round().max(1.0) as u64;
    let mut text = format!(
        "{name}: {}",
        crate::i18n::tn(
            "notices.media.video_not_started",
            seconds,
            "this video hasn\u{2019}t started after {n} second, so the screens went on without it. It will \
             show as soon as it starts.",
            "this video hasn\u{2019}t started after {n} seconds, so the screens went on without it. It will \
             show as soon as it starts.",
            &[],
        )
    );
    if cfg!(target_os = "macos") {
        text.push(' ');
        text.push_str(crate::i18n::t(
            "notices.media.video_not_started_mac",
            "If macOS is asking whether SoftPresenter can open this video\u{2019}s folder, choose OK.",
        ));
    }
    text
}

/// What the operator is told, naming the video, when a media playlist goes on from it as its first
/// picture hasn't come within `limit`.
pub fn skipped(name: &str, playlist: &str, limit: Duration) -> String {
    let seconds = limit.as_secs_f64().round().max(1.0) as u64;
    let said = crate::i18n::tn(
        "notices.media.video_not_started_skipped",
        seconds,
        "this video hasn\u{2019}t started after {n} second, so the media playlist \u{201c}{playlist}\u{201d} \
         goes on to its next item.",
        "this video hasn\u{2019}t started after {n} seconds, so the media playlist \u{201c}{playlist}\u{201d} \
         goes on to its next item.",
        &[("playlist", playlist)],
    );
    format!("{name}: {said}")
}

/// Whether a web page box's wait is over before the limit: it has drawn, or it couldn't be
/// loaded (no network, a refused address), so it never will.
pub fn web_page_ready(has_picture: bool, failed: bool) -> bool {
    has_picture || failed
}

/// The wait for a file lined up to follow the video on a layer (a followed folder's new file,
/// or a file written over in it) to give its first picture. Nothing is held for it on the
/// screens: the video playing goes on, and the file takes over at the end of a pass once its
/// first picture has come. But after the same [`LIMIT`] the operator is told, once, naming it,
/// and the video playing goes round again meanwhile (from its start, if it doesn't loop: as the
/// followed folder's rules have it go round when the file lined up leaves the folder), so the
/// screens never stay on its last picture. The notice is taken back as soon as it is no longer
/// true: the file has given its picture, another has been lined up in its place, or the layer
/// has gone on to something else.
#[derive(Debug, Default)]
pub struct LinedUp {
    /// The file the operator was told about, and what they were told.
    told: Option<(PathBuf, String)>,
}

/// What looking again at a layer's file lined up calls for.
#[derive(Debug, PartialEq, Eq)]
pub enum LinedUpLook {
    /// Nothing; looked at again within this long, if anything is to come.
    Quiet(Option<Duration>),
    /// The wait for it is over: the video playing goes round meanwhile, and the operator is
    /// told ([`LinedUp::told`]).
    Overdue,
    /// What the operator was told is no longer true, and is taken back: the file has given its
    /// first picture (true), or it isn't lined up any more (false).
    TakeBack(String, bool),
}

impl LinedUp {
    /// Looks again: `next` is the file lined up on the layer, if one is, and how long it has
    /// waited for its first picture (`None` once it has given one).
    pub fn look(&mut self, next: Option<(&Path, Option<Duration>)>, limit: Duration) -> LinedUpLook {
        if let Some((file, _)) = &self.told {
            let lined = next.filter(|(next, _)| next == file);
            return match lined {
                Some((_, Some(_))) => LinedUpLook::Quiet(None),
                _ => {
                    let started = lined.is_some();
                    let notice = self.told.take().map(|(_, notice)| notice).unwrap_or_default();
                    LinedUpLook::TakeBack(notice, started)
                }
            };
        }
        match next {
            Some((_, Some(waited))) if waited >= limit => LinedUpLook::Overdue,
            Some((_, Some(waited))) => LinedUpLook::Quiet(Some(limit - waited)),
            _ => LinedUpLook::Quiet(None),
        }
    }

    /// The operator has been told this about the file lined up.
    pub fn told(&mut self, file: PathBuf, notice: String) {
        self.told = Some((file, notice));
    }
}

/// The wait of a media playlist on one layer for the picture it goes on to, while the item before stays
/// up: for at most [`limit`], as its file may never answer (a share that hangs, a cloud file). After it
/// the round goes on with what there is of the picture, and doesn't stand still for it again on its next
/// turns until it has been read.
#[derive(Debug, Default)]
pub struct NextPicture {
    /// The item waited for, since when the item before has been up (another turn is another wait), and
    /// when the wait began.
    waits: Option<(Uuid, Instant, Instant)>,
    late: Vec<Uuid>,
}

/// What a look at that wait says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waited {
    /// It goes on.
    NotYet,
    /// The limit is up, now.
    LongEnough,
    /// It was up on an earlier look or turn, and the picture hasn't been read since.
    Before,
}

impl NextPicture {
    /// Looks at `now` at the wait for this item, not read yet, to follow the one up since `up_since`.
    pub fn look(&mut self, item: Uuid, up_since: Instant, now: Instant, limit: Duration) -> Waited {
        if self.late.contains(&item) {
            return Waited::Before;
        }
        let began = match self.waits {
            Some((waits, up, began)) if (waits, up) == (item, up_since) => began,
            _ => now,
        };
        if now.saturating_duration_since(began) < limit {
            self.waits = Some((item, up_since, began));
            return Waited::NotYet;
        }
        self.waits = None;
        self.late.push(item);
        Waited::LongEnough
    }

    /// The item has been read, or its file has just answered: it is waited for again the next time.
    pub fn read(&mut self, item: Uuid) {
        self.late.retain(|late| *late != item);
    }
}

/// Whether the item a media playlist on the Announcements layer comes to goes up now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    GoesUp,
    /// It is still being read: the one before stays up.
    Coming,
    /// Its file hasn't answered in time and there is nothing to show of it: the one after it.
    PassedOver,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture that never comes is waited for once, for the limit, and no more on later turns until it
    /// has been read; each turn's wait counts from its own start.
    #[test]
    fn the_next_picture_is_waited_for_only_so_long() {
        let mut next = NextPicture::default();
        let (slow, other, up) = (Uuid::new_v4(), Uuid::new_v4(), Instant::now());
        let at = |ms: u64| up + Duration::from_millis(ms);
        assert_eq!(next.look(slow, up, at(8_000), LIMIT), Waited::NotYet);
        assert_eq!(next.look(slow, up, at(17_900), LIMIT), Waited::NotYet);
        assert_eq!(next.look(slow, up, at(18_000), LIMIT), Waited::LongEnough);
        assert_eq!(next.look(slow, up, at(18_250), LIMIT), Waited::Before);
        // The one after it has a wait of its own, and one broken off doesn't count for a later turn.
        assert_eq!(next.look(other, up, at(18_250), LIMIT), Waited::NotYet);
        let later = at(60_000);
        assert_eq!(next.look(other, later, later, LIMIT), Waited::NotYet);
        assert_eq!(next.look(slow, later, later, LIMIT), Waited::Before, "not again on its next turn");
        next.read(slow);
        assert_eq!(next.look(slow, later, later, LIMIT), Waited::NotYet, "it was read meanwhile");
    }

    /// A video that hadn't started said so, and nothing more, while on a Mac its folder was
    /// waiting for an answer macOS was asking for.
    #[test]
    fn a_video_not_started_names_it_and_on_a_mac_says_macos_may_be_asking() {
        let one = not_started("Loop.mp4", Duration::from_millis(800));
        assert!(
            one.starts_with(
                "Loop.mp4: this video hasn\u{2019}t started after 1 second, so the screens went on without it. It \
                 will show as soon as it starts."
            ),
            "{one}"
        );
        let ten = not_started("Loop.mp4", LIMIT);
        assert!(ten.contains("after 10 seconds"), "{ten}");
        assert_eq!(
            ten.contains("If macOS is asking whether SoftPresenter can open"),
            cfg!(target_os = "macos"),
            "{ten}"
        );
        assert_eq!(not_started("Loop.mp4", LIMIT), ten, "the same words each time, to be taken back by");
    }

    const SECOND: Duration = Duration::from_secs(1);

    /// Looks at the wait every 20 ms (as the window's loop does while a video opens) from
    /// `from` to `to` milliseconds after it began, the video `ready` from `came` on; says each
    /// change, and when (in milliseconds).
    fn watch(wait: &mut FirstPicture, began: Instant, (from, to): (u64, u64), came: Option<u64>) -> Vec<(u64, Change)> {
        (from..=to)
            .step_by(20)
            .filter_map(|at| {
                let ready = came.is_some_and(|came| at >= came);
                let change = wait.look(ready, began + Duration::from_millis(at));
                (change != Change::Nothing).then_some((at, change))
            })
            .collect()
    }

    /// A video whose first picture comes within the limit: the screens keep what they showed
    /// at every look until then, and go to the video once it has come; nothing is said.
    #[test]
    fn a_first_picture_in_time_is_waited_for() {
        let began = Instant::now();
        let mut wait = FirstPicture::new(began, LIMIT);
        let before = watch(&mut wait, began, (0, 3980), Some(4000));
        assert!(before.is_empty() && wait.keeps(), "the screens keep what they showed until it comes: {before:?}");
        let after = watch(&mut wait, began, (4000, 30_000), Some(4000));
        assert_eq!(after.len(), 1, "{after:?}");
        assert_eq!(after[0].1, Change::Came);
        assert!(!wait.keeps() && !wait.overdue());
        assert_eq!(wait.due(began + 5 * SECOND), None, "nothing more to look for");
    }

    /// A video whose size comes at the very look that gives up on it is passed over by its media
    /// playlist: the screens aren't told of it, which would show its still for a moment.
    #[test]
    fn a_video_passed_over_as_its_size_comes_is_not_shown_first() {
        for (fitted, settled) in [(true, true), (true, false), (false, true)] {
            assert!(!tells_screens(fitted, settled, true), "{fitted} {settled}: the playlist goes on");
            assert!(tells_screens(fitted, settled, false), "{fitted} {settled}: it stays up");
        }
        assert!(!tells_screens(false, false, false), "nothing changed");
    }

    /// VoxLive's captions put on screen, their live page just opened: the screens keep what they
    /// showed until the page has drawn (then go to it: the fade goes to the captions), for at
    /// most a video's limit; a page that has drawn already isn't waited for, and one that
    /// couldn't be loaded ends the wait at once.
    #[test]
    fn a_web_page_box_going_on_waits_for_its_first_picture() {
        let began = Instant::now();
        let mut wait = web_page_going_on(false, began, LIMIT).expect("a page with no picture is waited for");
        assert!(wait.keeps(), "the screens keep what they showed");
        let at = |ms| began + Duration::from_millis(ms);
        assert_eq!(wait.look(web_page_ready(false, false), at(800)), Change::Nothing);
        assert!(wait.keeps());
        assert_eq!(wait.look(web_page_ready(true, false), at(1200)), Change::Came, "its first picture");
        assert!(!wait.keeps());
        // One kept running, which has drawn: on at once.
        assert!(web_page_going_on(true, began, LIMIT).is_none());
        // One that couldn't be loaded: the screens go on without it at once.
        let mut failed = web_page_going_on(false, began, LIMIT).expect("waited for");
        assert_eq!(failed.look(web_page_ready(false, true), at(300)), Change::Came);
        // One that never draws: the same limit as a video's, then on without it.
        let mut never = web_page_going_on(false, began, limit()).expect("waited for");
        assert_eq!(never.look(false, began + limit()), Change::GaveUp);
        assert!(!never.keeps());
    }

    /// The slow first open seen on the PC (about 15 s) with the limit at ten: the screens keep
    /// what they showed for ten seconds, then go on without it; when its picture comes after
    /// all, it is shown (the wait says so, once), and nothing more changes after.
    #[test]
    fn a_first_picture_after_the_limit_still_goes_on_screen() {
        let began = Instant::now();
        let mut wait = FirstPicture::new(began, LIMIT);
        let changes = watch(&mut wait, began, (0, 60_000), Some(15_500));
        assert_eq!(changes.iter().map(|(_, change)| *change).collect::<Vec<_>>(), [Change::GaveUp, Change::CameLate]);
        let (gave_up, came) = (changes[0].0, changes[1].0);
        assert_eq!(gave_up, 10_000, "the screens stopped waiting at the limit, not at {gave_up} ms");
        assert_eq!(came, 15_500, "it was shown as its picture came, not at {came} ms");
        assert!(!wait.keeps() && !wait.overdue());
    }

    /// A video that never gives a picture (nor fails): the screens keep what they showed until
    /// the limit and not a moment longer, the change is said once however often it is looked
    /// at, and it is looked at a few times a second after, not fifty.
    #[test]
    fn a_first_picture_that_never_comes_strands_nothing() {
        let began = Instant::now();
        let mut wait = FirstPicture::new(began, LIMIT);
        assert_eq!(wait.due(began), Some(began + LIMIT), "it is looked at by the limit at the latest");
        let changes = watch(&mut wait, began, (0, 600_000), None);
        assert_eq!(changes, [(10_000, Change::GaveUp)], "said once, at the limit");
        assert!(!wait.keeps(), "the screens no longer keep what they showed");
        assert!(wait.overdue());
        let now = began + 600 * SECOND;
        assert_eq!(wait.due(now), Some(now + LOOK_WHEN_LATE));
        // Even looked at only once, long after (a window's loop held up), it is over.
        let mut late = FirstPicture::new(began, LIMIT);
        assert_eq!(late.look(false, began + 3600 * SECOND), Change::GaveUp);
    }

    /// While a video opens the screens keep what they showed whatever else happens (each new
    /// slide tells the screens again, and looks at the wait each time): the wait counts from
    /// when the video was opened, so looking at it often, or seldom, never starts it again.
    #[test]
    fn the_old_picture_is_kept_meanwhile_and_looking_never_starts_the_wait_again() {
        let began = Instant::now();
        let mut wait = FirstPicture::new(began, Duration::from_secs(2));
        for at in [0, 0, 500, 500, 1000, 1999] {
            assert_eq!(wait.look(false, began + Duration::from_millis(at)), Change::Nothing);
            assert!(wait.keeps(), "kept at {at} ms");
        }
        assert_eq!(
            wait.look(false, began + 2 * SECOND),
            Change::GaveUp,
            "two seconds from the open, not the last look"
        );
        // A video known at once to be unplayable (FFmpeg said so) settles the wait as a picture
        // does: the screens go on to what they show for it, and nothing is said about the limit.
        let mut refused = FirstPicture::new(began, LIMIT);
        assert_eq!(refused.look(true, began + Duration::from_millis(300)), Change::Came);
        assert_eq!(refused.look(true, began + 20 * SECOND), Change::Nothing);
    }

    /// The testing aid shortens the limit; without it the limit is ten seconds.
    #[test]
    fn the_limit_is_ten_seconds() {
        assert_eq!(LIMIT, Duration::from_secs(10));
        if !crate::testing_aids::set("SOFTPRESENTER_VIDEO_WAIT") {
            assert_eq!(limit(), LIMIT);
        }
    }

    /// A file lined up that gives its first picture within the limit: nothing is said, and the
    /// layer is looked at again by the limit at the latest.
    #[test]
    fn a_file_lined_up_in_time_says_nothing() {
        let (mut lined, file) = (LinedUp::default(), PathBuf::from("New.mp4"));
        assert_eq!(
            lined.look(Some((&file, Some(Duration::from_secs(3)))), LIMIT),
            LinedUpLook::Quiet(Some(7 * SECOND))
        );
        assert_eq!(lined.look(Some((&file, None)), LIMIT), LinedUpLook::Quiet(None), "its picture came");
        assert_eq!(lined.look(None, LIMIT), LinedUpLook::Quiet(None), "it took over");
        assert!(lined.told.is_none());
    }

    /// One that never gives a picture: overdue once at the limit, told once, and nothing more
    /// however long it waits; when its picture comes after all the notice is taken back, as
    /// started.
    #[test]
    fn a_file_lined_up_late_is_told_once_and_taken_back_when_it_starts() {
        let (mut lined, file) = (LinedUp::default(), PathBuf::from("New.mp4"));
        assert_eq!(lined.look(Some((&file, Some(LIMIT))), LIMIT), LinedUpLook::Overdue);
        lined.told(file.clone(), "New.mp4: not yet".to_owned());
        for waited in [11, 60, 600] {
            let look = lined.look(Some((&file, Some(Duration::from_secs(waited)))), LIMIT);
            assert_eq!(look, LinedUpLook::Quiet(None), "said once, at {waited} s");
        }
        assert_eq!(lined.told.as_ref().map(|(_, notice)| notice.as_str()), Some("New.mp4: not yet"));
        assert_eq!(lined.look(Some((&file, None)), LIMIT), LinedUpLook::TakeBack("New.mp4: not yet".to_owned(), true));
        assert_eq!(lined.look(Some((&file, None)), LIMIT), LinedUpLook::Quiet(None), "taken back once");
    }

    /// The notice never outlives what it says: another file lined up in its place, or the layer
    /// gone on to something else (nothing lined up), takes it back, not as started; the file in
    /// its place has a wait of its own.
    #[test]
    fn a_notice_about_a_file_no_longer_lined_up_is_taken_back() {
        let (mut lined, old, new) = (LinedUp::default(), PathBuf::from("Old.mp4"), PathBuf::from("New.mp4"));
        assert_eq!(lined.look(Some((&old, Some(LIMIT))), LIMIT), LinedUpLook::Overdue);
        lined.told(old.clone(), "about Old".to_owned());
        let replaced = lined.look(Some((&new, Some(Duration::ZERO))), LIMIT);
        assert_eq!(replaced, LinedUpLook::TakeBack("about Old".to_owned(), false));
        assert_eq!(lined.look(Some((&new, Some(Duration::ZERO))), LIMIT), LinedUpLook::Quiet(Some(LIMIT)));
        assert_eq!(lined.look(Some((&new, Some(LIMIT))), LIMIT), LinedUpLook::Overdue);
        lined.told(new.clone(), "about New".to_owned());
        assert_eq!(lined.look(None, LIMIT), LinedUpLook::TakeBack("about New".to_owned(), false), "the layer moved on");
    }
}
