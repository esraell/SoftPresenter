//! The decisions, apart from the hardware: which mode a display is driven at, which pixel
//! format a plane is given, and what a step of a fade is in plane alphas. Plain functions, so
//! they are tested on every system.

use std::collections::VecDeque;
use std::time::Duration;

/// A mode a display offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModeFacts {
    pub w: u32,
    pub h: u32,
    /// Refreshes a second, rounded as the kernel gives it.
    pub refresh: u32,
    /// The mode the display says it is made for.
    pub preferred: bool,
    pub interlaced: bool,
    /// The pixel clock in kHz, and the pixels of a whole line and the lines of a whole picture,
    /// blanking included: what the exact rate is worked out from ([`ModeFacts::millihertz`]).
    /// 1080p23.976 is 74176 kHz and 1080p24 is 74250, both 2750 x 1125.
    pub clock: u32,
    pub htotal: u32,
    pub vtotal: u32,
}

impl ModeFacts {
    /// Refreshes in a thousand seconds, from the pixel clock: 23976 for 1080p23.976 and 24000
    /// for 1080p24, which the kernel's rounded figure calls 24 both. From that rounded figure
    /// where the clock is not known.
    pub fn millihertz(&self) -> u32 {
        let pixels = u64::from(self.htotal) * u64::from(self.vtotal);
        if self.clock == 0 || pixels == 0 {
            return self.refresh * 1000;
        }
        ((u64::from(self.clock) * 1_000_000 + pixels / 2) / pixels) as u32
    }

    /// How long the blanking between two pictures lasts, in microseconds: 667 at 1080p60, 1668
    /// at 1080p23.976.
    pub fn blank_us(&self) -> i64 {
        let lines = i64::from(self.vtotal.saturating_sub(self.h));
        match self.clock {
            0 => 0,
            clock => lines * i64::from(self.htotal) * 1000 / i64::from(clock),
        }
    }

    /// How long one refresh lasts, in microseconds.
    pub fn period_us(&self) -> i64 {
        match self.millihertz() {
            0 => 16_667,
            millihertz => (1_000_000_000 + i64::from(millihertz) / 2) / i64::from(millihertz),
        }
    }
}

/// The format an output is driven at, as its screen's settings say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// Nothing chosen: 1920 x 1080 at 60 where the display offers it, else the mode it says it
    /// is made for, as before there was a choice.
    #[default]
    Usual,
    /// The mode the device says it is made for.
    Auto,
    /// A chosen size and exact rate (refreshes in a thousand seconds), never interlaced.
    Chosen { w: u32, h: u32, millihertz: u32 },
}

impl Format {
    /// A format by its name: "auto", or lines, "p" and a rate, as capture cards' formats are
    /// named ("1080p23.98", "1080p24", "1080p59.94", "720p60", "2160p30"). A rate with a
    /// fraction is the television one just under the whole number (24000/1001 for "23.98" or
    /// "23.976"). `None` for anything else.
    pub fn parse(name: &str) -> Option<Format> {
        let name = name.trim().to_ascii_lowercase();
        if name == "auto" {
            return Some(Format::Auto);
        }
        let (lines, rate) = name.split_once('p')?;
        let (w, h) = match lines {
            "720" => (1280, 720),
            "1080" => (1920, 1080),
            "2160" => (3840, 2160),
            _ => return None,
        };
        let millihertz = if let Ok(whole) = rate.parse::<u32>() {
            whole.checked_mul(1000).filter(|rate| (1000..=240_000).contains(rate))?
        } else {
            let said: f64 = rate.parse().ok().filter(|said: &f64| (1.0..=240.0).contains(said))?;
            // The whole rate it is just under, and that rate over 1.001.
            let whole = (said * 1.001).round();
            let exact = whole * 1000.0 / 1.001;
            if (exact / 1000.0 - said).abs() > 0.02 {
                return None;
            }
            exact.round() as u32
        };
        Some(Format::Chosen { w, h, millihertz })
    }

    /// Its name, as [`Format::parse`] reads it; `None` for nothing chosen.
    pub fn name(&self) -> Option<String> {
        match *self {
            Format::Usual => None,
            Format::Auto => Some("auto".to_owned()),
            Format::Chosen { h, millihertz, .. } => Some(format!("{h}p{}", rate_words(millihertz))),
        }
    }
}

/// A rate as formats are named by: "60", "59.94", "23.98".
fn rate_words(millihertz: u32) -> String {
    if millihertz.is_multiple_of(1000) {
        (millihertz / 1000).to_string()
    } else {
        format!("{:.2}", f64::from(millihertz) / 1000.0)
    }
}

/// How far a mode's exact rate may lie from a chosen one, in refreshes in a thousand seconds:
/// what rounding leaves. (23.976 and 24 are 24 apart.)
const RATE_NEAR: u32 = 3;

/// Which of a display's modes it is driven at, and whether that is what was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChosenMode {
    pub at: usize,
    /// False when a chosen format is not among the display's modes, and the usual one was
    /// taken in its place.
    pub as_asked: bool,
}

/// Which of a display's modes it is driven at.
/// - Nothing chosen: 1920 x 1080 at 60 when it offers that (a slide is painted on the processor
///   at the mode's size, and one at 4K is four times the work and the memory, which a Pi has
///   for neither), else the mode it says it is made for, else its first.
/// - Auto: the mode it says it is made for, else its first.
/// - A chosen format: the mode of that size whose exact rate, from its pixel clock, is the
///   chosen one; the usual one when it offers none, which is then said.
///
/// Never an interlaced one while another is offered.
pub fn choose_mode(modes: &[ModeFacts], format: Format) -> Option<ChosenMode> {
    let find = |wanted: &dyn Fn(&ModeFacts) -> bool| modes.iter().position(|mode| !mode.interlaced && wanted(mode));
    let own =
        || find(&|mode| mode.preferred).or_else(|| find(&|_| true)).or(if modes.is_empty() { None } else { Some(0) });
    let usual = || {
        find(&|mode| (mode.w, mode.h, mode.refresh) == (1920, 1080, 60) && mode.millihertz() == 60_000)
            .or_else(|| find(&|mode| (mode.w, mode.h, mode.refresh) == (1920, 1080, 60)))
            .or_else(own)
    };
    match format {
        Format::Usual => usual().map(|at| ChosenMode { at, as_asked: true }),
        Format::Auto => own().map(|at| ChosenMode { at, as_asked: true }),
        Format::Chosen { w, h, millihertz } => {
            match find(&|mode| (mode.w, mode.h) == (w, h) && mode.millihertz().abs_diff(millihertz) <= RATE_NEAR) {
                Some(at) => Some(ChosenMode { at, as_asked: true }),
                None => usual().map(|at| ChosenMode { at, as_asked: false }),
            }
        }
    }
}

/// How soon a display is looked at again once a screen on it was let go (it is free once the
/// screens' thread has let it go), and after each of the first few times it could not be taken.
pub const LOOK_SOON: Duration = Duration::from_millis(300);
/// How many of those looks come one after another, and how often it is looked at after them.
const LOOKS_SOON: u32 = 5;
const LOOK_LATER: Duration = Duration::from_secs(2);

/// The displays that could not be taken for a screen, and how often in a row. Nothing else looks
/// at them again: the kernel only says when a display comes or goes.
#[derive(Debug, Default)]
pub struct NotTaken(Vec<Refusals>);

#[derive(Debug, Default)]
struct Refusals {
    display: String,
    times: u32,
    said: bool,
}

impl NotTaken {
    /// A display could not be taken: how long until it is tried again, and whether to say so
    /// now, once. `busy`: what drove it before still holds it, as is usual for a moment; that is
    /// worth saying only if it lasts.
    pub fn again(&mut self, display: &str, busy: bool) -> (Duration, bool) {
        let at = self.0.iter().position(|had| had.display == display).unwrap_or_else(|| {
            self.0.push(Refusals { display: display.to_owned(), ..Refusals::default() });
            self.0.len() - 1
        });
        let had = &mut self.0[at];
        had.times = had.times.saturating_add(1);
        let soon = had.times <= LOOKS_SOON;
        let say = !had.said && (!busy || !soon);
        had.said |= say;
        (if soon { LOOK_SOON } else { LOOK_LATER }, say)
    }

    /// A display was taken: the next trouble with it is a new one. How often it could not be
    /// taken before.
    pub fn taken(&mut self, display: &str) -> u32 {
        let times = self.0.iter().find(|had| had.display == display).map_or(0, |had| had.times);
        self.0.retain(|had| had.display != display);
        times
    }

    /// The displays there now: one that has gone is counted afresh when it comes back.
    pub fn only(&mut self, there: &[&str]) {
        self.0.retain(|had| there.contains(&had.display.as_str()));
    }
}

/// How many planes each output of a fill and its key is given, of the three a screen uses
/// (the picture's, one between, one above), from what was measured with both outputs lit
/// (18 Dec 2026): a Raspberry Pi 5 delivers three and three at 1080p60; a Raspberry Pi 4
/// delivers three and three up to 1080p30 (a pixel clock of 74.25 MHz), and above that takes
/// them but misses refreshes, so each output is given one there, and a fade is painted.
pub fn pair_planes(pi4: bool, clock_khz: u32) -> usize {
    if pi4 && clock_khz > 74_250 { 1 } else { 3 }
}

/// Whether a slide may be shown on two planes over a video's ([`crate::Screen::shows_apart`]), or an object
/// that moves on one of its own ([`shows_moved`]): up to three planes of the display's whole size, two of
/// them see-through. Measured on a Raspberry Pi 4 at 1080p60 (29 Dec 2026, a pixel clock of 148.5 MHz) and
/// not above, where the steps are mixed or painted, as before: planes it takes and can't deliver show only
/// as missed refreshes ([`pair_planes`]), never as a refusal.
pub fn slides_apart(pi4: bool, clock_khz: u32) -> bool {
    !pi4 || clock_khz <= 148_500
}

/// Whether an object that moves can be shown on a plane of its own ([`crate::Screen::shows_moved`]), with a
/// picture `above` it or over a video: `measured` is [`slides_apart`], and `between` whether a plane between
/// two others takes a slide. (No display is asked for both.)
pub fn shows_moved(above: bool, over_video: bool, measured: bool, between: bool) -> bool {
    measured
        && match (above, over_video) {
            (true, true) => false,
            (false, false) => true,
            _ => between,
        }
}

/// A picture's mirror for a key: every pixel white at the picture's own alpha, colours
/// multiplied by it as the picture's are, so all four bytes are the alpha. Shown on the same
/// plane of the key's output, read the same way (with or without its pixels' alphas) at the
/// same plane alpha, the display hardware works out for the key exactly what it works out for
/// the fill's alpha. `from` has rows `from_pitch` bytes apart and `into` rows `pitch` apart,
/// both of `w` pixels of four bytes with the alpha last. Nothing is written when either is too
/// small.
pub fn mirror_rows(from: &[u8], from_pitch: usize, into: &mut [u8], w: usize, h: usize, pitch: usize) {
    let row = w * 4;
    let fits = |len: usize, pitch: usize| pitch >= row && len >= pitch * h.saturating_sub(1) + row;
    if row == 0 || h == 0 || !fits(from.len(), from_pitch) || !fits(into.len(), pitch) {
        return;
    }
    for (source, dest) in from.chunks(from_pitch).zip(into.chunks_mut(pitch)).take(h) {
        for (source, dest) in source[..row].as_chunks::<4>().0.iter().zip(dest[..row].as_chunks_mut::<4>().0) {
            *dest = [source[3]; 4];
        }
    }
}

/// The key's mirror of a step mixed of two slides ([`mix_rows`], with the same `mix`), from the
/// two slides themselves. A mirror's colours are what the key shows of the picture and its
/// alpha is how much it hides of the plane below, as the fill's alpha is; so the colours are
/// the two slides' alphas in the shares of the mix's colours, and the alpha is the mixed
/// picture's own alpha. Where the mix's two sets of shares are the same these are one number,
/// the mixed picture's alpha four times ([`mirror_rows`] of the mix). Where they differ (a
/// video that comes or goes on a see-through screen, [`video_comes`] and [`video_goes`]) the
/// key is right only so: the fill's alpha there says how much of the video's plane is hidden,
/// not how solid the picture is.
///
/// `from` and `to` are rows of four bytes a pixel with no padding, `into` rows `pitch` bytes
/// apart. Nothing is written when anything is too small.
pub fn mirror_mix_rows(from: &[u8], to: &[u8], into: &mut [u8], w: usize, h: usize, pitch: usize, mix: Mix) {
    let row = w * 4;
    let fits = |picture: &[u8]| picture.len() >= row * h;
    if row == 0 || h == 0 || pitch < row || !fits(from) || !fits(to) || into.len() < pitch * (h - 1) + row {
        return;
    }
    let share = |from: u8, to: u8, shares: [u32; 2]| {
        ((u32::from(from) * shares[0] + u32::from(to) * shares[1] + 32768) >> 16).min(255) as u8
    };
    for ((from, to), into) in from.chunks_exact(row).zip(to.chunks_exact(row)).zip(into.chunks_mut(pitch)).take(h) {
        let pixels = from.as_chunks::<4>().0.iter().zip(to.as_chunks::<4>().0).zip(into[..row].as_chunks_mut::<4>().0);
        for ((from, to), into) in pixels {
            let shown = share(from[3], to[3], mix.colour);
            *into = [shown, shown, shown, share(from[3], to[3], mix.alpha)];
        }
    }
}

/// Multiplies each pixel's colours by its alpha, in place (four bytes a pixel, the alpha
/// last): a picture read back from the GPU with its colours as they are, made what a plane
/// shows over black.
pub fn premultiply(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == 255 {
            continue;
        }
        for value in &mut pixel[..3] {
            *value = ((u32::from(*value) * alpha + 127) / 255) as u8;
        }
    }
}

/// How far the key's refreshes are from the fill's, in microseconds: the key's stamp less the
/// fill's, less the whole refreshes between them, so from half a refresh before to half after.
pub fn phase_us(fill_us: i64, key_us: i64, period_us: i64) -> i64 {
    let period = period_us.max(1);
    (key_us - fill_us + period / 2).rem_euclid(period) - period / 2
}

/// How many whole refreshes apart two flips of one commit were: 0 when the fill and the key
/// took it at the same refresh (their stamps differ by the phase alone).
pub fn frames_apart(fill_us: i64, key_us: i64, period_us: i64) -> i64 {
    let period = period_us.max(1);
    (key_us - fill_us + period / 2).div_euclid(period)
}

/// The key's refreshes count as in step with the fill's within this many microseconds. A
/// Raspberry Pi 5 that starts on time lands within about 170 of where it is aimed.
pub const PHASE_NEAR_US: i64 = 200;

/// How many times the key's output is lit again to bring its refreshes into step.
pub const PHASE_TRIES: usize = 10;

/// How long after one of the fill's refreshes the key's output is lit next, when lighting it
/// `delay_us` after one left its refreshes `phase_us` after the fill's: the phase follows the
/// delay one for one (measured), so the phase is taken off the delay, within one refresh.
pub fn steer_delay_us(delay_us: i64, phase_us: i64, period_us: i64) -> i64 {
    (delay_us - phase_us).rem_euclid(period_us.max(1))
}

/// How long after one of the fill's refreshes the key's output is lit next, from the tries so
/// far (each: the delay it was lit after, and the phase that left); the first is lit at once.
///
/// An output starts a set time after it is lit, or later: measured on a Raspberry Pi 5, at
/// 1080p60 every try starts within 0.2 ms of the others, and at 1080p23.976 about half do and
/// the rest one to four milliseconds late (its clock takes longer to settle, some times). So
/// each try says where a delay of nothing would have landed, the earliest of those is where
/// the output starts when nothing holds it up, and the next try is aimed by that one: it
/// lands in step unless it is held up, and is then tried again.
pub fn steer_next_us(tries: &[(i64, i64)], period_us: i64) -> i64 {
    let period = period_us.max(1);
    let Some(&(first_delay, first_phase)) = tries.first() else { return 0 };
    let first = first_phase - first_delay;
    // Each try's landing with no delay, as far after the first one's (within half a refresh).
    let earliest = tries
        .iter()
        .map(|&(delay, phase)| (phase - delay - first + period / 2).rem_euclid(period) - period / 2)
        .min()
        .unwrap_or(0);
    (-(first + earliest)).rem_euclid(period)
}

/// How near one of the fill's or the key's refreshes a commit for both is not made, in
/// microseconds before it: the kernel hands each output its part one after the other, and a
/// refresh of one that falls between the two would show the fill and the key a picture apart.
pub const PAIR_GUARD_US: i64 = 1500;

/// How long a commit for a fill and its key waits, in microseconds, so that both outputs take
/// it at the same refresh: nothing when it is clear of both outputs' refreshes, else until it
/// is. `since_fill_us` is how long ago the kernel says the fill's last refresh was, and
/// `phase_us` the key's refreshes after the fill's.
///
/// Clear of a refresh is more than [`PAIR_GUARD_US`] and one blanking (`blank_us`) before it,
/// and more than one blanking after: the kernel's time for a refresh is at times that of the
/// blanking's other end (measured on a Raspberry Pi 5 at 1080p23.976: 1668 µs off, and one
/// commit in 1809 went out a refresh apart with a guard that trusted it).
pub fn pair_wait_us(since_fill_us: i64, phase_us: i64, period_us: i64, blank_us: i64) -> i64 {
    let period = period_us.max(1);
    let (before, after) = (PAIR_GUARD_US + blank_us, blank_us + 200);
    // How long until an output whose last refresh was `since` ago is clear of its refreshes.
    let until_clear = |since: i64| {
        let since = since.rem_euclid(period);
        let next = period - since;
        if next <= before {
            next + after
        } else if since < after {
            after - since
        } else {
            0
        }
    };
    // (Outputs not in step at all may never both be clear: then the wait is one refresh.)
    let mut wait = 0;
    for _ in 0..4 {
        let more = until_clear(since_fill_us + wait).max(until_clear(since_fill_us - phase_us + wait));
        if more == 0 {
            break;
        }
        wait += more;
    }
    wait.min(period)
}

/// How long from now, in microseconds, until a look asked for now is on the display: at its
/// next refresh, or, while a commit is on its way there (`in_flight`), at the one after, since
/// a commit is not made before the one before it has reached the display.
/// `since_refresh_us` is how long ago the display's last refresh was. What a fade's step is
/// worked out for, so that each refresh shows the fade where its clock is then.
pub fn lands_in_us(since_refresh_us: i64, period_us: i64, in_flight: bool) -> i64 {
    let period = period_us.max(1);
    let next = period - since_refresh_us.rem_euclid(period);
    if in_flight { next + period } else { next }
}

/// How long a commit is waited for to reach the display before it is given up, for a display
/// of this refresh: six refreshes, and a tenth of a second at least.
pub fn flip_wait(period: std::time::Duration) -> std::time::Duration {
    (period * 6).max(std::time::Duration::from_millis(100))
}

/// A pixel format's four-letter code, as DRM numbers it.
pub const fn fourcc(code: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*code)
}

/// The painter's own bytes (red, green, blue, then a byte not looked at).
pub const XBGR8888: u32 = fourcc(b"XB24");
/// Blue, green, red, then a byte not looked at: what every driver takes.
pub const XRGB8888: u32 = fourcc(b"XR24");

