//! What goes with a report or request when "Include this computer's details and its recent log"
//! is ticked: the computer's details, and the recent log cleaned as the anonymous reports clean
//! their problem lines. [`Attachment::text`] says all of it in words for See What's Sent, and
//! the request sends exactly that attachment, gathered once: never gathered again after it was
//! shown.
//!
//! **The details** are the anonymous report's description of the computer, made by the same code
//! (`reports::format`): SoftPresenter's version and the commit and channel it was built from;
//! the system, its version and the processor's architecture; the processor's name and cores; the
//! memory in gigabytes; the graphics card, its driver, the graphics library (Metal, Vulkan,
//! DirectX 12) and its kind; each display's size, scale and refresh rate, and which is the main
//! one; how many screens are set up and on, and how many go to a display, a window, NDI and a
//! DeckLink card; whether NDI, DeckLink and FFmpeg are there; the app's language; and how long it
//! has been running. Never a name: not the computer's, a display's, a screen's, a file's, a song's
//! or a person's; no install id, no session id.
//!
//! **The log** is read from the end of the app's log (`applog`): of its last mebibyte (with the
//! log before it when the current one is shorter), every line goes through
//! `reports::scrub::problem_line`, the very function the anonymous reports run on their problem
//! lines: only the areas about the graphics, the screens' drawing, the window's drawing and video
//! playing, and a line that could hold a name (anything outside plain ASCII, a quotation, a path,
//! a file's name, anything the log's cleaner would change) is dropped whole, never cut. One more
//! drop here: a line whose words hold a time of day (a held-up pass of the screens says when it
//! began), since that beside the time the request arrives would tell the computer's time zone.
//! Of those that pass, the last [`LOG_LINES`] go, each with the seconds since the app started
//! instead of the clock time, for the same reason.
//!
//! Gathering reads files and runs small programs (`reports::info`), so it is done on a thread of
//! its own, never the window's.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::OnceLock;

use serde::Serialize;

use crate::i18n::{t, tf};
use crate::log_scrub::Scrubber;
use crate::reports::check;
use crate::reports::facts::{Facts, GpuFacts};
use crate::reports::format::{self, AppInfo, Cpu, Display, Gpu, Integrations, Os, Outputs};
use crate::reports::info::Hardware;
use crate::reports::scrub;

/// The most log lines that go: the last that passed the cleaning.
pub const LOG_LINES: usize = 200;
/// How much of the end of the log is read, at the most.
const LOG_TAIL: u64 = 1024 * 1024;
/// The attachment alone, as it is sent, stays within these, so that with the most that can be
/// typed (80 + 600 + 600 characters) the whole request stays within the server's 64 KiB as sent
/// and 128 KiB uncompressed. The oldest log lines are left out until it does.
const ATTACHMENT_MOST_SENT: usize = 56 * 1024;
const ATTACHMENT_MOST_RAW: usize = 112 * 1024;
/// The areas of the log a line may come from: `scrub::problem_line` keeps no other, and the
/// server refuses any other.
const AREAS: [&str; 4] = ["gpu", "output", "window", "video"];

/// The computer, as the anonymous report describes it (`reports::format`), and nothing else.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Details {
    pub app: AppInfo,
    pub os: Os,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu: Option<Cpu>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ram_gb: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<Gpu>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub displays: Vec<Display>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outputs: Option<Outputs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integrations: Option<Integrations>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uptime_s: Option<u64>,
}

/// What the window knows that the details say, taken on the window's thread as it opens (or as
/// See What's Sent is asked for): kinds, counts and sizes, never a name.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub facts: Facts,
    pub gpu: Option<GpuFacts>,
    pub uptime_s: u64,
}

/// What goes with the words when the tick is on: the details, and the log lines that passed.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Attachment {
    pub details: Details,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub log: Vec<String>,
}

/// The computer's own facts, read once: they don't change while the app runs.
fn hardware() -> &'static (Hardware, bool) {
    static READ: OnceLock<(Hardware, bool)> = OnceLock::new();
    READ.get_or_init(|| (Hardware::read(), sp_video::ffmpeg_found()))
}

/// The details from what the window saw and what the computer says, through the anonymous
/// report's own builder, so the two describe a computer the same way. The version is the one
/// About shows (`0.9.0-dev.31`), not the package's.
pub fn details(seen: &Seen, hardware: &Hardware, ffmpeg: bool) -> Details {
    let about = format::About {
        install_id: "",
        session: "",
        hardware,
        gpu: seen.gpu.as_ref(),
        facts: Some(&seen.facts),
        ffmpeg,
        uptime_s: seen.uptime_s,
        now_unix: 0,
    };
    let report = format::base("report", &about);
    let version = crate::updates::VERSION;
    Details {
        app: AppInfo {
            version: if check::is_version(version) { version.to_owned() } else { report.app.version },
            ..report.app
        },
        os: report.os,
        cpu: report.cpu,
        ram_gb: report.ram_gb,
        gpu: report.gpu,
        displays: report.displays,
        outputs: report.outputs,
        integrations: report.integrations,
        language: report.language,
        uptime_s: report.uptime_s,
    }
}

