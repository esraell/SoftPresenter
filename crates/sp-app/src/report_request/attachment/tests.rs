//! The attachment's tests: what passes the cleaning, what never does, and that See What's Sent
//! says every value that goes. All the words here are made up for the tests: no song, no Bible
//! text, no real person or path.

use super::*;
use crate::reports::facts::{DisplayFact, OutputCounts, WindowsOn};

/// A made-up person's home and account.
fn scrubber() -> Scrubber {
    Scrubber::new(Some("/Users/someone"), Some("someone"))
}

/// A line of the log as `applog` writes it.
fn logged(seconds: &str, area: &str, words: &str) -> String {
    format!("2026-11-28 21:04:11.512 +{seconds}s [{area}] {words}")
}

/// Made-up words that stand for what must never leave the computer.
const SONG: &str = "Morning light we sing your name across the quiet hills";
const VERSES: &str = "And the river ran past the seventh gate until evening";
const FILE: &str = "Sunday welcome loop.mp4";
const EMAIL: &str = "someone@example.org";

fn seen() -> Seen {
    Seen {
        facts: Facts {
            view: "service",
            displays: vec![
                DisplayFact { w: 2560, h: 1440, scale: 2.0, hz: Some(60.0), main: true },
                DisplayFact { w: 1920, h: 1080, scale: 1.0, hz: Some(59.94), main: false },
            ],
            outputs: OutputCounts { audience: 1, stage: 1, on: 2, display: 1, window: 0, ndi: 1, decklink: 0 },
            windows_on: WindowsOn { full: 2, window: 0 },
            ndi: true,
            decklink: false,
            language: "ru",
            scene: vec!["song", "video"],
            video_size: Some((1920, 1080, 29.97)),
            // Never sent: the facts carry it for the reporter's own use.
            video_file: Some(std::path::PathBuf::from("/Users/someone/Videos/Sunday welcome loop.mp4")),
        },
        gpu: Some(GpuFacts {
            name: "Apple M2".to_owned(),
            backend: "Metal".to_owned(),
            driver: String::new(),
            device_type: "IntegratedGpu".to_owned(),
        }),
        uptime_s: 3725,
    }
}

fn hardware_of_someone() -> Hardware {
    Hardware {
        os: "macos".to_owned(),
        os_version: "15.1".to_owned(),
        arch: "aarch64".to_owned(),
        cpu_model: "Apple M2".to_owned(),
        cores: 8,
        ram_mb: 16_384,
    }
}

#[test]
fn a_line_from_the_four_areas_goes_with_its_seconds_and_without_its_clock() {
    let s = scrubber();
    assert_eq!(
        log_line(&logged("312.4", "video", "dropped 3 of 900 pictures in the last minute"), &s).as_deref(),
        Some("+312.4s [video] dropped 3 of 900 pictures in the last minute")
    );
    assert_eq!(
        log_line(&logged("5.0", "gpu", "Graphics error: Validation Error"), &s).as_deref(),
        Some("+5.0s [gpu] Graphics error: Validation Error")
    );
    assert_eq!(
        log_line(&logged("71.9", "output", "The output draws again, after 4 more frames not drawn"), &s).as_deref(),
        Some("+71.9s [output] The output draws again, after 4 more frames not drawn")
    );
    assert!(log_line(&logged("1.2", "window", "interface size 90% for 1100x700 points"), &s).is_some());
    // A Windows line end is not part of it.
    assert!(log_line(&format!("{}\r", logged("1.2", "video", "stopped")), &s).is_some());
}

#[test]
fn the_log_line_is_literally_what_the_anonymous_reports_keep_of_a_problem() {
    let s = scrubber();
    for words in [
        "[video] stopped",
        "[output] A window's surface could not be set up yet: Outdated",
        "[gpu] Graphics error: Device lost",
        "[video] could not open /Users/someone/Videos/a.mov: not found",
        "[media] imported 3 files",
        &format!("[video] {SONG}"),
    ] {
        let line = format!("2026-11-28 21:04:11.512 +9.9s {words}");
        assert_eq!(log_line(&line, &s), scrub::problem_line(words, &s).map(|kept| format!("+9.9s {kept}")), "{words}");
    }
}

