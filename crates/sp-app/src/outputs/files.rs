//! A files output: what is on screen as small text files in a folder, for a streaming program's
//! "text from file" source or a scoreboard program.
//!
//! - `song.txt`, `slide.txt`, `group.txt`, `words.txt` (empty while the words are hidden),
//!   `next.txt` (the next slide's words, or the next song's name when there are none),
//!   `message.txt`;
//! - `timer-<name>.txt` for each timer, its time as the window shows it (what is left of a
//!   countdown, else the time counted), and `value-<name>.txt` for each live value;
//! - `now.json`, the whole `now` set.
//!
//! Each is UTF-8 without a byte-order mark, with LF line ends and no line end after the last line
//! (`now.json` ends with one). A file is written only when what it holds changes, a timer's at
//! most once a second; each is written to a new file beside it and renamed over it, so a program
//! reading it never sees half. A timer or value that goes away leaves its file empty (nothing is
//! ever deleted).
//!
//! **Names.** A timer's or value's name is kept to letters, digits, `-` and `_` (anything else
//! becomes `-`), at most 60 characters, `unnamed` when nothing is left, and `-2`, `-3`… when two
//! come out the same. Every file is checked to be one name inside the folder before it is
//! written: nothing is written outside it.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::run::{Ctx, Trouble, now_ms, timer_times, timers_running};
use crate::timers::format_timer;
use sp_model::TimerFormat;

/// How often a running timer's file is looked at (it changes once a second).
const TIMER_LOOK: Duration = Duration::from_millis(250);
/// How long after a failed write it tries again.
const RETRY: Duration = Duration::from_secs(5);
/// The longest name part of a timer's or value's file.
const LONGEST_NAME: usize = 60;

/// A value as text: nothing as empty, a list one entry a line, anything else not plain as JSON.
fn text_of(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(text_of).collect::<Vec<_>>().join("\n"),
        Value::Number(_) | Value::Bool(_) | Value::Object(_) => value.to_string(),
    }
}

/// Text as written: LF line ends, no byte-order mark.
fn clean(text: &str) -> String {
    text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n")
}

/// A timer's or value's name as part of a file name (see the module's notes).
fn name_part(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = if c.is_alphanumeric() || c == '_' { c } else { '-' };
        if !(c == '-' && (out.is_empty() || out.ends_with('-'))) {
            out.push(c);
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(LONGEST_NAME).collect();
    let out = out.trim_end_matches('-');
    if out.is_empty() { "unnamed".to_owned() } else { out.to_owned() }
}

/// `prefix-<name>.txt`, `-2`, `-3`… after a name already used (whatever its case).
fn unique(prefix: &str, name: &str, used: &mut HashSet<String>) -> String {
    let part = name_part(name);
    let mut file = format!("{prefix}-{part}.txt");
    let mut n = 2;
    while !used.insert(file.to_lowercase()) {
        file = format!("{prefix}-{part}-{n}.txt");
        n += 1;
    }
    file
}

/// A timer's time as the window shows it: what is left of a countdown (rounded up, so it reads
/// 00:00 at the end), else the time counted.
fn timer_text(timer: &Value, at_ms: u64) -> String {
    let times = timer_times(timer, at_ms);
    let seconds = match times.left_ms {
        Some(left) if left >= 0 => (left + 999) / 1000,
        Some(over) => -((-over) / 1000),
        None => times.elapsed_ms / 1000,
    };
    format_timer(seconds, TimerFormat::Automatic)
}

/// Every file `now` makes at `at_ms`, by name.
pub fn files_for(now: &Value, at_ms: u64) -> Vec<(String, String)> {
    let get = |key: &str| now.get(key).unwrap_or(&Value::Null);
    let hidden = get("words_hidden").as_bool().unwrap_or(false);
    let next_words = text_of(get("next_words"));
    // (A click that takes the last words off goes on to no song.)
    let on_this_slide = get("next_kind") == "step";
    let next = if next_words.trim().is_empty() && !on_this_slide { text_of(get("next_song")) } else { next_words };
    let mut files = vec![
        ("song.txt".to_owned(), clean(&text_of(get("song")))),
        ("slide.txt".to_owned(), clean(&text_of(get("slide")))),
        ("group.txt".to_owned(), clean(&text_of(get("group")))),
        ("words.txt".to_owned(), if hidden { String::new() } else { clean(&text_of(get("words"))) }),
        ("next.txt".to_owned(), clean(&next)),
        ("message.txt".to_owned(), clean(&text_of(get("message")))),
    ];
    let mut used: HashSet<String> = HashSet::new();
    for (id, timer) in get("timers").as_object().into_iter().flatten() {
        let name = timer.get("name").and_then(Value::as_str).filter(|name| !name.trim().is_empty()).unwrap_or(id);
        files.push((unique("timer", name, &mut used), timer_text(timer, at_ms)));
    }
    for (name, value) in get("values").as_object().into_iter().flatten() {
        files.push((unique("value", name, &mut used), clean(&text_of(value))));
    }
    files.push(("now.json".to_owned(), format!("{now}\n")));
    files
}

/// Whether `name` is one plain file name, so joined to the folder it stays inside it.
fn one_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(part)) if part == name)
        && parts.next().is_none()
        && !name.contains(['/', '\\', ':', '\0'])
}

