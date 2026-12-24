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
//! - a picture whose time has wholly passed (the next is due already) is **skipped**, though
//!   one is still shown every [`SHOW_EVERY`], so the screens don't stand while it lasts;
//! - once the pictures have been behind for [`WATCH`], how fast they come says what is wrong.
//!   Coming slower than they play, or hardly faster, the decoder can't keep up: the pictures
//!   are to be **started again, decoded lighter** (the next [`Light`]), from where the clock
//!   will be. Coming fast enough but too far behind to be back within [`BACK_WITHIN`] (they
//!   were held a while), they are to be started again as they are, from where the clock will
//!   be.
//!
//! Where a start of FFmpeg is quick and the processor small (a Room box, [`Behind::early`]), a
//! decoder plainly too slow is not watched for the whole [`WATCH`]: after [`WATCH_EARLY`], if
//! the pictures came at less than [`PLAINLY_SLOW`] of their speed over all of it and are not
//! catching up in its second half, they are started again lighter then, and a start is asked
//! for less far ahead ([`Behind::early`] says how far).
//!
//! The other way: pictures decoded lighter that have all come well before their times for
//! [`ROOM_FOR`] are to be **tried fuller** (one step back), beside the ones shown: the fuller
//! decoder's own speed is measured as it starts, and it takes over only if it gives
//! [`ROOMY`] times what plays. So a computer that was busy once is not left decoding lighter.
//!
//! Not every computer's videos go by it: [`stays_with_sound`] says whose do.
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

/// Whether this computer is taken for a Raspberry Pi: Linux on a 64-bit ARM processor.
pub(crate) const ON_PI: bool = cfg!(all(target_os = "linux", target_arch = "aarch64"));

/// Whether a video's pictures are kept with its sound, by the rule of this module: only on a
/// Raspberry Pi (`on_pi`, [`ON_PI`]) whose display lends its memory for them (`planes_lent`), as a
/// Room box's does. A Pi 5 decodes H.264 on its processor: with a 1080p60 video over a 1080p30
/// one, all four cores were busy and the 60 fps one's pictures were 18 s behind its sound after
/// ten minutes.
///
/// Every other computer, a Room box on an ordinary PC too, shows each picture as it comes, however
/// late, leaves none out and starts FFmpeg for no lateness: by this rule a 2014 Mac mini showed 75
/// to 138 pictures of a 4K60 VP9 video in 20 s, and about 340 without it. This is the only place
/// that decides it.
pub(crate) fn stays_with_sound(on_pi: bool, planes_lent: bool) -> bool {
    on_pi && planes_lent
}

/// How a video is decoded from its start, where one of its kind was last found to need `found`:
/// whole wherever the rule isn't in force (`stays`, [`stays_with_sound`]).
pub(crate) fn light_at_start(stays: bool, found: Light) -> Light {
    if stays { found } else { Light::Whole }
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

/// While the pictures are behind, one is still shown this often: five a second.
const SHOW_EVERY: f64 = 0.2;

/// How long the pictures are watched, behind, before anything is done about it: a second.
/// Shorter, and a moment's hold-up that the decoder would have made good is taken for a
/// decoder that can't keep up.
const WATCH: f64 = 1.0;

/// Pictures coming less than this much faster than they play are not catching up: the decoder
/// can't keep up, or hardly (it needs room to make good the next hold-up).
const KEEPS_UP: f64 = 1.05;

/// How long the pictures are watched, behind, before a decoder plainly too slow is given up
/// on, where that is asked for ([`Behind::early`]): half a second. On a Raspberry Pi 5 the
/// whole [`WATCH`] and [`LEAD`] left the first three seconds of a video it could not decode in
/// time at five pictures a second, up to two seconds late.
const WATCH_EARLY: f64 = 0.5;

/// Pictures that came at less than this of their speed over [`WATCH_EARLY`], and at less than
/// their speed in its second half (a hold-up being made good comes faster than that), are a
/// decoder's that plainly can't keep up.
const PLAINLY_SLOW: f64 = 0.9;

/// The least a start is asked ahead where [`Behind::early`] is told how long a start takes.
const LEAD_LEAST: f64 = 1.0;

/// Pictures that would take longer than this to be back with the clock are started again from
/// where the clock is instead: two seconds.
const BACK_WITHIN: f64 = 2.0;

/// How far ahead of the clock pictures started again are asked to begin, at first: FFmpeg has
/// to start, find the place and decode up to it, beside the decoder still giving pictures (on a
/// 2014 Mac mini a start by itself took 1.5 s). It grows by however late the first picture of
/// a start came.
const LEAD: f64 = 2.0;
const LONGEST_LEAD: f64 = 4.0;

/// Pictures started again as they are (not lighter) are not started again so for this long:
/// a start costs a stand of about the lead, and a second one right after rarely lands better.
const AGAIN_AFTER: f64 = 4.0;

/// Pictures less than this far behind are not started again as they are: the start would cost
/// more than it gains.
const WORTH_A_START: f64 = 0.5;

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
    /// Whether the rule is in force ([`stays_with_sound`]): if not, every picture is shown.
    watches: bool,
    /// One picture's time.
    picture: f64,
    light: Light,
    /// Since when the pictures have been behind without a break, and the time of the picture
    /// that came then.
    since: Option<(f64, f64)>,
    /// When a picture was last shown.
    shown: f64,
    lead: f64,
    /// The next picture is the first of a start.
    first_of_start: bool,
    /// No start as they are before this, and none at all.
    as_they_are_from: f64,
    none_before: f64,
    /// Nothing is started again any more (a start gave no picture): only late pictures skipped.
    off: bool,
    /// Since when every picture has come well before its time.
    roomy_since: Option<f64>,
    /// How long that must last before fuller decoding is tried.
    room_for: f64,
    /// A decoder plainly too slow is given up on after [`WATCH_EARLY`] ([`Behind::early`]).
    early: bool,
    /// The clock and the picture due half way through [`WATCH_EARLY`] of this watch.
    half: Option<(f64, f64)>,
}