/// How a whole picture's pixels (red, green, blue, alpha in memory) go into a plane's buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WholeFormat {
    pub fourcc: u32,
    /// Red and blue change places on the way in.
    pub swap: bool,
}

/// The format a whole picture is given to a plane in, of those the plane takes: the painter's
/// own byte order where it can be had (one plain copy), else the one every driver takes, with
/// red and blue swapped during that copy. `None` when the plane takes neither.
pub fn whole_format(offered: &[u32]) -> Option<WholeFormat> {
    if offered.contains(&XBGR8888) {
        Some(WholeFormat { fourcc: XBGR8888, swap: false })
    } else if offered.contains(&XRGB8888) {
        Some(WholeFormat { fourcc: XRGB8888, swap: true })
    } else {
        None
    }
}

/// Copies a picture's rows (`w` pixels of four bytes, no padding) into a buffer whose rows
/// are `pitch` bytes apart, swapping red and blue when the buffer's format asks for it.
/// Nothing is copied when either is too small for the picture.
pub fn copy_rows(from: &[u8], into: &mut [u8], w: usize, h: usize, pitch: usize, swap: bool) {
    let row = w * 4;
    if row == 0 || pitch < row || from.len() < row * h || into.len() < pitch * h.saturating_sub(1) + row {
        return;
    }
    if !swap && pitch == row {
        into[..row * h].copy_from_slice(&from[..row * h]);
        return;
    }
    for (source, dest) in from.chunks_exact(row).zip(into.chunks_mut(pitch)).take(h) {
        let dest = &mut dest[..row];
        if swap {
            for (source, dest) in source.as_chunks::<4>().0.iter().zip(dest.as_chunks_mut::<4>().0) {
                *dest = [source[2], source[1], source[0], source[3]];
            }
        } else {
            dest.copy_from_slice(source);
        }
    }
}

/// A plane's alpha as DRM counts it: 0 is clear, this is solid.
pub const SOLID: u16 = u16::MAX;

/// A step of a fade between two whole pictures as the alphas of two planes over black: the
/// picture it starts from on the lower plane, the one it goes to on the upper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alphas {
    pub from: u16,
    pub to: u16,
}

/// The plane alphas that show `from_weight * from + to_weight * to` (each colour value, as
/// the app's own blend works it out: `sp_render::Weights`), or `None` when two planes over
/// black can't show that sum: something is added to it (a fade through white), or it is
/// brighter than either picture.
///
/// The hardware shows `to * a_to + (1 - a_to) * (from * a_from)`, so `a_to` is the upper
/// picture's weight and `a_from` the lower's, divided by what the upper leaves of it.
pub fn alphas(from_weight: f32, to_weight: f32, plus: [f32; 3]) -> Option<Alphas> {
    if plus != [0.0; 3] || !(0.0..=1.0).contains(&from_weight) || !(0.0..=1.0).contains(&to_weight) {
        return None;
    }
    let left = 1.0 - to_weight;
    let from = if left <= 0.0 {
        // The upper picture covers the lower whole: nothing of the lower may be asked for.
        if from_weight > 0.0 {
            return None;
        }
        0.0
    } else {
        from_weight / left
    };
    // (A rounding's worth over one is one.)
    if from > 1.0 + 1e-4 {
        return None;
    }
    let step = |share: f32| (share.clamp(0.0, 1.0) * f32::from(SOLID)).round() as u16;
    Some(Alphas { from: step(from), to: step(to_weight) })
}

/// The painter's own bytes with the fourth as each pixel's alpha, and the other order.
pub const ABGR8888: u32 = fourcc(b"AB24");
pub const ARGB8888: u32 = fourcc(b"AR24");
/// A video's picture as FFmpeg writes it here: a plane of brightness, then one of the two
/// colour values in turn, a pair for every four pixels.
pub const NV12: u32 = fourcc(b"NV12");
/// A video's picture in three planes: its brightness, then each of its two colour values by
/// itself, a byte for every square of four pixels (as FFmpeg's own decoders give it).
pub const YUV420: u32 = fourcc(b"YU12");

/// Whether a card whose planes take these formats (one list a plane) shows a video's picture
/// in three planes wherever it shows one in two: a video may be put on any of them (the lower
/// plane, the one between, another display's), so every plane that takes [`NV12`] must take
/// [`YUV420`], and one must.
pub fn all_show_three_planes<'a>(planes: impl Iterator<Item = &'a [u32]>) -> bool {
    let mut any = false;
    for formats in planes.filter(|formats| formats.contains(&NV12)) {
        if !formats.contains(&YUV420) {
            return false;
        }
        any = true;
    }
    any
}

/// The format of the same bytes as `whole` with the fourth taken as each pixel's alpha.
pub fn with_alpha(whole: WholeFormat) -> u32 {
    if whole.swap { ARGB8888 } else { ABGR8888 }
}

/// How a video is fitted to the slide's place on a screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Covers the place, cut where it is too wide or too tall.
    Fill,
    /// Whole inside the place.
    Fit,
    /// Pulled to the place's shape.
    Stretch,
}

/// The part of a picture a plane shows, and where on the display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    /// Left, top, width and height in the picture, in 65536ths of a pixel.
    pub source: [u32; 4],
    /// Left, top, width and height on the display, in pixels.
    pub onto: [u32; 4],
}

/// Where a video of a size is shown in `area` (left, top, width, height on the display): the
/// same place the painter draws it (`sp_render`'s `draw_fitted`), with the display's edges
/// on whole pixels. `None` for a video or a place with no size.
pub fn place(video: (u32, u32), fit: Fit, area: [u32; 4]) -> Option<Placed> {
    let [left, top, wide, tall] = area;
    if video.0 == 0 || video.1 == 0 || wide == 0 || tall == 0 {
        return None;
    }
    let (video_w, video_h, wide_f, tall_f) = (f64::from(video.0), f64::from(video.1), f64::from(wide), f64::from(tall));
    let (scale_x, scale_y) = match fit {
        Fit::Fill => {
            let cover = (wide_f / video_w).max(tall_f / video_h);
            (cover, cover)
        }
        Fit::Fit => {
            let inside = (wide_f / video_w).min(tall_f / video_h);
            (inside, inside)
        }
        Fit::Stretch => (wide_f / video_w, tall_f / video_h),
    };
    // One side at a time: (the part of the video, where it starts on the display, how long).
    let side = |video: f64, scale: f64, from: u32, length: u32| {
        let drawn = video * scale;
        let fixed = |pixels: f64| (pixels * 65536.0).round() as u32;
        if drawn >= f64::from(length) {
            // It covers the place: the middle of it that fits is shown.
            let part = f64::from(length) / scale;
            ((fixed((video - part) / 2.0), fixed(part)), from, length)
        } else {
            let shown = (drawn.round() as u32).clamp(1, length);
            ((0, fixed(video)), from + (length - shown) / 2, shown)
        }
    };
    let ((source_x, source_w), x, w) = side(video_w, scale_x, left, wide);
    let ((source_y, source_h), y, h) = side(video_h, scale_y, top, tall);
    Some(Placed { source: [source_x, source_y, source_w, source_h], onto: [x, y, w, h] })
}

/// Where a video of a size is shown when it is drawn over `onto` (left, top, width, height,
/// which may hang over the display's edges), pulled to it: the part of it on the display, with
/// the display's edges on whole pixels. `None` for a video or a place with no size, or a place
/// beside the display.
pub fn place_over(video: (u32, u32), onto: [f64; 4], display: (u32, u32)) -> Option<Placed> {
    // One side at a time, as in [`place`].
    let side = |video: u32, from: f64, length: f64, most: u32| {
        let (start, end) = (from.max(0.0).round(), (from + length).min(f64::from(most)).round());
        if video == 0 || length <= 0.0 || end <= start {
            return None;
        }
        let whole = f64::from(video) * 65536.0;
        let fixed = |at: f64| ((at - from) / length * whole).round().clamp(0.0, whole);
        let (first, last) = (fixed(start), fixed(end));
        (last > first).then_some(((first as u32, (last - first) as u32), start as u32, (end - start) as u32))
    };
    let ((source_x, source_w), x, w) = side(video.0, onto[0], onto[2], display.0)?;
    let ((source_y, source_h), y, h) = side(video.1, onto[1], onto[3], display.1)?;
    Some(Placed { source: [source_x, source_y, source_w, source_h], onto: [x, y, w, h] })
}

/// A step of a fade between two slides over a playing video, as one picture for the plane
/// above the video: weights in 65536ths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mix {
    /// The share of each slide's colour values (which are multiplied by its alpha already).
    pub colour: [u32; 2],
    /// The share of each slide's alpha.
    pub alpha: [u32; 2],
    /// Added to each colour value (a fade through white).
    pub plus: u8,
}

/// What shows `from_weight * from + to_weight * to + plus` (as `sp_render`'s blend of two
/// slides over the picture below works it out, each slide taking away the share of the video
/// it covers) on a slide plane over a video plane: the mix of the two slides, and the video
/// plane's alpha. `None` for weights that are no shares, or a colour added unevenly.
///
/// The app's sum leaves `from_weight * (1 - a_from) + to_weight * (1 - a_to)` of the video.
/// The hardware leaves `video_alpha * (1 - a)` of it, `a` being the mixed slide's alpha. With
/// `video_alpha = from_weight + to_weight` and `a` the two alphas mixed in the weights'
/// proportion, the two are the same.
pub fn over_video(from_weight: f32, to_weight: f32, plus: [f32; 3]) -> Option<(Mix, u16)> {
    let share = |weight: f32| (0.0..=1.0).contains(&weight);
    let both = from_weight + to_weight;
    if !share(from_weight) || !share(to_weight) || both > 1.0 + 1e-4 || !share(plus[0]) || plus != [plus[0]; 3] {
        return None;
    }
    let part = |share: f32| (share.clamp(0.0, 1.0) * 65536.0).round() as u32;
    // (With nothing of either slide the video plane is clear too, and so is the mix.)
    let alpha = if both > 0.0 {
        let from = part(from_weight / both);
        [from, 65536 - from]
    } else {
        [0, 0]
    };
    let mix = Mix { colour: [part(from_weight), part(to_weight)], alpha, plus: (plus[0] * 255.0).round() as u8 };
    Some((mix, (both.clamp(0.0, 1.0) * f32::from(SOLID)).round() as u16))
}

/// A step of a fade in which a video comes on a see-through screen: `from_weight` of a whole
/// picture painted on clear (no video in it) and `to_weight` of a slide over the video. The
/// mix for the slide plane, and the video plane's alpha. `None` for weights that are no
/// shares, or anything added.
///
/// The app's sum is `from_weight * from + to_weight * (slide + (1 - a_slide) * video)`. The
/// hardware shows `mixed + (1 - a) * video_alpha * video`, `a` being the mixed picture's alpha.
/// With the colours mixed in the weights, `a` the slide's own alpha and `video_alpha =
/// to_weight`, the two are the same, however solid the picture it starts from is. ([`over_video`]
/// is right only where that picture is solid all over, which a see-through screen's is not.)
/// The key's mirror of such a mix is [`mirror_mix_rows`].
pub fn video_comes(from_weight: f32, to_weight: f32, plus: [f32; 3]) -> Option<(Mix, u16)> {
    let (colour, alpha) = one_under(from_weight, to_weight, plus)?;
    Some((Mix { colour, alpha: [0, 65536], plus: 0 }, alpha[1]))
}

/// As [`video_comes`], for a fade in which the video goes: `from_weight` of the slide over the
/// video and `to_weight` of a whole picture painted on clear. The mixed picture's alpha is the
/// slide's own, and the video plane's is `from_weight`.
pub fn video_goes(from_weight: f32, to_weight: f32, plus: [f32; 3]) -> Option<(Mix, u16)> {
    let (colour, alpha) = one_under(from_weight, to_weight, plus)?;
    Some((Mix { colour, alpha: [65536, 0], plus: 0 }, alpha[0]))
}

/// The two weights as shares of the colours (in 65536ths) and as plane alphas; `None` for
/// weights that are no shares, or anything added.
fn one_under(from_weight: f32, to_weight: f32, plus: [f32; 3]) -> Option<([u32; 2], [u16; 2])> {
    let share = |weight: f32| (0.0..=1.0).contains(&weight);
    if !share(from_weight) || !share(to_weight) || from_weight + to_weight > 1.0 + 1e-4 || plus != [0.0; 3] {
        return None;
    }
    let part = |share: f32| (share * 65536.0).round() as u32;
    let alpha = |share: f32| (share * f32::from(SOLID)).round() as u16;
    Some(([part(from_weight), part(to_weight)], [alpha(from_weight), alpha(to_weight)]))
}

/// A dissolve from one video under a slide to another video under a slide, with the first
/// video's last picture kept on a plane of its own between the second video's plane and the
/// slides' ([`Between`]): that plane's alpha for a step. `None` for a fade that is no dissolve
/// (the two weights are not the two shares of one whole, or something is added).
///
/// The app's sum is `from_weight * (from + (1 - a_from) * old)` and `to_weight * (to + (1 -
/// a_to) * new)` together. The planes show `mixed + (1 - a) * (alpha * old + (1 - alpha) * new)`,
/// `mixed` being the two slides in the weights' shares and `a` its alpha ([`over_video`]). With
/// `alpha = from_weight` the two are the same wherever the two slides are as solid as each
/// other: the same slide over both videos, and every pixel both leave clear. Where one slide
/// is more solid than the other, the planes show more by `from_weight * to_weight` times the
/// difference of the two alphas times the difference of the two videos: nothing at either
/// end, and half-way at most a quarter of what the two videos differ by, inside the letters
/// that come or go.
pub fn between_alpha(from_weight: f32, to_weight: f32, plus: [f32; 3]) -> Option<u16> {
    let share = |weight: f32| (0.0..=1.0).contains(&weight);
    if !share(from_weight) || !share(to_weight) || (from_weight + to_weight - 1.0).abs() > 1e-4 || plus != [0.0; 3] {
        return None;
    }
    Some((from_weight * f32::from(SOLID)).round() as u16)
}

/// Whether a commit keeps the picture the video's plane showed until now on the plane between
/// it and the slide's: it is `asked` for, the display has such a plane (`has_plane`), and the
/// commit puts another video's picture (`coming`, the video's number) where one of a video
/// was (`on_plane`). A picture of the same video is just the video going on; with no picture
/// there before, or none coming, there is nothing to keep.
pub fn keeps_between(asked: bool, has_plane: bool, on_plane: Option<Option<u64>>, coming: Option<Option<u64>>) -> bool {
    asked && has_plane && matches!((on_plane, coming), (Some(was), Some(now)) if was != now)
}

/// The picture on the plane between a video's and the slide's: a video's last picture, kept
/// there while a dissolve to the next video fades it out (`P` is whatever keeps the picture's
/// buffer from being written and its framebuffer from being let go). A picture taken off that
/// plane is held until the commit that took it off has reached the display, as a video's
/// picture taken off its own plane is: the display reads from it until then.
pub struct Between<P> {
    on: Option<P>,
    leaving: Option<P>,
}

impl<P> Default for Between<P> {
    fn default() -> Self {
        Between { on: None, leaving: None }
    }
}

impl<P> Between<P> {
    /// A commit put `picture` on the plane, in the place of the one there, if any.
    pub fn take(&mut self, picture: P) {
        if let Some(before) = self.on.replace(picture) {
            self.leaving = Some(before);
        }
    }

    /// The picture a commit shows on the plane.
    pub fn on(&self) -> Option<&P> {
        self.on.as_ref()
    }

    /// A commit turned the plane off.
    pub fn turn_off(&mut self) {
        if let Some(before) = self.on.take() {
            self.leaving = Some(before);
        }
    }

    /// The last commit has reached the display (or was given up): what it took off is let go.
    pub fn flipped(&mut self) {
        self.leaving = None;
    }

    /// Nothing is shown any more: everything is let go.
    pub fn clear(&mut self) {
        (self.on, self.leaving) = (None, None);
    }
}

/// Whether a look asked for is the one the display shows already, or is about to, so that
/// nothing is asked of the display and nothing waited for: the very look last committed
/// (`same`), of whole pictures (`whole`; a video's pictures go on by themselves, and a look over
/// one is asked as it comes), with no other look waiting for a commit (`waiting`), and whose
/// commit is on its way to the display (`in_flight`) or reached it (`reached`). One given up as
/// never answered is asked for again.
///
/// Asked for again, a look took the display's next refresh with its commit, and a new picture
/// asked for within that refresh was shown a refresh later (a commit is not made before the one
/// before it has reached the display): 42 ms at 23.976 refreshes a second.
pub fn shown_already(same: bool, whole: bool, waiting: bool, in_flight: bool, reached: bool) -> bool {
    same && whole && !waiting && (in_flight || reached)
}

/// How many of the looks asked for last [`AskedFlips`] keeps.
pub const ASKED_KEPT: usize = 8;

/// When the display showed the looks a screen was asked for: the last [`ASKED_KEPT`] whose
/// commits were made, each by its number among the looks asked for, with the number its flip
/// has among the display's flips, when its commit was made and, once its flip has come, the
/// display's own stamp of it. What a cut's line in the log is timed by: the screens' thread
/// reads it later, after other looks may have been asked for, and other commits made (a
/// video's pictures go out by themselves).
#[derive(Debug, Default)]
pub struct AskedFlips {
    kept: VecDeque<AskedFlip>,
}

#[derive(Debug)]
struct AskedFlip {
    asked: u64,
    flip: u64,
    made: std::time::Instant,
    shown: Option<std::time::Instant>,
}

impl AskedFlips {
    /// A commit was made at `made` for the look asked for as number `asked`: it reaches the
    /// display as flip number `flip` (a commit is not made before the one before it has).
    pub fn committed(&mut self, asked: u64, flip: u64, made: std::time::Instant) {
        if self.kept.len() >= ASKED_KEPT {
            self.kept.pop_front();
        }
        self.kept.push_back(AskedFlip { asked, flip, made, shown: None });
    }

    /// Flip number `flip` reached the display at `at`.
    pub fn flipped(&mut self, flip: u64, at: std::time::Instant) {
        for kept in self.kept.iter_mut().filter(|kept| kept.flip == flip) {
            kept.shown = Some(at);
        }
    }

    /// The commit that was to be flip number `flip` was given up (the display never said):
    /// the next commit's flip has that number, and is not this look's.
    pub fn given_up(&mut self, flip: u64) {
        self.kept.retain(|kept| kept.flip != flip || kept.shown.is_some());
    }

    /// When the commit of the look asked for as number `asked` was made, and when the display
    /// showed it: `None` until it has, and for a look no commit took, one given up, or one
    /// asked for too long ago.
    pub fn shown(&self, asked: u64) -> Option<(std::time::Instant, std::time::Instant)> {
        let kept = self.kept.iter().find(|kept| kept.asked == asked)?;
        Some((kept.made, kept.shown?))
    }
}

/// The rows of a buffer a picture goes into: `w` pixels of four bytes in each of `h` rows
/// that are `pitch` bytes apart, with red and blue changing places on the way in when the
/// buffer's format asks for it (`swap`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rows {
    pub w: usize,
    pub h: usize,
    pub pitch: usize,
    pub swap: bool,
}