/// Writes `contents` to `folder/name` whole: a new file beside it, renamed over it.
fn write_whole(folder: &Path, name: &str, contents: &str) -> std::io::Result<()> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    if !one_name(name) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "not one file name"));
    }
    let temp = folder.join(format!(".{name}.{}-{}.tmp", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut file| file.write_all(contents.as_bytes()));
    let renamed = written.and_then(|()| {
        // A program reading the file on Windows can hold it a moment: tried a few times.
        let mut tries = 0;
        loop {
            match std::fs::rename(&temp, folder.join(name)) {
                Err(_) if tries < 3 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(20));
                }
                done => return done,
            }
        }
    });
    if renamed.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    renamed
}

/// Writes each file whose words differ from what `written` says was written last, and empties
/// the ones written before that `files` no longer has: how many were written.
fn write_changed(
    folder: &Path,
    files: &[(String, String)],
    written: &mut HashMap<String, String>,
) -> std::io::Result<u64> {
    std::fs::create_dir_all(folder)?;
    let names: HashSet<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    let gone: Vec<(String, String)> = written
        .iter()
        .filter(|(name, contents)| !names.contains(name.as_str()) && !contents.is_empty())
        .map(|(name, _)| (name.clone(), String::new()))
        .collect();
    let mut count = 0;
    let mut failed = None;
    for (name, contents) in files.iter().chain(&gone) {
        if written.get(name) == Some(contents) {
            continue;
        }
        // One file a program holds open doesn't keep the others back.
        match write_whole(folder, name, contents) {
            Ok(()) => {
                written.insert(name.clone(), contents.clone());
                count += 1;
            }
            Err(e) => failed = failed.or(Some(e)),
        }
    }
    failed.map_or(Ok(count), Err)
}

/// `output test` of a files output: the folder is made if it isn't there, and a file is written
/// in it and taken away again, leaving its files as they are.
pub fn test(folder: &Path) -> Result<(), Trouble> {
    let probe = format!(".softpresenter-test-{}.tmp", std::process::id());
    std::fs::create_dir_all(folder)
        .and_then(|()| write_whole(folder, &probe, "SoftPresenter"))
        .and_then(|()| std::fs::remove_file(folder.join(&probe)))
        .map_err(|_| Trouble::Folder)
}

