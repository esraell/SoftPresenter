//! How the computer writes the time of day, for the clock in the bar along the top: on a
//! 12-hour or a 24-hour clock, with which words for morning and afternoon, and where they go.
//!
//! The computer's own setting is read, not only its language's habit. Reading it means running
//! one of the system's small programs on a Mac and on Linux (on Windows, a read of the user's
//! settings, with no program started), so it is done on a thread of its own: once at startup,
//! then at most every ten minutes, and when the window comes to the front again. The
//! clock is drawn with what was last read; nothing waits for the reading.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use sp_model::{ClockFormat, ClockHours};

/// How long after a second or a minute of the wall clock begins the window is drawn for it: a
/// little late rather than early, for a drawing before it would show the old figures and have to
/// ask for another at once.
pub const LATE: Duration = Duration::from_millis(5);

/// Whether the clock in the bar shows its seconds on this computer, for which the window is drawn
/// once a second: everywhere but where the window is drawn in software. Asked once, as the app
/// starts, so the clock never changes its form meanwhile.
///
/// Testing aid: SOFTPRESENTER_CLOCK_SECONDS=1 or 0 has them shown or left out, whatever draws.
pub fn shows_seconds(drawn_in_software: bool) -> bool {
    seconds_by(crate::testing_aids::var("SOFTPRESENTER_CLOCK_SECONDS").as_deref(), drawn_in_software)
}

fn seconds_by(asked: Option<&str>, drawn_in_software: bool) -> bool {
    match asked {
        Some("1") => true,
        Some("0") => false,
        _ => !drawn_in_software,
    }
}

/// How long after `now` the window is drawn for its clock while it shows: [`LATE`] after the next
/// second begins, so never at once.
pub fn until_next_second(now: jiff::civil::Time) -> Duration {
    Duration::from_secs(1).saturating_sub(Duration::from_nanos(u64::from(now.subsec_nanosecond().unsigned_abs())))
        + LATE
}

/// How long after `now` the window is drawn for its clock while nobody can see it, or for one
/// without seconds: [`LATE`] after
/// the next minute begins, so never at once, whatever the time. The time is asked anew at every
/// drawing, so a clock set anew, daylight saving or a computer that slept are right again at the
/// next one, a minute later at most.
pub fn until_next_minute(now: jiff::civil::Time) -> Duration {
    let into = Duration::new(u64::from(now.second().unsigned_abs()), now.subsec_nanosecond().unsigned_abs());
    Duration::from_secs(60).saturating_sub(into) + LATE
}

/// A time of day and the computer's choice of 12- or 24-hour time for linked clocks.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub time: jiff::civil::Time,
    pub twelve: bool,
}

impl Default for Reading {
    fn default() -> Self {
        Self::now(true)
    }
}

impl Reading {
    pub fn now(twelve: bool) -> Self {
        Self { time: jiff::ZonedDateTime::now().time(), twelve }
    }

    pub fn sample(twelve: bool) -> Self {
        Self { time: jiff::civil::time(22, 42, 15, 0), twelve }
    }

    pub fn text(self, format: Option<ClockFormat>) -> String {
        let format = format.unwrap_or(ClockFormat::LEGACY);
        let pattern = match (uses_twelve_hours(format.hours, self.twelve), format.seconds) {
            (true, false) => "%-I:%M",
            (true, true) => "%-I:%M:%S",
            (false, false) => "%H:%M",
            (false, true) => "%H:%M:%S",
        };
        self.time.strftime(pattern).to_string()
    }
}

pub fn uses_twelve_hours(hours: ClockHours, system_twelve: bool) -> bool {
    match hours {
        ClockHours::Automatic => system_twelve,
        ClockHours::TwelveHour => true,
        ClockHours::TwentyFourHour => false,
    }
}

/// How a time of day is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeForm {
    /// A 12-hour clock, with a word for morning or afternoon.
    pub twelve: bool,
    /// The hour always has two figures (`03`, not `3`).
    pub pad_hour: bool,
    /// What stands between the hours, the minutes and the seconds.
    pub separator: String,
    /// The words for before and after noon, as the computer writes them.
    pub am: String,
    pub pm: String,
    /// The word stands before the figures, not after them.
    pub marker_first: bool,
}