/// Reads at most the last `most` bytes of a file, from the start of a line; nothing when there
/// is no such file.
fn tail(path: &Path, most: u64) -> Vec<u8> {
    let Ok(mut file) = std::fs::File::open(path) else { return Vec::new() };
    let length = file.metadata().map_or(0, |meta| meta.len());
    let start = length.saturating_sub(most);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.take(most).read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    if start > 0 {
        // Begun inside a line: that part of a line is not read.
        let cut = bytes.iter().position(|byte| *byte == b'\n').map_or(bytes.len(), |at| at + 1);
        bytes.drain(..cut);
    }
    bytes
}

/// One line of the log as it is sent, or nothing when it must be left out. A line of the log
/// is `2026-11-28 21:04:11.512 +312.4s [video] words`: the clock time is left out, the seconds
/// since the start kept, and `[video] words` must pass `scrub::problem_line` exactly as an
/// anonymous report's problem line does, and then [`is_sendable_line`], which also drops a line
/// whose words hold a clock time of their own (a held-up pass says when it began), since that
/// beside the time the request arrived would tell the computer's time zone.
pub fn log_line(line: &str, scrubber: &Scrubber) -> Option<String> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    // The clock time: `2026-11-28 21:04:11.512`, 23 characters of digits and separators.
    let (clock, rest) = (line.get(..23)?, line.get(23..)?);
    let clock_shape = clock.bytes().enumerate().all(|(at, byte)| match at {
        4 | 7 => byte == b'-',
        10 => byte == b' ',
        13 | 16 => byte == b':',
        19 => byte == b'.',
        _ => byte.is_ascii_digit(),
    });
    if !clock_shape {
        return None;
    }
    // ` +312.4s `: the seconds since the start, with one decimal.
    let rest = rest.strip_prefix(" +")?;
    let (seconds, said) = rest.split_once("s ")?;
    let (whole, tenth) = seconds.split_once('.')?;
    if !(1..=9).contains(&whole.len())
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || tenth.len() != 1
        || !tenth.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let kept = scrub::problem_line(said, scrubber)?;
    let sent = format!("+{whole}.{tenth}s {kept}");
    is_sendable_line(&sent).then_some(sent)
}

/// What the server takes as a line of the log, checked here too: `+<seconds>s [area] words`,
/// from one of the four areas, plain ASCII, none of the characters a path or a quotation is
/// made of, no clock time (`21:04:11`), and nothing the anonymous reports' check finds a name, a
/// folder, an address, a link or a key in. This is the second look, as the server's is the
/// third.
pub fn is_sendable_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('+') else { return false };
    let Some((seconds, said)) = rest.split_once("s ") else { return false };
    let seconds_shape = seconds.split_once('.').is_some_and(|(whole, tenth)| {
        (1..=9).contains(&whole.len())
            && whole.bytes().all(|b| b.is_ascii_digit())
            && tenth.len() == 1
            && tenth.bytes().all(|b| b.is_ascii_digit())
    });
    let area_shape = said
        .strip_prefix('[')
        .and_then(|after| after.split_once("] "))
        .is_some_and(|(area, words)| AREAS.contains(&area) && !words.is_empty());
    seconds_shape
        && area_shape
        && line.len() <= 320
        && said.chars().count() <= check::PROBLEM_LENGTH
        && !line.contains(['"', '`', '\\', '/', '~'])
        && !holds_clock_time(said)
        && check::free_text(line, 320, false, true).is_ok()
}

/// Whether the words hold a time of day: one or two digits, then two pairs after colons
/// (`9:05:00`, `21:04:11.512`), not inside a longer run of digits.
fn holds_clock_time(words: &str) -> bool {
    let bytes = words.as_bytes();
    let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    (0..bytes.len()).any(|at| {
        if !digit(at) || (at > 0 && digit(at - 1)) {
            return false;
        }
        let first = if digit(at + 1) { 2 } else { 1 };
        let colon = at + first;
        bytes.get(colon) == Some(&b':')
            && digit(colon + 1)
            && digit(colon + 2)
            && bytes.get(colon + 3) == Some(&b':')
            && digit(colon + 4)
            && digit(colon + 5)
    })
}

