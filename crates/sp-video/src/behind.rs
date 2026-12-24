//! Keeping a video's pictures with its sound when they fall behind it.
//!
//! The sound is the clock: it is never slowed, stretched or held for the pictures. A decoder
//! that can't keep up gives each picture later than the one before, and showing them as they
//! come put the pictures further and further behind the sound (on a 2014 Mac mini, a 4K HEVC
//! video decoded at 0.92 of its speed was 1.8 s behind after 12 s, and still falling back).
//!
//! [`Behind`] is told when each picture came and when it was due, both by the run's clock, and
//! says what to do with it:
//!
//! - a late picture is **shown**: the one it follows would stand in its place, further yet from
//!   the sound, and skipping it wins the decoder nothing (it is decoded already, and one the
//!   screens haven't taken gives way to the next);
//! - pictures are **behind** once they come [`SEEN_LATE`] late, or one picture's time if that is
//!   longer: less can't be seen;
//! - once the pictures have been behind for [`WATCH`], those that come so late are
//!   **skipped** but for one every [`SHOW_EVERY`], which leaves the computer's time to the
//!   decoder;
//! - once the pictures have been behind for [`WATCH`], how fast they come says what is wrong.
//!   Coming slower than they play, or hardly faster, the decoder can't keep up: the pictures
//!   are to be **started again, decoded lighter** (the next [`Light`]), from where the clock
//!   will be. Coming fast enough but too far behind to be back within [`BACK_WITHIN`] (they
//!   were held a while), they are to be started again as they are, from where the clock will
//!   be.
//!
//! The other way: pictures decoded lighter that have all come well before their times for
//! [`ROOM_FOR`] are to be **tried fuller** (one step back), beside the ones shown: the fuller
//! decoder's own speed is measured as it starts, and it takes over only if it gives
//! [`ROOMY`] times what plays. So a computer that was busy once is not left decoding lighter.
//!
//! Above all that stands one limit: with sound, a picture more than [`LATEST`] behind it is
//! **never put out** ([`Behind::may_show`]). The last one stands until there is one that is near
//! enough. The limit only holds pictures back; what is started, and when, goes by the above. Always
//! put out, whatever their time: a run's first picture, and the video's last once it has ended. Nor is
//! one put out that belongs before the last that was ([`Behind::goes_back`]).
//!
//! It knows nothing of FFmpeg or of where the pictures go, so that every way of playing a video
//! can go by the same rule: whoever asks carries out what it says.

/// How much of a video's decoding is left out so that its pictures keep up: the decoder is
/// asked to skip pictures it can skip without spoiling the others (FFmpeg's `-skip_frame`; the
/// pictures skipped are filled by the one before, so their count and times stay as they were).
///
/// There is one step. Skipping more (`bidir`, `nokey`) was tried and taken out: FFmpeg then
/// gives pictures in bursts, nothing until the next picture that stands by itself and then all
/// of them at once (on a 2014 Mac mini, a 4K HEVC video gave none for 2 s at a time, and one
/// with those pictures further apart none for 3 to 8 s), so a looping video fell half a second
/// behind its sound every time round. A computer too slow for this step shows what pictures
/// come in time, as [`Behind`] says, and skips the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Light {
    /// Everything is decoded.
    #[default]
    Whole,
    /// Pictures no other picture is made from are skipped (about half of most videos').
    NoUnused,
}

impl Light {
    /// The next lighter, if there is one.
    pub(crate) fn lighter(self) -> Option<Light> {
        match self {
            Light::Whole => Some(Light::NoUnused),
            Light::NoUnused => None,
        }
    }

    /// The next fuller, if there is one.
    pub(crate) fn fuller(self) -> Option<Light> {
        match self {
            Light::Whole => None,
            Light::NoUnused => Some(Light::Whole),
        }
    }

    /// What FFmpeg is asked, before its input, to decode this way.
    pub(crate) fn arguments(self) -> &'static [&'static str] {
        match self {
            Light::Whole => &[],
            Light::NoUnused => &["-skip_frame", "noref"],
        }
    }

    /// For the log.
    pub(crate) fn words(self) -> &'static str {
        match self {
            Light::Whole => "every picture is decoded",
            Light::NoUnused => "the pictures no other picture is made from are not decoded",
        }
    }

    pub(crate) fn from_step(step: u8) -> Light {
        match step {
            0 => Light::Whole,
            _ => Light::NoUnused,
        }
    }

    pub(crate) fn step(self) -> u8 {
        self as u8
    }
}