/// A files output's thread: until its mailbox is stopped.
pub fn run(ctx: Ctx) {
    let folder = PathBuf::from(&ctx.config.target);
    let mut written: HashMap<String, String> = HashMap::new();
    let mut now: Option<Arc<Value>> = None;
    let mut due = false;
    let mut retry_at: Option<Instant> = None;
    // The time the files were last written for.
    let mut written_ms = 0;
    loop {
        let running = now.as_deref().is_some_and(|now| timers_running(now, written_ms));
        let until = match retry_at {
            Some(retry) if due => Some(retry),
            _ if running => Some(Instant::now() + TIMER_LOOK),
            _ => None,
        };
        let Some(taken) = ctx.inbox.wait(until) else { return };
        if taken.again {
            written.clear();
            due = true;
        }
        if let Some(new) = taken.now {
            now = Some(new);
            due = true;
        }
        if retry_at.is_some_and(|retry| Instant::now() < retry) {
            continue;
        }
        let Some(current) = now.as_deref() else {
            due = false;
            continue;
        };
        if !due && !running {
            continue;
        }
        written_ms = now_ms();
        match write_changed(&folder, &files_for(current, written_ms), &mut written) {
            Ok(count) => {
                due = false;
                retry_at = None;
                if count > 0 {
                    ctx.sent(count);
                }
            }
            Err(e) => {
                crate::applog::event(
                    "outputs",
                    &format!("{}: a file couldn't be written: {}", ctx.config.id, e.kind()),
                );
                ctx.trouble(Trouble::Folder);
                due = true;
                retry_at = Some(Instant::now() + RETRY);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_are_kept_to_one_safe_part() {
        assert_eq!(name_part("Sermon"), "Sermon");
        assert_eq!(name_part("Offering total ($)"), "Offering-total");
        assert_eq!(name_part("../../etc/passwd"), "etc-passwd");
        assert_eq!(name_part("a\\b:c*d?e\"f<g>h|i"), "a-b-c-d-e-f-g-h-i");
        assert_eq!(name_part("Сбор на ремонт"), "Сбор-на-ремонт");
        assert_eq!(name_part("..."), "unnamed");
        assert_eq!(name_part(""), "unnamed");
        assert_eq!(name_part(&"x".repeat(100)).chars().count(), LONGEST_NAME);
        let mut used = HashSet::new();
        assert_eq!(unique("timer", "Sermon", &mut used), "timer-Sermon.txt");
        assert_eq!(unique("timer", "sermon", &mut used), "timer-sermon-2.txt", "the same name on a Mac or Windows");
        assert_eq!(unique("timer", "Sermon!", &mut used), "timer-Sermon-3.txt");
        for name in ["song.txt", "timer-Sermon.txt", "now.json"] {
            assert!(one_name(name), "{name}");
        }
        for name in ["", ".", "..", "../x", "a/b", "a\\b", "/etc/passwd", "C:x", "a\0b"] {
            assert!(!one_name(name), "{name}");
        }
    }

    fn fixture(at: u64) -> Value {
        json!({
            "song": "Amazing Grace",
            "slide": 3,
            "group": "Verse 1",
            "words": "Amazing grace\r\nhow sweet the sound",
            "words_hidden": false,
            "next_words": "",
            "next_song": "How Great Thou Art",
            "message": null,
            "timers": {
                "t1": {"name": "Sermon", "started_at": at - 4_200, "counted_ms": 0, "total_ms": 30_000},
                "t2": {"name": "", "started_at": null, "counted_ms": 65_000, "total_ms": null}
            },
            "values": {"Offering total": 1234.5, "Prayer/case": "Healing"}
        })
    }

    #[test]
    fn now_becomes_text_files() {
        let at = 1_700_000_010_000;
        let files: HashMap<String, String> = files_for(&fixture(at), at).into_iter().collect();
        assert_eq!(files["song.txt"], "Amazing Grace");
        assert_eq!(files["slide.txt"], "3");
        assert_eq!(files["group.txt"], "Verse 1");
        assert_eq!(files["words.txt"], "Amazing grace\nhow sweet the sound", "LF, no line end after the last");
        assert_eq!(files["next.txt"], "How Great Thou Art");
        assert_eq!(files["message.txt"], "");
        assert_eq!(files["timer-Sermon.txt"], "00:26", "25.8 s left reads 26");
        assert_eq!(files["timer-t2.txt"], "01:05", "a timer without a name is named by its id");
        assert_eq!(files["value-Offering-total.txt"], "1234.5");
        assert_eq!(files["value-Prayer-case.txt"], "Healing");
        assert!(files["now.json"].ends_with("}\n"));
        let mut hidden = fixture(at);
        hidden["words_hidden"] = json!(true);
        hidden["next_words"] = json!("O Lord my God");
        let files: HashMap<String, String> = files_for(&hidden, at).into_iter().collect();
        assert_eq!(files["words.txt"], "");
        assert_eq!(files["next.txt"], "O Lord my God");
        assert!(files.values().all(|text| !text.starts_with('\u{feff}')));
    }

    #[test]
    fn a_test_writes_in_the_folder_and_leaves_nothing_behind() {
        let folder = crate::test_folder::folder().join(format!("sp-outputs-files-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        test(&folder).expect("written");
        assert_eq!(std::fs::read_dir(&folder).expect("made").count(), 0);
        std::fs::remove_dir_all(&folder).expect("cleaned up");
        let file = crate::test_folder::folder().join(format!("sp-outputs-files-test-{}.txt", std::process::id()));
        std::fs::write(&file, "a file, not a folder").expect("a file");
        assert_eq!(test(&file), Err(Trouble::Folder));
        std::fs::remove_file(&file).expect("cleaned up");
    }

    #[test]
    fn only_what_changed_is_written_whole_inside_the_folder() {
        let folder = crate::test_folder::folder().join(format!("sp-outputs-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let at = 1_700_000_010_000;
        let mut written = HashMap::new();
        let first = write_changed(&folder, &files_for(&fixture(at), at), &mut written).expect("written");
        assert_eq!(first, 11, "every file, the folder made");
        assert_eq!(std::fs::read_to_string(folder.join("song.txt")).expect("song.txt"), "Amazing Grace");
        assert_eq!(write_changed(&folder, &files_for(&fixture(at), at), &mut written).expect("written"), 0);
        // A second later: only the running timer's file.
        assert_eq!(write_changed(&folder, &files_for(&fixture(at), at + 1_000), &mut written).expect("written"), 1);
        assert_eq!(std::fs::read_to_string(folder.join("timer-Sermon.txt")).expect("timer"), "00:25");
        // A value gone leaves its file empty, never deleted.
        let mut fewer = fixture(at);
        fewer["values"] = json!({"Offering total": 1234.5});
        assert_eq!(write_changed(&folder, &files_for(&fewer, at + 1_000), &mut written).expect("written"), 2);
        assert_eq!(std::fs::read_to_string(folder.join("value-Prayer-case.txt")).expect("kept"), "");
        let mut names: Vec<String> = std::fs::read_dir(&folder)
            .expect("the folder")
            .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert!(names.iter().all(|name| !name.ends_with(".tmp")), "no new file left behind: {names:?}");
        assert_eq!(names.len(), 11);
        // A name that isn't one plain name is never written.
        let bad = vec![("../escaped.txt".to_owned(), "x".to_owned())];
        assert!(write_changed(&folder, &bad, &mut written).is_err());
        assert!(!folder.parent().expect("a parent").join("escaped.txt").exists());
        std::fs::remove_dir_all(&folder).expect("cleaned up");
    }
}
