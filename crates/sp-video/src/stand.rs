//! A video whose system player stands still while it should play, and reports no failure: noticed,
//! and said in the log once for each time, with what may tell why. Nothing is done about it.
//!
//! Only the clock says so, the one the screens take the pictures by: any movement of it, however
//! slow or uneven, starts the count again. The lines hold no file's name, so that a problem report,
//! which leaves out every line that could hold one, carries them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// A clock that has run stands still this long: the congregation has looked at one picture for as long.
const STOOD: Duration = Duration::from_secs(4);
/// One that hasn't run yet, or was sent elsewhere and hasn't come there: a loaded computer is late.
const NOT_STARTED: Duration = Duration::from_secs(10);
/// The most one look adds: while the window was held up, or the computer slept, nobody watched.
const MOST: Duration = Duration::from_millis(500);
/// How long the line waits for what is asked about the standing.
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);
/// Between the two readings of the sound's clock.
const APART: Duration = Duration::from_millis(500);
/// How much of the file is read to see whether its drive answers.
const A_PART: u64 = 1 << 20;
/// The most standings of one player that are told of: a video that stands again and again would fill
/// the log.
const TOLD_AT_MOST: u32 = 5;

/// What a look at a video's clock says.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    /// It plays, or hasn't stood for long enough, or isn't to play.
    Nothing,
    /// It stands, for so long by now.
    Stands(Duration),
    /// It stood for so long, and its clock moves again.
    WentOn(Duration),
    /// It stood, and was then paused or sent elsewhere.
    Over,
}

/// Counts how long a video's clock has stood.
#[derive(Default)]
struct Stand {
    /// When it was last looked at, and where the clock was.
    last: Option<(Instant, f64)>,
    stood: Duration,
    /// It has stood for long enough to be told of.
    told: bool,
    /// Whether it has run, by itself (being sent somewhere moves it too).
    ran: bool,
    /// Where it was last sent, and whether its clock is still to move there.
    sent: Option<f64>,
    landing: bool,
    /// It was sent elsewhere since the last look.
    anew: bool,
}

impl Stand {
    /// It was sent `to` a time: another place begins the count anew. The same place again doesn't: a
    /// looping video that stands at its end is sent to its start again and again.
    fn sent_to(&mut self, to: f64) {
        self.anew |= self.sent.replace(to) != Some(to);
        self.landing = true;
    }

    fn look(&mut self, plays: bool, clock: f64, now: Instant) -> Look {
        let before = self.last.replace((now, clock));
        let anew = std::mem::take(&mut self.anew);
        let Some((then, was)) = before.filter(|_| plays && !anew) else {
            self.stood = Duration::ZERO;
            return if std::mem::take(&mut self.told) { Look::Over } else { Look::Nothing };
        };
        if clock != was {
            let landed = std::mem::take(&mut self.landing);
            self.ran |= !landed && clock > was;
            let stood = std::mem::take(&mut self.stood);
            return if std::mem::take(&mut self.told) { Look::WentOn(stood) } else { Look::Nothing };
        }
        self.stood += now.saturating_duration_since(then).min(MOST);
        self.told |= self.stood >= if self.ran && !self.landing { STOOD } else { NOT_STARTED };
        if self.told { Look::Stands(self.stood) } else { Look::Nothing }
    }
}

/// Reads the clock a video's sound is heard by.
pub(crate) type SoundClock = Box<dyn Fn() -> f64 + Send>;

/// What is known of a video that stands.
pub(crate) struct About {
    /// Which kind of file it is (see [`kind`]).
    pub(crate) kind: String,
    pub(crate) path: PathBuf,
    pub(crate) length: Option<f64>,
    /// `None` without sound, or while that clock isn't known.
    pub(crate) sound: Option<SoundClock>,
}

/// Which kind of file it is, for the log: `coded` is its pictures' width and height, and whether they
/// are H.264. Never its name, nor its ending with the dot, which looks like one.
pub(crate) fn kind(path: &Path, coded: Option<(u32, u32, bool)>, has_sound: bool) -> String {
    let ending = path.extension().map(|ending| ending.to_string_lossy().to_uppercase());
    let ending = ["MP4", "MOV", "M4V"].into_iter().find(|known| ending.as_deref() == Some(*known));
    let coded = coded.map_or_else(String::new, |(width, height, h264)| {
        format!(", {width}x{height}, {}", if h264 { "H.264" } else { "not H.264" })
    });
    format!("{}{coded}, {} sound", ending.unwrap_or("another kind of file"), if has_sound { "with" } else { "no" })
}