/// The last [`LOG_LINES`] lines of the log in `folder` that may be sent, oldest first: from the
/// end of `SoftPresenter.log`, and of `SoftPresenter.1.log` before it when the current one holds
/// less than [`LOG_TAIL`].
pub fn recent_log(folder: &Path, scrubber: &Scrubber) -> Vec<String> {
    let current = tail(&folder.join("SoftPresenter.log"), LOG_TAIL);
    let room = LOG_TAIL.saturating_sub(current.len() as u64);
    let mut bytes = if room > 0 { tail(&folder.join("SoftPresenter.1.log"), room) } else { Vec::new() };
    if !bytes.is_empty() && !bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    }
    bytes.extend_from_slice(&current);
    // Anything that isn't UTF-8 becomes U+FFFD, which is not plain ASCII, so its line is dropped.
    let text = String::from_utf8_lossy(&bytes);
    let kept: Vec<String> = text.lines().filter_map(|line| log_line(line, scrubber)).collect();
    let from = kept.len().saturating_sub(LOG_LINES);
    kept[from..].to_vec()
}

/// Whether the details pass the anonymous report's own check of these fields, which is the
/// server's check of them too.
fn details_pass(details: &Details) -> bool {
    let Ok(serde_json::Value::Object(fields)) = serde_json::to_value(details) else { return false };
    let mut report = serde_json::json!({
        "v": 1,
        "kind": "report",
        "install_id": "00000000000000000000000000000000",
        "sent_at": 0,
    });
    if let Some(object) = report.as_object_mut() {
        object.extend(fields);
    }
    check::report(&report).is_ok()
}

impl Attachment {
    /// Gathers the attachment: the details from what the window saw and what the computer says,
    /// and the log in `log_folder`. On the gathering thread only: it reads files and may run
    /// small programs.
    pub fn gather(seen: &Seen, log_folder: Option<&Path>, scrubber: &Scrubber) -> Attachment {
        let (hardware, ffmpeg) = hardware();
        let details = details(seen, hardware, *ffmpeg);
        let log = log_folder.map(|folder| recent_log(folder, scrubber)).unwrap_or_default();
        Attachment::made(details, log)
    }

    /// The attachment for these details and log lines, the oldest lines left out until it fits
    /// (`ATTACHMENT_MOST_SENT`, `ATTACHMENT_MOST_RAW`). Details that don't pass the format's check
    /// (none can, as they are made) leave the attachment empty: then neither goes, rather than a
    /// request the server would refuse.
    pub fn made(details: Details, mut log: Vec<String>) -> Attachment {
        log.retain(|line| is_sendable_line(line));
        let from = log.len().saturating_sub(LOG_LINES);
        log.drain(..from);
        if !details_pass(&details) {
            crate::applog::event("request", "The computer's details didn't pass their check; none go");
            return Attachment::default();
        }
        let mut attachment = Attachment { details, log };
        while !attachment.fits() && !attachment.log.is_empty() {
            let gone = attachment.log.len().div_ceil(5);
            attachment.log.drain(..gone);
        }
        attachment
    }

    /// Whether this is nothing at all (the details didn't pass).
    pub fn is_empty(&self) -> bool {
        self == &Attachment::default()
    }

    fn fits(&self) -> bool {
        let raw = serde_json::to_vec(self).unwrap_or_default();
        raw.len() <= ATTACHMENT_MOST_RAW && format::gzip(&raw).len() <= ATTACHMENT_MOST_SENT
    }