/// Mixes two slides (rows of four bytes a pixel, no padding: colour values multiplied by the
/// alpha that follows them) into a buffer's rows. Nothing is written when anything is too
/// small for the picture.
///
/// A whole display's rows are mixed in bands, each on a core of its own (`MIX_BANDS` at
/// most), while the caller waits: every step of a fade over a video is one of these, and the
/// screens' thread puts out no picture of the video until it is done. On a Raspberry Pi 4 a
/// 1920 x 1080 step took 20 ms on one core and 11 ms in bands, written into a display buffer;
/// with the wait for the display's refresh before it, a step held the screens' thread 30 to
/// 47 ms, longer than a 30 fps video's picture lasts, and pictures were lost to each change.
pub fn mix_rows(from: &[u8], to: &[u8], into: &mut [u8], rows: Rows, mix: Mix) {
    let Rows { w, h, pitch, .. } = rows;
    let row = w * 4;
    let fits = |picture: &[u8]| picture.len() >= row * h;
    if row == 0 || pitch < row || !fits(from) || !fits(to) || into.len() < pitch * h.saturating_sub(1) + row {
        return;
    }
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let bands = if h >= MIX_BAND_ROWS * 2 { cores.min(MIX_BANDS).min(h / MIX_BAND_ROWS) } else { 1 };
    if bands <= 1 {
        mix_band(from, to, into, rows, mix);
        return;
    }
    let band = h.div_ceil(bands);
    let (from, to) = (&from[..row * h], &to[..row * h]);
    std::thread::scope(|scope| {
        let mut parts = from.chunks(row * band).zip(to.chunks(row * band)).zip(into.chunks_mut(pitch * band));
        let first = parts.next();
        for ((from, to), into) in parts {
            scope.spawn(move || mix_band(from, to, into, Rows { h: from.len() / row, ..rows }, mix));
        }
        if let Some(((from, to), into)) = first {
            mix_band(from, to, into, Rows { h: band, ..rows }, mix);
        }
    });
}

/// Where a picture of the display's size lies when it is moved so many pixels to the right and down:
/// the part of it that is on the display, one of its pixels on one of the display's. `None` when it
/// is all beside it.
pub fn moved_by(display: (u32, u32), by: (i32, i32)) -> Option<Placed> {
    let side = |length: u32, by: i32| {
        let left = length.checked_sub(by.unsigned_abs()).filter(|left| *left > 0)?;
        let (from, onto) = if by < 0 { (by.unsigned_abs(), 0) } else { (0, by.unsigned_abs()) };
        Some((from << 16, onto, left))
    };
    let ((from_x, x, w), (from_y, y, h)) = (side(display.0, by.0)?, side(display.1, by.1)?);
    Some(Placed { source: [from_x, from_y, w << 16, h << 16], onto: [x, y, w, h] })
}

/// What the display shows of a picture on a plane `over` another, moved by so much ([`moved_by`]) and
/// at `alpha`: written into `under`, both of the display's size, rows of four bytes a pixel with no
/// padding, colours multiplied by the alpha after them.
pub fn lay_moved(under: &mut [u8], over: &[u8], display: (u32, u32), by: (i32, i32), alpha: u16) {
    let row = display.0 as usize * 4;
    let Some(Placed { source, onto: [x, y, w, h] }) = moved_by(display, by) else { return };
    if under.len() != row * display.1 as usize || over.len() != under.len() {
        return;
    }
    let ([x, y, w, h], [from_x, from_y]) =
        ([x, y, w, h].map(|side| side as usize), [source[0], source[1]].map(|side| (side >> 16) as usize));
    let lay = |under: &mut [u8], over: &[u8]| {
        for (under, over) in under.chunks_exact_mut(row).zip(over.chunks_exact(row)) {
            lay_row(&mut under[x * 4..][..w * 4], &over[from_x * 4..][..w * 4], alpha);
        }
    };
    let (under, over) = (&mut under[y * row..][..h * row], &over[from_y * row..][..h * row]);
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let bands = if h >= MIX_BAND_ROWS * 2 { cores.min(MIX_BANDS).min(h / MIX_BAND_ROWS) } else { 1 };
    let band = row * h.div_ceil(bands);
    std::thread::scope(|scope| {
        let mut parts = under.chunks_mut(band).zip(over.chunks(band));
        let first = parts.next();
        for (under, over) in parts {
            scope.spawn(move || lay(under, over));
        }
        if let Some((under, over)) = first {
            lay(under, over);
        }
    });
}

/// One row of such a picture.
fn lay_row(under: &mut [u8], over: &[u8], alpha: u16) {
    let alpha = u32::from(alpha);
    for (over, under) in over.as_chunks::<4>().0.iter().zip(under.as_chunks_mut::<4>().0) {
        if *over == [0; 4] {
            continue;
        }
        // (In 65535ths of 255ths; each side of the sum is 255 at the most.)
        let clear = 255 * 65535 - u32::from(over[3]) * alpha;
        if clear == 0 {
            *under = *over;
            continue;
        }
        for (over, under) in over.iter().zip(under) {
            let shows = u64::from(u32::from(*over) * alpha) * 255 + u64::from(*under) * u64::from(clear);
            *under = ((shows + 255 * 65535 / 2) / (255 * 65535)).min(255) as u8;
        }
    }
}

/// How the first step of an object with a plane of its own goes to a display ([`first_step`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstStep {
    /// Each of its pictures into a buffer of its own. (A display that has none for them refuses at once
    /// ([`comes_free`]), and the step is painted.)
    Planes,
    /// All of it as one picture: the display then lets go of the buffers it shows now.
    OnePicture,
    /// Not at this refresh: the display is about to let go of what it needs.
    Later,
}

/// How the first of its steps goes to a display with so many of its buffers `free` now, and so many `then`,
/// once what was asked for last is on it, when its pictures need so many. Never by waiting: what the display
/// shows may leave too few for as long as it is shown. (One picture after another at each refresh would too:
/// one of them is on the display and the next on its way.) Over a video no `one` picture can stand for them:
/// where the display won't let go of enough, the planes are asked all the same, and refuse.
pub fn first_step(free: usize, then: usize, needs: usize, one: bool) -> FirstStep {
    match free {
        _ if free >= needs => FirstStep::Planes,
        _ if then >= needs => FirstStep::Later,
        _ if !one => FirstStep::Planes,
        0 => FirstStep::Later,
        _ => FirstStep::OnePicture,
    }
}

/// Whether the display lets go of a buffer once what was asked for last is on it. If not, no wait for it
/// brings one. `last` says which of `all` buffers that uses, `beside` which are taken for the next look.
pub fn comes_free(all: usize, last: impl Fn(usize) -> bool, beside: &[usize]) -> bool {
    (0..all).any(|at| !last(at) && !beside.contains(&at))
}

/// What laid over the slide `without` one of its objects gives the slide `with` it (both rows of four
/// bytes a pixel, no padding, colours multiplied by the alpha after them), written `into` as such a
/// picture too: on a plane of its own, at an alpha of `t`, it shows `1 - t` of the one and `t` of the
/// other, over any video under both, whatever lies over the object on its slide. False, with `into`
/// part-written, where the two slides differ by anything that nothing laid over the first can make.
///
/// With `A` and `B` a pixel's colour in the two, and `a` and `b` its alphas, what is laid there has
/// the alpha `u = (b - a) / (1 - a)` and the colour `B - A + u * A`: the planes then show
/// `t * (B - A + u * A) + (1 - t * u) * (A + (1 - a) * video)`, which is
/// `(1 - t) * (A + (1 - a) * video) + t * (B + (1 - b) * video)`.
pub fn laid_over(without: &[u8], with: &[u8], into: &mut [u8]) -> bool {
    if without.len() != with.len() || into.len() != with.len() {
        return false;
    }
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get).min(MIX_BANDS);
    let band = with.len().div_ceil(cores * 4).max(4096) * 4;
    std::thread::scope(|scope| {
        let parts = without.chunks(band).zip(with.chunks(band)).zip(into.chunks_mut(band));
        let bands: Vec<_> =
            parts.map(|((without, with), into)| scope.spawn(move || laid_band(without, with, into))).collect();
        bands.into_iter().all(|band| band.join().unwrap_or(false))
    })
}

fn laid_band(without: &[u8], with: &[u8], into: &mut [u8]) -> bool {
    let pixels = without.as_chunks::<4>().0.iter().zip(with.as_chunks::<4>().0).zip(into.as_chunks_mut::<4>().0);
    for ((without, with), into) in pixels {
        match laid_pixel(*without, *with) {
            Some(laid) => *into = laid,
            None => return false,
        }
    }
    true
}

/// How far from the slide with the object a pixel of [`laid_over`] may be at an alpha of 1, over black or
/// over white, in 255ths of a level: one level. At any other alpha it is less by as much, and a step
/// mixed instead is itself a level off at the most by its rounding: the two are never more than two of
/// 255 apart.
const LAID_LOOSE: i32 = 255;

/// A pixel of [`laid_over`]; `None` where none is near enough ([`LAID_LOOSE`]).
///
/// The painter has rounded both slides, twice where words lie over the object, so that a colour can have
/// gone down by one where nothing took any of it. Asked for exactly, that is something solid over a dim
/// pixel. So it is worked out for the colours as they are and for colours a level nearer to each other,
/// and the nearer of the two is taken.
fn laid_pixel(without: [u8; 4], with: [u8; 4]) -> Option<[u8; 4]> {
    if without == with {
        return Some([0; 4]);
    }
    if with[3] == u8::MAX || without == [0; 4] {
        return Some(with);
    }
    let exact = laid_near(without, with, 0);
    let (laid, off) = if exact.1 <= LAID_LOOSE { exact } else { laid_near(without, with, 1) };
    (off <= LAID_LOOSE).then_some(laid)
}

/// What laid over the one pixel gives the other, or nearly, with colours up to `slack` apart taken as
/// the same; and how far off it is, as [`LAID_LOOSE`] counts.
///
/// Its alpha is raised to where each colour is one such a pixel can have, no more than its alpha and no
/// less than nothing: where the slide is all but solid already next to nothing of a video shows, and the
/// alpha worked out from that (a fraction of two small numbers) can be nearly anything.
fn laid_near(without: [u8; 4], with: [u8; 4], slack: i32) -> ([u8; 4], i32) {
    let ([.., a], [.., b]) = (without.map(i32::from), with.map(i32::from));
    let clear = 255 - a;
    let mut u = if clear > 0 { ((255 * (b - a) + clear / 2) / clear).clamp(0, 255) } else { 0 };
    let colours = [0, 1, 2].map(|at: usize| (i32::from(without[at]), i32::from(with[at])));
    for (from, to) in colours {
        let (less, more) = (from - to - slack, to - from - slack);
        if less > 0 {
            u = u.max((255 * less + from - 1) / from);
        } else if more > 0 {
            u = u.max((255 * more + 254 - from) / (255 - from));
        }
    }
    // How much more is off over white than over black: the colour is put between the two.
    let gap = (255 - u) * clear - 255 * (255 - b);
    let mut off = 0;
    let [red, green, blue] = colours.map(|(from, to)| {
        let laid = ((2 * (255 * (to - from) + u * from) - gap + 255).div_euclid(510)).clamp(0, u);
        let black = 255 * (laid + from - to) - u * from;
        off = off.max(black.abs()).max((black + gap).abs());
        laid as u8
    });
    ([red, green, blue, u as u8], off)
}

/// The most cores a fade's step is mixed on ([`mix_rows`]), and the fewest rows given to one.
const MIX_BANDS: usize = 4;
const MIX_BAND_ROWS: usize = 64;

/// [`mix_rows`] for rows that fit, on this thread.
fn mix_band(from: &[u8], to: &[u8], into: &mut [u8], rows: Rows, mix: Mix) {
    let Rows { w, h, pitch, swap } = rows;
    let row = w * 4;
    let (red, blue) = if swap { (2, 0) } else { (0, 2) };
    let plus = u32::from(mix.plus) << 16;
    let colour = |from: u8, to: u8| {
        ((u32::from(from) * mix.colour[0] + u32::from(to) * mix.colour[1] + plus + 32768) >> 16).min(255) as u8
    };
    for ((from, to), into) in from.chunks_exact(row).zip(to.chunks_exact(row)).zip(into.chunks_mut(pitch)).take(h) {
        let pixels = from.as_chunks::<4>().0.iter().zip(to.as_chunks::<4>().0).zip(into[..row].as_chunks_mut::<4>().0);
        for ((from, to), into) in pixels {
            into[red] = colour(from[0], to[0]);
            into[1] = colour(from[1], to[1]);
            into[blue] = colour(from[2], to[2]);
            into[3] = ((u32::from(from[3]) * mix.alpha[0] + u32::from(to[3]) * mix.alpha[1] + 32768) >> 16) as u8;
        }
    }
}

/// How many displays show each of a set of buffers.
pub struct Shown(Vec<std::sync::atomic::AtomicU32>);

impl Shown {
    /// For `count` buffers, none shown.
    pub fn new(count: usize) -> Shown {
        Shown((0..count).map(|_| std::sync::atomic::AtomicU32::new(0)).collect())
    }

    /// A display shows the buffer from now on, or no longer does.
    pub fn show(&self, buffer: usize, on: bool) {
        use std::sync::atomic::Ordering::AcqRel;
        if let Some(shown) = self.0.get(buffer) {
            if on {
                shown.fetch_add(1, AcqRel);
            } else {
                let _ = shown.try_update(AcqRel, std::sync::atomic::Ordering::Acquire, |count| count.checked_sub(1));
            }
        }
    }

    /// Whether a display shows the buffer.
    pub fn is(&self, buffer: usize) -> bool {
        self.0.get(buffer).is_some_and(|shown| shown.load(std::sync::atomic::Ordering::Acquire) > 0)
    }
}

/// A buffer kept from being written by whoever is about to show it, from the moment it takes
/// the picture (while the picture's own keeper still has it) until it lets this go: counted
/// as a display's showing is. Without it, a picture taken to be shown and shown a moment
/// later (after a slide was painted, say) could have gone back to be written in between,
/// since its keeper had let it go for newer ones and no display showed it yet.
pub struct Hold {
    shown: std::sync::Arc<Shown>,
    buffer: usize,
}

impl Hold {
    pub fn new(shown: &std::sync::Arc<Shown>, buffer: usize) -> Hold {
        shown.show(buffer, true);
        Hold { shown: shown.clone(), buffer }
    }

    /// Whether it holds this buffer of these.
    pub fn is(&self, shown: &std::sync::Arc<Shown>, buffer: usize) -> bool {
        self.buffer == buffer && std::sync::Arc::ptr_eq(&self.shown, shown)
    }

    pub fn buffer(&self) -> usize {
        self.buffer
    }

    pub fn shown(&self) -> &std::sync::Arc<Shown> {
        &self.shown
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.shown.show(self.buffer, false);
    }
}

/// Which of a set of buffers may be written: each is with whoever fills and holds it, or
/// here, and one that is here is handed out only while no display shows it. A display may
/// still show a buffer that has come back (the picture it holds is on the glass until the
/// next one is), and writing into it then would show as a torn picture.
pub struct Shelf<T> {
    free: std::sync::Mutex<Vec<(usize, T)>>,
    shown: std::sync::Arc<Shown>,
}

impl<T> Shelf<T> {
    /// The buffers are numbered as they come.
    pub fn new(buffers: Vec<T>) -> Shelf<T> {
        let shown = Shown::new(buffers.len());
        Shelf { free: std::sync::Mutex::new(buffers.into_iter().enumerate().collect()), shown: shown.into() }
    }

    /// For the displays, to say which buffers they show.
    pub fn shown(&self) -> &std::sync::Arc<Shown> {
        &self.shown
    }

    fn free(&self) -> std::sync::MutexGuard<'_, Vec<(usize, T)>> {
        self.free.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A buffer no display shows; `None` when there is none now (nobody is made to wait for
    /// one).
    pub fn lend(&self) -> Option<T> {
        let mut free = self.free();
        let at = free.iter().position(|(buffer, _)| !self.shown.is(*buffer))?;
        Some(free.swap_remove(at).1)
    }

    /// Takes back the buffer of a number.
    pub fn give_back(&self, buffer: usize, room: T) {
        self.free().push((buffer, room));
    }
}

/// When each commit reached its display, on this program's clock. The card stamps each flip
/// with the time of the refresh it took effect at (the kernel's monotonic clock, `stamp`),
/// which this program's [`std::time::Instant`] can't be made from directly; so each flip heard
/// is noted with the moment it was heard, and the flip heard soonest after its refresh (a
/// thread waiting for it) ties the two clocks together. Any later flip is then that one plus
/// the time between their stamps.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlipClock {
    /// The flip heard soonest after its stamp: when it was heard, and its stamp.
    tie: Option<(std::time::Instant, std::time::Duration)>,
}

impl FlipClock {
    /// A flip stamped `stamp` was heard at `heard`.
    pub fn heard(&mut self, heard: std::time::Instant, stamp: std::time::Duration) {
        // A flip heard sooner after its stamp than the one tied to: `heard - tie.0` is less
        // than `stamp - tie.1`.
        let sooner = self.tie.is_none_or(|(at, tied)| match stamp.checked_sub(tied) {
            Some(later) => heard.saturating_duration_since(at) < later,
            None => at.saturating_duration_since(heard) > tied - stamp,
        });
        if sooner {
            self.tie = Some((heard, stamp));
        }
    }

    /// When a flip stamped `stamp` was, on this program's clock.
    pub fn instant(&self, stamp: std::time::Duration) -> Option<std::time::Instant> {
        let (at, tied) = self.tie?;
        match stamp.checked_sub(tied) {
            Some(later) => at.checked_add(later),
            None => at.checked_sub(tied - stamp),
        }
    }
}

/// A video's pictures that wait for a display, oldest first, as the video's player put them
/// out (`P` is whatever keeps a picture's buffer from being written; here only their order
/// and number are decided). While the display shows that video on its plane they are shown in
/// turn, one for each of its refreshes; while it does not, only the newest is kept, to be the
/// first shown when it does.
pub struct Waiting<P> {
    pictures: VecDeque<P>,
    /// Which video's they are.
    feed: Option<u64>,
}

impl<P> Default for Waiting<P> {
    fn default() -> Self {
        Waiting { pictures: VecDeque::new(), feed: None }
    }
}

impl<P> Waiting<P> {
    /// A picture of the video `feed` is out. `follows` says whether the display shows (or is
    /// asked to show) a video's pictures on its plane. `most` is how many wait at most: when
    /// the display is behind by more, the oldest are passed over, so that what is shown stays
    /// near what is due. Returns how many pictures the display would have shown were passed
    /// over. A picture of a video the display does not show never takes the place of those
    /// of the one it does (two videos play at once through a fade from one to the other).
    pub fn put(&mut self, picture: P, feed: u64, follows: impl Fn(u64) -> bool, most: usize) -> usize {
        let followed = follows(feed);
        if self.feed != Some(feed) {
            if !followed && self.feed.is_some_and(&follows) {
                return 0;
            }
            self.pictures.clear();
            self.feed = Some(feed);
        }
        if !followed {
            self.pictures.clear();
        }
        self.pictures.push_back(picture);
        let mut passed_over = 0;
        while self.pictures.len() > most.max(1) {
            self.pictures.pop_front();
            passed_over += 1;
        }
        passed_over
    }