impl Behind {
    /// For a video whose pictures are kept with its sound or not (`stays`,
    /// [`stays_with_sound`]).
    pub(crate) fn on(stays: bool, fps: f64, light: Light) -> Behind {
        Behind { watches: stays, ..Behind::new(fps, light) }
    }

    /// For a video of `fps` pictures a second, decoded as `light` so far.
    pub(crate) fn new(fps: f64, light: Light) -> Behind {
        Behind {
            watches: true,
            picture: (1.0 / fps.max(1.0)).max(0.010),
            light,
            since: None,
            shown: f64::NEG_INFINITY,
            lead: LEAD,
            first_of_start: false,
            as_they_are_from: 0.0,
            none_before: 0.0,
            off: false,
            roomy_since: None,
            room_for: ROOM_FOR,
            early: false,
            half: None,
        }
    }

    /// For a computer where FFmpeg starts quickly and has few cores (a Room box): a decoder
    /// plainly too slow is started again lighter after [`WATCH_EARLY`], not [`WATCH`], and a
    /// start is asked for as far ahead as this run's own start took (`start_took` seconds from
    /// FFmpeg being started to its first picture), half as long again and half a second (it
    /// also has to decode up to its place, beside the decoder still giving pictures): no less
    /// than [`LEAD_LEAST`], no more than [`LEAD`]. It still grows by however late a start's
    /// first picture comes.
    pub(crate) fn early(&mut self, start_took: f64) {
        self.early = true;
        self.lead = (start_took * 1.5 + 0.5).clamp(LEAD_LEAST, LEAD);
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
        if !self.watches {
            return Verdict::Show;
        }
        let late = now - due;
        if std::mem::take(&mut self.first_of_start) && late > 0.0 {
            self.lead = (self.lead + late + 0.25).min(LONGEST_LEAD);
        }
        if late < self.picture {
            self.since = None;
            self.half = None;
            self.shown = now;
            if let Some(light) = self.light.fuller()
                && !self.off
                && self.roomy_since.is_some_and(|since| now - since >= self.room_for)
            {
                return Verdict::TryFuller { light, lead: self.lead };
            }
            return Verdict::Show;
        }
        self.roomy_since = None;
        let (since, first_due) = *self.since.get_or_insert((now, due));
        let watched = now - since;
        if self.early && watched < WATCH && !self.off && now >= self.none_before {
            if watched >= WATCH_EARLY / 2.0 && self.half.is_none() {
                self.half = Some((now, due));
            }
            if watched >= WATCH_EARLY
                && let Some((half_at, half_due)) = self.half
                && let Some(light) = self.light.lighter()
                && now > half_at
                && (due - first_due) / watched < PLAINLY_SLOW
                && (due - half_due) / (now - half_at) < 1.0
            {
                return Verdict::StartAgain { light, lead: self.lead };
            }
        }
        if watched >= WATCH && !self.off && now >= self.none_before {
            // How many seconds of pictures came in each second.
            let came = (due - first_due) / watched;
            if came < KEEPS_UP
                && let Some(light) = self.light.lighter()
            {
                return Verdict::StartAgain { light, lead: self.lead };
            }
            let back_in = if came > 1.0 { late / (came - 1.0) } else { f64::INFINITY };
            if back_in > BACK_WITHIN && late >= WORTH_A_START && now >= self.as_they_are_from {
                return Verdict::StartAgain { light: self.light, lead: self.lead };
            }
            // Catching up, or nothing more to be done for now: watched afresh.
            self.since = Some((now, due));
            self.half = None;
        }
        if now - self.shown >= SHOW_EVERY {
            self.shown = now;
            Verdict::Show
        } else {
            Verdict::Skip
        }
    }