    /// All of it in words, for See What's Sent: a line for each of the details, then the log
    /// lines as they go. Every value is written as it is sent (`en`, `metal`, `2560 × 1440`); only
    /// the words before them are in the window's language.
    pub fn text(&self) -> String {
        let mut out = Vec::new();
        let d = &self.details;
        out.push(tf(
            "integrations.ask.details.app",
            "SoftPresenter {version} ({channel}, commit {commit})",
            &[("version", &d.app.version), ("channel", d.app.channel), ("commit", &d.app.commit)],
        ));
        let mut system = vec![d.os.name.to_owned()];
        system.extend(d.os.version.clone());
        system.extend(d.os.arch.clone());
        out.push(labelled(t("integrations.ask.details.system", "System"), &system.join(", ")));
        if let Some(cpu) = &d.cpu {
            let cores = tf("integrations.ask.details.cores", "{n} cores", &[("n", &cpu.cores.to_string())]);
            let model = cpu.model.clone().map(|model| format!("{model}, ")).unwrap_or_default();
            out.push(labelled(t("integrations.ask.details.cpu", "Processor"), &format!("{model}{cores}")));
        }
        if let Some(gb) = d.ram_gb {
            out.push(labelled(t("integrations.ask.details.memory", "Memory"), &format!("{gb} GB")));
        }
        if let Some(gpu) = &d.gpu {
            let mut parts: Vec<String> = gpu.name.iter().cloned().collect();
            parts.push(gpu.backend.to_owned());
            parts.push(gpu.kind.to_owned());
            if let Some(driver) = &gpu.driver {
                parts.push(tf("integrations.ask.details.driver", "driver {driver}", &[("driver", driver)]));
            }
            out.push(labelled(t("integrations.ask.details.gpu", "Graphics"), &parts.join(", ")));
        }
        if !d.displays.is_empty() {
            let main = t("integrations.ask.details.main", "main");
            let each: Vec<String> = d
                .displays
                .iter()
                .map(|display| {
                    let mut said = format!("{} \u{d7} {} at {}x", display.w, display.h, number(display.scale));
                    if let Some(hz) = display.hz {
                        said.push_str(&format!(", {} Hz", number(hz)));
                    }
                    if display.main {
                        said.push_str(&format!(" ({main})"));
                    }
                    said
                })
                .collect();
            out.push(labelled(t("integrations.ask.details.displays", "Displays"), &each.join("; ")));
        }
        if let Some(o) = &d.outputs {
            out.push(labelled(
                t("integrations.ask.details.screens", "Screens"),
                &tf(
                    "integrations.ask.details.screens.counts",
                    "{audience} audience, {stage} stage, {on} on; to a display {display}, a window {window}, NDI {ndi}, DeckLink {decklink}",
                    &[
                        ("audience", &o.audience.to_string()),
                        ("stage", &o.stage.to_string()),
                        ("on", &o.on.to_string()),
                        ("display", &o.display.to_string()),
                        ("window", &o.window.to_string()),
                        ("ndi", &o.ndi.to_string()),
                        ("decklink", &o.decklink.to_string()),
                    ],
                ),
            ));
        }
        if let Some(i) = &d.integrations {
            let yes_no = |there: bool| {
                if there { t("integrations.ask.details.yes", "yes") } else { t("integrations.ask.details.no", "no") }
            };
            out.push(labelled(
                t("integrations.ask.details.found", "Found"),
                &format!("NDI {}, DeckLink {}, FFmpeg {}", yes_no(i.ndi), yes_no(i.decklink), yes_no(i.ffmpeg)),
            ));
        }
        if let Some(language) = &d.language {
            out.push(labelled(t("integrations.ask.details.language", "Language"), language));
        }
        if let Some(seconds) = d.uptime_s {
            out.push(labelled(
                t("integrations.ask.details.uptime", "Running for"),
                &tf("integrations.ask.details.seconds", "{n} s", &[("n", &seconds.to_string())]),
            ));
        }
        out.push(String::new());
        if self.log.is_empty() {
            out.push(t("integrations.ask.details.no_log", "No lines of the log pass the cleaning.").to_owned());
        } else {
            out.push(tf(
                "integrations.ask.details.log",
                "The last {n} lines of the log that pass the cleaning, in seconds since SoftPresenter started:",
                &[("n", &self.log.len().to_string())],
            ));
            out.extend(self.log.iter().cloned());
        }
        out.join("\n")
    }
}

/// A made-up computer, for a picture of the window (`ReportRequest::demo`): nothing of this
/// computer's is read.
pub fn demo_details() -> Details {
    let hardware = Hardware {
        os: "macos".to_owned(),
        os_version: "15.1".to_owned(),
        arch: "aarch64".to_owned(),
        cpu_model: "Apple M2".to_owned(),
        cores: 8,
        ram_mb: 16_384,
    };
    let seen = Seen {
        facts: Facts {
            displays: vec![
                crate::reports::facts::DisplayFact { w: 2560, h: 1440, scale: 2.0, hz: Some(60.0), main: true },
                crate::reports::facts::DisplayFact { w: 1920, h: 1080, scale: 1.0, hz: Some(60.0), main: false },
            ],
            outputs: crate::reports::facts::OutputCounts {
                audience: 1,
                stage: 1,
                on: 2,
                display: 2,
                ..Default::default()
            },
            language: "en",
            ..Facts::default()
        },
        gpu: Some(GpuFacts {
            name: "Apple M2".to_owned(),
            backend: "Metal".to_owned(),
            driver: String::new(),
            device_type: "IntegratedGpu".to_owned(),
        }),
        uptime_s: 2712,
    };
    details(&seen, &hardware, true)
}

/// Made-up lines of the log, for the same picture.
pub fn demo_log() -> Vec<String> {
    [
        "+12.4s [window] interface size 100% for 1440x900 points",
        "+1804.2s [video] dropped 3 of 1800 pictures in the last minute",
        "+1866.0s [output] The output could not draw a frame, and keeps what it shows: Timeout",
        "+1866.9s [output] The output draws again, after 4 more frames not drawn",
        "+1902.5s [video] stopped",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// `Label: value`.
fn labelled(label: &str, value: &str) -> String {
    format!("{label}: {value}")
}

/// A number as the details' words write it: whole numbers without a decimal point.
pub fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 { format!("{}", value as i64) } else { format!("{value}") }
}

#[cfg(test)]
mod tests;
