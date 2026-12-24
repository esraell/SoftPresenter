//! What this program tells SoftPresenter: one JSON object on a line of standard error for each
//! thing that happens. Standard output carries pictures and sound, nothing else.
//!
//! Text that came from a sender (a device's name, its model) is cleaned before it is said, and
//! no key is ever said at all.

use std::cell::RefCell;
use std::io::Write;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The longest a sender's name or model is said at.
pub const MAX_NAME_CHARS: usize = 64;

/// Marks that show nothing themselves, and turn the text round, break its line or hide in it.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}')
}

/// A sender's own words made safe to show: control characters and the marks that turn text
/// round or hide it are dropped, the rest is cut to a length. Empty words become `fallback`.
pub fn clean(raw: &str, fallback: &str) -> String {
    clean_to(raw, MAX_NAME_CHARS, fallback)
}

/// As [`clean`], cut to `most` characters: for a line of text that is not a name.
pub fn clean_to(raw: &str, most: usize, fallback: &str) -> String {
    let cleaned: String = raw.chars().filter(|c| !is_hidden(*c)).take(most).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() { fallback.to_owned() } else { cleaned.to_owned() }
}

/// Says one event.
pub fn say(event: serde_json::Value) {
    let mut line = event.to_string();
    line.push('\n');
    let mut out = std::io::stderr().lock();
    let _ = out.write_all(line.as_bytes());
    let _ = out.flush();
}

/// A line for SoftPresenter's log: a step of the protocol, in plain words, with no key in it.
/// About a device that has not been let in ([`about_stranger`]) only so many are said.
pub fn log(text: impl AsRef<str>) {
    let now = Instant::now();
    let (said, left_out) = STRANGER.with_borrow_mut(|stranger| {
        let Some((peer, lines)) = stranger else { return (true, 0) };
        *lines += 1;
        let Ok(mut said) = LINES.lock() else { return (false, 0) };
        let lines_of_it = *lines;
        said.get_or_insert_with(|| Lines::new(now)).may_say(*peer, lines_of_it, now)
    });
    if left_out > 0 {
        line(&format!("{left_out} lines about devices that were not let in were left out"));
    }
    if said {
        line(text.as_ref());
    }
}

fn line(text: &str) {
    say(serde_json::json!({ "event": "log", "text": text }));
}

/// The most lines about one connection before it is let in.
const LINES_EACH: u32 = 30;
/// And in a minute about one address, and about all such devices together: anyone on the
/// network can have lines written, and the log is kept for what happened in a service.
const LINES_ADDRESS: u32 = 90;
const LINES_ALL: u32 = 300;

thread_local! {
    /// The device this thread is serving, while nobody has let it in, and the lines about it.
    static STRANGER: RefCell<Option<(IpAddr, u32)>> = const { RefCell::new(None) };
}
static LINES: Mutex<Option<Lines>> = Mutex::new(None);

/// From now on this thread's lines are about a device nobody has let in.
pub fn about_stranger(peer: IpAddr) {
    STRANGER.set(Some((peer, 0)));
}

/// The device this thread serves was let in: every line about it is said.
pub fn let_in() {
    STRANGER.set(None);
}

/// How often something was done from each address in the last minute, a minute at a time.
#[derive(Debug)]
pub struct PerMinute {
    since: Instant,
    of: Vec<(IpAddr, u32)>,
}

impl PerMinute {
    pub fn new(now: Instant) -> PerMinute {
        PerMinute { since: now, of: Vec::new() }
    }

    /// Once more from this address: how often that makes. (As many addresses as connections are
    /// admitted in a minute, so the list is short.)
    pub fn count(&mut self, peer: IpAddr, now: Instant) -> u32 {
        if now.saturating_duration_since(self.since) >= Duration::from_secs(60) {
            (self.since, self.of) = (now, Vec::new());
        }
        match self.of.iter_mut().find(|(address, _)| *address == peer) {
            Some((_, times)) => {
                *times = times.saturating_add(1);
                *times
            }
            None => {
                self.of.push((peer, 1));
                1
            }
        }
    }
}