#[test]
fn nothing_private_passes_whatever_area_it_is_in() {
    let s = scrubber();
    let private = [
        // Song words and Bible text: in their own areas, never sent; in the four areas, plain
        // English like this passes only where no name can be (see the next test).
        ("slides", format!("slide 3 of {SONG} on screen")),
        ("bible", format!("showing {VERSES}")),
        ("notice", format!("Couldn't open {SONG}")),
        ("question", "Delete the playlist Easter morning?".to_owned()),
        ("media", format!("{FILE} added")),
        ("remote", "phone of Maria connected from 192.168.1.40".to_owned()),
        // Quoted, a path, a file, an address, the account, a key: dropped in every area.
        ("video", format!("playing \"{SONG}\"")),
        ("video", format!("playing {FILE}")),
        ("video", "could not open C:\\Users\\Someone Else\\Videos\\clip.mov".to_owned()),
        ("video", "could not open /Users/someone/Videos/clip".to_owned()),
        ("video", "could not open /home/someone/clip".to_owned()),
        ("video", "FFmpeg: ~/Library/ffmpeg".to_owned()),
        ("output", format!("sent to {EMAIL}")),
        ("output", "NDI to 10.0.0.12 failed".to_owned()),
        ("output", "connecting to https://example.org/a".to_owned()),
        ("output", "user someone could not draw".to_owned()),
        ("window", "the title is 'Easter morning'".to_owned()),
        ("window", "token a8f3k2m9q7x1z5c6v4b8n2m1l0k9j8h7g6f5d4s3".to_owned()),
        ("gpu", "Ошибка графики".to_owned()),
        ("gpu", "Error de gr\u{e1}ficos".to_owned()),
        ("output", "DeckLink `Main out` stalled".to_owned()),
        // A clock time of its own, which beside the arrival time would tell the time zone.
        ("output", "The screens' thread was held 87.0 ms from 21:04:11.512. Longest step: paint, 80.0 ms.".to_owned()),
        ("video", "first picture at 9:05:00".to_owned()),
        // A file's name with a space before its ending, as a video's minute of pictures says it.
        (
            "video",
            "Smith funeral .mp4 at 29.97 fps, in the 60 s it played: 1798 pictures expected, 1798 shown".to_owned(),
        ),
        ("video", "Smith funeral .mov takes over at the end of the pass".to_owned()),
    ];
    for (area, words) in private {
        assert_eq!(log_line(&logged("1.0", area, &words), &s), None, "[{area}] {words}");
    }
}

#[test]
fn a_line_not_shaped_as_the_log_writes_one_is_dropped() {
    let s = scrubber();
    for line in [
        "[video] stopped",
        "+1.0s [video] stopped",
        "2026-11-28 21:04:11 +1.0s [video] stopped",
        "2026-11-28T21:04:11.512 +1.0s [video] stopped",
        "2026-11-28 21:04:11.512 +1s [video] stopped",
        "2026-11-28 21:04:11.512 +1.25s [video] stopped",
        "2026-11-28 21:04:11.512 +1234567890.0s [video] stopped",
        "2026-11-28 21:04:11.512 1.0s [video] stopped",
        "2026-11-28 21:04:11.512 +1.0s video stopped",
        "    at crates/sp-app/src/main.rs:12:5",
        "",
    ] {
        assert_eq!(log_line(line, &s), None, "{line}");
    }
}

#[test]
fn the_server_shape_of_a_line_is_checked_too() {
    assert!(is_sendable_line("+0.0s [video] stopped"));
    assert!(is_sendable_line("+123456789.9s [gpu] Device lost"));
    for line in [
        "+0.0s [media] stopped",
        "+0.0s [video] ",
        "+0.0s [video]",
        "0.0s [video] stopped",
        "+0.0s [video] a/b",
        "+0.0s [video] a~b",
        "+0.0s [video] \u{444}",
        "+0.0s [video] write to someone@example.org",
        "+0.0s [video] at 10.1.2.3",
        "+0.0s [video] fe80::1 is here",
    ] {
        assert!(!is_sendable_line(line), "{line}");
    }
    assert!(!is_sendable_line(&format!("+0.0s [video] {}", "w".repeat(300))));
    assert!(!is_sendable_line("+0.0s [output] held from 21:04:11.512"));
    assert!(!is_sendable_line("+0.0s [output] at 1:02:03"));
    // A ratio or a count with colons is no time of day.
    assert!(is_sendable_line("+0.0s [output] 16:9 at 2:1 scale"));
    assert!(is_sendable_line("+0.0s [output] frame 123:45:67 no"));
}