/// What to do with a picture (see the module).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Verdict {
    Show,
    Skip,
    /// Start the pictures again, decoded as `light`, so that the first is the one due `lead`
    /// seconds from now; then tell [`Behind::started_again`] (or [`Behind::let_be`], if it
    /// can't be done). Whoever asks may go on showing the pictures it has, this one too, until
    /// the first of the start is there: [`Behind::picture`] is not asked meanwhile.
    StartAgain {
        light: Light,
        lead: f64,
    },
    /// Show this picture and go on showing them, and beside them try the pictures decoded as
    /// `light` (one step fuller), their first the one due `lead` seconds from now: measure how
    /// fast that decoder gives pictures taken as fast as they come, and let it take over if
    /// [`Behind::roomy`] says so (then [`Behind::started_again`]); end it otherwise. Either
    /// way tell [`Behind::tried`] whether one was started.
    TryFuller {
        light: Light,
        lead: f64,
    },
}

/// Pictures less late than this are not behind: so small a lag isn't noticed. One picture's time
/// was the limit, 17 ms at 60 a second, and such a lag halved the pictures decoded.
const SEEN_LATE: f64 = 0.040;

/// No picture further behind the sound than this is put out: half a second, or one picture's time
/// if that is longer (a video of one picture a second shows each up to a second after its time).
const LATEST: f64 = 0.5;

/// While the pictures are behind, one is still shown this often: five a second.
const SHOW_EVERY: f64 = 0.2;

/// How long the pictures are watched, behind, before anything is done about it: a second.
/// Shorter, and a moment's hold-up that the decoder would have made good is taken for a
/// decoder that can't keep up.
const WATCH: f64 = 1.0;

/// Pictures coming less than this much faster than they play are not catching up: the decoder
/// can't keep up, or hardly (it needs room to make good the next hold-up).
const KEEPS_UP: f64 = 1.05;

/// Pictures that would take longer than this to be back with the clock are started again from
/// where the clock is instead: two seconds.
const BACK_WITHIN: f64 = 2.0;

/// How far ahead of the clock pictures started again are asked to begin, at first: FFmpeg has
/// to start, find the place and decode up to it, beside the decoder still giving pictures (on a
/// 2014 Mac mini a start by itself took 1.5 s). After that, what the last start took, and a
/// quarter of a second, within these bounds. (With 4 s as the longest, a computer whose starts take
/// 4.8 s, as one did on a 2015 iMac, would never have a picture there in time to be shown.)
const LEAD: f64 = 2.0;
const SHORTEST_LEAD: f64 = 1.0;
const LONGEST_LEAD: f64 = 8.0;

/// How long nothing is started once that could not be done, or gave no picture the first time.
const AGAIN_AFTER: f64 = 4.0;

/// The longest wait before another start, once some gave no picture.
const AGAIN_AFTER_MOST: f64 = 60.0;

/// Pictures less than this far behind are not started again as they are: they are still shown, and the
/// start would cost more than it gains. Further behind, the last picture stands ([`LATEST`]), and a
/// start costs nothing that is seen.
const WORTH_A_START: f64 = LATEST;

/// How long pictures decoded lighter must all have come well before their times (at least half
/// a picture's time before) for fuller decoding to be tried, the first time: ten seconds. Each
/// try doubles it, to [`ROOM_FOR_MOST`]: a try costs a second decoder for a moment, and pictures
/// that went fuller and fell behind again cost a start.
const ROOM_FOR: f64 = 10.0;
const ROOM_FOR_MOST: f64 = 320.0;

/// A fuller decoder takes over only if it gives this many seconds of pictures a second, measured
/// beside the lighter one still decoding: half as much again as plays, against the
/// [`KEEPS_UP`] that sends pictures lighter, so that the two don't take turns.
const ROOMY: f64 = 1.5;