/// What is found out about a standing, on a thread of its own.
enum Found {
    /// Whether the sound's clock went on meanwhile.
    Sound(bool),
    Drive(Drive),
}

#[derive(Clone, Copy)]
enum Drive {
    /// It gave a part of the file in so long. (A part still in the computer's memory comes at once.)
    Gave(Duration),
    CantRead,
    /// No thread could be started to ask it.
    NotAsked,
}

/// One standing, until it is over.
struct Standing {
    kind: String,
    /// Where it stands, how long the video is, and whether it had got going.
    place: f64,
    length: Option<f64>,
    how: &'static str,
    since: Instant,
    stood: Duration,
    answers: Option<Receiver<Found>>,
    /// Whether the sound's clock was asked: first, so while it doesn't answer the drive isn't asked.
    asks_sound: bool,
    sound: Option<bool>,
    drive: Option<Drive>,
    written: bool,
}

impl Standing {
    fn hear(&mut self) {
        for found in self.answers.iter().flat_map(|answers| answers.try_iter()) {
            match found {
                Found::Sound(goes_on) => self.sound = Some(goes_on),
                Found::Drive(drive) => self.drive = Some(drive),
            }
        }
    }

    fn line(&self, end: &str) -> String {
        let length = self.length.map_or_else(String::new, |length| format!(" of {length:.1} s"));
        let sound = match self.sound {
            Some(true) => "; the clock of its sound goes on",
            Some(false) => "; the clock of its sound stands too",
            None if self.asks_sound => "; the clock of its sound has not answered yet",
            None => "",
        };
        let drive = match self.drive {
            Some(Drive::Gave(took)) => format!("a part of its file was read in {} ms", took.as_millis()),
            Some(Drive::CantRead) => "its file can't be read now".to_owned(),
            Some(Drive::NotAsked) => "its drive could not be asked".to_owned(),
            None if self.asks_sound && self.sound.is_none() => "its drive was not asked".to_owned(),
            None => "its drive has not answered yet".to_owned(),
        };
        format!(
            "A video stands still though it should play: {}; at {:.1} s{length}, for {:.0} s{}{sound}; {drive}{end}",
            self.kind,
            self.place,
            self.stood.as_secs_f64(),
            self.how
        )
    }
}

/// Watches one player's clock (the system's player's, on a Mac), and gives the lines for the log.
#[derive(Default)]
pub(crate) struct Notice {
    stand: Stand,
    standing: Option<Standing>,
    /// Held by the thread that asks too, so that no second one is started beside one a drive keeps
    /// waiting.
    asking: Arc<()>,
    /// How many times its drive was asked: each time for another part, as the last is in memory.
    asked: u32,
    /// How many standings were told of (see [`TOLD_AT_MOST`]).
    told: u32,
}

impl Notice {
    /// See [`Stand::sent_to`].
    #[cfg(target_os = "macos")]
    pub(crate) fn sent_to(&mut self, to: f64) {
        self.stand.sent_to(to);
    }

    /// Whether the video has run by itself since it was opened.
    #[cfg(target_os = "macos")]
    pub(crate) fn ran(&self) -> bool {
        self.stand.ran
    }

    /// Looks at `now` at a video that `plays` as far as it was told, its clock at `clock`: a line for
    /// the log once it stands, and another should it go on by itself after that. `about` is asked once
    /// it stands; `None` when the player says why it does.
    pub(crate) fn look(
        &mut self,
        plays: bool,
        clock: f64,
        now: Instant,
        about: impl FnOnce() -> Option<About>,
    ) -> Option<String> {
        match self.stand.look(plays, clock, now) {
            Look::Nothing => None,
            Look::Over => {
                let mut standing = self.standing.take().filter(|standing| !standing.written)?;
                standing.hear();
                Some(standing.line("; then it was paused or moved"))
            }
            Look::WentOn(stood) => {
                let mut standing = self.standing.take()?;
                let stood = stood.as_secs_f64();
                if standing.written {
                    let place = standing.place;
                    return Some(format!(
                        "The video that stood still at {place:.1} s went on by itself, after {stood:.0} s"
                    ));
                }
                standing.hear();
                Some(standing.line("; then it went on by itself"))
            }
            Look::Stands(stood) => {
                if self.standing.is_none() {
                    if self.told >= TOLD_AT_MOST {
                        return None;
                    }
                    self.standing = Some(self.begin(about()?, clock, now));
                    self.told += 1;
                }
                let standing = self.standing.as_mut()?;
                standing.stood = stood;
                standing.hear();
                let late = now.saturating_duration_since(standing.since) >= ANSWERS_WITHIN;
                if standing.written || (standing.drive.is_none() && !late) {
                    return None;
                }
                standing.written = true;
                Some(standing.line(""))
            }
        }
    }