impl Default for TimeForm {
    /// The base form for interpreting the computer's settings.
    fn default() -> TimeForm {
        TimeForm {
            twelve: false,
            pad_hour: true,
            separator: ":".to_owned(),
            am: "AM".to_owned(),
            pm: "PM".to_owned(),
            marker_first: false,
        }
    }
}

impl TimeForm {
    /// The figures of a time of day: `15:04:05`, or `3:04:05` on a 12-hour clock.
    pub fn figures(&self, hour: u32, minute: u32, second: u32) -> String {
        let hour = match (self.twelve, hour % 12) {
            (false, _) => hour,
            (true, 0) => 12,
            (true, hour) => hour,
        };
        let sep = &self.separator;
        if self.pad_hour {
            format!("{hour:02}{sep}{minute:02}{sep}{second:02}")
        } else {
            format!("{hour}{sep}{minute:02}{sep}{second:02}")
        }
    }

    /// The hours and minutes alone: `15:04`, or `3:04` on a 12-hour clock.
    pub fn hours_minutes(&self, hour: u32, minute: u32) -> String {
        let figures = self.figures(hour, minute, 0);
        figures.rsplit_once(self.separator.as_str()).map_or(figures.clone(), |(kept, _)| kept.to_owned())
    }

    /// A time of day with a morning or afternoon marker when the clock uses one.
    pub fn time_of_day(&self, hour: u8, minute: u8, second: u8) -> String {
        let (h, m, s) = (u32::from(hour), u32::from(minute), u32::from(second));
        let figures = if s == 0 { self.hours_minutes(h, m) } else { self.figures(h, m, s) };
        if !self.twelve {
            return figures;
        }
        let marker = if hour < 12 { &self.am } else { &self.pm };
        if self.marker_first { format!("{marker} {figures}") } else { format!("{figures} {marker}") }
    }

    /// Reads the computer's time format, or a colon-separated time with optional AM/PM.
    /// A 12-hour editor supplies the selected half of the day for an unmarked hour from 1 to 12.
    pub fn parse_time_of_day(&self, typed: &str, selected_pm: Option<bool>) -> Option<(u8, u8, u8)> {
        let lower = typed.trim().to_lowercase();
        let mut figures = lower.as_str();
        let mut marked_pm = None;
        for (marker, pm) in [(&self.am[..], false), (&self.pm[..], true), ("AM", false), ("PM", true)] {
            let marker = marker.to_lowercase();
            if let Some(rest) = figures.strip_prefix(marker.as_str()).or_else(|| figures.strip_suffix(marker.as_str()))
                && rest.trim().starts_with(|c: char| c.is_ascii_digit())
            {
                figures = rest.trim();
                marked_pm = Some(pm);
                break;
            }
        }
        let separator = if figures.contains(':') { ":" } else { self.separator.as_str() };
        let mut parts = figures.split(separator);
        let mut read = || parts.next().map(|part| part.trim().parse::<u8>());
        let mut hour = read()?.ok()?;
        let minute = read().transpose().ok()?.unwrap_or(0);
        let second = read().transpose().ok()?.unwrap_or(0);
        if parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
            return None;
        }
        let twelve_hour = (1..=12).contains(&hour);
        if marked_pm.is_some() && !twelve_hour {
            return None;
        }
        if let Some(pm) = marked_pm.or(selected_pm.filter(|_| twelve_hour)) {
            hour = hour % 12 + if pm { 12 } else { 0 };
        }
        Some((hour, minute, second))
    }

    /// Also reads the short forms accepted by the timer field, keeping its current half of
    /// the day for an unmarked 12-hour time.
    pub fn parse_timer_time(&self, typed: &str, current_hour: u8) -> Option<(u8, u8, u8)> {
        let selected_pm = self.twelve.then_some(current_hour >= 12);
        let lower = typed.trim().to_ascii_lowercase();
        let figures = lower.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '.').trim_end();
        let marker = lower[figures.len()..].trim_start();
        let period = match marker {
            "" => Some(""),
            "a" | "a." | "am" | "am." | "a.m" | "a.m." => Some(" am"),
            "p" | "p." | "pm" | "pm." | "p.m" | "p.m." => Some(" pm"),
            _ => None,
        };
        if let Some(period) = period {
            let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
            let (hour, minute) = if let Some((hour, minute)) = figures.split_once([':', '.']) {
                (hour, minute)
            } else if (3..=4).contains(&figures.len()) && digits(figures) {
                figures.split_at(figures.len() - 2)
            } else {
                (figures, "00")
            };
            if (1..=2).contains(&hour.len()) && minute.len() == 2 && digits(hour) && digits(minute) {
                return self.parse_time_of_day(&format!("{hour}:{minute}{period}"), selected_pm);
            }
        }
        self.parse_time_of_day(typed, selected_pm)
    }
}