/// See the module. Times are seconds on the run's clock.
#[derive(Debug)]
pub(crate) struct Behind {
    /// One picture's time.
    picture: f64,
    light: Light,
    /// Since when the pictures have been behind without a break, and the time of the picture
    /// that came then.
    since: Option<(f64, f64)>,
    /// When a picture was last shown.
    shown: f64,
    lead: f64,
    /// They have been behind for [`WATCH`] and none has come in time since: late ones are skipped.
    long: bool,
    /// No start before this.
    none_before: f64,
    /// How long nothing is started once a start gave no picture (longer each time).
    none_for: f64,
    /// Decoded lighter, a start gave no picture: that isn't asked again.
    no_lighter: bool,
    /// The time of the picture put out last.
    put_out: f64,
    /// Since when every picture has come well before its time.
    roomy_since: Option<f64>,
    /// How long that must last before fuller decoding is tried.
    room_for: f64,
}

impl Behind {
    /// For a video of `fps` pictures a second, decoded as `light` so far.
    pub(crate) fn new(fps: f64, light: Light) -> Behind {
        Behind {
            picture: (1.0 / fps.max(1.0)).max(0.010),
            light,
            since: None,
            shown: f64::NEG_INFINITY,
            put_out: f64::NEG_INFINITY,
            long: false,
            lead: LEAD,
            none_before: 0.0,
            none_for: AGAIN_AFTER,
            no_lighter: false,
            roomy_since: None,
            room_for: ROOM_FOR,
        }
    }

    /// How the pictures are decoded now.
    pub(crate) fn light(&self) -> Light {
        self.light
    }

    /// How far ahead of its first picture's time a start is to be made, by what the starts so
    /// far took.
    pub(crate) fn lead(&self) -> f64 {
        self.lead
    }

    /// A picture due at `due` was there to be taken at `at` (before it is held for its time,
    /// if it is early): what says whether the decoder has room to spare.
    pub(crate) fn came(&mut self, due: f64, at: f64) {
        if due - at >= self.picture / 2.0 {
            self.roomy_since.get_or_insert(at);
        } else {
            self.roomy_since = None;
        }
    }

    /// Whether a decoder that gave `speed` seconds of pictures a second, tried as
    /// [`Verdict::TryFuller`] said, is to take over.
    pub(crate) fn roomy(&self, speed: f64) -> bool {
        speed >= ROOMY
    }

    /// What [`Verdict::TryFuller`] said was `started`, or could not be just now (then it is
    /// said again a second later).
    pub(crate) fn tried(&mut self, started: bool, now: f64) {
        if started {
            self.roomy_since = None;
            self.room_for = (self.room_for * 2.0).min(ROOM_FOR_MOST);
        } else {
            self.roomy_since = Some(now - self.room_for + 1.0);
        }
    }

    /// A picture due at `due` has come, the clock at `now`.
    pub(crate) fn picture(&mut self, due: f64, now: f64) -> Verdict {
        let late = now - due;
        if late < self.picture.max(SEEN_LATE) {
            self.since = None;
            self.long = false;
            self.shown = now;
            if let Some(light) = self.light.fuller()
                && self.roomy_since.is_some_and(|since| now - since >= self.room_for)
            {
                return Verdict::TryFuller { light, lead: self.lead };
            }
            return Verdict::Show;
        }
        self.roomy_since = None;
        let (since, first_due) = *self.since.get_or_insert((now, due));
        let watched = now - since;
        self.long |= watched >= WATCH;
        if watched >= WATCH && now >= self.none_before {
            // How many seconds of pictures came in each second.
            let came = (due - first_due) / watched;
            if came < KEEPS_UP
                && let Some(light) = self.light.lighter().filter(|_| !self.no_lighter)
            {
                return Verdict::StartAgain { light, lead: self.lead };
            }
            let back_in = if came > 1.0 { late / (came - 1.0) } else { f64::INFINITY };
            if back_in > BACK_WITHIN && late >= WORTH_A_START {
                return Verdict::StartAgain { light: self.light, lead: self.lead };
            }
            // Catching up, or nothing more to be done for now: watched afresh.
            self.since = Some((now, due));
        }
        if !self.long || now - self.shown >= SHOW_EVERY {
            self.shown = now;
            Verdict::Show
        } else {
            Verdict::Skip
        }
    }

    /// Whether a picture due at `due` may be put out, the clock at `now` (see the module).
    pub(crate) fn may_show(&self, due: f64, now: f64) -> bool {
        now - due <= self.picture.max(LATEST)
    }