/// The lines said about devices nobody let in.
#[derive(Debug)]
struct Lines {
    addresses: PerMinute,
    since: Instant,
    all: u32,
    left_out: u64,
}

impl Lines {
    fn new(now: Instant) -> Lines {
        Lines { addresses: PerMinute::new(now), since: now, all: 0, left_out: 0 }
    }

    /// Whether a connection's line of this number is said, and how many were left out in the
    /// minute that has just gone by.
    fn may_say(&mut self, peer: IpAddr, number: u32, now: Instant) -> (bool, u64) {
        let mut before = 0;
        if now.saturating_duration_since(self.since) >= Duration::from_secs(60) {
            before = std::mem::take(&mut self.left_out);
            (self.since, self.all) = (now, 0);
        }
        let said = number <= LINES_EACH && self.all < LINES_ALL && self.addresses.count(peer, now) <= LINES_ADDRESS;
        if said {
            self.all += 1
        } else {
            self.left_out += 1
        }
        (said, before)
    }
}

/// Something the operator should know, in plain words.
pub fn problem(text: impl AsRef<str>) {
    say(serde_json::json!({ "event": "problem", "text": text.as_ref() }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_senders_name_is_cleaned_and_cut() {
        assert_eq!(clean("Anna\u{2019}s iPhone", "A device"), "Anna\u{2019}s iPhone");
        assert_eq!(clean("  Bob\r\n{\"event\":\"x\"}\u{0}\u{1b}[31m ", "A device"), "Bob{\"event\":\"x\"}[31m");
        assert_eq!(clean("\u{202E}enohPi\u{200B}", "A device"), "enohPi");
        // Line and paragraph breaks, a right-to-left mark, a soft hyphen, joiners, tags.
        assert_eq!(
            clean("A\u{2028}n\u{2029}n\u{61C}a\u{AD}\u{2060}\u{2064}\u{206F}\u{E0041}\u{FFFA}", "A device"),
            "Anna"
        );
        assert_eq!(clean("", "A device"), "A device");
        assert_eq!(clean("\n\t \u{7f}", "A device"), "A device");
        assert_eq!(clean(&"x".repeat(5000), "A device").chars().count(), MAX_NAME_CHARS);
        assert_eq!(clean(&"\u{1F600}".repeat(100), "A device").chars().count(), MAX_NAME_CHARS);
        assert_eq!(clean_to(&"x".repeat(5000), 200, "?").chars().count(), 200);
        assert_eq!(clean_to("\u{1b}[31mbad\r\n", 200, "?"), "[31mbad");
    }

    #[test]
    fn only_so_many_lines_are_said_about_devices_nobody_let_in() {
        let (one, now) = (IpAddr::from([10, 0, 0, 1]), Instant::now());
        let mut lines = Lines::new(now);
        let said = |lines: &mut Lines, peer: IpAddr, at: Instant| {
            (1..=1000).filter(|number| lines.may_say(peer, *number, at).0).count() as u32
        };
        // A connection's first lines; then the address's, over many connections; then no more.
        assert_eq!(said(&mut lines, one, now), LINES_EACH);
        assert_eq!((0..20).map(|_| said(&mut lines, one, now)).sum::<u32>(), LINES_ADDRESS - LINES_EACH);
        // Many addresses together.
        let others = (0..200).map(|n| said(&mut lines, IpAddr::from([10, 0, 1, n]), now)).sum::<u32>();
        assert_eq!(others, LINES_ALL - LINES_ADDRESS);
        // A minute later they are said again, and how many were left out.
        let later = now + Duration::from_secs(61);
        assert_eq!(lines.may_say(one, 1, later), (true, 221 * 1000 - u64::from(LINES_ALL)));
        assert_eq!(lines.may_say(one, 2, later), (true, 0));
    }

    #[test]
    fn a_name_can_never_break_out_of_its_line() {
        let event = serde_json::json!({ "event": "asks", "name": clean("a\"}\n{\"event\":\"connected\"", "x") });
        let line = event.to_string();
        assert!(!line.contains('\n'));
        let back: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(back["event"], "asks");
    }
}
