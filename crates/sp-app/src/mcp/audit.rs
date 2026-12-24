//! The assistants' log: `agent-actions.jsonl` in the data folder. A line for every request an AI
//! assistant's `sp mcp` sent that changed something, and for every one the app refused, each
//! with when, which `sp mcp` sent it (its own id, and its client's name), the tool, the catalog's
//! id for the command, its words, the outcome's code and the reply's words cut short.
//!
//! - **Never a secret.** The words go through `grant::AuditRecord::params_of`: a never-list
//!   command keeps only its first two words, `control::shown_args` leaves out keys, passwords
//!   and codes, and the word after an option named for a secret, a password or a token is left
//!   out. Long words are cut, and many words too; the reply's data is never kept, only its words
//!   on one line, cut short, and what it says it changed (ids), when short.
//! - **Kept small.** At 10 MB the file is moved to `agent-actions.1.jsonl` (and that one to
//!   `.2`), so three files at most.
//! - **Local only.** Song titles and words may be in it: no problem report or anonymous report
//!   carries it (they read only the app's log, by its name; a test holds that). The file is the
//!   user's alone.
//! - **Read at the computer:** `sp agents log [--last N] [--json]`, answered by `sp` itself from
//!   the data folder, as `sp mcp status` is, without the app; never by a page or an assistant
//!   (it isn't a command the app takes, and `agents` is on the never-list).

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

use super::grant::{AuditRecord, SUMMARY_MOST, Who, WhoKind};
use crate::commands::codes::Code;
use crate::control::{McpCall, McpRefusal, Reply};

/// The file's name in the data folder.
pub const FILE: &str = "agent-actions.jsonl";

/// A file larger than this is moved aside.
const LIMIT_BYTES: u64 = 10 * 1024 * 1024;

/// The files kept: the current one and two moved aside.
const FILES: usize = 3;

/// How many lines `sp agents log` gives unless told, and the most.
const LAST: usize = 20;
const LAST_MOST: usize = 10_000;

/// Where the log is kept: the data folder, beside `ai-assistants.json`.
pub fn path() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join(FILE))
}

/// The file moved aside `n` times: `agent-actions.1.jsonl`.
fn moved(path: &Path, n: usize) -> PathBuf {
    let stem = path.file_stem().map_or_else(|| "agent-actions".into(), |stem| stem.to_string_lossy());
    path.with_file_name(format!("{stem}.{n}.jsonl"))
}

/// Adds a line to the log at `path`, moving the files along first when it would pass the limit.
/// Made the user's alone.
pub fn append_to(path: &Path, line: &str) -> std::io::Result<()> {
    let size = std::fs::metadata(path).map_or(0, |meta| meta.len());
    if size > 0 && size + line.len() as u64 > LIMIT_BYTES {
        let _ = std::fs::remove_file(moved(path, FILES - 1));
        for n in (1..FILES - 1).rev() {
            let _ = std::fs::rename(moved(path, n), moved(path, n + 1));
        }
        std::fs::rename(path, moved(path, 1))?;
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(line.as_bytes())
}

/// Keeps a record in the data folder's log; a failure is said once in the app's log, never to
/// the assistant (its request was carried out, or refused, all the same).
pub fn keep(record: &AuditRecord) {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(path) = path() else { return };
    if let Err(problem) = append_to(&path, &record.line())
        && !SAID.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        crate::applog::event("mcp", &format!("The assistants' log couldn't be written: {}", problem.kind()));
    }
}

/// Milliseconds since 1970.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

/// What another program said of itself, kept as a name: the letters of an id (at most 32), or a
/// client's name on one line (at most 48).
fn id_of(said: Option<&str>) -> String {
    said.unwrap_or_default().chars().filter(char::is_ascii_alphanumeric).take(32).collect()
}