/// One time as the computer wrote it, taken apart: the words before its figures, the figures
/// of its hour, what stands between the figures, and the words after them.
#[cfg(any(test, target_os = "macos"))]
fn parts(written: &str) -> Option<(String, &str, String, String)> {
    let digit = |c: char| c.is_ascii_digit();
    let start = written.find(digit)?;
    let rest = &written[start..];
    let hour = &rest[..rest.find(|c| !digit(c))?];
    let after_hour = &rest[hour.len()..];
    let separator = &after_hour[..after_hour.find(digit)?];
    // The minutes, the separator again and the seconds; what is left are the words after.
    let mut tail = &after_hour[separator.len()..];
    for _ in 0..2 {
        tail = tail.trim_start_matches(digit);
        tail = tail.strip_prefix(separator).unwrap_or(tail);
    }
    let tail = tail.trim_start_matches(digit);
    Some((written[..start].trim().to_owned(), hour, separator.to_owned(), tail.trim().to_owned()))
}

/// The way of writing the time, worked out from one o'clock at night and one o'clock in the
/// afternoon as the computer wrote them (`1:00:00 AM` and `1:00:00 PM`, or `01:00:00` and
/// `13:00:00`). `None` when they can't be read (figures of another script, say).
#[cfg(any(test, target_os = "macos"))]
pub fn from_written(night: &str, afternoon: &str) -> Option<TimeForm> {
    let (before_am, night_hour, separator, after_am) = parts(night)?;
    let (before_pm, afternoon_hour, _, after_pm) = parts(afternoon)?;
    let twelve = match afternoon_hour.parse::<u32>().ok()? {
        1 => true,
        13 => false,
        _ => return None,
    };
    let marker_first = !before_am.is_empty();
    let (am, pm) = if marker_first { (before_am, before_pm) } else { (after_am, after_pm) };
    let usual = TimeForm::default();
    Some(TimeForm {
        twelve,
        pad_hour: night_hour.len() == 2,
        separator,
        am: if am.is_empty() { usual.am } else { am },
        pm: if pm.is_empty() { usual.pm } else { pm },
        marker_first,
    })
}

/// A Mac's way of writing the time. The two switches in its settings decide when one is on
/// (`force_24` is "24-hour time" switched on where the language's habit is 12, `force_12` the
/// other way about); otherwise it is as the system wrote a time (`written`), which also gives
/// the words for morning and afternoon.
#[cfg(any(test, target_os = "macos"))]
pub fn on_a_mac(force_24: bool, force_12: bool, written: Option<TimeForm>) -> TimeForm {
    let mut form = written.unwrap_or_else(initial_form);
    if force_24 && form.twelve {
        form.twelve = false;
        form.pad_hour = true;
    } else if force_12 && !force_24 && !form.twelve {
        form.twelve = true;
        form.pad_hour = false;
    }
    form
}