    /// The pictures were started again at `now`, as [`Verdict::StartAgain`] said, decoded as
    /// `light`.
    pub(crate) fn started_again(&mut self, light: Light, now: f64) {
        self.light = light;
        self.since = None;
        self.half = None;
        self.roomy_since = None;
        self.first_of_start = true;
        self.as_they_are_from = now + self.lead + AGAIN_AFTER;
    }

    /// What [`Verdict::StartAgain`] said could not be done now (the video is about to end):
    /// nothing is said again for a while.
    pub(crate) fn let_be(&mut self, now: f64) {
        self.since = None;
        self.half = None;
        self.none_before = now + AGAIN_AFTER;
    }

    /// Whether [`Behind::give_up`] was said.
    pub(crate) fn gave_up(&self) -> bool {
        self.off
    }

    /// Pictures started again gave none: nothing is started again any more.
    pub(crate) fn give_up(&mut self) {
        self.off = true;
        self.since = None;
        self.half = None;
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
        behind.started_again(Light::Whole, again);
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
        behind.started_again(Light::Whole, second);
        assert_eq!(behind.light(), Light::Whole);
        // Decoding everything gives only 0.9 s of pictures a second from then on: they fall
        // behind, late ones are skipped, and within two seconds they are to be started again
        // lighter.
        let said = play(&mut behind, fps, second + 1.0 / fps, 0.0, 0.9, 30.0);
        let (back, late, last) = *said.last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::NoUnused, lead: LEAD });
        assert!(back - second < 2.0 && late < 0.3, "{back} {late}");
        assert!(said.iter().all(|(_, _, verdict)| !matches!(verdict, Verdict::TryFuller { .. })));
        behind.started_again(Light::NoUnused, back);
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

    #[test]
    fn a_decoder_that_cant_keep_up_is_asked_to_decode_lighter_within_about_a_second() {
        // The 2014 mini's 4K HEVC: 0.92 of its speed.
        let mut behind = Behind::new(30.0, Light::Whole);
        let said = play(&mut behind, 30.0, 0.0, 0.0, 0.92, 60.0);
        let (at, late, last) = *said.last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::NoUnused, lead: LEAD });
        // Behind by a picture's time after 0.4 s, watched for a second: said by 1.5 s, the
        // pictures no more than 0.15 s behind by then.
        assert!(at < 1.6 && late < 0.15, "said at {at:.2} s, {late:.3} s behind");
        // Until then every picture not a whole picture's time late was shown, and of the late
        // ones, one every 0.2 s.
        let shown: Vec<f64> =
            said.iter().filter(|(_, _, verdict)| *verdict == Verdict::Show).map(|(at, _, _)| *at).collect();
        assert!(shown.windows(2).all(|pair| pair[1] - pair[0] < 0.25), "the screens never stood");
        assert!(said.iter().any(|(_, _, verdict)| *verdict == Verdict::Skip));
    }

    /// An ordinary computer never goes by the rule: a decoder at half a video's speed has every
    /// picture shown, however late, nothing started again and nothing decoded lighter, whatever
    /// the file beside the log says of the kind.
    #[test]
    fn an_ordinary_computer_shows_every_picture_however_late() {
        // Nor does a Room box on an ordinary PC, or a Pi whose display lends nothing.
        for (on_pi, planes_lent) in [(false, false), (false, true), (true, false)] {
            assert!(!stays_with_sound(on_pi, planes_lent), "a Pi: {on_pi}, lent: {planes_lent}");
        }
        for (fps, speed) in [(60.0, 0.5), (30.0, 0.92), (24.0, 0.1)] {
            let mut behind = Behind::on(false, fps, light_at_start(false, Light::NoUnused));
            assert_eq!(behind.light(), Light::Whole);
            let said = play(&mut behind, fps, 0.0, 0.0, speed, 60.0);
            assert!(said.last().unwrap().1 > 3.0, "far behind by the end: {said:?}");
            assert!(said.iter().all(|(_, _, verdict)| *verdict == Verdict::Show), "{fps} a second at {speed}");
        }
        // Nor is anything tried there when pictures come early.
        let mut behind = Behind::on(false, 30.0, Light::NoUnused);
        assert_eq!(roomy_until_tried(&mut behind, 30.0, 0.0, 60.0, 0.030), None);
    }

    /// Where a display lends its memory (a Raspberry Pi as a Room box) the pictures stay with
    /// their sound: the same decoder is started again lighter, and a kind found to need that is
    /// decoded so from its start.
    #[test]
    fn a_pi_whose_display_lends_its_memory_keeps_pictures_with_their_sound() {
        let stays = stays_with_sound(true, true);
        assert!(stays);
        assert_eq!(light_at_start(stays, Light::NoUnused), Light::NoUnused);
        let mut behind = Behind::on(stays, 60.0, light_at_start(stays, Light::Whole));
        let (_, late, last) = *play(&mut behind, 60.0, 0.0, 0.0, 0.5, 60.0).last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::NoUnused, lead: LEAD });
        assert!(late < 1.5, "{late}");
    }

    /// On a Room box ([`Behind::early`]): a decoder at 0.7 of the video's speed (a Raspberry Pi
    /// 5's, with an NDI output to feed) is asked to decode lighter after half a second's
    /// watching, to start as far ahead as a start takes there; one that can hardly keep up is
    /// still watched for the whole second; a hold-up being made good is left alone; and without
    /// the asking nothing changes.
    #[test]
    fn a_decoder_plainly_too_slow_is_given_up_on_after_half_a_second_where_asked() {
        let mut behind = Behind::new(60.0, Light::Whole);
        behind.early(0.25);
        let said = play(&mut behind, 60.0, 0.0, 0.0, 0.7, 60.0);
        let (at, late, last) = *said.last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::NoUnused, lead: LEAD_LEAST });
        // Behind by a picture's time after 0.04 s, watched for half a second.
        assert!(at < 0.62 && late < 0.2, "said at {at:.2} s, {late:.3} s behind");
        // The same decoder without the asking: after the whole second, two seconds ahead.
        let mut behind = Behind::new(60.0, Light::Whole);
        let said = play(&mut behind, 60.0, 0.0, 0.0, 0.7, 60.0);
        let (at, _, last) = *said.last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::NoUnused, lead: LEAD });
        assert!((1.0..1.2).contains(&at), "{at}");
        // Hardly slower than the video (0.95): not plain in half a second, said after the whole.
        let mut behind = Behind::new(60.0, Light::Whole);
        behind.early(0.25);
        let said = play(&mut behind, 60.0, 0.0, 0.0, 0.95, 60.0);
        let (at, _, last) = *said.last().unwrap();
        assert!(matches!(last, Verdict::StartAgain { light: Light::NoUnused, .. }), "{last:?}");
        assert!(at > 1.2, "{at}");
        // A little behind, then nothing for 0.3 s, then decoding at twice the speed: slow over
        // the half second, but catching up in its second half. Left alone, and back with the
        // clock before the whole second is over.
        let mut behind = Behind::new(60.0, Light::Whole);
        behind.early(0.25);
        assert_eq!(behind.picture(9.95, 10.0), Verdict::Show);
        let (mut back, mut k) = (None, 0.0);
        while back.is_none() {
            let (due, now) = (9.95 + (k + 1.0) / 60.0, 10.3 + k / 120.0);
            let verdict = behind.picture(due, now);
            assert!(!matches!(verdict, Verdict::StartAgain { .. }), "at {now:.3}: {verdict:?}");
            if now - due < 1.0 / 60.0 {
                back = Some(now);
            }
            k += 1.0;
        }
        assert!(back.is_some_and(|back| back > 10.5 && back < 10.7), "{back:?}");
        // A start that takes long is asked no nearer than it takes, and never further than
        // before.
        for (took, lead) in [(0.0, LEAD_LEAST), (0.25, LEAD_LEAST), (0.6, 1.4), (1.5, LEAD), (9.0, LEAD)] {
            let mut behind = Behind::new(60.0, Light::Whole);
            behind.early(took);
            assert!((behind.lead() - lead).abs() < 1e-9, "{took}: {}", behind.lead());
        }
        // Nothing lighter left: the early look says nothing, the second's watch goes on as before.
        let mut behind = Behind::new(60.0, Light::NoUnused);
        behind.early(0.25);
        let said = play(&mut behind, 60.0, 0.0, 0.0, 0.7, 60.0);
        assert!(said.last().unwrap().0 >= 1.0);
    }

    #[test]
    fn pictures_are_decoded_lighter_once_and_then_started_again_as_they_are() {
        let mut behind = Behind::new(30.0, Light::Whole);
        let said = play(&mut behind, 30.0, 0.0, 0.0, 0.9, 60.0);
        let (started, _, last) = *said.last().unwrap();
        assert!(matches!(last, Verdict::StartAgain { light: Light::NoUnused, .. }), "{last:?}");
        behind.started_again(Light::NoUnused, started);
        assert_eq!(behind.light(), Light::NoUnused);
        // Nothing lighter is left: it is started again as it is, from where the clock is, but
        // not again and again.
        let said = play(&mut behind, 30.0, started + 1.0, 0.0, 0.9, 60.0);
        let (at, _, last) = *said.last().unwrap();
        assert!(matches!(last, Verdict::StartAgain { light: Light::NoUnused, .. }), "{last:?}");
        assert!(at - started >= AGAIN_AFTER, "not before {AGAIN_AFTER} s after the start before");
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
        // The late ones were skipped but for one in each 0.2 s; the rest all shown.
        assert!(late.iter().filter(|(_, _, verdict)| *verdict == Verdict::Show).count() <= 3);
        assert!(said.iter().filter(|(_, late, _)| *late < 1.0 / 30.0).all(|(_, _, verdict)| *verdict == Verdict::Show));
    }

    #[test]
    fn pictures_far_behind_a_decoder_that_keeps_up_are_started_again_where_the_clock_is() {
        // Five seconds behind, at 1.2 times the speed: 25 s to be back. Started again as it is.
        let mut behind = Behind::new(30.0, Light::Whole);
        let said = play(&mut behind, 30.0, 10.0, 5.0, 1.2, 30.0);
        let (at, _, last) = *said.last().unwrap();
        assert_eq!(last, Verdict::StartAgain { light: Light::Whole, lead: LEAD });
        assert!(at < 16.2, "after a second's watching: {at}");
        behind.started_again(Light::Whole, at);
        // Its first picture comes 0.6 s late: the next start is asked that much further ahead.
        let said = play(&mut behind, 30.0, at + LEAD, 0.6, 1.2, 1.0);
        assert!(!said.is_empty());
        behind.let_be(at + 2.0);
        let said = play(&mut behind, 30.0, at + 10.0, 5.0, 1.2, 30.0);
        let Verdict::StartAgain { lead, .. } = said.last().unwrap().2 else { panic!("{said:?}") };
        assert!((lead - (LEAD + 0.6 + 0.25)).abs() < 1e-9, "{lead}");
    }

    #[test]
    fn nothing_is_started_again_once_a_start_gave_no_picture_or_while_let_be() {
        let mut behind = Behind::new(30.0, Light::Whole);
        behind.give_up();
        let said = play(&mut behind, 30.0, 0.0, 0.0, 0.5, 20.0);
        assert!(said.iter().all(|(_, _, verdict)| !matches!(verdict, Verdict::StartAgain { .. })));
        assert!(said.iter().any(|(_, _, verdict)| *verdict == Verdict::Skip));
        let mut behind = Behind::new(30.0, Light::Whole);
        behind.let_be(0.0);
        let said = play(&mut behind, 30.0, 0.0, 0.0, 0.5, 60.0);
        assert!(said.last().unwrap().0 >= AGAIN_AFTER);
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