    /// Whether the pictures that come here are the video `feed`'s.
    pub fn is_of(&self, feed: Option<u64>) -> bool {
        feed.is_some() && self.feed == feed
    }

    /// The next picture of the video `feed` for the display: the oldest that waits.
    pub fn next(&mut self, feed: Option<u64>) -> Option<P> {
        if self.is_of(feed) { self.pictures.pop_front() } else { None }
    }

    /// As [`Waiting::next`], but only a picture that `fits` what the display is asked to show
    /// (its size is the one placed): those that wait ahead of the first that fits are let go,
    /// and with none that fits nothing is taken.
    pub fn next_that(&mut self, feed: Option<u64>, fits: impl Fn(&P) -> bool) -> Option<P> {
        if !self.is_of(feed) {
            return None;
        }
        let first = self.pictures.iter().position(fits)?;
        self.pictures.drain(..first);
        self.pictures.pop_front()
    }

    /// The display shows no video now: only the newest picture is kept.
    pub fn keep_newest(&mut self) {
        while self.pictures.len() > 1 {
            self.pictures.pop_front();
        }
    }

    /// Which video's pictures wait, and the newest of them.
    pub fn newest(&self) -> Option<(u64, &P)> {
        Some((self.feed?, self.pictures.back()?))
    }

    /// Lets every picture go.
    pub fn clear(&mut self) {
        self.pictures.clear();
    }

    pub fn len(&self) -> usize {
        self.pictures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pictures.is_empty()
    }
}

/// How long after they were put out a video's pictures reached the display, smoothed: the
/// lower median of the first [`SMOOTHED_FIRST`], then each picture counted for a 32nd.
#[derive(Clone, Debug, Default)]
pub struct Smoothed {
    value: Option<f64>,
    first: Vec<f64>,
}

/// How many pictures' figures a [`Smoothed`] starts from, and how much later than it one
/// picture counts at most, in seconds.
const SMOOTHED_FIRST: usize = 8;
const SMOOTHED_MOST_OVER: f64 = 0.010;

impl Smoothed {
    /// A picture reached the display `after` (seconds) it was put out; the smoothed figure
    /// with it.
    pub fn add(&mut self, after: f64) -> f64 {
        let smoothed = if self.first.len() < SMOOTHED_FIRST {
            self.first.push(after);
            let mut sorted = self.first.clone();
            sorted.sort_by(f64::total_cmp);
            sorted[(sorted.len() - 1) / 2]
        } else {
            // About half a second of pictures at 60 a second. A picture that came much later
            // than the rest was held on its way (the first of a video waits for the screens'
            // thread to paint its start, some hundreds of ms on a Raspberry Pi 4); counted
            // whole, it would put every picture of the next seconds out early for the sound.
            let smoothed = self.value.unwrap_or(after);
            smoothed + (after.min(smoothed + SMOOTHED_MOST_OVER) - smoothed) / 32.0
        };
        self.value = Some(smoothed);
        smoothed
    }

    pub fn value(&self) -> Option<f64> {
        self.value
    }
}

/// How long before its sound is heard a video's picture is put out for a display, so that
/// the refresh that shows it is the one nearest its sound.
///
/// A display shows a picture at its refreshes only, and the pictures that wait for it in
/// their order, one for each refresh ([`Waiting`]). So where a video has a picture for every
/// refresh (or every second one, every third), a picture put out a little earlier or later
/// is shown by the same refresh: how long it was on its way says where it was put out in
/// its refresh, not how long the way is. (Taken for the way's length and the pictures put
/// out that much earlier, the figure grew by as much with them: it climbed for 11 seconds,
/// until three pictures waited and one was passed over, fell for 5 while the display ran
/// empty, and climbed again. A 23.976 fps video on a Raspberry Pi 5 at 1080p23.976 was shown
/// a refresh too late, then a refresh too early, every 16 seconds.)
///
/// What putting pictures out earlier or later does not move there is where the display's
/// refreshes lie against the sound: how long after its sound a picture reached the display,
/// less whole refreshes. So while that holds steady, the lead is not measured but worked
/// out: [`LEAD_OF_REFRESH`] of a refresh before the refresh that shows the pictures now. Only
/// where they are shown more than half a refresh after their sound ([`LANDS_AFTER`]), or more
/// than [`LANDS_BEFORE`] of one before it, does that change, by one whole refresh: the display is asked to pass a picture over, or the next
/// picture is put out a refresh later and the display shows one twice.
///
/// Where the refreshes lie differently against each picture (a 24 fps video on a 60 Hz
/// display), or the video has more pictures than the display has refreshes and some are
/// passed over all the time (a 60 fps one on a 30 Hz display), a picture put out earlier is
/// shown earlier on the whole, and the smoothed length of the way is the lead, as it was.
#[derive(Clone, Debug, Default)]
pub struct Lead {
    way: Smoothed,
    /// Where the refreshes lie against the sound, as a turn of a whole refresh: the smoothed
    /// cosine and sine.
    turn: (f64, f64),
    /// With a picture for every refresh: how long after their sound the pictures reach the
    /// display now, smoothed, in seconds; and how many in a row reached it at another refresh.
    lands: Option<f64>,
    elsewhere: u32,
    lead: Option<f64>,
    /// Goes up by [`CROWDED_BY`] with each picture shown after others were passed over for
    /// want of room, and down by one with each shown after none was.
    crowded: u32,
    /// How many of the video's pictures have reached the display.
    reached: u32,
}

/// What [`Lead::reached`] says: the lead for the pictures to come, in seconds, and whether
/// the display passes the next picture over (it shows the video a refresh late).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Led {
    pub lead: f64,
    pub pass_over: bool,
}

/// How long before the refresh that shows it a picture is put out, in refreshes: half a
/// refresh either way is left for a picture put out late or early, and an eighth more for the
/// commit, which the display takes until shortly before a refresh.
const LEAD_OF_REFRESH: f64 = 0.625;
/// How long after its sound a picture is shown at most, and how long before it, in refreshes,
/// before the video is moved a whole refresh. (Together more than one refresh, so that a
/// video whose sound lies midway between two refreshes is not moved from one to the other and
/// back; and rather before the sound than after it, where a picture is noticed less.)
const LANDS_AFTER: f64 = 0.5;
const LANDS_BEFORE: f64 = 0.6;
/// The refreshes are taken to lie the same against every picture while the turn's smoothed
/// length is over the first of these, from when it was over the second.
const STEADY_FROM: f64 = 0.7;
const STEADY_UNTIL: f64 = 0.4;
/// How many pictures in a row are shown by another refresh than the ones before them until
/// that is taken for where the video is shown now (one held up on its way is not).
const ELSEWHERE: u32 = 4;
/// The video has more pictures than the display has refreshes while [`Lead::crowded`] is this
/// or more: two pictures shown after others were passed over, within a few. (One alone is two
/// pictures that came between two refreshes while one waited: the player's clock and the
/// display's are not one.)
const CROWDED_BY: u32 = 3;
const CROWDED: u32 = 6;

/// How many of a video's first pictures keep the first lead ([`Lead::first`]) while they have
/// not yet said that one comes for every refresh (nine say so at the soonest).
const FIRST: u32 = 16;

/// How long more a look the screens' thread asks for waits for the picture of a video that
/// plays on the plane under it, `since_flip` after the display's last refresh (each of which
/// lasts `period`); `None` when it is committed now.
///
/// Where a picture comes for every refresh, each is put out [`LEAD_OF_REFRESH`] of a refresh
/// before its own, and goes to the display at once, the one before it having reached it. A
/// look asked for in between (each step of a fade is) and committed as it came would take
/// that refresh without the picture: the picture then waits for the next one, and so does
/// every picture after it, a refresh behind their sound, until one is passed over (measured
/// on a Raspberry Pi 4, 18 Dec 2026: the first twelve pictures of every video that faded in).
/// So such a look waits for the picture and goes with it, in one commit; and no longer than
/// a quarter of a refresh past the time the picture should have come by, which still
/// reaches the same refresh. A video that stands still costs a look nothing but that wait.
///
/// `apart` is how long apart the video's last two pictures came, once two have: a look waits
/// for no picture of a video whose pictures don't come one for each refresh (24 a second on
/// a display of 60), since most refreshes have none, and waiting for it left a fade's steps
/// less time to be painted in (measured on a Raspberry Pi 4 at 1080p60, 18 Dec 2026: a fade
/// over such a video drew 14 to 18 steps where it draws 16 to 22).
pub fn look_waits(
    since_flip: std::time::Duration,
    period: std::time::Duration,
    apart: Option<std::time::Duration>,
) -> Option<std::time::Duration> {
    if apart.is_some_and(|apart| apart < period.mul_f64(0.75) || apart > period.mul_f64(1.25)) {
        return None;
    }
    period.mul_f64(1.25 - LEAD_OF_REFRESH).checked_sub(since_flip).filter(|left| !left.is_zero())
}

impl Lead {
    /// A picture reached the display `way` seconds after it was put out, `after_sound`
    /// seconds after its sound was heard (less than 0: before; `None` where the sound's time
    /// is not known), on a display whose refresh lasts `period` seconds; `crowded` says that
    /// pictures before it were passed over because more came than the display had room for.
    pub fn reached(&mut self, way: f64, after_sound: Option<f64>, period: f64, crowded: bool) -> Led {
        let smoothed = self.way.add(way).max(0.0);
        self.reached = self.reached.saturating_add(1);
        self.crowded =
            if crowded { (self.crowded + CROWDED_BY).min(CROWDED * 2) } else { self.crowded.saturating_sub(1) };
        // A video's first pictures can't say yet whether one comes for every refresh: they keep
        // the lead they were put out by (taken from their own way, it would follow itself, as
        // said above, until the pictures say so).
        let first = self.reached <= FIRST && self.crowded == 0 && period > 0.0;
        let unsteady = if first { Lead::first(period) } else { smoothed };
        let Some(after_sound) = after_sound.filter(|_| period > 0.0) else {
            let lead = self.lead.filter(|_| self.lands.is_some()).unwrap_or(unsteady);
            return Led { lead, pass_over: false };
        };
        let angle = after_sound / period * std::f64::consts::TAU;
        self.turn.0 += (angle.cos() - self.turn.0) / 8.0;
        self.turn.1 += (angle.sin() - self.turn.1) / 8.0;
        let steadiness = self.turn.0.hypot(self.turn.1);
        let bound = if self.lands.is_some() { STEADY_UNTIL } else { STEADY_FROM };
        if steadiness < bound || self.crowded >= CROWDED {
            (self.lands, self.elsewhere, self.lead) = (None, 0, None);
            return Led { lead: unsteady, pass_over: false };
        }
        let mut lands = self.lands.unwrap_or(after_sound);
        if (after_sound - lands).abs() <= period / 2.0 {
            lands += (after_sound - lands) / 8.0;
            self.elsewhere = 0;
        } else {
            self.elsewhere += 1;
            if self.elsewhere > ELSEWHERE {
                (lands, self.elsewhere) = (after_sound, 0);
            }
        }
        let mut pass_over = false;
        if lands > LANDS_AFTER * period {
            lands -= period;
            pass_over = true;
        } else if lands < -LANDS_BEFORE * period {
            lands += period;
        }
        self.lands = Some(lands);
        let lead = (LEAD_OF_REFRESH * period - lands).max(0.0);
        self.lead = Some(lead);
        Led { lead, pass_over }
    }

    /// The lead before any picture has reached a display whose refresh lasts `period`
    /// seconds, and for a video's first [`FIRST`] that do: for a video whose sound starts
    /// with a refresh, as it does where it can.
    pub fn first(period: f64) -> f64 {
        LEAD_OF_REFRESH * period.max(0.0)
    }