    fn begin(&mut self, about: About, place: f64, now: Instant) -> Standing {
        let About { kind, path, length, sound } = about;
        let how = match (self.stand.landing, self.stand.ran) {
            (true, _) => ", not yet where it was sent",
            (false, false) => ", without having started",
            (false, true) => "",
        };
        let asks_sound = sound.is_some();
        let (mut answers, mut drive) = (None, None);
        if Arc::strong_count(&self.asking) == 1 {
            self.asked += 1;
            let from = place + 10.0 * f64::from(self.asked);
            let (tell, told) = channel();
            let asking = self.asking.clone();
            let started = std::thread::Builder::new().name("video-stands".to_owned()).spawn(move || {
                find_out(&path, from, length, sound, &tell);
                drop(asking);
            });
            match started {
                Ok(_) => answers = Some(told),
                Err(_) => drive = Some(Drive::NotAsked),
            }
        }
        let stood = Duration::ZERO;
        let asks_sound = asks_sound && answers.is_some();
        Standing {
            kind,
            place,
            length,
            how,
            since: now,
            stood,
            answers,
            asks_sound,
            sound: None,
            drive,
            written: false,
        }
    }
}

/// Looks whether the sound's clock goes on, then whether the file can be read `from` a time on, which
/// the player may not have read ahead: a drive can keep this thread waiting for as long as it likes.
fn find_out(path: &Path, from: f64, length: Option<f64>, sound: Option<SoundClock>, tell: &Sender<Found>) {
    if let Some(clock) = sound {
        let before = clock();
        std::thread::sleep(APART);
        let _ = tell.send(Found::Sound(clock() > before));
    }
    let began = Instant::now();
    let read = read_part(path, from, length);
    let _ = tell.send(Found::Drive(read.map_or(Drive::CantRead, |()| Drive::Gave(began.elapsed()))));
}