/// The record of a request: what `sp mcp` said of it, its words, the tool as the log shows it,
/// and the app's answer.
pub fn record(call: &McpCall, args: &[String], tool: &str, reply: &Reply) -> AuditRecord {
    let who = Who {
        kind: WhoKind::Assistant,
        id: id_of(call.session_id.as_deref()),
        client: super::tools::plain_line(call.client.as_deref().unwrap_or_default(), 48),
    };
    let code = if reply.ok { "ok".to_owned() } else { reply.code.as_deref().unwrap_or("failed").to_owned() };
    let row = super::tools::row_for(args);
    let cmd = row.map(|spec| spec.id).unwrap_or_default();
    let mut record = AuditRecord::new(now_ms(), who, cmd, args, &code);
    // A command the app doesn't have keeps its first word only: nothing says where in it a
    // secret would be. Every word kept is one line, without anything a terminal acts on.
    if row.is_none() && record.params.len() > 1 {
        record.params.truncate(1);
        record.params.push("…".to_owned());
    }
    for word in &mut record.params {
        *word = super::tools::plain_line(word, super::grant::WORD_MOST + 1);
    }
    record.tool = tool.to_owned();
    record.asked = call.asked;
    record.checked = call.check;
    record.summary = super::tools::plain_line(&reply.text, SUMMARY_MOST);
    // What it changed, by id, when that is short; never the rest of the reply's data.
    if let Some(changed) = reply.data.get("changed").filter(|changed| changed.to_string().len() <= 1000) {
        record.changed = changed.clone();
    }
    record
}

/// The codes a refusal made in `sp mcp` may have: an assistant refused, the person's No, or words
/// that don't make a command.
const REFUSED_THERE: [Code; 3] = [Code::RefusedAssistant, Code::NothingDone, Code::BadRequest];

/// The most words a refusal made in `sp mcp` keeps, before the log's own limits.
const REFUSAL_WORDS_MOST: usize = 64;

/// The line for a refusal `sp mcp` made itself ([`McpRefusal`]), or `None` when the request isn't
/// one: sent with other words than [`McpRefusal::ARGS`], or with a code that isn't a refusal's.
/// It is held to what any line holds: a refusal, never asked or checked, its words redacted and
/// cut as every line's, its reason on one line, nothing changed.
pub fn refusal_record(call: &McpCall, refusal: &McpRefusal, args: &[String], tool: &str) -> Option<AuditRecord> {
    if args.len() != McpRefusal::ARGS.len() || args.iter().zip(McpRefusal::ARGS).any(|(given, fixed)| given != fixed) {
        return None;
    }
    let code = Code::of_word(&refusal.code).filter(|code| REFUSED_THERE.contains(code))?;
    let words: Vec<String> = refusal.words.iter().take(REFUSAL_WORDS_MOST).cloned().collect();
    let unasked = McpCall {
        tool: call.tool.clone(),
        session_id: call.session_id.clone(),
        client: call.client.clone(),
        ..McpCall::default()
    };
    let reason = super::tools::plain_line(&refusal.text, SUMMARY_MOST);
    Some(record(&unasked, &words, tool, &Reply::refused(code, reason)))
}

/// The last `most` lines of the log at `path`, oldest first: from the current file, and the
/// files moved aside before it while there aren't enough.
pub fn last_lines(path: &Path, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for n in 0..FILES {
        if lines.len() >= most {
            break;
        }
        let file = if n == 0 { path.to_path_buf() } else { moved(path, n) };
        let Ok(bytes) = std::fs::read(&file) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let mut older: Vec<String> = text.lines().filter(|line| !line.trim().is_empty()).map(str::to_owned).collect();
        older.append(&mut lines);
        lines = older;
    }
    let from = lines.len().saturating_sub(most);
    lines.split_off(from)
}

/// A line of the log as `sp agents log` prints it: when (the computer's own time), who, the
/// tool, the words, the code and the reply's words, each cleaned of anything a terminal would
/// act on (they are words from an assistant and the library).
fn shown(record: &Value) -> String {
    let plain = |value: &Value, most: usize| super::tools::plain_line(value.as_str().unwrap_or_default(), most);
    let when = record["at"]
        .as_u64()
        .and_then(|at| i64::try_from(at / 1000).ok())
        .and_then(crate::when::local_at)
        .map_or_else(|| "?".to_owned(), |at| at.strftime("%Y-%m-%d %H:%M:%S").to_string());
    let client = plain(&record["who"]["client"], 48);
    let session: String = plain(&record["who"]["id"], 32).chars().take(8).collect();
    let who = match (client.is_empty(), session.is_empty()) {
        (false, false) => format!("{client} {session}"),
        (false, true) => client,
        (true, false) => session,
        (true, true) => "an assistant".to_owned(),
    };
    let words: Vec<String> = record["params"]
        .as_array()
        .map(|params| {
            params
                .iter()
                .map(|word| {
                    let word = super::tools::plain_line(word.as_str().unwrap_or_default(), 80);
                    if word.contains(' ') || word.is_empty() { format!("\"{word}\"") } else { word }
                })
                .collect()
        })
        .unwrap_or_default();
    let mut line =
        format!("{when}  {who}  {}  {}  {}", plain(&record["tool"], 48), words.join(" "), plain(&record["code"], 40));
    if record["asked"] == true {
        line.push_str(" (after a yes)");
    }
    if record["checked"] == true {
        line.push_str(" (before asking)");
    }
    let summary = plain(&record["summary"], SUMMARY_MOST);
    if !summary.is_empty() {
        line.push_str(&format!(": {summary}"));
    }
    line
}