    /// With a picture for every refresh: how long after their sound the pictures are shown.
    pub fn lands(&self) -> Option<f64> {
        self.lands
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A display that can't be taken is tried again for as long as that lasts, soon at first and
    /// then every two seconds. One still held by what drove it before is said only once it lasts.
    #[test]
    fn a_display_not_taken_is_tried_again_until_it_is() {
        let mut not_taken = NotTaken::default();
        for _ in 0..2 {
            for _ in 0..LOOKS_SOON {
                assert_eq!(not_taken.again("HDMI-A-1", true), (LOOK_SOON, false));
            }
            for at in 0..3 {
                assert_eq!(not_taken.again("HDMI-A-1", true), (LOOK_LATER, at == 0), "said once");
            }
            // Another display has its own count, and any other trouble is said at once.
            assert_eq!(not_taken.again("HDMI-A-2", false), (LOOK_SOON, true));
            assert_eq!(not_taken.again("HDMI-A-2", false), (LOOK_SOON, false));
            // Taken, or gone: counted from the start the next time.
            assert_eq!(not_taken.taken("HDMI-A-1"), LOOKS_SOON + 3);
            not_taken.only(&["HDMI-A-1"]);
        }
    }

    /// A look asked for with nothing on its way is on the display at the next refresh; with a
    /// commit on its way, a refresh later. Never sooner than now, never more than two away.
    #[test]
    fn a_look_lands_at_the_next_refresh_or_the_one_after_a_commit_in_flight() {
        // 1080p23.976: a refresh every 41 708 µs.
        let period = 41_708;
        assert_eq!(lands_in_us(0, period, false), period);
        assert_eq!(lands_in_us(1_708, period, false), 40_000);
        assert_eq!(lands_in_us(41_000, period, false), 708);
        assert_eq!(lands_in_us(1_708, period, true), 40_000 + period);
        // (A last refresh more than one ago, as a display left alone gives: counted on.)
        assert_eq!(lands_in_us(period * 3 + 1_708, period, false), 40_000);
        for since in (0..3 * period).step_by(997) {
            for in_flight in [false, true] {
                let lands = lands_in_us(since, period, in_flight);
                assert!(lands > 0 && lands <= 2 * period, "{since} {in_flight}: {lands}");
            }
        }
        // (A display that gives no period is not divided by.)
        assert_eq!(lands_in_us(5, 0, false), 1);
    }

    #[test]
    fn a_whole_picture_the_display_shows_already_is_not_asked_for_again() {
        // On its way, or on the display: nothing to ask.
        assert!(shown_already(true, true, false, true, false));
        assert!(shown_already(true, true, false, false, true));
        // Another look, a video's, one after another waiting, or one given up: asked for.
        assert!(!shown_already(false, true, false, true, true));
        assert!(!shown_already(true, false, false, true, true));
        assert!(!shown_already(true, true, true, true, true));
        assert!(!shown_already(true, true, false, false, false));
    }

    /// A look's stamp is the flip its own commit reached the display with, whatever was asked
    /// for after it; a commit given up hands its flip's number on to the next, never its stamp.
    #[test]
    fn a_look_asked_for_is_stamped_by_the_flip_that_showed_it() {
        let start = std::time::Instant::now();
        let at = |ms: u64| start + std::time::Duration::from_millis(ms);
        let mut asked = AskedFlips::default();
        assert_eq!(asked.shown(1), None);
        asked.committed(1, 10, at(5));
        assert_eq!(asked.shown(1), None, "not on the display yet");
        asked.flipped(10, at(42));
        assert_eq!(asked.shown(1), Some((at(5), at(42))));
        // Asked for after it: the first keeps its own stamp.
        asked.committed(2, 11, at(43));
        asked.flipped(11, at(84));
        assert_eq!((asked.shown(1), asked.shown(2)), (Some((at(5), at(42))), Some((at(43), at(84)))));
        // Given up: the next commit's flip has its number, and stamps only the next look.
        asked.committed(3, 12, at(90));
        asked.given_up(12);
        asked.committed(4, 12, at(260));
        asked.flipped(12, at(300));
        assert_eq!((asked.shown(3), asked.shown(4)), (None, Some((at(260), at(300)))));
        // (One no commit took has no stamp, and only the last few are kept.)
        assert_eq!(asked.shown(99), None);
        for number in 5..5 + ASKED_KEPT as u64 {
            asked.committed(number, number + 8, at(400));
            asked.flipped(number + 8, at(400 + number));
        }
        assert_eq!(asked.shown(1), None);
        let last = 4 + ASKED_KEPT as u64;
        assert_eq!(asked.shown(last), Some((at(400), at(400 + last))));
    }

    #[test]
    fn a_flip_is_put_on_this_programs_clock_by_the_flip_heard_soonest() {
        use std::time::{Duration, Instant};
        let ms = Duration::from_millis;
        let mut clock = FlipClock::default();
        assert_eq!(clock.instant(ms(1000)), None);
        // The card's clock reads 1000 ms at `zero` on this program's: a flip stamped 2000 ms
        // was at `zero + 1000 ms`.
        let zero = Instant::now();
        // Heard 5 ms after it was, then one heard 1 ms after, then one heard 9 ms after.
        clock.heard(zero + ms(1005), ms(2000));
        assert_eq!(clock.instant(ms(2000)), Some(zero + ms(1005)));
        clock.heard(zero + ms(1018), ms(2017));
        assert_eq!(clock.instant(ms(2017)), Some(zero + ms(1018)));
        assert_eq!(clock.instant(ms(2000)), Some(zero + ms(1001)), "tied to the one heard soonest");
        clock.heard(zero + ms(1059), ms(2050));
        assert_eq!(clock.instant(ms(2050)), Some(zero + ms(1051)), "the late one moves nothing");
        // One stamped before the tie, heard sooner after its stamp, ties the clocks instead.
        let soon = Duration::from_micros(300);
        clock.heard(zero + ms(1000) + soon, ms(2000));
        assert_eq!(clock.instant(ms(2017)), Some(zero + ms(1017) + soon));
    }

    #[test]
    fn a_video_is_placed_where_the_painter_draws_it() {
        let whole = |w: u32, h: u32| [0, 0, w << 16, h << 16];
        let screen = [0, 0, 1920, 1080];
        // The screen's shape: the whole video on the whole screen, whichever way it is fitted.
        for fit in [Fit::Fill, Fit::Fit, Fit::Stretch] {
            assert_eq!(place((1280, 720), fit, screen), Some(Placed { source: whole(1280, 720), onto: screen }));
        }
        // An old 4:3 video: whole between two black bars, or its middle over the whole screen,
        // or pulled wide.
        assert_eq!(
            place((1440, 1080), Fit::Fit, screen),
            Some(Placed { source: whole(1440, 1080), onto: [240, 0, 1440, 1080] })
        );
        assert_eq!(
            place((1440, 1080), Fit::Fill, screen),
            Some(Placed { source: [0, 135 << 16, 1440 << 16, 810 << 16], onto: screen })
        );
        assert_eq!(place((1440, 1080), Fit::Stretch, screen), Some(Placed { source: whole(1440, 1080), onto: screen }));
        // The slide's place on a screen of another shape starts lower down.
        assert_eq!(
            place((1920, 1080), Fit::Fill, [0, 60, 1920, 1080]),
            Some(Placed { source: whole(1920, 1080), onto: [0, 60, 1920, 1080] })
        );
        assert_eq!(place((0, 1080), Fit::Fit, screen), None);
        assert_eq!(place((1920, 1080), Fit::Fit, [0, 0, 0, 1080]), None);
    }

    #[test]
    fn a_video_over_all_of_a_wall_shows_the_part_that_is_on_it() {
        let fixed = |side: u32| side << 16;
        // A 16:9 video over a wide wall: the band kept of it, top, middle or bottom.
        for (top, first) in [(0.0, 0), (-348.0, 348), (-696.0, 696)] {
            assert_eq!(
                place_over((1920, 1080), [0.0, top, 1920.0, 1080.0], (1920, 384)),
                Some(Placed { source: [0, fixed(first), fixed(1920), fixed(384)], onto: [0, 0, 1920, 384] })
            );
        }
        // One as wide as the wall, whole; a finer one, whole too.
        for video in [(2432, 640), (4864, 1280)] {
            assert_eq!(
                place_over(video, [0.0, 0.0, 2432.0, 640.0], (2432, 640)),
                Some(Placed { source: [0, 0, fixed(video.0), fixed(video.1)], onto: [0, 0, 2432, 640] })
            );
        }
        // Inside the wall: whole, where it is.
        assert_eq!(
            place_over((100, 100), [10.0, 20.0, 50.0, 60.0], (200, 200)),
            Some(Placed { source: [0, 0, fixed(100), fixed(100)], onto: [10, 20, 50, 60] })
        );
        // Whatever it is asked, the part is inside the video and the place inside the display.
        for left in [-5000.0, -100.3, -0.4, 0.0, 0.6, 99.7, 300.0] {
            for wide in [0.0, 0.2, 1.0, 77.7, 9000.0] {
                let Some(placed) = place_over((640, 360), [left, -3.3, wide, 500.0], (256, 128)) else { continue };
                let ([x, y, w, h], [to_x, to_y, to_w, to_h]) = (placed.source, placed.onto);
                assert!(x + w <= fixed(640) && y + h <= fixed(360) && w > 0 && h > 0, "{left} {wide}");
                assert!(to_x + to_w <= 256 && to_y + to_h <= 128 && to_w > 0 && to_h > 0, "{left} {wide}");
            }
        }
        assert_eq!(place_over((0, 5), [0.0, 0.0, 9.0, 9.0], (9, 9)), None);
        assert_eq!(place_over((5, 5), [20.0, 0.0, 9.0, 9.0], (9, 9)), None, "beside the display");
    }

    /// What the app's blend of two slides over a video gives for one colour value (see
    /// `over_video`), in 0..=1: colours multiplied by their alphas already.
    fn app_sum(from: (f32, f32), to: (f32, f32), weights: (f32, f32), plus: f32, video: f32) -> f32 {
        let below = weights.0 * (1.0 - from.1) + weights.1 * (1.0 - to.1);
        from.0 * weights.0 + to.0 * weights.1 + plus + video * below.clamp(0.0, 1.0)
    }

    #[test]
    fn two_slides_mixed_over_a_video_plane_show_what_the_apps_blend_does() {
        // (colour multiplied by alpha, alpha) of a pixel of each slide: clear, solid white,
        // half-clear grey, solid dark.
        let pixels = [(0u8, 0u8), (255, 255), (64, 128), (20, 255)];
        // Dissolve, fade, through black (both halves), and through white.
        let steps: [(f32, f32, f32); 7] = [
            (1.0, 0.0, 0.0),
            (0.75, 0.25, 0.0),
            (0.5, 0.5, 0.0),
            (0.0625, 0.75, 0.0),
            (0.4, 0.0, 0.0),
            (0.0, 0.0, 0.0),
            (0.6, 0.0, 0.4),
        ];
        for (from_weight, to_weight, plus) in steps {
            let (mix, video_alpha) = over_video(from_weight, to_weight, [plus; 3]).expect("a sum of shares");
            for from in pixels {
                for to in pixels {
                    let mut mixed = [0u8; 4];
                    mix_rows(
                        &[from.0, from.0, from.0, from.1],
                        &[to.0, to.0, to.0, to.1],
                        &mut mixed,
                        Rows { w: 1, h: 1, pitch: 4, swap: false },
                        mix,
                    );
                    for video in [0.0f32, 0.5, 1.0] {
                        // The hardware: the slide plane's colour, and what its alpha leaves
                        // of the video plane at its own alpha over black.
                        let unit = |byte: u8| f32::from(byte) / 255.0;
                        let shown = unit(mixed[0])
                            + video * (f32::from(video_alpha) / f32::from(SOLID)) * (1.0 - unit(mixed[3]));
                        let wanted = app_sum(
                            (unit(from.0), unit(from.1)),
                            (unit(to.0), unit(to.1)),
                            (from_weight, to_weight),
                            plus,
                            video,
                        );
                        assert!(
                            (shown.min(1.0) - wanted.min(1.0)).abs() <= 1.5 / 255.0,
                            "{from:?} to {to:?} at {from_weight} + {to_weight} + {plus} over {video}: {shown} for {wanted}"
                        );
                    }
                }
            }
        }
        // Weights that are no shares of two pictures, or a colour added unevenly: not shown so.
        assert_eq!(over_video(0.8, 0.8, [0.0; 3]), None);
        assert_eq!(over_video(-0.1, 0.5, [0.0; 3]), None);
        assert_eq!(over_video(0.5, 0.0, [0.5, 0.0, 0.0]), None);
    }

    #[test]
    fn a_dissolve_from_a_slide_over_the_video_to_a_whole_picture_keeps_the_video_plane_solid() {
        // The dissolve in which a video goes: from the slide kept over the video's last picture
        // to a whole picture (solid). The video plane stays solid, and the mixed slide lets
        // through as much of the video as the dissolve still shows of the slide over it.
        let unit = |byte: u8| f32::from(byte) / 255.0;
        for step in 0..=20u8 {
            let a = f32::from(step) / 20.0;
            let (mix, video_alpha) = over_video(1.0 - a, a, [0.0; 3]).expect("a dissolve");
            assert_eq!(video_alpha, SOLID, "at {a}");
            for (slide, after) in [((0u8, 0u8), 200u8), ((64, 128), 30), ((255, 255), 120)] {
                let mut mixed = [0u8; 4];
                mix_rows(
                    &[slide.0, slide.0, slide.0, slide.1],
                    &[after, after, after, 255],
                    &mut mixed,
                    Rows { w: 1, h: 1, pitch: 4, swap: false },
                    mix,
                );
                for video in [0.0f32, 0.3, 1.0] {
                    let shown = unit(mixed[0]) + video * (1.0 - unit(mixed[3]));
                    let slide_over = unit(slide.0) + (1.0 - unit(slide.1)) * video;
                    let wanted = (1.0 - a) * slide_over + a * unit(after);
                    assert!((shown - wanted).abs() <= 1.5 / 255.0, "{slide:?} to {after} at {a} over {video}");
                }
            }
            // As the fade ends nothing of the video is let through: the new picture is whole.
            if step == 20 {
                assert_eq!(mix.alpha, [0, 65536]);
            }
        }
    }

    #[test]
    fn a_dissolve_from_a_whole_picture_to_a_slide_over_the_video_keeps_the_video_plane_solid() {
        // The dissolve in which a video comes: from a whole picture (solid) to a slide over the
        // video. The video plane stays solid at every step, and what shows is the dissolve of
        // the picture before and the slide over the video.
        let unit = |byte: u8| f32::from(byte) / 255.0;
        for step in 0..=20u8 {
            let a = f32::from(step) / 20.0;
            let (mix, video_alpha) = over_video(1.0 - a, a, [0.0; 3]).expect("a dissolve");
            assert_eq!(video_alpha, SOLID, "at {a}");
            // A solid picture before; the slide clear, half-clear grey, and solid white.
            for (before, slide) in [(200u8, (0u8, 0u8)), (30, (64, 128)), (120, (255, 255))] {
                let mut mixed = [0u8; 4];
                mix_rows(
                    &[before, before, before, 255],
                    &[slide.0, slide.0, slide.0, slide.1],
                    &mut mixed,
                    Rows { w: 1, h: 1, pitch: 4, swap: false },
                    mix,
                );
                for video in [0.0f32, 0.3, 1.0] {
                    let shown = unit(mixed[0]) + video * (1.0 - unit(mixed[3]));
                    let slide_over = unit(slide.0) + (1.0 - unit(slide.1)) * video;
                    let wanted = (1.0 - a) * unit(before) + a * slide_over;
                    assert!((shown - wanted).abs() <= 1.5 / 255.0, "{before} to {slide:?} at {a} over {video}");
                }
            }
        }
    }

    /// An object that comes on a slide over a video, with words over it: the slide without it on one
    /// plane and what [`laid_over`] makes on the next, at an alpha, show what [`mix_rows`] mixes at
    /// every step, on soft edges, shadows and all but solid slides too.
    #[test]
    fn an_object_on_a_plane_of_its_own_shows_what_the_mix_of_the_two_slides_does() {
        let over = |upper: [u8; 4], lower: [u8; 4]| -> [u8; 4] {
            let left = 255 - u32::from(upper[3]);
            std::array::from_fn(|at| upper[at] + ((u32::from(lower[at]) * left + 127) / 255) as u8)
        };
        // (A layer's colours at each alpha, multiplied by it.)
        let layer = |alpha: u8, light: u32| {
            let colour = |light: u32| ((u32::from(alpha) * light + 127) / 255) as u8;
            [colour(light), colour(255 - light), colour(90), alpha]
        };
        let alphas = [0u8, 1, 2, 5, 31, 64, 127, 128, 200, 250, 252, 253, 254, 255];
        let (mut without, mut with) = (Vec::new(), Vec::new());
        for slide in 0..=255u8 {
            for light in [(0, 0, 255), (255, 0, 0), (0, 255, 0), (255, 255, 0), (90, 200, 30), (200, 90, 255)] {
                for object in alphas {
                    for words in alphas {
                        let (slide, object, words) =
                            (layer(slide, light.0), layer(object, light.1), layer(words, light.2));
                        without.extend(over(words, slide));
                        with.extend(over(words, over(object, slide)));
                    }
                }
            }
        }
        // Next to no pixel is refused: a slide's soft edges fade on the planes.
        let count = with.len() / 4;
        let pixels = without.as_chunks::<4>().0.iter().zip(with.as_chunks::<4>().0);
        let laid: Vec<_> = pixels.map(|(without, with)| laid_pixel(*without, *with)).collect();
        let refused = laid.iter().filter(|laid| laid.is_none()).count();
        assert!(refused * 2000 < count, "{refused} of {count} pixels refused");
        let keep = |bytes: &[u8]| -> Vec<u8> {
            let kept = bytes.as_chunks::<4>().0.iter().zip(&laid).filter(|(_, laid)| laid.is_some());
            kept.flat_map(|(pixel, _)| *pixel).collect()
        };
        let (without, with) = (keep(&without), keep(&with));
        let mut laid = vec![9; with.len()];
        assert!(laid_over(&without, &with, &mut laid));
        assert!(laid.as_chunks::<4>().0.iter().all(|laid| laid[..3].iter().all(|colour| *colour <= laid[3])));
        let rows = Rows { w: with.len() / 4, h: 1, pitch: with.len(), swap: false };
        let (mut mixed, mut most) = (vec![0; with.len()], (0.0f32, String::new()));
        for shows in [0.0f32, 0.004, 0.1, 0.25, 0.5, 0.73, 0.9, 0.996, 1.0] {
            let (mix, _) = over_video(1.0 - shows, shows, [0.0; 3]).expect("a dissolve");
            mix_rows(&without, &with, &mut mixed, rows, mix);
            let pixel = |bytes: &[u8], at: usize| [f32::from(bytes[at]), f32::from(bytes[at | 3]) / 255.0];
            for at in (0..with.len()).filter(|at| at % 4 != 3) {
                let ([slide, a], [laid, u]) = (pixel(&without, at), pixel(&laid, at));
                let [mixed, m] = pixel(&mixed, at);
                for video in [0.0, 255.0] {
                    let on_planes = laid * shows + (1.0 - u * shows) * (slide + (1.0 - a) * video);
                    let apart = (on_planes - (mixed + (1.0 - m) * video)).abs();
                    if apart > most.0 {
                        most = (
                            apart,
                            format!("{:?} to {:?} at {shows}", &without[at & !3..][..4], &with[at & !3..][..4]),
                        );
                    }
                }
            }
        }
        println!("the most the two are apart: {:.2} of 255, {}", most.0, most.1);
        assert!(most.0 <= 2.0, "{:.2} apart: {}", most.0, most.1);
    }

    #[test]
    fn a_picture_moved_over_the_display_is_cut_at_its_edges() {
        let whole = |pixels: u32| pixels << 16;
        let (w, h) = (1920, 1080);
        let placed = |source: [u32; 4], onto| Some(Placed { source: source.map(whole), onto });
        assert_eq!(moved_by((w, h), (0, 0)), placed([0, 0, w, h], [0, 0, w, h]));
        assert_eq!(moved_by((w, h), (5, -7)), placed([0, 7, w - 5, h - 7], [5, 0, w - 5, h - 7]));
        assert_eq!(moved_by((w, h), (-1919, 1079)), placed([1919, 0, 1, 1], [0, 1079, 1, 1]));
        // Beside the display on any of its sides, it is not on it at all.
        for by in [(1920, 0), (-1920, 0), (0, 1080), (0, -1080), (5000, 5000), (i32::MIN, 0)] {
            assert_eq!(moved_by((w, h), by), None, "{by:?}");
        }
        // Every part of it is as large on the display as in the picture, and inside both.
        for by in [(-1000, 333), (17, 1), (-1, -1)] {
            let Placed { source, onto } = moved_by((w, h), by).expect("on the display");
            assert_eq!([source[2] >> 16, source[3] >> 16], [onto[2], onto[3]], "never drawn larger or smaller");
            assert!((source[0] >> 16) + onto[2] <= w && onto[0] + onto[2] <= w, "{by:?}");
            assert!((source[1] >> 16) + onto[3] <= h && onto[1] + onto[3] <= h, "{by:?}");
        }
    }

    #[test]
    fn a_picture_laid_moved_lies_where_the_plane_has_it() {
        // Three by two pixels: one solid, one half there, in the first row.
        let mut over = vec![0; 24];
        over[..4].copy_from_slice(&[200, 100, 0, 255]);
        over[4..8].copy_from_slice(&[64, 0, 0, 128]);
        let ground: Vec<u8> = [10, 20, 30, 255].repeat(6);
        let laid = |by, alpha| {
            let mut under = ground.clone();
            lay_moved(&mut under, &over, (3, 2), by, alpha);
            under.as_chunks::<4>().0.to_vec()
        };
        let (bare, half) = ([10, 20, 30, 255], [69, 10, 15, 255]);
        assert_eq!(laid((0, 0), SOLID), [[200, 100, 0, 255], half, bare, bare, bare, bare]);
        assert_eq!(laid((2, 1), SOLID), [bare, bare, bare, bare, bare, [200, 100, 0, 255]]);
        assert_eq!(laid((-1, 0), SOLID), [half, bare, bare, bare, bare, bare]);
        assert_eq!(laid((0, 0), 0), [bare; 6]);
        assert_eq!(laid((3, 0), SOLID), [bare; 6]);
        assert_eq!(laid((0, 0), SOLID / 2)[0], [105, 60, 15, 255]);
        // Over what is clear, it stays as clear as it was.
        let mut under = vec![0; 24];
        lay_moved(&mut under, &over, (3, 2), (0, 0), SOLID);
        assert_eq!(under, over);
    }

    /// A whole display's rows are laid in bands, each on a core: every pixel as in one of a single row.
    #[test]
    fn what_moves_is_laid_over_a_whole_display_as_over_one_row() {
        let (w, h) = (16_usize, MIX_BAND_ROWS * 5 + 3);
        let picture = |seed: usize| -> Vec<u8> {
            let pixel = |at: usize| {
                let solid = [0, 255, 90][at % 3];
                [at * 7 % 256, at * 13 % 256, at * 29 % 256, 255].map(|value| (value * solid / 255) as u8)
            };
            (0..w * h).flat_map(|at| pixel(at / 5 + seed)).collect()
        };
        let (slide, over) = (picture(1), picture(2));
        for (by, alpha) in [((0, 0), SOLID), ((-3, 70), SOLID), ((5, -70), 30_000), ((0, h as i32 - 1), SOLID)] {
            let mut whole = slide.clone();
            lay_moved(&mut whole, &over, (w as u32, h as u32), by, alpha);
            for (y, laid) in whole.chunks(w * 4).enumerate() {
                let mut row = slide[y * w * 4..][..w * 4].to_vec();
                if let Some(from) = (y as i32 - by.1).try_into().ok().filter(|from: &usize| *from < h) {
                    lay_moved(&mut row, &over[from * w * 4..][..w * 4], (w as u32, 1), (by.0, 0), alpha);
                }
                assert_eq!(laid, row, "row {y}, moved by {by:?} at {alpha}");
            }
        }
    }

    /// Two slides that differ by more than something laid over the first are not taken apart.
    #[test]
    fn a_slide_that_something_laid_over_another_cant_make_is_not_shown_on_two_planes() {
        let fits = |without: [u8; 4], with: [u8; 4]| laid_over(&without, &with, &mut [0; 4]);
        assert!(!fits([100, 100, 100, 200], [50, 50, 50, 100]), "thinner: more of the video shows");
        assert!(!fits([128, 128, 128, 128], [0, 0, 0, 128]), "darker, and as thin");
        assert!(!fits([9, 9, 9, 255], [0, 0, 0, 0]), "gone");
        assert!(fits([128, 128, 128, 128], [64, 64, 64, 191]), "something black, half there, over it");
        assert!(fits([0, 0, 0, 0], [3, 2, 1, 4]));
        assert!(fits([1, 2, 3, 255], [200, 0, 9, 255]));
        // Black half there over a dim pixel, whose one level of colour the painter rounded away.
        assert!(fits([1, 1, 1, 2], [0, 0, 0, 128]));
        assert!(!fits([22, 22, 22, 53], [4, 4, 4, 211]), "rounded too far for any one alpha");
        // One pixel of a whole display's is enough, wherever it is.
        let (without, mut with) = (vec![128; 1920 * 1080 * 4], vec![128; 1920 * 1080 * 4]);
        let mut laid = vec![1; with.len()];
        assert!(laid_over(&without, &with, &mut laid) && laid.iter().all(|value| *value == 0));
        with[1920 * 1079 * 4 + 7] = 0;
        assert!(!laid_over(&without, &with, &mut laid));
        assert!(!laid_over(&without, &with[4..], &mut laid));
    }

    #[test]
    fn a_video_kept_between_the_planes_dissolves_as_the_app_does_under_one_slide() {
        // (colour multiplied by alpha, alpha) of a pixel of each slide.
        let pixels = [(0u8, 0u8), (255, 255), (64, 128), (20, 255)];
        let unit = |byte: u8| f32::from(byte) / 255.0;
        let mut worst = 0.0f32;
        for step in 0..=8 {
            let to_weight = step as f32 / 8.0;
            let from_weight = 1.0 - to_weight;
            let (mix, video_alpha) = over_video(from_weight, to_weight, [0.0; 3]).expect("a dissolve");
            assert_eq!(video_alpha, SOLID, "the new video's plane stays solid");
            let kept =
                f32::from(between_alpha(from_weight, to_weight, [0.0; 3]).expect("a dissolve")) / f32::from(SOLID);
            for from in pixels {
                for to in pixels {
                    let mut mixed = [0u8; 4];
                    let rows = Rows { w: 1, h: 1, pitch: 4, swap: false };
                    mix_rows(&[from.0, from.0, from.0, from.1], &[to.0, to.0, to.0, to.1], &mut mixed, rows, mix);
                    for (old, new) in [(0.0f32, 1.0f32), (1.0, 0.0), (0.3, 0.6), (0.5, 0.5)] {
                        // The hardware: the slide plane, and under what it leaves clear the kept
                        // picture's plane at its alpha over the new video's.
                        let shown = unit(mixed[0]) + (1.0 - unit(mixed[3])) * (kept * old + (1.0 - kept) * new);
                        let wanted = from_weight * (unit(from.0) + (1.0 - unit(from.1)) * old)
                            + to_weight * (unit(to.0) + (1.0 - unit(to.1)) * new);
                        let off = (shown - wanted).abs();
                        if from.1 == to.1 {
                            // Two slides as solid as each other: the app's own dissolve.
                            assert!(off <= 1.5 / 255.0, "{from:?} to {to:?} at {to_weight}: {shown} for {wanted}");
                        } else {
                            // Else off by the share the notes give, a quarter of the videos'
                            // difference at most.
                            let most = from_weight * to_weight * (unit(from.1) - unit(to.1)).abs() * (old - new).abs();
                            assert!(off <= most + 1.5 / 255.0, "{from:?} to {to:?} at {to_weight}: off by {off}");
                            worst = worst.max(off);
                        }
                    }
                }
            }
        }
        assert!(worst <= 0.25 + 1.5 / 255.0, "{worst}");
        // The fade ends with the kept picture's plane clear, and begins with it solid.
        assert_eq!(between_alpha(1.0, 0.0, [0.0; 3]), Some(SOLID));
        assert_eq!(between_alpha(0.0, 1.0, [0.0; 3]), Some(0));
        // No dissolve: a fade through black or white, or weights that are no shares.
        assert_eq!(between_alpha(0.4, 0.0, [0.0; 3]), None);
        assert_eq!(between_alpha(0.6, 0.0, [0.4; 3]), None);
        assert_eq!(between_alpha(0.5, 0.5, [0.1; 3]), None);
        assert_eq!(between_alpha(1.2, -0.2, [0.0; 3]), None);
    }

    #[test]
    fn a_videos_last_picture_is_kept_between_the_planes_only_as_another_videos_first_takes_its_place() {
        assert!(keeps_between(true, true, Some(Some(1)), Some(Some(2))));
        // Not asked for; no plane for it; the same video's next picture; no picture coming with
        // the commit; none on the plane before.
        assert!(!keeps_between(false, true, Some(Some(1)), Some(Some(2))));
        assert!(!keeps_between(true, false, Some(Some(1)), Some(Some(2))));
        assert!(!keeps_between(true, true, Some(Some(1)), Some(Some(1))));
        assert!(!keeps_between(true, true, Some(Some(1)), None));
        assert!(!keeps_between(true, true, None, Some(Some(2))));
        // Two live sources have no numbers to tell them apart by: not kept.
        assert!(!keeps_between(true, true, Some(None), Some(None)));
        assert!(keeps_between(true, true, Some(None), Some(Some(2))));
    }

    #[test]
    fn a_picture_taken_off_the_plane_between_is_held_until_that_commit_has_reached_the_display() {
        let shelf = Shelf::new(vec![(), (), ()]);
        let shown = shelf.shown().clone();
        let mut between: Between<Hold> = Between::default();
        between.take(Hold::new(&shown, 0));
        assert!(between.on().is_some_and(|on| on.buffer() == 0));
        // Flips while it is on the plane let nothing go.
        between.flipped();
        assert!(shown.is(0));
        // Turned off: still read by the display until the commit that did so is on it.
        between.turn_off();
        assert!(between.on().is_none());
        assert!(shown.is(0), "let go before the display stopped reading it");
        between.flipped();
        assert!(!shown.is(0));
        // Another video's picture in its place: the one before is held the same way.
        between.take(Hold::new(&shown, 1));
        between.take(Hold::new(&shown, 2));
        assert!(shown.is(1) && shown.is(2));
        between.flipped();
        assert!(!shown.is(1) && shown.is(2));
        // The screen goes: everything is let go.
        between.clear();
        assert!(!shown.is(2));
    }

    #[test]
    fn through_a_dissolve_the_leaving_videos_picture_stays_between_the_planes_as_its_alpha_steps_down() {
        // The commits of a dissolve from video 1 to video 2, as `Screen::commit` decides them:
        // what the video's plane shows (a video's number and its buffer), the plane between.
        let shelf = Shelf::new(vec![(), (), (), ()]);
        let shown = shelf.shown().clone();
        let mut between: Between<Hold> = Between::default();
        let mut on_plane = (Some(1u64), Hold::new(&shown, 0));
        let steps = 8;
        let mut alphas = Vec::new();
        for step in 0..steps {
            let to_weight = step as f32 / steps as f32;
            let alpha = between_alpha(1.0 - to_weight, to_weight, [0.0; 3]).expect("a dissolve");
            // Each step comes with video 2's newest picture, in buffers 1 to 3 in turn.
            let coming = (Some(2u64), Hold::new(&shown, 1 + step % 3));
            let takes = keeps_between(true, true, Some(on_plane.0), Some(coming.0));
            assert_eq!(takes, step == 0, "only video 2's first picture moves video 1's last one up");
            let left = std::mem::replace(&mut on_plane, coming);
            if takes {
                between.take(left.1);
            }
            between.flipped();
            // Video 1's last picture, and no other, is on the plane between at every step.
            assert!(between.on().is_some_and(|kept| kept.buffer() == 0), "step {step}");
            assert!(shown.is(0), "step {step}: its buffer was given back while it shows");
            alphas.push(alpha);
        }
        // Solid at the first step (the screen shows what it did), then down by even steps.
        assert_eq!(alphas[0], SOLID);
        for pair in alphas.windows(2) {
            let step = i32::from(pair[0]) - i32::from(pair[1]);
            assert!((step - i32::from(SOLID) / steps as i32).abs() <= 1, "{alphas:?}");
        }
        // The end: the plane is turned off, and the picture let go once that is on the display.
        assert_eq!(between_alpha(0.0, 1.0, [0.0; 3]), Some(0));
        between.turn_off();
        assert!(between.on().is_none() && shown.is(0));
        between.flipped();
        assert!(!shown.is(0));
        // Video 2 goes on by itself: nothing is taken up again.
        assert!(!keeps_between(true, true, Some(on_plane.0), Some(Some(2))));
    }

    #[test]
    fn mixed_rows_go_into_a_buffer_with_longer_rows_and_the_other_byte_order() {
        let from = [10u8, 20, 30, 255, 0, 0, 0, 0];
        let to = [0u8, 0, 0, 0, 40, 50, 60, 255];
        let (mix, _) = over_video(1.0, 0.0, [0.0; 3]).expect("the first picture whole");
        let mut into = [9u8; 12];
        mix_rows(&from, &to, &mut into, Rows { w: 1, h: 2, pitch: 6, swap: true }, mix);
        assert_eq!(into, [30, 20, 10, 255, 9, 9, 0, 0, 0, 0, 9, 9]);
        // Too small a buffer is left alone.
        let mut short = [9u8; 7];
        mix_rows(&from, &to, &mut short, Rows { w: 1, h: 2, pitch: 6, swap: false }, mix);
        assert_eq!(short, [9u8; 7]);
    }

    #[test]
    fn a_whole_displays_rows_mixed_in_bands_are_the_rows_mixed_in_one() {
        // Rows with padding after them, the last without, and a height that does not share
        // out evenly among the bands.
        let (w, h, pitch) = (37usize, 301usize, 37 * 4 + 12);
        let picture = |seed: usize| -> Vec<u8> {
            (0..w * 4 * h).map(|at| ((at * 7 + seed * 13 + at / 97) % 256) as u8).collect()
        };
        let (from, to) = (picture(1), picture(2));
        let (mix, _) = over_video(0.3, 0.6, [0.1; 3]).expect("a sum of shares");
        for swap in [false, true] {
            let rows = Rows { w, h, pitch, swap };
            let mut banded = vec![9u8; pitch * (h - 1) + w * 4];
            let mut one = banded.clone();
            mix_rows(&from, &to, &mut banded, rows, mix);
            mix_band(&from, &to, &mut one, rows, mix);
            assert_eq!(banded, one, "swap {swap}");
            assert!(banded[pitch * (h - 1)..].iter().any(|byte| *byte != 9), "the last row is mixed");
            assert_eq!(&banded[w * 4..pitch], &[9u8; 12], "padding is left alone");
        }
    }

    /// An object that moves with more above it needs three of the four buffers, a fade or another object
    /// that moves two. Whatever the display shows and whatever is on its way to it, a click brings the next
    /// one onto planes of its own within a few refreshes, and no step asks for a buffer that never comes.
    #[test]
    fn what_moves_next_gets_its_buffers_whatever_the_display_shows() {
        const ALL: usize = 4;
        let looks: [&[usize]; 5] = [&[0], &[0, 1], &[2, 3], &[1, 3], &[0, 1, 2]];
        for (glass, coming) in looks.iter().flat_map(|glass| looks.iter().map(move |coming| (glass, coming))) {
            for needs in [2, 3] {
                let (mut on_glass, mut last) = (glass.to_vec(), coming.to_vec());
                let at = format!("{glass:?}, then {coming:?}, and {needs} more");
                let mut refreshes = 0;
                loop {
                    let mut free: Vec<usize> =
                        (0..ALL).filter(|at| !on_glass.contains(at) && !last.contains(at)).collect();
                    let step = first_step(free.len(), ALL - last.len(), needs, true);
                    let takes = match step {
                        FirstStep::Planes => needs,
                        FirstStep::OnePicture => 1,
                        FirstStep::Later => 0,
                    };
                    assert!(takes <= free.len(), "{at}: it would wait");
                    // The refresh: what was asked for last is on the display.
                    on_glass.clone_from(&last);
                    if takes > 0 {
                        free.truncate(takes);
                        last = free;
                    }
                    if step == FirstStep::Planes {
                        break;
                    }
                    refreshes += 1;
                    assert!(refreshes < 4, "{at}: never on planes of its own");
                }
            }
        }
        // Over a video no one picture lets go of three buffers that stay: the planes are asked, and refuse at
        // once. ("Later" would be the answer at every refresh, and the object never seen to move.)
        assert_eq!(first_step(1, 1, 2, false), FirstStep::Planes);
        assert_eq!(first_step(0, 1, 2, false), FirstStep::Planes);
        assert!(!comes_free(ALL, |at| at < 3, &[3]));
        // What is about to go is waited for there too.
        assert_eq!([(0, 2), (1, 3)].map(|(free, then)| first_step(free, then, 2, false)), [FirstStep::Later; 2]);
        // Beside a fade's two pictures, or another object's that moves, a third never comes free.
        assert!(comes_free(ALL, |at| at < 2, &[2]) && !comes_free(ALL, |at| at < 2, &[2, 3]));
        assert!(comes_free(ALL, |at| at < 1, &[2, 3]) && !comes_free(ALL, |at| at < 3, &[3]));
    }

    #[test]
    fn a_buffer_a_display_shows_is_not_lent_and_nobody_waits_for_one() {
        let shelf = Shelf::new(vec!['a', 'b']);
        let (first, second) = (shelf.lend().expect("one is free"), shelf.lend().expect("the other is free"));
        assert_eq!((first, second), ('a', 'b'));
        assert!(shelf.lend().is_none(), "both are out: none, at once");
        // The first goes on the display and comes back from the video: still on the glass.
        shelf.shown().show(0, true);
        shelf.give_back(0, first);
        assert!(shelf.lend().is_none(), "the one on the display is not written into");
        // The second comes back unshown: it is the one lent.
        shelf.give_back(1, second);
        assert_eq!(shelf.lend(), Some('b'));
        // Two displays show the first; it is free when both have let it go, and letting go
        // once too often changes nothing.
        shelf.shown().show(0, true);
        shelf.shown().show(0, false);
        assert!(shelf.lend().is_none());
        shelf.shown().show(0, false);
        shelf.shown().show(0, false);
        assert_eq!(shelf.lend(), Some('a'));
    }

    #[test]
    fn a_picture_taken_to_be_shown_is_not_written_before_it_is() {
        // The screens take the first buffer's picture and hold it; the video then lets the
        // buffer go for newer pictures, before any display shows it.
        let shelf = Shelf::new(vec!['a', 'b']);
        let (first, second) = (shelf.lend().expect("free"), shelf.lend().expect("free"));
        let hold = Hold::new(shelf.shown(), 0);
        assert!(hold.is(shelf.shown(), 0) && !hold.is(shelf.shown(), 1));
        shelf.give_back(0, first);
        assert!(shelf.lend().is_none(), "held to be shown: not written into");
        // The display takes it (its own count) and the hold passes to the next picture.
        shelf.shown().show(0, true);
        drop(hold);
        assert!(shelf.lend().is_none());
        shelf.shown().show(0, false);
        assert_eq!(shelf.lend(), Some('a'));
        shelf.give_back(1, second);
    }

    fn mode(w: u32, h: u32, refresh: u32) -> ModeFacts {
        ModeFacts { w, h, refresh, ..ModeFacts::default() }
    }

    /// A mode with its timing: the pixel clock in kHz, and a whole line and a whole picture.
    fn timed(w: u32, h: u32, clock: u32, htotal: u32, vtotal: u32) -> ModeFacts {
        let refresh = ((u64::from(clock) * 1000 + u64::from(htotal * vtotal) / 2) / u64::from(htotal * vtotal)) as u32;
        ModeFacts { w, h, refresh, clock, htotal, vtotal, ..ModeFacts::default() }
    }

    fn at(modes: &[ModeFacts], format: Format) -> Option<usize> {
        choose_mode(modes, format).map(|chosen| chosen.at)
    }

    #[test]
    fn a_display_runs_at_1080p60_when_it_offers_it_else_at_its_own_mode() {
        let preferred = |facts: ModeFacts| ModeFacts { preferred: true, ..facts };
        // A 4K television: 1080p60, not the 4K it is made for.
        let tv = [preferred(mode(3840, 2160, 60)), mode(1920, 1080, 50), mode(1920, 1080, 60)];
        assert_eq!(at(&tv, Format::Usual), Some(2));
        // A small panel that has no 1080p: its own mode, wherever it is in the list.
        let panel = [mode(800, 600, 60), preferred(mode(1024, 768, 60))];
        assert_eq!(at(&panel, Format::Usual), Some(1));
        // None marked: the first.
        assert_eq!(at(&[mode(1280, 720, 60), mode(640, 480, 60)], Format::Usual), Some(0));
        assert_eq!(choose_mode(&[], Format::Usual), None);
        // Of 59.94 and 60, which the kernel both calls 60: the one that is 60.
        let both = [timed(1920, 1080, 148_352, 2200, 1125), timed(1920, 1080, 148_500, 2200, 1125)];
        assert_eq!(at(&both, Format::Usual), Some(1));
        assert_eq!(at(&both[..1], Format::Usual), Some(0));
    }

    #[test]
    fn an_interlaced_mode_is_taken_only_when_there_is_no_other() {
        let interlaced = |facts: ModeFacts| ModeFacts { interlaced: true, ..facts };
        let old_tv = [interlaced(mode(1920, 1080, 60)), mode(1280, 720, 60)];
        assert_eq!(at(&old_tv, Format::Usual), Some(1));
        assert_eq!(at(&[interlaced(mode(1920, 1080, 60))], Format::Usual), Some(0));
        assert_eq!(at(&old_tv, Format::Auto), Some(1));
    }

    /// What a video switcher offers on an HDMI input (read from one on 18 Dec 2026): 1080p60
    /// marked as its own, and every other rate beside it.
    fn switcher() -> Vec<ModeFacts> {
        vec![
            ModeFacts { preferred: true, ..timed(1920, 1080, 148_500, 2200, 1125) },
            timed(1920, 1080, 148_352, 2200, 1125),
            timed(1920, 1080, 148_500, 2640, 1125),
            timed(1920, 1080, 74_250, 2200, 1125),
            timed(1920, 1080, 74_176, 2200, 1125),
            timed(1920, 1080, 74_250, 2640, 1125),
            timed(1920, 1080, 74_250, 2750, 1125),
            timed(1920, 1080, 74_176, 2750, 1125),
            ModeFacts { interlaced: true, ..timed(1920, 1080, 74_250, 2200, 1125) },
            timed(1280, 720, 74_250, 1650, 750),
            timed(1280, 720, 74_176, 1650, 750),
        ]
    }

    #[test]
    fn a_chosen_format_is_matched_by_its_exact_clock() {
        let modes = switcher();
        // 23.976 and 24 are the same size and the same rounded rate: the clock tells them apart.
        assert_eq!(modes[7].refresh, modes[6].refresh);
        assert_eq!((modes[7].millihertz(), modes[6].millihertz()), (23_976, 24_000));
        let chosen = |name: &str| choose_mode(&modes, Format::parse(name).expect(name));
        assert_eq!(chosen("1080p23.98"), Some(ChosenMode { at: 7, as_asked: true }));
        assert_eq!(chosen("1080p23.976"), Some(ChosenMode { at: 7, as_asked: true }));
        assert_eq!(modes[7].clock, 74_176);
        assert_eq!(chosen("1080p24"), Some(ChosenMode { at: 6, as_asked: true }));
        assert_eq!(modes[6].clock, 74_250);
        // The same clock is not the same format: 29.97 is 74176 kHz too, and 25 and 30 are 74250.
        assert_eq!(chosen("1080p29.97").map(|chosen| chosen.at), Some(4));
        assert_eq!(chosen("1080p30").map(|chosen| chosen.at), Some(3));
        assert_eq!(chosen("1080p25").map(|chosen| chosen.at), Some(5));
        assert_eq!(chosen("1080p59.94").map(|chosen| chosen.at), Some(1));
        assert_eq!(chosen("1080p60").map(|chosen| chosen.at), Some(0));
        assert_eq!(chosen("1080p50").map(|chosen| chosen.at), Some(2));
        assert_eq!(chosen("720p59.94").map(|chosen| chosen.at), Some(10));
        // Never the interlaced one, and one it does not offer is the usual mode, said as such.
        assert_eq!(chosen("2160p30"), Some(ChosenMode { at: 0, as_asked: false }));
        assert_eq!(chosen("720p24"), Some(ChosenMode { at: 0, as_asked: false }));
    }

    #[test]
    fn auto_is_the_mode_the_device_says_it_is_made_for() {
        // A switcher marks 1080p60 whatever its own standard is.
        assert_eq!(at(&switcher(), Format::Auto), Some(0));
        // A 4K television: its 4K, where nothing chosen stays at 1080p60.
        let preferred = |facts: ModeFacts| ModeFacts { preferred: true, ..facts };
        let tv = [mode(1920, 1080, 60), preferred(mode(3840, 2160, 30))];
        assert_eq!(at(&tv, Format::Auto), Some(1));
        assert_eq!(at(&tv, Format::Usual), Some(0));
        // None marked: the first that is not interlaced.
        assert_eq!(at(&[mode(1280, 720, 60), mode(640, 480, 60)], Format::Auto), Some(0));
    }

    #[test]
    fn a_format_is_read_from_its_name_and_named_again() {
        assert_eq!(Format::parse("auto"), Some(Format::Auto));
        assert_eq!(Format::parse(" Auto "), Some(Format::Auto));
        assert_eq!(Format::parse("1080p23.98"), Some(Format::Chosen { w: 1920, h: 1080, millihertz: 23_976 }));
        assert_eq!(Format::parse("1080P23.976"), Format::parse("1080p23.98"));
        assert_eq!(Format::parse("1080p24"), Some(Format::Chosen { w: 1920, h: 1080, millihertz: 24_000 }));
        assert_eq!(Format::parse("720p59.94"), Some(Format::Chosen { w: 1280, h: 720, millihertz: 59_940 }));
        assert_eq!(Format::parse("2160p29.97"), Some(Format::Chosen { w: 3840, h: 2160, millihertz: 29_970 }));
        for name in ["auto", "1080p23.98", "1080p24", "1080p29.97", "1080p59.94", "1080p60", "720p50"] {
            assert_eq!(Format::parse(name).and_then(|format| format.name()).as_deref(), Some(name));
        }
        assert_eq!(Format::Usual.name(), None);
        for name in ["", "1080i59.94", "1080p", "1080p23.5", "1080p0", "999p60", "p60", "1080p-24", "1080p1e9"] {
            assert_eq!(Format::parse(name), None, "{name}");
        }
    }

    /// What the display hardware shows of one value (a colour, or a key's grey; from 0 to 1)
    /// of planes over black, lowest first: each a value multiplied by its pixel's alpha
    /// already, that alpha where the plane's format counts it (`None` where it does not), and
    /// the plane's own alpha.
    fn stacked(planes: &[(f64, Option<f64>, u16)]) -> f64 {
        planes.iter().fold(0.0, |under, &(value, pixel, plane)| {
            let plane = f64::from(plane) / f64::from(SOLID);
            value * plane + under * (1.0 - pixel.unwrap_or(1.0) * plane)
        })
    }

    #[test]
    fn a_keys_mirrors_show_the_fills_alpha_at_every_step_of_a_dissolve() {
        // Two pixels' alphas of the picture a dissolve starts from and of the one it goes to.
        for (a_from, a_to) in [(0.0, 1.0), (1.0, 0.0), (0.75, 0.25), (0.2, 0.9), (1.0, 1.0), (0.0, 0.0), (0.5, 0.5)] {
            for step in 0..=24 {
                let t = f64::from(step) / 24.0;
                // As the screens fade two whole pictures: their plain bytes on two planes, at
                // the alphas that make the app's own sum of the two (`alphas`). The fill's
                // alpha in that sum is the two alphas in the same shares.
                let planes = alphas(1.0 - t as f32, t as f32, [0.0; 3]).expect("a dissolve");
                let fill_alpha = a_from * (1.0 - t) + a_to * t;
                let key = stacked(&[(a_from, None, planes.from), (a_to, None, planes.to)]);
                assert!((key - fill_alpha).abs() < 0.5 / 255.0, "{a_from} to {a_to} at {t}: {key} for {fill_alpha}");
                // As a picture is laid over another with its pixels' alphas counted, at a plane
                // alpha of t (B over A): the fill's alpha is aB t + aA (1 - aB t), and the
                // mirrors, laid and read the same way, come to that very number.
                let plane = (t * f64::from(SOLID)).round() as u16;
                let t = f64::from(plane) / f64::from(SOLID);
                let over = a_to * t + a_from * (1.0 - a_to * t);
                let key = stacked(&[(a_from, Some(a_from), SOLID), (a_to, Some(a_to), plane)]);
                assert!((key - over).abs() < 1e-9, "{a_from} under {a_to} at {t}: {key} for {over}");
            }
        }
        // A video under a slide has no alpha of its own: its mirror is solid white, and the
        // key is white wherever the video shows whole, whatever the slide over it.
        for a_slide in [0.0, 0.3, 1.0] {
            assert!((stacked(&[(1.0, None, SOLID), (a_slide, Some(a_slide), SOLID)]) - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn a_mirror_is_white_at_each_pixels_own_alpha() {
        // Two rows of two pixels, the fill's rows 12 bytes apart and the mirror's 10.
        let fill = [10, 20, 30, 40, 0, 0, 0, 0, 9, 9, 9, 9, 200, 100, 50, 255, 1, 2, 3, 128];
        let mut mirror = [7u8; 18];
        mirror_rows(&fill, 12, &mut mirror, 2, 2, 10);
        assert_eq!(mirror, [40, 40, 40, 40, 0, 0, 0, 0, 7, 7, 255, 255, 255, 255, 128, 128, 128, 128]);
        // A buffer too small for the picture is left as it is.
        let mut small = [7u8; 15];
        mirror_rows(&fill, 12, &mut small, 2, 2, 10);
        assert_eq!(small, [7u8; 15]);
        // Colours as they are become colours multiplied by their alpha; a solid pixel stays.
        let mut read = [255, 128, 0, 128, 10, 20, 30, 255, 200, 200, 200, 0];
        premultiply(&mut read);
        assert_eq!(read, [128, 64, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn a_video_that_comes_or_goes_on_a_see_through_screen_is_the_apps_sum_on_the_fill_and_the_key() {
        // (colour multiplied by alpha, alpha) of a pixel: clear, solid white, half-clear grey,
        // solid dark, a soft edge.
        let pixels = [(0u8, 0u8), (255, 255), (64, 128), (20, 255), (30, 51)];
        let unit = |byte: u8| f32::from(byte) / 255.0;
        let plane = |alpha: u16| f32::from(alpha) / f32::from(SOLID);
        for step in 0..=8 {
            let t = step as f32 / 8.0;
            for whole in pixels {
                for slide in pixels {
                    // The video comes: (1 - t) of a whole picture, t of the slide over the video.
                    // Then it goes: (1 - t) of the slide over the video, t of a whole picture.
                    for comes in [true, false] {
                        let (from, to) = if comes { (whole, slide) } else { (slide, whole) };
                        let made =
                            if comes { video_comes(1.0 - t, t, [0.0; 3]) } else { video_goes(1.0 - t, t, [0.0; 3]) };
                        let (mix, video_alpha) = made.expect("a dissolve");
                        let (from_bytes, to_bytes) = ([from.0, from.0, from.0, from.1], [to.0, to.0, to.0, to.1]);
                        let (mut mixed, mut mirror) = ([0u8; 4], [0u8; 4]);
                        mix_rows(&from_bytes, &to_bytes, &mut mixed, Rows { w: 1, h: 1, pitch: 4, swap: false }, mix);
                        mirror_mix_rows(&from_bytes, &to_bytes, &mut mirror, 1, 1, 4, mix);
                        // How much of the fade is the side with the video under it.
                        let with_video = if comes { t } else { 1.0 - t };
                        let under = with_video * (1.0 - unit(slide.1));
                        for video in [0.0f32, 0.5, 1.0] {
                            let shown = unit(mixed[0]) + (1.0 - unit(mixed[3])) * plane(video_alpha) * video;
                            let wanted =
                                (1.0 - with_video) * unit(whole.0) + with_video * unit(slide.0) + under * video;
                            assert!(
                                (shown - wanted).abs() <= 1.5 / 255.0,
                                "fill, {whole:?} and {slide:?} at {t} (comes: {comes}) over {video}: {shown} for {wanted}"
                            );
                        }
                        // The key: white where the video is, under the mirror, at the same alpha.
                        let key = unit(mirror[0]) + (1.0 - unit(mirror[3])) * plane(video_alpha);
                        let wanted = (1.0 - with_video) * unit(whole.1) + with_video * unit(slide.1) + under;
                        assert!(
                            (key - wanted).abs() <= 1.5 / 255.0,
                            "key, {whole:?} and {slide:?} at {t} (comes: {comes}): {key} for {wanted}"
                        );
                        // Beside the video (one fitted inside the screen): the mirror alone.
                        let beside = (1.0 - with_video) * unit(whole.1) + with_video * unit(slide.1);
                        assert!((unit(mirror[0]) - beside).abs() <= 1.5 / 255.0, "beside the video at {t}");
                    }
                }
            }
        }
        assert_eq!(video_comes(0.8, 0.8, [0.0; 3]), None);
        assert_eq!(video_goes(0.5, 0.5, [0.1; 3]), None);
    }

    #[test]
    fn the_mirror_of_two_slides_mixed_over_a_video_is_the_mixs_own_alpha() {
        // Two rows of one pixel, the mirror's rows 6 bytes apart.
        let (from, to) = ([10, 20, 30, 40, 200, 100, 50, 255], [0, 0, 0, 0, 1, 2, 3, 128]);
        for (from_weight, to_weight) in [(1.0, 0.0), (0.75, 0.25), (0.5, 0.5), (0.0, 1.0)] {
            let (mix, _) = over_video(from_weight, to_weight, [0.0; 3]).expect("a dissolve");
            let mut mixed = [0u8; 8];
            mix_rows(&from, &to, &mut mixed, Rows { w: 1, h: 2, pitch: 4, swap: false }, mix);
            let mut mirror = [7u8; 10];
            mirror_mix_rows(&from, &to, &mut mirror, 1, 2, 6, mix);
            let (first, second) = (mixed[3], mixed[7]);
            assert_eq!(mirror, [first, first, first, first, 7, 7, second, second, second, second]);
        }
        // A buffer too small for the picture is left as it is.
        let mut small = [7u8; 9];
        mirror_mix_rows(&from, &to, &mut small, 1, 2, 6, over_video(0.5, 0.5, [0.0; 3]).expect("a dissolve").0);
        assert_eq!(small, [7u8; 9]);
    }

    #[test]
    fn the_keys_refreshes_are_steered_onto_the_fills() {
        let period = 16_667;
        // As measured on a Raspberry Pi 5 at 1080p60: 4.4 ms after the fill's, lit together.
        assert_eq!(phase_us(1_000_000, 1_004_401, period), 4401);
        assert_eq!(phase_us(1_000_000, 1_000_000 + 3 * period - 250, period), -250);
        assert_eq!(phase_us(1_000_000, 999_000, period), -1000);
        assert_eq!(frames_apart(1_000_000, 1_004_401, period), 0);
        assert_eq!(frames_apart(1_000_000, 1_000_000 + period + 8, period), 1);
        assert_eq!(frames_apart(1_000_000, 1_000_100 - period, period), -1);
        // Lit at once after a refresh of the fill's it came 3348 after: lit 13319 after, it
        // comes with it (the measurement found 13300).
        let delay = steer_delay_us(0, 3348, period);
        assert_eq!(delay, 13_319);
        // What is left is taken off the next time, and a delay stays within one refresh.
        assert_eq!(steer_delay_us(delay, 80, period), 13_239);
        assert_eq!(steer_delay_us(100, 300, period), period - 200);
        // At 23.976 a refresh is 41.7 ms.
        let film = ModeFacts { clock: 74_176, htotal: 2750, vtotal: 1125, ..ModeFacts::default() }.period_us();
        assert_eq!(film, 41_708);
        assert_eq!(steer_delay_us(0, 4041, film), 37_667);
        // The tries, as measured on a Raspberry Pi 5 at 23.976: the first at once, then aimed
        // by where a delay of nothing lands. A try held up (4156 where 0 was aimed at) changes
        // nothing; one that came sooner than any before it is the new aim.
        assert_eq!(steer_next_us(&[], film), 0);
        assert_eq!(steer_next_us(&[(0, 2961)], film), 38_747);
        assert_eq!(steer_next_us(&[(0, 2961), (38_747, 4156)], film), 38_747);
        assert_eq!(steer_next_us(&[(0, 4235), (37_473, -1102)], film), 38_575);
        assert_eq!(steer_next_us(&[(0, 4235), (37_473, -1102), (38_575, 2000)], film), 38_575);
        // At 60 every try lands alike, and what is left is taken off.
        assert_eq!(steer_next_us(&[(0, 4116), (12_551, 151)], period), 12_551);
        assert_eq!(steer_next_us(&[(0, 4116), (12_551, -150)], period), 12_701);
    }

    #[test]
    fn a_commit_for_both_is_not_made_just_before_a_refresh_of_either() {
        let (period, blank) = (16_667, 667);
        // In step: far from the next refresh nothing waits.
        assert_eq!(pair_wait_us(5000, 0, period, blank), 0);
        // Within the guard and one blanking before it: until one blanking and a little past it.
        assert_eq!(pair_wait_us(period - 1000, 0, period, blank), 1000 + 867);
        assert_eq!(pair_wait_us(period - 2100, 0, period, blank), 2100 + 867);
        assert_eq!(pair_wait_us(period - 2200, 0, period, blank), 0);
        // The key's a little after the fill's, or before: until past the later one's.
        assert_eq!(pair_wait_us(period - 1000, 50, period, blank), 1000 + 50 + 867);
        assert_eq!(pair_wait_us(period - 1000, -50, period, blank), 1000 + 867);
        // Just after both, within a blanking (the time said may be its other end): until past.
        assert_eq!(pair_wait_us(300, 50, period, blank), 617);
        assert_eq!(pair_wait_us(1000, 50, period, blank), 0);
        // At 23.976 the blanking is 1668 µs: 3.2 ms before a refresh to 1.9 ms after it.
        let film = ModeFacts { h: 1080, clock: 74_176, htotal: 2750, vtotal: 1125, ..ModeFacts::default() };
        assert_eq!((film.period_us(), film.blank_us()), (41_708, 1668));
        assert_eq!(pair_wait_us(41_708 - 3000, -170, 41_708, 1668), 3000 + 1868);
        assert_eq!(pair_wait_us(20_000, -170, 41_708, 1668), 0);
        // Not in step (4.4 ms apart): each refresh is waited past, and never beyond a refresh.
        assert_eq!(pair_wait_us(8000, 4400, period, blank), 0);
        assert!(pair_wait_us(period - 1000, 4400, period, blank) <= period);
    }

    /// Two whole pictures over a video's on a Raspberry Pi 4 only as far as it was measured.
    #[test]
    fn a_raspberry_pi_4_shows_a_slide_apart_up_to_1080p60() {
        // 1080p60 and 59.94, 1080p30, 4K at 30 and at 60.
        let clocks = [148_500, 148_352, 74_250, 297_000, 594_000];
        assert_eq!(clocks.map(|clock| slides_apart(true, clock)), [true, true, true, false, false]);
        assert!(clocks.into_iter().all(|clock| slides_apart(false, clock)));
    }

    /// An object that moves has a plane of its own as far as that was measured, a plain one too.
    #[test]
    fn an_object_moves_on_planes_only_as_far_as_measured() {
        let ways = [(false, false), (true, false), (false, true), (true, true)];
        let shown = |measured, between| ways.map(|(above, video)| shows_moved(above, video, measured, between));
        assert_eq!(shown(slides_apart(true, 148_500), true), [true, true, true, false]);
        assert_eq!(shown(slides_apart(true, 297_000), true), [false; 4]);
        assert_eq!(shown(slides_apart(false, 594_000), true), [true, true, true, false]);
        // Without a plane between two others, only a plain one.
        assert_eq!(shown(true, false), [true, false, false, false]);
    }

    #[test]
    fn a_pair_is_given_the_planes_its_computer_delivers() {
        // A Raspberry Pi 5: three and three at 1080p60. A Raspberry Pi 4: up to 1080p30.
        assert_eq!(pair_planes(false, 148_500), 3);
        assert_eq!(pair_planes(true, 148_500), 1);
        assert_eq!(pair_planes(true, 148_352), 1);
        assert_eq!(pair_planes(true, 74_250), 3);
        assert_eq!(pair_planes(true, 74_176), 3);
        // A slow display waits longer for its flips than a tenth of a second.
        let ms = std::time::Duration::from_millis;
        assert_eq!(flip_wait(ms(10)), ms(100));
        assert_eq!(flip_wait(std::time::Duration::from_micros(16_667)), std::time::Duration::from_micros(100_002));
        assert_eq!(flip_wait(std::time::Duration::from_micros(41_708)), std::time::Duration::from_micros(250_248));
    }

    #[test]
    fn a_plane_is_given_the_painters_bytes_as_they_are_where_it_takes_them() {
        assert_eq!(whole_format(&[XRGB8888, XBGR8888]), Some(WholeFormat { fourcc: XBGR8888, swap: false }));
        assert_eq!(whole_format(&[XRGB8888]), Some(WholeFormat { fourcc: XRGB8888, swap: true }));
        assert_eq!(whole_format(&[fourcc(b"NV12")]), None);
    }

    #[test]
    fn three_planes_are_shown_only_where_every_video_plane_takes_them() {
        let (slides, two, both) = ([XRGB8888, ARGB8888], [XRGB8888, NV12], [XRGB8888, NV12, YUV420]);
        assert!(all_show_three_planes([&both[..], &both[..]].into_iter()));
        // (A plane that takes no video at all, a pointer's, does not count.)
        assert!(all_show_three_planes([&both[..], &slides[..]].into_iter()));
        assert!(!all_show_three_planes([&both[..], &two[..]].into_iter()), "one plane takes two only");
        assert!(!all_show_three_planes([&slides[..]].into_iter()), "no plane takes a video");
        assert!(!all_show_three_planes(std::iter::empty()));
        assert_eq!(YUV420, 0x3231_5559);
    }

    #[test]
    fn rows_are_copied_to_the_buffers_pitch_and_swapped_when_asked() {
        // Two pixels a row, two rows; the buffer's rows are twelve bytes apart.
        let picture = [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
        let mut buffer = [0u8; 24];
        copy_rows(&picture, &mut buffer, 2, 2, 12, false);
        assert_eq!(buffer[..8], picture[..8]);
        assert_eq!(buffer[12..20], picture[8..]);
        assert_eq!(buffer[8..12], [0; 4], "the padding is left alone");
        copy_rows(&picture, &mut buffer, 2, 2, 12, true);
        assert_eq!(buffer[..8], [3, 2, 1, 255, 6, 5, 4, 255]);
        // A buffer too small for the picture is left as it was.
        let mut small = [9u8; 12];
        copy_rows(&picture, &mut small, 2, 2, 8, false);
        assert_eq!(small, [9; 12]);
        // The last row needs no padding after it.
        let mut tight = [0u8; 20];
        copy_rows(&picture, &mut tight, 2, 2, 12, false);
        assert_eq!(tight[12..], picture[8..]);
    }

    /// What two planes over black show of a pixel, as the hardware mixes them.
    fn shown(alphas: Alphas, from: f32, to: f32) -> f32 {
        let (a_from, a_to) = (f32::from(alphas.from) / 65535.0, f32::from(alphas.to) / 65535.0);
        to * a_to + (1.0 - a_to) * from * a_from
    }

    #[test]
    fn plane_alphas_show_the_apps_own_sum_of_the_two_pictures() {
        for step in 0..=20 {
            let a = step as f32 / 20.0;
            // A dissolve, and a fade (each over black): `sp_render::blend_weights`.
            for (from_weight, to_weight) in [(1.0 - a, a), ((1.0 - a) * (1.0 - a), a)] {
                let alphas = alphas(from_weight, to_weight, [0.0; 3]).expect("two planes show it");
                for (from, to) in [(1.0, 0.0), (0.0, 1.0), (0.3, 0.8), (1.0, 1.0)] {
                    let wanted = from_weight * from + to_weight * to;
                    assert!((shown(alphas, from, to) - wanted).abs() < 1e-3, "at {a}: {alphas:?}");
                }
            }
        }
        // Through black: one picture at a time.
        assert_eq!(alphas(0.5, 0.0, [0.0; 3]), Some(Alphas { from: 32768, to: 0 }));
        assert_eq!(alphas(0.0, 1.0, [0.0; 3]), Some(Alphas { from: 0, to: SOLID }));
    }

    #[test]
    fn a_step_two_planes_cannot_show_is_refused() {
        // Through white adds white.
        assert_eq!(alphas(0.5, 0.0, [0.5; 3]), None);
        // More of the lower picture than the upper leaves.
        assert_eq!(alphas(0.8, 0.6, [0.0; 3]), None);
        assert_eq!(alphas(0.2, 1.0, [0.0; 3]), None);
        assert_eq!(alphas(1.2, 0.0, [0.0; 3]), None);
    }

    #[test]
    fn a_videos_pictures_wait_in_order_and_the_oldest_is_passed_over_when_the_display_is_behind() {
        let mut waiting = Waiting::default();
        // The display shows the video: each picture is shown in turn.
        assert_eq!(waiting.put(1, 7, |_| true, 2), 0);
        assert_eq!(waiting.put(2, 7, |_| true, 2), 0);
        assert_eq!(waiting.next(Some(7)), Some(1));
        assert_eq!(waiting.put(3, 7, |_| true, 2), 0);
        // A third while two wait: the oldest is passed over, and said.
        assert_eq!(waiting.put(4, 7, |_| true, 2), 1);
        assert_eq!((waiting.next(Some(7)), waiting.next(Some(7)), waiting.next(Some(7))), (Some(3), Some(4), None));
        // Nothing of another video's, or of a source that puts none out, is taken from here.
        waiting.put(5, 7, |_| true, 2);
        assert_eq!((waiting.next(Some(8)), waiting.next(None)), (None, None));
        assert!(waiting.is_of(Some(7)) && !waiting.is_of(Some(8)) && !waiting.is_of(None));
    }

    /// A video that changes its size part way: pictures are (number, height). The display is
    /// asked for one size at a time; a picture of the other waits for the look that places it.
    #[test]
    fn a_picture_of_another_size_waits_for_the_look_that_places_it() {
        let mut waiting = Waiting::default();
        let small = |picture: &(u32, u32)| picture.1 == 720;
        let large = |picture: &(u32, u32)| picture.1 == 1080;
        for picture in [(1, 720), (2, 720), (3, 1080)] {
            waiting.put(picture, 5, |_| true, 4);
        }
        assert_eq!(waiting.next_that(Some(5), small), Some((1, 720)));
        assert_eq!(waiting.next_that(Some(5), small), Some((2, 720)));
        // The large one is not shown as a small one is placed; it stays.
        assert_eq!(waiting.next_that(Some(5), small), None);
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting.next_that(Some(6), large), None, "another video's look takes none");
        assert_eq!(waiting.next_that(Some(5), large), Some((3, 1080)));
        // Once the look places the new size, pictures of the old one still waiting are let go.
        for picture in [(4, 720), (5, 1080), (6, 1080)] {
            waiting.put(picture, 5, |_| true, 4);
        }
        assert_eq!(waiting.next_that(Some(5), large), Some((5, 1080)));
        assert_eq!(waiting.next_that(Some(5), large), Some((6, 1080)));
        assert_eq!(waiting.len(), 0);
    }

    #[test]
    fn only_the_newest_picture_waits_for_a_display_that_does_not_show_the_video() {
        let mut waiting = Waiting::default();
        for picture in 1..=5 {
            // (None is counted as passed over: the display was not showing them.)
            assert_eq!(waiting.put(picture, 7, |_| false, 2), 0);
        }
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting.next(Some(7)), Some(5));
        // The display went back to a whole picture while two waited.
        waiting.put(6, 7, |_| true, 2);
        waiting.put(7, 7, |_| true, 2);
        waiting.keep_newest();
        assert_eq!(waiting.newest(), Some((7, &7)));
        assert_eq!((waiting.next(Some(7)), waiting.next(Some(7))), (Some(7), None));
        assert_eq!(waiting.newest(), None);
    }

    #[test]
    fn another_videos_pictures_do_not_take_the_place_of_the_shown_videos() {
        let mut waiting = Waiting::default();
        let shows_7 = |feed: u64| feed == 7;
        waiting.put(1, 7, shows_7, 2);
        // A second video plays too (a fade to it is on its way): the display shows the first.
        assert_eq!(waiting.put(100, 8, shows_7, 2), 0);
        waiting.put(2, 7, shows_7, 2);
        assert_eq!((waiting.next(Some(7)), waiting.next(Some(7))), (Some(1), Some(2)));
        // The display turns to the second: its pictures are the ones that wait from then on.
        let shows_8 = |feed: u64| feed == 8;
        waiting.put(3, 7, shows_8, 2);
        assert!(waiting.is_of(Some(7)));
        waiting.put(101, 8, shows_8, 2);
        assert!(waiting.is_of(Some(8)));
        assert_eq!((waiting.next(Some(7)), waiting.next(Some(8))), (None, Some(101)));
    }

    /// A display and a video's player, for [`Lead`]: the display's refreshes come every
    /// `period`, it takes a commit until `commit` before one, and shows the pictures that wait
    /// in their order, one for each refresh, two waiting at most (as `Flips` does). The player
    /// puts a picture out `lead` before its sound is heard, by the lead it was last told
    /// when it put the one before out, and `held(n)` seconds later than that. Gives, for
    /// each picture shown, when it was (seconds) and how long after its sound; and how many
    /// were passed over.
    fn played(
        period: f64,
        between: f64,
        sound_at: f64,
        seconds: f64,
        held: impl Fn(usize) -> f64,
        lead: impl FnMut(f64, f64, bool) -> Led,
    ) -> (Vec<(f64, f64)>, usize) {
        played_from(0.0, period, between, sound_at, seconds, held, lead)
    }

    /// As [`played`], with the lead the player is told before any picture has reached the
    /// display.
    fn played_from(
        first_lead: f64,
        period: f64,
        between: f64,
        sound_at: f64,
        seconds: f64,
        held: impl Fn(usize) -> f64,
        mut lead: impl FnMut(f64, f64, bool) -> Led,
    ) -> (Vec<(f64, f64)>, usize) {
        let commit = 0.0015;
        let refresh_from = |at: f64| (at / period).ceil() * period;
        let sound = |n: usize| 1.0 + sound_at + n as f64 * between;
        let mut waiting = Waiting::<usize>::default();
        let (mut in_flight, mut pass_over, mut passed_over, mut crowded) = (None::<(usize, f64)>, false, 0, false);
        let mut put_out = Vec::<f64>::new();
        let (mut told, mut next_lead) = (first_lead, first_lead);
        let mut shown = Vec::new();
        let mut now = 0.0f64;
        while now < seconds {
            let n = put_out.len();
            let comes = (sound(n) - next_lead).max(put_out.last().copied().unwrap_or(0.0)) + held(n);
            let flips = in_flight.map_or(f64::INFINITY, |(_, at)| at);
            if flips <= comes {
                now = flips;
                let (picture, _) = in_flight.take().expect("a commit in flight");
                let led = lead(now - put_out[picture], now - sound(picture), std::mem::take(&mut crowded));
                told = led.lead;
                pass_over |= led.pass_over;
                shown.push((now, now - sound(picture)));
            } else {
                now = comes;
                put_out.push(now);
                // (The next picture's time to go out is worked out now, as the player does.)
                next_lead = told;
                if std::mem::take(&mut pass_over) {
                    passed_over += 1;
                } else {
                    let over = waiting.put(n, 1, |_| true, 2);
                    passed_over += over;
                    crowded |= over > 0;
                }
            }
            if in_flight.is_none()
                && let Some(picture) = waiting.next(Some(1))
            {
                in_flight = Some((picture, refresh_from(now + commit)));
            }
        }
        (shown, passed_over)
    }

    /// The least and the most of how long after their sound the pictures shown from `from`
    /// seconds on were, and how many times that changed by more than a third of `period` from
    /// one picture to the next.
    fn spread(shown: &[(f64, f64)], from: f64, period: f64) -> (f64, f64, usize) {
        let late: Vec<f64> = shown.iter().filter(|(at, _)| *at >= from).map(|(_, after)| *after).collect();
        let least = late.iter().copied().fold(f64::INFINITY, f64::min);
        let most = late.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (least, most, late.windows(2).filter(|pair| (pair[1] - pair[0]).abs() > period / 3.0).count())
    }

    /// A picture's small unevenness in going out, the same every run: up to `most` seconds.
    fn uneven(n: usize, most: f64) -> f64 {
        ((n as u64).wrapping_mul(2_654_435_761) >> 7) as f64 % 1000.0 / 1000.0 * most
    }

    #[test]
    fn a_lead_taken_from_the_way_of_pictures_put_out_by_it_goes_round_and_round() {
        // What was: the smoothed way alone. A 23.976 fps video at 1080p23.976 is shown a
        // refresh late, then a refresh early, for as long as it plays.
        let period = 1001.0 / 24000.0;
        let mut way = Smoothed::default();
        let (shown, passed_over) = played(
            period,
            period,
            0.019,
            120.0,
            |_| 0.0,
            |after, _, _| Led { lead: way.add(after).max(0.0), pass_over: false },
        );
        let (least, most, steps) = spread(&shown, 20.0, period);
        assert!(most - least > period * 0.9, "{least} {most}");
        assert!(steps >= 8, "{steps}");
        assert!(passed_over >= 4, "{passed_over}");
    }

    #[test]
    fn a_video_with_a_picture_for_every_refresh_is_shown_by_the_refresh_nearest_its_sound_and_stays() {
        for period in [1001.0 / 24000.0, 1.0 / 30.0, 1.0 / 60.0] {
            for step in 0..16 {
                let sound_at = period * f64::from(step) / 16.0;
                let mut lead = Lead::default();
                let (shown, passed_over) = played(
                    period,
                    period,
                    sound_at,
                    150.0,
                    |n| uneven(n, 0.002),
                    |way, after, crowded| lead.reached(way, Some(after), period, crowded),
                );
                let (least, most, steps) = spread(&shown, 3.0, period);
                assert!(most - least < 0.001, "{period} {step}: {least} {most}");
                assert_eq!(steps, 0, "{period} {step}");
                assert!(most <= period * 0.51 && least >= -period * 0.61, "{period} {step}: {least} {most}");
                assert!(passed_over <= 1, "{period} {step}: {passed_over}");
                assert!(lead.lands().is_some());
            }
        }
    }

    #[test]
    fn a_video_at_half_the_displays_rate_is_shown_by_the_refresh_nearest_its_sound() {
        let period = 1.0 / 60.0;
        for step in 0..8 {
            let mut lead = Lead::default();
            let sound_at = period * f64::from(step) / 8.0;
            let (shown, passed_over) = played(
                period,
                period * 2.0,
                sound_at,
                60.0,
                |n| uneven(n, 0.002),
                |way, after, crowded| lead.reached(way, Some(after), period, crowded),
            );
            let (least, most, steps) = spread(&shown, 3.0, period);
            assert!(most - least < 0.001 && steps == 0, "{step}: {least} {most} {steps}");
            assert!(most <= period * 0.51 && least >= -period * 0.61, "{step}: {least} {most}");
            assert!(passed_over <= 1, "{step}: {passed_over}");
        }
    }

    #[test]
    fn a_look_over_a_playing_video_waits_for_its_picture_but_not_past_the_refresh() {
        use std::time::Duration;
        let (period, us) = (Duration::from_micros(41_708), Duration::from_micros);
        // The picture comes 0.375 of a refresh after the last one (15.6 ms): the look waits
        // until 0.625 of it (26.1 ms), 15.6 ms before the next.
        assert_eq!(look_waits(us(0), period, None), Some(period.mul_f64(0.625)));
        assert_eq!(look_waits(us(10_000), period, Some(us(41_000))), Some(period.mul_f64(0.625) - us(10_000)));
        assert_eq!(look_waits(period.mul_f64(0.625), period, None), None);
        assert_eq!(look_waits(us(30_000), period, None), None);
        // A display that last refreshed long ago (nothing changes on it): at once.
        assert_eq!(look_waits(Duration::from_secs(3), period, None), None);
        // A video whose pictures don't come one for each refresh is not waited for: 24 a second
        // on a display of 60, 60 a second on one of 30, one that stood still.
        let sixty = Duration::from_micros(16_667);
        assert_eq!(look_waits(us(0), sixty, Some(us(41_708))), None);
        assert_eq!(look_waits(us(0), sixty * 2, Some(sixty)), None);
        assert_eq!(look_waits(us(0), period, Some(Duration::from_secs(5))), None);
        assert!(look_waits(us(0), sixty, Some(us(15_000))).is_some());
    }

    #[test]
    fn a_video_whose_sound_starts_with_a_refresh_is_shown_with_it_from_the_first_picture() {
        for period in [1001.0 / 24000.0, 1.0 / 30.0, 1.0 / 60.0] {
            // The sound starts up to 3 ms from a refresh (the card's blocks are not that even).
            for sound_at in [-0.003, 0.0, 0.003] {
                // (The first picture's sound has no time: the player says none for it.)
                let (mut lead, mut reached) = (Lead::default(), 0);
                let (shown, passed_over) = played_from(
                    Lead::first(period),
                    period,
                    period,
                    // (The simulated sound begins a second in: at the first refresh from then.)
                    (1.0 / period).ceil() * period - 1.0 + sound_at,
                    30.0,
                    |n| uneven(n, 0.002),
                    |way, after, crowded| {
                        reached += 1;
                        lead.reached(way, (reached > 1).then_some(after), period, crowded)
                    },
                );
                let (least, most, steps) = spread(&shown, 0.0, period);
                assert!(least > -0.0031 - 1e-9 && most < 0.0031 + 1e-9, "{period} {sound_at}: {least} {most}");
                assert_eq!((steps, passed_over), (0, 0), "{period} {sound_at}");
            }
        }
    }

    #[test]
    fn a_video_held_up_for_a_moment_is_brought_back_to_its_refresh_by_one_picture_passed_over() {
        let period = 1001.0 / 24000.0;
        let mut lead = Lead::default();
        // The 240th picture comes a refresh and a half late (the decoder, the disk).
        let held = |n: usize| if n == 240 { period * 1.5 } else { 0.0 };
        let (shown, passed_over) = played(period, period, 0.004, 40.0, held, |way, after, crowded| {
            lead.reached(way, Some(after), period, crowded)
        });
        let (before, _, _) = spread(&shown[..200], 3.0, period);
        let (least, most, _) = spread(&shown, 12.5, period);
        assert!((least - before).abs() < 0.001 && (most - before).abs() < 0.001, "{before} {least} {most}");
        assert!((1..=2).contains(&passed_over), "{passed_over}");
    }

    #[test]
    fn a_video_a_little_slower_or_faster_than_the_display_is_moved_a_refresh_at_a_time() {
        let period = 1.0 / 24.0;
        for between in [1001.0 / 24000.0, 1.0 / 24.024] {
            let mut lead = Lead::default();
            let (shown, passed_over) = played(
                period,
                between,
                0.0,
                200.0,
                |_| 0.0,
                |way, after, crowded| lead.reached(way, Some(after), period, crowded),
            );
            let (least, most, steps) = spread(&shown, 3.0, period);
            // A refresh's difference comes every 42 seconds: four or five in the time.
            assert!(most <= period * 0.56 && least >= -period * 0.66, "{between}: {least} {most}");
            assert!((3..=6).contains(&steps), "{between}: {steps}");
            assert!(passed_over <= 6, "{between}: {passed_over}");
        }
    }

    #[test]
    fn where_the_refreshes_lie_differently_against_each_picture_the_lead_is_the_smoothed_way() {
        // A 24 fps video on a 60 Hz display, a 60 fps one on a 24 Hz one, and one on a 30 Hz
        // one (which shows every second picture, each as long after its sound as the last).
        for (period, between) in [(1.0 / 60.0, 1.0 / 24.0), (1.0 / 24.0, 1.0 / 60.0), (1.0 / 30.0, 1.0 / 60.0)] {
            let mut lead = Lead::default();
            let (shown, _) = played(
                period,
                between,
                0.003,
                60.0,
                |_| 0.0,
                |way, after, crowded| lead.reached(way, Some(after), period, crowded),
            );
            assert_eq!(lead.lands(), None, "{period}");
            let late: Vec<f64> = shown.iter().filter(|(at, _)| *at >= 10.0).map(|(_, after)| *after).collect();
            // (As it was: with more pictures than refreshes, the ones shown have waited, and
            // a longer wait counts for less than a shorter one in the smoothed way.)
            let mean = late.iter().sum::<f64>() / late.len() as f64;
            assert!(mean.abs() < period * 0.6, "{period}: {mean}");
            let (least, most, _) = spread(&shown, 10.0, period);
            assert!(most - least < period * 1.05, "{period}: {least} {most}");
        }
    }

    #[test]
    fn a_picture_held_on_its_way_hardly_moves_the_smoothed_way() {
        // A video's start: its first picture waited 458 ms for the screens' thread, the rest
        // reached the display 16 ms after they were put out.
        let mut way = Smoothed::default();
        assert_eq!(way.add(0.458), 0.458);
        let mut smoothed = 0.0;
        for _ in 0..SMOOTHED_FIRST {
            smoothed = way.add(0.016);
        }
        assert_eq!(smoothed, 0.016, "the start's picture is left out at once");
        // Later, another held one counts as 10 ms over at most; one sooner counts whole.
        let after = way.add(0.300);
        assert!((after - (0.016 + 0.010 / 32.0)).abs() < 1e-12, "{after}");
        let sooner = way.add(0.008);
        assert!(sooner < after && (sooner - (after + (0.008 - after) / 32.0)).abs() < 1e-12, "{sooner}");
        assert_eq!(way.value(), Some(sooner));
    }

    #[test]
    fn a_lead_with_no_time_of_the_sound_is_the_smoothed_way_after_the_first_pictures() {
        let (mut lead, period) = (Lead::default(), 1.0 / 60.0);
        for n in 0..40 {
            let led = if n < FIRST { Lead::first(period) } else { 0.012 };
            assert_eq!(lead.reached(0.012, None, period, false), Led { lead: led, pass_over: false }, "{n}");
        }
        // Pictures passed over for want of room end the first lead at once.
        let mut lead = Lead::default();
        assert_eq!(lead.reached(0.012, None, period, true).lead, 0.012);
    }
}