    /// Whether a picture due at `due` belongs before the last one put out: started again, and there
    /// after its time, when the ones before had caught up meanwhile. The video would jump back. (A
    /// seek is a new run, with a [`Behind`] of its own; a looping video's time runs on.)
    pub(crate) fn goes_back(&self, due: f64) -> bool {
        due < self.put_out
    }

    /// The picture due at `due` was put out.
    pub(crate) fn put_out(&mut self, due: f64) {
        self.put_out = due;
    }

    /// The pictures were started again as [`Verdict::StartAgain`] or [`Verdict::TryFuller`] said,
    /// decoded as `light`, and take over. `took`: how long their first was in coming, by the
    /// computer's clock (a try's tells nothing of a start's: `None`).
    pub(crate) fn started_again(&mut self, light: Light, took: Option<f64>) {
        if let Some(took) = took {
            self.lead = (took + 0.25).clamp(SHORTEST_LEAD, LONGEST_LEAD);
        }
        self.light = light;
        self.since = None;
        self.long = false;
        self.roomy_since = None;
        self.none_for = AGAIN_AFTER;
    }

    /// What [`Verdict::StartAgain`] said could not be done now (the video is about to end):
    /// nothing is said again for a while.
    pub(crate) fn let_be(&mut self, now: f64) {
        self.since = None;
        self.none_before = now + AGAIN_AFTER;
    }

    /// Pictures being started again, decoded as `light`, gave none: nothing is started for a while,
    /// longer each time, and not that much lighter again.
    pub(crate) fn gave_none(&mut self, light: Light, now: f64) {
        self.no_lighter |= light > self.light;
        self.since = None;
        self.none_before = now + self.none_for;
        self.none_for = (self.none_for * 2.0).min(AGAIN_AFTER_MOST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays `secs` from `from`, each picture there `early` before its time: when fuller
    /// decoding was asked to be tried.
    fn roomy_until_tried(behind: &mut Behind, fps: f64, from: f64, secs: f64, early: f64) -> Option<f64> {
        let mut n = 0.0;
        while n / fps < secs {
            let due = from + n / fps;
            behind.came(due, due - early);
            if let Verdict::TryFuller { light, lead } = behind.picture(due, due) {
                assert_eq!((light, lead), (Light::Whole, LEAD));
                return Some(due);
            }
            n += 1.0;
        }
        None
    }

    /// Pictures decoded lighter that all come well before their times are tried fuller after
    /// ten seconds, then after twenty more, and not at all while any comes near its time or
    /// when everything is decoded already.
    #[test]
    fn pictures_decoded_lighter_with_room_to_spare_are_tried_fuller() {
        let fps = 30.0;
        let mut behind = Behind::new(fps, Light::NoUnused);
        let at = roomy_until_tried(&mut behind, fps, 0.0, 60.0, 0.030).expect("tried");
        assert!((at - ROOM_FOR).abs() < 0.1, "{at}");
        // It could not be started just then: asked again a second later.
        behind.tried(false, at);
        let again = roomy_until_tried(&mut behind, fps, at + 1.0 / fps, 60.0, 0.030).expect("tried again");
        assert!((again - at - 1.0).abs() < 0.1, "{again}");
        // It took over: everything is decoded, and nothing fuller is left to try.
        behind.tried(true, again);
        behind.started_again(Light::Whole, None);
        assert_eq!(roomy_until_tried(&mut behind, fps, again + 1.0 / fps, 400.0, 0.030), None);
        // Pictures that come near their times, even one in a hundred, are never tried.
        let mut behind = Behind::new(fps, Light::NoUnused);
        let mut n = 0.0;
        while n / fps < 120.0 {
            let due = n / fps;
            behind.came(due, due - if n % 100.0 == 0.0 { 0.010 } else { 0.030 });
            assert_eq!(behind.picture(due, due), Verdict::Show);
            n += 1.0;
        }
        // A fuller decoder takes over only with half as much speed again as plays.
        assert!(!behind.roomy(1.2));
        assert!(behind.roomy(1.5));
    }

    /// A try that fails, both ways. The fuller decoder is too slow beside the lighter one: it
    /// is not taken, the pictures stay lighter, and the next try comes after twice as long.
    /// Then one is fast enough when tried and takes over, but can't keep up after all: the
    /// pictures fall behind, are started again lighter, and the try after that waits twice as
    /// long again.
    #[test]
    fn a_try_of_fuller_decoding_that_fails_leaves_the_pictures_lighter() {
        let fps = 30.0;
        let mut behind = Behind::new(fps, Light::NoUnused);
        let first = roomy_until_tried(&mut behind, fps, 0.0, 60.0, 0.030).expect("tried");
        // Started, and it gave 1.2 s of pictures a second: not taken.
        behind.tried(true, first);
        assert!(!behind.roomy(1.2));
        assert_eq!(behind.light(), Light::NoUnused);
        let second = roomy_until_tried(&mut behind, fps, first + 1.0 / fps, 100.0, 0.030).expect("tried again");
        assert!((second - first - 2.0 * ROOM_FOR).abs() < 0.1, "after twice as long: {}", second - first);
        // This time it gave 1.6: it takes over, and everything is decoded.
        behind.tried(true, second);
        assert!(behind.roomy(1.6));
        behind.started_again(Light::Whole, None);
        assert_eq!(behind.light(), Light::Whole);
        // Decoding everything gives only 0.9 s of pictures a second from then on: they fall
        // behind, and within two seconds they are to be started again lighter.
        let said = play(&mut behind, fps, second + 1.0 / fps, 0.0, 0.9, 30.0);
        let (back, late, last) = *said.last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::NoUnused, lead: LEAD });
        assert!(back - second < 2.0 && late < 0.3, "{back} {late}");
        assert!(said.iter().all(|(_, _, verdict)| !matches!(verdict, Verdict::TryFuller { .. })));
        behind.started_again(Light::NoUnused, None);
        assert_eq!(behind.light(), Light::NoUnused);
        // Lighter again and with room again: the third try waits four times the first wait.
        let third = roomy_until_tried(&mut behind, fps, back + LEAD, 200.0, 0.030).expect("a third try");
        assert!((third - back - LEAD - 4.0 * ROOM_FOR).abs() < 0.1, "after four times as long: {}", third - back);
    }