/// A folder of its own for a test's log files.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = crate::test_folder::folder().join(format!("sp-report-request-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_recent_log_keeps_only_what_passes_and_the_last_two_hundred() {
    let dir = folder("recent");
    let mut older = String::new();
    older.push_str(&logged("1.0", "start", "SoftPresenter 0.9.0 on macos aarch64"));
    older.push('\n');
    older.push_str(&logged("2.0", "video", "an older run's line"));
    older.push('\n');
    std::fs::write(dir.join("SoftPresenter.1.log"), older).unwrap();
    let mut current = String::new();
    for n in 0..260 {
        current.push_str(&logged(&format!("{n}.0"), "output", &format!("pass {n} held up")));
        current.push('\n');
        current.push_str(&logged(&format!("{n}.5"), "slides", &format!("slide {n} of {SONG}")));
        current.push('\n');
    }
    current.push_str("panicked at crates/sp-app/src/main.rs:1:1:\nsomething of someone's\n");
    std::fs::write(dir.join("SoftPresenter.log"), current).unwrap();
    let log = recent_log(&dir, &scrubber());
    assert_eq!(log.len(), LOG_LINES);
    assert_eq!(log.first().map(String::as_str), Some("+60.0s [output] pass 60 held up"));
    assert_eq!(log.last().map(String::as_str), Some("+259.0s [output] pass 259 held up"));
    assert!(log.iter().all(|line| line.contains("[output]")));
    // A short current log: the one before it is read too, oldest first.
    std::fs::write(dir.join("SoftPresenter.log"), format!("{}\n", logged("0.4", "gpu", "Device lost"))).unwrap();
    assert_eq!(recent_log(&dir, &scrubber()), ["+2.0s [video] an older run's line", "+0.4s [gpu] Device lost"]);
    // No log at all: nothing.
    assert!(recent_log(&dir.join("none"), &scrubber()).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_the_end_of_a_long_log_is_read_from_a_whole_line() {
    let dir = folder("tail");
    let line = logged("1.0", "video", "stopped");
    let mut text = String::new();
    while (text.len() as u64) < LOG_TAIL + 4096 {
        text.push_str(&line);
        text.push('\n');
    }
    // Bytes that aren't UTF-8 in the middle make their own line unreadable, and no other.
    text.push_str("2026-11-28 21:04:11.512 +2.0s [video] bad \u{fffd}\n");
    let mut bytes = text.into_bytes();
    bytes.extend_from_slice(b"2026-11-28 21:04:11.512 +3.0s [video] raw \xff\xfe\n");
    bytes.extend_from_slice(logged("4.0", "video", "last").as_bytes());
    std::fs::write(dir.join("SoftPresenter.log"), bytes).unwrap();
    let read = tail(&dir.join("SoftPresenter.log"), LOG_TAIL);
    assert!(read.len() as u64 <= LOG_TAIL);
    assert!(read.starts_with(b"2026-11-28 "), "begins at a line's start");
    let log = recent_log(&dir, &scrubber());
    assert_eq!(log.last().map(String::as_str), Some("+4.0s [video] last"));
    assert!(!log.iter().any(|line| line.contains("bad") || line.contains("raw")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_details_are_the_anonymous_reports_and_hold_no_name_and_no_id() {
    let details = details(&seen(), &hardware_of_someone(), true);
    assert_eq!(details.app.version, crate::updates::VERSION);
    assert_eq!(details.os.name, "macos");
    assert_eq!(details.ram_gb, Some(16));
    assert_eq!(details.language.as_deref(), Some("ru"));
    assert_eq!(details.uptime_s, Some(3725));
    assert_eq!(details.displays.len(), 2);
    assert!(details_pass(&details));
    let json = serde_json::to_value(&details).unwrap();
    let mut keys: Vec<&str> = json.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["app", "cpu", "displays", "gpu", "integrations", "language", "os", "outputs", "ram_gb", "uptime_s"]
    );
    let text = json.to_string();
    for never in ["install_id", "session", "Sunday", "Videos", "someone", "scene", "video_1080p30", "song"] {
        assert!(!text.contains(never), "{never} in {text}");
    }
}

#[test]
fn odd_hardware_names_are_made_plain_and_still_pass() {
    let mut hardware = hardware_of_someone();
    hardware.cpu_model =
        "Someone\u{2019}s \u{ab}Fast\u{bb} CPU\u{7}\n with a very long name that goes on and on past eighty characters"
            .to_owned();
    hardware.os_version = "Ubuntu 24.04 \"Noble\" LTS".to_owned();
    let mut seen = seen();
    seen.gpu.as_mut().unwrap().name = "Radeon \u{2122} R9 M395 \u{1f600}".to_owned();
    let details = details(&seen, &hardware, false);
    assert!(details_pass(&details));
    let text = serde_json::to_string(&details).unwrap();
    assert!(text.is_ascii(), "{text}");
}

/// Every value in a JSON value, as the details' words write it.
fn leaves(value: &serde_json::Value, into: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => map.values().for_each(|v| leaves(v, into)),
        serde_json::Value::Array(list) => list.iter().for_each(|v| leaves(v, into)),
        serde_json::Value::String(text) => into.push(text.clone()),
        serde_json::Value::Number(n) => into.push(number(n.as_f64().unwrap())),
        serde_json::Value::Bool(_) | serde_json::Value::Null => {}
    }
}

#[test]
fn see_whats_sent_says_every_value_that_goes_and_nothing_else() {
    crate::i18n::with_language(crate::i18n::Language::English, || {
        let log = vec!["+1.0s [video] stopped".to_owned(), "+2.5s [output] The output draws again".to_owned()];
        let attachment = Attachment::made(details(&seen(), &hardware_of_someone(), true), log);
        let text = attachment.text();
        let mut values = Vec::new();
        leaves(&serde_json::to_value(&attachment).unwrap(), &mut values);
        assert!(values.len() > 30, "{values:?}");
        for value in values {
            assert!(text.contains(&value), "{value} is sent but not shown:\n{text}");
        }
        assert!(text.contains("Found: NDI yes, DeckLink no, FFmpeg yes"), "{text}");
        assert!(text.contains("(main)"), "{text}");
        assert!(text.contains("The last 2 lines of the log"), "{text}");
        assert!(text.ends_with("+2.5s [output] The output draws again"), "{text}");
        assert!(!text.contains('{') && !text.contains('"'), "no raw JSON: {text}");
    });
}

#[test]
fn see_whats_sent_has_its_words_in_every_language() {
    let attachment = Attachment::made(details(&seen(), &hardware_of_someone(), true), Vec::new());
    for language in
        crate::i18n::Language::ALL.into_iter().filter(|language| *language != crate::i18n::Language::English)
    {
        crate::i18n::with_language(language, || {
            let text = attachment.text();
            assert!(!text.contains("Memory:") && !text.contains("Graphics:"), "{language:?}: {text}");
            assert!(text.contains("16 GB") && text.contains("Apple M2"), "{language:?}: {text}");
        });
    }
}

/// A made-up line of the log of the longest kind, in words of letters and digits.
fn longest_line(n: usize) -> String {
    let mut words = String::new();
    let mut seed = n as u64 * 2_654_435_761 + 1;
    while words.len() < 300 - "[output] ".len() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        let length = 3 + (seed % 7) as usize;
        for at in 0..length {
            words.push(letters[((seed >> (at * 5)) % letters.len() as u64) as usize] as char);
        }
        words.push(' ');
    }
    let words: String = words.chars().take(300 - "[output] ".len()).collect();
    format!("+{n}.0s [output] {}", words.trim_end())
}

#[test]
fn the_most_an_attachment_can_hold_fits_in_full() {
    let log: Vec<String> = (0..LOG_LINES).map(longest_line).collect();
    assert!(log.iter().all(|line| is_sendable_line(line)), "{:?}", log.iter().find(|l| !is_sendable_line(l)));
    let attachment = Attachment::made(details(&seen(), &hardware_of_someone(), true), log);
    assert_eq!(attachment.log.len(), LOG_LINES, "nothing had to be left out");
    let raw = serde_json::to_vec(&attachment).unwrap();
    assert!(raw.len() <= ATTACHMENT_MOST_RAW, "{}", raw.len());
    assert!(format::gzip(&raw).len() <= ATTACHMENT_MOST_SENT, "{}", format::gzip(&raw).len());
}

#[test]
fn more_than_two_hundred_lines_or_lines_that_dont_pass_are_left_out() {
    let mut log: Vec<String> = (0..250).map(|n| format!("+{n}.0s [video] line {n}")).collect();
    log.insert(240, "+1.0s [video] to someone@example.org".to_owned());
    log.push("+9.0s [slides] the last".to_owned());
    let attachment = Attachment::made(details(&seen(), &hardware_of_someone(), true), log);
    assert_eq!(attachment.log.len(), LOG_LINES);
    assert_eq!(attachment.log[0], "+50.0s [video] line 50");
    assert_eq!(attachment.log.last().map(String::as_str), Some("+249.0s [video] line 249"));
}

#[test]
fn details_that_dont_pass_send_nothing_at_all() {
    let mut details = details(&seen(), &hardware_of_someone(), true);
    details.language = Some("not a language".to_owned());
    let attachment = Attachment::made(details, vec!["+1.0s [video] stopped".to_owned()]);
    assert!(attachment.is_empty());
}

#[test]
fn a_whole_gathering_from_a_log_full_of_private_words_leaks_none_of_them() {
    let dir = folder("leaks");
    let mut text = String::new();
    for (area, words) in [
        ("slides", format!("slide 2 of {SONG}")),
        ("bible", format!("on screen: {VERSES}")),
        ("video", format!("playing {FILE} in a box on the slide")),
        ("video", "could not open /Users/someone/Videos/Easter: gone".to_owned()),
        ("output", "Screen Lobby TV of someone opened".to_owned()),
        ("output", format!("mail {EMAIL}")),
        ("remote", "a phone connected from 192.168.1.40".to_owned()),
        ("video", "stopped".to_owned()),
        ("gpu", "Device lost".to_owned()),
    ] {
        text.push_str(&logged("3.0", area, &words));
        text.push('\n');
    }
    std::fs::write(dir.join("SoftPresenter.log"), text).unwrap();
    let attachment = Attachment::gather(&seen(), Some(&dir), &scrubber());
    let sent = serde_json::to_string(&attachment).unwrap();
    let shown = attachment.text();
    for never in [
        SONG, VERSES, FILE, "Sunday", "Easter", "Videos", "/Users", "someone", EMAIL, "192.168", "Lobby", "Morning",
        "river",
    ] {
        assert!(!sent.contains(never), "{never} is sent: {sent}");
        assert!(!shown.contains(never), "{never} is shown: {shown}");
    }
    assert_eq!(attachment.log, ["+3.0s [video] stopped", "+3.0s [gpu] Device lost"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The assistants' log (`agent-actions.jsonl`, with the files moved aside from it) may sit in the
/// same folder as the app's log (the data folder, on Windows and Linux or with
/// `SOFTPRESENTER_DATA`): it holds song titles and words, and no report ever carries it.
#[test]
fn the_assistants_log_never_goes_with_a_report() {
    let dir = folder("agents");
    let line = logged("1.0", "mcp", "agent-actions-line-kept-here");
    for name in [crate::mcp::audit::FILE, "agent-actions.1.jsonl", "agent-actions.2.jsonl"] {
        std::fs::write(dir.join(name), format!("{line}\n")).unwrap();
    }
    assert!(recent_log(&dir, &scrubber()).is_empty());
    std::fs::write(dir.join("SoftPresenter.log"), format!("{}\n", logged("2.0", "gpu", "Device lost"))).unwrap();
    let log = recent_log(&dir, &scrubber());
    assert_eq!(log, ["+2.0s [gpu] Device lost"]);
    assert!(!Attachment::made(demo_details(), log).text().contains("agent-actions-line-kept-here"));
    let _ = std::fs::remove_dir_all(&dir);
}