/// Windows' way of writing the time, from the user's `Control Panel\International` settings
/// (`value` gives each by its name, as the registry holds it): `sTimeFormat` (a picture such as
/// `h:mm:ss tt` or `HH:mm:ss`), with `s1159` and `s2359` for the words; without a picture, the
/// older `iTime` (0 for a 12-hour clock) and `iTLZero`. `None` when neither is there.
#[cfg(any(test, target_os = "windows"))]
pub fn on_windows(value: impl Fn(&str) -> Option<String>) -> Option<TimeForm> {
    let value = |name: &str| value(name).map(|value| value.trim().to_owned());
    let usual = TimeForm::default();
    // A word in plain letters (ASCII); others are left out, as when these settings were read
    // through `reg query`, which could print no others whole: the clock stays as it was.
    let word = |name: &str, otherwise: &str| {
        value(name)
            .filter(|word| !word.is_empty() && word.is_ascii() && !word.contains('?'))
            .unwrap_or(otherwise.to_owned())
    };
    let (am, pm) = (word("s1159", &usual.am), word("s2359", &usual.pm));
    if let Some(picture) = value("sTimeFormat").filter(|picture| picture.contains(['h', 'H'])) {
        // Words in quotes are written as they are; they are not part of the picture.
        let mut plain = String::new();
        let mut quoted = false;
        for c in picture.chars() {
            match c {
                '\'' => quoted = !quoted,
                c if !quoted => plain.push(c),
                _ => {}
            }
        }
        let hour_at = plain.find(['h', 'H'])?;
        let hour = plain[hour_at..].chars().next()?;
        let run = plain[hour_at..].chars().take_while(|c| *c == hour).count();
        let after = &plain[hour_at + run..];
        let separator = after[..after.find('m').unwrap_or(0)].to_owned();
        return Some(TimeForm {
            twelve: hour == 'h',
            pad_hour: run >= 2,
            separator: if separator.is_empty() { usual.separator } else { separator },
            am,
            pm,
            marker_first: plain.find('t').is_some_and(|at| at < hour_at),
        });
    }
    let twelve = value("iTime")? == "0";
    Some(TimeForm { twelve, pad_hour: value("iTLZero").is_none_or(|zero| zero == "1"), am, pm, ..usual })
}

/// The way of writing the time on Linux and the like, from what `locale t_fmt am_pm` prints:
/// the time's pattern (`%r`, `%T`, `%I:%M:%S %p`…) on one line and the two words, with a
/// semicolon between, on the next. `None` when there is no pattern.
#[cfg(any(test, not(any(target_os = "macos", target_os = "windows"))))]
pub fn from_locale(printed: &str) -> Option<TimeForm> {
    let mut lines = printed.lines();
    let pattern = lines.next().map(str::trim).filter(|pattern| pattern.contains('%'))?;
    let words = lines.next().unwrap_or("");
    // Each `%` thing in the pattern: its letter, whether it is written without a leading
    // nought (`%-I`, `%l`, `%k`), and where it stands.
    let mut things = Vec::new();
    let mut chars = pattern.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c != '%' {
            continue;
        }
        let mut bare = false;
        while let Some((_, flag)) = chars.next_if(|&(_, c)| matches!(c, '-' | '_' | '0' | '^' | '#' | 'E' | 'O')) {
            bare |= flag == '-';
        }
        if let Some((_, letter)) = chars.next() {
            things.push((letter, bare || matches!(letter, 'l' | 'k'), at));
        }
    }
    let hour = things.iter().find(|(letter, ..)| matches!(letter, 'r' | 'I' | 'l' | 'T' | 'H' | 'k' | 'R' | 'X'))?;
    let twelve = matches!(hour.0, 'r' | 'I' | 'l') || things.iter().any(|(letter, ..)| matches!(letter, 'p' | 'P'));
    let marker = things.iter().find(|(letter, ..)| matches!(letter, 'p' | 'P'));
    let usual = TimeForm::default();
    let (am, pm) = words.split_once(';').map_or(("", ""), |(am, pm)| (am.trim(), pm.trim()));
    Some(TimeForm {
        twelve,
        pad_hour: !hour.1,
        am: if am.is_empty() { usual.am.clone() } else { am.to_owned() },
        pm: if pm.is_empty() { usual.pm.clone() } else { pm.to_owned() },
        marker_first: marker.is_some_and(|marker| marker.2 < hour.2),
        ..usual
    })
}