    /// Plays a decoder that gives `speed` seconds of pictures a second (from the clock's
    /// `from`, its first picture then being `behind` late), for `secs`: what was said of each
    /// picture, with the clock's time and how late it was.
    fn play(behind: &mut Behind, fps: f64, from: f64, late: f64, speed: f64, secs: f64) -> Vec<(f64, f64, Verdict)> {
        let mut said = Vec::new();
        let mut n = 0.0;
        loop {
            let due = from + n / fps;
            // It comes when decoded, and is held for its time when that is early.
            let came = (from + late + n / fps / speed).max(due);
            if came > from + secs {
                return said;
            }
            let verdict = behind.picture(due, came);
            said.push((came, came - due, verdict));
            if matches!(verdict, Verdict::StartAgain { .. }) {
                return said;
            }
            n += 1.0;
        }
    }

    #[test]
    fn pictures_that_keep_up_are_all_shown() {
        let mut behind = Behind::new(30.0, Light::Whole);
        let said = play(&mut behind, 30.0, 0.0, 0.0, 3.0, 10.0);
        assert_eq!(said.len(), 301);
        assert!(said.iter().all(|(_, _, verdict)| *verdict == Verdict::Show));
        // A little late, less than a picture's time: shown too.
        let mut behind = Behind::new(30.0, Light::Whole);
        assert_eq!(behind.picture(1.0, 1.030), Verdict::Show);
        assert_eq!(behind.picture(1.0 + 1.0 / 30.0, 1.066), Verdict::Show);
    }