const USAGE: &str = "Usage: sp agents log [--last N] [--json]   (N from 1 to 10000; 20 unless given)";

/// `sp agents …`, answered here without the app: `log`, the assistants' log, the last lines
/// (20 unless `--last N`), as lines or, with `--json`, as a JSON list of the records.
pub fn run_cli(args: &[String]) -> ExitCode {
    let mut words = args.iter().map(String::as_str);
    if words.next() != Some("log") {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let (mut last, mut json) = (LAST, false);
    while let Some(word) = words.next() {
        match word {
            "--json" => json = true,
            "--last" => {
                match words.next().and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=LAST_MOST).contains(n)) {
                    Some(n) => last = n,
                    None => {
                        eprintln!("{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(path) = path() else {
        eprintln!("Could not find SoftPresenter's data folder on this computer.");
        return ExitCode::from(1);
    };
    let records: Vec<Value> =
        last_lines(&path, last).iter().filter_map(|line| serde_json::from_str::<Value>(line).ok()).collect();
    use std::io::Write as _;
    let mut out = std::io::stdout().lock();
    if json {
        let _ = writeln!(out, "{}", Value::Array(records));
    } else if records.is_empty() {
        let _ = writeln!(out, "No AI assistant has changed anything in SoftPresenter, or been refused, yet.");
    } else {
        for record in &records {
            let _ = writeln!(out, "{}", shown(record));
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = crate::test_folder::folder().join(format!("sp-agent-actions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    /// A record says who, which tool, the command and its words, the code and the reply's words,
    /// without a secret, and without the reply's data.
    #[test]
    fn a_record_names_the_request_and_its_outcome_without_secrets() {
        let call = McpCall {
            tool: "run_command:show_song".to_owned(),
            asked: true,
            session_id: Some("0a1b2c3d\u{1b}[31m".to_owned()),
            client: Some("Claude\u{202e} Code".to_owned()),
            ..McpCall::default()
        };
        let mut reply = Reply::with(
            "On screen: River Song,\nslide 2 of 3.",
            serde_json::json!({"changed": [{"kind": "song", "id": "e698"}], "words": "the whole song"}),
        );
        let kept = record(&call, &words("go e698 2"), "run_command:show_song", &reply);
        let line: Value = serde_json::from_str(&kept.line()).unwrap();
        assert_eq!(line["who"], serde_json::json!({"kind": "assistant", "id": "0a1b2c3d31m", "client": "Claude Code"}));
        assert_eq!(line["tool"], "run_command:show_song");
        assert_eq!(line["cmd"], "go");
        assert_eq!(line["params"], serde_json::json!(["go", "e698", "2"]));
        assert_eq!(line["code"], "ok");
        assert_eq!(line["asked"], true);
        assert!(line.get("checked").is_none());
        assert_eq!(line["summary"], "On screen: River Song, slide 2 of 3.");
        assert_eq!(line["changed"], serde_json::json!([{"kind": "song", "id": "e698"}]));
        assert!(!kept.line().contains("the whole song"), "never the reply's data");

        // Words from an assistant are kept on one line, with nothing a terminal acts on, and a
        // command the app doesn't have keeps its first word only.
        let odd = record(&call, &words("message show --text a\u{9b}31m\u{202e}b"), "show_message", &reply).line();
        assert!(!odd.contains('\u{9b}') && !odd.contains('\u{202e}'), "{odd}");
        let unknown = record(&call, &words("frobnicate hunter2"), "run_command", &reply);
        assert_eq!((unknown.cmd.as_str(), unknown.params.clone()), ("", vec!["frobnicate".to_owned(), "…".to_owned()]));

        // A refusal, of a secret: its words are never kept.
        reply =
            Reply::refused(crate::commands::codes::Code::RefusedAssistant, "Remote Control is set at the computer.");
        let unasked = McpCall { tool: "run_command".to_owned(), ..McpCall::default() };
        for typed in [
            "remote password hunter2",
            "voxlive connect sk-live-hunter2",
            "canva connect id hunter2",
            "timelychurch connect hunter2",
            "source add s fetch https://x.example --secret-header Authorization:Bearer-hunter2",
            "song rename x --token hunter2",
            "song rename x api_token=hunter2",
            "settings set remote_password=hunter2",
        ] {
            let line = record(&unasked, &words(typed), "run_command", &reply).line();
            assert!(!line.contains("hunter2"), "{line}");
            let read: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(read["code"], "refused_assistant");
        }
    }

    /// Every row of the catalog that takes a secret, refused to an assistant: the line kept has
    /// no secret in it.
    #[test]
    fn no_row_that_takes_a_secret_leaves_it_in_the_log() {
        use crate::commands::catalog::{CATALOG, Param};
        const SECRET: &str = "secret-kept-out-5e1b";
        let refused = Reply::refused(crate::commands::codes::Code::RefusedAssistant, "no");
        let mut checked = 0;
        for spec in CATALOG {
            if !spec.params.iter().any(|param| matches!(param, Param::Secret { .. })) {
                continue;
            }
            for example in spec.examples {
                let mut args = super::super::tools::split_line(example).unwrap();
                args.push(SECRET.to_owned());
                let line = record(&McpCall::default(), &args, "run_command", &refused).line();
                assert!(!line.contains(SECRET), "{}: {line}", spec.id);
                checked += 1;
            }
        }
        assert!(checked >= 4, "{checked}");
    }

    #[test]
    fn the_log_is_moved_aside_at_its_limit_three_files_at_most() {
        let dir = folder("rotate");
        let path = dir.join(FILE);
        let line = format!("{}\n", "x".repeat(1024 * 1024 - 1));
        for _ in 0..35 {
            append_to(&path, &line).unwrap();
        }
        let size = |path: &Path| std::fs::metadata(path).map_or(0, |meta| meta.len());
        assert!(size(&path) <= LIMIT_BYTES);
        assert_eq!(size(&moved(&path, 1)), LIMIT_BYTES);
        assert_eq!(size(&moved(&path, 2)), LIMIT_BYTES);
        assert!(!moved(&path, 3).exists());
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|entry| entry.ok()).collect();
        assert_eq!(names.len(), FILES);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600, "the user's alone");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_lines_come_from_the_files_moved_aside_too() {
        let dir = folder("last");
        let path = dir.join(FILE);
        std::fs::write(moved(&path, 2), "1\n2\n").unwrap();
        std::fs::write(moved(&path, 1), "3\n4\n").unwrap();
        std::fs::write(&path, "5\n\n6\n").unwrap();
        assert_eq!(last_lines(&path, 3), ["4", "5", "6"]);
        assert_eq!(last_lines(&path, 100), ["1", "2", "3", "4", "5", "6"]);
        assert_eq!(last_lines(&dir.join("none.jsonl"), 5), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What `sp agents log` prints has nothing a terminal would act on.
    #[test]
    fn a_printed_line_is_plain() {
        let record = serde_json::json!({
            "at": 1_766_000_000_000u64,
            "who": {"kind": "assistant", "id": "0a1b2c3d4e5f", "client": "Claude Code"},
            "tool": "run_command",
            "params": ["message", "show", "--text", "Hi\u{1b}]0;owned\u{7} there"],
            "code": "ok",
            "asked": true,
            "summary": "Showing\nthe message.",
        });
        let line = shown(&record);
        assert!(!line.chars().any(char::is_control), "{line:?}");
        assert!(line.contains("Claude Code 0a1b2c3d  run_command  message show --text"), "{line}");
        assert!(line.ends_with("ok (after a yes): Showing the message."), "{line}");
    }

    /// A refusal `sp mcp` made itself adds one refusal line and nothing more: only sent with the
    /// words no handler takes, only with a refusal's code, never asked or checked, its words and
    /// reason held to what every line holds.
    #[test]
    fn a_refusal_from_the_assistants_server_is_held_to_a_refusal_line() {
        let args = McpRefusal::ARGS.map(str::to_owned);
        let call = McpCall {
            tool: "show_song".to_owned(),
            asked: true,
            check: true,
            session_id: Some("0a1b2c3d".to_owned()),
            refusal: None,
            ..McpCall::default()
        };
        let refusal = |code: &str, typed: &str, text: &str| McpRefusal {
            code: code.to_owned(),
            words: words(typed),
            text: text.to_owned(),
        };
        let said_no = refusal("nothing_done", "go e698 2", "The person\u{1b}[2J said\nno.");
        let kept = refusal_record(&call, &said_no, &args, "show_song").expect("a refusal line");
        assert_eq!((kept.code.as_str(), kept.cmd.as_str()), ("nothing_done", "go"));
        assert!(!kept.asked && !kept.checked, "never asked or checked, whatever the call says");
        assert_eq!(kept.params, words("go e698 2"));
        assert!(!kept.summary.chars().any(char::is_control), "{:?}", kept.summary);
        assert!(kept.changed.is_null() && kept.undo.is_none());
        assert_eq!(kept.who.id, "0a1b2c3d");
        // Only with its own words: never a command's, which it would otherwise seem to be.
        for other in [words("playlist new Sunday"), words("mcp"), words("mcp refusal extra"), vec![]] {
            assert!(refusal_record(&call, &said_no, &other, "show_song").is_none(), "{other:?}");
        }
        // Only a refusal's code.
        for code in ["ok", "failed", "changed", "held", "", "nothing_done "] {
            assert!(refusal_record(&call, &refusal(code, "next", ""), &args, "x").is_none(), "{code:?}");
        }
        // Its words as every line's: no secret, a command the app doesn't have by its first word,
        // at most 32 words of at most 200 characters, its reason on one line of at most 200.
        let secret =
            refusal_record(&call, &refusal("refused_assistant", "remote password hunter2", ""), &args, "x").unwrap();
        assert!(!secret.line().contains("hunter2"), "{}", secret.line());
        let unknown = refusal_record(&call, &refusal("bad_request", "frobnicate hunter2", ""), &args, "x").unwrap();
        assert_eq!(unknown.params, ["frobnicate", "…"]);
        let mut long = refusal("refused_assistant", "song new Hymn --words", &"w".repeat(5000));
        long.words.push("x".repeat(5000));
        long.words.extend((0..200).map(|n| n.to_string()));
        let long = refusal_record(&call, &long, &args, "x").unwrap();
        assert!(long.params.len() <= super::super::grant::WORDS_MOST + 1);
        assert!(long.params.iter().all(|word| word.chars().count() <= super::super::grant::WORD_MOST + 1));
        assert!(long.summary.chars().count() <= SUMMARY_MOST + 1);
    }

    /// The words a refusal from `sp mcp` comes with are no command anywhere: not the app's, not a
    /// page's or a device's, not an assistant's, and `sp mcp refusal` is no command of `sp`'s.
    #[test]
    fn a_refusals_words_are_no_command() {
        use crate::remote::policy::Role;
        let args = McpRefusal::ARGS.map(str::to_owned);
        assert!(crate::mcp::policy::kind_of(&args).is_err());
        assert!(super::super::grant::never_kind(&args).is_some());
        for role in [Role::Control, Role::Buttons, Role::Room, Role::Read, Role::Main] {
            assert!(crate::remote::policy::refusal(role, &args).is_some(), "open to {role:?}");
        }
        assert!(crate::commands::catalog::CATALOG.iter().all(|spec| spec.words != ["mcp", "refusal"]));
    }

    /// `sp agents` is the computer's: no page, no device, no room phone and no assistant can send
    /// it, at any level. The log is read by `sp` itself; the app takes the rest (`agents_cli`).
    #[test]
    fn the_log_is_read_at_the_computer_only() {
        use crate::remote::policy::Role;
        for typed in [
            "agents log",
            "agents log --json",
            "agents log --last 5",
            "agents",
            "agents status",
            "agents hold on",
            "agents hold off",
            "agents live-lock on",
            "agents live-lock off",
            "agents stop",
            "agents undo 0a1b2c3d4e5f6071",
            "notices answer 1 agent:allow",
            "notices answer 1 agent:deny",
        ] {
            let args = words(typed);
            assert!(crate::mcp::policy::kind_of(&args).is_err(), "{typed}");
            assert!(crate::mcp::policy::decide_full(&args).is_err(), "{typed} open under Full control");
            for role in [Role::Control, Role::Buttons, Role::Room, Role::Read, Role::Main] {
                assert!(crate::remote::policy::refusal(role, &args).is_some(), "{typed} open to {role:?}");
            }
            if typed.starts_with("agents log")
                || typed.starts_with("agents undo")
                || typed.starts_with("agents live-lock")
                || typed.starts_with("notices answer")
                || typed == "agents hold off"
            {
                assert!(super::super::grant::never_kind(&args).is_some(), "{typed}");
            }
            let spec = crate::commands::resolve::resolve(&args).expect("a row").spec;
            assert_eq!(spec.reach, crate::commands::catalog::Reach::Computer, "{typed}");
        }
        assert!(crate::control::is_command("agents"), "the app takes agents status, hold, stop and undo");
    }
}