/// Reads [`A_PART`] of the file, `from` a time on, or the last of it.
fn read_part(path: &Path, from: f64, length: Option<f64>) -> std::io::Result<()> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let part = A_PART.min(size);
    let at = length.filter(|length| *length > 0.0).map_or(0, |length| (from / length * size as f64) as u64);
    file.seek(SeekFrom::Start(at.min(size - part)))?;
    std::io::copy(&mut file.take(part), &mut std::io::sink())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOK: Duration = Duration::from_millis(500);

    /// A clock made up for a test, looked at every half second, as a playing video's is.
    struct Made {
        stand: Stand,
        now: Instant,
    }

    impl Made {
        fn new() -> Made {
            Made { stand: Stand::default(), now: Instant::now() }
        }

        fn look(&mut self, plays: bool, clock: f64) -> Look {
            self.now += LOOK;
            self.stand.look(plays, clock, self.now)
        }

        /// Plays for a second, to 1.0.
        fn played() -> Made {
            let mut made = Made::new();
            for at in 0..=2 {
                assert_eq!(made.look(true, f64::from(at) * 0.5), Look::Nothing);
            }
            made
        }

        /// Stands at `clock` until it is told: after how many seconds of looks.
        fn stands(&mut self, clock: f64) -> Option<f64> {
            let began = self.now;
            (0..200).find_map(|_| {
                matches!(self.look(true, clock), Look::Stands(_)).then(|| (self.now - began).as_secs_f64())
            })
        }
    }

    #[test]
    fn a_clock_that_ran_and_stands_is_told_and_that_it_goes_on() {
        let mut made = Made::played();
        assert_eq!(made.stands(1.0), Some(4.0));
        assert_eq!(made.look(true, 1.0), Look::Stands(Duration::from_millis(4500)));
        assert_eq!(made.look(true, 1.2), Look::WentOn(Duration::from_millis(4500)));
        assert_eq!(made.look(true, 1.7), Look::Nothing);
        assert_eq!(made.stands(1.7), Some(4.0), "and the next time anew");
    }

    #[test]
    fn one_that_never_ran_is_given_longer() {
        // (The first look has nothing to compare with.)
        assert_eq!(Made::new().stands(0.0), Some(10.5));
    }

    #[test]
    fn a_slow_or_stuttering_video_is_never_told_of() {
        let mut made = Made::played();
        for at in 0..1000 {
            // A hundredth of a second every three and a half.
            assert_eq!(made.look(true, 1.0 + f64::from(at / 7) * 0.01), Look::Nothing, "look {at}");
        }
    }

    #[test]
    fn one_paused_or_ended_is_never_told_of_and_counts_anew_after() {
        let mut made = Made::played();
        for _ in 0..7 {
            assert_eq!(made.look(true, 1.0), Look::Nothing);
        }
        for _ in 0..100 {
            assert_eq!(made.look(false, 1.0), Look::Nothing);
        }
        assert_eq!(made.stands(1.0), Some(4.0));
        assert_eq!(made.look(false, 1.0), Look::Over);
        assert_eq!(made.look(false, 1.0), Look::Nothing);
    }

    #[test]
    fn a_window_held_up_or_a_computer_asleep_has_not_watched_it() {
        let mut made = Made::played();
        for _ in 0..7 {
            made.now += Duration::from_secs(3600);
            assert_eq!(made.look(true, 1.0), Look::Nothing, "half a second a look, whatever has passed");
        }
        assert!(matches!(made.look(true, 1.0), Look::Stands(_)));
    }

    /// Moved again and again, as by a drag along it, faster than it can go there: each place counts
    /// anew, and coming there is no running.
    #[test]
    fn a_video_sent_elsewhere_counts_anew() {
        let mut made = Made::played();
        for to in 0..100 {
            made.stand.sent_to(f64::from(to));
            assert_eq!(made.look(true, 1.0), Look::Nothing, "sent to {to}");
        }
        assert_eq!(made.stands(1.0), Some(10.0), "the last one is given longer");
        assert!(matches!(made.look(true, 99.0), Look::WentOn(_)));

        let mut opened = Made::new();
        opened.stand.sent_to(40.0);
        opened.look(true, 0.0);
        assert_eq!(opened.look(true, 40.0), Look::Nothing);
        assert!(!opened.stand.ran, "it was sent there");
    }

    /// A looping video that stands at its end is sent to its start every two seconds.
    #[test]
    fn one_sent_to_the_same_place_again_and_again_is_told_of() {
        let mut made = Made::played();
        let told = (0..100).find(|look| {
            if look % 4 == 0 {
                made.stand.sent_to(0.0);
            }
            matches!(made.look(true, 1.0), Look::Stands(_))
        });
        // (Its first look begins the count anew.)
        assert_eq!(told, Some(20));
    }

    /// A made video of a minute that has played for a second and stands there; the time goes on with
    /// the real one from then on, for the thread that asks.
    struct Watched {
        notice: Notice,
        now: Instant,
        path: PathBuf,
    }

    impl Watched {
        fn standing(name: &str) -> Watched {
            let path = crate::test_folder::folder().join(format!("softpresenter-{name}-{}.mp4", std::process::id()));
            std::fs::write(&path, vec![7; 3_000_000]).unwrap();
            let mut watched = Watched { notice: Notice::default(), now: Instant::now(), path };
            for clock in [0.0, 0.5, 1.0] {
                assert_eq!(watched.look(true, clock, LOOK, None), None);
            }
            for _ in 0..7 {
                assert_eq!(watched.look(true, 1.0, LOOK, None), None);
            }
            watched
        }

        fn look(&mut self, plays: bool, clock: f64, passed: Duration, sound: Option<SoundClock>) -> Option<String> {
            self.now += passed;
            let about = || {
                let kind = kind(&self.path, Some((1920, 1080, true)), true);
                Some(About { kind, path: self.path.clone(), length: Some(60.0), sound })
            };
            self.notice.look(plays, clock, self.now, about)
        }

        /// The line, once it is written; and none after it while the video stands.
        fn line(&mut self, sound: SoundClock) -> String {
            let mut line = self.look(true, 1.0, LOOK, Some(sound));
            let began = Instant::now();
            while line.is_none() {
                assert!(began.elapsed() < Duration::from_secs(20), "no line");
                std::thread::sleep(Duration::from_millis(5));
                line = self.look(true, 1.0, Duration::from_millis(5), None);
            }
            for _ in 0..50 {
                assert_eq!(self.look(true, 1.0, LOOK, None), None, "one line for one standing");
            }
            line.unwrap()
        }
    }

    impl Drop for Watched {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    /// What a problem report leaves out a line for: a quotation, a path, a file's ending, other letters.
    fn may_be_sent(line: &str) -> bool {
        let ending = |word: &str| word.split_once('.').is_some_and(|(_, after)| after.starts_with(char::is_alphabetic));
        line.len() <= 300
            && line.is_ascii()
            && !line.contains(['"', '`', '\\', '/', '~'])
            && !line.split(' ').any(ending)
    }

    #[test]
    fn a_standing_is_one_line_and_going_on_another() {
        let mut watched = Watched::standing("stands");
        let line = watched.line(Box::new(|| 1.0));
        assert!(line.contains("MP4, 1920x1080, H.264, with sound; at 1.0 s of 60.0 s, for "), "{line}");
        assert!(line.contains("the clock of its sound stands too; a part of its file was read in "), "{line}");
        assert!(may_be_sent(&line) && !line.contains("softpresenter-"), "{line}");
        let on = watched.look(true, 1.2, LOOK, None).expect("it goes on");
        assert!(on.starts_with("The video that stood still at 1.0 s went on by itself, after ") && may_be_sent(&on));
        assert_eq!(watched.look(true, 1.7, LOOK, None), None);
    }

    #[test]
    fn a_sound_that_goes_on_is_said() {
        let mut watched = Watched::standing("stands-with-sound");
        let began = Instant::now();
        let line = watched.line(Box::new(move || began.elapsed().as_secs_f64()));
        assert!(line.contains("the clock of its sound goes on"), "{line}");
        assert_eq!(watched.look(false, 1.0, LOOK, None), None, "paused then: said already");
    }

    #[test]
    fn one_over_before_its_line_is_still_said_once() {
        for (way, plays, clock) in
            [("then it went on by itself", true, 1.2), ("then it was paused or moved", false, 1.0)]
        {
            let mut watched = Watched::standing(&format!("stands-shortly-{plays}"));
            assert_eq!(watched.look(true, 1.0, LOOK, Some(Box::new(|| 1.0))), None, "it is asked about first");
            let line = watched.look(plays, clock, LOOK, None).expect("said");
            assert!(line.ends_with(way) && may_be_sent(&line), "{line}");
            assert_eq!(watched.look(plays, clock, LOOK, None), None);
        }
    }

    /// A drive that doesn't answer: the line is written without it, and no second thread waits for it.
    #[test]
    fn a_drive_that_does_not_answer_is_said_and_asked_once() {
        let mut watched = Watched::standing("stands-drive");
        // As one asked before, which it keeps waiting.
        let waiting = watched.notice.asking.clone();
        let line = (0..7).find_map(|_| watched.look(true, 1.0, LOOK, None)).expect("a line");
        assert!(line.ends_with("; its drive has not answered yet"), "{line}");
        assert_eq!(watched.notice.asked, 0);
        drop(waiting);
    }

    /// The sound's clock that doesn't answer isn't laid to the drive.
    #[test]
    fn a_sounds_clock_that_does_not_answer_is_said() {
        let mut watched = Watched::standing("stands-clock");
        let (let_go, held) = channel::<()>();
        let sound: SoundClock = Box::new(move || {
            let _ = held.recv();
            1.0
        });
        assert_eq!(watched.look(true, 1.0, LOOK, Some(sound)), None);
        let line = (0..7).find_map(|_| watched.look(true, 1.0, LOOK, None)).expect("a line");
        assert!(line.ends_with("; the clock of its sound has not answered yet; its drive was not asked"), "{line}");
        assert!(may_be_sent(&line), "{line}");
        drop(let_go);
    }

    #[test]
    fn a_video_that_stands_again_and_again_does_not_fill_the_log() {
        let mut watched = Watched::standing("stands-often");
        let (mut clock, mut lines) = (1.0, 0);
        for _ in 0..20 {
            for _ in 0..20 {
                lines += u32::from(watched.look(true, clock, LOOK, None).is_some());
            }
            clock += 0.5;
            lines += u32::from(watched.look(true, clock, LOOK, None).is_some());
        }
        assert_eq!(lines, 2 * TOLD_AT_MOST, "a line for each, and one that it went on");
    }

    #[test]
    fn a_part_of_a_file_is_read_wherever_it_stands() {
        let path = crate::test_folder::folder().join(format!("softpresenter-part-{}", std::process::id()));
        std::fs::write(&path, vec![7; 3_000_000]).unwrap();
        for (from, length) in [(10.0, Some(30.0)), (39.9, Some(30.0)), (10.0, None), (10.0, Some(0.01))] {
            assert!(read_part(&path, from, length).is_ok(), "from {from} of {length:?}");
        }
        std::fs::write(&path, []).unwrap();
        assert!(read_part(&path, 13.0, Some(30.0)).is_ok(), "an empty file ends the reading");
        let _ = std::fs::remove_file(&path);
        assert!(read_part(&path, 10.0, Some(30.0)).is_err(), "one that is away");
    }

    #[test]
    fn a_kind_holds_no_name() {
        let coded = Some((3840, 2160, false));
        assert_eq!(kind(Path::new("a/Song.mov"), coded, false), "MOV, 3840x2160, not H.264, no sound");
        assert_eq!(kind(Path::new("a/Song.Anna"), None, true), "another kind of file, with sound");
    }
}