    /// At 60 pictures a second one picture's time is 17 ms, and pictures 30 ms late for good
    /// look right: they are all shown, and nothing is decoded lighter. At 50 ms it is.
    #[test]
    fn a_lag_nobody_sees_is_not_taken_for_falling_behind() {
        for (fps, late) in [(60.0, 0.030), (50.0, 0.035), (24.0, 0.041)] {
            let mut behind = Behind::new(fps, Light::Whole);
            let said = play(&mut behind, fps, 10.0, late, 1.0, 5.0);
            assert!(said.len() > 100, "{fps}: {}", said.len());
            assert!(said.iter().all(|(_, _, verdict)| *verdict == Verdict::Show), "{fps} a second, {late} s late");
        }
        let mut behind = Behind::new(60.0, Light::Whole);
        let (at, _, last) = *play(&mut behind, 60.0, 10.0, 0.050, 1.0, 5.0).last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::NoUnused, lead: LEAD });
        assert!(at < 11.2, "after a second's watching: {at}");
    }

    #[test]
    fn a_decoder_that_cant_keep_up_is_asked_to_decode_lighter_within_about_a_second() {
        // The 2014 mini's 4K HEVC: 0.92 of its speed.
        let mut behind = Behind::new(30.0, Light::Whole);
        let said = play(&mut behind, 30.0, 0.0, 0.0, 0.92, 60.0);
        let (at, late, last) = *said.last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::NoUnused, lead: LEAD });
        // Behind by 40 ms after 0.5 s, watched for a second: said by 1.5 s, the
        // pictures no more than 0.15 s behind by then.
        assert!(at < 1.6 && late < 0.15, "said at {at:.2} s, {late:.3} s behind");
        // Until then every picture was shown, the late ones too.
        assert!(said[..said.len() - 1].iter().all(|(_, _, verdict)| *verdict == Verdict::Show));
    }

    #[test]
    fn pictures_are_decoded_lighter_once_and_then_started_again_as_they_are() {
        let mut behind = Behind::new(30.0, Light::Whole);
        let said = play(&mut behind, 30.0, 0.0, 0.0, 0.9, 60.0);
        let (started, _, last) = *said.last().unwrap();
        assert!(matches!(last, Verdict::StartAgain { light: Light::NoUnused, .. }), "{last:?}");
        behind.started_again(Light::NoUnused, None);
        assert_eq!(behind.light(), Light::NoUnused);
        // Nothing lighter is left: it is started again as it is, from where the clock is, once it is
        // half a second behind.
        let said = play(&mut behind, 30.0, started + 1.0, 0.0, 0.9, 60.0);
        let (at, _, last) = *said.last().unwrap();
        assert!(matches!(last, Verdict::StartAgain { light: Light::NoUnused, .. }), "{last:?}");
        assert!(at - started > 5.0, "{at}: 0.1 s behind more each second");
    }

    #[test]
    fn a_hold_up_the_decoder_makes_good_is_left_alone() {
        // Half a second behind (FFmpeg was held a moment), decoding at three times the speed:
        // back in a quarter of a second, with nothing started again.
        let mut behind = Behind::new(30.0, Light::Whole);
        let said = play(&mut behind, 30.0, 10.0, 0.5, 3.0, 5.0);
        assert!(said.iter().all(|(_, _, verdict)| !matches!(verdict, Verdict::StartAgain { .. })));
        let late: Vec<&(f64, f64, Verdict)> = said.iter().filter(|(_, late, _)| *late >= 1.0 / 30.0).collect();
        assert!(late.last().unwrap().0 < 10.8, "back with the clock in a quarter of a second");
        // The late ones were shown too: each is nearer to the sound than the one before it, which
        // would have stood in its place.
        assert!(said.iter().all(|(_, _, verdict)| *verdict == Verdict::Show));
    }

    #[test]
    fn pictures_far_behind_a_decoder_that_keeps_up_are_started_again_where_the_clock_is() {
        // Five seconds behind, at 1.2 times the speed: 25 s to be back. Started again as it is.
        let mut behind = Behind::new(30.0, Light::Whole);
        let said = play(&mut behind, 30.0, 10.0, 5.0, 1.2, 30.0);
        let (at, _, last) = *said.last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::Whole, lead: LEAD });
        assert!(at < 16.2, "after a second's watching: {at}");
        // It took 2.6 s, 0.6 s more than asked for: the next is asked that much further ahead.
        behind.started_again(Light::Whole, Some(LEAD + 0.6));
        assert!((behind.lead() - (LEAD + 0.6 + 0.25)).abs() < 1e-9, "{}", behind.lead());
        // One that took less brings it back down, and none goes past the bounds.
        for (took, lead) in [(1.2, 1.45), (0.1, SHORTEST_LEAD), (19.0, LONGEST_LEAD)] {
            behind.started_again(Light::Whole, Some(took));
            assert!((behind.lead() - lead).abs() < 1e-9, "{took}: {}", behind.lead());
        }
    }

    /// Half a second, or one picture's time if that is longer, and nothing further.
    #[test]
    fn a_picture_too_far_behind_the_sound_may_not_be_shown() {
        for (fps, late, may) in [
            (30.0, 0.0, true),
            (30.0, -1.0, true),
            (30.0, 0.49, true),
            (30.0, 0.51, false),
            (30.0, 8.3, false),
            (60.0, 0.51, false),
            (1.0, 0.9, true),
            (1.0, 1.1, false),
        ] {
            let behind = Behind::new(fps, Light::Whole);
            assert_eq!(behind.may_show(10.0, 10.0 + late), may, "{fps} a second, {late} s late");
        }
    }

    /// A start that comes 0.4 s late takes over although the pictures before are with the sound again:
    /// its first ones are not put out, as the video would jump back, and the ones after are.
    #[test]
    fn no_picture_is_put_out_that_belongs_before_the_last() {
        let mut behind = Behind::new(30.0, Light::Whole);
        assert!(!behind.goes_back(0.0), "a run's first");
        behind.put_out(12.4);
        behind.started_again(Light::NoUnused, Some(2.4));
        let put: Vec<f64> = (0..30).map(|n| 12.0 + f64::from(n) / 30.0).filter(|due| !behind.goes_back(*due)).collect();
        assert_eq!(put.len(), 18, "from 12.4 s on: {put:?}");
        assert!(put[0] >= 12.4);
        // A new run, as after a seek backwards, begins with nothing put out.
        assert!(!Behind::new(30.0, Light::Whole).goes_back(0.0));
    }

    /// The limit asks for nothing: a stand of a second and more that the decoder makes good
    /// quickly starts nothing again.
    #[test]
    fn a_picture_held_back_is_no_reason_for_a_start() {
        for held in [1.0, 2.0] {
            let mut behind = Behind::new(30.0, Light::Whole);
            let said = play(&mut behind, 30.0, 10.0, held, 4.0, 10.0);
            assert!(said.iter().any(|(at, late, _)| !behind.may_show(at - late, *at)), "{held}: some were held back");
            assert!(said.iter().all(|(_, _, verdict)| !matches!(verdict, Verdict::StartAgain { .. })), "{held}");
        }
    }

    /// A start whose first picture comes too late to be put out, from a decoder that doesn't catch
    /// up, is followed by another, asked further ahead, as soon as that is seen.
    #[test]
    fn a_start_that_came_too_late_is_made_again_soon() {
        let mut behind = Behind::new(30.0, Light::NoUnused);
        behind.started_again(Light::NoUnused, Some(LEAD + 1.5));
        let said = play(&mut behind, 30.0, 12.0, 1.5, 0.87, 30.0);
        let (at, _, last) = *said.last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::NoUnused, lead: LEAD + 1.75 });
        assert!(at - 13.5 < WATCH + 0.2, "{at}");
    }

    /// Plays half as fast as the video, every start giving no picture: when each was asked, and how.
    fn starts_that_give_none(behind: &mut Behind, secs: f64) -> Vec<(f64, Light)> {
        let (mut asked, mut n) = (Vec::new(), 0.0);
        while n / 15.0 < secs {
            let now = n / 15.0;
            if let Verdict::StartAgain { light, .. } = behind.picture(n / 30.0, now) {
                asked.push((now, light));
                behind.gave_none(light, now);
            }
            n += 1.0;
        }
        asked
    }

    #[test]
    fn a_start_that_gave_no_picture_is_made_again_later_and_not_lighter() {
        let asked = starts_that_give_none(&mut Behind::new(30.0, Light::Whole), 200.0);
        assert_eq!(asked[0].1, Light::NoUnused);
        assert!(asked[1..].iter().all(|(_, light)| *light == Light::Whole), "{asked:?}");
        let waits: Vec<f64> = asked.windows(2).map(|two| two[1].0 - two[0].0).collect();
        assert!(waits[0] >= AGAIN_AFTER && waits[0] < AGAIN_AFTER + 1.2, "{waits:?}");
        assert!(waits.windows(2).all(|two| two[1] >= two[0] - 0.1), "{waits:?}");
        assert!(waits.iter().all(|wait| *wait <= AGAIN_AFTER_MOST + 1.2) && waits.len() >= 5, "{waits:?}");
    }

    /// Plays a video of 30 a second as the player's thread does, on a decoder that gives `speed`
    /// seconds of pictures a second, a start's first picture `takes` seconds in coming: how late the
    /// latest picture put out was, and the times the last one stood, from when and for how long.
    fn stands(speed: f64, takes: f64, secs: f64) -> (f64, Vec<(f64, f64)>) {
        let picture = 1.0 / 30.0;
        let mut behind = Behind::new(30.0, Light::Whole);
        let (mut due, mut now, mut latest) = (0.0, 0.0f64, 0.0f64);
        let (mut stood, mut since) = (Vec::new(), None);
        // The one being started: how it is decoded, its first picture's time, when that is there.
        let mut starting: Option<(Light, f64, f64)> = None;
        while now < secs {
            if let Some((light, first, there)) = starting {
                // While the last picture stands, the ones before are not waited for.
                now = if since.is_some() { now.max(there).max(first) } else { now };
                if now >= there && now + picture >= first {
                    behind.started_again(light, Some(takes));
                    (due, starting) = (first, None);
                }
            }
            now = now.max(due);
            if behind.may_show(due, now) {
                if !behind.goes_back(due) {
                    latest = latest.max(now - due);
                    behind.put_out(due);
                    stood.extend(since.take().map(|since| (since, now - since)));
                }
            } else {
                since.get_or_insert(now);
            }
            if starting.is_none()
                && let Verdict::StartAgain { light, lead } = behind.picture(due, now)
            {
                starting = Some((light, ((now + lead) * 30.0).ceil() / 30.0, now + takes));
            }
            due += picture;
            now += picture / speed;
        }
        (latest, stood)
    }

    /// Too slow for a video however it is decoded, the 2015 iMac's 0.87 among them: nothing is put
    /// out more than half a second late, no stand lasts much longer than a start does, and the
    /// video moves in between.
    #[test]
    fn a_decoder_too_slow_for_good_stands_no_longer_than_a_start_takes() {
        for speed in [0.3, 0.6, 0.87, 0.95] {
            for takes in [0.5, 1.5, 3.0, 4.8, 7.0] {
                let (latest, stood) = stands(speed, takes, 120.0);
                let what = format!("{speed} of its speed, a start {takes} s: {stood:.1?}");
                assert!(latest <= LATEST, "{latest}: {what}");
                // The first few may come too late, until it is known how long they take.
                assert!(stood.len() >= 3, "{what}");
                let longest = stood.iter().skip(1).map(|(_, stood)| *stood).fold(0.0, f64::max);
                assert!(longest < takes.max(SHORTEST_LEAD) + 0.5 + WATCH, "{longest}: {what}");
            }
        }
    }

    #[test]
    fn nothing_is_started_again_while_let_be() {
        let mut behind = Behind::new(30.0, Light::Whole);
        behind.let_be(0.0);
        let said = play(&mut behind, 30.0, 0.0, 0.0, 0.5, 60.0);
        assert!(said.last().unwrap().0 >= AGAIN_AFTER);
        // Meanwhile, late ones are skipped from about a second on, and one is still shown every 0.2 s.
        let first = said.iter().find(|(_, _, verdict)| *verdict == Verdict::Skip).expect("some are skipped").0;
        assert!((WATCH..WATCH + 0.5).contains(&first), "{first}");
        let shown: Vec<f64> =
            said.iter().filter(|(_, _, verdict)| *verdict == Verdict::Show).map(|(at, _, _)| *at).collect();
        assert!(shown.windows(2).all(|pair| pair[1] - pair[0] < 0.3));
    }

    #[test]
    fn the_lighter_step_asks_ffmpeg_to_skip_the_pictures_nothing_is_made_from() {
        assert!(Light::Whole.arguments().is_empty());
        assert_eq!(Light::NoUnused.arguments(), ["-skip_frame", "noref"]);
        for step in 0..2 {
            assert_eq!(Light::from_step(step).step(), step);
        }
        assert_eq!(Light::NoUnused.lighter(), None);
        assert_eq!(Light::NoUnused.fuller(), Some(Light::Whole));
    }
}