/// What a small program of the system's prints, or `None` when it can't be run or fails.
#[cfg(not(target_os = "windows"))]
fn printed(mut command: std::process::Command) -> Option<String> {
    let output = command.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Reads the computer's way of writing the time. Slow (it runs programs): never on the thread
/// that draws.
#[cfg(target_os = "macos")]
fn read_system() -> Option<TimeForm> {
    use std::process::Command;
    // The switch in System Settings, kept among the settings every app shares.
    let switched = |name: &str| {
        let mut command = Command::new("/usr/bin/defaults");
        command.args(["read", "-g", name]);
        printed(command).is_some_and(|value| value.trim() == "1")
    };
    // One o'clock at night and in the afternoon, as the system writes them for this user.
    let mut script = Command::new("/usr/bin/osascript");
    script.args([
        "-e",
        "set d to current date",
        "-e",
        "set time of d to 3600",
        "-e",
        "set a to time string of d",
        "-e",
        "set time of d to 46800",
        "-e",
        "a & linefeed & time string of d",
    ]);
    let written = printed(script).and_then(|both| {
        let mut lines = both.lines();
        from_written(lines.next()?, lines.next()?)
    });
    Some(on_a_mac(switched("AppleICUForce24HourTime"), switched("AppleICUForce12HourTime"), written))
}

#[cfg(target_os = "windows")]
fn read_system() -> Option<TimeForm> {
    // Read straight from the user's settings (RegGetValueW on HKEY_CURRENT_USER, through
    // sp-winapi), the values `reg query HKCU\Control Panel\International` printed before: no
    // program is started, so none can flash up or be held by a virus scanner.
    on_windows(|name| sp_winapi::user_text(r"Control Panel\International", name))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn read_system() -> Option<TimeForm> {
    // `locale` answers for LC_ALL, LC_TIME or LANG, whichever is set, as every program does.
    let mut command = std::process::Command::new("locale");
    command.args(["t_fmt", "am_pm"]);
    from_locale(&printed(command)?)
}

/// How often the computer's setting is read again while the window stays open.
const READ_AGAIN: Duration = Duration::from_secs(600);
/// The least time between two readings, however often the window comes to the front.
const NOT_SOONER: Duration = Duration::from_secs(5);

/// The clock's way of writing the time, kept up with the computer's setting.
#[derive(Clone)]
pub struct SystemClock {
    form: TimeForm,
    /// What a reading found, until the window takes it.
    read: Arc<Mutex<Option<TimeForm>>>,
    /// True while a reading is under way: there is never more than one.
    reading: Arc<AtomicBool>,
    asked: Option<Instant>,
    in_front: bool,
    /// Has the window the clock is drawn in drawn again when a reading is done, once it has been.
    wake: Arc<OnceLock<crate::repaints::WakeLoop>>,
}

/// A 12-hour clock until the computer's setting is known.
fn initial_form() -> TimeForm {
    TimeForm { twelve: true, pad_hour: false, ..TimeForm::default() }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self {
            form: initial_form(),
            read: Arc::default(),
            reading: Arc::default(),
            asked: None,
            in_front: false,
            wake: Arc::default(),
        }
    }
}

impl SystemClock {
    /// One that writes the time in this form (for tests, which read nothing of the computer).
    #[cfg(test)]
    pub fn answered(form: TimeForm) -> SystemClock {
        SystemClock { form, ..SystemClock::default() }
    }

    /// The way to write the time as last known, without reading the computer's setting (for a
    /// time written somewhere other than the clock).
    pub fn known(&self) -> &TimeForm {
        &self.form
    }

    /// The window the clock is drawn in: a reading that ends after this has it drawn again, so
    /// what was read shows at once. Told before [`SystemClock::form`] is asked, which takes in a
    /// reading that ended before.
    pub fn drawn_in(&self, window: &egui::Context) {
        self.wake.get_or_init(|| crate::repaints::waker(window));
    }

    /// The way to write the time now. Called as the window is drawn (`in_front` says whether it
    /// has the keyboard): it never waits, and starts a reading on a thread of its own when one
    /// is due.
    pub fn form(&mut self, in_front: bool) -> &TimeForm {
        if let Some(read) = self.read.lock().ok().and_then(|mut read| read.take()) {
            self.form = read;
        }
        let came_forward = in_front && !self.in_front;
        self.in_front = in_front;
        let since = self.asked.map(|at| at.elapsed());
        let due = since.is_none_or(|since| since >= READ_AGAIN || (came_forward && since >= NOT_SOONER));
        // Tests draw the window too; they read nothing of the computer they run on.
        if due && !cfg!(test) && !self.reading.swap(true, Ordering::SeqCst) {
            self.asked = Some(Instant::now());
            let (read, reading, wake) = (self.read.clone(), self.reading.clone(), self.wake.clone());
            let spawned = std::thread::Builder::new().name("clock setting".to_owned()).spawn(move || {
                let found = read_system();
                if let (Some(found), Ok(mut read)) = (found, read.lock()) {
                    *read = Some(found);
                }
                reading.store(false, Ordering::SeqCst);
                if let Some(wake) = wake.get() {
                    wake.wake();
                }
            });
            if spawned.is_err() {
                self.reading.store(false, Ordering::SeqCst);
            }
        }
        &self.form
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bars_clock_leaves_its_seconds_out_only_where_the_window_is_drawn_in_software() {
        assert!(seconds_by(None, false));
        assert!(!seconds_by(None, true));
        assert_eq!((seconds_by(Some("1"), true), seconds_by(Some("0"), false)), (true, false));
    }

    #[test]
    fn the_figures_are_written_on_either_clock() {
        let day = TimeForm::default();
        assert_eq!(day.figures(15, 4, 5), "15:04:05");
        assert_eq!(day.figures(0, 0, 0), "00:00:00");
        let half = TimeForm { twelve: true, pad_hour: false, ..TimeForm::default() };
        assert_eq!(half.figures(15, 4, 5), "3:04:05");
        assert_eq!(half.figures(0, 30, 0), "12:30:00");
        assert_eq!(half.figures(12, 0, 9), "12:00:09");
        assert_eq!(half.figures(11, 59, 59), "11:59:59");
        let padded = TimeForm { pad_hour: true, ..half };
        assert_eq!(padded.figures(15, 4, 5), "03:04:05");
    }

    #[test]
    fn a_time_the_system_wrote_says_which_clock_and_which_words() {
        // As macOS writes them in American English: a narrow space before the word.
        let american = from_written("1:00:00\u{202f}AM", "1:00:00\u{202f}PM").expect("read");
        assert!(american.twelve && !american.pad_hour && !american.marker_first);
        assert_eq!((american.am.as_str(), american.pm.as_str(), american.separator.as_str()), ("AM", "PM", ":"));
        let british = from_written("01:00:00", "13:00:00").expect("read");
        assert!(!british.twelve && british.pad_hour);
        // Words before the figures, and another separator.
        let before = from_written("오전 1:00:00", "오후 1:00:00").expect("read");
        assert!(before.twelve && before.marker_first);
        assert_eq!((before.am.as_str(), before.pm.as_str()), ("오전", "오후"));
        let dotted = from_written("1.00.00", "13.00.00").expect("read");
        assert_eq!((dotted.twelve, dotted.pad_hour, dotted.separator.as_str()), (false, false, "."));
        assert_eq!(dotted.figures(9, 5, 0), "9.05.00");
        // Figures of another script, or nonsense, are not guessed at.
        assert_eq!(from_written("١:٠٠:٠٠ ص", "١:٠٠:٠٠ م"), None);
        assert_eq!(from_written("", ""), None);
        assert_eq!(from_written("1:00:00", "7:00:00"), None);
    }

    #[test]
    fn a_macs_switches_decide_over_its_languages_habit() {
        let twelve = from_written("1:00:00\u{202f}AM", "1:00:00\u{202f}PM");
        let day = from_written("01:00:00", "13:00:00");
        // Neither switch: as the system wrote it.
        assert!(on_a_mac(false, false, twelve.clone()).twelve);
        assert!(!on_a_mac(false, false, day.clone()).twelve);
        // "24-hour time" switched on over a 12-hour habit, and off over a 24-hour one.
        let forced = on_a_mac(true, false, twelve.clone());
        assert_eq!((forced.twelve, forced.figures(15, 4, 5)), (false, "15:04:05".to_owned()));
        let forced = on_a_mac(false, true, day.clone());
        assert_eq!((forced.twelve, forced.figures(15, 4, 5)), (true, "3:04:05".to_owned()));
        // A switch that agrees with what was written changes nothing. With neither source,
        // the clock uses the 12-hour startup form.
        assert_eq!(on_a_mac(true, false, day.clone()), day.clone().unwrap_or_default());
        assert_eq!(on_a_mac(false, true, twelve.clone()), twelve.unwrap_or_default());
        assert_eq!(on_a_mac(false, false, None), initial_form());
        assert!(!on_a_mac(true, false, None).twelve);
        assert!(on_a_mac(false, true, None).twelve);
    }

    /// The user's `Control Panel\International` values, as the registry holds them (what
    /// `RegGetValueW` gives), by name.
    fn registry(values: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        let values = values.to_vec();
        move |name| values.iter().find(|(held, _)| *held == name).map(|(_, value)| (*value).to_owned())
    }

    #[test]
    fn windows_time_picture_says_which_clock() {
        // As a US English Windows holds them.
        let american = on_windows(registry(&[
            ("iTime", "0"),
            ("s1159", "AM"),
            ("s2359", "PM"),
            ("sTime", ":"),
            ("sTimeFormat", "h:mm:ss tt"),
            ("sShortTime", "h:mm tt"),
        ]))
        .expect("read");
        assert!(american.twelve && !american.pad_hour && !american.marker_first);
        assert_eq!(american.figures(15, 4, 5), "3:04:05");
        let day = on_windows(registry(&[("sTimeFormat", "HH:mm:ss"), ("s1159", "")])).expect("read");
        assert!(!day.twelve && day.pad_hour);
        assert_eq!(day.am, "AM", "an empty word is replaced");
        let before = on_windows(registry(&[("sTimeFormat", "tt hh.mm.ss"), ("s1159", "vorm.")])).expect("read");
        assert!(before.twelve && before.pad_hour && before.marker_first);
        assert_eq!((before.separator.as_str(), before.am.as_str()), (".", "vorm."));
        // Quoted words in the picture are not the picture.
        let quoted = on_windows(registry(&[("sTimeFormat", "'the hour' H:mm:ss")])).expect("read");
        assert!(!quoted.twelve && !quoted.pad_hour);
        // Without a picture, the older values.
        let older = on_windows(registry(&[("iTime", "0"), ("iTLZero", "0")])).expect("read");
        assert!(older.twelve && !older.pad_hour);
        assert!(!on_windows(registry(&[("iTime", "1")])).expect("read").twelve);
        assert_eq!(on_windows(registry(&[])), None, "nothing there");
        // Words in other letters (a Korean Windows' 오전 and 오후) stay the usual ones, as when
        // `reg query` could not print them.
        let korean =
            on_windows(registry(&[("sTimeFormat", "tt h:mm:ss"), ("s1159", "오전"), ("s2359", "오후")])).expect("read");
        assert!(korean.twelve && korean.marker_first);
        assert_eq!((korean.am.as_str(), korean.pm.as_str()), ("AM", "PM"));
    }

    #[test]
    fn a_locales_time_pattern_says_which_clock() {
        let american = from_locale("%r\nAM;PM\n").expect("read");
        assert!(american.twelve && american.pad_hour);
        assert_eq!((american.am.as_str(), american.pm.as_str()), ("AM", "PM"));
        let british = from_locale("%T\n;\n").expect("read");
        assert!(!british.twelve && british.pad_hour);
        assert_eq!(british.am, "AM");
        let spelt = from_locale("%I:%M:%S %p\nAM;PM\n").expect("read");
        assert!(spelt.twelve && !spelt.marker_first);
        let before = from_locale("%p %l:%M:%S\n오전;오후\n").expect("read");
        assert!(before.twelve && before.marker_first && !before.pad_hour);
        assert_eq!(before.pm, "오후");
        assert!(!from_locale("%H:%M:%S\n").expect("read").twelve);
        assert!(!from_locale("%-H:%M:%S\n;\n").expect("read").pad_hour);
        assert_eq!(from_locale(""), None);
        assert_eq!(from_locale("locale: unknown name\n"), None);
    }

    #[test]
    fn drawing_never_reads_the_computer_in_a_test() {
        let mut clock = SystemClock::default();
        assert_eq!(clock.form(true).figures(15, 4, 5), "3:04:05");
        assert!(clock.asked.is_none() && !clock.reading.load(Ordering::SeqCst));
        // What a reading found is taken up the next time the clock is drawn.
        let found = TimeForm::default();
        *clock.read.lock().expect("lock") = Some(found.clone());
        assert_eq!(clock.form(true), &found);
    }
}
